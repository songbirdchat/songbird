//! Two client cores exchange end-to-end encrypted 1:1 messages and
//! receipts through the real `api` and `delivery`, against the real registry (SurrealDB) and
//! `valkey-hot`. Each side has its own `SQLCipher` store; keys, the signed device list and the
//! account identity key go through the endpoints the app uses. Runs when the compose stack is
//! configured, like `send_api`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    clippy::large_futures,
    reason = "tests"
)]

use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
use bytes::Bytes;
use songbird_accounts::{Db, NewAccount, Registry};
use songbird_api::client::ApiClient;
use songbird_api::messages::{Messages, SendStack};
use songbird_api::{ApiMetrics, App};
use songbird_app_core::crypto::X25519Pair;
use songbird_app_core::messenger::{DeviceIdBytes, Messenger, Net, Received, Sealed};
use songbird_app_core::session::Local;
use songbird_app_core::store::{Status, Store};
use songbird_client::{Client, ClientConfig, DeviceKey, Event, ResumeState, State};
use songbird_delivery::{DeliveryMetrics, Directory, Shared, server};
use songbird_e2e::{SERVER_NAME, settings, test_mailbox};
use songbird_proto::frame::{Recipient, SendHints, SendStatus};
use songbird_router::LocalRouter;
use songbird_types::{AccountId, DeviceId, Secret};
use tokio::sync::{mpsc, watch};

const API: &str = "api.test";
const SYSTEM_SEED: [u8; 32] = [0x51; 32];
const KT_LOG_SEED: [u8; 32] = [0x61; 32];
const KT_VRF_SEED: [u8; 32] = [0x62; 32];

/// Each stack's key-transparency store, by its api address (tests run side by side).
static KT_STORES: std::sync::Mutex<Vec<(std::net::SocketAddr, songbird_akd::SurrealStore)>> =
    std::sync::Mutex::new(Vec::new());

fn env(name: &str) -> Option<String> {
    let v = std::env::var(name).ok();
    assert!(
        v.is_some() || std::env::var("SONGBIRD_REQUIRE_STACK").is_err(),
        "SONGBIRD_REQUIRE_STACK is set but {name} is not"
    );
    v
}

fn random32() -> [u8; 32] {
    let mut k = [0u8; 32];
    aws_lc_rs::rand::fill(&mut k).unwrap();
    k
}

/// The network for one app-core: signed `api` requests and the delivery client.
struct TestNet {
    deferred: std::sync::atomic::AtomicBool,
    proof_reads: std::sync::atomic::AtomicUsize,
    silent_sends: std::sync::atomic::AtomicUsize,
    fail_next_silent: std::sync::atomic::AtomicBool,
    /// Explicit non-storage response to a sealed contact acceptance.
    mismatch_silent: std::sync::atomic::AtomicUsize,
    directory_waits: std::sync::atomic::AtomicUsize,
    refuse_welcome: std::sync::Mutex<Option<Vec<u8>>>,
    api: ApiClient,
    addr: std::net::SocketAddr,
    ws: Arc<Client>,
    ws_addr: std::net::SocketAddr,
    /// Fails the next device-list fetch as a dropped connection would.
    fail_device_list: std::sync::atomic::AtomicBool,
    /// Fails attachment uploads (no connection) while set.
    offline_uploads: std::sync::atomic::AtomicBool,
    /// Fails group sends before they leave (no connection) while set.
    offline_groups: std::sync::atomic::AtomicBool,
    /// Sends group messages but loses the server's answer (a connection that died after the
    /// send) while set.
    lose_group_answers: std::sync::atomic::AtomicBool,
    /// Group posts kept here instead of sent, for another device to send just before its own.
    held_posts: std::sync::Mutex<Option<Vec<Vec<u8>>>>,
    /// Posts that reach the server just before this device's next one: a lost race.
    posts_ahead: std::sync::Mutex<Vec<Vec<u8>>>,
    /// The account whose device list the server answers for as if it were gone.
    gone: std::sync::Mutex<Option<[u8; 16]>>,
    /// The send replica still lacks a device present in the signed list.
    lagging_directory: std::sync::atomic::AtomicBool,
    /// Sealed sends with a wrong access key while set (a recipient who changed their profile
    /// key): the server refuses them, and app-core sends identified instead.
    stale_access: std::sync::atomic::AtomicBool,
    /// Sealed sends the server stored (`Accepted`).
    sealed: std::sync::atomic::AtomicUsize,
    /// Sealed sends the server refused, sent identified instead.
    unsealed: std::sync::atomic::AtomicUsize,
    /// Fails the next report as a dropped connection would.
    fail_report: std::sync::atomic::AtomicBool,
    /// Sealed ephemeral batches the server took.
    sealed_batches: std::sync::atomic::AtomicUsize,
}

impl Net for TestNet {
    async fn wait_for_directory(&self) {
        self.directory_waits
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    async fn private_log(&self, body: Vec<u8>) -> songbird_app_core::Result<(u16, Vec<u8>)> {
        use songbird_proto::private_group::rpc;
        use std::sync::atomic::Ordering::SeqCst;
        let kind = rpc::Frame::parse(&body).unwrap().kind;
        if kind == rpc::WELCOME {
            let mut slot = self.refuse_welcome.lock().unwrap();
            if let Some(first) = slot.as_mut() {
                if first.is_empty() {
                    *first = body;
                    return Ok((404, vec![]));
                }
                assert!(first == &body, "retry changed the saved invitation");
                *slot = None;
            }
        }
        let post = kind == rpc::POST;
        if post && self.offline_groups.load(SeqCst) {
            return Err(songbird_app_core::Error::Network);
        }
        if post {
            if let Some(held) = self.held_posts.lock().unwrap().as_mut() {
                held.push(body);
                return Err(songbird_app_core::Error::Network);
            }
            let ahead = std::mem::take(&mut *self.posts_ahead.lock().unwrap());
            for first in ahead {
                let (code, _) =
                    songbird_api::client::unsigned(self.addr, API, "POST", rpc::PATH, Some(&first))
                        .await
                        .unwrap();
                assert_eq!(code, 200, "the other post takes the slot");
            }
        }
        let (code, reply) =
            songbird_api::client::unsigned(self.addr, API, "POST", rpc::PATH, Some(&body))
                .await
                .map_err(|_| songbird_app_core::Error::Network)?;
        if post && self.lose_group_answers.load(SeqCst) {
            return Err(songbird_app_core::Error::Network);
        }
        Ok((code, reply.to_vec()))
    }
    fn defers_proofs(&self) -> bool {
        self.deferred.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn delay_transcripts(&self) -> bool {
        self.defers_proofs()
    }

    async fn api(
        &self,
        method: &str,
        path: &str,
        body: Vec<u8>,
    ) -> songbird_app_core::Result<(u16, Vec<u8>)> {
        if self.defers_proofs() && path.starts_with("/v1/kt/") {
            self.proof_reads
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            return songbird_api::client::unsigned(
                self.addr,
                API,
                method,
                path,
                (!body.is_empty()).then_some(body.as_slice()),
            )
            .await
            .map(|(code, bytes)| (code, bytes.to_vec()))
            .map_err(|_| songbird_app_core::Error::Network);
        }
        if path == "/v1/reports"
            && self
                .fail_report
                .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return Err(songbird_app_core::Error::Network);
        }
        if path == "/v1/devices/list/fetch"
            && self
                .fail_device_list
                .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return Err(songbird_app_core::Error::Network);
        }
        if path == "/v1/devices/list/fetch"
            && self
                .gone
                .lock()
                .unwrap()
                .is_some_and(|a| String::from_utf8_lossy(&body).contains(&hex::encode(a)))
        {
            return Ok((404, vec![]));
        }
        if path == "/v1/attachments"
            && self
                .offline_uploads
                .load(std::sync::atomic::Ordering::SeqCst)
        {
            return Err(songbird_app_core::Error::Network);
        }
        assert!(
            !path.starts_with("/v1/groups")
                && !path.starts_with("/v1/communities")
                && path != "/v1/log"
        );
        let has_body = !body.is_empty();
        let (authz, hash) = self
            .api
            .sign(method, path, has_body.then_some(body.as_slice()));
        let mut req = hyper::Request::builder()
            .method(method)
            .uri(path)
            .header("host", API)
            .header(songbird_api::auth::AUTHORIZATION, authz);
        if let Some(h) = hash {
            req = req.header(songbird_api::auth::CONTENT_SHA256, h);
        }
        let (status, b) = self
            .api
            .raw(req, Bytes::from(body))
            .await
            .map_err(|_| songbird_app_core::Error::Network)?;
        Ok((status, b.to_vec()))
    }

    async fn upload(
        &self,
        method: &str,
        path: &str,
        body: Vec<u8>,
    ) -> songbird_app_core::Result<(u16, Vec<u8>)> {
        let len = body.len().to_string();
        let (status, _, b) = self
            .api
            .upload_with(method, path, &[("content-length", len)], Bytes::from(body))
            .await
            .map_err(|_| songbird_app_core::Error::Network)?;
        Ok((status, b.to_vec()))
    }

    async fn fetch(&self, path: &str) -> songbird_app_core::Result<(u16, Vec<u8>, Option<String>)> {
        let (status, headers, body) =
            songbird_api::client::unsigned_full(self.addr, API, "GET", path, &[])
                .await
                .map_err(|_| songbird_app_core::Error::Network)?;
        let location = headers
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        Ok((status, body.to_vec(), location))
    }

    async fn fetch_post(&self, path: &str) -> songbird_app_core::Result<u16> {
        songbird_api::client::unsigned_body(self.addr, API, "POST", path, &[], Bytes::new())
            .await
            .map(|(s, _)| s)
            .map_err(|_| songbird_app_core::Error::Network)
    }

    async fn ephemeral(
        &self,
        device: DeviceIdBytes,
        payload: Vec<u8>,
    ) -> songbird_app_core::Result<()> {
        self.ws
            .ephemeral(DeviceId::from_bytes(device), Bytes::from(payload))
            .await
            .map_err(|_| songbird_app_core::Error::Network)
    }

    async fn attention(
        &self,
        device: DeviceIdBytes,
        payload: Vec<u8>,
    ) -> songbird_app_core::Result<()> {
        self.ws
            .attention(DeviceId::from_bytes(device), Bytes::from(payload))
            .await
            .map_err(|_| songbird_app_core::Error::Network)
    }

    async fn send(
        &self,
        idempotency_key: [u8; 16],
        hints: SendHints,
        recipients: Vec<(DeviceIdBytes, Vec<u8>)>,
    ) -> songbird_app_core::Result<SendStatus> {
        if hints.silent {
            if self
                .fail_next_silent
                .swap(false, std::sync::atomic::Ordering::SeqCst)
            {
                return Err(songbird_app_core::Error::Network);
            }
            self.silent_sends
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let r = recipients
            .into_iter()
            .map(|(d, e)| Recipient {
                device: DeviceId::from_bytes(d),
                envelope: Bytes::from(e),
            })
            .collect();
        self.ws
            .send_hinted(idempotency_key, hints, r)
            .await
            .map_err(|_| songbird_app_core::Error::Network)
    }

    /// `PUT /v1/messages/sealed` as the apps send it: unsigned, the access key in its header, on
    /// a connection of its own (`unsigned_body` makes one per request).
    async fn send_sealed(
        &self,
        idempotency_key: [u8; 16],
        hints: SendHints,
        recipients: Vec<(DeviceIdBytes, Vec<u8>)>,
        mut access: [u8; 16],
    ) -> songbird_app_core::Result<Sealed> {
        use std::sync::atomic::Ordering::SeqCst;
        if (self.lagging_directory.load(SeqCst) && !hints.silent)
            || (hints.silent
                && self
                    .mismatch_silent
                    .try_update(SeqCst, SeqCst, |n| n.checked_sub(1))
                    .is_ok())
        {
            let mismatch = songbird_proto::control::DeviceMismatch {
                extra: recipients.iter().map(|(d, _)| d.to_vec()).collect(),
                ..Default::default()
            };
            return Ok(Sealed::Sent(SendStatus::DeviceMismatch(mismatch)));
        }
        if self.stale_access.load(SeqCst) {
            access[0] ^= 1;
        }
        let frame = songbird_proto::frame::SendFrame {
            req_id: 0,
            idempotency_key,
            hints,
            payload: songbird_proto::frame::SendPayload::PerDevice(
                recipients
                    .into_iter()
                    .map(|(d, e)| Recipient {
                        device: DeviceId::from_bytes(d),
                        envelope: Bytes::from(e),
                    })
                    .collect(),
            ),
        };
        let answer = self.put_sealed(frame, access).await?;
        match &answer {
            Sealed::Sent(SendStatus::Accepted) => self.sealed.fetch_add(1, SeqCst),
            Sealed::Off | Sealed::Refused => self.unsealed.fetch_add(1, SeqCst),
            Sealed::Sent(_) => 0,
        };
        Ok(answer)
    }

    /// `PUT /v1/ephemeral/sealed` as the apps send it: unsigned, the access key in its
    /// header.
    async fn ephemeral_sealed(
        &self,
        batch: Vec<u8>,
        mut access: [u8; 16],
    ) -> songbird_app_core::Result<bool> {
        use std::sync::atomic::Ordering::SeqCst;
        if self.stale_access.load(SeqCst) {
            access[0] ^= 1;
        }
        let (status, _) = songbird_api::client::unsigned_body(
            self.addr,
            API,
            "PUT",
            "/v1/ephemeral/sealed",
            &[("unidentified-access-key", hex::encode(access))],
            Bytes::from(batch),
        )
        .await
        .map_err(|_| songbird_app_core::Error::Network)?;
        if status == 204 {
            self.sealed_batches.fetch_add(1, SeqCst);
        }
        Ok(status == 204)
    }
}

impl TestNet {
    /// `PUT /v1/messages/sealed`, unsigned, with `access` in the header.
    async fn put_sealed(
        &self,
        frame: songbird_proto::frame::SendFrame,
        access: [u8; 16],
    ) -> songbird_app_core::Result<Sealed> {
        let body = songbird_proto::frame::ClientFrame::Send(frame).to_bytes();
        let (status, reply) = songbird_api::client::unsigned_body(
            self.addr,
            API,
            "PUT",
            "/v1/messages/sealed",
            &[("unidentified-access-key", hex::encode(access))],
            body,
        )
        .await
        .map_err(|_| songbird_app_core::Error::Network)?;
        match (
            status,
            songbird_proto::ServerFrame::decode(&reply, &songbird_proto::frame::Limits::DEFAULT),
        ) {
            (200, Ok(songbird_proto::ServerFrame::SendResult { status, .. })) => {
                Ok(Sealed::Sent(status))
            }
            (401, _) => Ok(Sealed::Refused),
            (500.. | 200, _) => Err(songbird_app_core::Error::Network),
            _ => Ok(Sealed::Off),
        }
    }
}

/// One person: an account with one device, its app-core and its delivery events.
struct Person {
    account: [u8; 16],
    account_key: Ed25519KeyPair,
    core: Messenger<TestNet>,
    events: mpsc::Receiver<Event>,
    groups: mpsc::UnboundedReceiver<Received>,
}

struct Registered {
    n: NewAccount,
    account_key: Ed25519KeyPair,
    auth_seed: [u8; 32],
}

async fn register(registry: &Registry) -> Registered {
    let account_key = Ed25519KeyPair::generate().unwrap();
    let device = DeviceId::random().unwrap();
    let (_, auth_seed) = DeviceKey::generate(device).unwrap();
    let auth = DeviceKey::from_seed(device, &auth_seed).unwrap();
    let n = NewAccount {
        account: AccountId::random().unwrap(),
        identity: account_key.public_key().as_ref().try_into().unwrap(),
        device,
        auth_key: auth.public_key(),
        allowance: 3,
    };
    registry.register(&n, None).await.unwrap();
    Registered {
        n,
        account_key,
        auth_seed,
    }
}

async fn person(r: Registered, api: std::net::SocketAddr, ws: std::net::SocketAddr) -> Person {
    let mut c = ClientConfig::new(ws.to_string(), SERVER_NAME);
    c.backoff.initial = Duration::from_millis(20);
    let (mut client, events) = Client::start(
        c,
        DeviceKey::from_seed(r.n.device, &r.auth_seed).unwrap(),
        ResumeState::default(),
    );
    client.wait_for(State::Connected).await;
    let net = TestNet {
        deferred: false.into(),
        proof_reads: 0.into(),
        silent_sends: 0.into(),
        fail_next_silent: false.into(),
        mismatch_silent: 0.into(),
        directory_waits: 0.into(),
        refuse_welcome: None.into(),
        addr: api,
        api: ApiClient::new(
            api,
            API,
            r.n.device,
            Ed25519KeyPair::from_seed_unchecked(&r.auth_seed).unwrap(),
        ),
        ws: Arc::new(client),
        ws_addr: ws,
        fail_device_list: std::sync::atomic::AtomicBool::new(false),
        offline_uploads: std::sync::atomic::AtomicBool::new(false),
        offline_groups: std::sync::atomic::AtomicBool::new(false),
        lose_group_answers: std::sync::atomic::AtomicBool::new(false),
        held_posts: None.into(),
        posts_ahead: vec![].into(),
        gone: None.into(),
        lagging_directory: false.into(),
        stale_access: std::sync::atomic::AtomicBool::new(false),
        sealed: std::sync::atomic::AtomicUsize::new(0),
        unsealed: std::sync::atomic::AtomicUsize::new(0),
        fail_report: std::sync::atomic::AtomicBool::new(false),
        sealed_batches: std::sync::atomic::AtomicUsize::new(0),
    };
    let local = Local {
        account: *r.n.account.as_bytes(),
        device: *r.n.device.as_bytes(),
        identity: X25519Pair::generate().unwrap(),
    };
    let store = Store::memory(&random32()).unwrap();
    let mut core =
        Messenger::create(store, net, local, Some(songbird_send_system_public())).unwrap();
    core.publish_keys(true).await.unwrap();
    core.publish_key_packages(5, true).await.unwrap();
    core.publish_device_list(&r.account_key, |_, _| false)
        .await
        .unwrap();
    // Every app publishes a profile with its access key at registration (PROTOCOL §5.10).
    core.publish_profile(&songbird_content::profile::ProfilePlain::default(), false)
        .await
        .unwrap();
    let (tx, groups) = mpsc::unbounded_channel();
    core.on_private_event(move |event| {
        let _ = tx.send(event);
    });
    Person {
        groups,
        account: *r.n.account.as_bytes(),
        account_key: r.account_key,
        core,
        events,
    }
}

fn songbird_send_system_public() -> [u8; 32] {
    Ed25519KeyPair::from_seed_unchecked(&SYSTEM_SEED)
        .unwrap()
        .public_key()
        .as_ref()
        .try_into()
        .unwrap()
}

/// Delivers the next envelope to `p`'s app-core, then acknowledges it.
async fn pump(p: &mut Person) -> Received {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(event) = p.groups.try_recv() {
            return event;
        }
        let ids = p.core.private_group_ids().unwrap();
        if !ids.is_empty() {
            for g in ids {
                p.core.refresh_private_group(g).await.unwrap();
            }
            if let Ok(event) = p.groups.try_recv() {
                return event;
            }
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "an event within 10 s"
        );
        let Ok(ev) = tokio::time::timeout(Duration::from_millis(100), p.events.recv()).await else {
            continue;
        };
        if let Event::Deliver { seq, envelope } = ev.expect("events open") {
            let r = p.core.receive(&envelope).await.unwrap();
            p.core.net().ws.ack(seq).await.unwrap();
            // Delivered receipts wait in a queue; the app's session sends them right
            // after it takes its mail, as this does.
            if p.core.receipts_waiting().unwrap() {
                p.core.flush_receipts().await.unwrap();
            }
            // The server's notice that this account's devices changed is a system message
            // here; the app hears it as `OwnDevicesChanged`.
            if r == Received::OwnDevicesChanged {
                return Received::System;
            }
            return r;
        }
    }
}

