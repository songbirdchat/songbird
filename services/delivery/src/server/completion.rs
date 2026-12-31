//! Direct delivery on one Compio runtime per listener. The service boundary
//! carries owned requests. Only this worker touches its TLS and WebSocket state.
use super::Services;
use crate::{
    Shared,
    config::SessionConfig,
    handover, session,
    ws::{self, Socket, UpgradeError},
};
use bytes::{Bytes, BytesMut};
use compio::{
    io::compat::AsyncStream,
    net::{TcpListener, TcpStream},
    runtime::{Runtime, spawn},
    time::{sleep_until, timeout},
    tls::{MaybeTlsStream, TlsStream},
};
use futures_util::{AsyncReadExt, AsyncWriteExt, FutureExt, StreamExt, stream::FuturesUnordered};
use sockudo_ws::{Error, Message, Role, error::CloseReason, protocol::Protocol};
use songbird_mailbox::Mailbox;
use songbird_router::Router;
use std::{
    future::pending,
    sync::Arc,
    time::{Duration, Instant},
};

type Transport = MaybeTlsStream<TcpStream>;

// Only this worker submits to its ring. Let the kernel batch completions
// across user-space work without dedicating another thread to SQ polling.
fn runtime() -> std::io::Result<Runtime> {
    #[cfg(target_os = "linux")]
    {
        let mut driver = compio::driver::ProactorBuilder::new();
        driver
            .single_issuer(true)
            .coop_taskrun(true)
            .taskrun_flag(true);
        match Runtime::builder().with_proactor(driver).build() {
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::InvalidInput | std::io::ErrorKind::Unsupported
                ) =>
            {
                tracing::debug!(error = %e, "kernel declined io_uring hints, using default driver settings");
            }
            result => return result,
        }
    }
    Runtime::new()
}

pub(super) fn worker<M: Mailbox, R: Router>(
    listener: std::net::TcpListener,
    tls: Option<Arc<rustls::ServerConfig>>,
    shared: Arc<Shared<M, R>>,
    stop: flume::Receiver<()>,
    core: songbird_runtime::Core,
    ready: impl FnOnce(std::io::Result<()>) -> bool,
    services: Services,
) {
    let start = || {
        let rt = runtime()?;
        listener.set_nonblocking(false)?;
        let listener = rt.enter(|| TcpListener::from_std(listener))?;
        Ok((rt, listener))
    };
    match start() {
        Err(e) => {
            ready(Err(e));
        }
        Ok((rt, listener)) => {
            tracing::info!(driver=?rt.driver_type(),"direct WebSocket worker started");
            if ready(Ok(())) {
                rt.block_on(serve(listener, tls, shared, stop, core, services));
            }
        }
    }
}

async fn serve<M: Mailbox, R: Router>(
    listener: TcpListener,
    tls: Option<Arc<rustls::ServerConfig>>,
    shared: Arc<Shared<M, R>>,
    stop: flume::Receiver<()>,
    core: songbird_runtime::Core,
    services: Services,
) {
    let mut bucket = super::accept_bucket(&shared.config.session, core.count);
    let mut tasks = FuturesUnordered::new();
    let shutdown = stop.recv_async().fuse();
    let mut shutdown = std::pin::pin!(shutdown);
    let sweep = async {
        if core.index != 0 {
            pending::<()>().await;
        }
        loop {
            let expired = services
                .call(shared.clone(), |s| async move {
                    s.mailbox
                        .expire_older_than(songbird_mailbox::MAX_ENVELOPE_AGE)
                        .await
                })
                .await;
            if expired.is_err() {
                shared.metrics.mailbox_errors.inc();
            }
            compio::time::sleep(Duration::from_hours(1)).await;
        }
    }
    .fuse();
    let mut sweep = std::pin::pin!(sweep);
    'accept: loop {
        let mut accepting = std::pin::pin!(listener.accept().fuse());
        let accepted = loop {
            futures_util::select_biased! {
               _ = shutdown => break 'accept,
               () = sweep => break 'accept,
               () = reap(&mut tasks).fuse() => {},
               socket = accepting => break socket,
            }
        };
        let Ok((tcp, _)) = accepted else {
            compio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        let _ = tcp.set_nodelay(true);
        let refuse = super::admission(&mut bucket, &shared);
        tasks.push(spawn(connection(
            tcp,
            tls.clone(),
            shared.clone(),
            stop.clone(),
            refuse,
            services.clone(),
        )));
    }
    drop(listener);
    while tasks.next().await.is_some() {}
}

