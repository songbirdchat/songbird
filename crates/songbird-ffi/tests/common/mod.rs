//! What every headless test against the compose stack shares: the real
//! `songbird-api` and `songbird-delivery` binaries started on free ports, each run with a
//! database and a stream of its own, and the waits the tests use.
//!
//! Needs the stack (`cargo xtask compose up`) and its settings in the environment, as CI's
//! core job sets them; skipped without them unless `SONGBIRD_REQUIRE_STACK` is set.
#![allow(
    dead_code,
    unreachable_pub,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test support: each test binary uses part of it"
)]

pub mod phone;
pub mod push;

use std::net::{SocketAddrV4, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use songbird_session::{Changes, Endpoint};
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

/// The backup vault's bucket on the stack's `RustFS`.
pub const VAULT_BUCKET: &str = "songbird-vault-test";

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

// Port 0 only reserves an address while its listener is alive. Never let a
// sibling fixture allocate ports in the handoff window before the services
// bind. The actual calls and all other test traffic still run concurrently.
static STARTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Service {
    name: &'static str,
    command: Command,
    address: SocketAddrV4,
    admin_port: u16,
}

/// The api and delivery, started for one test and stopped with it.
pub struct Servers {
    children: Vec<(&'static str, Child)>,
    launch: Vec<Service>,
    database: String,
    pub endpoint: Endpoint,
    /// The api's admin port (`/metrics`).
    pub api_admin: u16,
    /// The deployment's token secret (billing issues under it, the api redeems).
    pub token_secret: [u8; 32],
    /// The support key's private half.
    pub support_private: [u8; 32],
    /// The push service's private key: the phones seal their addresses to its public half.
    pub push_private: [u8; 32],
    config_dir: tempfile::TempDir,
}

impl Servers {
    /// Makes every group entry written so far older than the 30 days the log keeps them.
    pub fn expire_group_entries(&self) {
        use std::io::Write as _;
        let user = env("SONGBIRD_TEST_SURREALDB_USER").unwrap_or_else(|| "root".into());
        // The password goes in on standard input, not where other processes can see it.
        let mut curl = Command::new("curl")
            .args(["--silent", "--fail", "--show-error", "--config", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let config = format!(
            "url = \"http://{}/sql\"\nuser = \"{user}:{}\"\nheader = \"accept: application/json\"\n\
             header = \"surreal-ns: songbird\"\nheader = \"surreal-db: {}\"\n\
             data = \"UPDATE pg1_entry SET at = time::now() - 31d RETURN NONE;\"\n",
            env("SONGBIRD_TEST_SURREALDB").unwrap(),
            env("SONGBIRD_TEST_SURREALDB_PASS").unwrap(),
            self.database,
        );
        curl.stdin
            .take()
            .unwrap()
            .write_all(config.as_bytes())
            .unwrap();
        let out = curl.wait_with_output().unwrap();
        let answer = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && answer.contains("\"OK\""),
            "{answer}"
        );
    }

    /// A counter from the api's `/metrics`, by its registered name (0 when it isn't there).
    pub async fn api_counter(&self, name: &str) -> u64 {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", self.api_admin))
            .await
            .unwrap();
        tcp.write_all(b"GET /metrics HTTP/1.0\r\nhost: localhost\r\n\r\n")
            .await
            .unwrap();
        let mut out = String::new();
        tcp.read_to_string(&mut out).await.unwrap();
        // Exposed as `songbird_<name>_total`, with or without labels.
        let full = format!("songbird_{name}_total");
        out.lines()
            .filter(|l| {
                l.split([' ', '{'])
                    .next()
                    .is_some_and(|metric| metric == full)
            })
            // Counters are whole numbers in the exposition.
            .filter_map(|l| l.rsplit(' ').next()?.parse::<u64>().ok())
            .sum()
    }
}

impl Drop for Servers {
    fn drop(&mut self) {
        for (_, c) in &mut self.children {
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

fn random_hex_of(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn unhex32(h: &str) -> Option<[u8; 32]> {
    let v: Vec<u8> = (0..h.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(h.get(i..i + 2)?, 16).ok())
        .collect::<Option<_>>()?;
    v.try_into().ok()
}

fn rand_byte() -> u8 {
    use std::hash::{BuildHasher as _, Hasher as _};
    // A fresh SipHash key per call from the OS: test secrets, never key material of a user.
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u8(0);
    h.finish().to_le_bytes()[0]
}

/// The internal CA's root and a node-link identity for each name: the API sends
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

pub async fn servers() -> Option<Servers> {
    servers_with(false).await
}

/// A development CA and a certificate for this machine's loopback address under it, as
/// `songbird-admin ca dev-lan` makes for a LAN address: (CA PEM, cert path, key path).
fn dev_tls(dir: &Path, host: std::net::Ipv4Addr) -> (Vec<u8>, String, String) {
    use rcgen::{
        BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
        KeyUsagePurpose, PKCS_ECDSA_P256_SHA256, SanType,
    };
    let ca_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
    let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    ca.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let ca_pem = ca.self_signed(&ca_key).unwrap().pem().into_bytes();
    let issuer = Issuer::new(ca, ca_key);
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
    let mut p = CertificateParams::new(Vec::<String>::new()).unwrap();
    p.subject_alt_names = vec![SanType::IpAddress(host.into())];
    p.is_ca = IsCa::ExplicitNoCa;
    p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let cert = p.signed_by(&key, &issuer).unwrap();
    let (cert_path, key_path) = (dir.join("lan.crt"), dir.join("lan.key"));
    std::fs::write(&cert_path, cert.pem()).unwrap();
    std::fs::write(&key_path, key.serialize_pem()).unwrap();
    owner_only(&key_path);
    (
        ca_pem,
        cert_path.display().to_string(),
        key_path.display().to_string(),
    )
}

/// The servers; with `tls`, the api and delivery serve TLS under a development CA, which the
/// endpoint carries.
pub async fn servers_with(tls: bool) -> Option<Servers> {
    servers_polling(tls, 500).await
}

/// The servers, with delivery's copy of the directory following the registry only every
/// `poll_ms` (the slowest allowed is 10 s): a profile published just now isn't in it yet.
pub async fn servers_polling(tls: bool, poll_ms: u64) -> Option<Servers> {
    bound_servers(tls, poll_ms, std::net::Ipv4Addr::LOCALHOST).await
}

pub async fn bound_servers(
    tls: bool,
    poll_ms: u64,
    bind_ip: std::net::Ipv4Addr,
) -> Option<Servers> {
    assert!(bind_ip.is_loopback() || (tls && bind_ip.is_private()));
    let name = bind_ip.to_string();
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
    let billing_bin = binary("SONGBIRD_TEST_BILLING_BIN", "songbird-billing")?;

    let dir = tempfile::tempdir().unwrap();
    let dir_path = dir.path().to_path_buf();
    let d = dir_path.as_path();
    let _starting = STARTING.lock().await;
    // Keep every port reserved until the config files are ready. Dropping
    // each listener separately lets the OS hand two services the same port.
    let reservations: [TcpListener; 7] =
        std::array::from_fn(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [
        api_port,
        delivery_port,
        api_admin,
        delivery_admin,
        billing_port,
        billing_admin,
        link_port,
    ] = reservations
        .each_ref()
        .map(|l| l.local_addr().unwrap().port());
    // The token keys, shared by the api (redeems) and billing (issues), as deployed.
    let tokens = secret(d, "tokens");
    let token_secret: [u8; 32] = std::fs::read_to_string(&tokens)
        .ok()
        .and_then(|h| unhex32(h.trim()))
        .unwrap();
    // The support team's key: its private half stays with the test, as with staff.
    let support_private: [u8; 32] = std::array::from_fn(|_| rand_byte());
    let support_key = random_hex_of(
        &songbird_keys::provisioning::ProvisioningKey::from_private(&support_private)
            .unwrap()
            .public(),
    );
    let push_private: [u8; 32] = std::array::from_fn(|_| rand_byte());
    let push_public = songbird_keys::push_token::key_pair(&push_private)
        .unwrap()
        .1;
    let push_pub = random_hex_of(&push_public);
    // A database of its own: the stack's may pin other secrets (registry pins), as the
    // services' own live tests do.
    let log = std::env::var("SONGBIRD_TEST_SERVER_LOG").unwrap_or_else(|_| "warn".into());
    let database = format!("it_{}", random_hex(8));
    let requests = secret(d, "requests");
    // Delivery as a one-node cluster on Iggy, the deployed shape: the API's send path (which
    // 1:1 calls need, for the contact check) links to it. A stream of its own per run.
    let (delivery_node, api_node) = ("delivery.it.songbird.internal", "api.it.songbird.internal");
    let ca = link_identities(d, &[delivery_node, api_node]);
    let stream = format!("it_{}", &database[3..]);
    let idempotency = secret(d, "idempotency");
    let cluster_secret = secret(d, "cluster");
    // One franking key for delivery and the api: sealed sends are franked by the api.
    let franking = secret(d, "franking");
    // Discard the private half. The lab only exercises submission and deduplication.
    let moderation = random_hex_of(
        &songbird_keys::provisioning::ProvisioningKey::generate()
            .unwrap()
            .public(),
    );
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
    let jobs_secret = secret(d, "jobs");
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
listen = "{bind_ip}:{api_port}"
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
sealed_sender = true
[api.storage]
secret = {{ file = "{storage}" }}
[api.media]
secret = {{ file = "{media}" }}
[api.requests]
secret = {{ file = "{requests}" }}
[api.reports]
moderation_key = "{moderation}"
[api.send]
stream = "{stream}"
topic = "mailbox"
partitions = 2
idempotency_secret = {{ file = "{idempotency}" }}
franking_key = {{ file = "{franking}" }}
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
[api.vault]
secret = {{ file = "{vault}" }}
bucket = "{VAULT_BUCKET}"
[api.tokens]
secret = {{ file = "{tokens}" }}
[api.support]
key = "{support_key}"
"#,
        push_index = secret(d, "push-index"),
        registration = secret(d, "registration"),
        usernames = secret(d, "usernames"),
        keys = secret(d, "keys"),
        profiles = secret(d, "profiles"),
        storage = secret(d, "storage"),
        media = secret(d, "media"),
        calls = secret(d, "calls"),
        vault = secret(d, "vault"),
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
listen = "{bind_ip}:{delivery_port}"
server_name = "{delivery_name}"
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
poll_ms = {poll_ms}
[delivery.registry.surrealdb]
addr = "{surreal}"
host = "localhost"
user = "{surreal_user}"
database = "{database}"
pass = {{ env = "SB_TEST_SURREAL_PASS" }}
timeout_ms = 30000
[delivery.jobs]
secret = {{ file = "{jobs_secret}" }}
[delivery.jobs.valkey]
addr = "{jobs}"
pass = {{ env = "SB_TEST_VALKEY_JOBS_PASS" }}
"#,
        delivery_name = if tls { name.as_str() } else { "localhost" },
        master = secret(d, "mailbox-master"),
    );
    // Billing with no payment provider configured: its proofs resolve to no subscription.
    let billing_toml = format!(
        r#"
[common]
environment = "dev"
admin_listen = "127.0.0.1:{billing_admin}"
shutdown_grace_secs = 5
[common.log]
format = "pretty"
filter = "{log}"

[billing]
listen = "127.0.0.1:{billing_port}"
environment = "sandbox"
secret = {{ file = "{billing_secret}" }}
[billing.surrealdb]
addr = "{surreal}"
host = "localhost"
user = "{surreal_user}"
database = "billing_{run}"
pass = {{ env = "SB_TEST_SURREAL_PASS" }}
timeout_ms = 30000
[billing.tokens]
secret = {{ file = "{tokens}" }}
"#,
        billing_secret = secret(d, "billing"),
        run = &database[3..],
    );
    std::fs::write(d.join("billing.toml"), billing_toml).unwrap();
    let (mut api_toml, mut delivery_toml) = (api_toml, delivery_toml);
    let dev_ca = tls.then(|| {
        let (ca, cert, key) = dev_tls(d, bind_ip);
        let section = format!("cert_chain = \"{cert}\"\nkey = {{ file = \"{key}\" }}\n");
        api_toml.push_str("[api.tls]\n");
        api_toml.push_str(&section);
        delivery_toml.push_str("[delivery.tls]\n");
        delivery_toml.push_str(&section);
        ca
    });
    // The backup vault's own bucket (the api makes only the attachments').
    songbird_s3::Client::new(songbird_s3::Config::new(
        s3.clone(),
        VAULT_BUCKET.into(),
        songbird_types::Secret::new(s3_key.clone()),
        songbird_types::Secret::new(s3_secret.clone()),
    ))
    .unwrap()
    .create_bucket()
    .await
    .unwrap();
    std::fs::write(d.join("api.toml"), api_toml).unwrap();
    std::fs::write(d.join("delivery.toml"), delivery_toml).unwrap();
    let start = |bin: &Path, config: &str| {
        let mut command = Command::new(bin);
        command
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
            .stderr(Stdio::inherit());
        command
    };
    let mut servers = Servers {
        children: Vec::new(),
        launch: Vec::new(),
        database,
        api_admin,
        endpoint: Endpoint {
            api: format!(
                "{}://{bind_ip}:{api_port}",
                if tls { "https" } else { "http" }
            ),
            api_name: "api.localhost".into(),
            ws_addr: format!("{bind_ip}:{delivery_port}"),
            ws_name: if tls { name.as_str() } else { "localhost" }.into(),
            billing: format!("http://127.0.0.1:{billing_port}"),
            proxy: None,
            content_relay: None,
            push_key: Some(push_public),
            dev_ca,
        },
        token_secret,
        support_private,
        push_private,
        config_dir: dir,
    };
    // One after the other: each defines the new database's schema, which conflicts at once.
    for (bin, config, port, admin_port) in [
        (&api_bin, "api.toml", api_port, api_admin),
        (
            &delivery_bin,
            "delivery.toml",
            delivery_port,
            delivery_admin,
        ),
        (&billing_bin, "billing.toml", billing_port, billing_admin),
    ] {
        let ip = if port == billing_port {
            std::net::Ipv4Addr::LOCALHOST
        } else {
            bind_ip
        };
        servers.launch.push(Service {
            name: config,
            command: start(bin, config),
            address: SocketAddrV4::new(ip, port),
            admin_port,
        });
    }
    drop(reservations);
    servers.launch_locked().await;
    Some(servers)
}

/// A port can accept TCP before the intended process is ready, including
/// while it belongs to a reservation. The admin endpoint is always local,
/// even for a dev-TLS lab listening on the LAN.
pub async fn service_ready(address: SocketAddrV4, admin_port: u16) -> bool {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpStream;

    let probe = async {
        let mut tcp = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, admin_port)).await?;
        tcp.write_all(b"GET /readyz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await?;
        let mut reply = String::new();
        tcp.take(4096).read_to_string(&mut reply).await?;
        let ready = reply.len() < 4096
            && reply.starts_with("HTTP/1.1 200 ")
            && matches!(reply.split_once("\r\n\r\n"), Some((_, "ready\n")));
        Ok::<_, std::io::Error>(ready && TcpStream::connect(address).await.is_ok())
    };
    matches!(timeout(Duration::from_secs(1), probe).await, Ok(Ok(true)))
}

impl Servers {
    pub async fn launch_all(&mut self) {
        let _starting = STARTING.lock().await;
        self.launch_locked().await;
    }

    fn assert_running(children: &mut [(&'static str, Child)]) {
        for (name, child) in children {
            if let Some(status) = child.try_wait().unwrap() {
                panic!("{name} exited during test startup: {status}");
            }
        }
    }

    /// Stops the api alone: the phones stay connected to delivery.
    pub fn stop_api(&mut self) {
        self.stop("api.toml");
    }

    /// Stops delivery alone: the api still answers.
    pub fn stop_delivery(&mut self) {
        self.stop("delivery.toml");
    }

    fn stop(&mut self, service: &str) {
        let at = self.children.iter().position(|(name, _)| *name == service);
        let (_, mut child) = self.children.remove(at.expect("the service runs"));
        child.kill().unwrap();
        child.wait().unwrap();
    }

    /// Starts what was stopped.
    pub async fn start_stopped(&mut self) {
        self.launch_missing().await;
    }

    async fn launch_locked(&mut self) {
        assert!(self.children.is_empty());
        self.launch_missing().await;
    }

    async fn launch_missing(&mut self) {
        for service in &mut self.launch {
            if self.children.iter().any(|(name, _)| *name == service.name) {
                continue;
            }
            // Put each child under the fixture's Drop guard before awaiting.
            self.children
                .push((service.name, service.command.spawn().unwrap()));
            timeout(Duration::from_secs(60), async {
                loop {
                    Self::assert_running(&mut self.children);
                    if service_ready(service.address, service.admin_port).await {
                        Self::assert_running(&mut self.children);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("{} did not become ready within a minute", service.name));
        }
    }

    pub fn stop_lab(&mut self) {
        assert!(
            self.launch
                .iter()
                .all(|service| service.address.ip().is_loopback())
        );
        self.stop_children();
    }

    /// The device rehearsal stops only the children it launched. The
    /// separate database restoration path still requires loopback.
    #[cfg(feature = "dev-tls")]
    pub fn pause_device_lab(&mut self, host: std::net::Ipv4Addr) {
        assert!(host.is_private() && self.endpoint.dev_ca.is_some());
        assert!(
            self.launch
                .iter()
                .all(|s| s.address.ip().is_loopback() || *s.address.ip() == host)
        );
        self.stop_children();
    }

    fn stop_children(&mut self) {
        for (_, mut c) in self.children.drain(..) {
            c.kill().unwrap();
            c.wait().unwrap();
        }
    }

    /// Only the ignored, loopback-only reset drill calls this. Keep endpoints,
    /// signing keys, object store and the mailbox stream across the restart.
    pub async fn restore_lab(&mut self) {
        self.stop_lab();
        let restored = format!("restore_{}", random_hex(8));
        let script =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/group-recovery/restore-lab.py");
        assert!(
            Command::new("python3")
                .arg(script)
                .args([&self.database, &restored])
                .status()
                .unwrap()
                .success()
        );
        for name in ["api.toml", "delivery.toml"] {
            let p = self.config_dir.path().join(name);
            let config = std::fs::read_to_string(&p).unwrap();
            let old = format!("database = \"{}\"", self.database);
            assert_eq!(config.matches(&old).count(), 1);
            std::fs::write(
                p,
                config.replace(&old, &format!("database = \"{restored}\"")),
            )
            .unwrap();
        }
        self.launch_all().await;
    }
}

/// The first state `pick` takes, within `secs` (the current state counts).
pub async fn until<T: Clone + std::fmt::Debug, R>(
    changes: &mut Changes<T>,
    secs: u64,
    mut pick: impl FnMut(&T) -> Option<R>,
) -> R {
    // The last state seen, for the failure message: what was there instead.
    let mut last = None;
    let found = timeout(Duration::from_secs(secs), async {
        loop {
            let v = changes.next().await.expect("the core stopped");
            if let Some(r) = pick(&v) {
                return r;
            }
            last = Some(v);
        }
    })
    .await;
    found.unwrap_or_else(|_| panic!("waited {secs} s for a state; the last was {last:#?}"))
}

/// A vault key kept in memory, as the Keychain keeps one.
pub struct Keychain(pub [u8; 32]);

impl songbird_session::Platform for Keychain {
    fn vault_key(&self) -> Result<songbird_session::VaultKey, songbird_session::PlatformError> {
        Ok(songbird_session::VaultKey::new(self.0))
    }
}

/// A random vault key.
pub fn random_key() -> [u8; 32] {
    std::array::from_fn(|_| rand_byte())
}

// ---------------------------------------------------------------------- group changes

/// `f`'s answer, once the api lists the people it adds. The api checks a commit's added devices
/// against its own copy of the directory, which follows the registry every second or so: a
/// device registered moments ago is refused (400, "credential") until it shows there. People
/// are rarely added to a group seconds after registering; the tests add them at once.
pub async fn listed<T, Fut: Future<Output = Result<T, songbird_session::CoreError>>>(
    mut f: impl FnMut() -> Fut,
) -> T {
    for _ in 0..10 {
        match f().await {
            Err(e) if format!("{e:?}").contains("Server(400)") => {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            other => return other.unwrap(),
        }
    }
    panic!("the api never listed the devices this group change adds");
}
