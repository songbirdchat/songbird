//! The mailbox contract on a real FoundationDB: the tests of `crates/mailbox/tests/surreal_live.rs`,
//! with this store's own checks. `FDB_CLUSTER_FILE` names the cluster file.

mod common;

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use bytes::Bytes;
use songbird_mailbox::{Mailbox, MailboxError, MlsCommit, NewEnvelope, Payload, StoreRequest};
use songbird_trial_fdb_mailbox::{FdbConfig, FdbMailbox};
use songbird_types::DeviceId;

use crate::common::{Phones, WithPhones};

/// A mailbox of its own per test.
fn config(name: &str) -> FdbConfig {
    let file = std::env::var("FDB_CLUSTER_FILE").expect("FDB_CLUSTER_FILE");
    let run = DeviceId::random().unwrap().to_hex_unredacted();
    let mut cfg = FdbConfig::new(file, format!("{name}-{run}/").into_bytes(), [7; 32]);
    cfg.ack_interval = Duration::from_millis(20);
    cfg
}

/// Keys of one kind.
async fn count(m: &FdbMailbox, name: &str, kind: u8) -> usize {
    let at = name.len() + 1 + 32 + 1;
    let all = m.dump().await.unwrap();
    all.iter().filter(|(k, _)| k[at] == kind).count()
}

fn d(b: u8) -> DeviceId {
    DeviceId::from_bytes([b; 16])
}

