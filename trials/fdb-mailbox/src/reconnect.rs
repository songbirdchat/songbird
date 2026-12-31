//! Leave a fixed backlog on each device, then reconnect in parallel. No sends during the drain.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures_util::{StreamExt, stream};
use songbird_mailbox::{Mailbox, NewEnvelope, Payload, StoreRequest, iggy::IggyMailbox};
use songbird_trial_fdb_mailbox::FdbMailbox;
use songbird_trial_fdb_mailbox::lock::{ChainId, Phone};
use songbird_types::DeviceId;

use crate::workload::{env, setting};

type Starts = HashMap<ChainId, Vec<u8>>;

pub(super) trait Backend: Mailbox {
    fn register(&self, _: DeviceId) -> impl Future<Output = Option<Phone>> + Send {
        async { None }
    }

    fn starts(&self, _: DeviceId) -> impl Future<Output = Starts> + Send {
        async { Starts::new() }
    }
}

impl Backend for IggyMailbox {}
impl Backend for songbird_mailbox::surreal::SurrealMailbox {}

impl Backend for FdbMailbox {
    async fn register(&self, device: DeviceId) -> Option<Phone> {
        let phone = Phone::new().unwrap();
        self.set_key(&device, &phone.public().unwrap())
            .await
            .unwrap();
        Some(phone)
    }

    async fn starts(&self, device: DeviceId) -> Starts {
        self.chains(&device).await.unwrap()
    }
}

struct Inbox {
    device: DeviceId,
    phone: Option<Phone>,
    expected: Vec<Bytes>,
}

async fn fill(m: &impl Backend, depth: usize, size: usize) -> Inbox {
    let device = DeviceId::random().unwrap();
    let phone = m.register(device).await;
    let mut expected = Vec::with_capacity(depth);
    for seq in 1..=depth {
        let mut bytes = vec![0; size];
        aws_lc_rs::rand::fill(&mut bytes).unwrap();
        let envelope = Bytes::from(bytes);
        let req = StoreRequest {
            idempotency_key: Some(*DeviceId::random().unwrap().as_bytes()),
            mls: None,
            payload: Payload::PerDevice(vec![NewEnvelope {
                device,
                envelope: envelope.clone(),
            }]),
            expires_after: None,
        };
        let out = m.store(req.clone()).await.unwrap();
        assert!(!out.replayed);
        assert_eq!(out.seqs, [seq as u64]);
        if seq == 1 {
            let retry = m.store(req).await.unwrap();
            assert!(retry.replayed);
            assert_eq!(retry.seqs, out.seqs);
        }
        expected.push(envelope);
    }
    Inbox {
        device,
        phone,
        expected,
    }
}

struct Timing {
    first: Duration,
    drain: Duration,
    fetches: Vec<Duration>,
}

async fn drain(m: &impl Backend, inbox: Inbox, page: usize) -> Timing {
    let Inbox {
        device,
        mut phone,
        expected,
    } = inbox;
    let mut after = 0;
    let mut first = None;
    let mut fetches = Vec::new();
    let began = Instant::now();
    let starts = m.starts(device).await;
    while after < expected.len() {
        let before = Instant::now();
        let rows = m.fetch_after(&device, after as u64, page).await.unwrap();
        fetches.push(before.elapsed());
        assert!(!rows.is_empty() && rows.len() <= page);
        for row in rows {
            assert_eq!(row.seq, after as u64 + 1);
            let got = match &mut phone {
                Some(p) => Bytes::from(p.open(row.seq, &row.envelope, &starts).unwrap()),
                None => row.envelope,
            };
            assert!(got == expected[after], "wrong envelope at {}", row.seq);
            after += 1;
        }
        first.get_or_insert_with(|| began.elapsed());
        m.ack_up_to(&device, after as u64).await.unwrap();
    }
    let drain = began.elapsed();
    assert!(
        m.fetch_after(&device, after as u64, 1)
            .await
            .unwrap()
            .is_empty()
    );
    Timing {
        first: first.unwrap(),
        drain,
        fetches,
    }
}

// A successful ACK only means queued. Check every mailbox until all deletes are visible.
async fn wait_empty(m: &impl Backend, devices: &[DeviceId], readers: usize) {
    loop {
        let empty = stream::iter(devices)
            .map(|d| async move { m.count_pending(d).await.unwrap() == 0 })
            .buffer_unordered(readers)
            .all(|ok| async move { ok })
            .await;
        if empty {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn percentiles(mut samples: Vec<Duration>) -> String {
    samples.sort_unstable();
    let us = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1].as_micros();
    format!("{}/{}", us(50), us(99))
}

pub(super) async fn run(m: Arc<impl Backend>) {
    let n = setting("DEVICES", 128) as usize;
    let depth = setting("BACKLOG", 128) as usize;
    let size = setting("SIZE", 1024) as usize;
    let page = setting("PAGE", 256) as usize;
    let readers = setting("READERS", 32) as usize;
    assert!(n > 0 && depth > 0 && page > 0 && readers > 0 && size > 0);
    let inboxes: Vec<_> = stream::iter(0..n)
        .map(|_| {
            let m = Arc::clone(&m);
            tokio::spawn(async move { fill(&*m, depth, size).await })
        })
        .buffer_unordered(readers)
        .map(|t| t.unwrap())
        .collect()
        .await;
    let devices: Vec<_> = inboxes.iter().map(|i| i.device).collect();
    let began = Instant::now();
    let times: Vec<_> = stream::iter(inboxes)
        .map(|inbox| {
            let m = Arc::clone(&m);
            tokio::spawn(async move { drain(&*m, inbox, page).await })
        })
        .buffer_unordered(readers)
        .map(|t| t.unwrap())
        .collect()
        .await;
    let drained = began.elapsed();
    tokio::time::timeout(Duration::from_secs(30), wait_empty(&*m, &devices, readers))
        .await
        .expect("pending entries after 30s");
    let empty = began.elapsed();
    println!(
        "store={} devices={n} backlog={depth} size={size} page={page} readers={readers} \
         p50/p99_us fetch={} first_page={} device_drain={} all_drained_us={} all_empty_us={} verified={}",
        env("STORE"),
        percentiles(
            times
                .iter()
                .flat_map(|t| t.fetches.iter().copied())
                .collect()
        ),
        percentiles(times.iter().map(|t| t.first).collect()),
        percentiles(times.iter().map(|t| t.drain).collect()),
        drained.as_micros(),
        empty.as_micros(),
        n * depth
    );
}
