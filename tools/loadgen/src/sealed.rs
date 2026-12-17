//! Sealed sends through `api` (D-0330, D-0332): the path that carries contacts' messages,
//! receipts and typing since sealed sender went on, which the WebSocket scenarios never drive.
//!
//! ```text
//! songbird-loadgen sealed-seed --accounts N --out DIR ...   accounts in the registry + seeds
//! songbird-loadgen sealed --api A --seeds DIR/sealed-seeds.txt --mode burst ...
//! ```
//!
//! `sealed-seed` writes accounts straight into the registry (SurrealDB), each with one device and
//! a closed profile with an access key, so the api checks a real key on every send and delivery
//! authenticates the devices from the registry as it does in deployments.
//!
//! `sealed` simulates people in conversations. Each person writes to one partner at exponential
//! intervals (`--gap-secs`): a typing batch (`PUT /v1/ephemeral/sealed`), the message
//! `--typing-secs` later (`PUT /v1/messages/sealed`, franked), then the partner's delivered and
//! read receipts (silent sealed sends). Requests are byte for byte what app-core sends. How
//! connections are used is the question being measured (`--mode`):
//! - `fresh`: a new TCP and TLS connection for every request (D-0330);
//! - `burst`: a device's connection reused while it keeps sending, closed after 8 s unused or at
//!   60 s of age (D-0332, the apps today);
//! - `kept`: one connection per device for the whole run, reopened only when the server closes
//!   it (Signal's anonymous socket, as far as HTTP/1.1 can stand in for it).
//!
//! TLS resumption is off in every mode, as on the apps' unlinked connections. Optional
//! WebSocket receivers (`--ws`) connect every device to delivery, acknowledge what arrives and
//! time it from the send; `--storm-at` drops all of them at once mid-run.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail, ensure};
use bytes::{BufMut as _, Bytes, BytesMut};
use http_body_util::{BodyExt as _, Full};
use hyper::client::conn::http1::SendRequest;
use hyper_util::rt::TokioIo;
use songbird_client::{Client, ClientConfig, DeviceKey, Event, ResumeState, State};
use songbird_proto::ephemeral::SealedBatch;
use songbird_proto::frame::{Recipient, SendFrame, SendHints, SendPayload, SendStatus};
use songbird_proto::{ClientFrame, Limits, ServerFrame};
use songbird_types::{AccountId, DeviceId};
use tokio::sync::Mutex;

use crate::stats;

/// How long a burst connection may sit unused (the apps' `BURST_IDLE`).
const BURST_IDLE: Duration = Duration::from_secs(8);
/// The oldest a burst connection gets (the apps' `BURST_MAX_AGE`).
const BURST_MAX_AGE: Duration = Duration::from_secs(60);
/// Envelope sizes: a padded text message, a receipt, a typing event.
const MESSAGE_BYTES: usize = 512;
const RECEIPT_BYTES: usize = 160;
const TYPING_BYTES: usize = 96;

// ----- seeding -------------------------------------------------------------------------------

#[derive(Debug, clap::Args)]
pub(crate) struct SeedArgs {
    /// SurrealDB `host:port` (the registry the api and delivery read).
    #[arg(long, default_value = "127.0.0.1:47800")]
    surreal: String,
    /// SurrealDB user.
    #[arg(long, default_value = "root")]
    surreal_user: String,
    /// Environment variable holding the SurrealDB password.
    #[arg(long, default_value = "SURREAL_PASS")]
    surreal_pass_env: String,
    /// Registry namespace (as the services' `namespace`).
    #[arg(long, default_value = "bench")]
    namespace: String,
    /// Registry database (as the services' `database`).
    #[arg(long, default_value = "sealed")]
    database: String,
    /// Accounts to create, one device each.
    #[arg(long)]
    accounts: usize,
    /// Output directory for `sealed-seeds.txt`.
    #[arg(long)]
    out: PathBuf,
    /// Accounts written at once.
    #[arg(long, default_value_t = 64)]
    concurrency: usize,
}

/// A seeded device: its key, account and the access key its profile carries.
#[derive(Clone)]
struct Seeded {
    id: DeviceId,
    seed: [u8; 32],
    access: [u8; 16],
}

pub(crate) fn seed_main(a: &SeedArgs) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    rt.block_on(seed(a))
}