fn per(items: &[(DeviceId, &'static str)]) -> StoreRequest {
    StoreRequest {
        expires_after: None,
        idempotency_key: None,
        mls: None,
        payload: Payload::PerDevice(
            items
                .iter()
                .map(|(device, e)| NewEnvelope {
                    device: *device,
                    envelope: Bytes::from_static(e.as_bytes()),
                })
                .collect(),
        ),
    }
}

async fn wait_pending(m: &FdbMailbox, dev: &DeviceId, want: u64) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if m.count_pending(dev).await.unwrap() == want {
            return;
        }
        assert!(Instant::now() < deadline, "pending never reached {want}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn store_fetch_ack_and_seq_rules() {
    let cfg = config("basic");
    let m = WithPhones::connect(cfg);
    assert_eq!(m.store_generation().await.unwrap(), 1);
    let out = m
        .store(per(&[(d(1), "a"), (d(2), "b"), (d(1), "c")]))
        .await
        .unwrap();
    assert_eq!(out.seqs, vec![1, 1, 2]);
    let got = m.fetch_after(&d(1), 0, 10).await.unwrap();
    assert_eq!(got.iter().map(|s| s.seq).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(got[1].envelope, Bytes::from_static(b"c"));
    assert_eq!(m.fetch_after(&d(1), 1, 10).await.unwrap().len(), 1);
    assert_eq!(m.fetch_after(&d(1), 0, 1).await.unwrap().len(), 1);
    m.ack_up_to(&d(1), 2).await.unwrap();
    wait_pending(&m, &d(1), 0).await;
    // seq is never reused after deletes.
    assert_eq!(m.store(per(&[(d(1), "e")])).await.unwrap().seqs, vec![3]);
    assert_eq!(m.count_pending(&d(2)).await.unwrap(), 1);
}

#[tokio::test]
async fn idempotency_replays_and_conflicts() {
    let mut cfg = config("idem");
    let commits = Arc::new(std::sync::atomic::AtomicU64::default());
    let observed = commits.clone();
    cfg.observe_commit = Some(Arc::new(move |_| {
        observed.fetch_add(1, Ordering::Relaxed);
    }));
    let m = WithPhones::connect(cfg);
    let mut req = per(&[(d(1), "a"), (d(2), "b")]);
    req.idempotency_key = Some([3; 16]);
    let first = m.store(req.clone()).await.unwrap();
    let again = m.store(req).await.unwrap();
    assert!(!first.replayed && again.replayed);
    assert_eq!(first.seqs, again.seqs);
    assert_eq!(m.count_pending(&d(1)).await.unwrap(), 1, "stored once");
    let mut other = per(&[(d(3), "c")]);
    other.idempotency_key = Some([3; 16]);
    assert_eq!(m.store(other).await, Err(MailboxError::IdempotencyConflict));
    assert_eq!(m.count_pending(&d(3)).await.unwrap(), 0);
    assert_eq!(
        commits.load(Ordering::Relaxed),
        1,
        "exclude replays and refusals"
    );
    // The record is a keyed hash: the raw key is nowhere.
    let all = m.dump().await.unwrap();
    assert!(
        all.iter()
            .all(|(k, _)| !k.windows(16).any(|w| w == [3; 16]))
    );
}

#[tokio::test]
async fn retry_follows_the_requested_device_order() {
    let m = WithPhones::connect(config("retryorder"));
    m.store(per(&[(d(1), "earlier")])).await.unwrap();
    let mut req = per(&[(d(1), "a"), (d(2), "b")]);
    req.idempotency_key = Some([5; 16]);
    assert_eq!(m.store(req.clone()).await.unwrap().seqs, [2, 1]);
    req.payload = per(&[(d(2), "b"), (d(1), "a")]).payload;
    let retry = m.store(req).await.unwrap();
    assert!(retry.replayed);
    assert_eq!(retry.seqs, [1, 2]);
    assert_eq!(m.count_pending(&d(1)).await.unwrap(), 2);
    assert_eq!(m.count_pending(&d(2)).await.unwrap(), 1);
}

#[tokio::test]
async fn retry_only_routes_entries_still_pending() {
    let m = WithPhones::connect(config("retryack"));
    let mut req = per(&[(d(1), "a"), (d(2), "b")]);
    req.idempotency_key = Some([6; 16]);
    m.store(req.clone()).await.unwrap();
    m.ack_up_to(&d(1), 1).await.unwrap();
    wait_pending(&m, &d(1), 0).await;
    let retry = m.store(req).await.unwrap();
    assert!(retry.replayed);
    assert_eq!(retry.seqs, [0, 1]);
    assert_eq!(m.count_pending(&d(1)).await.unwrap(), 0);
    assert_eq!(m.count_pending(&d(2)).await.unwrap(), 1);
}

#[tokio::test]
async fn one_bad_send_does_not_fail_its_batch() {
    let mut cfg = config("partial");
    cfg.max_per_device = 2;
    let m = Arc::new(WithPhones::connect(cfg));
    m.store(per(&[(d(9), "x"), (d(9), "y")])).await.unwrap();
    // Sent together so they share a transaction: one full mailbox, one fine send.
    let (a, b) = tokio::join!(m.store(per(&[(d(9), "z")])), m.store(per(&[(d(8), "ok")])));
    assert_eq!(a, Err(MailboxError::Full));
    assert_eq!(b.unwrap().seqs, vec![1]);
    assert_eq!(m.count_pending(&d(9)).await.unwrap(), 2);
}

#[tokio::test]
async fn shared_body_is_stored_once() {
    let cfg = config("shared");
    let m = WithPhones::connect(cfg);
    let devices: Vec<DeviceId> = (0..1000u32)
        .map(|i| {
            let mut b = [0u8; 16];
            b[..4].copy_from_slice(&i.to_be_bytes());
            DeviceId::from_bytes(b)
        })
        .collect();
    let body = Bytes::from(vec![0xAB; 4096]);
    let t0 = Instant::now();
    let out = m
        .store(StoreRequest {
            expires_after: None,
            idempotency_key: Some([1; 16]),
            mls: None,
            payload: Payload::Shared {
                devices: devices.clone(),
                body: body.clone(),
            },
        })
        .await
        .unwrap();
    let took = t0.elapsed();
    assert_eq!(out.seqs.len(), 1000);
    assert!(out.seqs.iter().all(|s| *s == 1));
    // One body; 1,000 index entries, none carrying the ciphertext.
    assert_eq!(count(&m, "shared", b'B').await, 1);
    assert_eq!(count(&m, "shared", b'M').await, 1000);
    let all = m.dump().await.unwrap();
    let holding = |(_, v): &&(Vec<u8>, Vec<u8>)| v.len() == 12 + 16 + 4096 + 16;
    assert_eq!(all.iter().filter(holding).count(), 1);
    assert_eq!(
        m.fetch_after(&devices[500], 0, 10).await.unwrap()[0].envelope,
        body
    );
    // The body is deleted when the last device acknowledges.
    for dev in &devices[..999] {
        m.ack_up_to(dev, 1).await.unwrap();
    }
    wait_pending(&m, &devices[998], 0).await;
    assert_eq!(count(&m, "shared", b'R').await, 1);
    m.ack_up_to(&devices[999], 1).await.unwrap();
    wait_pending(&m, &devices[999], 0).await;
    assert_eq!(count(&m, "shared", b'B').await, 0);
    assert_eq!(count(&m, "shared", b'S').await, 0);
    eprintln!("1,000-device shared send: {took:?}");
}

#[tokio::test]
async fn mls_commits_are_ordered_by_epoch() {
    let cfg = config("mls");
    let m = Arc::new(WithPhones::connect(cfg));
    let commit = |epoch, key: u8| StoreRequest {
        expires_after: None,
        idempotency_key: Some([key; 16]),
        mls: Some(MlsCommit {
            group: [5; 16],
            epoch,
        }),
        payload: Payload::Shared {
            devices: vec![d(1), d(2)],
            body: Bytes::from_static(b"commit"),
        },
    };
    // Ten concurrent commits from epoch 0: exactly one wins.
    let mut tasks = Vec::new();
    for k in 0..10u8 {
        let m = Arc::clone(&m);
        tasks.push(tokio::spawn(
            async move { m.store(commit(0, k + 10)).await },
        ));
    }
    let mut won = 0;
    for t in tasks {
        match t.await.unwrap() {
            Ok(_) => won += 1,
            Err(e) => assert_eq!(e, MailboxError::StaleEpoch),
        }
    }
    assert_eq!(won, 1);
    assert_eq!(m.count_pending(&d(1)).await.unwrap(), 1);
    assert!(m.store(commit(1, 50)).await.is_ok());
    assert_eq!(m.store(commit(1, 51)).await, Err(MailboxError::StaleEpoch));
}

#[tokio::test]
async fn concurrent_senders_get_gap_free_unique_seqs() {
    let cfg = config("concurrent");
    let m = Arc::new(WithPhones::connect(cfg));
    let mut tasks = Vec::new();
    for t in 0..50u8 {
        let m = Arc::clone(&m);
        tasks.push(tokio::spawn(async move {
            let mut seqs = Vec::new();
            for i in 0..20u8 {
                let mut req = per(&[(d(1), "x"), (d(t + 100), "y")]);
                req.idempotency_key = Some([t, i, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
                seqs.push(m.store(req).await.unwrap().seqs[0]);
            }
            seqs
        }));
    }
    let mut all = HashSet::new();
    for t in tasks {
        for s in t.await.unwrap() {
            assert!(all.insert(s), "duplicate seq {s}");
        }
    }
    assert_eq!(all.len(), 1000);
    assert_eq!(*all.iter().max().unwrap(), 1000);
    let stats = m.stats();
    let commits = stats.commits.load(Ordering::Relaxed);
    assert!(
        commits < 1000,
        "group commit batched {commits} transactions for 1000 sends"
    );
    eprintln!(
        "1000 sends in {commits} transactions, {} retries",
        stats.retries.load(Ordering::Relaxed)
    );
}

#[tokio::test]
async fn expiry_deletes_old_entries_and_bodies() {
    let cfg = config("expiry");
    let m = WithPhones::connect(cfg);
    m.store(per(&[(d(1), "old")])).await.unwrap();
    m.store(StoreRequest {
        expires_after: None,
        idempotency_key: None,
        mls: None,
        payload: Payload::Shared {
            devices: vec![d(1), d(2)],
            body: Bytes::from_static(b"group"),
        },
    })
    .await
    .unwrap();
    // Nothing is older than an hour.
    assert_eq!(
        m.expire_older_than(Duration::from_hours(1)).await.unwrap(),
        0
    );
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(
        m.expire_older_than(Duration::from_secs(1)).await.unwrap(),
        3
    );
    assert_eq!(m.count_pending(&d(1)).await.unwrap(), 0);
    assert_eq!(count(&m, "expiry", b'B').await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_devices_ack_in_bulk() {
    let cfg = config("bulkack");
    let m = Arc::new(WithPhones::connect(cfg));
    let devices: Vec<DeviceId> = (0..500).map(|_| DeviceId::random().unwrap()).collect();
    for round in 0..10u64 {
        let mut tasks = Vec::new();
        for d in &devices {
            let m = Arc::clone(&m);
            let d = *d;
            tasks.push(tokio::spawn(async move {
                let mut req = per(&[(d, "x")]);
                let mut k = [0u8; 16];
                k[..16].copy_from_slice(&d.as_bytes()[..]);
                k[0] ^= u8::try_from(round).unwrap();
                req.idempotency_key = Some(k);
                m.store(req).await.unwrap()
            }));
        }
        for t in tasks {
            t.await.unwrap();
        }
        for d in &devices {
            m.ack_up_to(d, round + 1).await.unwrap();
        }
    }
    for d in devices.iter().take(5) {
        wait_pending(&m, d, 0).await;
    }
    assert_eq!(count(&m, "bulkack", b'M').await, 0);
}

#[tokio::test]
async fn the_disappearing_hint_skips_then_deletes() {
    let cfg = config("disappearing");
    let m = WithPhones::connect(cfg);
    m.store(per(&[(d(1), "keep")])).await.unwrap();
    let mut short = per(&[(d(1), "gone")]);
    short.expires_after = Some(Duration::from_secs(1));
    short.idempotency_key = Some([7; 16]);
    m.store(short.clone()).await.unwrap();
    m.store(StoreRequest {
        expires_after: Some(Duration::from_secs(1)),
        idempotency_key: None,
        mls: None,
        payload: Payload::Shared {
            devices: vec![d(1), d(2)],
            body: Bytes::from_static(b"group"),
        },
    })
    .await
    .unwrap();
    assert_eq!(m.fetch_after(&d(1), 0, 10).await.unwrap().len(), 3);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    // Past the deadline: never routed or fetched, though the sweep has not run.
    let retry = m.store(short).await.unwrap();
    assert!(retry.replayed);
    assert_eq!(retry.seqs, [0]);
    let got: Vec<u64> = m
        .fetch_after(&d(1), 0, 10)
        .await
        .unwrap()
        .iter()
        .map(|s| s.seq)
        .collect();
    assert_eq!(got, vec![1]);
    assert_eq!(m.fetch_after(&d(2), 0, 10).await.unwrap().len(), 0);
    // The sweep deletes them (and the shared body) although no device fetched them.
    assert_eq!(
        m.expire_older_than(Duration::from_hours(1)).await.unwrap(),
        3
    );
    assert_eq!(m.count_pending(&d(1)).await.unwrap(), 1);
    assert_eq!(count(&m, "disappearing", b'B').await, 0);
}

/// Two nodes store for one device at once: no partition decides who may, and still every `seq` is
/// given out once and none is skipped.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nodes_that_store_for_one_device_share_its_counter() {
    let cfg = config("nodes");
    let phones = Phones::default();
    let nodes: Vec<_> = (0..3)
        .map(|_| Arc::new(WithPhones::node(cfg.clone(), Arc::clone(&phones))))
        .collect();
    let mut tasks = Vec::new();
    for i in 0..300usize {
        let m = Arc::clone(&nodes[i % 3]);
        tasks.push(tokio::spawn(async move {
            m.store(per(&[(d(1), "x")])).await.unwrap().seqs[0]
        }));
    }
    let mut seqs = Vec::new();
    for t in tasks {
        seqs.push(t.await.unwrap());
    }
    seqs.sort_unstable();
    assert_eq!(seqs, (1..=300).collect::<Vec<u64>>());
    let read = nodes[0].fetch_after(&d(1), 0, 1000).await.unwrap();
    assert_eq!(read.iter().map(|s| s.seq).collect::<Vec<_>>(), seqs);
}

#[tokio::test]
async fn the_store_learns_no_device_group_or_content_and_forgets_devices() {
    let m = WithPhones::connect(config("private"));
    m.store(StoreRequest {
        expires_after: None,
        idempotency_key: Some([4; 16]),
        mls: Some(MlsCommit {
            group: [5; 16],
            epoch: 0,
        }),
        payload: Payload::Shared {
            devices: vec![d(1), d(2)],
            body: Bytes::from_static(b"SECRET-MARKER"),
        },
    })
    .await
    .unwrap();
    m.store(per(&[(d(1), "SECRET-MARKER")])).await.unwrap();
    let all = m.dump().await.unwrap();
    for secret in [&[1; 16][..], &[2; 16], &[4; 16], &[5; 16], b"SECRET-MARKER"] {
        let seen = |b: &[u8]| b.windows(secret.len()).any(|w| w == secret);
        assert!(all.iter().all(|(k, v)| !seen(k) && !seen(v)));
    }
    assert!(m.knows(&d(1)).await.unwrap());
    m.forget(&[d(1)]).await.unwrap();
    assert!(!m.knows(&d(1)).await.unwrap());
    assert_eq!(m.fetch_after(&d(2), 0, 9).await.unwrap().len(), 1);
    m.forget(&[d(2)]).await.unwrap();
    for kind in *b"MSBRCFPK" {
        assert_eq!(count(&m, "private", kind).await, 0, "{kind}");
    }
}

/// A device that acknowledges more than it was sent gains nothing by it, and an ACK that arrives
/// after the device was deleted leaves nothing behind.
#[tokio::test]
async fn an_ack_reaches_no_further_than_the_mailbox() {
    let mut cfg = config("overack");
    cfg.max_per_device = 3;
    let m = WithPhones::connect(cfg);
    m.store(per(&[(d(1), "a")])).await.unwrap();
    m.ack_up_to(&d(1), u64::MAX).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(m.count_pending(&d(1)).await.unwrap(), 0);
    for seq in 2..=4 {
        assert_eq!(m.store(per(&[(d(1), "b")])).await.unwrap().seqs, vec![seq]);
    }
    assert_eq!(
        m.store(per(&[(d(1), "c")])).await.unwrap_err(),
        MailboxError::Full
    );
    m.forget(&[d(1)]).await.unwrap();
    m.ack_up_to(&d(1), 4).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(count(&m, "overack", b'F').await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_groups_use_multiple_writers_and_replay_once() {
    let mut cfg = config("parallel");
    cfg.writers = 8;
    let m = Arc::new(WithPhones::connect(cfg));
    let mut tasks = Vec::new();
    for i in 0..24u8 {
        let m = Arc::clone(&m);
        tasks.push(tokio::spawn(async move {
            let pair = [d(2 * i), d(2 * i + 1)];
            let request = |devices: Vec<DeviceId>| StoreRequest {
                idempotency_key: Some([i; 16]),
                mls: None,
                payload: Payload::Shared {
                    devices,
                    body: Bytes::from(vec![i]),
                },
                expires_after: None,
            };
            let (a, b) = tokio::join!(
                m.store(request(pair.to_vec())),
                m.store(request(vec![pair[1], pair[0]]))
            );
            let (a, b) = (a.unwrap(), b.unwrap());
            assert_ne!(a.replayed, b.replayed);
            assert_eq!(a.seqs, [1, 1]);
            assert_eq!(b.seqs, [1, 1]);
            for device in pair {
                let rows = m.fetch_after(&device, 0, 2).await.unwrap();
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].envelope[..], [i]);
            }
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    assert!(m.stats().fanout_writers.load(Ordering::Relaxed) > 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn overlapping_groups_on_two_nodes_preserve_both_inboxes() {
    let cfg = config("overlap");
    let phones = Phones::default();
    let nodes = [
        Arc::new(WithPhones::node(cfg.clone(), Arc::clone(&phones))),
        Arc::new(WithPhones::node(cfg, phones)),
    ];
    let mut tasks = Vec::new();
    for i in 1..=64u8 {
        let m = Arc::clone(&nodes[usize::from(i % 2)]);
        tasks.push(tokio::spawn(async move {
            let out = m
                .store(StoreRequest {
                    idempotency_key: Some([i; 16]),
                    mls: None,
                    payload: Payload::Shared {
                        devices: vec![d(0), d(i)],
                        body: Bytes::from(vec![i]),
                    },
                    expires_after: None,
                })
                .await
                .unwrap();
            assert_eq!(out.seqs[1], 1);
            (out.seqs[0], i)
        }));
    }
    let mut expected = Vec::new();
    for task in tasks {
        expected.push(task.await.unwrap());
    }
    expected.sort_unstable();
    let all = nodes[0].fetch_after(&d(0), 0, 100).await.unwrap();
    assert_eq!(all.len(), 64);
    for (row, (seq, i)) in all.iter().zip(expected) {
        assert_eq!(row.seq, seq);
        assert_eq!(row.envelope[..], [i]);
        let peer = nodes[1].fetch_after(&d(i), 0, 2).await.unwrap();
        assert_eq!(peer.len(), 1);
        assert_eq!(peer[0].envelope, row.envelope);
    }
    assert_eq!(
        all.iter().map(|r| r.seq).collect::<Vec<_>>(),
        (1..=64).collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn capacity_counts_the_whole_fanout_after_ack_and_expiry() {
    let mut cfg = config("capacity");
    cfg.max_per_device = 3;
    let m = WithPhones::connect(cfg);
    let mut gone = per(&[(d(1), "old")]);
    gone.expires_after = Some(Duration::ZERO);
    m.store(gone).await.unwrap();
    m.store(per(&[(d(1), "keep")])).await.unwrap();
    m.expire_older_than(Duration::from_hours(1)).await.unwrap();
    let send = per(&[(d(1), "a"), (d(1), "b"), (d(2), "c")]);
    assert_eq!(m.store(send.clone()).await.unwrap().seqs, [3, 4, 1]);
    assert_eq!(m.store(send.clone()).await, Err(MailboxError::Full));
    assert_eq!(m.count_pending(&d(2)).await.unwrap(), 1);
    m.ack_up_to(&d(1), 3).await.unwrap();
    wait_pending(&m, &d(1), 1).await;
    assert_eq!(m.store(send).await.unwrap().seqs, [5, 6, 2]);
}

#[tokio::test]
async fn signed_enrollment_rotation_and_verified_erasure() {
    use songbird_trial_fdb_mailbox::{lock::Phone, xwing::Secret};
    let cfg = config("enroll");
    let a = FdbMailbox::connect_compio(cfg.clone()).unwrap();
    let b = FdbMailbox::connect_compio(cfg.clone()).unwrap();
    assert_eq!(a.identity().await.unwrap(), b.identity().await.unwrap());
    let mut wrong = cfg;
    wrong.master_key = [8; 32];
    assert!(
        FdbMailbox::connect_compio(wrong)
            .unwrap()
            .identity()
            .await
            .is_err()
    );
    let epoch = a.enrollment_epoch().await.unwrap();
    let mut phone = Phone::new().unwrap();
    let old = phone.public().unwrap();
    let next = Secret::generate().unwrap().public().unwrap();
    let other = Phone::new().unwrap();
    let (x, y) = (d(1), d(2));
    assert!(a.store(per(&[(x, "no key")])).await.is_err());
    assert!(a.enroll(&x, &[0; 1216], &[], epoch).await.is_err());
    assert!(!a.enroll(&x, &old, &[], epoch).await.unwrap());
    assert!(b.enroll(&x, &next, &[], epoch).await.is_err());
    b.enroll(&y, &other.public().unwrap(), &[], epoch)
        .await
        .unwrap();
    a.store(StoreRequest {
        payload: Payload::Shared {
            devices: vec![x, y],
            body: Bytes::from_static(b"shared"),
        },
        mls: None,
        idempotency_key: None,
        expires_after: Some(Duration::from_secs(90)),
    })
    .await
    .unwrap();
    assert!(!b.enroll(&x, &old, &next, epoch).await.unwrap());
    let page = b.delivery_page(&x, 0, 10).await.unwrap();
    let packet = &page[0].envelope;
    let mut bad = packet.to_vec();
    *bad.last_mut().unwrap() ^= 1;
    assert!(phone.open_delivery(1, &bad).is_err());
    assert!(phone.open_delivery(2, packet).is_err());
    assert_eq!(phone.open_delivery(1, packet).unwrap(), b"shared");
    a.ack_up_to(&x, 1).await.unwrap();
    wait_pending(&b, &x, 0).await;
    assert_eq!(count(&a, "enroll", b'D').await, 1);
    assert!(a.enroll(&x, &old, &next, epoch).await.unwrap());
    assert!(b.enroll(&x, &old, &next, epoch).await.unwrap());
    assert!(b.enroll(&x, &old, &[], epoch).await.is_err());
    let stamp = songbird_proto::envelope::Stamp {
        key_id: [1; 8],
        commitment: [2; 32],
        stamped_at_ms: 12345,
        tag: [3; 32],
    };
    a.store(StoreRequest {
        payload: Payload::PerDevice(vec![NewEnvelope {
            device: x,
            envelope: stamp.prepend(b"new"),
        }]),
        mls: None,
        idempotency_key: None,
        expires_after: None,
    })
    .await
    .unwrap();
    assert_eq!(b.wake_seq(&x, 1, 12344).await.unwrap(), Some(2));
    assert!(
        phone
            .open_delivery(2, &b.delivery_page(&x, 1, 1).await.unwrap()[0].envelope)
            .is_err()
    );
    a.forget(&[x]).await.unwrap();
    assert!(b.enroll(&x, &next, &[], epoch).await.is_err());
    b.ack_up_to(&x, 100).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!b.knows(&x).await.unwrap());
    assert_eq!(count(&a, "enroll", b'B').await, 1);
    b.forget(&[y]).await.unwrap();
    b.forget(&[x, y]).await.unwrap();
    assert!(!a.knows(&y).await.unwrap());
    for kind in *b"CFPKMSHLTDBRN" {
        assert_eq!(count(&a, "enroll", kind).await, 0, "{}", char::from(kind));
    }
    assert!(a.store(per(&[(x, "stale writer")])).await.is_err());
}
