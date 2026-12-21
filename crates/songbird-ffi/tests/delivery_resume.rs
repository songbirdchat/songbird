//! Exercise the actual delivery, receipt and linked-copy workers over
//! loopback TLS. Opt in because this requires the full isolated service stack
//! and deliberately interrupts the sender before its delayed copy goes out.
#![cfg(feature = "dev-tls")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stderr,
    clippy::too_many_lines,
    reason = "live measurement with aggregate timings only"
)]

mod common;

use common::phone::{Phone, text};
use common::{random_key, servers_with, until};
use songbird_session::{CoreEvent, HistoryState, Link, LinkStep, Received, Status};
use std::time::{Duration, Instant};
use tokio::time::{sleep, timeout};

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream},
};

// Count only ciphertext bytes crossing the synthetic sender's two loopback
// endpoints. Neither the TLS certificates nor the application frames change.
#[derive(Clone, Default)]
struct Traffic {
    up: Arc<AtomicU64>,
    down: Arc<AtomicU64>,
}

impl Traffic {
    fn bytes(&self) -> u64 {
        self.up.load(Ordering::Relaxed) + self.down.load(Ordering::Relaxed)
    }

    async fn meter(&self, address: &str) -> String {
        let target: std::net::SocketAddr = address.parse().unwrap();
        assert!(target.ip().is_loopback());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let counters = self.clone();
        tokio::spawn(async move {
            while let Ok((mut client, _)) = listener.accept().await {
                let counters = counters.clone();
                tokio::spawn(async move {
                    let mut server = TcpStream::connect(target).await.unwrap();
                    client.set_nodelay(true).unwrap();
                    server.set_nodelay(true).unwrap();
                    let (rx, tx) = client.split();
                    let (srx, stx) = server.split();
                    // A client may close either half while the other drains.
                    let _ = tokio::join!(
                        forward(rx, stx, &counters.up),
                        forward(srx, tx, &counters.down)
                    );
                });
            }
        });
        addr.to_string()
    }
}

async fn forward(
    mut rx: tokio::net::tcp::ReadHalf<'_>,
    mut tx: tokio::net::tcp::WriteHalf<'_>,
    bytes: &AtomicU64,
) -> std::io::Result<()> {
    let mut buffer = [0; 8192];
    loop {
        let n = rx.read(&mut buffer).await?;
        if n == 0 {
            return tx.shutdown().await;
        }
        tx.write_all(buffer.get(..n).unwrap()).await?;
        bytes.fetch_add(u64::try_from(n).unwrap(), Ordering::Relaxed);
    }
}

async fn connected(phone: &Phone) {
    until(&mut phone.core.link().changes(), 30, |link| {
        (*link == Link::Connected).then_some(())
    })
    .await;
}

