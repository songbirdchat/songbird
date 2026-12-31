//! Direct router transport. Each peer connection belongs to one Compio reactor.
//! Senders on other cores enqueue wire frames and wait on executor-neutral replies.
use super::{
    Admit, HEADER, KIND_HELLO, KIND_REQUEST, KIND_RESPONSE, LinkStats, LinkTls, MAX_FRAME,
    WRITE_BATCH, frame, identity_ok,
};
use bytes::{Buf as _, Bytes, BytesMut};
use compio::{
    io::compat::AsyncStream,
    net::{TcpListener, TcpStream},
    runtime::spawn,
    time::{sleep_until, timeout, timeout_at},
};
use futures_channel::oneshot;
use futures_rustls::{TlsAcceptor, TlsConnector};
use futures_util::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, FutureExt as _};
use rustls::pki_types::ServerName;
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

const WINDOW: usize = 1024;
const HANDSHAKE: Duration = Duration::from_secs(10);

async fn read<R: AsyncRead + Unpin>(stream: &mut R) -> Option<(u8, u64, Bytes)> {
    let mut len = [0; 4];
    stream.read_exact(&mut len).await.ok()?;
    let n = usize::try_from(u32::from_be_bytes(len)).ok()?;
    if !(HEADER..=MAX_FRAME).contains(&n) {
        return None;
    }
    let mut data = BytesMut::zeroed(n);
    stream.read_exact(&mut data).await.ok()?;
    Some((data.get_u8(), data.get_u64(), data.freeze()))
}

async fn send<W: AsyncWrite + Unpin>(stream: &mut W, bytes: &[u8]) -> Option<()> {
    stream.write_all(bytes).await.ok()?;
    stream.flush().await.ok()
}

/// Serve the router's synchronous handlers on the current Compio runtime.
/// That runtime is owned by the node and drops all socket tasks at shutdown.
pub async fn serve(listener: TcpListener, tls: LinkTls, admit: Vec<Admit>, stats: Arc<LinkStats>) {
    serve_with_limit(listener, tls, admit, stats, 1).await;
}

