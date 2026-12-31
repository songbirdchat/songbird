//! One device connection, from `Hello` to close.
//!
//! ```text
//! Hello ─▶ Auth (≤ auth timeout) ─▶ verify ─▶ attach (claim the device, replace older)
//!       ─▶ AuthOk ─▶ drain mailbox after last_acked_seq ─▶ live loop
//! ```
//!
//! The live loop waits on, in priority order: shutdown drain, router signals (replaced, lagged),
//! inbound frames, stored-envelope notifications, ephemeral events and the safety sweep. Every
//! wake-up writes everything it produced and flushes once.
//!
//! Hot-path rules applied here:
//! - Store before acknowledge (invariant 1): `SendResult` is written only after the send path
//!   (`songbird-send`) stored the send durably; routing happens after that.
//! - The router never blocks on this session (bounded inbox, lag flag); this session never
//!   blocks on anyone else. A socket write that makes no progress for `write_timeout` closes the
//!   connection with 4100 (invariant 5); the device catches up from the mailbox on reconnect.
//! - No device ID, IP or content in logs (invariant 6): only codes and counts are logged.

use std::sync::Arc;
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use futures_util::FutureExt as _;
use sockudo_ws::Message;
use songbird_mailbox::Mailbox;
use songbird_proto::auth::CHANNEL_BINDING_LEN;
use songbird_proto::frame::{self, RejectReason, SendFrame, SendStatus};
use songbird_proto::{ClientFrame, CloseCode, NONCE_LEN, PROTOCOL_VERSION, ServerFrame, control};
use songbird_router::{InboxSizes, Live, Routed, Router, class};
use songbird_types::DeviceId;
use std::time::Instant;

use crate::Shared;
use crate::bucket::Bucket;
use crate::handover::Left;
use crate::ordering::{Cursor, LiveAction};
use crate::ws::Socket;

/// Most live notifications written per wake-up before flushing, so one busy device cannot
/// starve its own inbound frames.
const LIVE_BATCH: usize = 64;
/// Retry hint for clients closed because the store is unavailable or they were too slow.
const RETRY_MS: u32 = 1_000;

/// Why the session ended (for metrics and the close frame).
enum Exit {
    /// Close with this code (and retry hint when relevant).
    Close(CloseCode, Option<u32>),
    /// The peer closed or the socket failed; nothing more to send.
    Gone,
}

type Res<T = ()> = Result<T, Exit>;

async fn receive<T>(future: impl Future<Output = Option<T>>) -> T {
    if let Some(item) = future.await {
        item
    } else {
        std::future::pending().await
    }
}

enum Wake {
    Drain(bool),
    Signal,
    Delivery(Live),
    Ephemeral(Bytes),
    Sweep,
}

/// Runs one upgraded connection to completion. A device that authenticated comes back with what
/// it confirmed, for [`crate::handover::settle`].
pub(crate) async fn run<S, M, R>(
    mut ws: S,
    shared: Arc<Shared<M, R>>,
    drain: impl Future<Output = bool>,
    channel_binding: [u8; CHANNEL_BINDING_LEN],
) -> Option<Left>
where
    S: Socket,
    M: Mailbox,
    R: Router,
{
    // Before `Hello`: a device's later connections are opened later, whichever authenticates first.
    let opened = shared.router.open();
    let mut left = None;
    let exit = match authenticate(&mut ws, &shared, &channel_binding).await {
        Err(e) => e,
        Ok((device, last_acked)) => {
            let sizes = InboxSizes {
                live: shared.config.session.live_inbox,
                ephemeral: shared.config.session.ephemeral_inbox,
            };
            let attached_at_ms = now_ms();
            let inbox = shared.router.attach_opened(device, sizes, opened).await;
            let conn = inbox.conn;
            shared.metrics.auth_ok.inc();
            let mut s = Session {
                device,
                cursor: Cursor::new(last_acked),
                buf: BytesMut::with_capacity(1024),
                shared: Arc::clone(&shared),
                sends: Bucket::new(
                    shared.config.session.sends_per_sec,
                    shared.config.session.send_burst,
                    Instant::now(),
                ),
                frames: Bucket::new(
                    shared.config.session.frames_per_sec,
                    shared.config.session.frame_burst,
                    Instant::now(),
                ),
                group_sends: Bucket::new(
                    shared.config.session.group_sends_per_sec,
                    shared.config.session.group_send_burst,
                    Instant::now(),
                ),
                ephemerals: Bucket::new(
                    shared.config.session.ephemeral_per_sec,
                    shared.config.session.ephemeral_burst,
                    Instant::now(),
                ),
                needs_drain: false,
                acked: last_acked,
                window_full: false,
                scratch: Vec::new(),
            };
            // Its `Auth` came after a newer connection's: that one keeps the device.
            let e = if inbox.signals.is_replaced() {
                Exit::Close(CloseCode::Replaced, None)
            } else {
                s.live(&mut ws, inbox, drain).await
            };
            shared.router.detach(&device, conn).await;
            left = Some(Left {
                device,
                acked: s.acked,
                attached_at_ms,
            });
            e
        }
    };
    if let Exit::Close(code, retry) = exit {
        count_close(&shared, code);
        let reason = retry
            .map(songbird_proto::close::retry_reason)
            .unwrap_or_default();
        // Bounded by the WebSocket close timeout; a stuck peer cannot hold the task.
        let _ = S::timeout(Duration::from_secs(2), ws.close(code.code(), &reason)).await;
    }
    left
}

