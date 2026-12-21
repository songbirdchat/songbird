//! One Compio task per connection, from accept through TLS and WebSocket close.
//! The backend SDKs run separately. No Tokio I/O or timers on this socket.
use std::cell::Cell;
use std::io::{self, Read as _, Write as _};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::{Buf as _, Bytes, BytesMut};
use compio::buf::{BufResult, IntoInner as _, IoBuf as _};
use compio::io::{AsyncRead as _, AsyncWriteExt as _};
use compio::net::{TcpListener, TcpStream};
use compio::runtime::{Runtime, spawn};
use compio::time::timeout;
use futures_util::stream::{self, FuturesUnordered, Stream, StreamExt as _};
use rustls::{ServerConfig, ServerConnection};
use sockudo_ws::{Message, Role, error::CloseReason, protocol::Protocol};
use songbird_mailbox::Mailbox;
use songbird_proto::auth::{CHANNEL_BINDING_LEN, EXPORTER_LABEL, NO_CHANNEL_BINDING};
use songbird_router::Router;
use tokio::sync::watch;

use crate::{
    Shared, server,
    ws::{self, Socket},
};

/// Run on a dedicated worker with the backend runtime handle entered.
///
/// # Errors
/// Returns an error if Compio cannot start or register the listener.
pub fn serve<M: Mailbox, R: Router>(
    listener: std::net::TcpListener,
    tls: Option<Arc<ServerConfig>>,
    shared: Arc<Shared<M, R>>,
    mut stop: watch::Receiver<bool>,
    core: songbird_runtime::Core,
    ready: impl FnOnce(),
) -> io::Result<()> {
    let runtime = Runtime::new()?;
    // A polling fallback would silently invalidate the Linux comparison.
    #[cfg(all(feature = "compio-uring", target_os = "linux"))]
    if !runtime.driver_type().is_iouring() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "io_uring unavailable",
        ));
    }
    tracing::info!(driver = ?runtime.driver_type(), "Compio worker ready to bind");
    runtime.block_on(async move {
        let listener = TcpListener::from_std(listener)?;
        ready();
        let mut accepts = server::accept_bucket(&shared.config.session, core.count);
        let mut connections = FuturesUnordered::new();
        let (drain_tx, drain) = watch::channel(false);
        let expiry = compio::time::sleep(Duration::ZERO);
        tokio::pin!(expiry);
        // Keep the submitted accept alive when a timer or another connection wins.
        'serving: loop {
            let accept = listener.accept();
            tokio::pin!(accept);
            let accepted = loop {
                tokio::select! {
                    _ = stop.wait_for(|x| *x) => break 'serving,
                    () = &mut expiry, if core.index == 0 => {
                        expiry.set(compio::time::sleep(Duration::from_hours(1)));
                        if shared.mailbox.expire_older_than(songbird_mailbox::MAX_ENVELOPE_AGE).await.is_err() {
                            shared.metrics.mailbox_errors.inc();
                        }
                    }
                    _ = connections.next(), if !connections.is_empty() => {}
                    result = &mut accept => break result,
                }
            };
            let Ok((tcp, _)) = accepted else {
                compio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            let refuse = server::admission(&mut accepts, &shared);
            let _ = tcp.set_nodelay(true);
            connections.push(spawn(connection(
                tcp, tls.clone(), shared.clone(), drain.clone(), refuse,
            )));
        }
        drop(listener);
        let _ = drain_tx.send(true);
        while connections.next().await.is_some() {}
        Ok(())
    })
}