async fn serve_with_limit(
    listener: TcpListener,
    tls: LinkTls,
    admit: Vec<Admit>,
    stats: Arc<LinkStats>,
    limit: usize,
) {
    let acceptor = TlsAcceptor::from(tls.server);
    let allowed: Arc<[Admit]> = admit
        .into_iter()
        .filter(|a| a.prefix.len() > 1 && a.prefix.ends_with('.'))
        .collect();
    loop {
        let Ok((tcp, _)) = listener.accept().await else {
            compio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        let _ = tcp.set_nodelay(true);
        let (tls, rules, counters) = (acceptor.clone(), allowed.clone(), stats.clone());
        spawn(async move {
            let authenticate = async {
                let mut stream = tls.accept(Box::pin(AsyncStream::new(tcp))).await.ok()?;
                let (KIND_HELLO, _, name) = read(&mut stream).await? else {
                    return None;
                };
                let cert = stream.get_ref().1.peer_certificates()?.first()?;
                let name = std::str::from_utf8(&name).ok()?;
                let rule = rules.iter().find(|r| identity_ok(cert, name, &r.prefix))?;
                Some((stream, rule.handler.clone()))
            };
            let Ok(Some((stream, handler))) = timeout(HANDSHAKE, authenticate).await else {
                counters.refused.fetch_add(1, Ordering::Relaxed);
                return;
            };
            let (mut reader, mut writer) = stream.split();
            let (tx, rx) = flume::bounded::<Bytes>(WINDOW);
            let requests = async {
                use futures_util::{StreamExt as _, stream};
                // Keep one persistent read future. Cancelling a partial TLS
                // frame when a handler completes would desynchronize the link.
                let incoming = stream::unfold(&mut reader, |r| async move {
                    let (KIND_REQUEST, id, body) = read(r).await? else {
                        return None;
                    };
                    Some(((id, body), r))
                });
                let answers = incoming
                    .map(|(id, body)| {
                        let reply = handler(body);
                        async move { frame(KIND_RESPONSE, id, &reply.await) }
                    })
                    .buffer_unordered(limit);
                futures_util::pin_mut!(answers);
                while let Some(Some(data)) = answers.next().await {
                    counters.served.fetch_add(1, Ordering::Relaxed);
                    if tx.send_async(data).await.is_err() {
                        break;
                    }
                }
            };
            let replies = async {
                let mut batch = BytesMut::with_capacity(WRITE_BATCH);
                while let Ok(first) = rx.recv_async().await {
                    batch.clear();
                    batch.extend_from_slice(&first);
                    while batch.len() < WRITE_BATCH {
                        let Ok(more) = rx.try_recv() else { break };
                        batch.extend_from_slice(&more);
                    }
                    if !matches!(
                        timeout(HANDSHAKE, send(&mut writer, &batch)).await,
                        Ok(Some(()))
                    ) {
                        break;
                    }
                }
            };
            futures_util::select_biased! {()=replies.fuse()=>{},()=requests.fuse()=>{}}
        })
        .detach();
    }
}

struct Call {
    frame: Bytes,
    id: u64,
    until: Instant,
    answer: oneshot::Sender<Bytes>,
}
/// Bounded, multiplexed connection to a single router peer.
pub struct Client {
    reactor: Option<flume::Sender<()>>,
    requests: flume::Sender<Option<Call>>,
    next: std::sync::atomic::AtomicU64,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").finish_non_exhaustive()
    }
}
impl Client {
    /// Start the socket owner on this node's Compio reactor.
    #[must_use]
    pub fn new(addr: SocketAddr, peer: String, tls: LinkTls) -> Self {
        let (requests, rx) = flume::bounded(WINDOW);
        spawn(run(addr, peer, tls, rx)).detach();
        Self {
            requests,
            reactor: None,
            next: 1.into(),
        }
    }
    /// Includes queueing, connection setup, writes and waiting for the response.
    pub async fn call(&self, payload: &[u8], wait: Duration) -> Option<Bytes> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (answer, result) = oneshot::channel();
        let request = Call {
            frame: frame(KIND_REQUEST, id, payload)?,
            id,
            until: Instant::now() + wait,
            answer,
        };
        self.requests.try_send(Some(request)).ok()?;
        result.await.ok()
    }
    /// Invalidate a silent peer before greeting it again.
    pub async fn disconnect(&self) {
        let _ = self.requests.send_async(None).await;
    }
}

async fn run(addr: SocketAddr, peer: String, tls: LinkTls, rx: flume::Receiver<Option<Call>>) {
    let Ok(name) = ServerName::try_from(peer) else {
        return;
    };
    let Some(hello) = frame(KIND_HELLO, 0, tls.name.as_bytes()) else {
        return;
    };
    let connector = TlsConnector::from(tls.client);
    while let Ok(first) = rx.recv_async().await {
        let Some(first) = first else { continue };
        if first.until <= Instant::now() || first.answer.is_canceled() {
            continue;
        }
        let connect = async {
            let tcp = TcpStream::connect(addr).await.ok()?;
            let _ = tcp.set_nodelay(true);
            let mut socket = connector
                .connect(name.clone(), Box::pin(AsyncStream::new(tcp)))
                .await
                .ok()?;
            send(&mut socket, &hello).await?;
            Some(socket)
        };
        if let Ok(Some(stream)) = timeout_at(first.until, connect).await {
            let _ = drive(stream, first, &rx).await;
        }
    }
}