fn count_close<M: Mailbox, R: Router>(shared: &Shared<M, R>, code: CloseCode) {
    let m = &shared.metrics;
    match code {
        CloseCode::AuthFailed => m.auth_failures.inc(),
        CloseCode::AuthTimeout => m.auth_timeouts.inc(),
        CloseCode::Replaced => m.replaced.inc(),
        CloseCode::SlowConsumer => m.slow_consumers.inc(),
        CloseCode::ProtocolError | CloseCode::UnsupportedVersion => m.protocol_errors.inc(),
        CloseCode::RateLimited => m.rate_limited.inc(),
        _ => {}
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

async fn write_frame<S>(ws: &mut S, f: &ServerFrame, timeout: Duration) -> Res
where
    S: Socket,
{
    let bytes = f.to_bytes();
    let w = async {
        ws.feed(Message::Binary(bytes)).await?;
        ws.flush().await
    };
    match S::timeout(timeout, w).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) => Err(Exit::Gone),
        Err(()) => Err(Exit::Close(CloseCode::SlowConsumer, Some(RETRY_MS))),
    }
}

/// A stale local directory must never recreate an erased mailbox. Read
/// the fence before consulting the registry and check it in the key write.
async fn enroll<M: Mailbox, R: Router>(
    shared: &Shared<M, R>,
    device: &DeviceId,
    auth: &control::Auth,
    transcript: &[u8],
) -> Res<bool> {
    if !shared.mailbox.device_locked() {
        return Ok(false);
    }
    let unavailable = |_| Exit::Close(CloseCode::Unavailable, Some(RETRY_MS));
    let epoch = shared
        .mailbox
        .enrollment_epoch()
        .await
        .map_err(unavailable)?;
    if let Some(registry) = &shared.enrollment_registry {
        use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
        let row = registry
            .device(device)
            .await
            .map_err(|_| Exit::Close(CloseCode::Unavailable, Some(RETRY_MS)))?;
        let valid = row.is_some_and(|r| {
            !r.disabled
                && UnparsedPublicKey::new(&ED25519, r.key)
                    .verify(transcript, &auth.signature)
                    .is_ok()
        });
        if !valid {
            return Err(Exit::Close(CloseCode::AuthFailed, None));
        }
    }
    shared
        .mailbox
        .enroll(device, &auth.mailbox_key, &auth.next_mailbox_key, epoch)
        .await
        .map_err(unavailable)
}