async fn connection<M: Mailbox, R: Router>(
    tcp: TcpStream,
    tls: Option<Arc<ServerConfig>>,
    shared: Arc<Shared<M, R>>,
    drain: watch::Receiver<bool>,
    refuse: Option<Duration>,
) {
    let budget = shared.config.session.handshake_timeout();
    let cfg = ws::ws_config(&shared.config.session, shared.limits.max_message_bytes());
    let Ok(tls) = tls.map(ServerConnection::new).transpose() else {
        shared.metrics.handshake_failures.inc();
        return;
    };
    let mut socket = Connection::new(&tcp, tls, cfg);
    let Ok(Ok(binding)) = timeout(budget, socket.handshake()).await else {
        shared.metrics.handshake_failures.inc();
        return;
    };
    if !matches!(
        timeout(budget, socket.upgrade(ws::SONGBIRD)).await,
        Ok(Ok(()))
    ) {
        shared.metrics.handshake_failures.inc();
        return;
    }
    server::connected(socket, shared, drain, refuse, binding).await;
}

// A pending read owns its buffer. Keep the operation in a pinned stream,
// independent of the lifetime of a single select branch. No reader task,
// channel, per-frame future allocation or speculative read-ahead.
type ReadResult = BufResult<usize, BytesMut>;
struct Reads {
    slot: Rc<Cell<(BytesMut, usize)>>,
    stream: Pin<Box<dyn Stream<Item = ReadResult>>>,
    submitted: bool,
}

impl Reads {
    fn new(tcp: TcpStream) -> Self {
        let slot = Rc::new(Cell::new((BytesMut::new(), 0)));
        let stream = stream::unfold((tcp, slot.clone()), |(mut tcp, slot)| async move {
            let (mut buf, room) = slot.take();
            buf.reserve(room);
            let start = buf.len();
            let BufResult(result, buf) = tcp.read(buf.slice(start..start + room)).await;
            Some((BufResult(result, buf.into_inner()), (tcp, slot)))
        });
        Self {
            slot,
            stream: Box::pin(stream),
            submitted: false,
        }
    }

    async fn append(&mut self, buf: &mut BytesMut, room: usize) -> io::Result<()> {
        if !self.submitted {
            self.slot.set((std::mem::take(buf), room));
            self.submitted = true;
        }
        let Some(BufResult(result, bytes)) = self.stream.next().await else {
            return Err(io::ErrorKind::UnexpectedEof.into());
        };
        self.submitted = false;
        *buf = bytes;
        if result? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    }
}

struct Tls {
    session: ServerConnection,
    input: BytesMut,
    output: Vec<u8>,
    eof: bool,
}

impl Tls {
    fn receive(&mut self, plain: &mut BytesMut) -> io::Result<()> {
        let mut bytes = &self.input[..];
        while !bytes.is_empty() {
            if self.session.read_tls(&mut bytes)? == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let state = self
                .session
                .process_new_packets()
                .map_err(|_| io::ErrorKind::InvalidData)?;
            self.eof |= state.peer_has_closed();
            let len = plain.len();
            plain.resize(len + state.plaintext_bytes_to_read(), 0);
            self.session
                .reader()
                .read_exact(plain.split_at_mut(len).1)?;
        }
        self.input.clear();
        Ok(())
    }

    async fn write_records(&mut self, mut tcp: &TcpStream) -> io::Result<()> {
        while self.session.wants_write() {
            if self.session.write_tls(&mut self.output)? == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
        }
        if !self.output.is_empty() {
            let BufResult(result, mut buf) = tcp.write_all(std::mem::take(&mut self.output)).await;
            result?;
            buf.clear();
            self.output = buf;
        }
        Ok(())
    }
}

struct Connection<'a> {
    tcp: &'a TcpStream,
    reads: Reads,
    tls: Option<Box<Tls>>,
    protocol: Protocol,
    cfg: sockudo_ws::Config,
    input: BytesMut,
    out: BytesMut,
    pending: Vec<Message>,
    error: Option<sockudo_ws::Error>,
    last_input: Instant,
    ping: Option<(Bytes, Instant)>,
    closing: bool,
    writing: bool,
}

