//! Two delivery cores, a shared memory mailbox and real node links. Exercise
//! authentication, ordered remote delivery and cumulative ACKs over WebSockets.
#![cfg(feature = "compio-ws")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::too_many_lines,
    reason = "test and benchmark"
)]
#[path = "../src/allocator.rs"]
mod allocator;

#[path = "support/direct.rs"]
mod direct;
use songbird_mailbox::memory::MemoryMailbox;
use std::{sync::Arc, time::Duration};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn direct_delivery() {
    let Ok(url) = std::env::var("SONGBIRD_TEST_VALKEY") else {
        assert!(
            std::env::var_os("SONGBIRD_REQUIRE_VALKEY").is_none(),
            "missing test Valkey"
        );
        return;
    };
    let count = std::env::var("WS_PER_PAIR")
        .ok()
        .map_or(100, |s| s.parse().unwrap());
    let tls_only = std::env::var_os("WS_TLS_ONLY").is_some();
    for secure in [false, true] {
        if tls_only && !secure {
            continue;
        }
        let reverse = std::env::var_os("WS_REVERSE").is_some();
        for compio in [reverse, !reverse] {
            let m = Arc::new(MemoryMailbox::new(100_000, 1));
            tokio::time::timeout(
                Duration::from_secs(90),
                direct::exercise(&url, compio, secure, count, [m.clone(), m], async |_| {}),
            )
            .await
            .unwrap();
        }
    }
}

/// A database client per node. The same mailbox prefix must be visible from
/// both, including the receiver's delayed ACKs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn durable_surreal_delivery() {
    use songbird_mailbox::surreal::{SurrealConfig, SurrealMailbox};
    use songbird_types::DeviceId;
    let (Ok(url), Ok(addr)) = (
        std::env::var("SONGBIRD_TEST_VALKEY"),
        std::env::var("SONGBIRD_TEST_SURREALDB"),
    ) else {
        return;
    };
    let count = std::env::var("WS_PER_PAIR").map_or(100, |s| s.parse().unwrap());
    let reverse = std::env::var_os("WS_REVERSE").is_some();
    for native in [reverse, !reverse] {
        let cfg = SurrealConfig {
            rpc: songbird_surreal::Config {
                host: addr.split(':').next().unwrap().into(),
                addr: addr.clone(),
                tls: None,
                user: std::env::var("SONGBIRD_TEST_SURREALDB_USER")
                    .unwrap_or_else(|_| "root".into()),
                pass: std::env::var("SONGBIRD_TEST_SURREALDB_PASS").unwrap(),
                namespace: "songbird_test".into(),
                database: format!("direct_{}", DeviceId::random().unwrap().to_hex_unredacted()),
                timeout: Duration::from_secs(10),
                max_message_bytes: 64 << 20,
            },
            max_batch: 256,
            max_wait: Duration::ZERO,
            ack_interval: Duration::from_millis(50),
            max_per_device: 10_000,
            idempotency_secret: [7; 32],
        };
        let connect = async |config| {
            if native {
                SurrealMailbox::connect_compio(config).await
            } else {
                SurrealMailbox::connect(config).await
            }
        };
        let a = Arc::new(connect(cfg.clone()).await.unwrap());
        let b = Arc::new(connect(cfg).await.unwrap());
        tokio::time::timeout(
            Duration::from_secs(120),
            direct::exercise(&url, native, true, count, [a, b], async |_| {}),
        )
        .await
        .unwrap();
    }
}
