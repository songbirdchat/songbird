//! Compio owns each socket from accept through TLS, upgrade and WebSocket close.
//! A worker enters the backend runtime only for the storage and routing SDKs.
use std::io::{self, BufRead as _, Write as _};
use std::sync::Arc;
use std::time::Duration;

use bytes::{Buf as _, BytesMut};
use compio::buf::{BufResult, IoBuf, IoBufMut};
use compio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use compio::net::{TcpListener, TcpStream};
use compio::runtime::{Runtime, spawn};
use compio::time::timeout;
use futures_util::stream::{FuturesUnordered, StreamExt as _};
use rustls::{ServerConfig, ServerConnection};
use sockudo_ws::{Message, compio::CompioWebSocketStream};
use songbird_mailbox::Mailbox;
use songbird_proto::auth::{CHANNEL_BINDING_LEN, EXPORTER_LABEL, NO_CHANNEL_BINDING};
use songbird_router::Router;
use tokio::sync::watch;

use crate::{Shared, server, ws};

pub(crate) type Socket = CompioWebSocketStream<Transport>;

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
        check_cancellation().await?;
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

// Sockudo's next_or waits for a cancelled read to return its buffer. Some
// optimized builds of compio-runtime 0.12.6 lose the token across crates.
// Fail before advertising readiness instead of stalling outbound deliveries.
async fn check_cancellation() -> io::Result<()> {
    use compio::runtime::{CancelToken, FutureExt as _};
    let token = CancelToken::new();
    if CancelToken::current().with_cancel(token.clone()).await != Some(token) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Compio cancellation unavailable. Build with the workspace release profile.",
        ));
    }
    Ok(())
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
    let mut stream = Transport::plain(tcp, shared.config.session.write_timeout());
    let binding = if let Some(session) = tls {
        let mut tls = Box::new(Tls {
            session,
            input: Vec::with_capacity(16384),
            output: Vec::new(),
        });
        let Ok(Ok(binding)) = timeout(budget, tls.handshake(&mut stream.tcp)).await else {
            shared.metrics.handshake_failures.inc();
            return;
        };
        stream.tls = Some(tls);
        binding
    } else {
        NO_CHANNEL_BINDING
    };
    let Ok(Ok(socket)) = timeout(budget, upgrade(stream, ws::SONGBIRD, cfg)).await else {
        shared.metrics.handshake_failures.inc();
        return;
    };
    server::connected(socket, shared, drain, refuse, binding).await;
}

// Keep rustls accessible for the authentication channel binding. Feed it
// directly from Compio so a cancelled read returns its buffer to next_or.
struct Tls {
    session: ServerConnection,
    input: Vec<u8>,
    output: Vec<u8>,
}

impl Tls {
    async fn handshake(&mut self, tcp: &mut TcpStream) -> io::Result<[u8; CHANNEL_BINDING_LEN]> {
        while self.session.is_handshaking() {
            self.receive(tcp).await?;
            self.write_records(tcp).await?;
        }
        self.session
            .export_keying_material([0; CHANNEL_BINDING_LEN], EXPORTER_LABEL, None)
            .map_err(|_| io::ErrorKind::InvalidData.into())
    }

    async fn receive(&mut self, tcp: &mut TcpStream) -> io::Result<()> {
        self.input.clear();
        let BufResult(result, buf) = tcp.read(std::mem::take(&mut self.input)).await;
        self.input = buf;
        if result? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let mut input = self.input.as_slice();
        while !input.is_empty() {
            if self.session.read_tls(&mut input)? == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.session
                .process_new_packets()
                .map_err(|_| io::ErrorKind::InvalidData)?;
        }
        Ok(())
    }

    async fn write_records(&mut self, tcp: &mut TcpStream) -> io::Result<()> {
        self.output.clear();
        while self.session.wants_write() {
            if self.session.write_tls(&mut self.output)? == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
        }
        if !self.output.is_empty() {
            let mut written = 0;
            while written < self.output.len() {
                let buf = std::mem::take(&mut self.output).slice(written..);
                let BufResult(result, buf) = write_tcp(tcp, buf).await;
                self.output = compio::buf::IntoInner::into_inner(buf);
                match result? {
                    0 => return Err(io::ErrorKind::WriteZero.into()),
                    n => written += n,
                }
            }
        }
        Ok(())
    }