impl<'a> Connection<'a> {
    fn new(tcp: &'a TcpStream, tls: Option<ServerConnection>, cfg: sockudo_ws::Config) -> Self {
        Self {
            tcp,
            reads: Reads::new(tcp.clone()),
            tls: tls.map(|session| {
                Box::new(Tls {
                    session,
                    input: BytesMut::new(),
                    output: Vec::new(),
                    eof: false,
                })
            }),
            protocol: Protocol::new(Role::Server, cfg.max_frame_size, cfg.max_message_size),
            input: BytesMut::with_capacity(cfg.read_buffer_size),
            out: BytesMut::with_capacity(cfg.write_buffer_size),
            cfg,
            pending: Vec::new(),
            error: None,
            last_input: Instant::now(),
            ping: None,
            closing: false,
            writing: false,
        }
    }

    async fn read_more(&mut self, room: usize) -> io::Result<()> {
        if let Some(tls) = &mut self.tls {
            if tls.eof {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.reads.append(&mut tls.input, room).await?;
            tls.receive(&mut self.input)
        } else {
            self.reads.append(&mut self.input, room).await
        }
    }

    async fn handshake(&mut self) -> io::Result<[u8; CHANNEL_BINDING_LEN]> {
        let Some(tls) = &mut self.tls else {
            return Ok(NO_CHANNEL_BINDING);
        };
        while tls.session.is_handshaking() {
            self.reads.append(&mut tls.input, 16384).await?;
            tls.receive(&mut self.input)?;
            tls.write_records(self.tcp).await?;
        }
        tls.session
            .export_keying_material([0; CHANNEL_BINDING_LEN], EXPORTER_LABEL, None)
            .map_err(|_| io::ErrorKind::InvalidData.into())
    }

    async fn upgrade(&mut self, policy: ws::Policy) -> Result<(), ws::UpgradeError> {
        loop {
            // A TLS record may include frames beyond the header limit.
            match ws::parse_upgrade(&self.input, policy) {
                Ok(None) => self
                    .read_more(ws::MAX_REQUEST_BYTES + 1 - self.input.len())
                    .await
                    .map_err(|_| ws::UpgradeError::Io)?,
                Err(code) => {
                    self.out.extend_from_slice(ws::status_line(code));
                    self.out
                        .extend_from_slice(b"Connection: close\r\nContent-Length: 0\r\n\r\n");
                    let _ = self.write().await;
                    return Err(ws::UpgradeError::Rejected(code));
                }
                Ok(Some((response, consumed))) => {
                    self.input.advance(consumed);
                    self.out.extend_from_slice(&response);
                    self.write().await.map_err(|_| ws::UpgradeError::Io)?;
                    self.last_input = Instant::now();
                    return Ok(());
                }
            }
        }
    }

    async fn write(&mut self) -> io::Result<()> {
        // A timeout may leave a partially written frame. Never send another
        // frame or reuse the TLS state if that operation was cancelled.
        if self.writing {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        self.writing = true;
        if let Some(tls) = &mut self.tls {
            // Stay below rustls's buffer limit even for a large catch-up batch.
            for chunk in self.out.chunks(16384) {
                tls.session.writer().write_all(chunk)?;
                tls.write_records(self.tcp).await?;
            }
            if self.closing {
                tls.session.send_close_notify();
            }
            tls.write_records(self.tcp).await?;
            self.out.clear();
        } else if !self.out.is_empty() {
            let BufResult(result, mut buf) =
                self.tcp.write_all(std::mem::take(&mut self.out)).await;
            result?;
            buf.clear();
            self.out = buf;
        }
        self.writing = false;
        Ok(())
    }
    fn queue_close(&mut self, code: u16, reason: &str) -> sockudo_ws::Result<()> {
        self.closing = true;
        self.protocol.encode_message(
            &Message::Close(Some(CloseReason::new(code, reason))),
            &mut self.out,
        )
    }

    fn deadline(&self) -> Instant {
        let idle = self.last_input + Duration::from_secs(self.cfg.idle_timeout.into());
        if let Some((_, due)) = self.ping {
            return idle.min(due);
        }
        if self.cfg.auto_ping && self.cfg.ping_interval != 0 {
            return idle.min(self.last_input + Duration::from_secs(self.cfg.ping_interval.into()));
        }
        idle
    }

    fn heartbeat(&mut self, now: Instant) -> sockudo_ws::Result<Message> {
        if self.ping.is_some() {
            let code = self.cfg.pong_timeout_close_code;
            let reason = self.cfg.pong_timeout_close_reason.clone();
            self.queue_close(code, &reason)?;
            return Err(sockudo_ws::Error::HeartbeatTimeout);
        }
        if now.duration_since(self.last_input) >= Duration::from_secs(self.cfg.idle_timeout.into())
        {
            self.queue_close(1001, "idle timeout")?;
            return Err(sockudo_ws::Error::IdleTimeout);
        }
        let nonce = getrandom::u64().map_err(|_| sockudo_ws::Error::ConnectionClosed)?;
        let payload = Bytes::copy_from_slice(&nonce.to_be_bytes());
        self.ping = Some((
            payload.clone(),
            now + Duration::from_secs(self.cfg.pong_timeout.into()),
        ));
        let ping = Message::Ping(payload);
        self.protocol.encode_message(&ping, &mut self.out)?;
        // Hand control back to the session to flush outside its read select.
        Ok(ping)
    }

    fn received(&mut self, message: Message) -> Message {
        self.last_input = Instant::now();
        match &message {
            Message::Ping(data) => self.protocol.encode_pong(data, &mut self.out),
            Message::Pong(data) if self.ping.as_ref().is_some_and(|(key, _)| key == data) => {
                self.ping = None;
            }
            Message::Close(_) => {
                self.closing = true;
                self.protocol.encode_close_response(&mut self.out);
            }
            _ => {}
        }
        message
    }
}

impl Socket for Connection<'_> {
    async fn sleep_until(at: Instant) {
        compio::time::sleep_until(at).await;
    }

    async fn timeout<F: Future>(duration: Duration, work: F) -> Result<F::Output, ()> {
        timeout(duration, work).await.map_err(|_| ())
    }

    async fn next(&mut self) -> Option<sockudo_ws::Result<Message>> {
        while !self.closing {
            if let Some(msg) = self.pending.pop() {
                return Some(Ok(self.received(msg)));
            }
            if let Some(error) = self.error.take() {
                let code = match error {
                    sockudo_ws::Error::MessageTooLarge | sockudo_ws::Error::FrameTooLarge => 1009,
                    sockudo_ws::Error::InvalidUtf8 => 1007,
                    _ => 1002,
                };
                let _ = self.queue_close(code, "");
                return Some(Err(error));
            }
            let deadline = self.deadline();
            let now = Instant::now();
            if now >= deadline {
                return Some(self.heartbeat(now));
            }
            if !self.input.is_empty() {
                let before = self.input.len();
                self.error = self
                    .protocol
                    .process_into(&mut self.input, &mut self.pending)
                    .err();
                if before != self.input.len() {
                    self.last_input = Instant::now();
                }
                if !self.pending.is_empty() || self.error.is_some() {
                    self.pending.reverse();
                    continue;
                }
            }
            let room = self.cfg.read_buffer_size.clamp(1024, 16384);
            match compio::time::timeout_at(self.deadline(), self.read_more(room)).await {
                Err(_) | Ok(Ok(())) => {}
                Ok(Err(_)) => return None,
            }
        }
        None
    }

    fn needs_flush(&self) -> bool {
        !self.out.is_empty()
            || self
                .tls
                .as_ref()
                .is_some_and(|tls| tls.session.wants_write())
    }

    async fn feed(&mut self, msg: Message) -> sockudo_ws::Result<()> {
        self.protocol.encode_message(&msg, &mut self.out)?;
        if self.out.len() >= self.cfg.write_buffer_size {
            self.write().await?;
        }
        Ok(())
    }

    async fn flush(&mut self) -> sockudo_ws::Result<()> {
        self.write().await?;
        Ok(())
    }

    async fn close(&mut self, code: u16, reason: &str) -> sockudo_ws::Result<()> {
        self.queue_close(code, reason)?;
        self.flush().await
    }
}
/// Run the conformance harness on the same socket, codec and deadlines
/// as the delivery worker, allowing arbitrary paths and echoing text.
#[doc(hidden)]
pub async fn echo(tcp: TcpStream, max: usize) {
    let _ = tcp.set_nodelay(true);
    let session = crate::config::SessionConfig::default();
    let mut socket = Connection::new(&tcp, None, ws::ws_config(&session, max));
    let policy = ws::Policy {
        path: None,
        protocol: None,
    };
    if !matches!(
        timeout(session.handshake_timeout(), socket.upgrade(policy)).await,
        Ok(Ok(()))
    ) {
        return;
    }
    while let Some(incoming) = socket.next().await {
        let reply = async {
            if let Ok(msg @ (Message::Text(_) | Message::Binary(_))) = incoming {
                socket.feed(msg).await?;
            }
            socket.flush().await
        };
        if !matches!(timeout(session.write_timeout(), reply).await, Ok(Ok(()))) {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SessionConfig;
    use compio::io::AsyncReadExt as _;

    async fn pair() -> (TcpStream, TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let c = TcpStream::connect(l.local_addr().unwrap()).await.unwrap();
        (l.accept().await.unwrap().0, c)
    }

    async fn send(mut c: &TcpStream, data: &[u8]) {
        c.write_all(data.to_vec()).await.0.unwrap();
    }

    async fn expect(mut c: &TcpStream, data: &[u8]) {
        let BufResult(result, bytes) = c.read_exact(Vec::with_capacity(data.len())).await;
        result.unwrap();
        assert_eq!(bytes, data);
    }

    #[test]
    fn only_a_matching_pong_clears_the_heartbeat_deadline() {
        Runtime::new().unwrap().block_on(async {
            let (server, _peer) = pair().await;
            let cfg = ws::ws_config(&SessionConfig::default(), 1024);
            let mut socket = Connection::new(&server, None, cfg);
            let now = Instant::now();
            let Message::Ping(payload) = socket.heartbeat(now).unwrap() else {
                unreachable!()
            };
            let due = socket.deadline();
            socket.received(Message::Pong(Bytes::new()));
            assert_eq!(socket.deadline(), due);
            socket.received(Message::Pong(payload));
            assert!(socket.ping.is_none());
            socket.heartbeat(now).unwrap();
            assert!(matches!(
                socket.heartbeat(socket.deadline()),
                Err(sockudo_ws::Error::HeartbeatTimeout)
            ));
            assert!(socket.closing);
        });
    }

    #[test]
    fn frames_before_a_protocol_error_are_delivered_then_the_socket_closes() {
        Runtime::new().unwrap().block_on(async {
            timeout(Duration::from_secs(3), async {
                let (server, client) = pair().await;
                let cfg = ws::ws_config(&SessionConfig::default(), 1024);
                let mut socket = Connection::new(&server, None, cfg);
                // One fragmented binary message, then an oversized frame header.
                send(&client, &[2,129,1,2,3,4,43, 128,129,1,2,3,4,44, 130,254,4,1,1,2,3,4]).await;
                assert!(matches!(socket.next().await, Some(Ok(Message::Binary(data))) if data.as_ref() == [42,45]));
                assert!(matches!(socket.next().await, Some(Err(sockudo_ws::Error::FrameTooLarge | sockudo_ws::Error::MessageTooLarge))));
                socket.flush().await.unwrap();
                expect(&client, &[0x88, 2, 3, 241]).await;
                assert!(socket.next().await.is_none());
            }).await.unwrap();
        });
    }

    #[test]
    fn outbound_delivery_does_not_cancel_a_partial_inbound_frame() {
        Runtime::new().unwrap().block_on(async {
            timeout(Duration::from_secs(3), async {
                let (server, client) = pair().await;
                let cfg = ws::ws_config(&SessionConfig::default(), 1024);
                let mut socket = Connection::new(&server, None, cfg);
                send(&client, &[0x82, 0x81, 1]).await;
                assert!(timeout(Duration::from_millis(20), socket.next()).await.is_err());
                for payload in [b"x", b"y"] {
                    socket.feed(Message::Binary(Bytes::from_static(payload))).await.unwrap();
                }
                assert_eq!(socket.out.len(), 6);
                socket.flush().await.unwrap();
                expect(&client, &[0x82, 1, b'x', 0x82, 1, b'y']).await;
                send(&client, &[2, 3, 4, 43]).await;
                assert!(matches!(socket.next().await, Some(Ok(Message::Binary(b))) if b.as_ref() == [42]));
                socket.close(4200, "").await.unwrap();
                expect(&client, &[0x88, 2, 0x10, 0x68]).await;
            }).await.unwrap();
        });
    }

    #[test]
    fn upgrade_limit_counts_headers_only() {
        Runtime::new().unwrap().block_on(async {
            let (server, _peer) = pair().await;
            let cfg = ws::ws_config(&SessionConfig::default(), 16384);
            let mut socket = Connection::new(&server, None, cfg);
            // A single decrypted record can contain the headers and a full frame.
            socket.input.extend_from_slice(b"GET /v1/ws HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: songbird.v1\r\n\r\n");
            socket.input.extend_from_slice(&[0x82, 0xfe, 0x20, 0, 1, 2, 3, 4]);
            socket.input.extend_from_slice(&[0; 8192]);
            socket.upgrade(ws::SONGBIRD).await.unwrap();
            assert!(matches!(socket.next().await, Some(Ok(Message::Binary(data))) if data.len() == 8192));
            let mut oversized = b"GET /v1/ws HTTP/1.1\r\nHost: ".to_vec();
            oversized.resize(ws::MAX_REQUEST_BYTES + 1, b'a');
            assert_eq!(ws::parse_upgrade(&oversized, ws::SONGBIRD), Err(431));
        });
    }

    #[test]
    fn upgrade_preserves_first_frame_and_replies_to_control_frames() {
        Runtime::new().unwrap().block_on(async {
            timeout(Duration::from_secs(3), async {
                let (server, client) = pair().await;
                let mut socket = Connection::new(&server, None, ws::ws_config(&SessionConfig::default(), 1024));
                let mut request = b"GET /v1/ws HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: songbird.v1\r\n\r\n".to_vec();
                request.extend_from_slice(&[0x89,0x81,1,2,3,4,43]);
                send(&client, &request).await;
                socket.upgrade(ws::SONGBIRD).await.unwrap();
                let mut response = Vec::new();
                while !response.ends_with(b"\r\n\r\n") {
                    let BufResult(result, data) = (&client).read(Vec::with_capacity(1024)).await;
                    assert!(result.unwrap() > 0);
                    response.extend(data);
                }
                assert!(response.starts_with(b"HTTP/1.1 101"));
                assert!(matches!(socket.next().await, Some(Ok(Message::Ping(_)))));
                socket.flush().await.unwrap();
                expect(&client,&[0x8a,1,42]).await;
                send(&client,&[0x88,0x82,1,2,3,4,2,234]).await;
                assert!(matches!(socket.next().await, Some(Ok(Message::Close(_)))));
                socket.flush().await.unwrap();
                expect(&client,&[0x88,2,3,232]).await;
            }).await.unwrap();
        });
    }
}
