//! Compio owns TCP, TLS and the RPC stream. Each batch is flushed once,
//! then read to completion. A timed-out stream is never reused.
use super::{Client, Config, Request, RpcError, Value, cbor, response};
use bytes::BytesMut;
use compio::{
    net::TcpStream,
    runtime::Runtime,
    time::{timeout, timeout_at},
    tls::{MaybeTlsStream, TlsConnector},
};
use sockudo_ws::{
    Message,
    compio::{CompioWebSocketStream, connect_async},
};
use std::{collections::HashMap, time::Instant};
use tokio::sync::{mpsc, oneshot};

type Socket = CompioWebSocketStream<MaybeTlsStream<TcpStream>>;

impl Client {
    /// Start a dedicated Compio connection, including reconnects initiated on other cores.
    ///
    /// # Errors
    /// Returns the connection, negotiation or scoped login error.
    pub async fn connect_compio(cfg: &Config) -> Result<Self, RpcError> {
        let (tx, rx) = mpsc::channel(4096);
        let (ready, opened) = oneshot::channel();
        let config = cfg.clone();
        std::thread::Builder::new()
            .name("surreal-rpc".into())
            .spawn(move || {
                let Ok(rt) = Runtime::new() else { return };
                rt.block_on(async move {
                    let Ok(Ok(socket)) = timeout(config.timeout, open(&config)).await else {
                        return;
                    };
                    if ready.send(()).is_ok() {
                        run(socket, rx).await;
                    }
                });
            })
            .map_err(|_| RpcError::Connect)?;
        opened.await.map_err(|_| RpcError::Connect)?;
        Self {
            native: true,
            tx,
            timeout: cfg.timeout,
        }
        .login(cfg)
        .await
    }
}

async fn open(cfg: &Config) -> Result<Socket, RpcError> {
    let tcp = TcpStream::connect(cfg.addr.as_str())
        .await
        .map_err(|_| RpcError::Connect)?;
    tcp.set_nodelay(true).map_err(|_| RpcError::Connect)?;
    let socket = if let Some(tls) = &cfg.tls {
        MaybeTlsStream::new_tls(
            TlsConnector::from(tls.clone())
                .connect(&cfg.host, tcp)
                .await
                .map_err(|_| RpcError::Connect)?,
        )
    } else {
        MaybeTlsStream::new_plain(tcp)
    };
    let config = sockudo_ws::Config::builder()
        .max_message_size(cfg.max_message_bytes)
        .max_frame_size(cfg.max_message_bytes)
        .idle_timeout(0)
        .build();
    let (ws, hs) = connect_async(socket, &cfg.host, "/rpc", Some("cbor"), config)
        .await
        .map_err(|_| RpcError::Connect)?;
    if hs.protocol.as_deref() != Some("cbor") {
        return Err(RpcError::Connect);
    }
    Ok(ws)
}

async fn run(mut ws: Socket, mut rx: mpsc::Receiver<Request>) {
    let mut next = 1_i64;
    let mut pending = HashMap::new();
    let mut buf = BytesMut::with_capacity(4096);
    while let Some(first) = rx.recv().await {
        let mut batch = vec![first];
        while batch.len() < 128 {
            let Ok(req) = rx.try_recv() else { break };
            batch.push(req);
        }
        let Some(until) = batch.iter().map(|r| r.until).min() else {
            continue;
        };
        if until <= Instant::now() {
            for req in batch {
                let _ = req.reply.send(Err(RpcError::Timeout));
            }
            continue;
        }
        let exchange = async {
            for req in batch {
                let id = next;
                next = next.wrapping_add(1).max(1);
                cbor::encode(
                    &Value::map([
                        ("id", Value::Int(id)),
                        ("method", Value::from(req.method)),
                        ("params", req.params),
                    ]),
                    &mut buf,
                );
                pending.insert(id, req.reply);
                ws.feed(Message::Binary(buf.split().freeze())).await.ok()?;
            }
            ws.flush().await.ok()?;
            while !pending.is_empty() {
                match ws.next().await?.ok()? {
                    Message::Binary(b) => {
                        let v = cbor::decode(&b).ok()?;
                        if let Some(reply) = v
                            .get("id")
                            .and_then(Value::as_i64)
                            .and_then(|id| pending.remove(&id))
                        {
                            let _ = reply.send(response(v));
                        }
                    }
                    Message::Close(_) => return None,
                    _ => {}
                }
            }
            Some(())
        };
        match timeout_at(until, exchange).await {
            Ok(Some(())) => {}
            Ok(None) => return,
            Err(_) => {
                for (_, reply) in pending.drain() {
                    let _ = reply.send(Err(RpcError::Timeout));
                }
                return;
            }
        }
    }
}
