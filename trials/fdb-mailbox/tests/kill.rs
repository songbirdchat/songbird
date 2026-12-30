//! Processes of a three-process FoundationDB cluster (`double`: every commit on two) die by
//! SIGKILL while sends go on. Starts its own cluster: `FDBSERVER` and `FDBCLI` name the binaries.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bytes::Bytes;
use songbird_mailbox::{Mailbox, MailboxError, NewEnvelope, Payload, StoreRequest};
use songbird_trial_fdb_mailbox::FdbConfig;
use songbird_types::DeviceId;

use crate::common::WithPhones;

const PORTS: [u16; 3] = [4710, 4711, 4712];
const DEVICES: u8 = 20;
/// Sends that took longer are blamed on a kill.
const NOTICEABLE: Duration = Duration::from_millis(200);

/// The cluster's processes; dropped, they are killed and their files removed.
struct Cluster {
    dir: PathBuf,
    nodes: Vec<Child>,
}

impl Cluster {
    fn start() -> Self {
        let dir = std::env::temp_dir().join(format!("fdb-kill-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let servers: Vec<_> = PORTS.iter().map(|p| format!("127.0.0.1:{p}")).collect();
        std::fs::write(
            dir.join("fdb.cluster"),
            format!("kill:test@{}", servers.join(",")),
        )
        .unwrap();
        let nodes = PORTS.iter().map(|p| spawn(&dir, *p)).collect();
        let cluster = Self { dir, nodes };
        cluster.cli("configure new double ssd-redwood-1");
        cluster
    }

    fn file(&self) -> String {
        self.dir.join("fdb.cluster").to_str().unwrap().to_owned()
    }

    fn cli(&self, command: &str) {
        let out = Command::new(std::env::var("FDBCLI").expect("FDBCLI"))
            .args(["-C", &self.file(), "--timeout", "30", "--exec", command])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    }

    fn kill(&mut self, i: usize) {
        // SIGKILL.
        self.nodes[i].kill().unwrap();
        self.nodes[i].wait().unwrap();
    }

    fn restart(&mut self, i: usize) {
        self.nodes[i] = spawn(&self.dir, PORTS[i]);
    }
}

impl Drop for Cluster {
    fn drop(&mut self) {
        for n in &mut self.nodes {
            let _ = n.kill();
            let _ = n.wait();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn spawn(dir: &Path, port: u16) -> Child {
    let data = dir.join(port.to_string());
    std::fs::create_dir_all(&data).unwrap();
    Command::new(std::env::var("FDBSERVER").expect("FDBSERVER"))
        .arg("-p")
        .arg(format!("127.0.0.1:{port}"))
        // Each is a machine of its own, so the copies are on different ones.
        .args(["--locality-machineid", &port.to_string()])
        .args(["--locality-zoneid", &port.to_string()])
        .arg("-C")
        .arg(dir.join("fdb.cluster"))
        .arg("-d")
        .arg(&data)
        .arg("-L")
        .arg(&data)
        .stdout(Stdio::null())
        .spawn()
        .unwrap()
}

fn d(b: u8) -> DeviceId {
    DeviceId::from_bytes([b; 16])
}

fn send(device: u8, n: u64) -> StoreRequest {
    let mut key = [device; 16];
    key[..8].copy_from_slice(&n.to_be_bytes());
    StoreRequest {
        idempotency_key: Some(key),
        mls: None,
        payload: Payload::PerDevice(vec![NewEnvelope {
            device: d(device),
            envelope: Bytes::from(n.to_be_bytes().to_vec()),
        }]),
        expires_after: None,
    }
}

/// Each process in turn is killed, stays away for a while and comes back. Every send answered
/// with success is there once, in order, and no `seq` is skipped or given twice (invariants 1
/// and 2). A send refused meanwhile is repeated with its key, as clients do.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn killed_processes_lose_and_repeat_nothing() {
    let mut cluster = Cluster::start();
    let mut cfg = FdbConfig::new(cluster.file(), b"kill/".to_vec(), [7; 32]);
    cfg.timeout = Duration::from_secs(2);
    let m = Arc::new(WithPhones::connect(cfg));
    // The new cluster takes a moment to recruit its roles.
    let patience = Instant::now() + Duration::from_secs(30);
    while m.store_generation().await.is_err() {
        assert!(Instant::now() < patience, "the cluster never started");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let senders: Vec<_> = (1..=DEVICES)
        .map(|device| {
            let (m, stop) = (Arc::clone(&m), Arc::clone(&stop));
            tokio::spawn(async move {
                let (mut sent, mut repeated, mut waits) = (0u64, 0u64, Vec::new());
                while !stop.load(Ordering::Relaxed) {
                    let began = Instant::now();
                    let out = loop {
                        match m.store(send(device, sent + 1)).await {
                            Ok(out) => break out,
                            Err(MailboxError::Unavailable) => repeated += 1,
                            Err(e) => panic!("{e}"),
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    };
                    sent += 1;
                    if began.elapsed() > NOTICEABLE {
                        waits.push((began, began.elapsed()));
                    }
                    assert_eq!(out.seqs, vec![sent], "device {device}");
                }
                (device, sent, repeated, waits)
            })
        })
        .collect();
    let started = Instant::now();
    let mut kills = Vec::new();
    for i in 0..PORTS.len() {
        tokio::time::sleep(Duration::from_secs(3)).await;
        kills.push(Instant::now());
        cluster.kill(i);
        tokio::time::sleep(Duration::from_secs(5)).await;
        cluster.restart(i);
        tokio::time::sleep(Duration::from_secs(4)).await;
    }
    stop.store(true, Ordering::Relaxed);
    // The longest wait of each device that waited over a second, one per second it began in.
    let mut longest: Vec<(Instant, Duration)> = Vec::new();
    let (mut total, mut repeats, mut worst) = (0, 0, vec![Duration::ZERO; kills.len()]);
    for s in senders {
        let (device, sent, repeated, waits) = s.await.unwrap();
        let mut next = 1;
        loop {
            let page = m.fetch_after(&d(device), next - 1, 1000).await.unwrap();
            if page.is_empty() {
                break;
            }
            for e in page {
                assert_eq!(e.seq, next, "device {device}");
                assert_eq!(e.envelope, next.to_be_bytes().as_slice());
                next += 1;
            }
        }
        assert_eq!(next - 1, sent, "device {device}");
        (total, repeats) = (total + sent, repeats + repeated);
        for (began, waited) in waits {
            let near = |(b, _): &(Instant, Duration)| {
                b.max(&began).duration_since(*b.min(&began)) < Duration::from_secs(1)
            };
            if waited > Duration::from_secs(1) && !longest.iter().any(near) {
                longest.push((began, waited));
            }
            // The kill it ran into: the last one before it ended.
            let kill = kills.iter().rposition(|k| *k < began + waited);
            if let Some(w) = kill.and_then(|k| worst.get_mut(k)) {
                *w = waited.max(*w);
            }
        }
    }
    for (began, waited) in &longest {
        let at = began.duration_since(started).as_secs_f32();
        println!(
            "waited from {at:.1} s to {:.1} s",
            at + waited.as_secs_f32()
        );
    }
    println!("{total} sends, {repeats} repeated, longest wait after each kill {worst:.1?}");
}