async fn reap<T: Future>(tasks: &mut FuturesUnordered<T>) {
    if tasks.is_empty() {
        pending::<()>().await;
    }
    tasks.next().await;
}

async fn connection<M: Mailbox, R: Router>(
    tcp: TcpStream,
    tls: Option<Arc<rustls::ServerConfig>>,
    shared: Arc<Shared<M, R>>,
    stop: flume::Receiver<()>,
    refuse: Option<Duration>,
    services: Services,
) {
    let cfg = &shared.config.session;
    let deadline = cfg.handshake_timeout();
    let establish = async {
        let (mut stream, binding) = if let Some(config) = tls {
            let stream = futures_rustls::TlsAcceptor::from(config)
                .accept(Box::pin(AsyncStream::new(tcp)))
                .await
                .map_err(|_| UpgradeError::Io)?;
            let binding = stream
                .get_ref()
                .1
                .export_keying_material(
                    [0u8; songbird_proto::auth::CHANNEL_BINDING_LEN],
                    songbird_proto::auth::EXPORTER_LABEL,
                    None,
                )
                .map_err(|_| UpgradeError::Io)?;
            (Transport::new_tls(TlsStream::from(stream)), binding)
        } else {
            (
                Transport::new_plain(tcp),
                songbird_proto::auth::NO_CHANNEL_BINDING,
            )
        };
        let extra = handshake(&mut stream).await?;
        Ok::<_, UpgradeError>((stream, binding, extra))
    };
    let Ok(Ok((stream, binding, extra))) = timeout(deadline, establish).await else {
        shared.metrics.handshake_failures.inc();
        return;
    };
    let mut socket = Completion::new(stream, extra, cfg, shared.limits.max_message_bytes());
    if let Some(wait) = refuse {
        shared.metrics.connections_refused.inc();
        let ms = u32::try_from(wait.as_millis())
            .unwrap_or(u32::MAX)
            .max(1000);
        let reason = songbird_proto::close::retry_reason(ms);
        let _ = timeout(
            Duration::from_secs(2),
            socket.close(songbird_proto::CloseCode::Overloaded.code(), &reason),
        )
        .await;
        return;
    }
    shared.metrics.connections.inc();
    shared.metrics.connections_open.inc();
    let drain = async {
        let _ = stop.recv_async().await;
        true
    };
    let left = session::run(socket, shared.clone(), drain, services.clone(), binding).await;
    shared.metrics.connections_open.dec();
    if let Some(left) = left
        && shared.push.is_enabled()
    {
        services
            .call(shared, move |s| async move {
                handover::settle_until(&s, left, async {
                    let _ = stop.recv_async().await;
                })
                .await;
            })
            .await;
    }
}