/// `Hello`, then a valid `Auth` within the timeout. Returns the device and its last ACK.
async fn authenticate<S, M, R>(
    ws: &mut S,
    shared: &Arc<Shared<M, R>>,
    channel_binding: &[u8; CHANNEL_BINDING_LEN],
) -> Res<(DeviceId, u64)>
where
    S: Socket,
    M: Mailbox,
    R: Router,
{
    let cfg = &shared.config;
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce).map_err(|_| Exit::Close(CloseCode::Unavailable, Some(RETRY_MS)))?;
    // The registry's generation when known, else the mailbox's configured one.
    let store_generation = match shared.generation.load(std::sync::atomic::Ordering::Acquire) {
        0 => shared
            .mailbox
            .store_generation()
            .await
            .map_err(|_| Exit::Close(CloseCode::Unavailable, Some(RETRY_MS)))?,
        g => g,
    };
    let version = if shared.mailbox.device_locked() {
        songbird_proto::MAILBOX_VERSION
    } else {
        PROTOCOL_VERSION
    };
    let hello = ServerFrame::Hello(control::Hello {
        nonce: nonce.to_vec(),
        server_time_ms: now_ms(),
        protocol_versions: vec![version],
        store_generation,
        server_name: cfg.server_name.clone(),
    });
    write_frame(ws, &hello, cfg.session.write_timeout()).await?;

    let deadline = Instant::now() + cfg.session.auth_timeout();
    let auth = loop {
        if Instant::now() >= deadline {
            return Err(Exit::Close(CloseCode::AuthTimeout, None));
        }
        let incoming = S::timeout(
            deadline.saturating_duration_since(Instant::now()),
            ws.next(),
        )
        .await;
        if let Ok(Some(Err(e))) = &incoming {
            ws.answer_error(e).await;
        }
        match incoming {
            Err(()) => return Err(Exit::Close(CloseCode::AuthTimeout, None)),
            Ok(Some(Ok(Message::Binary(b)))) => match ClientFrame::decode(&b, &shared.limits) {
                Ok(ClientFrame::Auth(a)) => break a,
                _ => return Err(Exit::Close(CloseCode::ProtocolError, None)),
            },
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {}
            Ok(Some(Ok(Message::Text(_)))) => {
                return Err(Exit::Close(CloseCode::ProtocolError, None));
            }
            Ok(_) => return Err(Exit::Gone),
        }
    };
    let device = match auth.validate() {
        Ok(d) => d,
        Err(songbird_proto::FrameError::Control("auth.protocol_version unsupported")) => {
            return Err(Exit::Close(CloseCode::UnsupportedVersion, None));
        }
        Err(_) => return Err(Exit::Close(CloseCode::ProtocolError, None)),
    };
    if auth.protocol_version != version {
        return Err(Exit::Close(CloseCode::UnsupportedVersion, None));
    }
    let mut transcript = songbird_proto::auth::transcript(
        &cfg.server_name,
        &nonce,
        &device,
        version,
        channel_binding,
    )
    .map_err(|_| Exit::Close(CloseCode::Unavailable, Some(RETRY_MS)))?;
    songbird_proto::auth::bind_mailbox(&mut transcript, &auth, store_generation);
    if !shared
        .directory
        .load()
        .verify(&device, &transcript, &auth.signature)
    {
        return Err(Exit::Close(CloseCode::AuthFailed, None));
    }
    let mailbox_rotated = enroll(shared, &device, &auth, &transcript).await?;
    // The device holds everything up to `last_acked_seq`: treat it as an ACK, so a reconnect
    // after a lost ACK frame still deletes (invariant 3).
    if auth.last_acked_seq > 0 {
        match shared.mailbox.ack_up_to(&device, auth.last_acked_seq).await {
            Ok(()) => {
                shared.metrics.acks.inc();
            }
            Err(_) => {
                shared.metrics.mailbox_errors.inc();
            }
        }
    }
    let ok = ServerFrame::AuthOk(control::AuthOk {
        store_generation,
        resume_after_seq: auth.last_acked_seq,
        mailbox_rotated,
    });
    write_frame(ws, &ok, cfg.session.write_timeout()).await?;
    Ok((device, auth.last_acked_seq))
}

struct Session<M, R> {
    device: DeviceId,
    cursor: Cursor,
    /// Reused encode buffer: frames are split off it, so its capacity is recycled once the
    /// socket released the previous frames.
    buf: BytesMut,
    shared: Arc<Shared<M, R>>,
    sends: Bucket,
    frames: Bucket,
    /// Group sends (shared bodies): their own budget within `sends`.
    group_sends: Bucket,
    ephemerals: Bucket,
    /// A drain failed (store unavailable) and must be retried.
    needs_drain: bool,
    /// Highest `seq` the device acknowledged on this connection (or at `Auth`).
    acked: u64,
    /// Delivery paused because `max_unacked` envelopes are in flight; the next ACK resumes it
    /// with a drain (everything not sent is in the mailbox).
    window_full: bool,
    /// Reused list of a send's recipient devices (no allocation per send).
    scratch: Vec<DeviceId>,
}