async fn stack() -> Option<(Arc<App>, Person, Person, watch::Sender<bool>)> {
    let (app, alice, bob, _, stop) = stack3().await?;
    Some((app, alice, bob, stop))
}

/// [`stack`] with a third person.
async fn stack3() -> Option<(Arc<App>, Person, Person, Person, watch::Sender<bool>)> {
    let surreal = env("SONGBIRD_TEST_SURREALDB")?;
    let hot = env("SONGBIRD_TEST_VALKEY")?;
    let s3_addr = env("SONGBIRD_TEST_RUSTFS")?;
    let s3 = songbird_s3::Client::new(songbird_s3::Config::new(
        s3_addr,
        format!("clients-{}", &hex::encode(random32())[..12]),
        Secret::new(env("SONGBIRD_TEST_RUSTFS_ACCESS_KEY")?),
        Secret::new(env("SONGBIRD_TEST_RUSTFS_SECRET_KEY")?),
    ))
    .unwrap();
    s3.create_bucket().await.unwrap();
    let cfg = songbird_surreal::Config {
        addr: surreal,
        host: "localhost".into(),
        tls: None,
        user: std::env::var("SONGBIRD_TEST_SURREALDB_USER").unwrap_or_else(|_| "root".into()),
        pass: std::env::var("SONGBIRD_TEST_SURREALDB_PASS").unwrap(),
        namespace: "test".into(),
        database: format!(
            "clients_{}",
            DeviceId::random().unwrap().to_hex_unredacted()
        ),
        timeout: Duration::from_secs(30),
        max_message_bytes: 16 << 20,
    };
    let db = Db::connect(cfg.clone()).await.unwrap();
    let akd_store = songbird_akd::SurrealStore::connect(Arc::new(Db::connect(cfg).await.unwrap()))
        .await
        .unwrap();
    let registry = Arc::new(Registry::connect(db).await.unwrap());
    let (alice, bob, carol) = (
        register(&registry).await,
        register(&registry).await,
        register(&registry).await,
    );
    // The production send policy: franking stamps and the contact gate (requests, access keys).
    let secret = random32();
    let limits = songbird_send::RequestLimits::default();
    // One gate key for the send gate, blocks and reports, as a deployment has.
    let keys = songbird_send::GateKeys::from_cluster_secret(&random32()).unwrap();
    let moderation = songbird_keys::provisioning::ProvisioningKey::generate().unwrap();
    let gate: Arc<dyn songbird_send::Gate> = Arc::new(songbird_send::RegistryGate::new(
        Arc::clone(&registry),
        songbird_valkey::ValkeyConn::connect(redis::Client::open(hot.as_str()).unwrap())
            .await
            .unwrap(),
        keys.clone(),
        limits,
    ));
    let policy = || songbird_send::Policy {
        franking: Some(songbird_send::Franker::from_secret(&secret).unwrap()),
        gate: Some(Arc::clone(&gate)),
        max_broadcast_accounts: limits.max_broadcast_accounts,
        standings: None,
    };

    let mailbox = Arc::new(test_mailbox().await);
    let router = Arc::new(LocalRouter::new());
    let mut cfg = settings();
    cfg.listen = "127.0.0.1:0".parse().unwrap();
    let listener = tokio::net::TcpListener::bind(cfg.listen).await.unwrap();
    let ws_addr = listener.local_addr().unwrap();
    let shared = Arc::new(
        Shared::new(
            cfg,
            Directory::from_registry(&registry).await.unwrap(),
            Arc::clone(&mailbox),
            Arc::clone(&router),
            DeliveryMetrics::default(),
        )
        .with_policy(policy()),
    );
    let (stop, stop_rx) = watch::channel(false);
    tokio::spawn(server::serve(
        listener,
        None,
        Arc::clone(&shared),
        stop_rx.clone(),
    ));
    // Profiles (access keys) reach the directory snapshot as a deployment's do.
    tokio::spawn(songbird_delivery::directory::follow_registry(
        Arc::clone(&registry),
        Arc::clone(&shared.directory),
        Arc::clone(&shared.generation),
        registry.directory_version().await.unwrap(),
        Duration::from_millis(50),
        stop_rx.clone(),
    ));

    let metrics = ApiMetrics::default();
    let (push, _pushes) = songbird_send::Pusher::new(metrics.push.clone());
    let hot_client = redis::Client::open(hot.as_str()).unwrap();
    let messages = Messages {
        path: Box::new(SendStack {
            directory: Arc::clone(&shared.directory),
            mailbox: Arc::clone(&mailbox),
            router: Arc::clone(&router),
            push,
            metrics: metrics.send.clone(),
            policy: policy(),
        }),
        limits: songbird_proto::Limits::DEFAULT,
        sends_per_sec: 50,
        send_burst: 200,
        group_sends_per_sec: 50,
        group_send_burst: 200,
        rate_key: songbird_api::messages::rate_key(&random32()).unwrap(),
        metrics: metrics.send.clone(),
        groups: Some(songbird_api::groups::Groups::new(&random32()).unwrap()),
    };
    let app = Arc::new(App {
        plans: songbird_api::plans::Plans::default(),
        calls: {
            let lk = env("SONGBIRD_TEST_LIVEKIT")?;
            let calls = songbird_calls::Calls::new(
                &random32(),
                &env("SONGBIRD_TEST_LIVEKIT_KEY")?,
                zeroize::Zeroizing::new(env("SONGBIRD_TEST_LIVEKIT_SECRET")?),
                &lk.replacen("http", "ws", 1),
                &lk,
                None,
                songbird_calls::CallLimits::default(),
            )
            .unwrap();
            Some(songbird_api::calls::CallsApi {
                calls: Arc::new(calls),
                metrics: ApiMetrics::default().calls.clone(),
            })
        },
        requests: Some(songbird_api::requests::Requests::new(
            keys.clone(),
            songbird_api::abuse::AbuseLimits::default(),
            songbird_api::requests::RequestsMetrics::default(),
        )),
        reports: Some(songbird_api::reports::Reports::new(
            songbird_send::Frankers {
                current: songbird_send::Franker::from_secret(&secret).unwrap(),
                previous: Vec::new(),
            },
            keys.clone(),
            moderation.public(),
            songbird_api::config::ReportSettings {
                moderation_key: hex::encode(moderation.public()),
                retention_days: 30,
                window_days: 30,
                per_hour: 100,
                burst: 20,
            },
            songbird_api::abuse::AbuseLimits::default(),
            songbird_api::reports::ReportMetrics::default(),
        )),
        support: None,
        server_name: API.into(),
        push_store: Arc::new(
            songbird_accounts::PushStore::beside(&registry)
                .await
                .unwrap(),
        ),
        registry: Arc::clone(&registry),
        s3,
        queue: Arc::new(
            songbird_jobs::Queue::connect(
                hot_client.clone(),
                &[3; 32],
                songbird_jobs::QueueConfig::new(format!(
                    "gate-a2-{}",
                    &hex::encode(random32())[..8]
                )),
            )
            .await
            .unwrap(),
        ),
        hot: songbird_valkey::ValkeyConn::connect(hot_client)
            .await
            .unwrap(),
        push_public: [0; 32],
        push_index_secret: [9; 32],
        limits: songbird_api::config::AttachmentLimits::default(),
        media: Some(songbird_api::media::Media::new(
            songbird_api::config::MediaBudgets {
                grants_per_hour: 10_000,
                grant_burst: 1_000,
                bytes_per_day: 1 << 34,
            },
            songbird_api::config::MediaDownloads {
                per_hour: 100_000,
                burst: 10_000,
                ..songbird_api::config::MediaDownloads::default()
            },
            &random32(),
        )),
        metrics,
        messages: Some(messages),
        registration: None,
        usernames: None,
        keys: Some(
            songbird_api::keys::KeyDirectory::new(
                songbird_api::config::KeySettings {
                    secret: songbird_types::SecretRef::Env("UNUSED".into()),
                    system_key: None,
                    max_stored: 200,
                    refill_below: 10,
                    throttle: songbird_api::config::KeyThrottle::default(),
                    devices: songbird_api::config::DeviceSettings::default(),
                },
                &random32(),
                Some(&SYSTEM_SEED),
                songbird_api::keys::KeyMetrics::default(),
            )
            .unwrap(),
        ),
        storage: None,
        vault: None,
        kt: Some(
            songbird_api::kt::Transparency::new(
                songbird_api::config::KtSettings {
                    secret: songbird_types::SecretRef::Env("UNUSED".into()),
                    log_key: songbird_types::SecretRef::Env("UNUSED".into()),
                    vrf_key: songbird_types::SecretRef::Env("UNUSED".into()),
                    fetches_per_hour: 100_000,
                    fetch_burst: 10_000,
                },
                &random32(),
                &KT_LOG_SEED,
                &KT_VRF_SEED,
                akd_store.clone(),
            )
            .unwrap(),
        ),
        profiles: Some(
            songbird_api::profiles::Profiles::new(
                songbird_api::config::ProfileSettings {
                    secret: songbird_types::SecretRef::Env("UNUSED".into()),
                    // On, as deployed: every test here sends contacts' messages sealed.
                    certificate_key: None,
                    sealed_sender: true,
                    certificate_hours: 24,
                    fetches_per_hour: 600,
                    fetch_burst: 120,
                    sealed_per_hour: 3_600,
                    sealed_per_account_hour: 3_600,
                    sealed_burst: 200,
                    presence_per_hour: 1_000_000,
                    presence_burst: 20_000,
                    policy_updates_per_hour: 120,
                    policy_update_burst: 20,
                    ipv4_prefix: 24,
                    ipv6_prefix: 48,
                },
                &random32(),
                None,
                songbird_api::profiles::ProfileMetrics::default(),
            )
            .unwrap(),
        ),
        devices: Some(
            songbird_api::devices::Devices::new(
                songbird_api::config::DeviceSettings::default(),
                &songbird_api::config::KeyThrottle::default(),
                &random32(),
                Some(&SYSTEM_SEED),
                songbird_api::devices::DeviceMetrics::default(),
            )
            .unwrap(),
        ),
    });
    let api_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_addr = api_listener.local_addr().unwrap();
    tokio::spawn(songbird_api::server::serve(
        api_listener,
        None,
        Arc::clone(&app),
        64,
        stop_rx,
    ));
    KT_STORES.lock().unwrap().push((api_addr, akd_store));
    let alice = person(alice, api_addr, ws_addr).await;
    let bob = person(bob, api_addr, ws_addr).await;
    let carol = person(carol, api_addr, ws_addr).await;
    // Let the directory follower see the profiles.
    tokio::time::sleep(Duration::from_millis(300)).await;
    Some((app, alice, bob, carol, stop))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_app_cores_exchange_messages_and_receipts_end_to_end() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let _ = &alice.account_key;
    // Alice writes first, as a message request (she has no access key of Bob's): she resolves
    // Bob's identity and signed list, fetches his bundle, starts a session (PQXDH) and sends,
    // franked; the server stamps and accepts it (one tick).
    let id = alice
        .core
        .send_text(&bob.account, "Hello Bob, this is end-to-end")
        .await
        .unwrap();
    let mine = alice
        .core
        .store
        .message(&alice.account, &id)
        .unwrap()
        .unwrap();
    assert_eq!(mine.status, Status::Sent);

    // Bob receives, decrypts, stores; his app-core sends a delivery receipt back.
    let Received::Message(m) = pump(&mut bob).await else {
        panic!("a message")
    };
    assert_eq!(m.text, "Hello Bob, this is end-to-end");
    assert_eq!((m.chat, m.author, m.id), (alice.account, alice.account, id));
    assert_eq!(bob.core.store.chats().unwrap()[0].unread, 1);
    // A stranger's first message is a request on Bob's side; Alice wrote, so not on hers.
    assert!(bob.core.is_request(&alice.account).unwrap());
    assert!(!alice.core.is_request(&bob.account).unwrap());

    // Alice gets the receipt: two ticks.
    assert_eq!(
        pump(&mut alice).await,
        Received::Status {
            id,
            status: Status::Delivered
        }
    );

    // Bob reads the request: nothing reaches Alice while it is one. He accepts it:
    // Alice is told, then the read receipt held back goes.
    bob.core.mark_read(&alice.account).await.unwrap();
    bob.core.accept_request(&alice.account).await.unwrap();
    assert_eq!(pump(&mut alice).await, Received::Nothing);
    bob.core.send_held_reads(&alice.account).await.unwrap();
    assert_eq!(
        pump(&mut alice).await,
        Received::Status {
            id,
            status: Status::Read
        }
    );
    assert_eq!(
        alice
            .core
            .store
            .message(&alice.account, &id)
            .unwrap()
            .unwrap()
            .status,
        Status::Read
    );

    // Bob answers on the session Alice started; from then on both send as contacts, with each
    // other's access key.
    for i in 0..3 {
        let b = bob
            .core
            .send_text(&alice.account, &format!("reply {i}"))
            .await
            .unwrap();
        let Received::Message(m) = pump(&mut alice).await else {
            panic!("a reply")
        };
        assert_eq!((m.id, m.text.as_str()), (b, format!("reply {i}").as_str()));
        assert!(matches!(
            pump(&mut bob).await,
            Received::Status {
                status: Status::Delivered,
                ..
            }
        ));
        let a = alice
            .core
            .send_text(&bob.account, &format!("again {i}"))
            .await
            .unwrap();
        let Received::Message(m) = pump(&mut bob).await else {
            panic!("a message")
        };
        assert_eq!(m.id, a);
        assert!(matches!(
            pump(&mut alice).await,
            Received::Status {
                status: Status::Delivered,
                ..
            }
        ));
    }
    assert!(!bob.core.is_request(&alice.account).unwrap());
    // Search runs over the encrypted store.
    assert_eq!(bob.core.store.search("end-to-end", 10).unwrap().len(), 1);
    assert_eq!(
        alice
            .core
            .store
            .messages(&bob.account, None, 50)
            .unwrap()
            .len(),
        7
    );
}