// Bound the header before processing a pipelined frame. No HTTP runtime.
async fn handshake(stream: &mut Transport) -> Result<BytesMut, UpgradeError> {
    let mut buf = vec![0; ws::MAX_REQUEST_BYTES];
    let mut n = 0;
    loop {
        let target = buf.get_mut(n..).ok_or(UpgradeError::Io)?;
        let got = stream.read(target).await.map_err(|_| UpgradeError::Io)?;
        if got == 0 {
            return Err(UpgradeError::Io);
        }
        let start = n.saturating_sub(3);
        n += got;
        let head = buf.get(..n).ok_or(UpgradeError::Io)?;
        // Scan only new bytes plus a possible split terminator. Parse once.
        if n < ws::MAX_REQUEST_BYTES
            && !head
                .get(start..)
                .ok_or(UpgradeError::Io)?
                .windows(4)
                .any(|w| w == b"\r\n\r\n")
        {
            continue;
        }
        let code = match ws::validate_direct(head) {
            Ok(Some((end, key))) => {
                let reply = sockudo_ws::handshake::build_response(
                    &key,
                    Some(songbird_proto::SUBPROTOCOL),
                    None,
                );
                stream
                    .write_all(&reply)
                    .await
                    .map_err(|_| UpgradeError::Io)?;
                stream.flush().await.map_err(|_| UpgradeError::Io)?;
                return Ok(BytesMut::from(head.get(end..).ok_or(UpgradeError::Io)?));
            }
            Ok(None) if n < ws::MAX_REQUEST_BYTES => continue,
            Ok(None) => 431,
            Err(code) => code,
        };
        let status = match code {
            404 => "404 Not Found",
            426 => "426 Upgrade Required\r\nSec-WebSocket-Version: 13",
            431 => "431 Request Header Fields Too Large",
            _ => "400 Bad Request",
        };
        let reply = format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
        let _ = stream.write_all(reply.as_bytes()).await;
        let _ = stream.flush().await;
        return Err(UpgradeError::Rejected(code));
    }
}

struct Completion {
    stream: Transport,
    protocol: Protocol,
    input: BytesMut,
    output: BytesMut,
    scratch: Vec<u8>,
    messages: Vec<Message>,
    failure: Option<Error>,
    writing: bool,
    high_water: usize,
    write_timeout: Duration,
    ping: Duration,
    idle: Duration,
    last: Instant,
    outstanding: Option<(Bytes, Instant)>,
}
impl Completion {
    fn new(stream: Transport, input: BytesMut, cfg: &SessionConfig, max: usize) -> Self {
        Self {
            stream,
            protocol: Protocol::new(Role::Server, max, max),
            input,
            output: BytesMut::with_capacity(cfg.write_buffer_bytes),
            scratch: vec![0; cfg.read_buffer_bytes],
            messages: Vec::new(),
            failure: None,
            writing: false,
            high_water: cfg.write_buffer_bytes,
            write_timeout: cfg.write_timeout(),
            ping: Duration::from_secs(cfg.ping_interval_secs.into()),
            idle: Duration::from_secs(cfg.idle_timeout_secs.into()),
            last: Instant::now(),
            outstanding: None,
        }
    }

