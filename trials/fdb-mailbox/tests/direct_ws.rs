//! Real TLS clients and two independent mailbox instances sharing a disposable prefix.
#[path = "../../../services/delivery/tests/support/direct.rs"]
mod direct;

use songbird_trial_fdb_mailbox::{FdbConfig, FdbMailbox, lock::Phone};
use songbird_types::DeviceId;
use std::{sync::Arc, time::Duration};

#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn durable_direct() {
    let url = std::env::var("SONGBIRD_TEST_VALKEY").unwrap();
    let file = std::env::var("FDB_CLUSTER_FILE").unwrap();
    let count = std::env::var("WS_PER_PAIR").map_or(100, |n| n.parse().unwrap());
    let reverse = std::env::var_os("WS_REVERSE").is_some();
    for native in [reverse, !reverse] {
        let run = DeviceId::random().unwrap().to_hex_unredacted();
        let mut master = [0; 32];
        aws_lc_rs::rand::fill(&mut master).unwrap();
        let cfg = FdbConfig::new(file.clone(), format!("direct-{run}/").into_bytes(), master);
        let connect = if native {
            FdbMailbox::connect_compio
        } else {
            FdbMailbox::connect
        };
        let a = Arc::new(connect(cfg.clone()).unwrap());
        let b = Arc::new(connect(cfg).unwrap());
        let mut phones = Vec::new();
        // Pre-provision public keys outside the timed interval. The production
        // client does not yet know how to enroll or open a stored trial envelope.
        let register = async |device| {
            let phone = Phone::new().unwrap();
            a.set_key(&device, &phone.public().unwrap()).await.unwrap();
            phones.push(phone);
        };
        tokio::time::timeout(
            Duration::from_secs(120),
            direct::exercise(&url, native, true, count, [a.clone(), b.clone()], register),
        )
        .await
        .unwrap();
        println!(
            "commits={} retries={}",
            a.stats().commits.load(std::sync::atomic::Ordering::Relaxed),
            a.stats().retries.load(std::sync::atomic::Ordering::Relaxed)
        );
        a.wipe().await.unwrap();
    }
}