/// Sealed sender end to end: once two people have each other's profile key, their
/// messages, receipts and replies go sealed, unsigned, and arrive attributed to the right sender
/// (the sealed layer and the sender's signed device list, no server certificate). A request is
/// never sealed. A stale access key is refused by the server and the message goes identified.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn contacts_write_sealed_and_a_stale_key_falls_back() {
    use std::sync::atomic::Ordering::SeqCst;
    let Some((app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let sealed = |p: &Person| p.core.net().sealed.load(SeqCst);
    let unsealed = |p: &Person| p.core.net().unsealed.load(SeqCst);
    let server_sealed = || app.profiles.as_ref().unwrap().metrics.sealed.get();
    // A request: identified, never sealed (Alice has no access key of Bob's).
    let first = alice.core.send_text(&bob.account, "hi Bob").await.unwrap();
    assert_eq!((sealed(&alice), unsealed(&alice)), (0, 0));
    let Received::Message(m) = pump(&mut bob).await else {
        panic!("a message")
    };
    assert_eq!((m.author, m.id), (alice.account, first));
    // The request shared Alice's profile key; Bob accepts and replies: sealed.
    bob.core.accept_request(&alice.account).await.unwrap();
    let before = sealed(&bob);
    let reply = bob
        .core
        .send_text(&alice.account, "hi Alice")
        .await
        .unwrap();
    assert!(sealed(&bob) > before, "Bob's reply went sealed");
    let m = next_message(&mut alice).await;
    assert_eq!(
        (m.chat, m.author, m.id, m.text.as_str()),
        (bob.account, bob.account, reply, "hi Alice")
    );
    // Bob's reply shared his profile key: Alice's next message goes sealed too.
    let before = sealed(&alice);
    let next = alice
        .core
        .send_text(&bob.account, "sealed now")
        .await
        .unwrap();
    assert!(sealed(&alice) > before, "Alice's message went sealed");
    assert_eq!(unsealed(&alice), 0);
    let m = next_message(&mut bob).await;
    assert_eq!(
        (m.chat, m.author, m.id),
        (alice.account, alice.account, next)
    );
    assert!(
        server_sealed() >= 2,
        "the server took them on the sealed path"
    );
    // A stale access key: the server refuses the sealed send (401) and it goes identified,
    // still from Alice, still once.
    alice.core.net().stale_access.store(true, SeqCst);
    let stale = alice
        .core
        .send_text(&bob.account, "after a key change")
        .await
        .unwrap();
    assert!(unsealed(&alice) >= 1);
    let m = next_message(&mut bob).await;
    assert_eq!(
        (m.author, m.id, m.text.as_str()),
        (alice.account, stale, "after a key change")
    );
}

/// The next message `p` receives, pumping past receipts and notes.
async fn next_message(p: &mut Person) -> songbird_app_core::store::MessageRow {
    for _ in 0..8 {
        if let Received::Message(m) = pump(p).await {
            return m;
        }
    }
    panic!("no message")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_request_is_accepted_or_deleted_without_a_reply() {
    use std::sync::atomic::Ordering::SeqCst;
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    alice
        .core
        .send_text(&bob.account, "Hi, we met at the conference")
        .await
        .unwrap();
    assert!(matches!(pump(&mut bob).await, Received::Message(_)));
    assert!(matches!(
        pump(&mut alice).await,
        Received::Status {
            status: Status::Delivered,
            ..
        }
    ));
    assert!(bob.core.is_request(&alice.account).unwrap());
    // Refuse the initial acceptance and one retry. A persistent mismatch
    // must return control to the caller without any stored response.
    let before = bob.core.net().sealed.load(SeqCst);
    bob.core.net().mismatch_silent.store(3, SeqCst);
    assert!(matches!(
        bob.core.accept_request(&alice.account).await,
        Err(songbird_app_core::Error::Server(409))
    ));
    assert_eq!(bob.core.net().directory_waits.load(SeqCst), 1);
    assert_eq!(bob.core.net().mismatch_silent.load(SeqCst), 1);
    assert_eq!(bob.core.net().sealed.load(SeqCst), before);
    // A new attempt hits the final mismatch, refreshes the verified list
    // and delivers one response to Alice without a chat message.
    bob.core.accept_request(&alice.account).await.unwrap();
    assert_eq!(bob.core.net().directory_waits.load(SeqCst), 2);
    assert_eq!(bob.core.net().mismatch_silent.load(SeqCst), 0);
    assert_eq!(bob.core.net().sealed.load(SeqCst), before + 1);
    assert!(!bob.core.is_request(&alice.account).unwrap());
    assert_eq!(pump(&mut alice).await, Received::Nothing);
    assert!(
        alice
            .core
            .store
            .profile_key(&bob.account)
            .unwrap()
            .is_some()
    );
    // Deleting a chat removes it and its messages from Bob's store; Alice is not told.
    bob.core.delete_chat(&alice.account).unwrap();
    assert_eq!(bob.core.store.chats().unwrap(), Vec::new());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_photo_goes_encrypted_and_arrives_verified() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    // A file larger than one 64 KiB chunk, so the stream crosses chunks.
    let photo: Vec<u8> = (0..300_000u32)
        .map(|i| u8::try_from(i % 241).unwrap())
        .collect();
    let meta = songbird_app_core::attachments::FileMeta {
        content_type: "image/jpeg".into(),
        file_name: "IMG_0001.jpg".into(),
        width: 1200,
        height: 900,
        ..Default::default()
    };
    let id = alice
        .core
        .send_files(&bob.account, vec![(photo.clone(), meta)], "")
        .await
        .unwrap();
    let Received::Message(m) = pump(&mut bob).await else {
        panic!("a message")
    };
    assert_eq!((m.id, m.text.as_str()), (id, "Photo"));
    // Bob's app-core reads the pointer from the stored content and downloads the object.
    let content =
        <songbird_content::schema::Content as prost::Message>::decode(m.content.as_slice())
            .unwrap();
    let Some(songbird_content::schema::content::Body::Data(d)) = content.body else {
        panic!("data")
    };
    let Some(songbird_content::schema::data_message::Kind::Message(msg)) = d.kind else {
        panic!("message")
    };
    let pointer = &msg.attachments[0];
    assert_eq!(pointer.size, 300_000);
    // A changed digest is refused before any byte is trusted (and nothing is confirmed).
    let mut forged = pointer.clone();
    forged.digest[0] ^= 1;
    assert!(
        songbird_app_core::attachments::download(bob.core.net(), &forged)
            .await
            .is_err()
    );
    // The app's path: `file` downloads, verifies, confirms and keeps it (encrypted in the store);
    // the next read comes from the store, and the sender has its own copy already.
    let author = alice.account;
    assert_eq!(&*bob.core.file(&author, &id, 0).await.unwrap(), &photo);
    assert!(bob.core.store.file(&author, &id, 0).unwrap().is_some());
    assert_eq!(&*bob.core.file(&author, &id, 0).await.unwrap(), &photo);
    assert_eq!(&*alice.core.file(&author, &id, 0).await.unwrap(), &photo);
    // Its one recipient device confirmed it: the server deleted the object.
    assert!(
        songbird_app_core::attachments::download(bob.core.net(), pointer)
            .await
            .is_err()
    );
}

/// Photos picked together go one after another to someone never messaged before (the first one
/// opens the session); every one must arrive, the first included (found on two iPhones: an
/// album of five arrived as four).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn photos_sent_together_to_a_new_contact_all_arrive() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let mut sent = Vec::new();
    for n in 0..5u8 {
        let photo: Vec<u8> = (0..20_000u32)
            .map(|i| u8::try_from(i % 256).unwrap() ^ n)
            .collect();
        let meta = songbird_app_core::attachments::FileMeta {
            content_type: "image/jpeg".into(),
            file_name: format!("IMG_{n}.jpg"),
            width: 1200,
            height: 900,
            ..Default::default()
        };
        sent.push(
            alice
                .core
                .send_files(&bob.account, vec![(photo, meta)], "")
                .await
                .unwrap(),
        );
    }
    let mut got = Vec::new();
    while got.len() < sent.len() {
        if let Received::Message(m) = pump(&mut bob).await {
            got.push(m.id);
        }
    }
    assert_eq!(got, sent, "every photo arrives, in order");
}

/// An album's items carry its id, their places and each photo's blurred stand-in to the other
/// side, whatever order they are read in.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_album_arrives_with_its_places_and_stand_ins() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let album = [7u8; 16];
    for index in 0..4u32 {
        let meta = songbird_app_core::attachments::FileMeta {
            content_type: "image/jpeg".into(),
            file_name: format!("IMG_{index}.jpg"),
            width: 4,
            height: 3,
            blurhash: "LEHV6nWB2yk8pyo0adR*.7kCMdnj".into(),
            ..Default::default()
        };
        let a = songbird_app_core::attachments::AlbumRef {
            id: album,
            index,
            count: 4,
        };
        alice
            .core
            .send_files_in(
                &bob.account,
                vec![(vec![u8::try_from(index).unwrap(); 900], meta)],
                "",
                Some(a),
            )
            .await
            .unwrap();
    }
    let mut places = Vec::new();
    while places.len() < 4 {
        if let Received::Message(m) = pump(&mut bob).await {
            let a = songbird_app_core::messenger::album_in(&m.content).expect("an album item");
            assert_eq!((a.id, a.count), (album, 4));
            let p = songbird_app_core::messenger::attachments_of(&m.content);
            assert_eq!(p[0].blurhash, "LEHV6nWB2yk8pyo0adR*.7kCMdnj");
            places.push(a.index);
        }
    }
    assert_eq!(places, vec![0, 1, 2, 3]);
}

/// A photo sent without a connection is kept: stored as Sending with its own id and
/// this device's copy, sent on the next flush with that same id, and only once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_photo_sent_offline_goes_later_with_its_own_id_once() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    // A first message, so sessions and device lists are in place.
    alice.core.send_text(&bob.account, "hi").await.unwrap();
    assert!(matches!(pump(&mut bob).await, Received::Message(_)));
    alice
        .core
        .net()
        .offline_uploads
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let photo = vec![42u8; 5000];
    let meta = songbird_app_core::attachments::FileMeta {
        content_type: "image/jpeg".into(),
        file_name: "IMG_9.jpg".into(),
        ..Default::default()
    };
    let id = alice
        .core
        .send_files(&bob.account, vec![(photo.clone(), meta)], "")
        .await
        .expect("kept, not refused");
    let me = alice.account;
    let row = alice.core.store.message(&me, &id).unwrap().unwrap();
    assert_eq!(row.status, Status::Sending);
    assert_eq!(
        &*alice.core.store.file(&me, &id, 0).unwrap().unwrap(),
        &photo
    );
    // Still offline: the flush leaves it waiting.
    assert!(alice.core.flush_outbox().await.is_err());
    // Back online: it goes, with the id it was written with.
    alice
        .core
        .net()
        .offline_uploads
        .store(false, std::sync::atomic::Ordering::SeqCst);
    alice.core.flush_outbox().await.unwrap();
    let got = loop {
        if let Received::Message(m) = pump(&mut bob).await {
            break m;
        }
    };
    assert_eq!(got.id, id);
    assert_eq!(&*bob.core.file(&me, &id, 0).await.unwrap(), &photo);
    // Nothing is left to send: another flush sends nothing more.
    alice.core.flush_outbox().await.unwrap();
    let again = tokio::time::timeout(Duration::from_millis(800), bob.events.recv()).await;
    assert!(
        !matches!(again, Ok(Some(Event::Deliver { .. }))),
        "no second copy"
    );
}

/// Nothing arrives at `p` for a while (no second copy of anything).
async fn quiet(p: &mut Person) -> bool {
    !matches!(
        tokio::time::timeout(Duration::from_millis(800), p.events.recv()).await,
        Ok(Some(Event::Deliver { .. }))
    )
}

/// No message reaches `p` for a while (other traffic, such as a group's key update, may).
async fn no_message(p: &mut Person) -> bool {
    loop {
        match tokio::time::timeout(Duration::from_millis(800), pump_app(p)).await {
            Err(_) => return true,
            Ok(Received::Message(_)) => return false,
            Ok(_) => {}
        }
    }
}

// Only contacts have the capability needed to invite a closed account.
async fn share_access(from: &Person, to: &mut Person) {
    to.core.devices_of(&from.account, true).await.unwrap();
    to.core
        .store
        .set_profile_key(&from.account, &from.core.profile_key().unwrap())
        .unwrap();
}

/// A group with Alice and Bob, Bob having joined and read its title.
async fn group_of_two(alice: &mut Person, bob: &mut Person) -> [u8; 16] {
    share_access(bob, alice).await;
    let gid = alice
        .core
        .create_group("Trip", &[bob.account])
        .await
        .unwrap();
    assert_eq!(
        pump_app(bob).await,
        Received::GroupUpdated {
            group: gid,
            title: "Trip".into()
        }
    );
    gid
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_first_welcome_refusal_retries_the_original_invite_once() {
    use std::sync::atomic::Ordering::SeqCst;
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    *alice.core.net().refuse_welcome.lock().unwrap() = Some(Vec::new());
    group_of_two(&mut alice, &mut bob).await;
    assert!(alice.core.net().refuse_welcome.lock().unwrap().is_none());
    assert_eq!(alice.core.net().directory_waits.load(SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_denied_welcome_does_not_hide_the_group_or_block_another_invitation() {
    let Some((_app, mut alice, mut bob, mut carol, _stop)) = stack3().await else {
        return;
    };
    // Invitations are walked in device order. Refuse the first device persistently.
    if bob.core.local().device > carol.core.local().device {
        std::mem::swap(&mut bob, &mut carol);
    }
    // Only the second recipient has shared contact access.
    share_access(&carol, &mut alice).await;
    let g = alice
        .core
        .create_group("Pier", &[bob.account, carol.account])
        .await
        .expect("an activated group must return its original id");
    assert!(alice.core.in_group(&g).unwrap());
    assert!(alice.core.private_invitations_pending(g).unwrap());
    receive_invite(&mut carol, g).await;
    assert!(!bob.core.in_group(&g).unwrap());
    // The group is there for the others. Bob's invitation waits, and trying again changes nothing.
    alice.core.flush_queued().await.unwrap();
    assert!(alice.core.private_invitations_pending(g).unwrap());
    assert!(!bob.core.in_group(&g).unwrap());
    // It goes out by itself once he has accepted her.
    share_access(&bob, &mut alice).await;
    tokio::time::timeout(Duration::from_secs(30), async {
        while alice.core.private_invitations_pending(g).unwrap() {
            tokio::time::sleep(Duration::from_millis(500)).await;
            alice.core.flush_queued().await.unwrap();
        }
    })
    .await
    .expect("the invitation goes out");
    receive_invite(&mut bob, g).await;
    assert!(carol.core.in_group(&g).unwrap());
}

/// A private message queued offline waits for review when the audience changes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_group_message_sent_offline_goes_later_once_with_its_id() {
    let Some((_app, mut alice, mut bob, mut carol, _stop)) = stack3().await else {
        return;
    };
    let gid = group_of_two(&mut alice, &mut bob).await;
    alice
        .core
        .net()
        .offline_groups
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let id = alice
        .core
        .send_group_text(&gid, "Leaving at 8")
        .await
        .expect("kept, not refused");
    let me = alice.account;
    let row = alice.core.store.message(&me, &id).unwrap().unwrap();
    assert_eq!(row.status, Status::Sending);
    assert!(alice.core.flush_outbox().await.is_err(), "still offline");
    share_access(&carol, &mut bob).await;
    share_access(&alice, &mut bob).await;
    alice.core.devices_of(&carol.account, true).await.unwrap();
    carol.core.devices_of(&alice.account, true).await.unwrap();
    // The group moves to a new epoch while it waits.
    bob.core.add_members(&gid, &[carol.account]).await.unwrap();
    receive_invite(&mut carol, gid).await;
    assert!(
        matches!(pump_app(&mut alice).await, Received::GroupUpdated {group,..} if group == gid)
    );
    alice
        .core
        .net()
        .offline_groups
        .store(false, std::sync::atomic::Ordering::SeqCst);
    alice.core.flush_outbox().await.unwrap();
    let review = alice.core.private_send_reviews().unwrap().pop().unwrap();
    assert_eq!(review.group, gid);
    assert!(no_message(&mut carol).await);
    alice
        .core
        .decide_private_send(gid, &review.token, true)
        .await
        .unwrap();
    let got = loop {
        if let Received::Message(m) = pump_app(&mut bob).await {
            break m;
        }
    };
    assert_eq!((got.id, got.text.as_str()), (id, "Leaving at 8"));
    let got = loop {
        if let Received::Message(m) = pump_app(&mut carol).await {
            break m;
        }
    };
    assert_eq!(got.id, id, "sealed again for the epoch Carol joined in");
    let row = alice.core.store.message(&me, &id).unwrap().unwrap();
    assert_eq!(row.status, Status::Sent);
    // Nothing is left to send.
    alice.core.flush_outbox().await.unwrap();
    assert!(no_message(&mut bob).await, "no second copy");
}

/// A group message the server took, whose answer was lost, goes again with the same
/// idempotency key: the server keeps the one it has, and members see it once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_group_message_whose_answer_was_lost_is_not_doubled() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let gid = group_of_two(&mut alice, &mut bob).await;
    alice
        .core
        .net()
        .lose_group_answers
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let id = alice.core.send_group_text(&gid, "Once").await.unwrap();
    let me = alice.account;
    assert_eq!(
        alice.core.store.message(&me, &id).unwrap().unwrap().status,
        Status::Sending
    );
    let Received::Message(m) = pump_app(&mut bob).await else {
        panic!("a group message")
    };
    assert_eq!(m.id, id);
    alice
        .core
        .net()
        .lose_group_answers
        .store(false, std::sync::atomic::Ordering::SeqCst);
    alice.core.flush_outbox().await.unwrap();
    assert_eq!(
        alice.core.store.message(&me, &id).unwrap().unwrap().status,
        Status::Sent
    );
    // (Bob's own delivered receipt still comes back to him, as any sealed group send does.)
    assert!(no_message(&mut bob).await, "no second copy");
}

/// Two members write at the same moment: one gets the log's next slot, and the other reads what
/// won and takes the one after, in the same pass, instead of waiting as after a lost connection.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_group_message_that_loses_the_race_for_its_place_goes_next_at_once() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let gid = group_of_two(&mut alice, &mut bob).await;
    *bob.core.net().held_posts.lock().unwrap() = Some(vec![]);
    let theirs = bob.core.send_group_text(&gid, "First").await.unwrap();
    let held = bob.core.net().held_posts.lock().unwrap().take().unwrap();
    assert_eq!(held.len(), 1);
    *alice.core.net().posts_ahead.lock().unwrap() = held;
    let ours = alice.core.send_group_text(&gid, "Second").await.unwrap();
    let status = |p: &Person, id: &[u8; 16]| {
        let row = p.core.store.message(&p.account, id).unwrap().unwrap();
        row.status
    };
    assert_eq!(status(&alice, &ours), Status::Sent, "no wait, no retry");
    assert_eq!(next_message(&mut alice).await.id, theirs);
    bob.core.flush_outbox().await.unwrap();
    assert_eq!(status(&bob, &theirs), Status::Sent);
    assert_eq!(next_message(&mut bob).await.id, ours);
}

/// A message written on one of an account's devices is only Sent on its others until a member's
/// receipt says more: nobody has it because the author's own laptop read the log.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_group_message_from_a_linked_device_isnt_delivered_before_a_member_has_it() {
    let Some((app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let gid = group_of_two(&mut alice, &mut bob).await;
    let (mut laptop, _) = link_device(&app, &mut alice, &[]).await;
    laptop.core.devices_of(&bob.account, true).await.unwrap();
    bob.core.devices_of(&alice.account, true).await.unwrap();
    alice
        .core
        .add_members(&gid, &[alice.account])
        .await
        .unwrap();
    receive_invite(&mut laptop, gid).await;
    let id = alice.core.send_group_text(&gid, "On my way").await.unwrap();
    assert_eq!(next_message(&mut laptop).await.id, id);
    let me = alice.account;
    let status = |p: &Person| p.core.store.message(&me, &id).unwrap().unwrap().status;
    assert_eq!(status(&alice), Status::Sent);
    assert_eq!(status(&laptop), Status::Sent, "Bob hasn't received it");
    assert_eq!(next_message(&mut bob).await.id, id);
    bob.core.flush_receipts().await.unwrap();
    for p in [&mut alice, &mut laptop] {
        p.core.sync_private_group(gid).await.unwrap();
    }
    assert_eq!(status(&alice), Status::Delivered);
    assert_eq!(status(&laptop), Status::Delivered);
}

/// A queued message whose recipient's device list is gone stays where it is, and what waits
/// behind it, to other people and to groups, goes all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_queued_message_that_cant_go_holds_up_nobody_elses() {
    let Some((_app, mut alice, mut bob, mut carol, _stop)) = stack3().await else {
        return;
    };
    let gid = group_of_two(&mut alice, &mut bob).await;
    // Carol's list was never fetched, and the server no longer has it.
    *alice.core.net().gone.lock().unwrap() = Some(carol.account);
    let stuck = alice.core.send_text(&carol.account, "Are you there?").await;
    assert!(matches!(stuck, Err(songbird_app_core::Error::Server(404))));
    alice
        .core
        .net()
        .offline_groups
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let id = alice
        .core
        .send_group_text(&gid, "Without them")
        .await
        .unwrap();
    alice
        .core
        .net()
        .offline_groups
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(matches!(
        alice.core.flush_queued().await,
        Err(songbird_app_core::Error::Server(404))
    ));
    assert_eq!(next_message(&mut bob).await.id, id);
    // Nothing was lost: once the list is there again, so is the message.
    *alice.core.net().gone.lock().unwrap() = None;
    alice.core.flush_queued().await.unwrap();
    assert_eq!(next_message(&mut carol).await.text, "Are you there?");
}

/// A message deleted while it waits is never sent: not a photo still to upload, not a group
/// message waiting for the server.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_deleted_while_waiting_is_never_sent() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    alice.core.send_text(&bob.account, "hi").await.unwrap();
    assert!(matches!(pump(&mut bob).await, Received::Message(_)));
    let gid = group_of_two(&mut alice, &mut bob).await;
    let offline = |p: &Person, on: bool| {
        let net = p.core.net();
        net.offline_uploads
            .store(on, std::sync::atomic::Ordering::SeqCst);
        net.offline_groups
            .store(on, std::sync::atomic::Ordering::SeqCst);
    };
    offline(&alice, true);
    let meta = songbird_app_core::attachments::FileMeta {
        content_type: "image/jpeg".into(),
        ..Default::default()
    };
    let photo = alice
        .core
        .send_files(&bob.account, vec![(vec![7u8; 3000], meta)], "")
        .await
        .unwrap();
    let text = alice.core.send_group_text(&gid, "Oops").await.unwrap();
    let me = alice.account;
    alice.core.delete_for_me(&me, &photo).unwrap();
    alice.core.delete_for_me(&me, &text).unwrap();
    offline(&alice, false);
    alice.core.flush_outbox().await.unwrap();
    assert!(quiet(&mut bob).await, "nothing deleted is sent");
}