impl<M: Mailbox, R: Router> Session<M, R> {
    /// Envelopes that may still be sent before the un-acked window is full (at most
    /// `max_unacked` sent and not acknowledged, like Signal's 256-message window).
    fn room(&self) -> u64 {
        songbird_delivery_rules::window::room(
            self.cursor.last_sent(),
            self.acked,
            self.shared.config.session.max_unacked,
        )
    }

    fn safety_sweep_deadline(&self) -> Instant {
        let base = self.shared.config.session.safety_sweep_secs;
        let base = if self.needs_drain { 1 } else { base };
        // ±20 % jitter so sessions that connected together do not sweep together.
        let jitter = f64::from(getrandom::u32().unwrap_or(0)) / f64::from(u32::MAX);
        let secs = Duration::from_secs(base).as_secs_f64() * (0.8 + 0.4 * jitter);
        Instant::now() + Duration::try_from_secs_f64(secs).unwrap_or(Duration::from_secs(base))
    }

    #[allow(
        clippy::too_many_lines,
        reason = "keep wake priorities and their handling together"
    )]
    async fn live<S>(
        &mut self,
        ws: &mut S,
        mut inbox: songbird_router::Inbox,
        drain: impl Future<Output = bool>,
    ) -> Exit
    where
        S: Socket,
    {
        // Attached above, so the first drain cannot miss an envelope stored meanwhile.
        if let Err(e) = self.drain(ws).await {
            return e;
        }
        // One timer for the whole session, re-armed in place (re-creating it on every wake-up
        // registered a new timer entry each time: 9 % of user CPU in a CPU profile).
        let mut sweep_at = self.safety_sweep_deadline();
        let mut sweep = std::pin::pin!(S::sleep_until(sweep_at));
        // The shutdown and router-signal waits live across iterations too: re-creating them on
        // every wake-up registered and dropped a waiter each time (CPU profile: about 4 % of user
        // CPU at 580,000 messages/s).
        let mut draining = std::pin::pin!(drain);
        let signals = Arc::clone(&inbox.signals);
        let mut notified = std::pin::pin!(signals.notified());
        let write_timeout = self.shared.config.session.write_timeout();
        loop {
            let event = ws
                .wait(
                    async {
                        futures_util::select_biased! {
                            draining = draining.as_mut().fuse() => Wake::Drain(draining),
                            () = notified.as_mut().fuse() => Wake::Signal,
                        }
                    },
                    async {
                        futures_util::select_biased! {
                            first = receive(inbox.live.recv()).fuse() => Wake::Delivery(first),
                            tagged = receive(inbox.ephemeral.recv()).fuse() => Wake::Ephemeral(tagged),
                            () = sweep.as_mut().fuse() => Wake::Sweep,
                        }
                    },
                )
                .await;
            let step: Res = match event {
                Err(Wake::Drain(draining)) => {
                    // Deploy drain: close at a random point in the window so clients do not
                    // reconnect all at once.
                    if draining {
                        let window = self.shared.config.session.drain_window_ms;
                        let at = u64::from(getrandom::u32().unwrap_or(0)) % window.max(1);
                        S::sleep_until(Instant::now() + Duration::from_millis(at)).await;
                    }
                    return Exit::Close(CloseCode::Draining, None);
                }
                Err(Wake::Signal) => {
                    notified.set(signals.notified());
                    if signals.is_replaced() {
                        return Exit::Close(CloseCode::Replaced, None);
                    }
                    if signals.take_lagged() {
                        self.shared.metrics.routes_lagged.inc();
                        self.drain(ws).await
                    } else {
                        Ok(())
                    }
                }
                Ok(msg) => self.on_message(ws, msg).await,
                Err(Wake::Delivery(first)) => {
                    self.on_live(ws, first, &mut inbox.live, write_timeout)
                        .await
                }
                Err(Wake::Ephemeral(tagged)) => {
                    // The class the server wrote; anything else is dropped.
                    let frame = match class::untag(&tagged) {
                        Some((class::EPHEMERAL, payload)) => ServerFrame::Ephemeral { payload },
                        Some((class::ATTENTION, payload)) => ServerFrame::Attention { payload },
                        _ => continue,
                    };
                    frame.encode(&mut self.buf);
                    let b = self.buf.split().freeze();
                    self.send_now(ws, b, write_timeout).await
                }
                Err(Wake::Sweep) => {
                    sweep_at = self.safety_sweep_deadline();
                    sweep.set(S::sleep_until(sweep_at));
                    self.drain(ws).await
                }
            };
            if let Err(e) = step {
                return e;
            }
            if self.needs_drain {
                let soon = self.safety_sweep_deadline();
                if soon < sweep_at {
                    sweep_at = soon;
                    sweep.set(S::sleep_until(soon));
                }
            }
        }
    }

    async fn on_message<S: Socket>(
        &mut self,
        ws: &mut S,
        msg: Option<sockudo_ws::Result<Message>>,
    ) -> Res {
        if let Some(Err(e)) = &msg {
            ws.answer_error(e).await;
        }
        match msg {
            Some(Ok(Message::Binary(b))) => self.on_frame(ws, &b).await,
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => Ok(()),
            Some(Ok(Message::Text(_))) => Err(Exit::Close(CloseCode::ProtocolError, None)),
            Some(Err(e))
                if e.is_protocol_error()
                    || matches!(
                        e,
                        sockudo_ws::Error::MessageTooLarge | sockudo_ws::Error::FrameTooLarge
                    ) =>
            {
                // The WebSocket layer already failed the connection.
                self.shared.metrics.protocol_errors.inc();
                Err(Exit::Gone)
            }
            // Peer close, transport error, or idle/heartbeat timeout: the stream has
            // already answered or ended the connection.
            _ => Err(Exit::Gone),
        }
    }

    /// Writes up to [`LIVE_BATCH`] queued notifications, then flushes once; a gap switches to a
    /// mailbox drain.
    async fn on_live<S>(
        &mut self,
        ws: &mut S,
        first: Live,
        rx: &mut songbird_router::Lane<Live>,
        write_timeout: Duration,
    ) -> Res
    where
        S: Socket,
    {
        let mut n = 0;
        let mut next = Some(first);
        while let Some(l) = next {
            if l.seq > self.cursor.last_sent() && self.room() == 0 {
                // Window full: stop here; this and the rest are in the mailbox and are drained
                // when the device acknowledges.
                self.window_full = true;
                self.shared.metrics.window_full.inc();
                break;
            }
            if l.envelope.is_empty() && self.shared.mailbox.device_locked() {
                Self::flush(ws, write_timeout).await?;
                return self.drain(ws).await;
            }
            match self.cursor.on_live(l.seq) {
                LiveAction::Send => {
                    self.queue_deliver(ws, l.seq, &l.envelope).await?;
                    self.shared.metrics.delivered_live.inc();
                }
                LiveAction::Duplicate => {
                    self.shared.metrics.live_duplicates.inc();
                }
                // Everything queued is in the mailbox too; the drain sends it in order.
                LiveAction::Gap => return self.drain(ws).await,
            }
            n += 1;
            next = if n < LIVE_BATCH {
                rx.try_recv().ok()
            } else {
                None
            };
        }
        Self::flush(ws, write_timeout).await
    }

    /// Queues a `Deliver` frame (written at the next flush or when the buffer fills).
    async fn queue_deliver<S>(&mut self, ws: &mut S, seq: u64, envelope: &[u8]) -> Res
    where
        S: Socket,
    {
        let timeout = self.shared.config.session.write_timeout();
        match S::timeout(timeout, ws.deliver(&mut self.buf, seq, envelope)).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) => Err(Exit::Gone),
            Err(()) => Err(Exit::Close(CloseCode::SlowConsumer, Some(RETRY_MS))),
        }
    }

    async fn flush<S>(ws: &mut S, timeout: Duration) -> Res
    where
        S: Socket,
    {
        match S::timeout(timeout, ws.flush()).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) => Err(Exit::Gone),
            Err(()) => Err(Exit::Close(CloseCode::SlowConsumer, Some(RETRY_MS))),
        }
    }

    async fn send_now<S>(&mut self, ws: &mut S, b: Bytes, timeout: Duration) -> Res
    where
        S: Socket,
    {
        let w = async {
            ws.feed(Message::Binary(b)).await?;
            ws.flush().await
        };
        match S::timeout(timeout, w).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) => Err(Exit::Gone),
            Err(()) => Err(Exit::Close(CloseCode::SlowConsumer, Some(RETRY_MS))),
        }
    }

    /// Sends everything in the mailbox after the cursor, page by page.
    async fn drain<S>(&mut self, ws: &mut S) -> Res
    where
        S: Socket,
    {
        self.shared.metrics.drains.inc();
        let page = u64::try_from(self.shared.config.session.drain_page).unwrap_or(u64::MAX);
        let timeout = self.shared.config.session.write_timeout();
        loop {
            let room = self.room();
            if room == 0 {
                self.window_full = true;
                self.shared.metrics.window_full.inc();
                return Ok(());
            }
            let limit = usize::try_from(page.min(room)).unwrap_or(usize::MAX);
            let device = self.device;
            let after = self.cursor.last_sent();
            let Ok(batch) = self
                .shared
                .mailbox
                .delivery_page(&device, after, limit)
                .await
            else {
                // Keep the socket open; retry on a short timer ("SurrealDB unavailable" row of
                // the failure matrix).
                self.shared.metrics.mailbox_errors.inc();
                self.needs_drain = true;
                return Ok(());
            };
            let n = batch.len();
            for s in batch {
                if self.cursor.on_drained(s.seq) {
                    if self.shared.mailbox.device_locked() {
                        let frame = ServerFrame::LockedDeliver {
                            seq: s.seq,
                            packet: s.envelope.clone(),
                        };
                        frame.encode(&mut self.buf);
                        let msg = Message::Binary(self.buf.split().freeze());
                        S::timeout(self.shared.config.session.write_timeout(), ws.feed(msg))
                            .await
                            .map_err(|()| Exit::Close(CloseCode::SlowConsumer, Some(RETRY_MS)))?
                            .map_err(|_| Exit::Gone)?;
                    } else {
                        self.queue_deliver(ws, s.seq, &s.envelope).await?;
                    }
                    self.shared.metrics.delivered_drained.inc();
                }
            }
            Self::flush(ws, timeout).await?;
            if n < limit {
                self.needs_drain = false;
                return Ok(());
            }
        }
    }

    async fn on_frame<S>(&mut self, ws: &mut S, b: &Bytes) -> Res
    where
        S: Socket,
    {
        let now = Instant::now();
        if let Err(wait) = self.frames.take(now) {
            let ms = u32::try_from(wait.as_millis())
                .unwrap_or(u32::MAX)
                .max(RETRY_MS);
            return Err(Exit::Close(CloseCode::RateLimited, Some(ms)));
        }
        let frame = ClientFrame::decode(b, &self.shared.limits)
            .map_err(|_| Exit::Close(CloseCode::ProtocolError, None))?;
        match frame {
            ClientFrame::Send(s) => self.on_send(ws, s, now).await,
            ClientFrame::Ack { up_to_seq } => {
                if !self.cursor.ack_allowed(up_to_seq) {
                    return Err(Exit::Close(CloseCode::ProtocolError, None));
                }
                // Advance the mailbox cursor only after validating the cumulative ACK.
                let device = self.device;
                match self.shared.mailbox.ack_up_to(&device, up_to_seq).await {
                    Ok(()) => {
                        self.shared.metrics.acks.inc();
                    }
                    Err(_) => {
                        // Not fatal: the next ACK or reconnect (Auth.last_acked_seq) repeats it.
                        self.shared.metrics.mailbox_errors.inc();
                    }
                }
                self.acked = self.acked.max(up_to_seq);
                if self.window_full && self.room() > 0 {
                    self.window_full = false;
                    return self.drain(ws).await;
                }
                Ok(())
            }
            ClientFrame::Ephemeral { to, payload } => {
                let m = &self.shared.metrics;
                if self.ephemerals.take(now).is_err() {
                    m.ephemeral_dropped.inc();
                } else if self
                    .shared
                    .router
                    .route_ephemeral(&to, class::tag(class::EPHEMERAL, &payload))
                    .await
                    == Routed::Queued
                {
                    m.ephemeral_routed.inc();
                } else {
                    m.ephemeral_dropped.inc();
                }
                Ok(())
            }
            ClientFrame::Attention { to, payload } => {
                self.attention(to, payload, now).await;
                Ok(())
            }
            ClientFrame::Auth(_) => Err(Exit::Close(CloseCode::ProtocolError, None)),
        }
    }

    /// An attention event (a nudge): the connection's ephemeral bucket, then
    /// the cluster-wide budgets per (sender, recipient) account pair and per sender, and the
    /// recipient's blocks. Dropped silently otherwise, like any ephemeral event: the sender
    /// learns nothing about the recipient. Fails closed without the gate.
    async fn attention(&mut self, to: DeviceId, payload: Bytes, now: Instant) {
        let m = &self.shared.metrics;
        if self.ephemerals.take(now).is_err() {
            m.attention_dropped.inc();
            return;
        }
        let accounts = {
            let dir = self.shared.directory.load();
            dir.listed_account(&self.device)
                .zip(dir.listed_account(&to))
        };
        let routed = {
            let admitted = match (accounts, self.shared.policy.gate.as_ref()) {
                (Some((from, dest)), Some(gate)) => {
                    gate.attention(&from, &dest).await == songbird_send::Admit::Allow
                }
                _ => false,
            };
            admitted
                && self
                    .shared
                    .router
                    .route_ephemeral(&to, class::tag(class::ATTENTION, &payload))
                    .await
                    == Routed::Queued
        };
        if routed {
            m.attention_routed.inc();
        } else {
            m.attention_dropped.inc();
        }
    }

    async fn reply<S>(&mut self, ws: &mut S, req_id: u32, status: SendStatus) -> Res
    where
        S: Socket,
    {
        ServerFrame::SendResult { req_id, status }.encode(&mut self.buf);
        let b = self.buf.split().freeze();
        let t = self.shared.config.session.write_timeout();
        self.send_now(ws, b, t).await
    }

    /// Store on the current executor. Flush acceptance while routing to peers.
    async fn on_send<S>(&mut self, ws: &mut S, mut s: SendFrame, now: Instant) -> Res
    where
        S: Socket,
    {
        let group = matches!(s.payload, frame::SendPayload::Shared { .. });
        if let Err(wait) = self.sends.take(now).and_then(|()| {
            if group {
                self.group_sends.take(now)
            } else {
                Ok(())
            }
        }) {
            let ms = u32::try_from(wait.as_millis()).unwrap_or(u32::MAX).max(1);
            // The path counts its own refusals; this one is the session's.
            self.shared.metrics.sends_rejected.inc();
            let status = SendStatus::Rejected {
                reason: RejectReason::RateLimited,
                retry_after_ms: ms,
            };
            return self.reply(ws, s.req_id, status).await;
        }
        // Borrows only (no `Arc` clone: a shared reference count touched by every core on every
        // send would be a contended cache line).
        let path = self.shared.send_path();
        // Invariant 1: store first; only then acknowledge and route.
        let outcome = match path
            .store(&self.device, &mut s, now, &mut self.scratch)
            .await
        {
            Ok(o) => o,
            Err(status) => return self.reply(ws, s.req_id, status).await,
        };
        frame::encode_send_accepted(&mut self.buf, s.req_id);
        let ack = self.buf.split().freeze();
        let t = self.shared.config.session.write_timeout();
        match S::timeout(t, ws.feed(Message::Binary(ack))).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => return Err(Exit::Gone),
            Err(()) => return Err(Exit::Close(CloseCode::SlowConsumer, Some(RETRY_MS))),
        }
        // Route even if the flush fails.
        let (sent, ()) = futures_util::future::join(
            Self::flush(ws, t),
            path.route(s.payload, outcome.seqs, s.hints.silent),
        )
        .await;
        sent
    }
}