    // Only a poll of the persistent Compio stream races outbound work. All
    // completion buffers stay in AsyncStream, including a partial TLS record.
    // Parse, control writes and flushes take place after a winner is chosen.
    async fn receive<T>(
        &mut self,
        control: impl Future<Output = T>,
        data: impl Future<Output = T>,
    ) -> Result<Option<sockudo_ws::Result<Message>>, T> {
        let mut control = std::pin::pin!(control.fuse());
        let mut data = std::pin::pin!(data.fuse());
        loop {
            if (!self.messages.is_empty() || self.failure.is_some() || !self.input.is_empty())
                && let Some(event) = control.as_mut().now_or_never()
            {
                return Err(event);
            }
            if self.messages.is_empty() && self.failure.is_none() && !self.input.is_empty() {
                self.failure = self
                    .protocol
                    .process_into(&mut self.input, &mut self.messages)
                    .err();
                self.messages.reverse();
            }
            if let Some(msg) = self.messages.pop() {
                self.last = Instant::now();
                match &msg {
                    Message::Pong(b)
                        if self.outstanding.as_ref().is_some_and(|(key, _)| key == b) =>
                    {
                        self.outstanding = None;
                    }
                    Message::Ping(b) => self.protocol.encode_pong(b, &mut self.output),
                    Message::Close(_) => self.protocol.encode_close_response(&mut self.output),
                    _ => {}
                }
                if !self.output.is_empty()
                    && !matches!(timeout(self.write_timeout, self.flush()).await, Ok(Ok(())))
                {
                    return Ok(None);
                }
                return Ok(Some(Ok(msg)));
            }
            if let Some(e) = self.failure.take() {
                return Ok(Some(Err(e)));
            }
            let at = self
                .outstanding
                .as_ref()
                .map_or(self.last + self.ping, |(_, until)| {
                    (*until).min(self.last + self.idle)
                });
            let incoming = futures_util::select_biased! {
               event = control => return Err(event),
               () = sleep_until(at).fuse() => None,
               res = self.stream.read(&mut self.scratch).fuse() => Some(res),
               event = data => return Err(event),
            };
            match incoming {
                Some(Ok(0)) => return Ok(None),
                Some(Err(e)) => return Ok(Some(Err(e.into()))),
                Some(Ok(n)) => {
                    let Some(read) = self.scratch.get(..n) else {
                        return Ok(None);
                    };
                    self.input.extend_from_slice(read);
                }
                None => {
                    if self.outstanding.is_some() || self.last.elapsed() >= self.idle {
                        return Ok(Some(Err(Error::HeartbeatTimeout)));
                    }
                    let Ok(value) = getrandom::u64() else {
                        return Ok(None);
                    };
                    let token = Bytes::copy_from_slice(&value.to_be_bytes());
                    let ping = Message::Ping(token.clone());
                    if self
                        .protocol
                        .encode_message(&ping, &mut self.output)
                        .is_err()
                        || !matches!(timeout(self.write_timeout, self.flush()).await, Ok(Ok(())))
                    {
                        return Ok(None);
                    }
                    self.outstanding =
                        Some((token, Instant::now() + self.idle.saturating_sub(self.ping)));
                }
            }
        }
    }
}

impl Socket for Completion {
    async fn sleep_until(at: Instant) {
        sleep_until(at).await;
    }
    async fn timeout<F: Future>(duration: Duration, future: F) -> Result<F::Output, ()> {
        // Most batched writes complete immediately. Register a timer only for
        // a future that returned Pending.
        futures_util::select_biased! {
            result = future.fuse() => Ok(result),
            () = compio::time::sleep(duration).fuse() => Err(()),
        }
    }
    async fn wait<T>(
        &mut self,
        control: impl Future<Output = T>,
        data: impl Future<Output = T>,
    ) -> Result<Option<sockudo_ws::Result<Message>>, T> {
        self.receive(control, data).await
    }
    async fn next(&mut self) -> Option<sockudo_ws::Result<Message>> {
        self.receive(pending::<()>(), pending())
            .await
            .ok()
            .flatten()
    }
    async fn feed(&mut self, msg: Message) -> sockudo_ws::Result<()> {
        self.protocol.encode_message(&msg, &mut self.output)?;
        if self.output.len() >= self.high_water {
            self.flush().await?;
        }
        Ok(())
    }
    async fn deliver(
        &mut self,
        _: &mut BytesMut,
        seq: u64,
        envelope: &[u8],
    ) -> sockudo_ws::Result<()> {
        // Unmasked, uncompressed server frames can be encoded in place in the batch.
        let len = songbird_proto::frame::DELIVER_HEADER_LEN + envelope.len();
        self.output.reserve(len + 10);
        sockudo_ws::frame::encode_frame_header(
            &mut self.output,
            sockudo_ws::frame::OpCode::Binary,
            len,
            true,
            None,
        );
        songbird_proto::frame::encode_deliver(&mut self.output, seq, envelope);
        if self.output.len() >= self.high_water {
            self.flush().await?;
        }
        Ok(())
    }
    async fn flush(&mut self) -> sockudo_ws::Result<()> {
        if self.output.is_empty() {
            return Ok(());
        }
        self.writing = true;
        self.stream.write_all(&self.output).await?;
        self.stream.flush().await?;
        self.output.clear();
        self.writing = false;
        Ok(())
    }
    async fn close(&mut self, code: u16, reason: &str) -> sockudo_ws::Result<()> {
        if self.writing {
            return Err(Error::ConnectionClosed);
        }
        self.protocol.encode_message(
            &Message::Close(Some(CloseReason::new(code, reason))),
            &mut self.output,
        )?;
        self.flush().await?;
        self.stream.close().await?;
        Ok(())
    }
    async fn answer_error(&mut self, error: &Error) {
        if let Some(code) = ws::error_code(error) {
            let _ = timeout(Duration::from_secs(2), self.close(code, "")).await;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "loopback protocol assertions")]
mod tests {
    use super::*;
    use sockudo_ws::frame::{OpCode, encode_frame};

