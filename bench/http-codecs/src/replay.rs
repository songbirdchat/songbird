//! Local HTTP/1.1 fixture replay. The handler serializes on every request.
use super::{Body, Codec};
use bytes::Bytes;
use http_body_util::{BodyExt as _, Full};
use hyper::{
    Request, Response,
    body::Incoming,
    header::{CONTENT_TYPE, HOST},
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use std::{
    convert::Infallible,
    hint::black_box,
    time::{Duration, Instant},
};
use tokio::{
    net::{TcpListener, TcpStream},
    runtime::Builder,
};

pub fn measure<T: Body>(
    value: &T,
    codec: Codec,
    path: &'static str,
    request: &'static str,
    expected: &[u8],
) -> (u128, u128) {
    // The client and server use distinct runtime threads. One outstanding request.
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let addr = server.local_addr().unwrap();
    // Decode the fixture once, outside the measured interval.
    let owned = expected.to_vec();
    let runtime = || Builder::new_current_thread().enable_all().build().unwrap();
    let worker = std::thread::spawn(move || {
        runtime().block_on(async {
            let value = codec.decode::<T>(&owned);
            let listener = TcpListener::from_std(server).unwrap();
            let (socket, _) = listener.accept().await.unwrap();
            socket.set_nodelay(true).unwrap();
            let handler = service_fn(|r: Request<Incoming>| async {
                assert_eq!(r.uri().path(), path);
                let body = r.into_body().collect().await.unwrap().to_bytes();
                assert_eq!(&body[..], request.as_bytes());
                let bytes = codec.encode(&value);
                let resp = Response::builder()
                    .header(CONTENT_TYPE, codec.mime())
                    .body(Full::new(Bytes::from(bytes)))
                    .unwrap();
                Ok::<_, Infallible>(resp)
            });
            hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(socket), handler)
                .await
                .unwrap();
        });
    });

    let mut samples = runtime().block_on(async {
        tokio::time::timeout(Duration::from_secs(30), async {
            let socket = TcpStream::connect(addr).await.unwrap();
            socket.set_nodelay(true).unwrap();
            let (mut client, conn) = hyper::client::conn::http1::handshake(TokioIo::new(socket))
                .await
                .unwrap();
            let driver = tokio::spawn(conn);
            let mut timings = Vec::with_capacity(1000);
            for i in 0..1100 {
                let req = Request::builder()
                    .uri(path)
                    .method(if request.is_empty() { "GET" } else { "POST" })
                    .header(HOST, "localhost")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Full::new(Bytes::from_static(request.as_bytes())))
                    .unwrap();
                let start = Instant::now();
                let response = client.send_request(req).await.unwrap();
                assert_eq!(response.status(), 200);
                assert_eq!(response.headers()[CONTENT_TYPE], codec.mime());
                let bytes = response.into_body().collect().await.unwrap().to_bytes();
                let decoded = black_box(codec.decode::<T>(&bytes));
                let elapsed = start.elapsed().as_nanos();
                assert!(&decoded == value);
                if i >= 100 {
                    timings.push(elapsed);
                }
            }
            drop(client);
            driver.await.unwrap().unwrap();
            timings
        })
        .await
        .unwrap()
    });
    worker.join().unwrap();
    samples.sort_unstable();
    (samples[499], samples[989])
}
