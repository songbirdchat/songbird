//! The closed-loop workload every store runs, and what a run needs. `trials/fdb-mailbox` includes
//! this file, so both benchmarks do the same.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use songbird_mailbox::{Mailbox, NewEnvelope, Payload, StoreRequest};
use songbird_types::DeviceId;

pub fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

pub fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is required"))
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn device(i: u64, run: u64) -> DeviceId {
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&(i.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ run).to_le_bytes());
    b[8..].copy_from_slice(&run.to_le_bytes());
    DeviceId::from_bytes(b)
}

struct Result_ {
    retries: u64,
    sends: u64,
    entries: u64,
    errors: u64,
    lat: Vec<u64>,
    seqs: Vec<(DeviceId, u64)>,
}

pub async fn run<M: Mailbox>(m: Arc<M>) {
    run_after(m, async |_: Vec<DeviceId>| {}).await;
}

/// As [`run`], after `prepare` has seen every device.
pub async fn run_after<M: Mailbox>(m: Arc<M>, prepare: impl AsyncFnOnce(Vec<DeviceId>)) {
    let senders = setting("SENDERS", 64);
    let secs = setting("SECS", 10);
    let recipients = setting("RECIPIENTS", 1) as usize;
    let shared = setting("SHARED", 0) == 1;
    let cycle = setting("CYCLE", 1) == 1;
    let devices = setting("DEVICES", 10_000);
    let size = setting("SIZE", 256) as usize;
    let groups = setting("GROUPS_FIXED", 0);
    let check_all = setting("CHECK_ALL", 0) == 1;
    assert!(recipients > 0 && recipients as u64 <= devices);
    assert!(
        groups <= devices / recipients as u64,
        "fixed groups must fit"
    );
    let run_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64;
    let run_id = setting("SEED", run_id);
    // Consecutive synthetic IDs cycle through all four Iggy partitions.
    // Permute the active devices once to model less regular placement.
    let mut fixed: Vec<_> = (0..groups * recipients as u64)
        .map(|i| device(i, run_id))
        .collect();
    if setting("SHUFFLE_GROUPS", 0) == 1 {
        let mut shuffle = Rng(run_id.max(1));
        for n in (1..fixed.len()).rev() {
            fixed.swap(n, (shuffle.next() % (n as u64 + 1)) as usize);
        }
    }
    let fixed = Arc::new(fixed);
    prepare((0..devices).map(|n| device(n, run_id)).collect()).await;
    let deadline = Instant::now() + Duration::from_secs(secs);
    let start = Instant::now();
    let mut tasks = Vec::new();
    for t in 0..senders {
        let m = m.clone();
        let fixed = Arc::clone(&fixed);
        tasks.push(tokio::spawn(async move {
            let mut rng = Rng(run_id ^ (t + 1).wrapping_mul(0xA24B_AED4_963E_E407) | 1);
            // Envelopes are ciphertext in production: random bytes, so a compressing file system
            // (btrfs zstd) cannot flatter a store that writes them in the clear.
            let mut env_rng = Rng(rng.next() | 1);
            let mut r = Result_ {
                retries: 0,
                sends: 0,
                entries: 0,
                errors: 0,
                lat: Vec::new(),
                seqs: Vec::new(),
            };
            while Instant::now() < deadline {
                let env: Vec<u8> = (0..size.div_ceil(8))
                    .flat_map(|_| env_rng.next().to_le_bytes())
                    .take(size)
                    .collect();
                let env = Bytes::from(env);
                let mut devs: Vec<DeviceId> = Vec::with_capacity(recipients);
                if groups > 0 {
                    // Each sender revisits one stable group. Different groups never overlap.
                    let start = (t % groups) as usize * recipients;
                    devs.extend_from_slice(&fixed[start..start + recipients]);
                }
                while devs.len() < recipients {
                    let d = device(rng.next() % devices, run_id);
                    if !devs.contains(&d) {
                        devs.push(d);
                    }
                }
                let payload = if shared {
                    Payload::Shared {
                        devices: devs.clone(),
                        body: env.clone(),
                    }
                } else {
                    Payload::PerDevice(
                        devs.iter()
                            .map(|d| NewEnvelope {
                                device: *d,
                                envelope: env.clone(),
                            })
                            .collect(),
                    )
                };
                let mut key = [0u8; 16];
                key[..8].copy_from_slice(&rng.next().to_le_bytes());
                key[8..].copy_from_slice(&rng.next().to_le_bytes());
                let req = StoreRequest {
                    idempotency_key: Some(key),
                    mls: None,
                    payload,
                    expires_after: None,
                };
                let t0 = Instant::now();
                // A failed or timed-out store has an uncertain outcome: retry with the same
                // idempotency key, as clients do; a committed first attempt is replayed.
                let mut res = m.store(req.clone()).await;
                let mut tries = 1;
                while matches!(res, Err(songbird_mailbox::MailboxError::Unavailable)) && tries < 5 {
                    r.retries += 1;
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    res = m.store(req.clone()).await;
                }
                match res {
                    Ok(out) => {
                        r.lat.push(t0.elapsed().as_micros() as u64);
                        assert_eq!(out.seqs.len(), recipients);
                        r.sends += 1;
                        r.entries += out.seqs.len() as u64;
                        for (d, s) in devs.iter().zip(&out.seqs) {
                            r.seqs.push((*d, *s));
                            if cycle {
                                m.ack_up_to(d, *s).await.expect("queue ACK");
                            }
                        }
                    }
                    Err(_) => r.errors += 1,
                }
            }
            r
        }));
    }
    let mut all = Result_ {
        retries: 0,
        sends: 0,
        entries: 0,
        errors: 0,
        lat: Vec::new(),
        seqs: Vec::new(),
    };
    for t in tasks {
        let r = t.await.unwrap();
        all.sends += r.sends;
        all.entries += r.entries;
        all.errors += r.errors;
        all.retries += r.retries;
        all.lat.extend(r.lat);
        all.seqs.extend(r.seqs);
    }
    let el = start.elapsed().as_secs_f64();
    all.lat.sort_unstable();
    let p = |q: f64| {
        all.lat
            .get(((all.lat.len() as f64 - 1.0) * q) as usize)
            .copied()
            .unwrap_or(0)
    };
    // Seq check: per device exactly 1..=n.
    let mut per: HashMap<DeviceId, Vec<u64>> = HashMap::new();
    for (d, s) in &all.seqs {
        per.entry(*d).or_default().push(*s);
    }
    let mut bad = 0;
    for v in per.values_mut() {
        v.sort_unstable();
        if v.iter().enumerate().any(|(i, s)| *s != i as u64 + 1) {
            bad += 1;
        }
    }
    let mut left = 0;
    let checked = if !cycle {
        0
    } else if check_all {
        assert!(all.sends > 0 && bad == 0, "missing or invalid sequences");
        let start = Instant::now();
        wait_empty(&m, per.keys().copied().collect()).await;
        println!(
            "  sends={} checked={} empty_ms={}",
            all.sends,
            per.len(),
            start.elapsed().as_millis()
        );
        per.len()
    } else {
        tokio::time::sleep(Duration::from_millis(500)).await;
        for d in per.keys().take(200) {
            left += m.count_pending(d).await.expect("count pending");
        }
        per.len().min(200)
    };
    println!(
        "store={}{} senders={senders} recipients={recipients} shared={shared} cycle={cycle}: {:.0} sends/s, {:.0} entries/s, errors={}, retries={}, latency p50={}us p99={}us p99.9={}us max={}us, seq_check={} ({} devices), pending_after_ack({checked} devices)={}",
        std::env::var("STORE").unwrap_or_default(),
        std::env::var("LABEL").unwrap_or_default(),
        all.sends as f64 / el,
        all.entries as f64 / el,
        all.errors,
        all.retries,
        p(0.5),
        p(0.99),
        p(0.999),
        all.lat.last().copied().unwrap_or(0),
        if bad == 0 { "PASS" } else { "FAIL" },
        per.len(),
        left,
    );
}

