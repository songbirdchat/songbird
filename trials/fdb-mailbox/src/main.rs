//! Runs the workload of `bench/stores` on the FoundationDB mailbox or, for comparison, on the
//! server's Iggy one: the same code, client machine and envelopes.
//!
//! ```text
//! STORE=fdb  FDB_CLUSTER_FILE=/etc/foundationdb/fdb.cluster SENDERS=64 SECS=8 fdb-bench
//! STORE=iggy IGGY_ADDR=127.0.0.1:8090 IGGY_PASS=... SENDERS=64 SECS=8 fdb-bench
//! ```

#[allow(dead_code)]
#[path = "../../../bench/stores/src/workload.rs"]
mod workload;

use std::sync::Arc;

use songbird_trial_fdb_mailbox::{FdbConfig, FdbMailbox};
use workload::{env, random_secret, run, setting};

#[tokio::main(worker_threads = 4)]
async fn main() {
    match env("STORE").as_str() {
        "iggy" => workload::run_iggy().await,
        "fdb" => {
            let prefix = format!("bench{}", std::process::id()).into_bytes();
            let mut cfg = FdbConfig::new(env("FDB_CLUSTER_FILE"), prefix, random_secret());
            cfg.writers = setting("WRITERS", 32) as usize;
            cfg.max_batch = setting("MAX_BATCH", 256) as usize;
            cfg.max_per_device = 1_000_000;
            let m = Arc::new(FdbMailbox::connect(cfg).expect("foundationdb"));
            run(Arc::clone(&m)).await;
            let stats = m.stats();
            let read =
                |n: &std::sync::atomic::AtomicU64| n.load(std::sync::atomic::Ordering::Relaxed);
            println!(
                "  commits={} retries={}",
                read(&stats.commits),
                read(&stats.retries)
            );
            m.wipe().await.expect("wipe");
        }
        other => panic!("unknown STORE {other}"),
    }
}
