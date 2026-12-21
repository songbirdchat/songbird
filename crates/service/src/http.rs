//! Bounded HTTP/1 transport for the public API, billing and the LiveKit webhook.
//! Axum owns the application. Keep Hyper's header limits and the TLS deadline
//! at the socket boundary, before any request can reach the router.

use std::{net::IpAddr, sync::Arc, time::Duration};

use axum::{Router, http::Extensions};
use hyper::{server::conn::http1, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpListener,
    sync::watch,
    task::JoinSet,
};
use tokio_rustls::TlsAcceptor;
use tower_service::Service as _;

/// Per-listener budgets. A connection occupies a slot from accept through drain.
#[derive(Debug)]
pub struct Limits {
    /// Maximum concurrent connections including TLS handshakes.
    pub connections: usize,
    /// Maximum bytes for Hyper's HTTP/1 read buffer.
    pub buffer_bytes: usize,
    /// Number of fields allowed in one request head.
    pub headers: usize,
    /// Time allowed for each handshake and each request head.
    pub timeout: Duration,
}

/// Serve an Axum router. The hook sees the socket address, never forwarded headers.
/// On stop, drop the listener, interrupt incomplete handshakes and drain active
/// requests. The service bootstrap bounds the overall shutdown grace period.
pub async fn serve(
    listener: TcpListener,
    tls: Option<TlsAcceptor>,
    routes: Router,
    limits: Limits,
    on_request: impl Fn(&mut Extensions, IpAddr) + Clone + Send + Sync + 'static,
    mut stop: watch::Receiver<bool>,
) {
    let mut builder = http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(limits.timeout)
        .max_buf_size(limits.buffer_bytes)
        .max_headers(limits.headers);
    let builder = Arc::new(builder);
    let mut tasks = JoinSet::new();
    while !*stop.borrow() {
        let accepted = tokio::select! {
            biased;
            _ = stop.changed() => break,
            Some(_) = tasks.join_next(), if !tasks.is_empty() => continue,
            accepted = listener.accept() => accepted,
        };
        let Ok((tcp, peer)) = accepted else {
            tokio::select! {
                _ = stop.changed() => break,
                () = tokio::time::sleep(Duration::from_millis(50)) => continue,
            }
        };
        if tasks.len() >= limits.connections {
            continue;
        }
        let _ = tcp.set_nodelay(true);
        let (routes, builder, tls) = (routes.clone(), Arc::clone(&builder), tls.clone());
        let (mut stop, on_request) = (stop.clone(), on_request.clone());
        tasks.spawn(async move {
            let service = service_fn(move |mut req: hyper::Request<_>| {
                on_request(req.extensions_mut(), peer.ip());
                routes.clone().call(req)
            });
            if let Some(tls) = tls {
                let handshake = tokio::time::timeout(limits.timeout, tls.accept(tcp));
                let stream = tokio::select! {
                    _ = stop.changed() => return,
                    result = handshake => result,
                };
                if let Ok(Ok(stream)) = stream {
                    drive(stream, &builder, service, stop).await;
                }
            } else {
                drive(tcp, &builder, service, stop).await;
            }
        });
    }
    drop(listener);
    while tasks.join_next().await.is_some() {}
}

async fn drive<I, S>(
    stream: I,
    builder: &http1::Builder,
    service: S,
    mut stop: watch::Receiver<bool>,
) where
    I: AsyncRead + AsyncWrite + Unpin,
    S: hyper::service::HttpService<hyper::body::Incoming, ResBody = axum::body::Body>,
{
    let conn = builder.serve_connection(TokioIo::new(stream), service);
    tokio::pin!(conn);
    tokio::select! {
        _ = conn.as_mut() => {}
        _ = stop.changed() => {
            conn.as_mut().graceful_shutdown();
            let _ = conn.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Extension, routing::get};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
        sync::Notify,
    };

    #[tokio::test]
    async fn uses_socket_peer_rejects_overflow_and_drains_in_flight_requests() {
        tokio::time::timeout(Duration::from_secs(5), async {
            let entered = Arc::new(Notify::new());
            let release = Arc::new(Notify::new());
            let ready = entered.clone();
            let finish = release.clone();
            let routes = Router::new().route(
                "/",
                get(move |Extension(ip): Extension<IpAddr>| async move {
                    assert!(ip.is_loopback());
                    ready.notify_one();
                    finish.notified().await;
                    "finished"
                }),
            );
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let (stop, rx) = watch::channel(false);
            let task = tokio::spawn(serve(
                listener,
                None,
                routes,
                Limits {
                    connections: 1,
                    buffer_bytes: 8192,
                    headers: 8,
                    timeout: Duration::from_secs(1),
                },
                |ext, ip| {
                    ext.insert(ip);
                },
                rx,
            ));
            let mut active = TcpStream::connect(addr).await.unwrap();
            active
                .write_all(b"GET / HTTP/1.1\r\nHost: local\r\nX-Forwarded-For: 192.0.2.1\r\n\r\n")
                .await
                .unwrap();
            entered.notified().await;
            let mut excess = TcpStream::connect(addr).await.unwrap();
            let mut byte = [0];
            assert!(matches!(excess.read(&mut byte).await, Ok(0) | Err(_)));
            stop.send(true).unwrap();
            // The listener must stop accepting even while a request is draining.
            while let Ok(socket) = TcpStream::connect(addr).await {
                drop(socket);
                tokio::task::yield_now().await;
            }
            assert!(!task.is_finished());
            release.notify_one();
            let mut response = String::new();
            active.read_to_string(&mut response).await.unwrap();
            assert!(response.starts_with("HTTP/1.1 200") && response.ends_with("finished"));
            task.await.unwrap();
        })
        .await
        .unwrap();
    }
}

/// Decode a single JSON object after the route has enforced its byte limit
/// and any signature or rate checks. Serde also accepts positional arrays
/// for structs by default. Our HTTP contracts require named fields.
#[must_use]
pub fn json_object<T: serde::de::DeserializeOwned>(body: &[u8]) -> Option<T> {
    let input = std::str::from_utf8(body).ok()?.trim_ascii();
    if !input.starts_with('{') || !input.ends_with('}') {
        return None;
    }
    let mut parser = serde_json::Deserializer::from_str(input);
    let value = T::deserialize(&mut parser).ok()?;
    parser.end().ok()?;
    Some(value)
}

#[test]
fn json_object_requires_one_complete_named_record() {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        count: u8,
    }
    let parse = |b: &[u8]| json_object::<Request>(b).map(|r| r.count);
    assert_eq!(parse(b" \n{\"count\":7}\t"), Some(7));
    for body in [
        "",
        "[7]",
        "{}",
        r#"{"count":7,"count":8}"#,
        r#"{"count":7,"other":0}"#,
        r#"{"count":7} {}"#,
        r#"{"count":256}"#,
        r#"{"count":7"#,
    ] {
        assert_eq!(parse(body.as_bytes()), None);
    }
    assert_eq!(parse(b"{\"count\":7,\xff}"), None);
}
