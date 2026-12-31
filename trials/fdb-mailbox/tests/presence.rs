//! Compio-only replicated routing comparison. Requires a disposable FDB
//! cluster and Valkey. No user data, no shared prefixes or discovery keys.
use bytes::Bytes;
use compio::{
    runtime::Runtime,
    time::{sleep, timeout},
};
use rcgen::{
    BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    PKCS_ECDSA_P256_SHA256,
};
use songbird_link::LinkTls;
use songbird_mailbox::{Mailbox, NewEnvelope, Payload, StoreRequest};
use songbird_router::{
    InboxSizes, Routed, Router,
    direct::{Address, DirectRouter, NodeConfig},
};
use songbird_trial_fdb_mailbox::{FdbConfig, FdbMailbox, lock::Phone, owners::Owner, timing};
use songbird_types::DeviceId;
use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

fn mailbox() -> FdbMailbox {
    let file = std::env::var("FDB_CLUSTER_FILE").unwrap();
    let mut secret = [0; 32];
    aws_lc_rs::rand::fill(&mut secret).unwrap();
    let prefix = format!("pr-{}:", DeviceId::random().unwrap().to_hex_unredacted());
    FdbMailbox::connect_compio(FdbConfig::new(file, prefix.into_bytes(), secret)).unwrap()
}

fn run(f: impl Future<Output = ()>) {
    assert!(tokio::runtime::Handle::try_current().is_err());
    Runtime::new()
        .unwrap()
        .block_on(async { timeout(Duration::from_secs(240), f).await.unwrap() });
}

#[test]
fn leases() {
    run(async {
        let db = mailbox();
        let store = db.owners();
        let d = DeviceId::random().unwrap();
        let a = Owner {
            node: 1,
            incarnation: 1,
            conn: 1,
        };
        let b = Owner { node: 2, ..a };
        let c = Owner {
            incarnation: 2,
            ..b
        };
        store.reconcile(&[(d, a)], |_, _| true).await.unwrap();
        store.reconcile(&[(d, b)], |_, _| true).await.unwrap();
        store.reconcile(&[(d, a)], |_, _| false).await.unwrap();
        store.renew(&[(d, a)], |_, _| true).await.unwrap();
        assert_eq!(store.lookup(&[d]).await.unwrap(), vec![Some(2)]);
        store.reconcile(&[(d, c)], |_, _| true).await.unwrap();
        store.reconcile(&[(d, b)], |_, _| false).await.unwrap();
        assert_eq!(store.lookup(&[d]).await.unwrap(), vec![Some(2)]);
        assert_eq!(db.dump().await.unwrap().len(), 2);
        assert_eq!(store.expire_for_trial().await.unwrap(), 1);
        assert_eq!(store.lookup(&[d]).await.unwrap(), vec![None]);
        store.renew(&[(d, c)], |_, _| true).await.unwrap();
        assert_eq!(store.lookup(&[d]).await.unwrap(), vec![Some(2)]);
        db.forget(&[d]).await.unwrap();
        assert_eq!(store.lookup(&[d]).await.unwrap(), vec![None]);
        assert_eq!(store.expire_for_trial().await.unwrap(), 0);
        db.wipe().await.unwrap();
    });
}

fn report(name: &str, mut samples: Vec<u128>) {
    samples.sort_unstable();
    let n = samples.len();
    let q = |p: usize| samples[(n * p).div_ceil(100) - 1];
    println!(
        "{name} n={n} p50_us={} p95_us={} p99_us={} max_us={}",
        q(50),
        q(95),
        q(99),
        q(100)
    );
}