    async fn pair() -> (Transport, Completion) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = Transport::new_plain(
            TcpStream::connect(listener.local_addr().unwrap())
                .await
                .unwrap(),
        );
        let (stream, _) = listener.accept().await.unwrap();
        let server = Completion::new(
            Transport::new_plain(stream),
            BytesMut::new(),
            &SessionConfig::default(),
            64,
        );
        (client, server)
    }

    fn bounded(test: impl Future<Output = ()>) {
        runtime().unwrap().block_on(async {
            timeout(Duration::from_secs(3), test).await.unwrap();
        });
    }

    #[test]
    fn only_a_matching_pong_clears_the_deadline() {
        bounded(async {
            let (mut client, mut server) = pair().await;
            server.ping = Duration::from_secs(1);
            server.last = Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
            assert!(
                server
                    .wait(pending(), compio::time::sleep(Duration::from_millis(20)))
                    .await
                    .is_err()
            );
            let mut ping = [0; 10];
            client.read_exact(&mut ping).await.unwrap();
            let (header, token) = ping.split_at(2);
            assert_eq!(header, [0x89, 8]);
            let mut frames = BytesMut::new();
            for body in [b"wrong".as_slice(), token] {
                encode_frame(&mut frames, OpCode::Pong, body, true, Some([1, 2, 3, 4]));
            }
            client.write_all(&frames).await.unwrap();
            client.flush().await.unwrap();
            assert!(matches!(server.next().await, Some(Ok(Message::Pong(_)))));
            assert!(server.outstanding.is_some());
            assert!(matches!(server.next().await, Some(Ok(Message::Pong(_)))));
            assert!(server.outstanding.is_none());
            server.outstanding = Some((Bytes::new(), Instant::now()));
            assert!(matches!(
                server.next().await,
                Some(Err(Error::HeartbeatTimeout))
            ));
        });
    }

    #[test]
    fn interrupted_read_preserves_frame_and_handles_control_messages() {
        bounded(async {
            let (mut client, mut server) = pair().await;
            let mut frames = BytesMut::new();
            let mask = Some([1, 2, 3, 4]);
            encode_frame(&mut frames, OpCode::Binary, b"preserved", true, mask);
            client.write_all(&frames.split_to(3)).await.unwrap();
            client.flush().await.unwrap();
            assert!(
                server
                    .wait(pending(), compio::time::sleep(Duration::from_millis(10)))
                    .await
                    .is_err()
            );
            encode_frame(&mut frames, OpCode::Ping, b"ok", true, mask);
            client.write_all(&frames).await.unwrap();
            client.flush().await.unwrap();
            assert!(
                matches!(server.next().await, Some(Ok(Message::Binary(data))) if data == b"preserved"[..])
            );
            assert!(matches!(server.next().await, Some(Ok(Message::Ping(_)))));
            let mut reply = [0; 4];
            client.read_exact(&mut reply).await.unwrap();
            assert_eq!(&reply, b"\x8a\x02ok");
            frames.clear();
            encode_frame(&mut frames, OpCode::Binary, &[42; 65], true, mask);
            client.write_all(&frames).await.unwrap();
            client.flush().await.unwrap();
            let error = server.next().await.unwrap().unwrap_err();
            server.answer_error(&error).await;
            client.read_exact(&mut reply).await.unwrap();
            assert_eq!(reply, [0x88, 2, 3, 241]); // 1009
        });
    }
}