async fn seed(a: &SeedArgs) -> anyhow::Result<()> {
    use std::fmt::Write as _;
    let pass = std::env::var(&a.surreal_pass_env)
        .with_context(|| format!("{} is not set", a.surreal_pass_env))?;
    let db = songbird_accounts::Db::connect(songbird_surreal::Config {
        addr: a.surreal.clone(),
        host: "localhost".into(),
        tls: None,
        user: a.surreal_user.clone(),
        pass,
        namespace: a.namespace.clone(),
        database: a.database.clone(),
        timeout: Duration::from_secs(30),
        max_message_bytes: 16 << 20,
    })
    .await
    .context("connect to SurrealDB")?;
    let registry = Arc::new(
        songbird_accounts::Registry::connect(db)
            .await
            .context("open the registry")?,
    );
    std::fs::create_dir_all(&a.out).context("create output directory")?;
    let t = Instant::now();
    let permits = Arc::new(tokio::sync::Semaphore::new(a.concurrency.max(1)));
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..a.accounts {
        let permit = Arc::clone(&permits).acquire_owned().await?;
        let registry = Arc::clone(&registry);
        tasks.spawn(async move {
            let _permit = permit;
            let account = AccountId::random()?;
            let device = DeviceId::random()?;
            let (key, seed) = DeviceKey::generate(device)?;
            let mut profile_key = [0u8; 32];
            aws_lc_rs::rand::fill(&mut profile_key).map_err(|_| anyhow::anyhow!("randomness"))?;
            let access = songbird_keys::sealed::access_key(&profile_key);
            // SurrealDB refuses concurrent writes that touch the same index with a transaction
            // conflict; each is retried (it rolled back whole).
            let mut tries = 0;
            loop {
                match registry
                    .create_account(&account, &[(device, key.public_key())])
                    .await
                {
                    Ok(()) => break,
                    Err(_) if tries < 50 => tries += 1,
                    Err(e) => return Err(e).context("create account"),
                }
                tokio::time::sleep(Duration::from_millis(5 * tries)).await;
            }
            // Closed: only a sender holding the access key may write (the check under test).
            let mut tries = 0;
            loop {
                match registry
                    .put_profile(&account, 1, &[0xAB; 256], &access, false)
                    .await
                {
                    Ok(()) => break,
                    Err(_) if tries < 50 => tries += 1,
                    Err(e) => return Err(e).context("put profile"),
                }
                tokio::time::sleep(Duration::from_millis(5 * tries)).await;
            }
            // A seeds file the bench reads back, not a log (invariant 6 covers logs).
            let hex_id = device.to_hex_unredacted();
            anyhow::Ok(format!(
                "{hex_id} {} {}\n",
                hex::encode(seed),
                hex::encode(access)
            ))
        });
    }
    let mut out = String::new();
    let mut seeded = 0_u64;
    while let Some(r) = tasks.join_next().await {
        let line = r??;
        let _ = write!(out, "{line}");
        seeded += 1;
    }
    let path = a.out.join("sealed-seeds.txt");
    std::fs::write(&path, out).context("write seeds")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    println!(
        "seeded {seeded} in {:.1} s -> {}",
        t.elapsed().as_secs_f64(),
        path.display()
    );
    Ok(())
}

fn load(path: &std::path::Path, limit: Option<usize>) -> anyhow::Result<Vec<Seeded>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if limit.is_some_and(|l| out.len() >= l) {
            break;
        }
        let mut p = line.split_whitespace();
        let (Some(id), Some(seed), Some(access), None) = (p.next(), p.next(), p.next(), p.next())
        else {
            bail!(
                "seeds line {}: expected `<device> <seed> <access key>`",
                i + 1
            );
        };
        let id = DeviceId::parse_hex(id).with_context(|| format!("seeds line {}", i + 1))?;
        let mut s = [0u8; 32];
        hex::decode_to_slice(seed, &mut s).with_context(|| format!("seeds line {}", i + 1))?;
        let mut k = [0u8; 16];
        hex::decode_to_slice(access, &mut k).with_context(|| format!("seeds line {}", i + 1))?;
        DeviceKey::from_seed(id, &s)?;
        out.push(Seeded {
            id,
            seed: s,
            access: k,
        });
    }
    Ok(out)
}