/// A photo can upload without the core: the host takes each file to upload, uploads
/// it with the core free for other work (here: receiving a message), records it, then sends.
/// The receiver downloads the same way.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_photo_uploads_while_the_core_does_other_work() {
    use songbird_app_core::messenger::FileAt;
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    alice.core.send_text(&bob.account, "hi").await.unwrap();
    assert!(matches!(pump(&mut bob).await, Received::Message(_)));
    let photos = [vec![1u8; 4000], vec![2u8; 6000]];
    let meta = songbird_app_core::attachments::FileMeta {
        content_type: "image/jpeg".into(),
        ..Default::default()
    };
    let id = alice
        .core
        .prepare_files_in(
            bob.account,
            photos.iter().map(|p| (p.clone(), meta.clone())).collect(),
            "",
            None,
        )
        .unwrap();
    let job = alice
        .core
        .next_upload(&id)
        .await
        .unwrap()
        .expect("a file to upload");
    assert_eq!(job.message(), id);
    // While it uploads, the core is free: Bob's message arrives.
    let reply = bob.core.send_text(&alice.account, "Got it?").await.unwrap();
    let m = loop {
        if let Received::Message(m) = pump(&mut alice).await {
            break m;
        }
    };
    assert_eq!(m.id, reply);
    let object = job.upload(alice.core.net()).await.unwrap();
    alice.core.uploaded(job, object).unwrap();
    // The second file, then nothing more to upload.
    let job = alice
        .core
        .next_upload(&id)
        .await
        .unwrap()
        .expect("the second file");
    let object = job.upload(alice.core.net()).await.unwrap();
    alice.core.uploaded(job, object).unwrap();
    assert!(alice.core.next_upload(&id).await.unwrap().is_none());
    alice.core.finish_media(&id).await.unwrap();
    let got = loop {
        if let Received::Message(m) = pump(&mut bob).await {
            break m;
        }
    };
    assert_eq!(got.id, id);
    let me = alice.account;
    for (i, p) in photos.iter().enumerate() {
        let idx = u32::try_from(i).unwrap();
        let FileAt::Fetch(pointer) = bob.core.file_here(&me, &id, idx).unwrap() else {
            panic!("not downloaded yet")
        };
        let bytes = songbird_app_core::attachments::download(bob.core.net(), &pointer)
            .await
            .unwrap();
        assert_eq!(&*bytes, p);
        bob.core.keep_file(&me, &id, idx, &bytes).unwrap();
        assert!(matches!(
            bob.core.file_here(&me, &id, idx).unwrap(),
            FileAt::Here(_)
        ));
    }
}

/// A first message whose sender's device list can't be fetched just then is kept (an error: not
/// acknowledged, so the server sends it again), never dropped; the next try opens it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_first_message_survives_a_failed_device_list_fetch() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let id = alice
        .core
        .send_text(&bob.account, "The first photo")
        .await
        .unwrap();
    bob.core
        .net()
        .fail_device_list
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let envelope = loop {
        let ev = tokio::time::timeout(Duration::from_secs(10), bob.events.recv())
            .await
            .unwrap()
            .unwrap();
        if let Event::Deliver { envelope, .. } = ev {
            break envelope;
        }
    };
    assert_eq!(
        bob.core.receive(&envelope).await,
        Err(songbird_app_core::Error::Network),
        "kept for another try, not dropped"
    );
    // The server sends it again; this time the list comes and the message opens.
    let Ok(Received::Message(m)) = bob.core.receive(&envelope).await else {
        panic!("the message, on the second try")
    };
    assert_eq!(m.id, id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn map_tiles_come_from_our_storage_and_decode_on_the_device() {
    use prost::Message as _;
    use songbird_app_core::maps::{Class, Feature, Layer, Tile, Value, shapes};
    let Some((app, alice, _bob, _stop)) = stack().await else {
        return;
    };
    // What `tools/maps-import` stores: one PMTiles archive, its tiles gzip.
    let tile = Tile {
        layers: vec![Layer {
            name: "water".into(),
            features: vec![Feature {
                tags: vec![0, 0],
                r#type: Some(3),
                geometry: vec![9, 0, 0, 18, 4096, 0, 0, 4096, 15],
            }],
            keys: vec!["class".into()],
            values: vec![Value {
                string_value: Some("lake".into()),
                int_value: None,
                uint_value: None,
            }],
            extent: Some(4096),
        }],
    }
    .encode_to_vec();
    let archive = songbird_api::pmtiles::write(&[(12, 2316, 1440, tile.clone())]);
    app.s3
        .put_object_bytes(songbird_api::maps::ARCHIVE, Bytes::from(archive))
        .await
        .unwrap();
    let net = alice.core.net();
    // A client that doesn't take gzip gets the tile inflated by the server.
    let (status, body, _) = net.fetch("/v1/maps/v1/12/2316/1440").await.unwrap();
    assert_eq!(status, 200);
    assert_eq!(body, tile);
    let s = shapes(&body, 12).unwrap();
    assert_eq!(s[0].class, Class::Water);
    // The app's own path asks for gzip and inflates on the device.
    let (status, headers, gz) = songbird_api::client::unsigned_full(
        net.addr,
        API,
        "GET",
        "/v1/maps/v1/12/2316/1440",
        &[("accept-encoding", "gzip".to_owned())],
    )
    .await
    .unwrap();
    assert_eq!(status, 200);
    assert_eq!(headers.get("content-encoding").unwrap(), "gzip");
    assert_eq!(gz[..2], [0x1f, 0x8b], "gzip on the wire");
    assert_eq!(songbird_app_core::maps::inflate(&gz).unwrap(), tile);
    // Place search answers 503 where no geocoder is set up, and refuses a bad query first.
    assert_eq!(net.fetch("/v1/places/search?q=Cluj").await.unwrap().0, 503);
    // An empty tile is 204; outside the grid is 404. No account is named in any of it.
    assert_eq!(net.fetch("/v1/maps/v1/12/2316/1441").await.unwrap().0, 204);
    assert_eq!(net.fetch("/v1/maps/v1/12/9999/1440").await.unwrap().0, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_picked_place_arrives_as_that_place() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let id = alice
        .core
        .send_location(&bob.account, 46.769_7, 23.589_6, "Piața Unirii")
        .await
        .unwrap();
    let Received::Message(m) = pump(&mut bob).await else {
        panic!("a message")
    };
    assert_eq!((m.id, m.text.as_str()), (id, "Location"));
    let (lat, lon, name) = songbird_app_core::messenger::location_of(&m.content).unwrap();
    assert!((lat - 46.769_7).abs() < 1e-7 && (lon - 23.589_6).abs() < 1e-7);
    assert_eq!(name, "Piața Unirii");
}

/// A live location: it starts as a pin that lasts, moves only by its author's later
/// updates, and stops for everyone; in a group, every member sees it move.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_live_location_moves_and_stops_for_everyone() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let pin = |latitude_e7: i32, longitude_e7: i32| songbird_content::schema::Message {
        location: Some(songbird_content::schema::LocationPin {
            latitude_e7,
            longitude_e7,
            live_s: 900,
            accuracy_m: 12,
            ..Default::default()
        }),
        ..Default::default()
    };
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    // 1:1. Alice starts sharing for 15 minutes.
    let id = alice
        .core
        .send_message(&bob.account, pin(444_325_000, 261_003_000), "Live location")
        .await
        .unwrap();
    let Received::Message(m) = pump(&mut bob).await else {
        panic!("the pin")
    };
    assert_eq!(m.id, id);
    let row = bob
        .core
        .store
        .live_location(&alice.account, &id)
        .unwrap()
        .unwrap();
    assert_eq!(
        (row.chat, row.lat_e7, row.accuracy_m, row.counter),
        (alice.account, 444_325_000, 12, 0)
    );
    let left = row.ends_ms - now();
    assert!((890_000..=900_000).contains(&left), "{left}");
    // She moves: Bob's copy follows.
    assert!(
        alice
            .core
            .update_live_location(&id, 44.435, 26.102, 8, false)
            .await
            .unwrap()
    );
    assert_eq!(
        pump(&mut bob).await,
        Received::LiveLocation {
            chat: alice.account,
            author: alice.account,
            id
        }
    );
    let row = bob
        .core
        .store
        .live_location(&alice.account, &id)
        .unwrap()
        .unwrap();
    assert_eq!(
        (row.lat_e7, row.lon_e7, row.accuracy_m, row.counter),
        (444_350_000, 261_020_000, 8, 1)
    );
    assert_eq!(
        bob.core
            .store
            .live_locations_in(&alice.account, now())
            .unwrap()
            .len(),
        1
    );
    // Bob can't move Alice's share: his own update names no share of his.
    assert!(
        !bob.core
            .update_live_location(&id, 0.0, 0.0, 1, false)
            .await
            .unwrap()
    );
    // She stops: it ends for both, and nothing more goes out.
    assert!(
        alice
            .core
            .update_live_location(&id, 44.435, 26.102, 8, true)
            .await
            .unwrap()
    );
    assert_eq!(
        pump(&mut bob).await,
        Received::LiveLocation {
            chat: alice.account,
            author: alice.account,
            id
        }
    );
    assert_eq!(
        bob.core
            .store
            .live_locations_in(&alice.account, now())
            .unwrap(),
        Vec::new()
    );
    assert_eq!(
        alice
            .core
            .store
            .live_locations_in(&bob.account, now())
            .unwrap(),
        Vec::new()
    );
    assert!(
        !alice
            .core
            .update_live_location(&id, 1.0, 1.0, 1, false)
            .await
            .unwrap()
    );

    // A group: the pin and every move go to the members through MLS.
    let gid = group_of_two(&mut alice, &mut bob).await;
    let gl = alice
        .core
        .send_message(&gid, pin(467_697_000, 235_896_000), "Live location")
        .await
        .unwrap();
    let Received::Message(m) = pump_app(&mut bob).await else {
        panic!("the group's pin")
    };
    assert_eq!(m.id, gl);
    assert!(
        alice
            .core
            .update_live_location(&gl, 46.77, 23.59, 5, false)
            .await
            .unwrap()
    );
    assert_eq!(
        pump_app(&mut bob).await,
        Received::LiveLocation {
            chat: gid,
            author: alice.account,
            id: gl
        }
    );
    let shares = bob.core.store.live_locations_in(&gid, now()).unwrap();
    assert_eq!(shares.len(), 1);
    assert_eq!(
        (shares[0].author, shares[0].lat_e7, shares[0].counter),
        (alice.account, 467_700_000, 1)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reactions_edits_and_deletes_reach_the_other_side() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let id = alice
        .core
        .send_text(&bob.account, "first draft")
        .await
        .unwrap();
    assert!(matches!(pump(&mut bob).await, Received::Message(_)));
    assert!(matches!(pump(&mut alice).await, Received::Status { .. }));
    // Bob reacts; Alice sees it, and it is stored on both sides.
    bob.core
        .react(&alice.account, &alice.account, &id, "👍")
        .await
        .unwrap();
    let r = pump(&mut alice).await;
    assert_eq!(
        r,
        Received::Reaction {
            author: alice.account,
            id,
            reactor: bob.account,
            emoji: "👍".into()
        }
    );
    assert_eq!(
        alice.core.store.reactions(&alice.account, &id).unwrap(),
        vec![(bob.account, "👍".to_owned(), None)]
    );
    // Alice edits: Bob's copy changes.
    alice
        .core
        .edit(&bob.account, &id, "final text")
        .await
        .unwrap();
    assert_eq!(
        pump(&mut bob).await,
        Received::Edited {
            author: alice.account,
            id,
            text: "final text".into()
        }
    );
    assert_eq!(
        bob.core
            .store
            .message(&alice.account, &id)
            .unwrap()
            .unwrap()
            .text,
        "final text"
    );
    // Bob cannot edit or delete Alice's message: only its author can.
    bob.core
        .delete_for_everyone(&alice.account, &id)
        .await
        .unwrap_err();
    // Alice deletes it for everyone.
    alice
        .core
        .delete_for_everyone(&bob.account, &id)
        .await
        .unwrap();
    assert_eq!(
        pump(&mut bob).await,
        Received::Deleted {
            author: alice.account,
            id
        }
    );
    let gone = bob
        .core
        .store
        .message(&alice.account, &id)
        .unwrap()
        .unwrap();
    assert!(gone.text.is_empty() && gone.content.is_empty());
    assert_eq!(
        bob.core.store.reactions(&alice.account, &id).unwrap().len(),
        0
    );
}

/// The next ephemeral event for `p`, through its app-core.
async fn next_ephemeral(p: &mut Person) -> Received {
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(10), p.events.recv())
            .await
            .expect("an event within 10 s")
            .expect("events open");
        if let Event::Ephemeral { payload } = ev {
            return p.core.receive(&payload).await.unwrap();
        }
    }
}