// One read stays pinned until its entire frame arrives. An expired request
// invalidates the connection and releases every waiter, including partial writes.
async fn drive<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    first: Call,
    rx: &flume::Receiver<Option<Call>>,
) -> Option<()> {
    let (mut reader, mut writer) = stream.split();
    let mut pending = HashMap::new();
    let mut batch = BytesMut::with_capacity(WRITE_BATCH);
    let mut queued = Some(first);
    loop {
        let mut response = std::pin::pin!(read(&mut reader).fuse());
        loop {
            let mut deadline = pending.values().map(|(at, _)| *at).min();
            let mut call = if let Some(call) = queued.take() {
                call
            } else {
                let timer = async {
                    if let Some(at) = deadline {
                        sleep_until(at).await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                };
                futures_util::select_biased! {
                    ()=timer.fuse()=>return None,
                    reply=response=>{
                        let (KIND_RESPONSE,id,body)=reply? else {return None};
                        let (_,tx):(_,oneshot::Sender<Bytes>)=pending.remove(&id)?;
                        let _=tx.send(body);
                        break;
                    },
                    next=async {
                        if pending.len()>=WINDOW { std::future::pending().await } else { rx.recv_async().await }
                    }.fuse()=>next.ok()??,
                }
            };
            batch.clear();
            loop {
                if call.until <= Instant::now() {
                    return None;
                }
                deadline = Some(deadline.map_or(call.until, |at: Instant| at.min(call.until)));
                batch.extend_from_slice(&call.frame);
                pending.insert(call.id, (call.until, call.answer));
                if batch.len() >= WRITE_BATCH || pending.len() >= WINDOW {
                    break;
                }
                match rx.try_recv() {
                    Ok(next) => call = next?,
                    Err(_) => break,
                }
            }
            timeout_at(deadline?, send(&mut writer, &batch))
                .await
                .ok()??;
        }
    }
}

/// Connect a group of peers on a dedicated Compio runtime. Dropping the
/// last client closes the owner, even when a peer never replies.
///
/// # Errors
/// Returns reactor startup errors.
pub fn clients(nodes: Vec<(SocketAddr, String)>, tls: LinkTls) -> std::io::Result<Vec<Client>> {
    let (ready, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("compio-peers".into())
        .spawn(move || {
            let rt = match compio::runtime::Runtime::new() {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ready.send(Err(e));
                    return;
                }
            };
            rt.block_on(async move {
                let (keep, stop) = flume::bounded(0);
                let peers = nodes
                    .into_iter()
                    .map(|(addr, name)| {
                        let mut c = Client::new(addr, name, tls.clone());
                        c.reactor = Some(keep.clone());
                        c
                    })
                    .collect();
                drop(keep);
                if ready.send(Ok(peers)).is_ok() {
                    let _ = stop.recv_async().await;
                }
            });
        })?;
    rx.recv()
        .map_err(|_| std::io::Error::other("peer reactor stopped"))?
}

/// Scoped Compio listener. Shutdown closes all associated sockets.
#[derive(Debug)]
pub struct Listener {
    /// Actual bound address, including when port zero was requested.
    pub addr: SocketAddr,
    stop: flume::Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
/// Serve a single mutually authenticated role on its own reactor.
///
/// # Errors
/// Propagates bind and runtime failures before returning.
pub fn listen(
    addr: SocketAddr,
    tls: LinkTls,
    prefix: String,
    handler: super::Handler,
) -> std::io::Result<Listener> {
    let (ready, rx) = std::sync::mpsc::sync_channel(1);
    let (stop, done) = flume::bounded(1);
    let thread = std::thread::Builder::new()
        .name("compio-listener".into())
        .spawn(move || {
            let rt = match compio::runtime::Runtime::new() {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ready.send(Err(e));
                    return;
                }
            };
            rt.block_on(async move {
                let listener = match TcpListener::bind(addr).await {
                    Ok(l) => l,
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                };
                if ready.send(listener.local_addr()).is_err() {
                    return;
                }
                // Independent, idempotent API submissions may commit concurrently.
                // Worker control messages and router frames stay in order.
                let limit = if prefix == "api." { 32 } else { 1 };
                let service = serve_with_limit(
                    listener,
                    tls,
                    vec![Admit { prefix, handler }],
                    Arc::default(),
                    limit,
                );
                futures_util::select_biased! {_=done.recv_async().fuse()=>{},()=service.fuse()=>{}}
            });
        })?;
    let addr = rx
        .recv()
        .map_err(|_| std::io::Error::other("listener stopped"))??;
    Ok(Listener {
        addr,
        stop,
        thread: Some(thread),
    })
}