/// Recheck outstanding devices until the queued ACKs take effect. Outside the send timer.
async fn wait_empty<M: Mailbox>(m: &Arc<M>, mut pending: Vec<DeviceId>) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while !pending.is_empty() {
            let mut next = Vec::new();
            for chunk in pending.chunks(64) {
                let mut reads = tokio::task::JoinSet::new();
                for &d in chunk {
                    let m = Arc::clone(m);
                    reads.spawn(async move { (d, m.count_pending(&d).await.unwrap()) });
                }
                while let Some(row) = reads.join_next().await {
                    let (device, count) = row.unwrap();
                    if count > 0 {
                        next.push(device);
                    }
                }
            }
            pending = next;
            if !pending.is_empty() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    })
    .await
    .expect("pending mail after 30s");
}

/// The production mailbox (crates/mailbox/src/iggy) on a stream of its own.
pub async fn run_iggy() {
    with_iggy(run).await;
}

/// Run a workload on the same production adapter, then remove its stream.
pub async fn with_iggy(test: impl AsyncFnOnce(Arc<songbird_mailbox::iggy::IggyMailbox>)) {
    let connection = songbird_mailbox::iggy::IggyConnection {
        addr: env("IGGY_ADDR"),
        tls_domain: None,
        tls_ca_file: None,
        user: "iggy".into(),
        pass: env("IGGY_PASS"),
    };
    let mut cfg = songbird_mailbox::iggy::IggyConfig::new(
        connection,
        random_secret(),
        private_key_dir(),
        random_secret(),
    );
    cfg.stream = format!("bench{}", std::process::id());
    cfg.partitions = setting("PARTITIONS", 4) as u32;
    cfg.max_batch = setting("MAX_BATCH", 256) as usize;
    cfg.max_per_device = 1_000_000;
    cfg.ack_interval = Duration::from_millis(setting("ACK_MS", 50));
    cfg.cache_bytes = setting("IGGY_CACHE_MIB", 256) as usize * (1 << 20);
    let stream = cfg.stream.clone();
    let admin = cfg.connection.client().await.unwrap();
    let m = songbird_mailbox::iggy::IggyMailbox::connect(cfg)
        .await
        .unwrap();
    test(Arc::new(m)).await;
    // Free the space (tmpfs runs fill gigabytes).
    use iggy::prelude::StreamClient as _;
    let _ = admin
        .delete_stream(&iggy::prelude::Identifier::named(&stream).unwrap())
        .await;
}

/// A new private directory for this run's mailbox key stores: an unpredictable name, created
/// exclusively with mode 0700 under `target/` (never a predictable path in a shared temp dir).
pub fn private_key_dir() -> std::path::PathBuf {
    let parent = std::path::Path::new("target").join("bench-keys");
    std::fs::create_dir_all(&parent).expect("create target/bench-keys");
    let name: String = random_secret()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let dir = parent.join(name);
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(&dir).expect("create a private key directory");
    dir
}

/// A fresh random idempotency secret for each benchmark run (never a fixed key).
pub fn random_secret() -> [u8; 32] {
    let mut k = [0u8; 32];
    aws_lc_rs::rand::fill(&mut k).expect("system randomness");
    k
}
