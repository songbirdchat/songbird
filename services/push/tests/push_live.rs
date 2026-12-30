//! The push service's gate test: sealed registrations in a real SurrealDB, jobs on a real
//! `valkey-jobs`, the service's consumer in-process, and mock APNs, FCM and Web Push providers.
//!
//! Runs when `SONGBIRD_TEST_VALKEY_JOBS` (a `redis://` URL with credentials) and
//! `SONGBIRD_TEST_SURREALDB` (`host:port`, with `SONGBIRD_TEST_SURREALDB_PASS`) are set; with
//! `SONGBIRD_REQUIRE_VALKEY=1` or `SONGBIRD_REQUIRE_SURREALDB=1` a missing server fails instead
//! of skipping. It wipes the push stream, so it must not run beside `crates/jobs`'s live tests.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::many_single_char_names,
    reason = "tests"
)]

use std::sync::Arc;
use std::time::Duration;

use songbird_accounts::push_token::{self, Registration};
use songbird_accounts::{Db, PushStore, push_index};
use songbird_jobs::queue::DEAD_KEY;
use songbird_jobs::{ConsumeConfig, Job, Queue, QueueConfig, Stream, Work};
use songbird_push::{Handler, Kind, Providers, PushMetrics};
use songbird_push_providers::apns::{Apns, ApnsConfig};
use songbird_push_providers::fcm::{Fcm, FcmConfig, ServiceAccount};
use songbird_push_providers::test_support::{
    Behaviour, MockServer, RecordedRequest, TestCa, TestSubscription, p256_pkcs8, rsa_pkcs8,
};
use songbird_push_providers::webpush::{PLAINTEXT, WebPush, WebPushConfig};
use songbird_types::DeviceId;

/// One test at a time: they share the push stream.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Env {
    valkey: String,
    registry: Arc<PushStore>,
}

async fn env() -> Option<Env> {
    let valkey = std::env::var("SONGBIRD_TEST_VALKEY_JOBS").ok();
    let surreal = std::env::var("SONGBIRD_TEST_SURREALDB").ok();
    assert!(
        valkey.is_some() || std::env::var("SONGBIRD_REQUIRE_VALKEY").is_err(),
        "SONGBIRD_REQUIRE_VALKEY is set but SONGBIRD_TEST_VALKEY_JOBS is not"
    );
    assert!(
        surreal.is_some() || std::env::var("SONGBIRD_REQUIRE_SURREALDB").is_err(),
        "SONGBIRD_REQUIRE_SURREALDB is set but SONGBIRD_TEST_SURREALDB is not"
    );
    let (valkey, addr) = (valkey?, surreal?);
    let cfg = songbird_surreal::Config {
        addr,
        host: "localhost".into(),
        tls: None,
        user: std::env::var("SONGBIRD_TEST_SURREALDB_USER").unwrap_or_else(|_| "root".into()),
        pass: std::env::var("SONGBIRD_TEST_SURREALDB_PASS").expect("SONGBIRD_TEST_SURREALDB_PASS"),
        namespace: "test".into(),
        database: format!("push_{}", DeviceId::random().unwrap().to_hex_unredacted()),
        timeout: Duration::from_secs(5),
        max_message_bytes: 16 << 20,
    };
    // The push database alone: this service never touches the registry.
    let registry = Arc::new(
        PushStore::connect(Db::connect(cfg).await.unwrap())
            .await
            .unwrap(),
    );
    Some(Env { valkey, registry })
}

async fn wipe(url: &str) {
    let client = redis::Client::open(url).unwrap();
    let mut c = client.get_multiplexed_async_connection().await.unwrap();
    let _: () = redis::cmd("DEL")
        .arg(&[
            Stream::Push.key(),
            Stream::Push.delayed_key(),
            Stream::Ring.key(),
            Stream::Ring.delayed_key(),
            DEAD_KEY,
        ])
        .query_async(&mut c)
        .await
        .unwrap();
}