// ----- the run -------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Mode {
    /// A new connection for every request (D-0330).
    Fresh,
    /// Reused while the device keeps sending: 8 s idle, 60 s age (D-0332, today's apps).
    Burst,
    /// One connection per device for the whole run (Signal's anonymous socket).
    Kept,
}

#[derive(Debug, clap::Args)]
pub(crate) struct RunArgs {
    /// The api's address (`ip:port`).
    #[arg(long)]
    api: std::net::SocketAddr,
    /// Several `source>api` pairs instead (comma-separated, for example
    /// `127.0.0.1>127.0.0.1:9443,::1>[::1]:9443`): devices are spread over them, so the api sees
    /// several address ranges, as it would from real phones. Each range has its own budget.
    #[arg(long, value_delimiter = ',')]
    endpoints: Vec<String>,
    /// The api's TLS server name (and `Host`).
    #[arg(long, default_value = "api.bench.songbird.internal")]
    api_name: String,
    /// PEM root that issued the api's (and delivery's) certificate.
    #[arg(long)]
    tls_ca: PathBuf,
    /// `sealed-seeds.txt` from `sealed-seed`.
    #[arg(long)]
    seeds: PathBuf,
    /// Use only the first N devices.
    #[arg(long)]
    devices: Option<usize>,
    /// How connections are used.
    #[arg(long, value_enum, default_value_t = Mode::Burst)]
    mode: Mode,
    /// Messages per second across everyone (receipts and typing come on top).
    #[arg(long, default_value_t = 1000.0)]
    rate: f64,
    /// Mean seconds between one person's messages in a conversation (exponential).
    #[arg(long, default_value_t = 10.0)]
    gap_secs: f64,
    /// Seconds of typing between the typing batch and the message.
    #[arg(long, default_value_t = 2.0)]
    typing_secs: f64,
    /// Receipts the partner sends back per message (delivered, read).
    #[arg(long, default_value_t = 2)]
    receipts: u32,
    /// Seconds of traffic.
    #[arg(long, default_value_t = 60)]
    secs: u64,
    /// Load generator worker threads.
    #[arg(long, default_value_t = 6)]
    threads: usize,
    /// Delivery's `host:port`: connect every person's device as a receiver, acknowledge what
    /// arrives and time it from the send.
    #[arg(long)]
    ws: Option<String>,
    /// Delivery's server name.
    #[arg(long, default_value = "delivery.bench.songbird.internal")]
    ws_name: String,
    /// New WebSocket connections per second while ramping up.
    #[arg(long, default_value_t = 1000)]
    ws_connect_rate: u64,
    /// Drop every WebSocket at once this many seconds into the traffic (a reconnect storm).
    #[arg(long)]
    storm_at: Option<u64>,
    /// Write the results as one JSON object here.
    #[arg(long)]
    json_out: Option<PathBuf>,
}

/// One device's connection to the api.
struct Conn {
    send: SendRequest<Full<Bytes>>,
    opened: Instant,
    used: Instant,
}

/// What a request was.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Message,
    Receipt,
    Typing,
}

/// Figures shared by every task.
#[derive(Default)]
struct Tally {
    requests: AtomicU64,
    handshakes: AtomicU64,
    handshake_failures: AtomicU64,
    reused_closed: AtomicU64,
    ok: AtomicU64,
    rejected: AtomicU64,
    http_401: AtomicU64,
    http_429: AtomicU64,
    http_other: AtomicU64,
    errors: AtomicU64,
}

/// Latencies in microseconds, per kind, plus handshake times.
#[derive(Default)]
struct Lat {
    message: Vec<u32>,
    receipt: Vec<u32>,
    typing: Vec<u32>,
    handshake: Vec<u32>,
}

struct Shared {
    mode: Mode,
    /// `(source address, api address)`; device `i` uses entry `i % len`.
    endpoints: Vec<(Option<std::net::IpAddr>, std::net::SocketAddr)>,
    /// Why connections failed, counted.
    failures: std::sync::Mutex<std::collections::BTreeMap<String, u64>>,
    name: rustls_pki_types::ServerName<'static>,
    host: String,
    tls: tokio_rustls::TlsConnector,
    devices: Vec<Seeded>,
    conns: Vec<Mutex<Option<Conn>>>,
    tally: Tally,
    lat: std::sync::Mutex<Lat>,
    epoch: Instant,
}

fn us(d: Duration) -> u32 {
    u32::try_from(d.as_micros()).unwrap_or(u32::MAX)
}

