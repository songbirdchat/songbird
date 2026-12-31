//! Shared setup for the in-memory and replicated `FoundationDB` tests.
use rcgen::{
    BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    PKCS_ECDSA_P256_SHA256,
};
use songbird_client::{Client, ClientConfig, DeviceKey, Event, ResumeState};
use songbird_delivery::{DeliveryConfig, DeliveryMetrics, Directory, Shared, server};
use songbird_link::LinkTls;
use songbird_mailbox::Mailbox;
use songbird_proto::frame::{Recipient, SendStatus};
use songbird_router::direct::{Address, DirectRouter, NodeConfig};
use songbird_types::{AccountId, DeviceId};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};

struct TestKey([u8; 32]);
impl songbird_client::MailboxKeys for TestKey {
    fn load(
        &self,
    ) -> Result<
        (
            songbird_mailbox_lock::xwing::Secret,
            Option<songbird_mailbox_lock::xwing::Secret>,
        ),
        songbird_client::KeyError,
    > {
        Ok((
            songbird_mailbox_lock::xwing::Secret::from_seed(&self.0),
            None,
        ))
    }
    fn promote(&self, _: &[u8]) -> Result<(), songbird_client::KeyError> {
        Err(songbird_client::KeyError)
    }
}
const HOST: &str = "delivery.test";
const PAIRS: usize = 8;
const DEADLINE: Duration = Duration::from_secs(20);

fn tls() -> (Arc<rustls::ServerConfig>, Arc<rustls::ClientConfig>) {
    let cert = rcgen::generate_simple_self_signed(vec![HOST.into()]).unwrap();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert.cert.der().clone()).unwrap();
    let server = rustls::ServerConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.cert.der().clone()],
            rustls_pki_types::PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der()).into(),
        )
        .unwrap();
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    (Arc::new(server), Arc::new(client))
}