    async fn write(&mut self, tcp: &mut TcpStream, data: &[u8]) -> io::Result<usize> {
        for chunk in data.chunks(16384) {
            self.session.writer().write_all(chunk)?;
            self.write_records(tcp).await?;
        }
        Ok(data.len())
    }
}

pub(crate) struct Transport {
    tcp: TcpStream,
    tls: Option<Box<Tls>>,
    budget: Duration,
    writing: bool,
}

impl Transport {
    fn plain(tcp: TcpStream, budget: Duration) -> Self {
        Self {
            tcp,
            tls: None,
            budget,
            writing: false,
        }
    }
}

impl AsyncRead for Transport {
    async fn read<B: IoBufMut>(&mut self, buf: B) -> BufResult<usize, B> {
        let Some(tls) = &mut self.tls else {
            return self.tcp.read(buf).await;
        };
        loop {
            let mut reader = tls.session.reader();
            match reader.fill_buf() {
                Ok(mut data) => {
                    let result = AsyncRead::read(&mut data, buf).await;
                    if let Ok(n) = result.0 {
                        reader.consume(n);
                    }
                    return result;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return BufResult(Err(e), buf),
            }
            if let Err(e) = tls.receive(&mut self.tcp).await {
                return BufResult(Err(e), buf);
            }
        }
    }
}

// Polling sockets are nonblocking. Most writes can complete immediately,
// without allocating a submission. Completion drivers retain owned writes.
async fn write_tcp<B: IoBuf>(tcp: &mut TcpStream, buf: B) -> BufResult<usize, B> {
    #[cfg(unix)]
    if Runtime::with_current(|rt| rt.driver_type().is_polling()) {
        let fd = match tcp.to_poll_fd() {
            Ok(fd) => fd,
            Err(e) => return BufResult(Err(e), buf),
        };
        let result = std::future::poll_fn(|cx| fd.poll_write(cx, buf.as_init())).await;
        return BufResult(result, buf);
    }
    tcp.write(buf).await
}

impl AsyncWrite for Transport {
    async fn write<B: IoBuf>(&mut self, buf: B) -> BufResult<usize, B> {
        // A cancelled or timed-out partial write makes the socket unusable.
        if self.writing {
            return BufResult(Err(io::ErrorKind::BrokenPipe.into()), buf);
        }
        self.writing = true;
        let result = if let Some(tls) = &mut self.tls {
            let result = timeout(self.budget, tls.write(&mut self.tcp, buf.as_init()))
                .await
                .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()));
            BufResult(result, buf)
        } else {
            write_tcp(&mut self.tcp, buf).await
        };
        self.writing = result.0.is_err();
        result
    }

    async fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush().await
    }

    async fn shutdown(&mut self) -> io::Result<()> {
        if let Some(tls) = &mut self.tls
            && !self.writing
        {
            tls.session.send_close_notify();
            tls.write_records(&mut self.tcp).await?;
        }
        self.tcp.shutdown().await
    }
}

async fn upgrade(
    mut stream: Transport,
    policy: ws::Policy,
    cfg: sockudo_ws::Config,
) -> Result<Socket, ws::UpgradeError> {
    let mut input = BytesMut::with_capacity(ws::MAX_REQUEST_BYTES + 1);
    loop {
        match ws::parse_upgrade(&input, policy) {
            Ok(None) => {
                let BufResult(result, buf) = stream.append(input).await;
                input = buf;
                if !matches!(result, Ok(n) if n > 0) {
                    return Err(ws::UpgradeError::Io);
                }
            }
            Err(code) => {
                let mut out = ws::status_line(code).to_vec();
                out.extend_from_slice(b"Connection: close\r\nContent-Length: 0\r\n\r\n");
                let _ = stream.write_all(out).await;
                let _ = stream.shutdown().await;
                return Err(ws::UpgradeError::Rejected(code));
            }
            Ok(Some((response, consumed))) => {
                stream
                    .write_all(response)
                    .await
                    .0
                    .map_err(|_| ws::UpgradeError::Io)?;
                input.advance(consumed);
                return Ok(Socket::server_with_leftover(
                    stream,
                    cfg,
                    Some(input.freeze()),
                ));
            }
        }
    }
}