fn ns_since(epoch: Instant) -> u64 {
    u64::try_from(epoch.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

impl Shared {
    fn record(&self, kind: Kind, d: Duration) {
        let mut l = self
            .lat
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match kind {
            Kind::Message => l.message.push(us(d)),
            Kind::Receipt => l.receipt.push(us(d)),
            Kind::Typing => l.typing.push(us(d)),
        }
    }

    /// TCP (no `TIME_WAIT` left behind: one machine plays every phone) and TLS 1.3 without
    /// resumption, then HTTP/1.1.
    async fn open(&self, from: usize) -> anyhow::Result<Conn> {
        let t = Instant::now();
        let Some(&(source, addr)) = self.endpoints.get(from % self.endpoints.len().max(1)) else {
            bail!("no endpoint");
        };
        let socket = if addr.is_ipv4() {
            tokio::net::TcpSocket::new_v4()?
        } else {
            tokio::net::TcpSocket::new_v6()?
        };
        // Zero linger closes with a reset at once and never blocks; it keeps one machine's
        // ports from filling with TIME_WAIT while it plays thousands of phones.
        #[allow(deprecated, reason = "zero linger never blocks the thread")]
        socket.set_linger(Some(Duration::ZERO))?;
        if let Some(ip) = source {
            socket
                .bind(std::net::SocketAddr::new(ip, 0))
                .context("bind")?;
        }
        let tcp = socket.connect(addr).await.context("connect")?;
        tcp.set_nodelay(true)?;
        let tls = self
            .tls
            .connect(self.name.clone(), tcp)
            .await
            .context("tls")?;
        let (send, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls)).await?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        self.tally.handshakes.fetch_add(1, Ordering::Relaxed);
        self.lat
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .handshake
            .push(us(t.elapsed()));
        let now = Instant::now();
        Ok(Conn {
            send,
            opened: now,
            used: now,
        })
    }

    /// Whether `c` may carry the next request in this mode.
    fn reusable(&self, c: &Conn) -> bool {
        if c.send.is_closed() {
            return false;
        }
        match self.mode {
            Mode::Fresh => false,
            Mode::Burst => c.used.elapsed() < BURST_IDLE && c.opened.elapsed() < BURST_MAX_AGE,
            Mode::Kept => true,
        }
    }

    /// One request from `from`'s device, on its connection as the mode says. A kept connection
    /// the server had closed is replaced once, as the apps do.
    async fn request(
        self: &Arc<Self>,
        from: usize,
        kind: Kind,
        path: &'static str,
        access: [u8; 16],
        body: Bytes,
    ) {
        let Some(slot) = self.conns.get(from) else {
            return;
        };
        let mut slot = slot.lock().await;
        let t = Instant::now();
        let mut fresh_tried = false;
        loop {
            let reuse = slot.as_ref().is_some_and(|c| self.reusable(c));
            if !reuse {
                *slot = None;
                match self.open(from).await {
                    Ok(c) => *slot = Some(c),
                    Err(e) => {
                        let why: String = format!("{e:#}").chars().take(80).collect();
                        *self
                            .failures
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .entry(why)
                            .or_default() += 1;
                        self.tally
                            .handshake_failures
                            .fetch_add(1, Ordering::Relaxed);
                        self.tally.errors.fetch_add(1, Ordering::Relaxed);
                        return;
                    }
                }
                fresh_tried = true;
            }
            let Some(c) = slot.as_mut() else { return };
            let req = hyper::Request::builder()
                .method("PUT")
                .uri(path)
                .header("host", &self.host)
                .header("unidentified-access-key", hex::encode(access))
                .header("content-type", "application/octet-stream")
                .body(Full::new(body.clone()));
            let Ok(req) = req else { return };
            if c.send.ready().await.is_err() {
                if fresh_tried {
                    self.tally.errors.fetch_add(1, Ordering::Relaxed);
                    *slot = None;
                    return;
                }
                self.tally.reused_closed.fetch_add(1, Ordering::Relaxed);
                *slot = None;
                continue;
            }
            match c.send.send_request(req).await {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let body = resp
                        .into_body()
                        .collect()
                        .await
                        .map(http_body_util::Collected::to_bytes);
                    c.used = Instant::now();
                    self.tally.requests.fetch_add(1, Ordering::Relaxed);
                    self.record(kind, t.elapsed());
                    self.outcome(status, body.ok());
                    match self.mode {
                        Mode::Fresh => *slot = None,
                        // The apps close a burst's connection once it has sat unused for
                        // BURST_IDLE, so the server never holds it longer than that.
                        Mode::Burst => self.close_when_idle(from),
                        Mode::Kept => {}
                    }
                    return;
                }
                Err(_) if !fresh_tried => {
                    self.tally.reused_closed.fetch_add(1, Ordering::Relaxed);
                    *slot = None;
                }
                Err(_) => {
                    self.tally.errors.fetch_add(1, Ordering::Relaxed);
                    *slot = None;
                    return;
                }
            }
        }
    }

    /// Drops `from`'s connection once it has gone unused for [`BURST_IDLE`].
    fn close_when_idle(self: &Arc<Self>, from: usize) {
        let s = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(BURST_IDLE).await;
            if let Some(slot) = s.conns.get(from) {
                let mut slot = slot.lock().await;
                if slot
                    .as_ref()
                    .is_some_and(|c| c.used.elapsed() >= BURST_IDLE)
                {
                    *slot = None;
                }
            }
        });
    }

    fn outcome(&self, status: u16, body: Option<Bytes>) {
        let t = &self.tally;
        match status {
            204 => {
                t.ok.fetch_add(1, Ordering::Relaxed);
            }
            200 => {
                let accepted = body
                    .and_then(|b| ServerFrame::decode(&b, &Limits::DEFAULT).ok())
                    .is_some_and(|f| {
                        matches!(
                            f,
                            ServerFrame::SendResult {
                                status: SendStatus::Accepted,
                                ..
                            }
                        )
                    });
                if accepted {
                    t.ok.fetch_add(1, Ordering::Relaxed);
                } else {
                    t.rejected.fetch_add(1, Ordering::Relaxed);
                }
            }
            401 => {
                t.http_401.fetch_add(1, Ordering::Relaxed);
            }
            429 => {
                t.http_429.fetch_add(1, Ordering::Relaxed);
            }
            _ => {
                t.http_other.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

fn random16() -> [u8; 16] {
    let mut k = [0u8; 16];
    let _ = aws_lc_rs::rand::fill(&mut k);
    k
}

/// An envelope: the send time (ns since the run's epoch) first, so a receiver can time it,
/// then padding that does not compress, like ciphertext.
fn envelope(epoch: Instant, size: usize) -> Bytes {
    let mut b = BytesMut::with_capacity(size);
    b.put_u64(ns_since(epoch));
    let mut x = getrandom::u64().unwrap_or(0x9e37_79b9) | 1;
    while b.len() < size {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let take = (size - b.len()).min(8);
        b.put_slice(x.to_le_bytes().get(..take).unwrap_or_default());
    }
    b.freeze()
}

fn sealed_send(to: DeviceId, envelope: Bytes, receipt: bool) -> Bytes {
    let mut commitment = [0u8; 32];
    let _ = aws_lc_rs::rand::fill(&mut commitment);
    ClientFrame::Send(SendFrame {
        req_id: 0,
        idempotency_key: random16(),
        hints: SendHints {
            // Visible messages are franked; receipts are silent and carry no commitment.
            commitment: (!receipt).then_some(commitment),
            silent: receipt,
            ..SendHints::default()
        },
        payload: SendPayload::PerDevice(vec![Recipient {
            device: to,
            envelope,
        }]),
    })
    .to_bytes()
}

/// Exponential wait with mean `mean` seconds.
fn exp_wait(mean: f64) -> Duration {
    let u = crate::as_f64(getrandom::u64().unwrap_or(1) >> 11) / crate::as_f64(1 << 53);
    Duration::from_secs_f64(-mean * (1.0 - u).max(1e-12).ln())
}

/// One person: writes to `partner` until `until`.
async fn person(s: Arc<Shared>, me: usize, partner: usize, a: Arc<RunParams>, until: Instant) {
    // Conversations do not all start at the same moment.
    tokio::time::sleep(exp_wait(a.gap_secs)).await;
    while Instant::now() < until {
        let (Some(mine), Some(theirs)) = (s.devices.get(me), s.devices.get(partner)) else {
            return;
        };
        let to = theirs.id;
        // Typing first, on the same connection as the message that follows (D-0332).
        if a.typing_secs > 0.0 {
            let batch = SealedBatch {
                group: None,
                events: vec![(to, envelope(s.epoch, TYPING_BYTES).to_vec())],
            };
            if let Ok(b) = batch.encode() {
                s.request(
                    me,
                    Kind::Typing,
                    "/v1/ephemeral/sealed",
                    theirs.access,
                    b.into(),
                )
                .await;
            }
            tokio::time::sleep(Duration::from_secs_f64(a.typing_secs)).await;
        }
        let body = sealed_send(to, envelope(s.epoch, MESSAGE_BYTES), false);
        s.request(
            me,
            Kind::Message,
            "/v1/messages/sealed",
            theirs.access,
            body,
        )
        .await;
        // The partner's receipts, from the partner's device: delivered at once, read a second on.
        let back = mine.id;
        let my_access = mine.access;
        for i in 0..a.receipts {
            let s2 = Arc::clone(&s);
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(20 + u64::from(i) * 1000)).await;
                let body = sealed_send(back, envelope(s2.epoch, RECEIPT_BYTES), true);
                s2.request(
                    partner,
                    Kind::Receipt,
                    "/v1/messages/sealed",
                    my_access,
                    body,
                )
                .await;
            });
        }
        tokio::time::sleep(exp_wait(a.gap_secs)).await;
    }
}