async fn cluster(db: &FdbMailbox, owners: bool) -> (Vec<DirectRouter>, DirectRouter) {
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
    let ca = params.self_signed(&key).unwrap().pem();
    let issuer = Issuer::new(params, key);
    let issue = |name: &str| {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let mut p = CertificateParams::new(vec![name.to_owned()]).unwrap();
        p.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let cert = p.signed_by(&key, &issuer).unwrap();
        LinkTls::from_pem(
            cert.pem().as_bytes(),
            key.serialize_pem().as_bytes(),
            ca.as_bytes(),
            name,
        )
        .unwrap()
    };
    let members_key = DeviceId::random().unwrap().to_hex_unredacted();
    let client = redis::Client::open(std::env::var("SONGBIRD_TEST_VALKEY").unwrap()).unwrap();
    let mut nodes = Vec::new();
    for n in 0..3 {
        let name = format!("delivery.d{n}.songbird.internal");
        let tls = issue(&name);
        let listen = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let cfg = NodeConfig {
            listen,
            advertise: Address { name, addr: listen },
            tls,
            senders: vec!["api.".into()],
            members_key: members_key.clone(),
        };
        nodes.push(if owners {
            DirectRouter::compio_node_with_owners(cfg, client.clone(), db.owners())
                .await
                .unwrap()
        } else {
            DirectRouter::compio_node(cfg, client.clone())
                .await
                .unwrap()
        });
    }
    let sender =
        DirectRouter::compio_sender(issue("api.a.songbird.internal"), &members_key, client)
            .await
            .unwrap();
    timeout(Duration::from_secs(10), async {
        while sender.peers_up() != 3 || nodes.iter().any(|r| r.peers_up() != 2) {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    (nodes, sender)
}

const SIZES: InboxSizes = InboxSizes {
    live: 2,
    ephemeral: 2,
};

async fn settle(nodes: &[DirectRouter]) {
    timeout(Duration::from_secs(8), async {
        while nodes
            .iter()
            .any(|r| r.stats().pending_leases.load(Ordering::Acquire) > 0)
        {
            sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap();
}

async fn compare(owners: bool, rounds: usize) {
    let db = mailbox();
    let (nodes, sender) = cluster(&db, owners).await;
    let mut sessions = Vec::new();
    let mut events = Vec::new();
    let mut attach = Vec::new();
    for i in 0..192 {
        let d = DeviceId::random().unwrap();
        events.push((d, Bytes::from(vec![i as u8; 385])));
        if i % 2 == 0 {
            let at = Instant::now();
            let node = i % 3;
            sessions.push((node, nodes[node].attach(d, SIZES).await));
            attach.push(at.elapsed().as_micros());
        }
    }
    report(&format!("attach owners={owners}"), attach);
    settle(&nodes).await;
    if owners {
        let devices: Vec<_> = events.iter().map(|(d, _)| *d).collect();
        let routes = db.owners().lookup(&devices).await.unwrap();
        assert!(
            routes
                .iter()
                .enumerate()
                .all(|(i, r)| r.is_some() == (i % 2 == 0))
        );
    }
    for (width, cold) in [(2, false), (32, false), (192, false), (192, true)] {
        let mut old = Vec::new();
        let mut fast = Vec::new();
        let mut reconnect = Vec::new();
        for r in 0..rounds + 10 {
            if r % 5 == 0 {
                let idx = (r / 5) % (width / 2);
                let d = events[2 * idx].0;
                let (node, old) = &mut sessions[idx];
                let next = (*node + 1) % 3;
                let at = Instant::now();
                let new = nodes[next].attach(d, SIZES).await;
                assert!(old.signals.is_replaced());
                nodes[*node].detach(&d, old.conn).await;
                *node = next;
                *old = new;
                reconnect.push(at.elapsed().as_micros());
            }
            if cold {
                for (d, _) in events.iter_mut().skip(1).step_by(2) {
                    *d = DeviceId::random().unwrap();
                }
            }
            // Alternate ordering to avoid systematically giving either arm cold hints.
            for serial in [r % 2 == 0, r % 2 != 0] {
                if serial && owners {
                    continue;
                }
                let batch = events[..width].to_vec();
                let at = Instant::now();
                let result = if serial {
                    let mut n = 0;
                    for (d, p) in batch {
                        n += usize::from(sender.route_ephemeral(&d, p).await == Routed::Queued);
                    }
                    n
                } else {
                    sender.route_batch(batch).await
                };
                let elapsed = at.elapsed().as_micros();
                assert_eq!(result, width / 2, "width={width} round={r} owners={owners}");
                for (idx, (_, inbox)) in sessions.iter_mut().take(width / 2).enumerate() {
                    assert_eq!(inbox.ephemeral.try_recv().unwrap(), events[idx * 2].1);
                    assert!(inbox.ephemeral.try_recv().is_err());
                }
                if r >= 10 {
                    if serial {
                        old.push(elapsed);
                    } else {
                        fast.push(elapsed);
                    }
                }
            }
        }
        if !owners {
            report(&format!("serial width={width} cold={cold}"), old);
        }
        report(
            &format!("batch owners={owners} width={width} cold={cold}"),
            fast,
        );
        report(
            &format!("reconnect owners={owners} width={width} cold={cold}"),
            reconnect,
        );
    }
    let flush = Instant::now();
    settle(&nodes).await;
    let mut retries = 0;
    let mut lookups = 0;
    let mut frames = 0;
    for node in &nodes {
        let stats = node.stats();
        assert_eq!(stats.directory_errors.load(Ordering::Relaxed), 0);
        retries += stats.directory_retries.load(Ordering::Relaxed);
        lookups += stats.lookups.load(Ordering::Relaxed);
        frames += stats.batches.load(Ordering::Relaxed);
    }
    println!(
        "owners={owners} lookups={lookups} remote_frames={frames} retries={retries} flush_us={}",
        flush.elapsed().as_micros()
    );
    assert_eq!(lookups > 0 && frames > 0, owners);
    for ((node, inbox), event) in sessions.into_iter().zip(events.iter().step_by(2)) {
        nodes[node].detach(&event.0, inbox.conn).await;
    }
    settle(&nodes).await;
    assert!(db.dump().await.unwrap().is_empty());
    sender.leave().await;
    for node in nodes {
        node.leave().await;
    }
    db.wipe().await.unwrap();
}

#[test]
fn renewal_after_lost_lease() {
    run(async {
        let db = mailbox();
        let (nodes, sender) = cluster(&db, true).await;
        let d = DeviceId::random().unwrap();
        let mut inbox = nodes[0].attach(d, SIZES).await;
        settle(&nodes).await;
        let store = db.owners();
        let original = store.lookup(&[d]).await.unwrap();
        assert!(original[0].is_some());
        assert_eq!(store.expire_for_trial().await.unwrap(), 1);
        timeout(Duration::from_secs(42), async {
            while store.lookup(&[d]).await.unwrap() != original {
                sleep(Duration::from_millis(500)).await;
            }
        })
        .await
        .unwrap();
        // Remote hints have expired. Force an actual positive owner lookup.
        let mut events = vec![(d, Bytes::from_static(b"Online"))];
        for _ in 0..10 {
            events.push((DeviceId::random().unwrap(), Bytes::from_static(b"offline")));
        }
        assert_eq!(nodes[1].route_batch(events).await, 1);
        assert_eq!(
            inbox.ephemeral.try_recv().unwrap(),
            Bytes::from_static(b"Online")
        );
        nodes[0].detach(&d, inbox.conn).await;
        settle(&nodes).await;
        assert!(db.dump().await.unwrap().is_empty());
        sender.leave().await;
        for node in nodes {
            node.leave().await;
        }
    });
}

#[test]
fn routing() {
    run(async {
        let rounds = std::env::var("ROUNDS").map_or(250, |n| n.parse().unwrap());
        let reverse = std::env::var_os("REVERSE").is_some();
        for owners in [reverse, !reverse] {
            compare(owners, rounds).await;
        }
    });
}

/// Emit timings outside the measured loop. Run these tests with one test
/// thread because the optional transaction tracer is process-wide.
fn phases(shared: bool, size: usize, samples: &[timing::Sample]) {
    for s in samples {
        println!(
            "phase,{shared},{size},{},{},{},{},{},{},{},{}",
            s.end_ms,
            s.queued_us,
            s.prepare_us,
            s.commit_us,
            s.total_us,
            s.jobs,
            s.error,
            s.total_us
                .saturating_sub(s.queued_us + s.prepare_us + s.commit_us)
        );
    }
}

#[test]
#[ignore = "requires a disposable FoundationDB cluster"]
fn isolated_shared() {
    run(async {
        let n: u64 = std::env::var("SHARED_ROUNDS").map_or(1024, |v| v.parse().unwrap());
        assert!((1..=9000).contains(&n));
        let size = std::env::var("SHARED_BYTES").map_or(4096, |v| v.parse().unwrap());
        let devices: Vec<_> = (0..128).map(|_| DeviceId::random().unwrap()).collect();
        let db = mailbox();
        db.require_triple().await.unwrap();
        let mut phones = Vec::new();
        for d in &devices {
            let phone = Phone::new().unwrap();
            db.set_key(d, &phone.public().unwrap()).await.unwrap();
            phones.push(phone);
        }
        let concurrency = std::env::var("SHARED_INFLIGHT").map_or(1, |v| v.parse().unwrap());
        assert!((1..=64).contains(&concurrency));
        assert!((8..=65536).contains(&size));
        let body = |i: u64| {
            let mut value = vec![i as u8; size];
            value[..8].copy_from_slice(&i.to_be_bytes());
            Bytes::from(value)
        };
        let send = |i| {
            let db = &db;
            let req = StoreRequest {
                payload: Payload::Shared {
                    devices: devices.clone(),
                    body: body(i),
                },
                mls: None,
                expires_after: None,
                idempotency_key: Some(u128::from(i).to_be_bytes()),
            };
            async move {
                let start = Instant::now();
                let out = db.store(req).await.unwrap();
                let elapsed = start.elapsed().as_micros();
                assert!(!out.replayed);
                assert_eq!(out.seqs, vec![out.seqs[0]; 128]);
                (i, out.seqs[0], elapsed)
            }
        };
        use futures_util::{StreamExt as _, stream};
        assert_eq!(send(0).await.1, 1);
        let mut times = Vec::new();
        let mut expected = vec![None; n as usize + 1];
        expected[0] = Some(0);
        timing::enable();
        timing::drain();
        let start = Instant::now();
        let mut requests = stream::iter(1..=n).map(send).buffer_unordered(concurrency);
        while let Some((i, seq, elapsed)) = requests.next().await {
            assert!(expected[seq as usize - 1].replace(i).is_none());
            times.push(elapsed);
        }
        let elapsed_ms = start.elapsed().as_millis();
        let samples = timing::drain();
        assert_eq!(
            samples
                .iter()
                .filter(|s| s.error == 0)
                .map(|s| s.jobs)
                .sum::<usize>(),
            times.len()
        );
        phases(true, size, &samples);
        let slow = times.iter().filter(|us| **us >= 100_000).count();
        report(
            &format!(
                "isolated size={size} inflight={concurrency} elapsed_ms={elapsed_ms} over_100ms={slow}"
            ),
            times,
        );
        for idx in [0, 127] {
            let d = &devices[idx];
            let starts = db.chains(d).await.unwrap();
            let mut cursor = 0;
            while cursor <= n {
                let page = db.fetch_after(d, cursor, 64).await.unwrap();
                assert!(!page.is_empty());
                for row in page {
                    assert_eq!(row.seq, cursor + 1);
                    let opened = phones[idx].open(row.seq, &row.envelope, &starts).unwrap();
                    assert_eq!(opened, body(expected[cursor as usize].unwrap()).as_ref());
                    cursor += 1;
                }
            }
        }
        db.wipe().await.unwrap();
        db.require_triple().await.unwrap();
    });
}

#[test]
fn shared_storage() {
    run(async {
        let devices: Vec<_> = (0..128).map(|_| DeviceId::random().unwrap()).collect();
        for size in [256, 4096, 16384] {
            let stores = [mailbox(), mailbox()];
            let mut keys = [Vec::new(), Vec::new()];
            for (db, phones) in stores.iter().zip(&mut keys) {
                for d in &devices {
                    let phone = Phone::new().unwrap();
                    db.set_key(d, &phone.public().unwrap()).await.unwrap();
                    phones.push(phone);
                }
            }
            let bytes = |rows: Vec<(Vec<u8>, Vec<u8>)>| {
                rows.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>()
            };
            let mut timings = [Vec::new(), Vec::new()];
            let mut initial = [0; 2];
            let mut expected = Vec::new();
            let n = 64;
            let trace = std::env::var_os("TRACE_PHASES").is_some();
            let mut traces = [Vec::new(), Vec::new()];
            if trace {
                timing::enable();
                timing::drain();
            }
            for i in 0..=n {
                let body = Bytes::from(vec![i as u8; size]);
                // Compare both layouts under the same changing disk load.
                for arm in [i as usize % 2, 1 - i as usize % 2] {
                    let db = &stores[arm];
                    let shared = arm == 1;
                    let payload = if shared {
                        Payload::Shared {
                            devices: devices.clone(),
                            body: body.clone(),
                        }
                    } else {
                        Payload::PerDevice(
                            devices
                                .iter()
                                .map(|d| NewEnvelope {
                                    device: *d,
                                    envelope: body.clone(),
                                })
                                .collect(),
                        )
                    };
                    let req = StoreRequest {
                        payload,
                        mls: None,
                        expires_after: None,
                        idempotency_key: Some([i as u8; 16]),
                    };
                    let t = Instant::now();
                    let out = db.store(req).await.unwrap();
                    let elapsed = t.elapsed().as_micros();
                    assert!(out.seqs.iter().all(|s| *s == i + 1));
                    if trace {
                        let samples = timing::drain();
                        if i > 0 {
                            traces[arm].extend(samples);
                        }
                    }
                    if i == 0 {
                        initial[arm] = bytes(db.dump().await.unwrap());
                    } else {
                        timings[arm].push(elapsed);
                    }
                }
                expected.push(body);
            }
            for (arm, db) in stores.into_iter().enumerate() {
                let shared = arm == 1;
                let phones = &mut keys[arm];
                phases(shared, size, &traces[arm]);
                let before = initial[arm];
                let latencies = std::mem::take(&mut timings[arm]);
                let rows = db.dump().await.unwrap();
                assert_eq!(
                    rows.iter().filter(|(k, _)| k[36] == b'B').count(),
                    if shared { n as usize + 1 } else { 0 }
                );
                let used = bytes(rows) - before;
                report(
                    &format!(
                        "shared={shared} size={size} logical_bytes_per_send={}",
                        used / n as usize
                    ),
                    latencies,
                );
                for idx in [0, 127] {
                    let d = &devices[idx];
                    let starts = db.chains(d).await.unwrap();
                    let locked = db.fetch_after(d, 0, 100).await.unwrap();
                    assert_eq!(locked.len(), expected.len());
                    for (row, want) in locked.into_iter().zip(&expected) {
                        let opened = phones[idx].open(row.seq, &row.envelope, &starts).unwrap();
                        assert_eq!(opened, want.as_ref());
                    }
                }
                for d in &devices[..127] {
                    db.ack_up_to(d, n + 1).await.unwrap();
                }
                timeout(Duration::from_secs(8), async {
                    while db.count_pending(&devices[126]).await.unwrap() != 0 {
                        sleep(Duration::from_millis(10)).await;
                    }
                })
                .await
                .unwrap();
                assert_eq!(db.count_pending(&devices[127]).await.unwrap(), n + 1);
                db.forget(&devices[127..]).await.unwrap();
                let rows = db.dump().await.unwrap();
                assert!(
                    !rows
                        .iter()
                        .any(|(k, _)| matches!(k[36], b'B' | b'R' | b'M' | b'S'))
                );
                db.wipe().await.unwrap();
            }
        }
    });
}
