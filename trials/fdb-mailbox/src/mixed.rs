//! Seeded open-loop sends. Notifications carry the expected bytes, never the
//! delivery itself. Every device reads the real mailbox before acknowledging.
use crate::{reconnect::Backend, workload::setting};
use bytes::Bytes;
use futures_util::{StreamExt, stream};
use songbird_mailbox::{NewEnvelope, Payload, StoreRequest};
use songbird_types::DeviceId;
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{sync::mpsc, time::sleep_until};

struct Notice {
    seq: u64,
    body: Bytes,
    scheduled: Instant,
}
#[derive(Default)]
struct Readings {
    online: Vec<Duration>,
    offline: Vec<Duration>,
    first: Vec<Duration>,
    drain: Vec<Duration>,
    fetch: Vec<Duration>,
    acks: usize,
}

async fn device(
    m: Arc<impl Backend>,
    id: DeviceId,
    idx: usize,
    mut rx: mpsc::UnboundedReceiver<Notice>,
    epoch: Instant,
    duration: Duration,
    mut phone: Option<songbird_trial_fdb_mailbox::lock::Phone>,
) -> Readings {
    let mut stats = Readings::default();
    let mut pending = BTreeMap::new();
    let mut cursor = 0;
    let delay = Duration::from_millis([100, 300, 800, 2000][idx % 4]);
    let mut ack = None;
    // Offline at the start, returning in waves. Halfway through, a different
    // cohort disconnects while sends and ACKs on the other devices continue.
    let outage = match idx % 10 {
        0..=2 => Some((epoch, epoch + duration * (2 + idx as u32 % 3) / 5)),
        3..=4 => Some((epoch + duration / 2, epoch + duration * 9 / 10)),
        _ => None,
    };
    let mut closed = false;
    let mut batch = Vec::with_capacity(32);
    loop {
        let now = Instant::now();
        let sleep = outage.filter(|(start, end)| now >= *start && now < *end);
        if let Some((_, end)) = sleep {
            sleep_until(end.into()).await;
        }
        while let Ok(n) = rx.try_recv() {
            batch.push(n);
        }
        for n in batch.drain(..) {
            assert!(n.seq > cursor && pending.insert(n.seq, n).is_none());
        }
        if ack.is_some_and(|t| Instant::now() >= t) {
            m.ack_up_to(&id, cursor).await.unwrap();
            stats.acks += 1;
            ack = None;
        }
        if pending.contains_key(&(cursor + 1)) {
            let mut count = 0;
            while count < 256 && pending.contains_key(&(cursor + count + 1)) {
                count += 1;
            }
            let before = Instant::now();
            let rows = m.fetch_after(&id, cursor, count as usize).await.unwrap();
            stats.fetch.push(before.elapsed());
            assert!(!rows.is_empty() && rows.len() <= count as usize);
            let starts = m.starts(id).await;
            for row in rows {
                cursor += 1;
                assert_eq!(row.seq, cursor);
                let want = pending.remove(&cursor).unwrap();
                let got = match &mut phone {
                    Some(p) => Bytes::from(p.open(row.seq, &row.envelope, &starts).unwrap()),
                    None => row.envelope,
                };
                assert!(got == want.body, "wrong bytes for device {idx} at {cursor}");
                if let Some((start, end)) = outage
                    && want.scheduled >= start
                    && want.scheduled < end
                {
                    stats.offline.push(want.scheduled.elapsed());
                    if stats.first.is_empty() {
                        stats.first.push(end.elapsed());
                    }
                    stats.drain.clear();
                    stats.drain.push(end.elapsed());
                } else {
                    stats.online.push(want.scheduled.elapsed());
                }
            }
            ack.get_or_insert_with(|| Instant::now() + delay);
            continue;
        }
        if closed {
            assert!(pending.is_empty(), "missing sequence");
            if ack.is_none() {
                break;
            }
        }
        let deadline = ack.unwrap_or(epoch + duration + Duration::from_secs(300));
        tokio::select! {
         got=rx.recv_many(&mut batch,256),if !closed => closed=got==0,
         ()=sleep_until(deadline.into())=>{}
        }
    }
    stats
}

fn show(name: &str, mut v: Vec<Duration>) {
    v.sort_unstable();
    if v.is_empty() {
        return;
    }
    let q = |p: usize| v[(v.len() * p).div_ceil(100) - 1].as_micros();
    println!(
        "metric={name} count={} p50_us={} p95_us={} p99_us={} p999_us={} max_us={}",
        v.len(),
        q(50),
        q(95),
        q(99),
        v[(v.len() * 999).div_ceil(1000) - 1].as_micros(),
        q(100)
    );
}