async fn wait_for_copy(desk: &Phone, author: [u8; 16], id: [u8; 16]) {
    timeout(Duration::from_secs(30), async {
        loop {
            if let Some(row) = desk.core.message(author, id).await.unwrap() {
                assert!(row.mine && text(&row) == "sample");
                return;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the linked copy should arrive");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "Delivery latency and restart test needs the local compose stack"]
async fn delayed_copy_resumes_after_the_sending_core_stops() {
    let stack = servers_with(true).await.expect("isolated stack required");
    let ep = &stack.endpoint;
    let mut counted = ep.clone();
    let (api, ws) = (Traffic::default(), Traffic::default());
    let addr = api.meter(ep.api.strip_prefix("https://").unwrap()).await;
    counted.api = format!("https://{addr}");
    counted.ws_addr = ws.meter(&ep.ws_addr).await;
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("sender");
    let key = random_key();
    let mut sender = Phone::start_keyed("sender", dir.clone(), &counted, key).await;
    let mut peer = Phone::start("peer", data.path().join("peer"), ep).await;
    let mut desk = Phone::start("desktop", data.path().join("desktop"), ep).await;
    let suffix = u32::from_le_bytes(*random_key().first_chunk().unwrap());
    let a = sender.register(&format!("sender{suffix:x}")).await;
    let b = peer.register(&format!("peer{suffix:x}")).await;
    let code = desk.core.link_code().await.unwrap();
    let (accept, link) = tokio::join!(desk.core.accept_link(), sender.core.link_device(code));
    link.unwrap();
    assert!(matches!(accept.unwrap(), LinkStep::Linked(_)));
    desk.event(30, |e| (*e == CoreEvent::Published).then_some(()))
        .await;
    connected(&desk).await;
    let initial = peer
        .core
        .send_text(a.id, "hello".into(), None)
        .await
        .unwrap();
    let first = peer.core.message(b.id, initial).await.unwrap().unwrap();
    assert_ne!(
        first.status,
        Status::Failed,
        "first message immediately after linking"
    );
    assert_eq!(sender.receives(b.id).await, initial);
    assert_eq!(desk.receives(b.id).await, initial);
    sender.core.accept_request(b.id).await.unwrap();
    let warmup = sender
        .core
        .send_text(b.id, "sample".into(), None)
        .await
        .unwrap();
    assert_eq!(peer.receives(a.id).await, warmup);
    wait_for_copy(&desk, a.id, warmup).await;

    // Separate the initial history transfer from delayed message copies.
    until(&mut desk.core.history().changes(), 90, |h| {
        matches!(h, HistoryState::Done { .. }).then_some(())
    })
    .await;
    let (api_base, ws_base) = (api.bytes(), ws.bytes());
    let before = stack.api_counter("api_sealed_sends").await;
    for _ in 0..10 {
        let start = Instant::now();
        let id = sender
            .core
            .send_text(b.id, "sample".into(), None)
            .await
            .unwrap();
        assert_eq!(peer.receives(a.id).await, id);
        let received = start.elapsed();
        let receipt = async {
            sender
                .event(30, |e| match e {
                    CoreEvent::Received(Received::Status {
                        id: got,
                        status: Status::Delivered,
                    }) if *got == id => Some(()),
                    _ => None,
                })
                .await;
            start.elapsed()
        };
        let copy = async {
            wait_for_copy(&desk, a.id, id).await;
            start.elapsed()
        };
        let (receipt, copy) = tokio::join!(receipt, copy);
        eprintln!(
            "delivery_us={} receipt_us={} copy_us={}",
            received.as_micros(),
            receipt.as_micros(),
            copy.as_micros()
        );
    }
    let api_bytes = api.bytes() - api_base;
    let ws_bytes = ws.bytes() - ws_base;
    assert!(api_bytes > 0 && ws_bytes > 0);
    eprintln!("sender_api_bytes={api_bytes} sender_ws_bytes={ws_bytes}");
    let count = stack.api_counter("api_sealed_sends").await - before;
    assert!(count >= 10);
    eprintln!("sealed_requests={count}");

    // Stop only after the peer received the original. Verify the copy was
    // actually pending, and restart on the same encrypted store and key.
    let id = sender
        .core
        .send_text(b.id, "sample".into(), None)
        .await
        .unwrap();
    assert_eq!(peer.receives(a.id).await, id);
    sender.stop().await;
    sleep(Duration::from_secs(3)).await;
    assert!(
        desk.core.message(a.id, id).await.unwrap().is_none(),
        "copy already sent before stop, repeat the experiment"
    );
    let start = Instant::now();
    let restored = Phone::start_keyed("restored", dir, &counted, key).await;
    connected(&restored).await;
    wait_for_copy(&desk, a.id, id).await;
    eprintln!("restart_to_copy_us={}", start.elapsed().as_micros());
    for (phone, chat) in [(&desk, b.id), (&peer, a.id)] {
        let rows = phone.core.messages(chat, None, 100).await.unwrap();
        assert_eq!(rows.iter().filter(|row| row.id == id).count(), 1);
    }
    restored.stop().await;
    peer.stop().await;
    desk.stop().await;
}
