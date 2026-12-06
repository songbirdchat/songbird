//! Two cores and no UI (PHX-plan.md, M1's gate): each a real `songbird_session::Core` with its
//! vault, store, delivery connection, `Messenger` actor and call controller, and LiveKit media
//! fed PCM instead of a microphone. They register, exchange messages with receipts, and call
//! each other with real encrypted audio, against the real `songbird-api` and
//! `songbird-delivery` binaries on the compose stack.
//!
//! Needs the stack (`cargo xtask compose up`) and its settings in the environment, as CI's
//! compose job sets them: `SONGBIRD_TEST_SURREALDB(_USER, _PASS)`, `SONGBIRD_TEST_VALKEY`,
//! `SONGBIRD_TEST_VALKEY_JOBS`, `SONGBIRD_TEST_RUSTFS(_ACCESS_KEY, _SECRET_KEY)` and
//! `SONGBIRD_TEST_LIVEKIT(_KEY, _SECRET)`; and the servers built from the main workspace
//! (`cargo build -p songbird-api -p songbird-delivery`), found in `target/debug` or at
//! `SONGBIRD_TEST_API_BIN` and `SONGBIRD_TEST_DELIVERY_BIN`. Skipped without them unless
//! `SONGBIRD_REQUIRE_STACK` is set.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    reason = "tests"
)]

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt as _;
use songbird_ffi::media::{AudioInput, LiveKitMedia};
use songbird_session::{
    Account, CallError, CallPhase, CallState, Changes, Config, Core, CoreError, CoreEvent,
    EndReason, Endpoint, Lifecycle, Link, MessengerError, Platform, PlatformError, Received,
    Status, VaultKey,
};
use tokio::sync::broadcast;
use tokio::time::timeout;

// ---------------------------------------------------------------------- the stack

fn env(name: &str) -> Option<String> {
    let v = std::env::var(name).ok().filter(|v| !v.is_empty());
    assert!(
        v.is_some() || std::env::var_os("SONGBIRD_REQUIRE_STACK").is_none(),
        "SONGBIRD_REQUIRE_STACK is set but {name} is not"
    );
    v
}

