//! Runs the workload of `bench/stores` on the FoundationDB mailbox or, for comparison, on the
//! server's Iggy one: the same code, client machine and envelopes.
//!
//! ```text
//! STORE=fdb  FDB_CLUSTER_FILE=/etc/foundationdb/fdb.cluster SENDERS=64 SECS=8 fdb-bench
//! STORE=iggy IGGY_ADDR=127.0.0.1:8090 IGGY_PASS=... SENDERS=64 SECS=8 fdb-bench
//! STORE=none fdb-bench   # what the locks alone cost
//! ```

mod mixed;
mod reconnect;
mod replicated;

#[allow(dead_code)]
#[path = "../../../bench/stores/src/workload.rs"]
mod workload;

use std::sync::Arc;

use songbird_trial_fdb_mailbox::xwing::Secret;
use songbird_trial_fdb_mailbox::{FdbConfig, FdbMailbox};
use songbird_types::DeviceId;
use workload::{env, random_secret, setting};

#[tokio::main(worker_threads = 4)]
async fn main() {
    let mixed = setting("MIX", 0) == 1;
    let reconnect = setting("BACKLOG", 0) > 0;
    match env("STORE").as_str() {
        "none" => {
            for (what, mean) in songbird_trial_fdb_mailbox::lock::costs(5_000).expect("keys") {
                println!("{what}: {mean:.1?}");
            }
        }
        "surreal" if mixed => surreal().await,
        "iggy" if mixed => replicated::iggy().await,
        "iggy" if reconnect => {
            workload::with_iggy(async |m| {
                let stats = m.stats();
                reconnect::run(m).await;
                println!(
                    "  cache_mib={} log_reads={}",
                    setting("IGGY_CACHE_MIB", 256),
                    stats.reads.load(std::sync::atomic::Ordering::Relaxed)
                );
            })
            .await;
        }
        "iggy" => workload::run_iggy().await,
        "fdb" => {
            use songbird_trial_fdb_mailbox::timing;
            let trace = setting("TRACE_PHASES", 0) == 1;
            if trace {
                timing::enable();
            }
            let prefix =
                format!("bench{}/", DeviceId::random().unwrap().to_hex_unredacted()).into_bytes();
            let mut cfg = FdbConfig::new(env("FDB_CLUSTER_FILE"), prefix, random_secret());
            cfg.writers = setting("WRITERS", 32) as usize;
            cfg.max_batch = setting("MAX_BATCH", 256) as usize;
            cfg.ack_interval = std::time::Duration::from_millis(setting("ACK_MS", 50));
            if !mixed {
                cfg.max_per_device = 1_000_000;
            }
            let connect = if setting("COMP_IO", 0) == 1 {
                FdbMailbox::connect_compio
            } else {
                FdbMailbox::connect
            };
            let peer = (mixed && setting("MIX_NODES", 2) == 2)
                .then(|| Arc::new(connect(cfg.clone()).unwrap()));
            let m = Arc::new(connect(cfg).expect("foundationdb"));
            if mixed {
                let peer = peer.unwrap_or_else(|| m.clone());
                mixed::run([m.clone(), peer.clone()]).await;
                if !Arc::ptr_eq(&m, &peer) {
                    println!(
                        "peer_retries={}",
                        peer.stats()
                            .retries
                            .load(std::sync::atomic::Ordering::Relaxed)
                    );
                }
            } else if reconnect {
                reconnect::run(Arc::clone(&m)).await;
            } else {
                workload::run_after(Arc::clone(&m), async |devices| {
                    give_keys(&m, &devices).await
                })
                .await;
            }
            let stats = m.stats();
            let read =
                |n: &std::sync::atomic::AtomicU64| n.load(std::sync::atomic::Ordering::Relaxed);
            println!(
                "  commits={} retries={} fanout_writers={}",
                read(&stats.commits),
                read(&stats.retries),
                read(&stats.fanout_writers)
            );
            if trace {
                for s in timing::drain() {
                    println!(
                        "phase,{},{},{},{},{},{},{}",
                        s.end_ms,
                        s.queued_us,
                        s.prepare_us,
                        s.commit_us,
                        s.total_us,
                        s.jobs,
                        s.error
                    );
                }
            }
            m.wipe().await.expect("wipe");
        }
        other => panic!("unknown STORE {other}"),
    }
}

/// Every device registers its key, 256 at a time, before the clock starts.
async fn give_keys(m: &Arc<FdbMailbox>, devices: &[DeviceId]) {
    let began = std::time::Instant::now();
    for some in devices.chunks(256) {
        let tasks: Vec<_> = some
            .iter()
            .map(|d| {
                let (m, d) = (Arc::clone(m), *d);
                tokio::spawn(async move {
                    let public = Secret::generate().and_then(|s| s.public()).expect("key");
                    m.set_key(&d, &public).await.expect("registered");
                })
            })
            .collect();
        for t in tasks {
            t.await.expect("task");
        }
    }
    println!(
        "  {} devices gave a key in {:.1?}",
        devices.len(),
        began.elapsed()
    );
}

async fn surreal() {
    use songbird_mailbox::surreal::{SurrealConfig, SurrealMailbox};
    use std::{sync::atomic::Ordering::Relaxed, time::Duration};
    let addr = env("SURREAL_ADDR");
    let cfg = SurrealConfig {
        rpc: songbird_surreal::Config {
            host: addr.split(':').next().unwrap().into(),
            addr,
            tls: None,
            user: "root".into(),
            pass: env("SURREAL_PASS"),
            namespace: "bench".into(),
            database: format!("d{}", DeviceId::random().unwrap().to_hex_unredacted()),
            timeout: Duration::from_secs(30),
            max_message_bytes: 64 << 20,
        },
        max_batch: setting("MAX_BATCH", 256) as usize,
        max_wait: Duration::from_micros(setting("WAIT_US", 0)),
        max_per_device: 10_000,
        ack_interval: Duration::from_millis(setting("ACK_MS", 50)),
        idempotency_secret: random_secret(),
    };
    let native = setting("COMP_IO", 0) == 1;
    let connect = async |config| {
        if native {
            SurrealMailbox::connect_compio(config).await
        } else {
            SurrealMailbox::connect(config).await
        }
    };
    let a = Arc::new(connect(cfg.clone()).await.unwrap());
    let b = if setting("MIX_NODES", 2) == 2 {
        Arc::new(connect(cfg).await.unwrap())
    } else {
        a.clone()
    };
    mixed::run([a.clone(), b.clone()]).await;
    for m in [&a, &b] {
        let s = m.stats();
        println!(
            "commits={} retries={} failures={} ack_commits={}",
            s.commits.load(Relaxed),
            s.retries.load(Relaxed),
            s.failures.load(Relaxed),
            s.ack_commits.load(Relaxed)
        );
        if Arc::ptr_eq(&a, &b) {
            break;
        }
    }
}
