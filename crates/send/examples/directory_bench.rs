//! How long a directory change takes to reach another process's snapshot, and what following
//! the registry costs. Needs SurrealDB; everything is read from the environment:
//!
//! ```text
//! SONGBIRD_TEST_SURREALDB=127.0.0.1:47800 SONGBIRD_TEST_SURREALDB_PASS=… ACCOUNTS=30000 \
//!   SONGBIRD_TEST_VALKEY=redis://:…@127.0.0.1:47379/ \
//!   CHANGES=60 POLL_MS=1000 cargo run --release -p songbird-send --example directory_bench
//! ```
//!
//! One registry handle writes (an `api` replica), another is followed (a delivery node). A change
//! is timed from the commit's return to the follower's snapshot showing it.
#![allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::as_conversions,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    reason = "a benchmark: stdout is its report, and a failed step ends it"
)]

use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use songbird_accounts::{Db, Registry};
use songbird_send::directory::{Directory, LiveDirectory, follow_registry};
use songbird_send::notices;
use songbird_surreal::Value;
use songbird_types::{AccountId, DeviceId};

/// Rows written per seeding transaction.
const SEED_BATCH: usize = 1_000;
/// A change not seen after this long ends the run.
const GIVE_UP: Duration = Duration::from_secs(60);

fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

fn config(database: &str) -> songbird_surreal::Config {
    songbird_surreal::Config {
        addr: std::env::var("SONGBIRD_TEST_SURREALDB").expect("SONGBIRD_TEST_SURREALDB"),
        host: "localhost".into(),
        tls: None,
        user: std::env::var("SONGBIRD_TEST_SURREALDB_USER").unwrap_or_else(|_| "root".into()),
        pass: std::env::var("SONGBIRD_TEST_SURREALDB_PASS").expect("SONGBIRD_TEST_SURREALDB_PASS"),
        namespace: "bench".into(),
        database: database.into(),
        timeout: Duration::from_secs(120),
        max_message_bytes: 512 << 20,
    }
}

fn id(b: &[u8; 16]) -> Value {
    Value::Bytes(bytes::Bytes::copy_from_slice(b))
}

/// Accounts with two devices each, written past the registry's one-transaction-each path.
async fn seed(registry: &Registry, accounts: usize) -> Vec<(AccountId, [DeviceId; 2])> {
    let all: Vec<(AccountId, [DeviceId; 2])> = (0..accounts)
        .map(|_| {
            (
                AccountId::random().unwrap(),
                [DeviceId::random().unwrap(), DeviceId::random().unwrap()],
            )
        })
        .collect();
    for batch in all.chunks(SEED_BATCH) {
        let rows = batch
            .iter()
            .map(|(a, d)| {
                Value::Array(vec![
                    id(a.as_bytes()),
                    id(d[0].as_bytes()),
                    id(d[1].as_bytes()),
                ])
            })
            .collect();
        registry
            .db()
            .query(
                "BEGIN TRANSACTION;
                 FOR $r IN $rows {
                   CREATE account:[$r[0]] SET at = time::now(), deleting = false,
                     last_seen = time::now(), uak = $r[0], uak_open = false RETURN NONE;
                   CREATE device:[$r[1]] SET account = $r[0], key = $k, disabled = false,
                     prim = true, at = time::now() RETURN NONE;
                   CREATE device:[$r[2]] SET account = $r[0], key = $k, disabled = false,
                     prim = false, at = time::now() RETURN NONE;
                 };
                 COMMIT TRANSACTION;",
                vec![
                    ("rows".into(), Value::Array(rows)),
                    ("k".into(), Value::Bytes(vec![7; 32].into())),
                ],
            )
            .await
            .unwrap();
    }
    all
}

fn percentile(sorted: &[Duration], q: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * q) as usize].as_secs_f64() * 1e3
}

fn report(what: &str, mut samples: Vec<Duration>) {
    samples.sort_unstable();
    println!(
        "{what}: n={} p50={:.2}ms p99={:.2}ms max={:.2}ms",
        samples.len(),
        percentile(&samples, 0.5),
        percentile(&samples, 0.99),
        percentile(&samples, 1.0),
    );
}

#[tokio::main]
async fn main() {
    let accounts = setting("ACCOUNTS", 30_000) as usize;
    let changes = setting("CHANGES", 60);
    let every = Duration::from_millis(setting("POLL_MS", 1_000));
    // A database of its own for each run.
    let started = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let database = format!("dir_{}", started.as_nanos());
    let writer = Arc::new(
        Registry::connect(Db::connect(config(&database)).await.unwrap())
            .await
            .unwrap(),
    );
    let reader = Arc::new(
        Registry::connect(Db::connect(config(&database)).await.unwrap())
            .await
            .unwrap(),
    );
    let t = Instant::now();
    let all = seed(&writer, accounts).await;
    println!(
        "seeded {accounts} accounts, {} devices in {:.1}s",
        accounts * 2,
        t.elapsed().as_secs_f64()
    );

    let mut loads = Vec::new();
    for _ in 0..5 {
        let t = Instant::now();
        std::hint::black_box(Directory::from_registry(&reader).await.unwrap());
        loads.push(t.elapsed());
    }
    report("full load", loads);

    let live = Arc::new(LiveDirectory::from(
        Directory::from_registry(&reader).await.unwrap(),
    ));
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let follower = tokio::spawn(follow_registry(
        Arc::clone(&reader),
        Arc::clone(&live),
        Arc::new(AtomicU64::new(0)),
        every,
        stopped.clone(),
    ));
    // With `SONGBIRD_TEST_VALKEY`, the writer's notices reach the follower; without it, only the
    // poll does.
    if let Ok(url) = std::env::var("SONGBIRD_TEST_VALKEY") {
        let client = redis::Client::open(url).unwrap();
        let conn = songbird_valkey::ValkeyConn::connect(client.clone())
            .await
            .unwrap();
        tokio::spawn(notices::announce(
            Arc::clone(&writer),
            conn,
            stopped.clone(),
        ));
        tokio::spawn(notices::listen(client, Arc::clone(&live), stopped));
    }

    // The device-list check every send makes.
    let snapshot = live.snapshot();
    let rounds = 2_000_000usize;
    let t = Instant::now();
    for i in 0..rounds {
        let (_, from) = &all[i % all.len()];
        let (_, to) = &all[(i * 7 + 1) % all.len()];
        std::hint::black_box(snapshot.check_devices(&from[0], &to[..])).ok();
    }
    println!(
        "device-list check: {:.0}ns",
        t.elapsed().as_secs_f64() * 1e9 / rounds as f64
    );
    drop(snapshot);

    let mut seen = Vec::new();
    for i in 0..changes {
        // Spread over the poll period, so its phase is sampled evenly.
        tokio::time::sleep(every.mul_f64((i as f64 * 0.618_034).fract())).await;
        let (account, _) = &all[i as usize % all.len()];
        let off = !live.load().access(account).requests_off;
        writer.set_requests_off(account, off).await.unwrap();
        let committed = Instant::now();
        while live.load().access(account).requests_off != off {
            assert!(committed.elapsed() < GIVE_UP, "change never seen");
            tokio::time::sleep(Duration::from_micros(100)).await;
        }
        seen.push(committed.elapsed());
    }
    report("commit to visible", seen);
    stop.send(true).unwrap();
    follower.await.unwrap();
    writer
        .db()
        .query(&format!("REMOVE DATABASE {database};"), Vec::new())
        .await
        .unwrap();
}