/// `redis://:pass@host:port/` as (`host:port`, pass).
fn valkey(url: &str) -> (String, String) {
    let rest = url.trim_start_matches("redis://").trim_end_matches('/');
    let (auth, addr) = rest.rsplit_once('@').unwrap_or(("", rest));
    (addr.to_owned(), auth.trim_start_matches(':').to_owned())
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn binary(var: &str, name: &str) -> Option<PathBuf> {
    let path = std::env::var_os(var).map_or_else(
        || {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/debug")
                .join(name)
        },
        PathBuf::from,
    );
    if path.is_file() {
        return Some(path);
    }
    assert!(
        std::env::var_os("SONGBIRD_REQUIRE_STACK").is_none(),
        "SONGBIRD_REQUIRE_STACK is set but {} isn't built",
        path.display()
    );
    None
}

/// The api and delivery, started for one test and stopped with it.
struct Servers {
    children: Vec<Child>,
    endpoint: Endpoint,
    _dir: tempfile::TempDir,
}

impl Drop for Servers {
    fn drop(&mut self) {
        for c in &mut self.children {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn secret(dir: &Path, name: &str) -> String {
    let path = dir.join(format!("{name}.hex"));
    std::fs::write(&path, random_hex(32)).unwrap();
    owner_only(&path);
    path.display().to_string()
}

/// `n` random bytes as hex.
fn random_hex(n: usize) -> String {
    use std::fmt::Write as _;
    (0..n).fold(String::new(), |mut s, _| {
        let _ = write!(s, "{:02x}", rand_byte());
        s
    })
}

fn rand_byte() -> u8 {
    use std::hash::{BuildHasher as _, Hasher as _};
    // A fresh SipHash key per call from the OS: test secrets, never key material of a user.
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u8(0);
    h.finish().to_le_bytes()[0]
}

/// The internal CA's root and a node-link identity for each name (D-0044): the API sends
/// through the delivery node's link, so calls and HTTP sends have their send path.
fn link_identities(dir: &Path, names: &[&str]) -> String {
    use rcgen::{
        BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
        PKCS_ECDSA_P256_SHA256,
    };
    let ca_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
    let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    let ca_path = dir.join("ca.crt");
    std::fs::write(&ca_path, ca.self_signed(&ca_key).unwrap().pem()).unwrap();
    let issuer = Issuer::new(ca, ca_key);
    for name in names {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let mut p = CertificateParams::new(vec![(*name).to_owned()]).unwrap();
        p.is_ca = IsCa::ExplicitNoCa;
        p.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let cert = p.signed_by(&key, &issuer).unwrap();
        std::fs::write(dir.join(format!("{name}.crt")), cert.pem()).unwrap();
        let key_path = dir.join(format!("{name}.key"));
        std::fs::write(&key_path, key.serialize_pem()).unwrap();
        owner_only(&key_path);
    }
    ca_path.display().to_string()
}

fn owner_only(path: &Path) {
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
}

async fn servers() -> Option<Servers> {
    let surreal = env("SONGBIRD_TEST_SURREALDB")?;
    let surreal_user = env("SONGBIRD_TEST_SURREALDB_USER").unwrap_or_else(|| "root".into());
    let surreal_pass = env("SONGBIRD_TEST_SURREALDB_PASS")?;
    let (hot, hot_pass) = valkey(&env("SONGBIRD_TEST_VALKEY")?);
    let (jobs, jobs_pass) = valkey(&env("SONGBIRD_TEST_VALKEY_JOBS")?);
    let s3 = env("SONGBIRD_TEST_RUSTFS")?;
    let s3_key = env("SONGBIRD_TEST_RUSTFS_ACCESS_KEY")?;
    let s3_secret = env("SONGBIRD_TEST_RUSTFS_SECRET_KEY")?;
    let livekit = env("SONGBIRD_TEST_LIVEKIT")?;
    let livekit_key = env("SONGBIRD_TEST_LIVEKIT_KEY")?;
    let livekit_secret = env("SONGBIRD_TEST_LIVEKIT_SECRET")?;
    let iggy = env("SONGBIRD_TEST_IGGY")?;
    let iggy_user = env("SONGBIRD_TEST_IGGY_USER").unwrap_or_else(|| "iggy".into());
    let iggy_pass = env("SONGBIRD_TEST_IGGY_PASS")?;
    let api_bin = binary("SONGBIRD_TEST_API_BIN", "songbird-api")?;
    let delivery_bin = binary("SONGBIRD_TEST_DELIVERY_BIN", "songbird-delivery")?;

    let dir = tempfile::tempdir().unwrap();
    let dir_path = dir.path().to_path_buf();
    let d = dir_path.as_path();
    let (api_port, delivery_port) = (free_port(), free_port());
    let (api_admin, delivery_admin) = (free_port(), free_port());
    let push_pub = random_hex(32);
    // A database of its own: the stack's may pin other secrets (registry pins), as the
    // services' own live tests do.
    let log = std::env::var("SONGBIRD_TEST_SERVER_LOG").unwrap_or_else(|_| "warn".into());
    let database = format!("m1_{}", random_hex(8));
    let requests = secret(d, "requests");
    // Delivery as a one-node cluster on Iggy, the deployed shape: the API's send path (which
    // 1:1 calls need, for the contact check) links to it. A stream of its own per run.
    let (delivery_node, api_node) = ("delivery.m1.songbird.internal", "api.m1.songbird.internal");
    let ca = link_identities(d, &[delivery_node, api_node]);
    let stream = format!("m1_{}", &database[3..]);
    let idempotency = secret(d, "idempotency");
    let cluster_secret = secret(d, "cluster");
    let link_port = free_port();
    let key_dir = d.join("mailbox-keys");
    std::fs::DirBuilder::new().create(&key_dir).unwrap();
    std::fs::set_permissions(
        &key_dir,
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .unwrap();
    let key_dir = key_dir.display().to_string();
    let dd = d.display().to_string();
    let livekit_ws = livekit.replacen("http", "ws", 1);
    let api_toml = format!(
        r#"
[common]
environment = "dev"
admin_listen = "127.0.0.1:{api_admin}"
shutdown_grace_secs = 5
[common.log]
format = "pretty"
filter = "{log}"

[api]
listen = "127.0.0.1:{api_port}"
server_name = "api.localhost"
push_public_key = "{push_pub}"
push_index_secret = {{ file = "{push_index}" }}
[api.surrealdb]
addr = "{surreal}"
host = "localhost"
user = "{surreal_user}"
database = "{database}"
pass = {{ env = "SB_TEST_SURREAL_PASS" }}
timeout_ms = 30000
[api.valkey_hot]
addr = "{hot}"
pass = {{ env = "SB_TEST_VALKEY_HOT_PASS" }}
[api.jobs]
secret = {{ file = "{jobs_secret}" }}
[api.jobs.valkey]
addr = "{jobs}"
pass = {{ env = "SB_TEST_VALKEY_JOBS_PASS" }}
[api.s3]
addr = "{s3}"
bucket = "songbird-attachments"
access_key = {{ env = "SB_TEST_S3_KEY" }}
secret_key = {{ env = "SB_TEST_S3_SECRET" }}
[api.registration]
secret = {{ file = "{registration}" }}
invite_only = false
[api.registration.pow]
memory_kib = 8
iterations = 1
bits = 0
solutions = 1
[api.registration.throttle]
challenges_per_hour = 100000
challenge_burst = 10000
registrations_per_hour = 100000
registration_burst = 10000
global_registrations_per_hour = 1000000
[api.registration.escalation]
range_steps = [100000, 200000, 300000]
global_step = 1000000
max_extra_bits = 0
[api.usernames]
secret = {{ file = "{usernames}" }}
[api.keys]
secret = {{ file = "{keys}" }}
[api.profiles]
secret = {{ file = "{profiles}" }}
[api.storage]
secret = {{ file = "{storage}" }}
[api.media]
secret = {{ file = "{media}" }}
[api.requests]
secret = {{ file = "{requests}" }}
[api.send]
stream = "{stream}"
topic = "mailbox"
partitions = 2
idempotency_secret = {{ file = "{idempotency}" }}
cluster_secret = {{ file = "{cluster_secret}" }}
node_name = "{api_node}"
cert_chain = "{dd}/{api_node}.crt"
key = {{ file = "{dd}/{api_node}.key" }}
ca = "{ca}"
[api.send.valkey]
addr = "{hot}"
pass = {{ env = "SB_TEST_VALKEY_HOT_PASS" }}
[api.calls]
secret = {{ file = "{calls}" }}
livekit_url = "{livekit_ws}"
api_url = "{livekit}"
api_key = "{livekit_key}"
api_secret = {{ env = "SB_TEST_LIVEKIT_SECRET" }}
[api.calls.limits]
calls_per_hour = 10000
call_burst = 1000
"#,
        push_index = secret(d, "push-index"),
        jobs_secret = secret(d, "jobs"),
        registration = secret(d, "registration"),
        usernames = secret(d, "usernames"),
        keys = secret(d, "keys"),
        profiles = secret(d, "profiles"),
        storage = secret(d, "storage"),
        media = secret(d, "media"),
        calls = secret(d, "calls"),
    );
    let delivery_toml = format!(
        r#"
[common]
environment = "dev"
admin_listen = "127.0.0.1:{delivery_admin}"
shutdown_grace_secs = 5
[common.log]
format = "pretty"
filter = "{log}"

[delivery]
listen = "127.0.0.1:{delivery_port}"
server_name = "localhost"
franking_key = {{ file = "{franking}" }}
[delivery.mailbox]
backend = "iggy"
[delivery.mailbox.iggy]
addr = "{iggy}"
user = "{iggy_user}"
pass = {{ env = "SB_TEST_IGGY_PASS" }}
stream = "{stream}"
topic = "mailbox"
partitions = 2
idempotency_secret = {{ file = "{idempotency}" }}
key_dir = "{key_dir}"
master_key = {{ file = "{master}" }}
[delivery.router]
backend = "valkey"
[delivery.router.valkey]
addr = "{hot}"
pass = {{ env = "SB_TEST_VALKEY_HOT_PASS" }}
cluster_secret = {{ file = "{cluster_secret}" }}
[delivery.cluster]
node_name = "{delivery_node}"
link_listen = "127.0.0.1:{link_port}"
link_advertise = "127.0.0.1:{link_port}"
cert_chain = "{dd}/{delivery_node}.crt"
key = {{ file = "{dd}/{delivery_node}.key" }}
ca = "{ca}"
senders = ["api."]
[delivery.requests]
secret = {{ file = "{requests}" }}
[delivery.requests.valkey]
addr = "{hot}"
pass = {{ env = "SB_TEST_VALKEY_HOT_PASS" }}
[delivery.registry]
poll_ms = 500
[delivery.registry.surrealdb]
addr = "{surreal}"
host = "localhost"
user = "{surreal_user}"
database = "{database}"
pass = {{ env = "SB_TEST_SURREAL_PASS" }}
timeout_ms = 30000
"#,
        franking = secret(d, "franking"),
        master = secret(d, "mailbox-master"),
    );
    std::fs::write(d.join("api.toml"), api_toml).unwrap();
    std::fs::write(d.join("delivery.toml"), delivery_toml).unwrap();
    let start = |bin: &Path, config: &str| {
        Command::new(bin)
            .arg("--config")
            .arg(d.join(config))
            .env("SB_TEST_SURREAL_PASS", &surreal_pass)
            .env("SB_TEST_VALKEY_HOT_PASS", &hot_pass)
            .env("SB_TEST_VALKEY_JOBS_PASS", &jobs_pass)
            .env("SB_TEST_S3_KEY", &s3_key)
            .env("SB_TEST_S3_SECRET", &s3_secret)
            .env("SB_TEST_LIVEKIT_SECRET", &livekit_secret)
            .env("SB_TEST_IGGY_PASS", &iggy_pass)
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap()
    };
    let mut servers = Servers {
        children: Vec::new(),
        endpoint: Endpoint {
            api: format!("http://127.0.0.1:{api_port}"),
            api_name: "api.localhost".into(),
            ws_addr: format!("127.0.0.1:{delivery_port}"),
            ws_name: "localhost".into(),
            billing: "http://127.0.0.1:9".into(),
            proxy: None,
        },
        _dir: dir,
    };
    // One after the other: each defines the new database's schema, which conflicts at once.
    for (bin, config, port) in [
        (&api_bin, "api.toml", api_port),
        (&delivery_bin, "delivery.toml", delivery_port),
    ] {
        let mut child = start(bin, config);
        let ready = timeout(Duration::from_secs(60), async {
            while tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .is_err()
            {
                if let Some(status) = child.try_wait().unwrap() {
                    return Err(status);
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Ok(())
        })
        .await;
        servers.children.push(child); // killed with the others whatever happens next
        let ready = ready
            .unwrap_or_else(|_| panic!("{config}'s server didn't start listening within a minute"));
        if let Err(status) = ready {
            panic!("{config}'s server exited before listening: {status}");
        }
    }
    Some(servers)
}

// ---------------------------------------------------------------------- a core

/// A vault key kept in memory, as the Keychain keeps one.
struct Keychain([u8; 32]);

impl Platform for Keychain {
    fn vault_key(&self) -> Result<VaultKey, PlatformError> {
        Ok(VaultKey::new(self.0))
    }
}

/// A device: its core, its media and where it keeps its data.
struct Device {
    name: &'static str,
    core: Option<Core>,
    media: Arc<LiveKitMedia>,
    events: broadcast::Receiver<CoreEvent>,
    key: [u8; 32],
    dir: PathBuf,
    endpoint: Endpoint,
}

const RATE: u32 = 48_000;

impl Device {
    fn start(name: &'static str, dir: PathBuf, endpoint: &Endpoint, key: [u8; 32]) -> Self {
        let media = Arc::new(LiveKitMedia::new(AudioInput::Pcm {
            sample_rate: RATE,
            channels: 1,
        }));
        let core = Core::start(
            Arc::new(Keychain(key)),
            Config {
                data_dir: dir.clone(),
                endpoint: endpoint.clone(),
                media: Some(media.clone()),
            },
        )
        .unwrap();
        let events = core.events();
        Self {
            name,
            core: Some(core),
            media,
            events,
            key,
            dir,
            endpoint: endpoint.clone(),
        }
    }

    fn core(&self) -> &Core {
        self.core.as_ref().unwrap()
    }

    async fn ready(&self) {
        let state = until(&mut self.core().lifecycle().changes(), 20, |s| {
            (*s != Lifecycle::Starting).then(|| s.clone())
        })
        .await;
        assert_eq!(state, Lifecycle::Ready, "{} didn't start", self.name);
    }

    /// Registers, then waits for its keys to be published and its connection to be up.
    async fn register(&mut self) -> Account {
        let account = self.core().register(None).await.unwrap();
        self.event(30, |e| (*e == CoreEvent::Published).then_some(()))
            .await;
        until(&mut self.core().link().changes(), 30, |l| {
            (*l == Link::Connected).then_some(())
        })
        .await;
        account
    }

    /// The next event `pick` takes, within `secs`.
    async fn event<T>(&mut self, secs: u64, mut pick: impl FnMut(&CoreEvent) -> Option<T>) -> T {
        let name = self.name;
        timeout(Duration::from_secs(secs), async {
            loop {
                match self.events.recv().await {
                    Ok(e) => {
                        if let Some(t) = pick(&e) {
                            return t;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => panic!("{name}'s events ended"),
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{name} waited {secs} s for an event"))
    }

    /// A message from `from` with `text`.
    async fn receives(&mut self, from: [u8; 16], text: &str) {
        let got = self
            .event(30, |e| match e {
                CoreEvent::Received(Received::Message(m)) if m.author == from => {
                    Some(m.text.clone())
                }
                _ => None,
            })
            .await;
        assert_eq!(got, text);
    }

    /// The call reaching a state `pick` takes, within `secs`.
    async fn call_until(&self, secs: u64, mut pick: impl FnMut(&CallState) -> bool) -> CallState {
        until(&mut self.core().call().changes(), secs, |c| {
            c.as_ref().filter(|c| pick(c)).cloned()
        })
        .await
    }

    /// Stops the core, as the app does at the end of the process.
    async fn stop(&mut self) {
        if let Some(core) = self.core.take() {
            tokio::task::spawn_blocking(move || core.stop())
                .await
                .unwrap();
        }
    }

    /// Starts the core again over the same data and vault key.
    async fn restart(&mut self) {
        self.stop().await;
        *self = Self::start(self.name, self.dir.clone(), &self.endpoint, self.key);
        self.ready().await;
    }

    /// Sends a 440 Hz tone into whatever call this device is in, until the test ends.
    fn tone(&self) -> tokio::task::JoinHandle<()> {
        let media = Arc::clone(&self.media);
        tokio::spawn(async move {
            let mut n: u64 = 0;
            let mut tick = tokio::time::interval(Duration::from_millis(10));
            loop {
                tick.tick().await;
                let pcm: Vec<i16> = (0..u64::from(RATE / 100))
                    .map(|i| {
                        let t = (n + i) as f64 / f64::from(RATE);
                        (8000.0 * (2.0 * std::f64::consts::PI * 440.0 * t).sin()) as i16
                    })
                    .collect();
                n += u64::from(RATE / 100);
                media.send_pcm(&pcm).await;
            }
        })
    }
}

async fn until<T: Clone, R>(
    changes: &mut Changes<T>,
    secs: u64,
    mut pick: impl FnMut(&T) -> Option<R>,
) -> R {
    timeout(Duration::from_secs(secs), async {
        loop {
            let v = changes.next().await.expect("the core stopped");
            if let Some(r) = pick(&v) {
                return r;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("waited {secs} s for a state"))
}

/// Whether the other side's audio carries the tone within `secs`: a frame louder than silence
/// or concealment, after the first second (the decoder conceals lost frames by repeating the
/// last good audio for a moment).
async fn hears_tone(media: &LiveKitMedia, secs: u64) -> bool {
    let mut tracks = media.remote_audio().expect("remote audio is read once");
    timeout(Duration::from_secs(secs), async {
        let (_, audio) = tracks.recv().await?;
        let mut frames = Box::pin(audio.frames(RATE, 1));
        let mut skip = 100;
        while let Some(f) = frames.next().await {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            if f.samples.iter().any(|s| s.unsigned_abs() > 4000) {
                return Some(());
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
    .is_some()
}

fn random_key() -> [u8; 32] {
    std::array::from_fn(|_| rand_byte())
}

// ---------------------------------------------------------------------- the gate

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_cores_exchange_messages_and_a_call_with_no_ui() {
    let Some(stack) = servers().await else {
        eprintln!("two_cores: no stack, skipped");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut alice = Device::start("alice", data.path().join("alice"), ep, random_key());
    let mut bob = Device::start("bob", data.path().join("bob"), ep, random_key());
    let mut carol = Device::start("carol", data.path().join("carol"), ep, random_key());
    alice.ready().await;
    bob.ready().await;
    carol.ready().await;
    let a = alice.register().await;
    let b = bob.register().await;
    let c = carol.register().await;
    assert_ne!(a.id, b.id);

    // --- Messages, with delivery and read receipts.
    let first = alice
        .core()
        .send_text(b.id, "hello bob".into())
        .await
        .unwrap();
    bob.receives(a.id, "hello bob").await;
    let delivered = alice
        .event(30, |e| match e {
            CoreEvent::Received(Received::Status { id, status }) if *id == first => Some(*status),
            _ => None,
        })
        .await;
    assert_eq!(delivered, Status::Delivered);
    // A stranger's first message is a request until it is accepted.
    assert!(bob.core().is_request(a.id).await.unwrap());
    bob.core().accept_request(a.id).await.unwrap();
    assert!(!bob.core().is_request(a.id).await.unwrap());
    bob.core().send_text(a.id, "hi alice".into()).await.unwrap();
    alice.receives(b.id, "hi alice").await;
    bob.core().mark_read(a.id).await.unwrap();
    alice
        .event(30, |e| match e {
            CoreEvent::Received(Received::Status { id, status })
                if *id == first && *status == Status::Read =>
            {
                Some(())
            }
            _ => None,
        })
        .await;
    let chats = bob.core().chats().await.unwrap();
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].id, a.id);
    let texts: Vec<String> = bob
        .core()
        .messages(a.id, None, 10)
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.text)
        .collect();
    assert_eq!(texts, ["hello bob", "hi alice"]);

    // --- A stranger's call never rings.
    carol
        .core()
        .send_text(b.id, "hi, it's carol".into())
        .await
        .unwrap();
    bob.receives(c.id, "hi, it's carol").await;
    // Without bob's access key carol has no contact proof: the server refuses the call
    // (§8.6), so nothing reaches bob.
    let refused = carol.core().start_call(b.id, false).await;
    assert!(
        matches!(
            refused,
            Err(CoreError::Call(CallError::Core(MessengerError::Server(
                404
            ))))
        ),
        "a stranger's call was placed: {refused:?}"
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(bob.core().call().get(), None, "a stranger's call rang");
    let _ = carol.core().hang_up();
    // Accepted, and answered: carol now holds bob's access key.
    bob.core().accept_request(c.id).await.unwrap();
    bob.core().send_text(c.id, "hi carol".into()).await.unwrap();
    carol.receives(b.id, "hi carol").await;

    // --- A call with encrypted audio both ways and verified hellos.
    let tones = [alice.tone(), bob.tone(), carol.tone()];
    let call = alice.core().start_call(b.id, false).await.unwrap();
    assert_eq!(
        alice.core().call().get().map(|s| s.phase),
        Some(CallPhase::Ringing)
    );
    let ringing = bob.call_until(30, |s| s.phase == CallPhase::Incoming).await;
    assert_eq!((ringing.id, ringing.peer), (call, Some(a.id)));
    bob.core().answer_call().await.unwrap();
    // Each side names the other once its hello checks out, and both see the same code.
    let at_bob = bob
        .call_until(30, |s| {
            s.phase == CallPhase::Connected
                && s.participants.iter().any(|p| p.account == Some(a.id))
        })
        .await;
    let at_alice = alice
        .call_until(30, |s| {
            s.phase == CallPhase::Connected
                && s.participants.iter().any(|p| p.account == Some(b.id))
        })
        .await;
    assert!(at_alice.code.is_some());
    assert_eq!(at_alice.code, at_bob.code, "both sides see one code");
    assert!(
        hears_tone(&bob.media, 30).await,
        "bob didn't hear alice's audio"
    );
    assert!(
        hears_tone(&alice.media, 30).await,
        "alice didn't hear bob's audio"
    );

    // --- Busy: carol calls bob while bob is in the call.
    carol.core().start_call(b.id, false).await.unwrap();
    let busy = carol
        .call_until(30, |s| matches!(s.phase, CallPhase::Ended(_)))
        .await;
    assert_eq!(busy.phase, CallPhase::Ended(EndReason::Busy));
    assert_eq!(bob.core().call().get().map(|s| s.id), Some(call));

    // --- Hanging up ends it on both sides.
    bob.core().hang_up().unwrap();
    assert_eq!(
        bob.call_until(10, |s| matches!(s.phase, CallPhase::Ended(_)))
            .await
            .phase,
        CallPhase::Ended(EndReason::Hangup)
    );
    assert_eq!(
        alice
            .call_until(30, |s| matches!(s.phase, CallPhase::Ended(_)))
            .await
            .phase,
        CallPhase::Ended(EndReason::Hangup)
    );
    for t in tones {
        t.abort();
    }

    // --- A restarted core keeps its account, its keys and its messages.
    alice.restart().await;
    assert_eq!(alice.core().account().get(), Some(a));
    let texts: Vec<String> = alice
        .core()
        .messages(b.id, None, 10)
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.text)
        .collect();
    assert_eq!(texts, ["hello bob", "hi alice"]);
    until(&mut alice.core().link().changes(), 30, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
    alice
        .core()
        .send_text(b.id, "back again".into())
        .await
        .unwrap();
    bob.receives(a.id, "back again").await;
    bob.core()
        .send_text(a.id, "welcome back".into())
        .await
        .unwrap();
    alice.receives(b.id, "welcome back").await;

    for d in [&mut alice, &mut bob, &mut carol] {
        d.stop().await;
    }
}
