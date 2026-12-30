//! Mailbox store comparison: SurrealDB, Valkey, Apache Iggy, behind the same `Mailbox`
//! trait and the same closed-loop workload as `crates/mailbox/examples/commit_bench.rs`.
//!
//! Settings come from the environment (semgrep refuses argv in this repository):
//!
//! ```text
//! STORE=valkey|iggy|surreal SENDERS=128 SECS=10 RECIPIENTS=1 SHARED=0 CYCLE=1 DEVICES=10000 \
//!   VALKEY_URL=redis://:pass@127.0.0.1:47379 IGGY_URL=iggy://iggy:pass@127.0.0.1:47890 \
//!   SURREAL_ADDR=127.0.0.1:47801 SURREAL_PASS=… cargo run --release
//! ```
//!
//! `CYCLE=1` also acknowledges every stored entry (the store deletes it in its batched ACK path),
//! which is what a delivered message costs end to end. After the run every device's `seq`s are
//! checked: exactly 1..=n, no gap, no duplicate.

mod iggy_mb;
mod sharded;
mod valkey;
mod workload;

use std::sync::Arc;
use std::time::Duration;

use songbird_mailbox::surreal::{SurrealConfig, SurrealMailbox};
use workload::{env, random_secret, run, setting};

fn main() {
    let threads = setting("THREADS", 4) as usize;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(threads)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let ack_interval = Duration::from_millis(setting("ACK_MS", 50));
        let max_batch = setting("MAX_BATCH", 256) as usize;
        match env("STORE").as_str() {
            "valkey" => {
                // VALKEY_URL: one URL, or several separated by commas (sharded by device).
                let mut shards = Vec::new();
                for url in env("VALKEY_URL").split(',') {
                    shards.push(
                        valkey::ValkeyMailbox::connect(valkey::ValkeyConfig {
                            url: url.to_owned(),
                            connections: setting("CONNS", 4) as usize,
                            max_per_device: 1_000_000,
                            ack_interval,
                            idempotency_secret: random_secret(),
                        })
                        .await
                        .unwrap(),
                    );
                }
                if shards.len() == 1 {
                    run(Arc::new(shards.pop().unwrap())).await;
                } else {
                    run(Arc::new(sharded::Sharded { shards })).await;
                }
            }
            "iggy" => {
                let m = iggy_mb::IggyMailbox::connect(iggy_mb::IggyConfig {
                    url: env("IGGY_URL"),
                    partitions: setting("PARTITIONS", 4) as u32,
                    max_batch,
                    max_per_device: 1_000_000,
                    ack_interval,
                    idempotency_secret: random_secret(),
                })
                .await
                .unwrap();
                run(Arc::new(m)).await;
            }
            "iggyprod" => {
                workload::run_iggy().await;
            }
            "surreal" => {
                let addr = env("SURREAL_ADDR");
                let m = SurrealMailbox::connect(SurrealConfig {
                    rpc: songbird_surreal::Config {
                        host: addr.split(':').next().unwrap().to_owned(),
                        addr,
                        tls: None,
                        user: "root".into(),
                        pass: env("SURREAL_PASS"),
                        namespace: "bench".into(),
                        database: format!("s{}", std::process::id()),
                        timeout: Duration::from_secs(30),
                        max_message_bytes: 64 << 20,
                    },
                    max_batch,
                    max_wait: Duration::ZERO,
                    ack_interval,
                    max_per_device: 1_000_000,
                    idempotency_secret: random_secret(),
                })
                .await
                .unwrap();
                run(Arc::new(m)).await;
            }
            other => panic!("unknown STORE {other}"),
        }
    });
}