async fn routers(url: &str, compio: bool) -> Vec<DirectRouter> {
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
    let ca = params.self_signed(&key).unwrap().pem();
    let issuer = Issuer::new(params, key);
    let members_key = format!(
        "songbird:test-{}:routes",
        DeviceId::random().unwrap().to_hex_unredacted()
    );
    let mut nodes = Vec::new();
    for n in ["a", "b"] {
        let name = format!("delivery.{n}.songbird.internal");
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let mut p = CertificateParams::new(vec![name.clone()]).unwrap();
        p.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let cert = p.signed_by(&key, &issuer).unwrap();
        let tls = LinkTls::from_pem(
            cert.pem().as_bytes(),
            key.serialize_pem().as_bytes(),
            ca.as_bytes(),
            &name,
        )
        .unwrap();
        let listen = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let cfg = NodeConfig {
            listen,
            advertise: Address { name, addr: listen },
            tls,
            senders: vec![],
            members_key: members_key.clone(),
        };
        nodes.push(if compio {
            DirectRouter::compio_node(cfg, redis::Client::open(url).unwrap())
                .await
                .unwrap()
        } else {
            DirectRouter::node(cfg, redis::Client::open(url).unwrap())
                .await
                .unwrap()
        });
    }
    tokio::time::timeout(DEADLINE, async {
        while nodes.iter().any(|r| r.peers_up() != 1) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    nodes
}

pub(super) async fn exercise<M: Mailbox>(
    url: &str,
    compio: bool,
    secure: bool,
    count: u64,
    mailboxes: [Arc<M>; 2],
    mut register: impl AsyncFnMut(DeviceId),
) {
    let (cert, roots) = tls();
    let mut keys = vec![];
    let mut devices = vec![];
    for _ in 0..PAIRS * 2 {
        let device = DeviceId::random().unwrap();
        let (key, seed) = DeviceKey::generate(device).unwrap();
        let (_, mail_seed) = DeviceKey::generate(device).unwrap();
        let key = if mailboxes[0].device_locked() {
            key.with_mailbox_keys(Arc::new(TestKey(mail_seed)))
        } else {
            key
        };
        register(device).await;
        keys.push((device, key.public_key(), AccountId::random().unwrap()));
        devices.push((device, key, seed, mail_seed));
    }
    let (stop, rx) = watch::channel(false);
    let mut threads = vec![];
    let mut servers = vec![];
    let (stop_native, native_rx) = flume::bounded::<()>(0);
    for router in routers(url, compio).await {
        let cfg: DeliveryConfig = songbird_types::config::load_from_parts("[common]\nenvironment = \"dev\"\n[delivery]\nlisten = \"127.0.0.1:0\"\nserver_name = \"delivery.test\"\n",Vec::<(String,String)>::new(),"SONGBIRD").unwrap();
        let mut settings = cfg.delivery;
        settings.session.frames_per_sec = 1_000_000;
        settings.session.frame_burst = 1_000_000;
        settings.session.sends_per_sec = 1_000_000;
        settings.session.send_burst = 1_000_000;
        settings.session.drain_window_ms = 1;
        let shared = Arc::new(Shared::new(
            settings,
            Directory::from_accounts(keys.clone()),
            mailboxes[servers.len()].clone(),
            router,
            DeliveryMetrics::default(),
        ));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        servers.push((listener.local_addr().unwrap(), shared.clone()));
        let exit = native_rx.clone();
        let stop = rx.clone();
        let tls = secure.then(|| cert.clone());
        let (tx, mut ready) = mpsc::channel(1);
        threads.push(std::thread::spawn(move || {
            let core = songbird_runtime::Core {
                index: 0,
                count: 1,
                cpu: None,
            };
            if compio {
                assert!(tokio::runtime::Handle::try_current().is_err());
                server::direct_worker(listener, tls, shared, exit, core, |r| {
                    tx.try_send(r).is_ok()
                });
            } else {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                rt.block_on(async {
                    let l = tokio::net::TcpListener::from_std(listener).unwrap();
                    tx.try_send(Ok(())).unwrap();
                    server::serve_core(
                        l,
                        tls.map(tokio_rustls::TlsAcceptor::from),
                        shared,
                        stop,
                        core,
                    )
                    .await;
                });
            }
        }));
        ready.recv().await.unwrap().unwrap();
    }
    let mut clients = vec![];
    let mut restart = None;
    for (i, (device, key, seed, mail_seed)) in devices.into_iter().enumerate() {
        let mut cfg = ClientConfig::new(servers[i % 2].0.to_string(), HOST);
        if secure {
            cfg.tls = Some(roots.clone());
        }
        cfg.ack_delay = Duration::from_millis(5);
        if i == 0 && mailboxes[0].device_locked() {
            restart = Some((cfg.clone(), device, seed, mail_seed));
        }
        let (c, mut events) = Client::start(cfg, key, ResumeState::default());
        let first = tokio::time::timeout(DEADLINE, events.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(first, Event::Connected { .. }),
            "connect: {first:?}"
        );
        clients.push((device, c, events));
    }
    // Let initial attach drains and inter-node takeovers finish.
    tokio::time::sleep(Duration::from_millis(50)).await;
    println!("connected compio={compio} tls={secure}");
    let now = Instant::now();
    let mut tasks = tokio::task::JoinSet::new();
    while let Some((device, receiver, mut events)) = clients.pop() {
        let (_, sender, send_events) = clients.pop().unwrap();
        tasks.spawn(async move {
            let mut times = vec![];
            for expected in 1..=count {
                let mut data = vec![42u8; 256];
                data[..8].copy_from_slice(&expected.to_le_bytes());
                let body = bytes::Bytes::from(data);
                let key = *DeviceId::random().unwrap().as_bytes();
                let start = Instant::now();
                let sent = tokio::time::timeout(
                    Duration::from_secs(3),
                    sender.send(
                        key,
                        vec![Recipient {
                            device,
                            envelope: body.clone(),
                        }],
                    ),
                )
                .await
                .unwrap_or_else(|_| panic!("missing result {expected}"))
                .unwrap();
                assert_eq!(sent, SendStatus::Accepted);
                let Some(Event::Deliver { seq, envelope }) =
                    tokio::time::timeout(Duration::from_secs(3), events.recv())
                        .await
                        .unwrap_or_else(|_| panic!("missing delivery {expected}"))
                else {
                    panic!("interrupted at {expected}")
                };
                times.push(start.elapsed());
                assert_eq!(seq, expected);
                assert_eq!(envelope, body);
                receiver.ack(seq).await.unwrap();
            }
            (times, device, sender, send_events, receiver, events)
        });
    }
    let mut samples = vec![];
    let mut held = vec![];
    while let Some(t) = tasks.join_next().await {
        let (times, d, s, se, r, re) = t.unwrap();
        samples.extend(times);
        held.push((d, s, se, r, re));
    }
    let elapsed = now.elapsed();
    println!("completed {count} per pair");
    samples.sort_unstable();
    let n = samples.len();
    let metrics = &servers[1].1.metrics;
    let live = metrics.delivered_live.get();
    let drained = metrics.delivered_drained.get();
    assert_eq!(live + drained, u64::try_from(n).unwrap());
    assert!(
        live > drained,
        "expected remote notifications, got {live} live and {drained} drained"
    );
    tokio::time::timeout(DEADLINE, async {
        for (d, ..) in &held {
            while mailboxes[0].count_pending(d).await.unwrap() != 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
    })
    .await
    .unwrap();
    println!(
        "compio={compio} tls={secure} deliveries={n} live={live} drained={drained} rate={} p50_us={} p99_us={}",
        n * 1_000_000 / usize::try_from(elapsed.as_micros()).unwrap(),
        samples[n / 2].as_micros(),
        samples[n * 99 / 100].as_micros()
    );
    drop(held);
    if let Some((cfg, d, seed, mail_seed)) = restart {
        use songbird_mailbox::{NewEnvelope, Payload, StoreRequest};
        // Store without a live notification, then reconnect from persisted keys only.
        let body = bytes::Bytes::from_static(b"offline ciphertext");
        for payload in [
            Payload::PerDevice(vec![NewEnvelope {
                device: d,
                envelope: body.clone(),
            }]),
            Payload::Shared {
                devices: vec![d],
                body: body.clone(),
            },
        ] {
            mailboxes[1]
                .store(StoreRequest {
                    payload,
                    idempotency_key: None,
                    mls: None,
                    expires_after: None,
                })
                .await
                .unwrap();
        }
        let key = DeviceKey::from_seed(d, &seed)
            .unwrap()
            .with_mailbox_keys(Arc::new(TestKey(mail_seed)));
        let (client, mut events) = Client::start(cfg, key, ResumeState::default());
        tokio::time::timeout(DEADLINE, async {
            assert!(matches!(events.recv().await, Some(Event::Connected { .. })));
            for expected in 1..=2 {
                let Some(Event::Deliver { seq, envelope }) = events.recv().await else {
                    panic!("missing offline delivery")
                };
                assert_eq!(seq, expected);
                assert_eq!(envelope, body);
            }
            assert_eq!(mailboxes[0].count_pending(&d).await.unwrap(), 2);
            client.ack(2).await.unwrap();
            while mailboxes[1].count_pending(&d).await.unwrap() != 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }
    if compio && mailboxes[0].device_locked() {
        use songbird_link::{
            completion,
            devices::{DeviceRequest, decode_response},
        };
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
        let name = "delivery.control.songbird.internal";
        let listener = completion::listen(
            "127.0.0.1:0".parse().unwrap(),
            issue(name),
            "worker.".into(),
            songbird_delivery::internal::handler(servers[0].1.clone()),
        )
        .unwrap();
        let peer = |role| {
            completion::clients(vec![(listener.addr, name.into())], issue(role))
                .unwrap()
                .pop()
                .unwrap()
        };
        let worker = peer("worker.test.songbird.internal");
        let d = keys[0].0;
        let known = DeviceRequest::Known(vec![d]).encode();
        let forget = DeviceRequest::Forget(vec![d]).encode();
        assert!(
            peer("api.test.songbird.internal")
                .call(&forget, DEADLINE)
                .await
                .is_none()
        );
        assert_eq!(
            decode_response(&worker.call(&known, DEADLINE).await.unwrap(), 1),
            Some(Ok(vec![true]))
        );
        assert_eq!(
            decode_response(&worker.call(&forget, DEADLINE).await.unwrap(), 0),
            Some(Ok(vec![]))
        );
        assert_eq!(
            decode_response(&worker.call(&known, DEADLINE).await.unwrap(), 1),
            Some(Ok(vec![false]))
        );
        assert!(!mailboxes[1].knows(&d).await.unwrap());
    }
    drop(stop_native);
    if !compio {
        stop.send(true).unwrap();
    }
    for t in threads {
        tokio::task::spawn_blocking(move || t.join().unwrap())
            .await
            .unwrap();
    }
    for (_, server) in servers {
        server.router.leave().await;
    }
}