async fn eventually(what: &str, mut ok: impl AsyncFnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    while !ok().await {
        assert!(tokio::time::Instant::now() < deadline, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

struct Device {
    id: DeviceId,
    index: [u8; 32],
}

fn job(d: &Device, call: bool) -> Job {
    if call {
        ring(d, 30_000)
    } else {
        Job::new(Work::Push { device: d.id }).unwrap()
    }
}

/// A ring that may still ring for `life_ms` (negative: already too late).
fn ring(d: &Device, life_ms: i64) -> Job {
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    Job::new(Work::Ring {
        device: d.id,
        until_ms: u64::try_from(now + life_ms).unwrap(),
    })
    .unwrap()
}

fn fast_consumer() -> ConsumeConfig {
    ConsumeConfig {
        housekeeping: Duration::from_millis(50),
        ..ConsumeConfig::default()
    }
}

fn for_token<'a>(reqs: &'a [RecordedRequest], token: &str) -> Vec<&'a RecordedRequest> {
    reqs.iter()
        .filter(|r| String::from_utf8_lossy(&r.body).contains(token))
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::too_many_lines, reason = "one end-to-end scenario, in phases")]
async fn offline_devices_get_one_constant_wake_up() {
    let _turn = SERIAL.lock().await;
    let Some(env) = env().await else { return };
    wipe(&env.valkey).await;

    // Keys: the push service's X25519 key (registrations are sealed to its public half) and the
    // push-index secret.
    let mut push_key = [0u8; 32];
    aws_lc_rs::rand::fill(&mut push_key).unwrap();
    let (_, push_public) = push_token::key_pair(&push_key).unwrap();
    let mut index_secret = [0u8; 32];
    aws_lc_rs::rand::fill(&mut index_secret).unwrap();

    let register = async |reg: Option<Registration>| {
        let id = DeviceId::random().unwrap();
        let index = push_index(&index_secret, &id);
        if let Some(reg) = reg {
            let sealed = push_token::seal(&push_public, &index, &reg).unwrap();
            env.registry.put(&index, &sealed).await.unwrap();
        }
        Device { id, index }
    };

    let fcm_token = "fcm-registration:token_A-1";
    let retry_token = "fcm-registration:token_R-2";
    let sub = TestSubscription::generate();

    // Mock providers.
    let ca = TestCa::new();
    let apns_mock = MockServer::apns(&ca).await;
    let fcm_mock = MockServer::fcm(&ca).await;
    let web_mock = MockServer::web_push(&ca).await;

    let apple = register(Some(Registration::Apns {
        token: vec![0xa1; 32],
        voip: Some(vec![0xb2; 32]),
    }))
    .await;
    let android = register(Some(Registration::Fcm {
        token: fcm_token.into(),
    }))
    .await;
    let unified = register(Some(Registration::WebPush {
        endpoint: format!("{}/up/opaque", web_mock.url()),
        p256dh: sub.p256dh,
        auth: sub.auth,
    }))
    .await;
    let gone = register(Some(Registration::Apns {
        token: vec![0xc3; 32],
        voip: None,
    }))
    .await;
    let flaky = register(Some(Registration::Fcm {
        token: retry_token.into(),
    }))
    .await;
    let nobody = register(None).await;

    let mut apns_cfg = ApnsConfig::new("TEAM123456", "KEYID12345", "eu.songbird.app");
    apns_cfg.base_url = apns_mock.url();
    apns_cfg.http = ca.http_config();
    let account = ServiceAccount::with_pkcs8_der(
        "songbird-test",
        "push@songbird-test.iam.gserviceaccount.com",
        &format!("{}/token", fcm_mock.url()),
        &rsa_pkcs8(),
    )
    .unwrap();
    let fcm_cfg = FcmConfig {
        base_url: fcm_mock.url(),
        http: ca.http_config(),
        ..FcmConfig::default()
    };
    let mut web_cfg = WebPushConfig::new("mailto:ops@songbird.example");
    web_cfg.http = ca.http_config();
    web_cfg.allow_insecure_for_tests = true;
    let providers = Providers {
        apns: Some(Apns::with_pkcs8_der(apns_cfg, &p256_pkcs8()).unwrap()),
        fcm: Some(Fcm::new(&fcm_cfg, account).unwrap()),
        webpush: Some(WebPush::with_pkcs8_der(web_cfg, &p256_pkcs8()).unwrap()),
    };

    let metrics = PushMetrics::default();
    let handler = Handler::new(
        Arc::clone(&env.registry),
        &index_secret,
        &push_key,
        providers,
        Duration::from_secs(1),
        metrics.clone(),
    )
    .unwrap();
    let mut qcfg = QueueConfig::new("push-test".into());
    qcfg.backoff_base = Duration::from_millis(50);
    qcfg.backoff_max = Duration::from_millis(200);
    let client = redis::Client::open(env.valkey.as_str()).unwrap();
    let queue = Arc::new(Queue::connect(client, &[9; 32], qcfg).await.unwrap());
    queue
        .ensure_groups(&[Stream::Push, Stream::Ring])
        .await
        .unwrap();
    let handler = Arc::new(handler);
    let running = songbird_push::spawn(
        Arc::clone(&queue),
        Arc::clone(&handler),
        fast_consumer(),
        fast_consumer(),
    );

    // 1. A burst per device becomes one push at once and one trailing push at the window's end:
    // never more than two, and the last message of the burst is never left without
    //    a wake-up after it.
    let mut burst = Vec::new();
    for _ in 0..5 {
        burst.extend([
            job(&apple, false),
            job(&android, false),
            job(&unified, false),
        ]);
    }
    queue.enqueue(&burst).await.unwrap();
    eventually("a leading and a trailing push per provider", async || {
        apns_mock.requests().len() == 2
            && fcm_mock.requests().len() == 2
            && web_mock.requests().len() == 2
    })
    .await;
    eventually("the burst handled", async || {
        [Kind::Apns, Kind::Fcm, Kind::WebPush]
            .iter()
            .all(|k| metrics.count(*k, "debounced") == 3 && metrics.count(*k, "deferred") == 1)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(apns_mock.requests().len(), 2);
    assert_eq!(fcm_mock.requests().len(), 2);
    assert_eq!(web_mock.requests().len(), 2);
    // Every push of a provider is the same bytes, leading or trailing.
    for m in [&apns_mock, &fcm_mock] {
        let r = m.requests();
        assert_eq!(r[0].body, r[1].body);
        assert_eq!(r[0].path, r[1].path);
    }
    // Constant content.
    let a = &apns_mock.requests()[0];
    assert_eq!(a.path, format!("/3/device/{}", hex::encode([0xa1; 32])));
    assert_eq!(a.header("apns-push-type"), Some("alert"));
    assert_eq!(
        a.body,
        br#"{"aps":{"alert":{"body":"New message","title":"Songbird"},"mutable-content":1}}"#
    );
    let f = &fcm_mock.requests()[0];
    assert_eq!(
        f.body,
        format!(
            r#"{{"message":{{"android":{{"collapse_key":"sb","priority":"HIGH","ttl":"86400s"}},"token":"{fcm_token}"}}}}"#
        )
        .as_bytes()
    );
    let w = &web_mock.requests()[0];
    assert_eq!(w.path, "/up/opaque");
    assert_eq!(sub.decrypt(&w.body).unwrap(), PLAINTEXT);

    // 2. A ring goes to the VoIP token at once (never debounced, its own stream), with expiry 0.
    queue.enqueue(&[job(&apple, true)]).await.unwrap();
    eventually("the VoIP push", async || apns_mock.requests().len() == 3).await;
    let v = &apns_mock.requests()[2];
    assert_eq!(v.path, format!("/3/device/{}", hex::encode([0xb2; 32])));
    assert_eq!(v.header("apns-push-type"), Some("voip"));
    assert_eq!(v.header("apns-expiration"), Some("0"));
    assert_eq!(v.body, b"{}");
    // On FCM and Web Push a ring is the very same message as a wake-up.
    queue
        .enqueue(&[job(&android, true), job(&unified, true)])
        .await
        .unwrap();
    eventually("rings on FCM and Web Push", async || {
        fcm_mock.requests().len() == 3 && web_mock.requests().len() == 3
    })
    .await;
    assert_eq!(fcm_mock.requests()[2].body, fcm_mock.requests()[0].body);
    assert_eq!(
        sub.decrypt(&web_mock.requests()[2].body).unwrap(),
        PLAINTEXT
    );
    // A ring past its time is dropped unsent; an Apple device without a VoIP token is not rung.
    queue
        .enqueue(&[ring(&apple, -1), ring(&gone, 30_000)])
        .await
        .unwrap();
    eventually("the late ring dropped", async || {
        metrics.rings_expired.get() == 1 && metrics.calls_without_voip.get() == 1
    })
    .await;
    assert_eq!(apns_mock.requests().len(), 3);

    // 3. An unregistered token is deleted.
    apns_mock.push(Behaviour::Unregistered);
    queue.enqueue(&[job(&gone, false)]).await.unwrap();
    eventually("the unregistered token deleted", async || {
        env.registry.get(&gone.index).await.unwrap().is_none()
    })
    .await;
    assert_eq!(metrics.count(Kind::Apns, "unregistered"), 1);
    // The other registrations stay.
    assert!(env.registry.get(&apple.index).await.unwrap().is_some());

    // 4. A provider outage (503) is retried and the push arrives later.
    fcm_mock.push(Behaviour::Unavailable);
    queue.enqueue(&[job(&flaky, false)]).await.unwrap();
    eventually("the retried push", async || {
        for_token(&fcm_mock.requests(), retry_token).len() == 2
    })
    .await;
    eventually("the retry delivered", async || {
        metrics.count(Kind::Fcm, "sent") == 4
    })
    .await;
    assert_eq!(metrics.count(Kind::Fcm, "retried"), 1);

    // 5. A device without a registration: done, nothing sent.
    let before = apns_mock.requests().len() + fcm_mock.requests().len() + web_mock.requests().len();
    queue.enqueue(&[job(&nobody, false)]).await.unwrap();
    eventually("the job without registration", async || {
        metrics.no_registration.get() == 1
    })
    .await;
    assert_eq!(
        apns_mock.requests().len() + fcm_mock.requests().len() + web_mock.requests().len(),
        before
    );

    // Nothing of a device ID (or its push index) reaches any provider.
    let mut seen = Vec::new();
    for r in apns_mock
        .requests()
        .iter()
        .chain(fcm_mock.requests().iter())
        .chain(fcm_mock.token_requests().iter())
        .chain(web_mock.requests().iter())
    {
        seen.extend_from_slice(r.path.as_bytes());
        for (k, v) in &r.headers {
            seen.extend_from_slice(k.as_bytes());
            seen.extend_from_slice(v.as_bytes());
        }
        seen.extend_from_slice(&r.body);
    }
    let seen_lower = String::from_utf8_lossy(&seen).to_ascii_lowercase();
    for d in [&apple, &android, &unified, &gone, &flaky, &nobody] {
        let raw = d.id.as_bytes();
        assert!(!seen.windows(raw.len()).any(|w| w == raw));
        assert!(!seen.windows(32).any(|w| w == d.index));
        assert!(!seen_lower.contains(&d.id.to_hex_unredacted().to_ascii_lowercase()));
        assert!(!seen_lower.contains(&hex::encode(d.index)));
        let b64 = songbird_push_providers::b64::encode_url(raw);
        assert!(!String::from_utf8_lossy(&seen).contains(&b64));
    }

    assert_eq!(queue.dead_letters().await.unwrap(), 0);
    running.stop().await;

    // 6. A ring is not delayed behind a backlog of 10,000 message wake-ups: the message consumer
    //    runs one job at a time, the ring consumer on its own.
    let running = songbird_push::spawn(
        Arc::clone(&queue),
        Arc::clone(&handler),
        ConsumeConfig {
            concurrency: 1,
            batch: 16,
            ..fast_consumer()
        },
        fast_consumer(),
    );
    let mut backlog = Vec::with_capacity(10_000);
    for _ in 0..10_000 {
        backlog.push(
            Job::new(Work::Push {
                device: DeviceId::random().unwrap(),
            })
            .unwrap(),
        );
    }
    for chunk in backlog.chunks(512) {
        queue.enqueue(chunk).await.unwrap();
    }
    let before = apns_mock.requests().len();
    let t = tokio::time::Instant::now();
    queue.enqueue(&[job(&apple, true)]).await.unwrap();
    // At least the ring: a retry left from an earlier step may reach the mock too, and an
    // exact count would then never match.
    eventually("the ring behind the backlog", async || {
        apns_mock.requests().len() > before
    })
    .await;
    let took = t.elapsed();
    let left = queue.depth(Stream::Push).await.unwrap();
    assert!(left > 5_000, "the backlog drained first ({left} left)");
    assert!(took < Duration::from_secs(2), "the ring took {took:?}");
    println!("ring behind 10,000 queued wake-ups: {took:?}, {left} still queued");
    running.stop().await;
}

#[tokio::test]
async fn provider_rejection_cannot_delete_a_replacement_from_another_node() {
    let _turn = SERIAL.lock().await;
    let Some(env) = env().await else { return };
    let api = &env.registry;
    let push = PushStore::connect(Db::connect(api.db().config_clone().unwrap()).await.unwrap())
        .await
        .unwrap();
    let index = [0x51; 32];
    let (_, public) = push_token::key_pair(&[0x35; 32]).unwrap();
    let seal = |byte| {
        push_token::seal(
            &public,
            &index,
            &Registration::Apns {
                token: vec![byte; 32],
                voip: None,
            },
        )
        .unwrap()
    };
    let first = seal(1);
    let next = seal(2);
    api.put(&index, &first).await.unwrap();
    let sent = push.get(&index).await.unwrap().unwrap();
    // The device renewed after the provider's rejected send, before deletion.
    api.put(&index, &next).await.unwrap();
    push.delete_if_current(&index, &sent).await.unwrap();
    assert!(
        api.get(&index)
            .await
            .unwrap()
            .is_some_and(|row| row.as_ref() == next.as_slice())
    );
    push.delete_if_current(&index, &next).await.unwrap();
    push.delete_if_current(&index, &next).await.unwrap();
    assert!(api.get(&index).await.unwrap().is_none());
}

/// Everything a group's wake-ups go through, on a queue database of its own.
struct GroupPush {
    queue: Arc<Queue>,
    apns: MockServer,
    fcm: MockServer,
    metrics: PushMetrics,
    public: [u8; 32],
    running: songbird_push::Running,
}

const GROUP: [u8; 16] = [0xb7; 16];

impl GroupPush {
    async fn start(env: &Env) -> Self {
        let url = format!("{}/7", env.valkey.trim_end_matches('/'));
        let client = redis::Client::open(url).unwrap();
        let mut c = client.get_multiplexed_async_connection().await.unwrap();
        let _: () = redis::cmd("FLUSHDB").query_async(&mut c).await.unwrap();
        let ca = TestCa::new();
        let (apns, fcm) = (MockServer::apns(&ca).await, MockServer::fcm(&ca).await);
        let mut apple = ApnsConfig::new("TEAM123456", "KEYID12345", "eu.songbird.app");
        apple.base_url = apns.url();
        apple.http = ca.http_config();
        let account = ServiceAccount::with_pkcs8_der(
            "songbird-test",
            "push@songbird-test.iam.gserviceaccount.com",
            &format!("{}/token", fcm.url()),
            &rsa_pkcs8(),
        )
        .unwrap();
        let google = FcmConfig {
            base_url: fcm.url(),
            http: ca.http_config(),
            ..FcmConfig::default()
        };
        let metrics = PushMetrics::default();
        let handler = Handler::new(
            Arc::clone(&env.registry),
            &[1; 32],
            &[0x42; 32],
            Providers {
                apns: Some(Apns::with_pkcs8_der(apple, &p256_pkcs8()).unwrap()),
                fcm: Some(Fcm::new(&google, account).unwrap()),
                webpush: None,
            },
            Duration::from_secs(1),
            metrics.clone(),
        )
        .unwrap();
        let mut cfg = QueueConfig::new("push-groups".into());
        cfg.backoff_base = Duration::from_millis(50);
        cfg.backoff_max = Duration::from_millis(200);
        cfg.max_attempts = 4;
        let queue = Arc::new(Queue::connect(client, &[9; 32], cfg).await.unwrap());
        queue
            .ensure_groups(&[Stream::Push, Stream::Ring])
            .await
            .unwrap();
        let running = songbird_push::spawn(
            Arc::clone(&queue),
            Arc::new(handler),
            fast_consumer(),
            fast_consumer(),
        );
        let (_, public) = push_token::key_pair(&[0x42; 32]).unwrap();
        Self {
            queue,
            apns,
            fcm,
            metrics,
            public,
            running,
        }
    }

    /// A wake-up for `reg`, sealed by its phone for `rev`, in a job that says `said`.
    async fn wake(&self, reg: &Registration, rev: u64, said: u64) {
        let sealed =
            push_token::seal_wake(&self.public, &push_token::wake_context(&GROUP, rev), reg)
                .unwrap();
        let job = Job::new(Work::Wake {
            bind: push_token::wake_context(&GROUP, said),
            address: songbird_jobs::WakeAddress::new(&sealed).unwrap(),
        })
        .unwrap();
        self.queue.enqueue(&[job]).await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_group_wakes_its_phones_with_the_constant_push_and_forgets_dead_addresses() {
    let _turn = SERIAL.lock().await;
    let Some(env) = env().await else { return };
    let p = GroupPush::start(&env).await;
    let iphone = Registration::Apns {
        token: vec![0xa1; 32],
        voip: Some(vec![0xb2; 32]),
    };
    let android = Registration::Fcm {
        token: "fcm-registration:token_G-1".into(),
    };
    // A burst in two groups the phone is in: one push now, one at the end.
    for rev in 1..=4 {
        p.wake(&iphone, rev, rev).await;
        p.wake(&android, rev, rev).await;
    }
    eventually("two pushes each", async || {
        p.apns.requests().len() == 2 && p.fcm.requests().len() == 2
    })
    .await;
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let (a, f) = (p.apns.requests(), p.fcm.requests());
    assert_eq!((a.len(), f.len()), (2, 2));
    // Exactly what a direct message sends: Apple and Google cannot tell, and it never rings.
    assert_eq!(a[0].path, format!("/3/device/{}", hex::encode([0xa1; 32])));
    assert_eq!(a[0].header("apns-push-type"), Some("alert"));
    assert_eq!(
        a[0].body,
        br#"{"aps":{"alert":{"body":"New message","title":"Songbird"},"mutable-content":1}}"#
    );
    assert_eq!(
        f[0].body,
        br#"{"message":{"android":{"collapse_key":"sb","priority":"HIGH","ttl":"86400s"},"token":"fcm-registration:token_G-1"}}"#
    );
    for r in a.iter().chain(&f) {
        let sent = format!("{} {:?} {:?}", r.path, r.headers, r.body);
        assert!(!sent.contains(&hex::encode(GROUP)));
    }

    // Sealed for another revision: nothing is sent, and nothing is kept.
    p.wake(&iphone, 1, 2).await;
    eventually("the wrong address dropped", async || {
        p.metrics.unopenable.get() == 1
    })
    .await;

    // The app is gone from this phone: Apple says so once and is not asked again.
    let gone = Registration::Apns {
        token: vec![0xc3; 32],
        voip: None,
    };
    p.apns.push(Behaviour::Unregistered);
    p.wake(&gone, 5, 5).await;
    eventually("refused once", async || {
        p.metrics.count(Kind::Apns, "unregistered") == 1
    })
    .await;
    p.wake(&gone, 6, 6).await;
    eventually("not asked again", async || {
        p.metrics.count(Kind::Apns, "refused_before") == 1
    })
    .await;
    assert_eq!(p.apns.requests().len(), 3);

    // Google is down for a moment: the push arrives when it is back.
    p.fcm.push(Behaviour::Unavailable);
    let other = Registration::Fcm {
        token: "fcm-registration:token_G-2".into(),
    };
    p.wake(&other, 7, 7).await;
    eventually("the retried push", async || {
        for_token(&p.fcm.requests(), "token_G-2").len() == 2
    })
    .await;
    // Down for longer than the attempts: no address stays behind.
    for _ in 0..8 {
        p.fcm.push(Behaviour::Unavailable);
    }
    let last = Registration::Fcm {
        token: "fcm-registration:token_G-3".into(),
    };
    p.wake(&last, 8, 8).await;
    eventually("given up", async || {
        for_token(&p.fcm.requests(), "token_G-3").len() == 4
            && p.queue.depth(Stream::Push).await.unwrap() == 0
    })
    .await;
    assert_eq!(p.queue.dead_letters().await.unwrap(), 0);
    p.running.stop().await;
}