/// Alice writes to Bob, who never answered her: he can report her without showing a word, or
/// show the messages he picks. Once he answers, what she writes can't be reported.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stranger_is_reported_without_a_word_of_what_they_wrote() {
    use songbird_app_core::Error;
    use songbird_proto::report::Reason::{Harassment, Spam};
    let Some((app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let queued = async || app.registry.report_count().await.unwrap();
    let first = alice.core.send_text(&bob.account, "hey you").await.unwrap();
    assert!(matches!(pump(&mut bob).await, Received::Message(_)));
    // Bob changes his profile: a stranger isn't told, and doesn't get the key to it.
    bob.core.announce_profile(1).await.unwrap();
    assert!(matches!(pump(&mut alice).await, Received::Status { .. }));
    let second = alice.core.send_text(&bob.account, "answer").await.unwrap();
    assert!(matches!(pump(&mut bob).await, Received::Message(_)));
    let key = alice.core.store.profile_key(&bob.account).unwrap();
    assert!(key.is_none(), "she can't write to him as a contact");

    // The connection drops, then it works; again counts once and is no error.
    bob.core
        .net()
        .fail_report
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let lost = bob.core.report(&alice.account, Spam, &[]).await;
    assert_eq!(lost, Err(Error::Network));
    for _ in 0..2 {
        bob.core.report(&alice.account, Spam, &[]).await.unwrap();
    }
    assert_eq!(queued().await, 0, "nothing for anyone to read");
    // Only the message he picks is sent, once.
    for _ in 0..2 {
        let shown = bob.core.report(&alice.account, Harassment, &[second]).await;
        shown.unwrap();
    }
    assert_eq!(queued().await, 1);
    // One that isn't hers stops the report before anything goes.
    let wrong = bob
        .core
        .report(&alice.account, Spam, &[first, [9; 16]])
        .await;
    assert_eq!(wrong, Err(Error::Malformed));
    assert_eq!(queued().await, 1);

    // She takes the first back: its words are gone here, that she wrote is still proven.
    alice
        .core
        .delete_for_everyone(&bob.account, &first)
        .await
        .unwrap();
    while !matches!(pump(&mut bob).await, Received::Deleted { .. }) {}
    let shown = bob.core.report(&alice.account, Spam, &[first]).await;
    assert_eq!(shown, Err(Error::Malformed));
    bob.core.report(&alice.account, Spam, &[]).await.unwrap();

    // He answers: from here on she writes as a contact, sealed.
    bob.core.send_text(&alice.account, "hi").await.unwrap();
    while !matches!(pump(&mut alice).await, Received::Message(_)) {}
    alice.core.send_text(&bob.account, "at last").await.unwrap();
    while !matches!(pump(&mut bob).await, Received::Message(_)) {}
    let kept: Vec<_> = bob.core.proofs(&alice.account).unwrap();
    let ids: Vec<_> = kept.iter().map(|p| p.id).collect();
    assert_eq!(ids, [first, second]);
    // Bob never was a stranger to her.
    let back = alice.core.report(&bob.account, Spam, &[]).await;
    assert_eq!(back, Err(Error::Malformed));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn typing_and_blocks_work_for_real() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    // A conversation first (sessions both ways, profile keys exchanged).
    alice.core.send_text(&bob.account, "hello").await.unwrap();
    assert!(matches!(pump(&mut bob).await, Received::Message(_)));
    assert!(matches!(pump(&mut alice).await, Received::Status { .. }));
    bob.core.send_text(&alice.account, "hi").await.unwrap();
    assert!(matches!(pump(&mut alice).await, Received::Message(_)));
    assert!(matches!(pump(&mut bob).await, Received::Status { .. }));

    // Typing goes on the ephemeral lane, end-to-end encrypted.
    alice.core.typing(&bob.account, true).await.unwrap();
    assert_eq!(
        next_ephemeral(&mut bob).await,
        Received::Typing {
            account: alice.account,
            started: true
        }
    );

    // Bob blocks Alice: the server records it; Alice's later messages never reach Bob's chat.
    let new_key = [0x42u8; 32];
    bob.core.block(&alice.account, &new_key).await.unwrap();
    assert!(bob.core.store.is_blocked(&alice.account).unwrap());
    assert_eq!(
        bob.core.send_text(&alice.account, "not sent").await,
        Err(songbird_app_core::Error::Blocked)
    );
    assert_eq!(bob.core.store.outbox().unwrap().len(), 0);
    let _ = alice.core.send_text(&bob.account, "are you there?").await;
    let before = bob
        .core
        .store
        .messages(&alice.account, None, 50)
        .unwrap()
        .len();
    // Whatever reaches Bob's device from Alice is dropped there.
    if let Ok(Some(Event::Deliver { seq, envelope })) =
        tokio::time::timeout(Duration::from_secs(2), bob.events.recv()).await
    {
        assert_eq!(
            bob.core.receive(&envelope).await.unwrap(),
            Received::Nothing
        );
        bob.core.net().ws.ack(seq).await.unwrap();
    }
    assert_eq!(
        bob.core
            .store
            .messages(&alice.account, None, 50)
            .unwrap()
            .len(),
        before
    );
    bob.core.unblock(&alice.account).await.unwrap();
    assert!(!bob.core.store.is_blocked(&alice.account).unwrap());
}

/// The next envelope that is not a system notice (prekeys or KeyPackages low).
/// The next event after the change-log key a member hands out when someone joins by link,
/// which arrives as an untitled group update.
async fn pump_past_key(p: &mut Person) -> Received {
    loop {
        let r = pump_app(p).await;
        if !matches!(&r, Received::GroupUpdated { title, .. } if title.is_empty()) {
            return r;
        }
    }
}

async fn pump_app(p: &mut Person) -> Received {
    loop {
        let r = pump(p).await;
        // `Nothing`: a sealed group message reaches its own sender's device too, which drops it
        // A group's receipts arrive among its messages: these tests read the
        // messages, and `group_receipts` in the ffi crate's stack tests reads the ticks.
        if let Received::Status { id, .. } = &r
            && let Some(m) = p.core.store.message(&p.account, id).unwrap()
            && p.core.is_group(&m.chat)
        {
            continue;
        }
        if r != Received::System && r != Received::Nothing {
            return r;
        }
    }
}

/// Both kinds of typing are sealed with contact access keys.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn typing_goes_sealed_and_a_sender_can_see_and_insist() {
    use songbird_app_core::store::{NOTICE_SEALED_REFUSED, SentAs};
    use std::sync::atomic::Ordering::SeqCst;
    let Some((app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let metrics = || &app.profiles.as_ref().unwrap().metrics;
    let batches = |p: &Person| p.core.net().sealed_batches.load(SeqCst);
    // A request goes identified, and says so.
    let first = alice.core.send_text(&bob.account, "hi Bob").await.unwrap();
    assert_eq!(
        alice.core.store.sent_as(&alice.account, &first).unwrap(),
        SentAs::Request
    );
    let _ = next_message(&mut bob).await;
    bob.core.accept_request(&alice.account).await.unwrap();
    bob.core
        .send_text(&alice.account, "hi Alice")
        .await
        .unwrap();
    let _ = next_message(&mut alice).await;
    let sealed = alice.core.send_text(&bob.account, "sealed").await.unwrap();
    assert_eq!(
        alice.core.store.sent_as(&alice.account, &sealed).unwrap(),
        SentAs::Sealed
    );
    let _ = next_message(&mut bob).await;

    // 1:1 typing, sealed.
    alice.core.typing(&bob.account, true).await.unwrap();
    assert_eq!(batches(&alice), 1);
    assert_eq!(
        next_ephemeral(&mut bob).await,
        Received::Typing {
            account: alice.account,
            started: true
        }
    );

    // Private group typing uses per-contact sealed delivery.
    let gid = group_of_two(&mut alice, &mut bob).await;
    let presence = metrics().presence.get();
    alice.core.group_typing(&gid, true).await.unwrap();
    assert_eq!(batches(&alice), 2);
    assert_eq!(metrics().presence.get(), presence + 1);
    loop {
        if let Received::GroupTyping { account, group, .. } = next_ephemeral(&mut bob).await {
            assert_eq!((account, group), (alice.account, gid));
            break;
        }
    }
    // A stale contact key reaches nobody.
    alice.core.net().stale_access.store(true, SeqCst);
    let refused = metrics().sealed_refused.get();
    alice.core.group_typing(&gid, false).await.unwrap();
    assert_eq!(metrics().sealed_refused.get(), refused + 1);
    assert_eq!(metrics().presence.get(), presence + 1);

    // The server refuses a key that opens Bob's current profile, three times: each message goes
    // identified, says why, and the third leaves the notice.
    let notices = |p: &Person, chat: &[u8; 16]| {
        p.core
            .store
            .chat_notices(chat, 0)
            .unwrap()
            .into_iter()
            .filter(|n| n.1 == NOTICE_SEALED_REFUSED)
            .count()
    };
    for n in 0..3 {
        let id = alice
            .core
            .send_text(&bob.account, &format!("refused {n}"))
            .await
            .unwrap();
        assert_eq!(
            alice.core.store.sent_as(&alice.account, &id).unwrap(),
            SentAs::Refused
        );
        let m = next_message(&mut bob).await;
        assert_eq!(
            (m.author, m.id),
            (alice.account, id),
            "identified, still hers"
        );
        assert_eq!(notices(&alice, &bob.account), usize::from(n == 2));
    }

    // Only send sealed: a refused message fails, saying why, and nothing goes identified.
    alice.core.sealed_only = true;
    let identified = alice.core.net().unsealed.load(SeqCst);
    let id = alice
        .core
        .send_text(&bob.account, "only sealed")
        .await
        .unwrap();
    let row = alice
        .core
        .store
        .messages(&bob.account, None, 1)
        .unwrap()
        .remove(0);
    assert_eq!((row.id, row.status), (id, Status::Failed));
    assert_eq!(
        alice.core.store.sent_as(&alice.account, &id).unwrap(),
        SentAs::Refused
    );
    assert_eq!(alice.core.net().unsealed.load(SeqCst), identified + 1);
    assert_eq!(
        alice.core.nudge(&bob.account).await,
        Err(songbird_app_core::Error::NotSealed(SentAs::Nudge))
    );
    // A stale contact key cannot affect private log authorization.
    let id = alice
        .core
        .send_group_text(&gid, "only sealed")
        .await
        .unwrap();
    assert_eq!(
        alice
            .core
            .store
            .message(&alice.account, &id)
            .unwrap()
            .unwrap()
            .status,
        Status::Sent
    );
    assert_eq!(next_message(&mut bob).await.id, id);
    // With the right key again, it goes sealed.
    alice.core.net().stale_access.store(false, SeqCst);
    let id = alice
        .core
        .send_text(&bob.account, "sealed again")
        .await
        .unwrap();
    assert_eq!(
        alice.core.store.sent_as(&alice.account, &id).unwrap(),
        SentAs::Sealed
    );
    let m = next_message(&mut bob).await;
    assert_eq!(m.id, id, "the failed one never arrived");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_group_is_created_joined_and_talked_in() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    share_access(&bob, &mut alice).await;
    let gid = alice
        .core
        .create_group("Hiking", &[bob.account])
        .await
        .unwrap();
    assert_eq!(alice.core.group_devices(&gid).unwrap().len(), 2);
    assert_eq!(
        pump_app(&mut bob).await,
        Received::GroupUpdated {
            group: gid,
            title: "Hiking".into()
        }
    );
    assert_eq!(bob.core.group_devices(&gid).unwrap().len(), 2);
    assert_eq!(bob.core.group_title(&gid).unwrap(), "Hiking");
    // Messages both ways, one shared body each, stored under the group.
    let id = alice
        .core
        .send_group_text(&gid, "Saturday at 8?")
        .await
        .unwrap();
    let Received::Message(m) = pump_app(&mut bob).await else {
        panic!("a group message")
    };
    assert_eq!(
        (m.chat, m.author, m.id, m.text.as_str()),
        (gid, alice.account, id, "Saturday at 8?")
    );
    let id = bob.core.send_group_text(&gid, "Count me in").await.unwrap();
    let Received::Message(m) = pump_app(&mut alice).await else {
        panic!("a group message")
    };
    assert_eq!(
        (m.chat, m.author, m.id, m.text.as_str()),
        (gid, bob.account, id, "Count me in")
    );
    assert!(
        alice
            .core
            .store
            .chats()
            .unwrap()
            .iter()
            .any(|c| c.id == gid && c.group)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn group_photos_removals_and_leaving() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    share_access(&bob, &mut alice).await;
    let gid = alice
        .core
        .create_group("Trip", &[bob.account])
        .await
        .unwrap();
    assert!(matches!(
        pump_app(&mut bob).await,
        Received::GroupUpdated { .. }
    ));

    // A photo in the group: uploaded once for Bob's device, verified by Bob's app-core.
    let photo: Vec<u8> = (0..100_000u32)
        .map(|i| u8::try_from(i % 239).unwrap())
        .collect();
    let meta = songbird_app_core::attachments::FileMeta {
        content_type: "image/jpeg".into(),
        file_name: "view.jpg".into(),
        ..Default::default()
    };
    let id = alice
        .core
        .send_group_files(&gid, vec![(photo.clone(), meta)], "")
        .await
        .unwrap();
    let Received::Message(m) = pump_app(&mut bob).await else {
        panic!("a photo")
    };
    assert_eq!((m.chat, m.text.as_str()), (gid, "Photo"));
    assert_eq!(
        &*bob.core.file(&alice.account, &id, 0).await.unwrap(),
        &photo
    );

    alice
        .core
        .set_group_photo(&gid, Some(&photo))
        .await
        .unwrap();
    assert!(
        matches!(pump_app(&mut bob).await, Received::GroupUpdated { group, .. } if group == gid)
    );
    assert_eq!(
        bob.core.group_photo(&gid).await.unwrap().as_ref(),
        Some(&photo)
    );
    alice.core.set_group_photo(&gid, None).await.unwrap();
    assert!(
        matches!(pump_app(&mut bob).await, Received::GroupUpdated { group, .. } if group == gid)
    );
    assert!(bob.core.group_photo(&gid).await.unwrap().is_none());

    // Removal invalidates the old group's read capability.
    alice
        .core
        .remove_members(&gid, &[bob.account])
        .await
        .unwrap();
    assert_eq!(alice.core.group_devices(&gid).unwrap().len(), 1);
    assert_eq!(
        pump_app(&mut bob).await,
        Received::RemovedFromGroup { group: gid }
    );

    share_access(&alice, &mut bob).await;
    let gid2 = alice
        .core
        .create_group("Book club", &[bob.account])
        .await
        .unwrap();
    assert!(matches!(
        pump_app(&mut bob).await,
        Received::GroupUpdated { .. }
    ));
    bob.core.leave_group(&gid2).await.unwrap();
    loop {
        if let Received::GroupUpdated { group, .. } = pump_app(&mut alice).await
            && group == gid2
        {
            break;
        }
    }
    assert_eq!(alice.core.group_devices(&gid2).unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invite_links_and_join_requests() {
    let Some((_app, mut alice, mut bob, carol, _stop)) = stack3().await else {
        return;
    };
    exchange_profiles(&mut alice, &mut bob).await;
    share_access(&carol, &mut alice).await;
    let gid = alice
        .core
        .create_group("Open club", &[carol.account])
        .await
        .unwrap();
    let url = alice.core.create_link(&gid, false).await.unwrap();
    assert!(url.starts_with("https://songbird.chat/g#"));
    bob.core.open_link(&url).await.unwrap();
    alice.core.refresh_private_group(gid).await.unwrap();
    receive_invite(&mut bob, gid).await;
    assert_eq!(alice.core.group_devices(&gid).unwrap().len(), 3);
    let id = bob
        .core
        .send_group_text(&gid, "Thanks for the link")
        .await
        .unwrap();
    let m = next_message(&mut alice).await;
    assert_eq!((m.id, m.chat), (id, gid));
    // A revoked link opens nothing.
    alice.core.revoke_link(&gid, &url).await.unwrap();
    assert!(bob.core.open_link(&url).await.is_err());

    // A link that needs approval: Bob asks; Alice sees the request and approves (adds him).
    let gid2 = alice
        .core
        .create_group("Private club", &[carol.account])
        .await
        .unwrap();
    let url2 = alice.core.create_link(&gid2, true).await.unwrap();
    bob.core.open_link(&url2).await.unwrap();
    let waiting = alice.core.join_requests(&gid2).await.unwrap();
    assert_eq!(
        waiting.iter().map(|(a, _)| *a).collect::<Vec<_>>(),
        vec![bob.account]
    );
    alice
        .core
        .approve_request(&gid2, &bob.account)
        .await
        .unwrap();
    receive_invite(&mut bob, gid2).await;
    assert_eq!(alice.core.join_requests(&gid2).await.unwrap().len(), 0);
}

/// Approval is for the verified account, including its already-linked devices.
/// The laptop does not process anything until the phone has begun chatting.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn link_admission_includes_the_applicants_verified_laptop() {
    let Some((app, mut alice, mut bob, mut carol, _stop)) = stack3().await else {
        return;
    };
    exchange_profiles(&mut alice, &mut bob).await;
    let (mut laptop, _) = link_device(&app, &mut bob, &[]).await;
    share_access(&carol, &mut alice).await;
    share_access(&alice, &mut laptop).await;
    for approval in [true, false] {
        let gid = alice
            .core
            .create_group("Trip", &[carol.account])
            .await
            .unwrap();
        receive_invite(&mut carol, gid).await;
        let url = alice.core.create_link(&gid, approval).await.unwrap();
        bob.core.open_link(&url).await.unwrap();
        if approval {
            assert_eq!(alice.core.join_requests(&gid).await.unwrap().len(), 1);
            assert_eq!(alice.core.group_devices(&gid).unwrap().len(), 2);
            alice
                .core
                .approve_request(&gid, &bob.account)
                .await
                .unwrap();
        } else {
            alice.core.refresh_private_group(gid).await.unwrap();
        }
        receive_invite(&mut bob, gid).await;
        let post = bob
            .core
            .send_group_text(&gid, "Joined on phone")
            .await
            .unwrap();
        assert_eq!(next_message(&mut alice).await.id, post);
        assert_eq!(alice.core.group_devices(&gid).unwrap().len(), 4);
        receive_invite(&mut laptop, gid).await;
        assert_eq!(next_message(&mut laptop).await.id, post);
        carol.core.devices_of(&bob.account, true).await.unwrap();
        assert_eq!(next_message(&mut carol).await.id, post);
        let reply = laptop
            .core
            .send_group_text(&gid, "Caught up")
            .await
            .unwrap();
        assert_eq!(next_message(&mut alice).await.id, reply);
        assert_eq!(next_message(&mut bob).await.id, reply);
        assert_eq!(next_message(&mut carol).await.id, reply);
    }
}

async fn wait_for_poll(p: &mut Person, author: [u8; 16], id: [u8; 16]) {
    for _ in 0..12 {
        if pump(p).await == (Received::PollChanged { author, id }) {
            return;
        }
    }
    panic!("missing poll update");
}

/// Reproduce a vote on the linked Mac and a closure on the phone.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn linked_poll_votes_and_close_reach_all_devices() {
    let Some((app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    exchange_profiles(&mut alice, &mut bob).await;
    let (mut laptop, _) = link_device(&app, &mut alice, &[]).await;
    share_access(&bob, &mut laptop).await;
    alice.core.devices_of(&alice.account, true).await.unwrap();
    laptop.core.devices_of(&alice.account, true).await.unwrap();
    for p in [&alice, &laptop] {
        p.core
            .net()
            .deferred
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
    let me = alice.account;
    let id = alice
        .core
        .send_poll(
            &bob.account,
            "Dessert",
            &["Cake".into(), "Fruit".into()],
            false,
            None,
        )
        .await
        .unwrap();
    assert!(alice.core.vote(&[9; 16], &me, &id, &[0]).await.is_err());
    assert!(alice.core.close_poll(&[9; 16], &id).await.is_err());
    alice.core.flush_transcripts().await.unwrap();
    assert_eq!(next_message(&mut laptop).await.id, id);
    assert_eq!(next_message(&mut bob).await.id, id);
    bob.core.vote(&me, &me, &id, &[0]).await.unwrap();
    wait_for_poll(&mut alice, me, id).await;
    wait_for_poll(&mut laptop, me, id).await;
    laptop
        .core
        .vote(&bob.account, &me, &id, &[1])
        .await
        .unwrap();
    laptop.core.flush_transcripts().await.unwrap();
    wait_for_poll(&mut bob, me, id).await;
    wait_for_poll(&mut alice, me, id).await;
    assert_eq!(
        alice.core.poll_tally(&me, &id).unwrap(),
        (vec![1, 1], vec![1], false)
    );
    alice.core.close_poll(&bob.account, &id).await.unwrap();
    alice.core.flush_transcripts().await.unwrap();
    wait_for_poll(&mut laptop, me, id).await;
    wait_for_poll(&mut bob, me, id).await;
    for p in [&alice, &laptop] {
        assert_eq!(
            p.core.poll_tally(&me, &id).unwrap(),
            (vec![1, 1], vec![1], true)
        );
    }
    assert_eq!(
        bob.core.poll_tally(&me, &id).unwrap(),
        (vec![1, 1], vec![0], true)
    );
    assert!(laptop.core.vote(&bob.account, &me, &id, &[]).await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn channels_and_communities() {
    use songbird_groups::roles::Role;
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    exchange_profiles(&mut alice, &mut bob).await;
    let ch = alice
        .core
        .create_channel([0x0c; 16], "Town news")
        .await
        .unwrap();
    assert_eq!(
        alice.core.group_kind(&ch).unwrap(),
        (true, false, Role::Owner)
    );
    let url = alice.core.create_link(&ch, false).await.unwrap();
    bob.core.open_link(&url).await.unwrap();
    alice.core.refresh_private_group(ch).await.unwrap();
    receive_invite(&mut bob, ch).await;
    assert_eq!(
        bob.core.group_kind(&ch).unwrap(),
        (true, false, Role::ReadOnly)
    );
    let post = alice
        .core
        .send_group_text(&ch, "Road closed on Monday")
        .await
        .unwrap();
    let Received::Message(m) = pump_past_key(&mut bob).await else {
        panic!("a post")
    };
    assert_eq!((m.id, m.chat), (post, ch));
    // A subscriber's post is refused by the server (reason 14: the roles don't let it send).
    assert!(bob.core.send_group_text(&ch, "me too").await.is_err());

    // A creator can set up a space before inviting anyone. Ordinary groups still
    // require another account, and a later invite grants no admin posting power.
    assert!(alice.core.create_group("Empty", &[]).await.is_err());
    let solo = alice
        .core
        .create_community([0xc1; 16], "New space", &[])
        .await
        .unwrap();
    assert_eq!(
        alice.core.group_kind(&solo).unwrap(),
        (false, true, Role::Owner)
    );
    assert_eq!(
        alice.core.community_groups(&solo).unwrap(),
        Some(Vec::new())
    );
    alice.core.add_members(&solo, &[bob.account]).await.unwrap();
    receive_invite(&mut bob, solo).await;
    assert_eq!(
        bob.core.group_kind(&solo).unwrap(),
        (false, true, Role::Member)
    );
    assert!(
        bob.core
            .send_group_text(&solo, "not an admin")
            .await
            .is_err()
    );

    // A community: its announcement group (only admins post) carries the community's ID.
    let cid = alice
        .core
        .create_community([0xc0; 16], "Neighbours", &[bob.account])
        .await
        .unwrap();
    receive_invite(&mut bob, cid).await;
    assert_eq!(
        bob.core.group_kind(&cid).unwrap(),
        (false, true, Role::Member)
    );
    assert_eq!(bob.core.community_groups(&cid).unwrap(), Some(Vec::new()));
    // Alice adds a group of hers; members of the announcement group see it listed.
    let garden = alice
        .core
        .create_group("Garden", &[bob.account])
        .await
        .unwrap();
    receive_invite(&mut bob, garden).await;
    assert!(alice.core.community_add_group(&cid, &ch).await.is_err());
    assert!(alice.core.community_add_group(&cid, &solo).await.is_err());
    assert!(bob.core.community_add_group(&cid, &garden).await.is_err());
    alice
        .core
        .set_policy(&garden, |policy| policy.send = Role::Admin)
        .await
        .unwrap();
    assert_eq!(
        alice.core.group_kind(&garden).unwrap(),
        (false, false, Role::Owner)
    );
    // Deliver the policy commit's grant before reading subsequent group posts.
    assert!(
        matches!(pump_app(&mut bob).await, Received::GroupUpdated { group, .. } if group == garden)
    );
    assert_eq!(
        bob.core.group_kind(&garden).unwrap(),
        (false, false, Role::Member)
    );
    alice.core.community_add_group(&cid, &garden).await.unwrap();
    assert_eq!(
        alice.core.community_groups(&cid).unwrap(),
        Some(vec![garden])
    );
    bob.core.refresh_private_group(cid).await.unwrap();
    bob.core.refresh_private_group(garden).await.unwrap();
    assert_eq!(bob.core.community_groups(&cid).unwrap(), Some(vec![garden]));
    // A plain group is no community.
    assert_eq!(bob.core.community_groups(&garden).unwrap(), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn calls_ring_answer_and_agree_on_keys() {
    use songbird_app_core::calls::{Signal, one_to_one_code, one_to_one_key};
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    // Contacts first (profile keys both ways), so the call may ring.
    alice.core.send_text(&bob.account, "hi").await.unwrap();
    assert!(matches!(pump_app(&mut bob).await, Received::Message(_)));
    bob.core.send_text(&alice.account, "hi").await.unwrap();
    assert!(matches!(
        pump_app(&mut alice).await,
        Received::Status { .. }
    ));
    assert!(matches!(pump_app(&mut alice).await, Received::Message(_)));
    assert!(matches!(pump_app(&mut bob).await, Received::Status { .. }));

    // Alice calls: a ticket for a LiveKit room, and an encrypted offer that rings Bob.
    let (ticket, secret) = alice.core.start_call(&bob.account, true).await.unwrap();
    assert!(ticket.url.starts_with("ws"));
    let Received::Call {
        account,
        call,
        signal:
            Signal::Offer {
                video,
                secret: got,
                group,
                ..
            },
        ..
    } = pump_app(&mut bob).await
    else {
        panic!("an offer")
    };
    assert_eq!(
        (account, call, video, group),
        (alice.account, ticket.call, true, None)
    );
    assert_eq!(got, secret.to_vec());
    // Bob answers: his own ticket for the same room; Alice hears the answer.
    let bt = bob
        .core
        .answer_call(&alice.account, &call, None, "Bob's phone")
        .await
        .unwrap();
    assert_eq!(bt.call, ticket.call);
    assert_ne!(bt.identity, ticket.identity, "one identity per device");
    assert!(
        matches!(
            pump_app(&mut alice).await,
            Received::Call {
                signal: Signal::Answer { device_name },
                ..
            } if device_name.is_empty()
        ),
        "the caller hears the answer, never the answering device's name"
    );
    // Both derive the same media key for each sender, and different keys for different senders.
    let a_on_a = one_to_one_key(&call, &secret[..], &ticket.identity).unwrap();
    let a_on_b = one_to_one_key(&call, &got, &ticket.identity).unwrap();
    assert_eq!((a_on_a.0, &*a_on_a.1), (a_on_b.0, &*a_on_b.1));
    assert_ne!(
        &*a_on_a.1,
        &*one_to_one_key(&call, &got, &bt.identity).unwrap().1
    );
    // The verification code agrees only on the same secret.
    assert_eq!(
        one_to_one_code(&call, &secret[..]).unwrap(),
        one_to_one_code(&call, &got).unwrap()
    );
    // Hellos: each device says who it is in the room, signed with its device key; the other
    // checks it against the signed device list. A hello for another identity, or tampered, fails.
    let hello = alice.core.call_hello(&call, &ticket.identity).unwrap();
    assert_eq!(
        bob.core
            .verify_hello(None, &call, &ticket.identity, &hello)
            .await
            .unwrap(),
        alice.account
    );
    assert!(
        bob.core
            .verify_hello(None, &call, &bt.identity, &hello)
            .await
            .is_err()
    );
    let mut forged = hello.clone();
    forged[..16].copy_from_slice(&bob.account);
    assert!(
        bob.core
            .verify_hello(None, &call, &ticket.identity, &forged)
            .await
            .is_err()
    );
    // Hanging up reaches Bob.
    alice.core.hang_up(&bob.account, &call).await.unwrap();
    assert!(matches!(
        pump_app(&mut bob).await,
        Received::Call {
            signal: Signal::Hangup,
            ..
        }
    ));

    // A group call: keys from the MLS exporter; both members compute the same.
    let gid = alice
        .core
        .create_group("Call me", &[bob.account])
        .await
        .unwrap();
    assert!(matches!(
        pump_app(&mut bob).await,
        Received::GroupUpdated { .. }
    ));
    let gt = alice.core.start_group_call(&gid, false).await.unwrap();
    let Received::Call {
        group: Some(g),
        call,
        signal: Signal::Offer { .. },
        ..
    } = pump_app(&mut bob).await
    else {
        panic!("a group offer")
    };
    assert_eq!((g, call), (gid, gt.call));
    let bt = bob
        .core
        .answer_call(&alice.account, &call, Some(&gid), "Bob's phone")
        .await
        .unwrap();
    assert_eq!(bt.call, gt.call);
    let a = alice
        .core
        .group_call_key(&gid, &call, &gt.identity)
        .unwrap();
    let b = bob.core.group_call_key(&gid, &call, &gt.identity).unwrap();
    assert_eq!((a.0, &*a.1), (b.0, &*b.1));
    // The secret the media layer derives from gives the same keys and code on both members.
    let (sa, ea) = alice.core.group_call_secret(&gid, &call).unwrap();
    let (sb, eb) = bob.core.group_call_secret(&gid, &call).unwrap();
    assert_eq!((&*sa, ea), (&*sb, eb));
    let e = songbird_content::call::EpochSecret::group(*sa, ea);
    assert_eq!(&*e.sender_key(gt.identity.as_bytes()).unwrap(), &*a.1);
    assert_eq!(
        songbird_app_core::calls::group_code(&sa, ea),
        songbird_app_core::calls::group_code(&sb, eb)
    );

    // Busy: Bob, in a call, answers a new 1:1 offer with "busy".
    let (t2, _) = alice.core.start_call(&bob.account, false).await.unwrap();
    let Received::Call {
        call: c2,
        signal: Signal::Offer { .. },
        ..
    } = pump_app(&mut bob).await
    else {
        panic!("a second offer")
    };
    assert_eq!(c2, t2.call);
    bob.core.busy_call(&alice.account, &c2).await.unwrap();
    assert!(matches!(
        pump_app(&mut alice).await,
        Received::Call {
            signal: Signal::Busy,
            ..
        }
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn call_links_lobby_keys_and_revoke() {
    use songbird_app_core::call_links::{LinkJoin, open_link_card};
    use songbird_app_core::calls::Signal;
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    // Alice makes a link with a lobby; the link is its root, which never reaches the server.
    let link = alice
        .core
        .create_call_link("Book club", true, true)
        .await
        .unwrap();
    assert_eq!(alice.core.call_links().unwrap().len(), 1);
    assert!(alice.core.is_link_admin(&link.root));
    let url = songbird_proto::call_link::CallLink { root: *link.root }.to_link();
    let root = songbird_proto::call_link::CallLink::parse(&url)
        .unwrap()
        .root;

    // Bob (no contact of hers) asks to join: he waits in the lobby with his card.
    let LinkJoin::Waiting(place) = bob.core.join_call_link(&root, "Bob").await.unwrap() else {
        panic!("a lobby place")
    };
    assert_eq!(bob.core.poll_lobby(&root, &place).await.unwrap(), None);
    // Alice sees his card, opened with the link key, and lets him in.
    let waiting = alice.core.lobby_waiting(&root).await.unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(
        (waiting[0].account, waiting[0].name.as_str()),
        (bob.account, "Bob")
    );
    alice
        .core
        .admit(&root, &waiting[0].handle, true)
        .await
        .unwrap();
    let bt = bob.core.poll_lobby(&root, &place).await.unwrap().unwrap();
    // Alice, the admin, skips the lobby into the same room.
    let LinkJoin::Ticket(at) = alice.core.join_call_link(&root, "Alice").await.unwrap() else {
        panic!("the admin's ticket")
    };
    assert_eq!(at.call, bt.call);
    assert_ne!(at.identity, bt.identity);

    // Cards in the room carry the real identity; only the link's key opens them.
    let card = alice.core.link_card(&root, &at.identity, "Alice").unwrap();
    let opened = open_link_card(&root, &card).unwrap();
    assert_eq!(
        (opened.account, opened.identity.as_str()),
        (alice.account, at.identity.as_str())
    );
    assert!(open_link_card(&[0; 32], &card).is_err());

    // Alice's sender key reaches Bob's device in a Signal session (carried on the room's data
    // channel, never the server's lanes: they are strangers), naming her device.
    let key = [9u8; 32];
    let (alice_device, bob_device) = (alice.core.local().device, bob.core.local().device);
    let envelope = alice
        .core
        .link_key_envelope(&bob.account, &bob_device, &at.call, &at.identity, 3, &key)
        .await
        .unwrap();
    let Received::Call {
        account,
        call,
        signal:
            Signal::SenderKey {
                device,
                identity,
                index,
                key: got,
            },
        ..
    } = bob.core.receive(&envelope).await.unwrap()
    else {
        panic!("a sender key")
    };
    assert_eq!(
        (account, call, device, identity.as_str(), index, *got),
        (
            alice.account,
            at.call,
            alice_device,
            at.identity.as_str(),
            3,
            key
        )
    );

    // Someone turned away gets 404 on their next poll.
    let carol_root = alice
        .core
        .create_call_link("Closed", false, true)
        .await
        .unwrap()
        .root;
    let LinkJoin::Waiting(p2) = bob.core.join_call_link(&carol_root, "Bob").await.unwrap() else {
        panic!("a lobby place")
    };
    let w = alice.core.lobby_waiting(&carol_root).await.unwrap();
    alice
        .core
        .admit(&carol_root, &w[0].handle, false)
        .await
        .unwrap();
    assert_eq!(
        bob.core.poll_lobby(&carol_root, &p2).await.unwrap_err(),
        songbird_app_core::Error::Server(404)
    );

    // Revoking deletes the link: nobody joins it any more, and Alice forgets it.
    alice.core.revoke_call_link(&root).await.unwrap();
    assert_eq!(
        bob.core.join_call_link(&root, "Bob").await.unwrap_err(),
        songbird_app_core::Error::Server(404)
    );
    assert_eq!(
        alice.core.call_links().unwrap().len(),
        1,
        "the other link stays"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn timers_pins_polls_and_group_events() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    // Contacts first.
    alice.core.send_text(&bob.account, "hi").await.unwrap();
    assert!(matches!(pump_app(&mut bob).await, Received::Message(_)));
    bob.core.send_text(&alice.account, "hi").await.unwrap();
    assert!(matches!(
        pump_app(&mut alice).await,
        Received::Status { .. }
    ));
    assert!(matches!(pump_app(&mut alice).await, Received::Message(_)));
    assert!(matches!(pump_app(&mut bob).await, Received::Status { .. }));

    // A poll: Bob votes, Alice sees the tally; a vote for an option that does not exist is
    // refused; Alice closes it and a later vote no longer counts.
    let options = vec!["Tea".to_string(), "Coffee".to_string()];
    let poll = alice
        .core
        .send_poll(&bob.account, "Drink?", &options, false, None)
        .await
        .unwrap();
    assert!(matches!(pump_app(&mut bob).await, Received::Message(_)));
    assert!(matches!(
        pump_app(&mut alice).await,
        Received::Status { .. }
    ));
    bob.core
        .vote(&alice.account, &alice.account, &poll, &[1])
        .await
        .unwrap();
    assert_eq!(
        pump_app(&mut alice).await,
        Received::PollChanged {
            author: alice.account,
            id: poll
        }
    );
    assert_eq!(
        alice.core.poll_tally(&alice.account, &poll).unwrap(),
        (vec![0, 1], vec![], false)
    );
    assert!(
        bob.core
            .vote(&alice.account, &alice.account, &poll, &[0, 1])
            .await
            .is_err(),
        "one choice only"
    );
    alice.core.close_poll(&bob.account, &poll).await.unwrap();
    assert!(matches!(
        pump_app(&mut bob).await,
        Received::PollChanged { .. }
    ));
    assert_eq!(
        bob.core.poll_tally(&alice.account, &poll).unwrap(),
        (vec![0, 1], vec![1], true)
    );
    assert!(
        bob.core
            .vote(&alice.account, &alice.account, &poll, &[0])
            .await
            .is_err(),
        "closed"
    );

    // A pin, for everyone in the chat.
    alice
        .core
        .pin(&bob.account, &alice.account, &poll, 86_400, false)
        .await
        .unwrap();
    let Received::Pinned {
        author,
        id,
        until_ms,
        ..
    } = pump_app(&mut bob).await
    else {
        panic!("a pin")
    };
    assert_eq!((author, id), (alice.account, poll));
    assert!(until_ms > 0);
    assert_eq!(bob.core.pins(&alice.account).unwrap().len(), 1);

    // Disappearing messages: Alice turns on a 5-second timer; Bob learns it, and the next
    // message goes on both devices once its time is up.
    alice.core.set_timer(&bob.account, 5).await.unwrap();
    assert_eq!(
        pump_app(&mut bob).await,
        Received::TimerChanged {
            chat: alice.account,
            by: alice.account,
            secs: 5
        }
    );
    assert_eq!(bob.core.timer(&alice.account).unwrap(), 5);
    let gone = alice
        .core
        .send_text(&bob.account, "soon gone")
        .await
        .unwrap();
    assert!(matches!(pump_app(&mut bob).await, Received::Message(_)));
    assert_eq!(bob.core.expire_messages().unwrap(), Vec::new());
    tokio::time::sleep(Duration::from_secs(6)).await;
    let expired = bob.core.expire_messages().unwrap();
    assert!(
        expired
            .iter()
            .any(|(_, a, i)| *a == alice.account && *i == gone)
    );
    assert!(
        bob.core
            .store
            .message(&alice.account, &gone)
            .unwrap()
            .is_none()
    );
    assert!(
        alice
            .core
            .expire_messages()
            .unwrap()
            .iter()
            .any(|(_, _, i)| *i == gone)
    );

    // In a group: a reaction and a poll vote travel as group events (not as empty messages).
    let gid = alice
        .core
        .create_group("Club", &[bob.account])
        .await
        .unwrap();
    receive_invite(&mut bob, gid).await;
    assert!(
        bob.core
            .group_accounts(&gid)
            .unwrap()
            .unwrap()
            .contains(&alice.account)
    );
    assert!(
        bob.core
            .group_devices(&gid)
            .unwrap()
            .contains(&alice.core.local().device)
    );
    let gpoll = alice
        .core
        .send_poll(&gid, "When?", &["Mon".into(), "Tue".into()], true, None)
        .await
        .unwrap();
    let Received::Message(row) = pump_app(&mut bob).await else {
        panic!("the group poll")
    };
    assert_eq!(row.chat, gid);
    bob.core
        .react(&gid, &alice.account, &gpoll, "👍")
        .await
        .unwrap();
    // Bob's delivery receipt for the message that already disappeared arrives first, as
    // nothing to show.
    let mut got = pump_app(&mut alice).await;
    while matches!(got, Received::Nothing | Received::Status { .. }) {
        got = pump_app(&mut alice).await;
    }
    assert!(
        matches!(&got, Received::Reaction { emoji, .. } if emoji == "👍"),
        "{got:?}"
    );
    bob.core
        .vote(&gid, &alice.account, &gpoll, &[0, 1])
        .await
        .unwrap();
    assert!(matches!(
        pump_app(&mut alice).await,
        Received::PollChanged { .. }
    ));
    assert_eq!(
        alice.core.poll_tally(&alice.account, &gpoll).unwrap().0,
        vec![1, 1]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn safety_numbers_match_and_verification_is_kept() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let (a, a_verified) = alice.core.safety(&bob.account).await.unwrap();
    let (b, _) = bob.core.safety(&alice.account).await.unwrap();
    // Both sides show the same 60 digits; each side's code, scanned by the other, matches.
    assert_eq!(a.digits, b.digits);
    assert_eq!(a.digits.len(), 60);
    assert!(songbird_app_core::crypto::safety::scanned_matches(
        &a,
        &b.scannable
    ));
    assert!(!a_verified);
    alice.core.set_verified(&bob.account, true).unwrap();
    assert!(alice.core.safety(&bob.account).await.unwrap().1);
    assert!(!alice.core.identity_changed(&bob.account).await.unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_change_log_is_written_encrypted_and_read_by_members() {
    use songbird_content::schema::group_update::Kind;
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    share_access(&bob, &mut alice).await;
    let gid = alice
        .core
        .create_group("Choir", &[bob.account])
        .await
        .unwrap();
    receive_invite(&mut bob, gid).await;
    alice
        .core
        .set_role(&gid, &bob.account, songbird_groups::roles::Role::Admin)
        .await
        .unwrap();
    assert!(matches!(
        pump_app(&mut bob).await,
        Received::GroupUpdated { .. }
    ));
    let log = bob.core.change_log(&gid).unwrap();
    assert_eq!(log.last().unwrap().actor, alice.account);
    let local = alice.core.change_log(&gid).unwrap();
    let (a, b) = (local.last().unwrap(), log.last().unwrap());
    assert_eq!(
        (a.epoch, a.actor, a.kind, &a.subjects),
        (b.epoch, b.actor, b.kind, &b.subjects)
    );
    // A removal is logged too.
    alice
        .core
        .remove_members(&gid, &[bob.account])
        .await
        .unwrap();
    let log = alice.core.change_log(&gid).unwrap();
    let removal = log.last().unwrap();
    assert_eq!(removal.kind, Kind::MembersRemoved);
    assert_eq!(removal.subjects, vec![bob.account]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_view_once_photo_is_shown_once_then_gone() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    alice.core.send_text(&bob.account, "hi").await.unwrap();
    assert!(matches!(pump_app(&mut bob).await, Received::Message(_)));
    let photo = vec![7u8; 40_000];
    let meta = songbird_app_core::attachments::FileMeta {
        content_type: "image/jpeg".into(),
        file_name: "once.jpg".into(),
        ..Default::default()
    };
    let id = alice
        .core
        .send_view_once(&bob.account, &photo, &meta)
        .await
        .unwrap();
    // The sender keeps nothing to view again.
    assert!(alice.core.view_once_opened(&alice.account, &id).unwrap());
    let Received::Message(row) = pump_app(&mut bob).await else {
        panic!("the view-once photo")
    };
    assert!(songbird_app_core::messenger::view_once_in(&row.content));
    assert!(!bob.core.view_once_opened(&alice.account, &id).unwrap());
    // Shown once…
    assert_eq!(
        &*bob.core.file(&alice.account, &id, 0).await.unwrap(),
        &photo[..]
    );
    bob.core.consume_view_once(&alice.account, &id).unwrap();
    // …then gone for good.
    assert!(bob.core.view_once_opened(&alice.account, &id).unwrap());
    assert!(bob.core.consume_view_once(&alice.account, &id).is_err());
    assert!(bob.core.keep_file(&alice.account, &id, 0, &photo).is_err());
    assert_eq!(bob.core.files_kept(&alice.account, &id).unwrap(), 0);
    assert!(bob.core.file(&alice.account, &id, 0).await.is_err());
}

/// Makes a sticker pack on the server as a pack creator's app would:
/// answers its link.
#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "test sizes and 6-bit indices"
)]
async fn make_pack(p: &Person, assets: &[Vec<u8>]) -> String {
    use songbird_app_core::messenger::Net as _;
    use songbird_content::attachment::{self, Suite};
    use songbird_content::pack::{Item, Kind, Manifest, object_key};
    let pack_key = [0x5au8; 32];
    let mut objects = Vec::new();
    let mut items = Vec::new();
    for (i, a) in assets.iter().enumerate() {
        let n = u16::try_from(i + 1).unwrap();
        let (_, salt) = attachment::fresh().unwrap();
        let mut ct = Vec::new();
        let digest = attachment::encrypt(
            Suite::DEFAULT,
            &object_key(&pack_key, n).unwrap(),
            &salt,
            a.len() as u64,
            &mut &a[..],
            &mut ct,
        )
        .unwrap();
        objects.push(ct);
        items.push(Item {
            object: u32::from(n),
            content_type: "image/webp".into(),
            size: a.len() as u64,
            digest: digest.to_vec(),
            emoji: vec!["🐦".into()],
            ..Item::default()
        });
    }
    let manifest = Manifest {
        version: 1,
        kind: Kind::Stickers.into(),
        title: "Songbirds".into(),
        author: "Gate".into(),
        cover: 1,
        items,
    }
    .seal()
    .unwrap();
    let (_, salt) = attachment::fresh().unwrap();
    let mut mct = Vec::new();
    attachment::encrypt(
        Suite::DEFAULT,
        &object_key(&pack_key, 0).unwrap(),
        &salt,
        manifest.len() as u64,
        &mut &manifest[..],
        &mut mct,
    )
    .unwrap();
    objects.insert(0, mct);
    let hash = hex::encode(aws_lc_rs::digest::digest(
        &aws_lc_rs::digest::SHA256,
        &[0x77u8; 32],
    ));
    let sizes: Vec<String> = objects.iter().map(|o| o.len().to_string()).collect();
    let net = p.core.net();
    let (st, b) = net
        .api(
            "POST",
            "/v1/packs",
            format!(r#"{{"sizes":[{}],"token":"{hash}"}}"#, sizes.join(",")).into_bytes(),
        )
        .await
        .unwrap();
    assert_eq!(st, 201);
    let pack = serde_json::from_slice::<serde_json::Value>(&b).unwrap()["pack"]
        .as_str()
        .unwrap()
        .to_owned();
    for (n, o) in objects.iter().enumerate() {
        let (st, _) = net
            .upload("PUT", &format!("/v1/packs/{pack}/{n}"), o.clone())
            .await
            .unwrap();
        assert_eq!(st, 201);
    }
    assert_eq!(
        net.api("POST", &format!("/v1/packs/{pack}/complete"), Vec::new())
            .await
            .unwrap()
            .0,
        201
    );
    let key: String = {
        const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut s = String::new();
        let (mut acc, mut bits) = (0u32, 0u32);
        for b in pack_key {
            acc = (acc << 8) | u32::from(b);
            bits += 8;
            while bits >= 6 {
                bits -= 6;
                s.push(char::from(A[((acc >> bits) & 63) as usize]));
            }
        }
        if bits > 0 {
            s.push(char::from(A[((acc << (6 - bits)) & 63) as usize]));
        }
        s
    };
    format!("https://songbird.chat/pack#{pack}.{key}")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sticker_packs_install_from_a_link_and_stickers_travel() {
    use songbird_app_core::packs::{BUILTIN_PACK_ID, sticker_in};
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    alice.core.send_text(&bob.account, "hi").await.unwrap();
    assert!(matches!(pump_app(&mut bob).await, Received::Message(_)));
    let assets = vec![vec![1u8; 2_000], vec![2u8; 3_000]];
    let link = make_pack(&alice, &assets).await;
    // Bob installs it from the link: every asset fetched, opened and checked.
    let pack = bob.core.install_pack(&link).await.unwrap();
    assert_eq!((pack.title.as_str(), pack.items.len()), ("Songbirds", 2));
    assert_eq!(bob.core.packs().unwrap().len(), 1);
    assert_eq!(
        &*bob.core.pack_item(&pack.id, 2).unwrap().unwrap(),
        &assets[1][..]
    );
    // A sticker from it reaches Alice with its image, though she installed nothing; it goes
    // alone: neither the pack's id nor its key travels, so one sticker never opens
    // the rest of the pack.
    let id = bob
        .core
        .send_sticker(&alice.account, Some(&pack.id), 2, "🐦")
        .await
        .unwrap();
    let mut got = pump_app(&mut alice).await;
    while !matches!(got, Received::Message(_)) {
        got = pump_app(&mut alice).await;
    }
    let Received::Message(row) = got else {
        unreachable!()
    };
    assert_eq!(
        sticker_in(&row.content),
        Some((songbird_app_core::inline::OWN_PACK_ID, "🐦".into(), true))
    );
    assert!(
        !row.content.windows(16).any(|w| w == pack.id)
            && !row.content.windows(32).any(|w| w == &pack.key[..]),
        "the pack's id and key stay home"
    );
    assert_eq!(
        &*alice.core.file(&bob.account, &id, 0).await.unwrap(),
        &assets[1][..]
    );
    // A built-in sticker is just its emoji, drawn by each device.
    alice
        .core
        .send_sticker(&bob.account, None, 0, "🦉")
        .await
        .unwrap();
    let mut got = pump_app(&mut bob).await;
    while !matches!(got, Received::Message(_)) {
        got = pump_app(&mut bob).await;
    }
    let Received::Message(row) = got else {
        unreachable!()
    };
    assert_eq!(
        sticker_in(&row.content),
        Some((BUILTIN_PACK_ID, "🦉".into(), false))
    );
    // Removing it.
    bob.core.remove_pack(&pack.id).unwrap();
    assert!(bob.core.packs().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn presence_and_nudges_reach_contacts_sealed() {
    use songbird_app_core::messenger::Net as _;
    use songbird_content::presence::{Presence, State};
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    // Contacts both ways (each holds the other's profile key).
    alice.core.send_text(&bob.account, "hi").await.unwrap();
    assert!(matches!(pump_app(&mut bob).await, Received::Message(_)));
    bob.core.send_text(&alice.account, "hi").await.unwrap();
    let mut got = pump_app(&mut alice).await;
    while !matches!(got, Received::Message(_)) {
        got = pump_app(&mut alice).await;
    }
    // Presence reaches exactly the contacts who shared their profile key, with their devices.
    let peers = alice.core.presence_peers().await.unwrap();
    assert_eq!(peers.len(), 1);
    let (account, devices, _) = &peers[0];
    assert_eq!(*account, bob.account);
    let p = Presence {
        state: State::Online.into(),
        last_seen_ms: 0,
        wants_reply: true,
    };
    let content = Messenger::<TestNet>::presence_content(&p).unwrap();
    let sealed = alice
        .core
        .seal_for(&bob.account, &devices[0], &content)
        .await
        .unwrap();
    alice
        .core
        .net()
        .ephemeral(devices[0], sealed)
        .await
        .unwrap();
    assert_eq!(
        next_ephemeral(&mut bob).await,
        Received::Presence {
            account: alice.account,
            presence: p
        }
    );
    // A nudge goes in the attention class and is taken only from there.
    assert_eq!(alice.core.nudge(&bob.account).await.unwrap(), 1);
    let payload = loop {
        let ev = tokio::time::timeout(Duration::from_secs(10), bob.events.recv())
            .await
            .unwrap()
            .unwrap();
        if let Event::Attention { payload } = ev {
            break payload;
        }
    };
    assert_eq!(
        bob.core.receive_attention(&payload).await.unwrap(),
        Received::Nudge {
            account: alice.account
        }
    );
    // The same payload as an ordinary event is no nudge.
    assert_eq!(bob.core.receive(&payload).await.unwrap(), Received::Nothing);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_voice_note_arrives_with_its_waveform_and_is_marked_played() {
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    alice.core.send_text(&bob.account, "hi").await.unwrap();
    assert!(matches!(pump_app(&mut bob).await, Received::Message(_)));
    // 16 kHz mono 16-bit WAV, as the recorder makes it: one second.
    let mut wav = b"RIFF".to_vec();
    wav.extend_from_slice(&(36u32 + 32_000).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    for v in [
        16u32.to_le_bytes().to_vec(),
        1u16.to_le_bytes().to_vec(),
        1u16.to_le_bytes().to_vec(),
        16_000u32.to_le_bytes().to_vec(),
        32_000u32.to_le_bytes().to_vec(),
        2u16.to_le_bytes().to_vec(),
        16u16.to_le_bytes().to_vec(),
    ] {
        wav.extend_from_slice(&v);
    }
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&32_000u32.to_le_bytes());
    wav.extend(std::iter::repeat_n(0x11u8, 32_000));
    let meta = songbird_app_core::attachments::FileMeta {
        content_type: "audio/wav".into(),
        file_name: "voice-note.wav".into(),
        duration_ms: 1_000,
        flags: 1,
        waveform: (0..=255u8).collect(),
        ..Default::default()
    };
    let id = alice
        .core
        .send_files(&bob.account, vec![(wav.clone(), meta)], "")
        .await
        .unwrap();
    let mut got = pump_app(&mut bob).await;
    while !matches!(got, Received::Message(_)) {
        got = pump_app(&mut bob).await;
    }
    let Received::Message(row) = got else {
        unreachable!()
    };
    let p = &songbird_app_core::messenger::attachments_of(&row.content)[0];
    assert_eq!((p.flags, p.duration_ms, p.waveform.len()), (1, 1_000, 256));
    assert_eq!(
        &*bob.core.file(&alice.account, &id, 0).await.unwrap(),
        &wav[..]
    );
    // A request, then an accepted chat with receipts off. Playback stays
    // local in both cases, with neither a sealed nor identified submission.
    let sends = |p: &Person| {
        use std::sync::atomic::Ordering::SeqCst;
        let net = p.core.net();
        (net.sealed.load(SeqCst), net.silent_sends.load(SeqCst))
    };
    assert!(bob.core.is_request(&alice.account).unwrap());
    let before = sends(&bob);
    bob.core.mark_played(&alice.account, &id).await.unwrap();
    assert_eq!(sends(&bob), before);
    bob.core.accept_request(&alice.account).await.unwrap();
    bob.core.set_read_receipts(false).unwrap();
    let before = sends(&bob);
    bob.core.mark_played(&alice.account, &id).await.unwrap();
    assert_eq!(sends(&bob), before);
    // Replaying with receipts on tells Alice.
    bob.core.set_read_receipts(true).unwrap();
    bob.core.mark_played(&alice.account, &id).await.unwrap();
    let mut st = pump_app(&mut alice).await;
    while !matches!(
        st,
        Received::Status {
            status: Status::Played,
            ..
        }
    ) {
        st = pump_app(&mut alice).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_linked_device_needs_an_explicit_private_invitation() {
    let Some((app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let gid = group_of_two(&mut alice, &mut bob).await;
    let (mut phone, _) = link_device(&app, &mut alice, &[]).await;
    assert!(!phone.core.in_group(&gid).unwrap());
    assert!(
        phone
            .core
            .send_group_text(&gid, "not a member")
            .await
            .is_err()
    );
    phone.core.devices_of(&bob.account, true).await.unwrap();
    bob.core.devices_of(&alice.account, true).await.unwrap();
    alice
        .core
        .add_members(&gid, &[alice.account])
        .await
        .unwrap();
    receive_invite(&mut phone, gid).await;
    assert_eq!(phone.core.group_devices(&gid).unwrap().len(), 3);
    assert_eq!(phone.core.group_title(&gid).unwrap(), "Trip");
    let id = phone
        .core
        .send_group_text(&gid, "From my laptop")
        .await
        .unwrap();
    assert_eq!(next_message(&mut bob).await.id, id);
}

async fn exchange_profiles(a: &mut Person, b: &mut Person) {
    a.core.send_text(&b.account, "hello").await.unwrap();
    next_message(b).await;
    b.core.send_text(&a.account, "hi").await.unwrap();
    next_message(a).await;
}
async fn receive_invite(p: &mut Person, gid: [u8; 16]) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while !p.core.in_group(&gid).unwrap() {
            let _ = pump(p).await;
            for review in p.core.private_key_reviews().unwrap() {
                p.core.request_private_keys(&review.token).await.unwrap();
            }
            p.core.retry_private_invitations().await.unwrap();
        }
    })
    .await
    .expect("verified invitation did not arrive");
}

/// A receipt can meet a lagging directory while another reply is already in transit.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn receipt_mismatch_keeps_in_flight_replies_and_reschedules_delivery() {
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    alice.core.send_text(&bob.account, "hello").await.unwrap();
    let _ = next_message(&mut bob).await;
    bob.core.accept_request(&alice.account).await.unwrap();
    bob.core
        .send_text(&alice.account, "accepted")
        .await
        .unwrap();
    let _ = next_message(&mut alice).await;

    let first = bob.core.send_text(&alice.account, "one").await.unwrap();
    let second = bob.core.send_text(&alice.account, "two").await.unwrap();
    // Receive the first message without pumping its receipt yet.
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(10), alice.events.recv())
            .await
            .unwrap()
            .unwrap();
        if let Event::Deliver { seq, envelope } = ev {
            let r = alice.core.receive(&envelope).await.unwrap();
            alice.core.net().ws.ack(seq).await.unwrap();
            if matches!(r, Received::Message(m) if m.id == first) {
                break;
            }
        }
    }

    let delay = Arc::new(AtomicU32::new(0));
    let heard = Arc::clone(&delay);
    alice
        .core
        .on_outbox_waiting(move |ms| heard.store(ms, SeqCst));
    // Both the initial receipt and its refresh encounter the same stale snapshot.
    alice.core.net().mismatch_silent.store(2, SeqCst);
    assert_eq!(
        alice.core.flush_receipts().await,
        Err(songbird_app_core::Error::Server(409))
    );
    assert!(alice.core.receipts_waiting().unwrap());
    assert_eq!(alice.core.net().mismatch_silent.load(SeqCst), 0);
    assert_eq!(next_message(&mut alice).await.id, second);
    assert!(!alice.core.receipts_waiting().unwrap());
    assert!(delay.load(SeqCst) > 0);
    assert_eq!(alice.core.net().unsealed.load(SeqCst), 0);
}

/// A delivery snapshot can lag the signed list. Retain the verified session
/// for in-flight replies and retry the original outbox item after catch-up.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn listed_device_missing_from_send_replica_waits_without_losing_replies() {
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    let Some((_app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    alice.core.send_text(&bob.account, "hello").await.unwrap();
    let _ = next_message(&mut bob).await;
    bob.core.accept_request(&alice.account).await.unwrap();
    bob.core
        .send_text(&alice.account, "accepted")
        .await
        .unwrap();
    let _ = next_message(&mut alice).await;
    let reply = bob
        .core
        .send_text(&alice.account, "in flight")
        .await
        .unwrap();

    let delay = Arc::new(AtomicU32::new(0));
    let heard = Arc::clone(&delay);
    alice
        .core
        .on_outbox_waiting(move |ms| heard.store(ms, SeqCst));
    alice.core.net().lagging_directory.store(true, SeqCst);
    let id = alice
        .core
        .send_text(&bob.account, "while catching up")
        .await
        .unwrap();
    assert_eq!(
        alice
            .core
            .store
            .message(&alice.account, &id)
            .unwrap()
            .unwrap()
            .status,
        Status::Sending
    );
    assert!(alice.core.outbox_waits().unwrap());
    assert!(delay.load(SeqCst) > 0);
    assert_eq!(next_message(&mut alice).await.id, reply);
    alice.core.net().lagging_directory.store(false, SeqCst);
    alice.core.flush_queued().await.unwrap();
    assert!(!alice.core.outbox_waits().unwrap());
    assert_eq!(next_message(&mut bob).await.id, id);
    assert_eq!(alice.core.net().unsealed.load(SeqCst), 0);
}

/// A device linked moments ago hasn't published its keys yet: a message to its account waits in
/// the outbox and goes once it has, instead of failing, and so does a delivered receipt.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_send_meeting_a_device_with_no_keys_yet_waits_and_goes() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let Some((app, mut alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let told_alice = Arc::new(AtomicU32::new(0));
    let told_bob = Arc::new(AtomicU32::new(0));
    for (p, told) in [(&mut alice, &told_alice), (&mut bob, &told_bob)] {
        let told = Arc::clone(told);
        p.core
            .on_outbox_waiting(move |ms| told.store(ms, Ordering::SeqCst));
    }
    let hello = alice.core.send_text(&bob.account, "hello").await.unwrap();
    let Received::Message(m) = pump(&mut bob).await else {
        panic!("a message")
    };
    assert_eq!(m.id, hello);
    let _ = pump(&mut alice).await; // the receipt

    // Bob links a laptop that hasn't published its keys; Alice already sees it in his list.
    let (mut laptop, _) = link_device_keyed(&app, &mut bob, &[], false).await;
    assert_eq!(
        alice
            .core
            .devices_of(&bob.account, true)
            .await
            .unwrap()
            .len(),
        2
    );
    let id = alice
        .core
        .send_text(&bob.account, "right as it linked")
        .await
        .expect("a send that waits, not an error");
    let row = alice.core.store.message(&alice.account, &id).unwrap();
    assert_eq!(row.unwrap().status, Status::Sending);
    assert!(alice.core.outbox_waits().unwrap());
    assert!(
        told_alice.load(Ordering::SeqCst) > 0,
        "the outbox is told to try again"
    );

    // The laptop publishes; the outbox's next try sends it to both of Bob's devices. (The
    // delivery server's copy of the directory follows the registry about every second.)
    laptop.core.publish_keys(true).await.unwrap();
    laptop.core.publish_key_packages(5, true).await.unwrap();
    for _ in 0..50 {
        alice.core.flush_queued().await.unwrap();
        if !alice.core.outbox_waits().unwrap() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(!alice.core.outbox_waits().unwrap(), "the message went");
    for p in [&mut bob, &mut laptop] {
        // Past the notices of Bob's changed devices.
        while !matches!(pump(p).await, Received::Message(m) if m.id == id) {}
    }

    // Now Alice links a laptop with no keys yet. Bob's receipt for her next message waits for
    // it and goes once it has published, without the next tick.
    let (mut hers, _) = link_device_keyed(&app, &mut alice, &[], false).await;
    assert_eq!(
        bob.core
            .devices_of(&alice.account, true)
            .await
            .unwrap()
            .len(),
        2
    );
    let id = alice
        .core
        .send_text(&bob.account, "and again")
        .await
        .unwrap();
    // Taken without `pump`, which sends the receipts as it goes.
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(10), bob.events.recv())
            .await
            .expect("an event within 10 s")
            .unwrap();
        if let Event::Deliver { seq, envelope } = ev {
            let r = bob.core.receive(&envelope).await.unwrap();
            bob.core.net().ws.ack(seq).await.unwrap();
            if matches!(r, Received::Message(m) if m.id == id) {
                break;
            }
        }
    }
    assert_eq!(
        bob.core.flush_receipts().await,
        Err(songbird_app_core::Error::KeysPending)
    );
    assert!(bob.core.receipts_waiting().unwrap(), "kept, not dropped");
    assert!(told_bob.load(Ordering::SeqCst) > 0, "tried again shortly");
    hers.core.publish_keys(true).await.unwrap();
    hers.core.publish_key_packages(5, true).await.unwrap();
    for _ in 0..50 {
        if bob.core.flush_receipts().await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(!bob.core.receipts_waiting().unwrap(), "the receipt went");
    while pump(&mut alice).await
        != (Received::Status {
            id,
            status: Status::Delivered,
        })
    {}
}

/// Links a new device to `owner`'s account and signs a list naming every enabled device but
/// `without`.
async fn link_device(app: &App, owner: &mut Person, without: &[DeviceId]) -> (Person, DeviceId) {
    link_device_keyed(app, owner, without, true).await
}

/// [`link_device`], the new device publishing its keys only if `publish` (else it is the moment
/// between its link and its first publish).
async fn link_device_keyed(
    app: &App,
    owner: &mut Person,
    without: &[DeviceId],
    publish: bool,
) -> (Person, DeviceId) {
    let device = DeviceId::random().unwrap();
    let (_, auth_seed) = DeviceKey::generate(device).unwrap();
    let auth = DeviceKey::from_seed(device, &auth_seed).unwrap();
    let identity = X25519Pair::generate().unwrap();
    let token = random32();
    app.registry
        .create_link_token(
            &DeviceId::from_bytes(owner.core.local().device),
            &token,
            &device,
            Duration::from_secs(600),
            6,
        )
        .await
        .unwrap();
    app.registry
        .link_device(
            &token,
            &device,
            &auth.public_key(),
            &songbird_app_core::crypto::serialize_x25519(&identity.public()),
            &random32(),
            6,
        )
        .await
        .unwrap();
    let drop: Vec<[u8; 16]> = without.iter().map(|d| *d.as_bytes()).collect();
    owner
        .core
        .publish_device_list(&owner.account_key, |d, _| !drop.contains(d))
        .await
        .unwrap();
    let r = Registered {
        n: NewAccount {
            account: AccountId::from_bytes(owner.account),
            identity: owner.account_key.public_key().as_ref().try_into().unwrap(),
            device,
            auth_key: auth.public_key(),
            allowance: 3,
        },
        account_key: Ed25519KeyPair::from_seed_unchecked(&random32()).unwrap(),
        auth_seed,
    };
    let (api, ws) = (owner.core.net().addr, owner.core.net().ws_addr);
    (linked(r, identity, api, ws, publish).await, device)
}

/// A device linked to an existing account: its own keys (published if `publish`), no new
/// account.
async fn linked(
    r: Registered,
    identity: X25519Pair,
    api: std::net::SocketAddr,
    ws: std::net::SocketAddr,
    publish: bool,
) -> Person {
    let mut c = ClientConfig::new(ws.to_string(), SERVER_NAME);
    c.backoff.initial = Duration::from_millis(20);
    c.new_device_grace = Duration::from_secs(5);
    let (mut client, events) = Client::start(
        c,
        DeviceKey::from_seed(r.n.device, &r.auth_seed).unwrap(),
        ResumeState::default(),
    );
    client.wait_for(State::Connected).await;
    let net = TestNet {
        deferred: false.into(),
        proof_reads: 0.into(),
        silent_sends: 0.into(),
        fail_next_silent: false.into(),
        mismatch_silent: 0.into(),
        directory_waits: 0.into(),
        refuse_welcome: None.into(),
        addr: api,
        api: ApiClient::new(
            api,
            API,
            r.n.device,
            Ed25519KeyPair::from_seed_unchecked(&r.auth_seed).unwrap(),
        ),
        ws: Arc::new(client),
        ws_addr: ws,
        fail_device_list: std::sync::atomic::AtomicBool::new(false),
        offline_uploads: std::sync::atomic::AtomicBool::new(false),
        offline_groups: std::sync::atomic::AtomicBool::new(false),
        lose_group_answers: std::sync::atomic::AtomicBool::new(false),
        held_posts: None.into(),
        posts_ahead: vec![].into(),
        gone: None.into(),
        lagging_directory: false.into(),
        stale_access: std::sync::atomic::AtomicBool::new(false),
        sealed: std::sync::atomic::AtomicUsize::new(0),
        unsealed: std::sync::atomic::AtomicUsize::new(0),
        fail_report: std::sync::atomic::AtomicBool::new(false),
        sealed_batches: std::sync::atomic::AtomicUsize::new(0),
    };
    let local = Local {
        account: *r.n.account.as_bytes(),
        device: *r.n.device.as_bytes(),
        identity,
    };
    let mut core = Messenger::create(
        Store::memory(&random32()).unwrap(),
        net,
        local,
        Some(songbird_send_system_public()),
    )
    .unwrap();
    if publish {
        core.publish_keys(true).await.unwrap();
        core.publish_key_packages(5, true).await.unwrap();
    }
    let (tx, groups) = mpsc::unbounded_channel();
    core.on_private_event(move |event| {
        let _ = tx.send(event);
    });
    Person {
        groups,
        account: *r.n.account.as_bytes(),
        account_key: r.account_key,
        core,
        events,
    }
}

/// The key-transparency store of the stack whose api `p` talks to.
fn kt_store(p: &Person) -> songbird_akd::SurrealStore {
    let addr = p.core.net().addr;
    KT_STORES
        .lock()
        .unwrap()
        .iter()
        .find(|(a, _)| *a == addr)
        .map(|(_, s)| s.clone())
        .unwrap()
}

/// a device checks that the log publishes the device list it accepts, notices a list
/// the log doesn't vouch for, and notices new devices on an account it knows.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn key_transparency_vouches_for_device_lists_and_new_devices_are_noticed() {
    use songbird_app_core::kt::Notice;
    let Some((app, alice, mut bob, _stop)) = stack().await else {
        return;
    };
    let publisher =
        songbird_akd::Publisher::open(kt_store(&alice), songbird_akd::SecretVrf::new(&KT_VRF_SEED))
            .await
            .unwrap();
    publisher.publish_pending(&app.registry, 100).await.unwrap();
    // Bob reads Alice's list: the log holds exactly it.
    let list = fetch_list(&bob, alice.account).await;
    assert!(bob.core.kt_check_list(&alice.account, &list).await.unwrap());
    // A list the log doesn't hold: once is "not yet published", twice is noticed.
    let forged = b"not alice's list".to_vec();
    assert!(
        !bob.core
            .kt_check_list(&alice.account, &forged)
            .await
            .unwrap()
    );
    assert!(
        !bob.core
            .kt_check_list(&alice.account, &forged)
            .await
            .unwrap()
    );
    assert!(
        bob.core
            .take_notices()
            .unwrap()
            .contains(&Notice::ListNotInLog {
                account: alice.account
            })
    );

    // Alice links a second device; Bob's next fetch of her list notices it, and once the
    // epoch is published the log vouches for the new list too.
    let _ = bob.core.devices_of(&alice.account, true).await.unwrap();
    let _ = bob.core.take_notices();
    let device = DeviceId::random().unwrap();
    let (_, auth_seed) = DeviceKey::generate(device).unwrap();
    let auth = DeviceKey::from_seed(device, &auth_seed).unwrap();
    let token = random32();
    app.registry
        .create_link_token(
            &DeviceId::from_bytes(alice.core.local().device),
            &token,
            &device,
            Duration::from_secs(600),
            6,
        )
        .await
        .unwrap();
    app.registry
        .link_device(
            &token,
            &device,
            &auth.public_key(),
            &songbird_app_core::crypto::serialize_x25519(&X25519Pair::generate().unwrap().public()),
            &random32(),
            6,
        )
        .await
        .unwrap();
    let mut alice = alice;
    alice
        .core
        .publish_device_list(&alice.account_key, |_, _| true)
        .await
        .unwrap();
    publisher.publish_pending(&app.registry, 100).await.unwrap();
    assert_eq!(
        bob.core
            .devices_of(&alice.account, true)
            .await
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        bob.core.take_notices().unwrap(),
        [Notice::NewDevices {
            account: alice.account,
            count: 1
        }]
    );
    let list = fetch_list(&bob, alice.account).await;
    assert!(bob.core.kt_check_list(&alice.account, &list).await.unwrap());

    // a server whose epochs don't follow from the head Bob kept (its recorded roots
    // rewritten) fails the audit: a fork, noticed and refused.
    alice
        .core
        .publish_device_list(&alice.account_key, |_, _| true)
        .await
        .unwrap();
    publisher.publish_pending(&app.registry, 100).await.unwrap();
    for e in 1..=20 {
        kt_store(&alice).put_root(e, &[7; 32]).await.unwrap();
    }
    let list = fetch_list(&bob, alice.account).await;
    assert_eq!(
        bob.core.kt_check_list(&alice.account, &list).await,
        Err(songbird_app_core::Error::Verify)
    );
    assert!(bob.core.take_notices().unwrap().contains(&Notice::Fork));
}

/// An account's signed device list, as the server serves it.
async fn fetch_list(p: &Person, account: [u8; 16]) -> Vec<u8> {
    let body = format!(r#"{{"account":"{}"}}"#, hex::encode(account)).into_bytes();
    p.core
        .net()
        .api("POST", "/v1/devices/list/fetch", body)
        .await
        .unwrap()
        .1
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deferred_directory_and_transcript_work_survives_a_burst() {
    use songbird_app_core::kt::ProofProgress;
    use std::sync::atomic::Ordering::SeqCst;
    let Some((app, mut alice, bob, _stop)) = stack().await else {
        return;
    };
    let (mut laptop, _) = link_device(&app, &mut alice, &[]).await;
    let publisher =
        songbird_akd::Publisher::open(kt_store(&alice), songbird_akd::SecretVrf::new(&KT_VRF_SEED))
            .await
            .unwrap();
    publisher.publish_pending(&app.registry, 100).await.unwrap();
    alice.core.net().deferred.store(true, SeqCst);
    alice.core.devices_of(&alice.account, true).await.unwrap();
    alice.core.devices_of(&bob.account, true).await.unwrap();
    let before = alice.core.net().silent_sends.load(SeqCst);
    let first = alice.core.send_text(&bob.account, "one").await.unwrap();
    let second = alice.core.send_text(&bob.account, "two").await.unwrap();
    assert_eq!(alice.core.net().silent_sends.load(SeqCst), before);
    assert_eq!(alice.core.net().proof_reads.load(SeqCst), 0);
    assert_eq!(
        alice.core.check_next_proof().await.unwrap(),
        ProofProgress::More
    );
    assert_eq!(
        alice.core.check_next_proof().await.unwrap(),
        ProofProgress::Idle
    );
    assert!(alice.core.net().proof_reads.load(SeqCst) >= 2);
    // A temporary disconnect before submission must not discard the head
    // of the burst or allow the next copy to overtake it.
    alice.core.net().fail_next_silent.store(true, SeqCst);
    assert_eq!(
        alice.core.flush_transcripts().await,
        Err(songbird_app_core::Error::Network)
    );
    assert_eq!(alice.core.net().silent_sends.load(SeqCst), before);
    alice.core.flush_transcripts().await.unwrap();
    assert_eq!(alice.core.net().silent_sends.load(SeqCst), before + 2);
    for id in [first, second] {
        loop {
            if let Received::Message(row) = pump(&mut laptop).await {
                assert_eq!((row.id, row.chat), (id, bob.account));
                break;
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn refused_creations_do_not_wait_for_an_unrequested_retry() {
    let Some((_app, mut alice, _bob, _stop)) = stack().await else {
        return;
    };
    for i in 1..=4 {
        alice.core.create_channel([i; 16], "News").await.unwrap();
    }
    let refused = [5; 16];
    assert!(matches!(
        alice.core.create_channel(refused, "Extra").await,
        Err(songbird_app_core::Error::Server(429))
    ));
    assert!(!alice.core.outbox_waits().unwrap());
    alice.core.flush_queued().await.unwrap();
    assert!(!alice.core.has_private_group(refused).unwrap());
    assert_eq!(alice.core.private_group_ids().unwrap().len(), 4);
}