// During upgrade/authentication and in the echo handler no outbound mailbox
// can interrupt a receive. Parse one message at a time so a malformed frame
// cannot prevent the reply to its valid predecessor in the same TCP read.
pub(crate) async fn receive(socket: &mut Socket) -> Option<sockudo_ws::Result<Message>> {
    use sockudo_ws::compio::Received;
    socket.next_into(BytesMut::with_capacity).await.map(|item| {
        item.map(|received| match received {
            Received::Binary(buf) => Message::Binary(buf.freeze()),
            Received::Message(msg) => msg,
        })
    })
}

// Sockudo ends the receive stream on a parser error. The server still owes
// the peer an unmasked RFC 6455 Close with the corresponding status.
pub(crate) async fn answer_error(socket: &mut Socket, item: Option<&sockudo_ws::Result<Message>>) {
    use sockudo_ws::Error;
    let Some(Err(error)) = item else { return };
    let code: u16 = match error {
        Error::MessageTooLarge | Error::FrameTooLarge => 1009,
        Error::InvalidUtf8 => 1007,
        Error::InvalidFrame(_) | Error::Protocol(_) | Error::InvalidCloseCode(_) => 1002,
        _ => return,
    };
    let [hi, lo] = code.to_be_bytes();
    let stream = socket.get_mut();
    let _ = timeout(Duration::from_secs(2), async {
        let _ = stream.write_all([0x88, 2, hi, lo]).await;
        let _ = stream.shutdown().await;
    })
    .await;
}

