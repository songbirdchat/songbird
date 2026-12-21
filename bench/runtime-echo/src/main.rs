//! WebSocket echo on pinned Tokio workers, each with a separate listener.
//! Set WORKERS and ADDR, then run songbird-loadgen echo.
#![allow(clippy::all)]

use futures_util::{SinkExt as _, StreamExt as _};
use sockudo_ws::{Config, Message};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    if let Ok(mode) = std::env::var("MODE") {
        assert_eq!(mode, "tokio", "only MODE=tokio is supported");
    }
    let workers: usize = std::env::var("WORKERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let addr = std::env::var("ADDR").unwrap_or_else(|_| "127.0.0.1:9391".into());
    let listeners =
        songbird_runtime::reuseport_listeners(addr.parse().unwrap(), workers, 4096).expect("bind");
    let listeners = std::sync::Arc::new(std::sync::Mutex::new(
        listeners.into_iter().map(Some).collect::<Vec<_>>(),
    ));
    println!("echo mode=tokio workers={workers} addr={addr}");
    let w = songbird_runtime::start(
        songbird_runtime::Config { workers, pin: true },
        move |core| {
            let l = listeners.lock().unwrap()[core.index].take().unwrap();
            tokio_serve(l)
        },
    )
    .expect("start");
    w.join();
}

async fn tokio_serve(l: std::net::TcpListener) {
    let l = tokio::net::TcpListener::from_std(l).unwrap();
    let local = tokio::task::LocalSet::new();
    local
        .run_until(async move {
            loop {
                let Ok((mut s, _)) = l.accept().await else {
                    continue;
                };
                let _ = s.set_nodelay(true);
                tokio::task::spawn_local(async move {
                    let Ok(h) = sockudo_ws::handshake::server_handshake(&mut s).await else {
                        return;
                    };
                    let mut ws = sockudo_ws::WebSocketStream::from_raw_with_leftover(
                        s,
                        sockudo_ws::Role::Server,
                        Config::default(),
                        h.leftover,
                    );
                    while let Some(Ok(m)) = ws.next().await {
                        match m {
                            Message::Binary(_) | Message::Text(_) => {
                                if ws.send(m).await.is_err() {
                                    break;
                                }
                            }
                            Message::Close(_) => break,
                            _ => {}
                        }
                    }
                });
            }
        })
        .await;
}