pub async fn run(nodes: [Arc<impl Backend>; 2]) {
    let n = setting("DEVICES", 4096) as usize;
    let secs = setting("SECS", 120);
    let rate = setting("RATE", 120);
    let seed = setting("SEED", 865201);
    assert!(n >= 16 && n.is_power_of_two() && secs >= 5 && rate > 0 && seed > 0);
    assert!(matches!(setting("MIX_NODES", 2), 1 | 2));
    let inflight = setting("MIX_INFLIGHT", 64) as usize;
    assert!((1..=4096).contains(&inflight));
    println!("max_outstanding={inflight}");
    let mut rng = seed;
    let mut draw = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let ids: Vec<_> = (0..n)
        .map(|_| {
            DeviceId::from_bytes(((u128::from(draw()) << 64) | u128::from(draw())).to_le_bytes())
        })
        .collect();
    let phones = stream::iter(ids.iter().enumerate())
        .map(|(i, &d)| nodes[i % 2].register(d))
        .buffered(32)
        .collect::<Vec<_>>()
        .await;
    let mut routes = Vec::new();
    let mut readers = Vec::new();
    let duration = Duration::from_secs(secs);
    let epoch = Instant::now() + Duration::from_millis(100);
    for (i, p) in phones.into_iter().enumerate() {
        let (tx, rx) = mpsc::unbounded_channel();
        routes.push(tx);
        readers.push(tokio::spawn(device(
            nodes[i % 2].clone(),
            ids[i],
            i,
            rx,
            epoch,
            duration,
            p,
        )));
    }
    let retries = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut writes = tokio::task::JoinSet::new();
    let mut times = Vec::new();
    let mut calls = Vec::new();
    let mut entries = 0;
    let mut num = 0u64;
    let mut replays = 0;
    println!("seed={seed} devices={n} rate={rate} seconds={secs}");
    for second in 0..secs {
        let hz = rate * if second % 30 >= 25 { 3 } else { 1 };
        for tick in 0..hz {
            let at = epoch
                + Duration::from_secs(second)
                + Duration::from_nanos(tick * 1_000_000_000 / hz);
            sleep_until(at.into()).await;
            // Bound the outstanding work. Latency always includes any queueing here.
            while writes.len() >= inflight {
                let (elapsed, call) = writes.join_next().await.unwrap().unwrap();
                times.push(elapsed);
                calls.push(call);
            }
            let count = match draw() % 100 {
                0..=54 => 1,
                55..=84 => 2,
                85..=97 => 5,
                _ => 16,
            };
            let size = match draw() % 100 {
                0..=59 => 256,
                60..=89 => 1024,
                90..=97 => 4096,
                _ => 16384,
            };
            let start = if draw() % 100 < 60 {
                draw() as usize % (n / 8)
            } else {
                draw() as usize % n
            };
            let mut recipients = Vec::new();
            let mut notifications = Vec::new();
            num += 1;
            for j in 0..count {
                let index = (start + j * 37) % n;
                let mut body = vec![0; size];
                aws_lc_rs::rand::fill(&mut body).unwrap();
                let envelope = Bytes::from(body);
                recipients.push(NewEnvelope {
                    device: ids[index],
                    envelope: envelope.clone(),
                });
                notifications.push((routes[index].clone(), envelope));
                entries += 1;
            }
            let request = StoreRequest {
                expires_after: None,
                mls: None,
                idempotency_key: Some(u128::from(num).to_le_bytes()),
                payload: Payload::PerDevice(recipients),
            };
            let m = nodes[num as usize % 2].clone();
            let replay = num.is_multiple_of(100);
            replays += usize::from(replay);
            let attempts = retries.clone();
            writes.spawn(async move {
                let began = Instant::now();
                let copy = replay.then(|| request.clone());
                let mut tried = 0;
                let result = loop {
                    match m.store(request.clone()).await {
                        Ok(o) => break o,
                        Err(songbird_mailbox::MailboxError::Unavailable) if tried < 3 => {
                            tried += 1;
                            attempts.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            tokio::time::sleep(Duration::from_millis(50 * tried)).await;
                        }
                        Err(e) => panic!("send {num} count {count} size {size} {e:?}"),
                    }
                };
                let call = began.elapsed();
                let elapsed = at.elapsed();
                assert!(tried > 0 || !result.replayed);
                assert_eq!(result.seqs.len(), notifications.len());
                if let Some(retry) = copy {
                    let again = m.store(retry).await.unwrap();
                    assert!(again.replayed);
                    assert_eq!(result.seqs, again.seqs);
                }
                for ((tx, body), seq) in notifications.into_iter().zip(result.seqs) {
                    tx.send(Notice {
                        seq,
                        body,
                        scheduled: at,
                    })
                    .unwrap();
                }
                (elapsed, call)
            });
        }
        if second % 15 == 14 {
            println!(
                "offered={} second={} lag_ms={}",
                num,
                second + 1,
                epoch
                    .elapsed()
                    .saturating_sub(Duration::from_secs(second + 1))
                    .as_millis()
            );
        }
    }
    while let Some(t) = writes.join_next().await {
        let (elapsed, call) = t.unwrap();
        times.push(elapsed);
        calls.push(call);
    }
    let wrote = epoch.elapsed();
    drop(routes);
    let mut stats = Readings::default();
    for r in readers {
        let s = r.await.unwrap();
        stats.online.extend(s.online);
        stats.offline.extend(s.offline);
        stats.first.extend(s.first);
        stats.drain.extend(s.drain);
        stats.fetch.extend(s.fetch);
        stats.acks += s.acks;
    }
    assert_eq!(stats.online.len() + stats.offline.len(), entries);
    assert_eq!(times.len() as u64, num);
    let acknowledged = epoch.elapsed();
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if stream::iter(ids.iter().enumerate())
                .map(|(i, d)| nodes[1 - i % 2].count_pending(d))
                .buffer_unordered(32)
                .all(|n| async move { n.unwrap() == 0 })
                .await
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("pending mail after ACKs");
    println!(
        "unavailable_retries={}",
        retries.load(std::sync::atomic::Ordering::Relaxed)
    );
    println!(
        "PASS sends={num} entries={entries} replays={replays} acks={} write_ms={} ack_ms={} empty_ms={}",
        stats.acks,
        wrote.as_millis(),
        acknowledged.as_millis(),
        epoch.elapsed().as_millis()
    );
    show("scheduled_store", times);
    show("store", calls);
    show("online", stats.online);
    show("offline", stats.offline);
    show("reconnect_first", stats.first);
    show("reconnect_drain", stats.drain);
    show("fetch", stats.fetch);
}