/// Run the conformance suite using the same upgrade, framing and deadlines.
#[doc(hidden)]
pub async fn echo(tcp: TcpStream, max: usize) {
    let _ = tcp.set_nodelay(true);
    let session = crate::config::SessionConfig::default();
    let stream = Transport::plain(tcp, session.write_timeout());
    let policy = ws::Policy {
        path: None,
        protocol: None,
    };
    let Ok(Ok(mut socket)) = timeout(
        session.handshake_timeout(),
        upgrade(stream, policy, ws::ws_config(&session, max)),
    )
    .await
    else {
        return;
    };
    loop {
        let item = receive(&mut socket).await;
        answer_error(&mut socket, item.as_ref()).await;
        match item {
            Some(Ok(msg @ (Message::Text(_) | Message::Binary(_)))) => {
                if !matches!(
                    timeout(session.write_timeout(), socket.send(msg)).await,
                    Ok(Ok(()))
                ) {
                    return;
                }
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            _ => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SessionConfig;
    use bytes::Bytes;
    use sockudo_ws::compio::NextOr;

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
            let (server, client) = pair().await;
            let cfg = SessionConfig {
                ping_interval_secs: 1,
                idle_timeout_secs: 3,
                ..Default::default()
            };
            let mut socket = raw(server, &cfg, 1024);
            let peer = async {
                let mut ws = CompioWebSocketStream::client(client, sockudo_ws::Config::default());
                assert!(matches!(ws.next().await, Some(Ok(Message::Ping(_)))));
                // The first Ping is answered automatically. Send a stale Pong for
                // the second one without letting the client answer it for us.
                let client = ws.into_inner();
                let mut header = Vec::with_capacity(10);
                let result = (&client).read_exact(header).await;
                result.0.unwrap();
                header = result.1;
                assert_eq!(header.first(), Some(&0x89));
                send(&client, &[0x8a, 0x80, 1, 2, 3, 4]).await;
                compio::time::sleep(Duration::from_secs(4)).await;
            };
            let check = async {
                assert!(matches!(socket.next().await, Some(Ok(Message::Pong(b))) if !b.is_empty()));
                assert!(matches!(socket.next().await, Some(Ok(Message::Pong(b))) if b.is_empty()));
                assert!(matches!(
                    socket.next().await,
                    Some(Err(sockudo_ws::Error::HeartbeatTimeout))
                ));
            };
            timeout(
                Duration::from_secs(8),
                Box::pin(async {
                    tokio::select! { () = check => {}, () = peer => unreachable!() }
                }),
            )
            .await
            .unwrap();
        });
    }

    fn raw(server: TcpStream, cfg: &SessionConfig, limit: usize) -> Socket {
        Socket::server(
            Transport::plain(server, cfg.write_timeout()),
            ws::ws_config(cfg, limit),
        )
    }

    #[test]
    fn frames_before_a_protocol_error_are_delivered_then_the_socket_closes() {
        Runtime::new().unwrap().block_on(async {
            timeout(Duration::from_secs(3), async {
                let (server, client) = pair().await;
                let mut socket = raw(server, &SessionConfig::default(), 1024);
                // One fragmented binary message, then an oversized frame header.
                send(&client, &[2,129,1,2,3,4,43, 128,129,1,2,3,4,44, 130,254,4,1,1,2,3,4]).await;
                assert!(matches!(receive(&mut socket).await, Some(Ok(Message::Binary(data))) if data.as_ref() == [42,45]));
                socket.send(Message::Binary(Bytes::from_static(&[42,45]))).await.unwrap();
                expect(&client, &[0x82, 2, 42,45]).await;
                let failed = receive(&mut socket).await;
                assert!(matches!(failed, Some(Err(sockudo_ws::Error::FrameTooLarge | sockudo_ws::Error::MessageTooLarge))));
                answer_error(&mut socket, failed.as_ref()).await;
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
                let mut socket = raw(server, &SessionConfig::default(), 1024);
                send(&client, &[0x82, 0x81, 1]).await;
                assert!(matches!(socket.next_or(compio::time::sleep(Duration::from_millis(20))).await, NextOr::Other(())));
                for payload in [b"x", b"y"] {
                    socket.feed(Message::Binary(Bytes::from_static(payload))).await.unwrap();
                }
                assert_eq!(socket.write_buffer_len(), 6);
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
    fn upgrade_rejects_wrong_endpoints() {
        Runtime::new().unwrap().block_on(async {
            for (path, protocol, status) in [("/wrong","songbird.v1",404),("/v1/ws","other",400)] {
                let (server, client) = pair().await;
                let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: {protocol}\r\n\r\n");
                send(&client, request.as_bytes()).await;
                let cfg = ws::ws_config(&SessionConfig::default(), 1024);
                let result = upgrade(Transport::plain(server, Duration::from_secs(1)), ws::SONGBIRD, cfg).await;
                assert_eq!(result.err(),Some(ws::UpgradeError::Rejected(status)));
            }
        });
    }

    #[test]
    fn upgrade_limit_counts_headers_only() {
        Runtime::new().unwrap().block_on(async {
            let (server, client) = pair().await;
            let cfg = ws::ws_config(&SessionConfig::default(), 16384);
            let mut request = Vec::new();
            // A single decrypted record can contain the headers and a full frame.
            request.extend_from_slice(b"GET /v1/ws HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: songbird.v1\r\n\r\n");
            request.extend_from_slice(&[0x82, 0xfe, 0x20, 0, 1, 2, 3, 4]);
            request.extend_from_slice(&[0; 8192]);
            send(&client, &request).await;
            let mut socket = upgrade(Transport::plain(server, Duration::from_secs(1)), ws::SONGBIRD, cfg).await.unwrap();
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
                let cfg = ws::ws_config(&SessionConfig::default(), 1024);
                let mut request = b"GET /v1/ws HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: songbird.v1\r\n\r\n".to_vec();
                request.extend_from_slice(&[0x89,0x81,1,2,3,4,43]);
                send(&client, &request).await;
            let mut socket = upgrade(Transport::plain(server, Duration::from_secs(1)), ws::SONGBIRD, cfg).await.unwrap();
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
                expect(&client,&[0x88,2,3,232]).await;
            }).await.unwrap();
        });
    }
}