struct RunParams {
    gap_secs: f64,
    typing_secs: f64,
    receipts: u32,
}

fn tls_roots(ca: &std::path::Path) -> anyhow::Result<rustls::RootCertStore> {
    use rustls_pki_types::pem::PemObject as _;
    let mut roots = rustls::RootCertStore::empty();
    for c in rustls_pki_types::CertificateDer::pem_file_iter(ca).context("reading --tls-ca")? {
        roots.add(c.context("reading --tls-ca")?)?;
    }
    Ok(roots)
}

pub(crate) fn run_main(a: &RunArgs) -> anyhow::Result<bool> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(a.threads.max(1))
        .enable_all()
        .build()?;
    rt.block_on(run(a))
}

#[allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "one scenario, read top to bottom; short names for its figures"
)]
async fn run(a: &RunArgs) -> anyhow::Result<bool> {
    let devices = load(&a.seeds, a.devices)?;
    let conversations = (a.rate * a.gap_secs / 2.0).round();
    ensure!(conversations >= 1.0, "--rate × --gap-secs is below 2");
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::as_conversions,
        reason = "a positive count, checked against the devices below"
    )]
    let pairs = conversations as usize;
    ensure!(
        pairs * 2 <= devices.len(),
        "{pairs} conversations need {} devices; the seeds have {}",
        pairs * 2,
        devices.len()
    );
    let people = pairs * 2;
    let roots = Arc::new(tls_roots(&a.tls_ca)?);
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut cfg = rustls::ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(Arc::clone(&roots))
        .with_no_client_auth();
    // As the apps' unlinked connections: nothing ties one connection to another (D-0330).
    cfg.resumption = rustls::client::Resumption::disabled();
    let name = rustls_pki_types::ServerName::try_from(a.api_name.clone()).context("--api-name")?;
    let devices: Vec<Seeded> = devices.into_iter().take(people).collect();
    let mut endpoints = Vec::new();
    for e in &a.endpoints {
        let (src, dst) = e
            .split_once('>')
            .context("--endpoints: expected source>api")?;
        endpoints.push((
            Some(src.parse().context("--endpoints source")?),
            dst.parse().context("--endpoints api")?,
        ));
    }
    if endpoints.is_empty() {
        endpoints.push((None, a.api));
    }

    // Receivers on delivery, when asked: every person's device, connected before traffic starts.
    let epoch = Instant::now();
    let mut clients: Vec<Arc<Client>> = Vec::new();
    let mut receivers = Vec::new();
    let reconnected = Arc::new(AtomicU64::new(0));
    let storm_at_ns = Arc::new(AtomicU64::new(0));
    let storm_done_ns = Arc::new(AtomicU64::new(0));
    let ws_lat: Arc<std::sync::Mutex<Vec<u32>>> = Arc::default();
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    let tally_delivered = Arc::new(AtomicU64::new(0));
    let mut ws_connect_secs = None;
    if let Some(ws) = &a.ws {
        let mut ws_cfg = rustls::ClientConfig::builder_with_provider(Arc::clone(&provider))
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_root_certificates(Arc::clone(&roots))
            .with_no_client_auth();
        ws_cfg.resumption = rustls::client::Resumption::in_memory_sessions(4);
        let ws_cfg = Arc::new(ws_cfg);
        let t = Instant::now();
        let gap = Duration::from_secs_f64(1.0 / crate::as_f64(a.ws_connect_rate.max(1)));
        let mut pending = Vec::with_capacity(people);
        for d in &devices {
            let mut c = ClientConfig::new(ws.clone(), a.ws_name.clone());
            c.tls = Some(Arc::clone(&ws_cfg));
            c.backoff.initial = Duration::from_millis(100);
            c.backoff.max = Duration::from_secs(5);
            c.event_capacity = 4096;
            let key = DeviceKey::from_seed(d.id, &d.seed)?;
            let (client, ev) = Client::start(c, key, ResumeState::default());
            pending.push((client, ev));
            tokio::time::sleep(gap).await;
        }
        let deadline = Instant::now() + Duration::from_mins(3);
        let mut started = Vec::with_capacity(people);
        for (mut c, ev) in pending {
            let left = deadline.saturating_duration_since(Instant::now());
            match tokio::time::timeout(left, c.wait_for(State::Connected)).await {
                Ok(State::Connected) => started.push((Arc::new(c), ev)),
                _ => bail!("not every receiver connected to delivery within 180 s"),
            }
        }
        ws_connect_secs = Some(t.elapsed().as_secs_f64());
        let online = u64::try_from(started.len()).unwrap_or(u64::MAX);
        for (c, mut ev) in started {
            clients.push(Arc::clone(&c));
            let (lat, delivered, mut stop) = (
                Arc::clone(&ws_lat),
                Arc::clone(&tally_delivered),
                stop_rx.clone(),
            );
            let (reconnected, storm_at, storm_done) = (
                Arc::clone(&reconnected),
                Arc::clone(&storm_at_ns),
                Arc::clone(&storm_done_ns),
            );
            receivers.push(tokio::spawn(async move {
                let mut mine = Vec::new();
                loop {
                    tokio::select! {
                        _ = async { stop.wait_for(|s| *s).await.is_ok() } => break,
                        e = ev.recv() => match e {
                            Some(Event::Deliver { seq, envelope }) => {
                                if let Some(sent) = envelope.get(..8)
                                    .and_then(|b| <[u8; 8]>::try_from(b).ok())
                                    .map(u64::from_be_bytes)
                                {
                                    let now = ns_since(epoch);
                                    if sent <= now {
                                        mine.push(u32::try_from((now - sent) / 1_000).unwrap_or(u32::MAX));
                                    }
                                }
                                delivered.fetch_add(1, Ordering::Relaxed);
                                let _ = c.ack(seq).await;
                            }
                            Some(Event::Connected { .. }) => {
                                if storm_at.load(Ordering::Acquire) != 0
                                    && reconnected.fetch_add(1, Ordering::AcqRel) + 1 == online
                                {
                                    storm_done.store(ns_since(epoch), Ordering::Release);
                                }
                            }
                            Some(_) => {}
                            None => break,
                        }
                    }
                }
                lat.lock().unwrap_or_else(std::sync::PoisonError::into_inner).extend(mine);
            }));
        }
    }

    let s = Arc::new(Shared {
        mode: a.mode,
        endpoints,
        failures: std::sync::Mutex::default(),
        name,
        host: a.api_name.clone(),
        tls: tokio_rustls::TlsConnector::from(Arc::new(cfg)),
        conns: (0..devices.len()).map(|_| Mutex::new(None)).collect(),
        devices,
        tally: Tally::default(),
        lat: std::sync::Mutex::default(),
        epoch,
    });
    let params = Arc::new(RunParams {
        gap_secs: a.gap_secs,
        typing_secs: a.typing_secs,
        receipts: a.receipts,
    });
    println!(
        "sealed: {people} people in {pairs} conversations, mode {:?}, {} msg/s target, gap {} s{}",
        a.mode,
        a.rate,
        a.gap_secs,
        ws_connect_secs.map_or(String::new(), |t| format!(
            ", receivers connected in {t:.1} s"
        ))
    );
    let start = Instant::now();
    let until = start + Duration::from_secs(a.secs);
    let mut tasks = tokio::task::JoinSet::new();
    for p in 0..pairs {
        let (x, y) = (2 * p, 2 * p + 1);
        tasks.spawn(person(Arc::clone(&s), x, y, Arc::clone(&params), until));
        tasks.spawn(person(Arc::clone(&s), y, x, Arc::clone(&params), until));
    }
    // A progress line every 10 s; the storm when asked.
    let mut tick = tokio::time::interval(Duration::from_secs(10));
    tick.tick().await;
    let storm_at = a.storm_at.map(|x| start + Duration::from_secs(x));
    let mut stormed = false;
    let mut prev = 0;
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let r = s.tally.requests.load(Ordering::Relaxed);
                println!(
                    "  t={:>3.0}s  {:>7.0} req/s  handshakes {}  errors {}",
                    start.elapsed().as_secs_f64(),
                    crate::as_f64(r - prev) / 10.0,
                    s.tally.handshakes.load(Ordering::Relaxed),
                    s.tally.errors.load(Ordering::Relaxed),
                );
                prev = r;
            }
            () = async {
                match storm_at {
                    Some(at) if !stormed => tokio::time::sleep_until(at.into()).await,
                    _ => std::future::pending().await,
                }
            } => {
                stormed = true;
                storm_at_ns.store(ns_since(epoch).max(1), Ordering::Release);
                for c in &clients {
                    let _ = c.abort_connection().await;
                }
                println!("  storm: every WebSocket dropped");
            }
            () = tokio::time::sleep_until(until.into()) => break,
        }
    }
    // Let the last messages' receipts go (they follow by up to a second) and in-flight finish.
    tasks.abort_all();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let elapsed = start.elapsed().as_secs_f64();
    let _ = stop_tx.send(true);
    for r in receivers {
        let _ = r.await;
    }

    let t = &s.tally;
    let get = |x: &AtomicU64| x.load(Ordering::Relaxed);
    let requests = get(&t.requests);
    let lat = std::mem::take(
        &mut *s
            .lat
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    let ws_lat = std::mem::take(
        &mut *ws_lat
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    let q = |v: &[u32]| {
        let mut v = v.to_vec();
        let x = stats::summarize(&mut v);
        serde_json::json!({"n": x.count, "p50": x.p50, "p99": x.p99, "p999": x.p999, "max": x.max})
    };
    let storm_secs = {
        let (at, done) = (get(&storm_at_ns), get(&storm_done_ns));
        (at != 0 && done != 0).then(|| crate::as_f64(done - at) / 1e9)
    };
    let failures = get(&t.errors) + get(&t.http_other) + get(&t.rejected) + get(&t.http_401);
    let summary = serde_json::json!({
        "mode": format!("{:?}", a.mode).to_lowercase(),
        "people": people,
        "rate_target": a.rate,
        "gap_secs": a.gap_secs,
        "secs": elapsed,
        "requests": requests,
        "requests_per_sec": crate::as_f64(requests) / elapsed,
        "messages": lat.message.len(),
        "receipts": lat.receipt.len(),
        "typing": lat.typing.len(),
        "handshakes": get(&t.handshakes),
        "handshakes_per_request": crate::as_f64(get(&t.handshakes)) / crate::as_f64(requests.max(1)),
        "handshakes_per_sec": crate::as_f64(get(&t.handshakes)) / elapsed,
        "reused_closed": get(&t.reused_closed),
        "ok": get(&t.ok),
        "rejected": get(&t.rejected),
        "http_401": get(&t.http_401),
        "http_429": get(&t.http_429),
        "http_other": get(&t.http_other),
        "errors": get(&t.errors),
        "handshake_failures": get(&t.handshake_failures),
        "failures": &*s.failures.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
        "latency_us": {
            "message": q(&lat.message),
            "receipt": q(&lat.receipt),
            "typing": q(&lat.typing),
            "handshake": q(&lat.handshake),
        },
        "ws": a.ws.as_ref().map(|_| serde_json::json!({
            "delivered": get(&tally_delivered),
            "send_to_deliver_us": q(&ws_lat),
            "storm_recovery_secs": storm_secs,
        })),
    });
    println!("{}", serde_json::to_string_pretty(&summary)?);
    if let Some(p) = &a.json_out {
        std::fs::write(p, serde_json::to_vec_pretty(&summary)?)?;
    }
    Ok(failures == 0)
}
