//! `FoundationDB` mailbox. The database supplies indexing, replication,
//! failover, compaction and recovery. What is left is one transaction per batch of sends
//! ([`writer`]), one per batch of ACKs, and range reads.
//!
//! - **`seq`s** come from a counter read and written in the storing transaction: two nodes that
//!   store for one device conflict, and one of them tries again (invariant 2).
//! - **Durability**: a commit returns once the transaction logs of the configured redundancy have
//!   it on disk (invariant 1).
//! - **No node owns anything**: any node serves any device, so there is nothing to hand over when
//!   one dies.
//!
//! - **Nobody but the device opens a stored message** ([`lock`]): the server keeps no key that
//!   could, so nothing has to be destroyed when it is acknowledged.
//!
//! What still tells something in `FoundationDB`'s files until it reuses the page, to someone who also
//! has the master key and a device's ID: how many envelopes that device got, when, and how large.
#![forbid(unsafe_code)]

mod layout;
pub use songbird_mailbox_lock::{lock, xwing};
mod secrets;
pub mod timing;
mod writer;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::{IDEMPOTENCY_RETENTION, Mailbox, MailboxError, StoreOutcome, StoreRequest, Stored};
use bytes::Bytes;
use foundationdb::api::FdbApiBuilder;
use foundationdb::options::{StreamingMode, TransactionOption};
use foundationdb::{Database, FdbError, KeySelector, RangeOption, Transaction};
use futures_channel::oneshot;
use futures_util::TryStreamExt as _;
use futures_util::future::try_join_all;
use songbird_types::DeviceId;

use self::layout::{Body, BodyId, Counter, Entry, Layout, NEVER, Tag, number};
#[cfg(feature = "fdb-trial")]
use self::lock::ChainId;
use self::secrets::Secrets;

/// Width of a `T` bucket: a device is noted once per bucket it was written to in.
const BUCKET_MS: u64 = 3_600_000;
/// `FoundationDB` refuses larger values; the wire limit is 64 KiB per envelope.
const MAX_ENVELOPE: usize = 90_000;
/// Rows one transaction of the sweep handles, well inside `FoundationDB`'s five seconds.
const SWEEP_ROWS: usize = 1_000;
/// ACKs applied by one transaction.
const ACK_BATCH: usize = 1_000;

/// Settings.
#[derive(Clone)]
pub struct FdbConfig {
    /// `FoundationDB`'s cluster file.
    pub cluster_file: String,
    /// Dedicated cluster CA, client certificate and key file paths.
    pub tls: Option<FdbTls>,
    /// Prefix of every key (one per mailbox).
    pub prefix: Vec<u8>,
    /// Keys derive from it: the same on every node.
    pub master_key: [u8; 32],
    /// Writers: each has one transaction in flight.
    pub writers: usize,
    /// Most sends per transaction.
    pub max_batch: usize,
    /// Soft limit of pending entries per device.
    pub max_per_device: u64,
    /// ACKs are applied this often.
    pub ack_interval: Duration,
    /// Longest a call may take.
    pub timeout: Duration,
    /// Successful new-mail commits only. The observer runs on the writer and must not block.
    pub observe_commit: Option<Arc<dyn Fn(Duration) + Send + Sync>>,
}

/// Client identity issued by a CA dedicated to the mailbox cluster.
#[derive(Clone, Debug)]
pub struct FdbTls {
    /// CA file.
    pub ca: String,
    /// Certificate file.
    pub cert: String,
    /// Private key file.
    pub key: String,
}

impl std::fmt::Debug for FdbConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FdbConfig").finish_non_exhaustive()
    }
}

impl FdbConfig {
    /// Defaults for everything but where the cluster is, the prefix and the key.
    #[must_use]
    pub fn new(cluster_file: String, prefix: Vec<u8>, master_key: [u8; 32]) -> Self {
        Self {
            cluster_file,
            tls: None,
            prefix,
            master_key,
            writers: 32,
            max_batch: 256,
            max_per_device: 10_000,
            ack_interval: Duration::from_millis(50),
            timeout: Duration::from_secs(5),
            observe_commit: None,
        }
    }
}

/// Counters.
#[derive(Debug, Default)]
pub struct Stats {
    /// Transactions that stored something.
    pub commits: AtomicU64,
    /// Transactions tried again (conflicts, a changing cluster).
    pub retries: AtomicU64,
    /// Number of writers that committed at least one multi-device batch.
    pub fanout_writers: AtomicU64,
}

/// Why a device's key was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    /// Not an honest X-Wing key.
    #[error("not a valid key")]
    Invalid,
    /// Messages locked for the key before are still waiting.
    #[error("messages for the previous key are waiting")]
    Waiting,
    /// Try again.
    #[error("mailbox unavailable")]
    Unavailable,
}

/// Why it could not start.
#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    /// Compio could not create the mailbox worker.
    #[error("mailbox runtime: {0}")]
    Runtime(#[from] std::io::Error),
    /// `FoundationDB`'s client refused.
    #[error("foundationdb: {0}")]
    Fdb(#[from] FdbError),
    /// Keys could not be derived.
    #[error("keys could not be derived")]
    Keys,
}

struct Inner {
    db: Database,
    layout: Layout,
    secrets: Secrets,
    cfg: FdbConfig,
    stats: Arc<Stats>,
}

/// The mailbox.
pub struct FdbMailbox {
    inner: Arc<Inner>,
    writers: Vec<flume::Sender<writer::Job>>,
    fanout: writer::Fanout,
    acks: flume::Sender<(Tag, u64)>,
}

impl std::fmt::Debug for FdbMailbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FdbMailbox").finish_non_exhaustive()
    }
}

fn unavailable<E>(_: E) -> MailboxError {
    MailboxError::Unavailable
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, millis)
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

fn range<'a>(from: &'a [u8], to: &'a [u8]) -> RangeOption<'a> {
    RangeOption {
        begin: KeySelector::first_greater_or_equal(from),
        end: KeySelector::first_greater_or_equal(to),
        mode: StreamingMode::WantAll,
        ..RangeOption::default()
    }
}

/// Runs `work` on a transaction until it commits. Only for work that may be applied twice: a
/// commit whose outcome is unknown is tried again. (A macro because a function taking an async
/// closure over a borrowed transaction cannot promise a `Send` future.)
macro_rules! transact {
    ($inner:expr, |$trx:ident| $work:block) => {{
        let mut open = $inner.begin().map_err(unavailable)?;
        loop {
            let worked: Result<_, FdbError> = async {
                let $trx = &open;
                $work
            }
            .await;
            open = match worked {
                Ok(out) => match open.commit().await {
                    Ok(_) => break Ok(out),
                    Err(e) => e.on_error().await.map_err(unavailable)?,
                },
                Err(e) => open.on_error(e).await.map_err(unavailable)?,
            };
        }
    }};
}

pub mod owners;

impl FdbMailbox {
    /// Benchmark compatibility entry point. All writers run on Compio.
    ///
    /// # Errors
    /// [`ConnectError`]: the client library or the cluster file is unusable. A cluster that is
    /// down is not an error here; calls answer [`MailboxError::Unavailable`].
    #[cfg(feature = "fdb-trial")]
    pub fn connect(cfg: FdbConfig) -> Result<Self, ConnectError> {
        Self::connect_compio(cfg)
    }

    /// Compio owns group commits and ACK application. `FoundationDB`'s native
    /// network thread completes the database futures on the calling executor.
    ///
    /// # Errors
    /// Returns initialization errors instead of falling back to a different executor.
    pub fn connect_compio(cfg: FdbConfig) -> Result<Self, ConnectError> {
        Self::open(cfg)
    }

    fn open(mut cfg: FdbConfig) -> Result<Self, ConnectError> {
        // Once per process; FoundationDB's own thread runs until the process exits.
        use foundationdb::options::NetworkOption;
        use zeroize::Zeroize as _;
        let mut network = FdbApiBuilder::default().build()?;
        if let Some(tls) = &cfg.tls {
            let file = std::fs::read_to_string(&cfg.cluster_file)?;
            let mut records = file
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.starts_with('#'));
            if !records
                .next()
                .and_then(|line| line.split_once('@'))
                .is_some_and(|(_, hosts)| hosts.split(',').all(|addr| addr.ends_with(":tls")))
                || records.next().is_some()
            {
                return Err(
                    std::io::Error::other("expected only TLS FoundationDB coordinators").into(),
                );
            }
            network = network
                .set_option(NetworkOption::TLSCaPath(tls.ca.clone()))?
                .set_option(NetworkOption::TLSCertPath(tls.cert.clone()))?
                .set_option(NetworkOption::TLSKeyPath(tls.key.clone()))?
                .set_option(NetworkOption::TLSVerifyPeers(b"Check.Valid=1".to_vec()))?;
        }
        network.boot()?;
        let secrets = Secrets::new(&cfg.master_key).map_err(|_| ConnectError::Keys)?;
        cfg.master_key.zeroize();
        let inner = Arc::new(Inner {
            db: Database::from_path(&cfg.cluster_file)?,
            layout: Layout::new(&cfg.prefix),
            secrets,
            stats: Arc::default(),
            cfg,
        });
        let (writers, inputs): (Vec<_>, Vec<_>) = (0..inner.cfg.writers.max(1))
            .map(|_| flume::bounded(writer::QUEUE))
            .unzip();
        // Bound memory when the database stops making progress.
        let (acks, rx) = flume::bounded(65_536);
        {
            let state = inner.clone();
            let (started, ready) = std::sync::mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("compio-fdb".into())
                .spawn(move || {
                    let rt = match compio::runtime::Runtime::new() {
                        Ok(rt) => rt,
                        Err(e) => {
                            let _ = started.send(Err(e));
                            return;
                        }
                    };
                    if started.send(Ok(())).is_err() {
                        return;
                    }
                    rt.block_on(async move {
                        let jobs: Vec<_> = inputs
                            .into_iter()
                            .map(|input| compio::runtime::spawn(writer::run(state.clone(), input)))
                            .collect();
                        apply_acks(state, rx, compio::time::sleep).await;
                        for job in jobs {
                            let _ = job.await;
                        }
                    });
                })?;
            ready
                .recv()
                .map_err(|_| std::io::Error::other("mailbox worker stopped"))??;
        }
        Ok(Self {
            inner,
            writers,
            fanout: writer::Fanout::default(),
            acks,
        })
    }

    /// Takes a device's public key; every message stored from now on is locked for it. Answers
    /// the last `seq` before it: once that is acknowledged, the device deletes the key before.
    /// Giving the same key again changes nothing.
    ///
    /// # Errors
    /// [`KeyError::Waiting`]: the change before this one is not finished, so a device never needs
    /// more than two keys. Nothing has changed.
    #[cfg(feature = "fdb-trial")]
    pub async fn set_key(&self, device: &DeviceId, public: &[u8]) -> Result<u64, KeyError> {
        if !songbird_keys::kem::xwing_public_key_ok(public) {
            return Err(KeyError::Invalid);
        }
        self.inner
            .set_key(&self.inner.secrets.device(device.as_bytes()), public)
            .await
            .map_err(|_| KeyError::Unavailable)?
            .ok_or(KeyError::Waiting)
    }

    /// What the device needs to open its messages: the start of every chain, by its ID.
    ///
    /// # Errors
    /// [`MailboxError::Unavailable`].
    #[cfg(feature = "fdb-trial")]
    pub async fn chains(
        &self,
        device: &DeviceId,
    ) -> Result<HashMap<ChainId, Vec<u8>>, MailboxError> {
        let device = self.inner.secrets.device(device.as_bytes());
        let (from, to) = self.inner.layout.all(b'K', &device);
        let trx = self.inner.begin().map_err(unavailable)?;
        let starts = rows(&trx, &from, &to, 0, true).await.map_err(unavailable)?;
        Ok(starts
            .into_iter()
            .filter_map(|(k, v)| Some((*k.last_chunk()?, v)))
            .collect())
    }

    /// Everything the store holds, with every layer removed that the server can remove: what
    /// someone gets who has the disks, the master key and this code (tests).
    ///
    /// # Errors
    /// [`MailboxError::Unavailable`].
    #[cfg(feature = "fdb-trial")]
    pub async fn seize(&self) -> Result<Vec<Vec<u8>>, MailboxError> {
        let mut out = Vec::new();
        for (key, value) in self.dump().await? {
            if let Some(Body::Sealed(s) | Body::Shared(_, s)) =
                Entry::decode(&value).map(|e| e.body)
            {
                out.extend(self.inner.secrets.open(&key, s));
            }
            out.extend(self.inner.secrets.open(&key, &value));
            out.push(key);
            out.push(value);
        }
        Ok(out)
    }

    /// Confirm the intended replication mode and data availability at startup.
    ///
    /// # Errors
    /// The status response is unavailable or reports a different topology.
    pub async fn require_triple(&self) -> Result<(), MailboxError> {
        let trx = self.inner.begin().map_err(unavailable)?;
        let bytes = trx
            .get(b"\xff\xff/status/json", true)
            .await
            .map_err(unavailable)?
            .ok_or(MailboxError::Unavailable)?;
        let status: serde_json::Value = serde_json::from_slice(&bytes).map_err(unavailable)?;
        let mode = status
            .pointer("/cluster/configuration/redundancy_mode")
            .and_then(serde_json::Value::as_str);
        let healthy = status
            .pointer("/cluster/data/state/healthy")
            .and_then(serde_json::Value::as_bool);
        if mode != Some("triple") || healthy != Some(true) {
            return Err(MailboxError::Unavailable);
        }
        Ok(())
    }

    /// Require a successful transaction and the same storage master on every node.
    /// Pin the returned random store identity in the independent account registry.
    ///
    /// # Errors
    /// The cluster is inaccessible, the master is incorrect or the marker is damaged.
    pub async fn identity(&self) -> Result<[u8; 16], MailboxError> {
        let inner = &self.inner;
        let key = inner.layout.key(b'V', &[]);
        let mut id = [0; 16];
        aws_lc_rs::rand::fill(&mut id).map_err(unavailable)?;
        let sealed = inner.secrets.seal(&key, &id)?;
        let marker = transact!(inner, |trx| {
            if let Some(old) = trx.get(&key, false).await? {
                return Ok(old.to_vec());
            }
            trx.set(&key, &sealed);
            Ok(sealed.clone())
        })?;
        inner
            .secrets
            .open(&key, &marker)?
            .try_into()
            .map_err(unavailable)
    }

    /// Counters.
    #[must_use]
    pub fn stats(&self) -> Arc<Stats> {
        Arc::clone(&self.inner.stats)
    }

    /// Every key and value under the prefix (tests).
    ///
    /// # Errors
    /// [`MailboxError::Unavailable`].
    #[cfg(feature = "fdb-trial")]
    pub async fn dump(&self) -> Result<Vec<(Vec<u8>, Vec<u8>)>, MailboxError> {
        let (from, to) = self.inner.layout.everything();
        let trx = self.inner.begin().map_err(unavailable)?;
        rows(&trx, &from, &to, 0, true).await.map_err(unavailable)
    }

    /// Deletes everything under the prefix (benchmarks and tests).
    ///
    /// # Errors
    /// [`MailboxError::Unavailable`].
    #[cfg(feature = "fdb-trial")]
    pub async fn wipe(&self) -> Result<(), MailboxError> {
        let (from, to) = self.inner.layout.everything();
        transact!(self.inner, |trx| {
            trx.clear_range(&from, &to);
            Ok(())
        })
    }
}

/// The rows of a range, at most `limit` (0: all).
async fn rows(
    trx: &Transaction,
    from: &[u8],
    to: &[u8],
    limit: usize,
    snapshot: bool,
) -> Result<Vec<(Vec<u8>, Vec<u8>)>, FdbError> {
    let mut opt = range(from, to);
    opt.limit = (limit > 0).then_some(limit);
    let mut batches = trx.get_ranges(opt, snapshot);
    let mut out = Vec::new();
    while let Some(batch) = batches.try_next().await? {
        out.extend(
            batch
                .iter()
                .map(|kv| (kv.key().to_vec(), kv.value().to_vec())),
        );
    }
    Ok(out)
}

impl Inner {
    async fn clear_deadlines(
        &self,
        trx: &Transaction,
        device: &Tag,
        after: u64,
        through: u64,
    ) -> Result<(), FdbError> {
        let (from, to) = self.layout.seqs(b'L', device, after, through);
        for (key, deadline) in rows(trx, &from, &to, 0, false).await? {
            if let Some(seq) = key.last_chunk::<8>() {
                trx.clear(&self.layout.key(b'D', &[&deadline, device, seq]));
            }
        }
        trx.clear_range(&from, &to);
        Ok(())
    }

    /// `None`: refused, for messages wait that need the key before.
    #[cfg(feature = "fdb-trial")]
    async fn set_key(&self, device: &Tag, public: &[u8]) -> Result<Option<u64>, MailboxError> {
        let (counter_key, public_key) = (
            self.layout.key(b'C', &[device]),
            self.layout.key(b'P', &[device]),
        );
        let id = lock::key_id(public);
        transact!(self, |trx| {
            let counter = trx.get(&counter_key, false).await?;
            let mut counter = counter
                .and_then(|v| Counter::decode(&v))
                .unwrap_or_default();
            if counter.key == id {
                return Ok(Some(counter.key_since));
            }
            let (from, to) = self.layout.seqs(b'M', device, 0, counter.key_since);
            if !rows(trx, &from, &to, 1, false).await?.is_empty() {
                return Ok(None);
            }
            // No message needs the chains of the key before the current one any more.
            let old = trx.get(&public_key, false).await?;
            if let Some((_, before)) = old.as_ref().and_then(|v| v.split_at_checked(xwing::PUBLIC))
                && !before.is_empty()
            {
                let from = self.layout.key(b'K', &[device, before]);
                let to = self.layout.key(b'K', &[device, before, &[0xFF; 17]]);
                trx.clear_range(&from, &to);
            }
            let before: &[u8] = if old.is_some() { &counter.key } else { &[] };
            trx.set(&public_key, &[public, before].concat());
            counter.key = id;
            counter.key_since = counter.last;
            trx.set(&counter_key, &counter.encode());
            Ok(Some(counter.key_since))
        })
    }

    fn begin(&self) -> Result<Transaction, FdbError> {
        let trx = self.db.create_trx()?;
        let ms = i64::try_from(self.cfg.timeout.as_millis()).unwrap_or(i64::MAX);
        trx.set_option(TransactionOption::Timeout(ms))?;
        Ok(trx)
    }

    /// Lets go of shared bodies; one nobody refers to any more is deleted.
    async fn release(&self, trx: &Transaction, bodies: &[BodyId]) -> Result<(), FdbError> {
        let mut count: HashMap<BodyId, u64> = HashMap::new();
        for b in bodies {
            *count.entry(*b).or_default() += 1;
        }
        let read = count.iter().map(|(id, n)| async move {
            let key = self.layout.key(b'R', &[id]);
            let refs = trx.get(&key, false).await?;
            let left = refs
                .and_then(|v| number(&v))
                .unwrap_or(0)
                .saturating_sub(*n);
            if left == 0 {
                trx.clear(&key);
                trx.clear(&self.layout.key(b'B', &[id]));
            } else {
                trx.set(&key, &left.to_le_bytes());
            }
            Ok(())
        });
        try_join_all(read).await.map(|_: Vec<()>| ())
    }

    /// The shared bodies `device`'s entries up to `up_to` refer to.
    async fn bodies(
        &self,
        trx: &Transaction,
        device: &Tag,
        up_to: u64,
    ) -> Result<Vec<BodyId>, FdbError> {
        let (from, to) = self.layout.seqs(b'S', device, 0, up_to);
        let refs = rows(trx, &from, &to, 0, false).await?;
        Ok(refs
            .iter()
            .filter_map(|(_, id)| id.as_slice().try_into().ok())
            .collect())
    }

    async fn ack(&self, acks: &[(Tag, u64)]) -> Result<(), MailboxError> {
        transact!(self, |trx| {
            let each = acks.iter().map(|(device, up_to)| async move {
                // An entry that may be acknowledged was committed before this transaction began,
                // so a snapshot of the counter knows it.
                // Conflict with concurrent deletion, without serializing ACKs with sends.
                if trx
                    .get(&self.layout.key(b'P', &[device]), false)
                    .await?
                    .is_none()
                {
                    return Ok(Vec::new());
                }
                let counter = trx.get(&self.layout.key(b'C', &[device]), true).await?;
                let Some(counter) = counter.and_then(|v| Counter::decode(&v)) else {
                    // Forgotten since.
                    return Ok(Vec::new());
                };
                // Never past what was stored, or the device's limit would no longer count.
                let up_to = counter.last.min(*up_to);
                self.clear_deadlines(trx, device, 0, up_to).await?;
                let bodies = if counter.last_shared == 0 {
                    Vec::new()
                } else {
                    self.bodies(trx, device, up_to).await?
                };
                for kind in *b"MSN" {
                    let (from, to) = self.layout.seqs(kind, device, 0, up_to);
                    trx.clear_range(&from, &to);
                }
                // Blind: an older ACK applied late lowers it, which only costs an exact count.
                trx.set(&self.layout.key(b'F', &[device]), &up_to.to_le_bytes());
                Ok::<_, FdbError>(bodies)
            });
            let bodies = try_join_all(each).await?.concat();
            self.release(trx, &bodies).await
        })
    }

    /// Deletes `entries` (device, seq) that are still there; answers how many.
    async fn delete(&self, entries: &[(Tag, u64)]) -> Result<u64, MailboxError> {
        transact!(self, |trx| {
            let each = entries.iter().map(|(device, seq)| async move {
                let place = self.layout.key(b'M', &[device, &seq.to_be_bytes()]);
                let Some(value) = trx.get(&place, false).await? else {
                    return Ok(None);
                };
                trx.clear(&place);
                trx.clear(&self.layout.key(b'N', &[device, &seq.to_be_bytes()]));
                self.clear_deadlines(trx, device, seq.saturating_sub(1), *seq)
                    .await?;
                let body = match Entry::decode(&value).map(|e| e.body) {
                    Some(Body::Shared(id, _)) => {
                        trx.clear(&self.layout.key(b'S', &[device, &seq.to_be_bytes()]));
                        Some(id)
                    }
                    _ => None,
                };
                Ok::<_, FdbError>(Some(body))
            });
            let deleted: Vec<_> = try_join_all(each).await?.into_iter().flatten().collect();
            let bodies: Vec<_> = deleted.iter().flatten().copied().collect();
            self.release(trx, &bodies).await?;
            Ok(u64::try_from(deleted.len()).unwrap_or(u64::MAX))
        })
    }

    /// Every row of a range, read page by page, each page in a transaction of its own.
    async fn page(&self, from: &[u8], to: &[u8]) -> Result<Vec<(Vec<u8>, Vec<u8>)>, MailboxError> {
        let trx = self.begin().map_err(unavailable)?;
        rows(&trx, from, to, SWEEP_ROWS, true)
            .await
            .map_err(unavailable)
    }

    /// Entries with a deadline of their own that has passed.
    async fn sweep_deadlines(&self, now: u64) -> Result<u64, MailboxError> {
        let from = self.layout.key(b'D', &[]);
        let to = self
            .layout
            .key(b'D', &[&now.saturating_add(1).to_be_bytes()]);
        let mut deleted = 0;
        loop {
            let due = self.page(&from, &to).await?;
            let Some((last, _)) = due.last() else {
                return Ok(deleted);
            };
            let entries: Vec<_> = due
                .iter()
                .filter_map(|(k, _)| Layout::device_seq_of(k))
                .collect();
            deleted += self.delete(&entries).await?;
            let mut end = last.clone();
            end.push(0);
            self.clear(&from, &end).await?;
        }
    }

    /// Entries stored before `cutoff`, through the hours devices were written to in.
    async fn sweep_age(&self, cutoff: u64) -> Result<u64, MailboxError> {
        let bucket = cutoff / BUCKET_MS;
        let mut from = self.layout.key(b'T', &[]);
        let to = self.layout.key(b'T', &[&(bucket + 1).to_be_bytes()]);
        let whole = self.layout.key(b'T', &[&bucket.to_be_bytes()]);
        let mut deleted = 0;
        loop {
            let hours = self.page(&from, &to).await?;
            for (key, _) in &hours {
                if let Some(device) = key.last_chunk::<16>() {
                    deleted += self.sweep_device(device, cutoff).await?;
                }
                // The hour the cutoff is in still holds younger entries.
                if *key < whole
                    && let Some((head, device)) = key.split_last_chunk::<16>()
                    && let Some(hour) = head.last_chunk::<8>()
                {
                    transact!(self, |trx| {
                        trx.clear(key);
                        trx.clear(&self.layout.key(b'H', &[device, hour]));
                        Ok(())
                    })?;
                }
            }
            let Some((last, _)) = hours.last() else {
                return Ok(deleted);
            };
            from = [last.as_slice(), &[0]].concat();
        }
    }

    async fn sweep_device(&self, device: &Tag, cutoff: u64) -> Result<u64, MailboxError> {
        let (mut from, to) = self.layout.seqs(b'M', device, 0, u64::MAX);
        let mut deleted = 0;
        loop {
            let page = self.page(&from, &to).await?;
            let old: Vec<_> = page
                .iter()
                .filter(|(_, v)| Entry::decode(v).is_some_and(|e| e.stored_ms <= cutoff))
                .filter_map(|(k, _)| Some((*device, Layout::seq_of(k)?)))
                .collect();
            if !old.is_empty() {
                deleted += self.delete(&old).await?;
            }
            // Entries are in the order they were stored, but for clocks that differ a little
            // between nodes: a page with nothing old ends it.
            match page.last() {
                Some((last, _)) if !old.is_empty() => from = [last.as_slice(), &[0]].concat(),
                _ => return Ok(deleted),
            }
        }
    }

    /// Idempotency records past their time.
    async fn sweep_sent(&self, now: u64) -> Result<(), MailboxError> {
        let from = self.layout.key(b'J', &[]);
        let to = self.layout.key(b'J', &[&now.to_be_bytes()]);
        loop {
            // A send may reuse a key after expiry. Its transaction replaces
            // the old J row, so a conflicting scan cannot clear the new I row.
            let more = transact!(self, |trx| {
                let due = rows(trx, &from, &to, SWEEP_ROWS, false).await?;
                for (key, _) in &due {
                    if let Some(id) = key.last_chunk::<32>() {
                        trx.clear(&self.layout.key(b'I', &[id]));
                        trx.clear(key);
                    }
                }
                Ok(!due.is_empty())
            })?;
            if !more {
                return Ok(());
            }
        }
    }

    async fn clear(&self, from: &[u8], to: &[u8]) -> Result<(), MailboxError> {
        transact!(self, |trx| {
            trx.clear_range(from, to);
            Ok(())
        })
    }
}

/// Merges ACKs and applies them every `ack_interval`. One that cannot be applied is kept: the
/// device repeats it anyway.
async fn apply_acks<F: Future<Output = ()>>(
    inner: Arc<Inner>,
    rx: flume::Receiver<(Tag, u64)>,
    sleep: impl Fn(Duration) -> F,
) {
    let mut batch_limit = ACK_BATCH;
    let mut waiting: HashMap<Tag, u64> = HashMap::new();
    loop {
        if waiting.is_empty() {
            let Ok((device, seq)) = rx.recv_async().await else {
                return;
            };
            waiting.insert(device, seq);
        }
        sleep(inner.cfg.ack_interval).await;
        // Bound each pass even when more acknowledgements arrive during it.
        for _ in 0..rx.len() {
            let Ok((device, seq)) = rx.try_recv() else {
                break;
            };
            let current = waiting.entry(device).or_default();
            *current = (*current).max(seq);
        }
        let acks: Vec<_> = waiting.drain().collect();
        // A large cumulative ACK can release many shared bodies. Split a
        // failed batch on the next pass so unrelated ACKs keep progressing.
        for batch in acks.chunks(batch_limit) {
            if inner.ack(batch).await.is_err() && !rx.is_disconnected() {
                batch_limit = (batch.len() / 2).max(1);
                waiting.extend(batch.iter().copied());
            }
        }
        if waiting.is_empty() {
            batch_limit = ACK_BATCH;
        }
    }
}

impl Mailbox for FdbMailbox {
    async fn store(&self, req: StoreRequest) -> Result<StoreOutcome, MailboxError> {
        let tags: Vec<Tag> = req
            .payload
            .devices()
            .map(|d| self.inner.secrets.device(d.as_bytes()))
            .collect();
        let Some(first) = tags.first() else {
            return Ok(StoreOutcome {
                seqs: Vec::new(),
                replayed: false,
            });
        };
        if (0..tags.len()).any(|i| {
            req.payload
                .envelope(i)
                .is_none_or(|e| e.len() > MAX_ENVELOPE)
        }) {
            return Err(MailboxError::Unavailable);
        }
        let route = (tags.len() > 1).then(|| self.fanout.route(&tags, self.writers.len()));
        let writer = match &route {
            Some(route) => route.writer,
            None => usize::from(u16::from_be_bytes([first[0], first[1]])) % self.writers.len(),
        };
        let (answer, stored) = oneshot::channel();
        let job = writer::Job {
            req,
            tags,
            answer,
            enqueued: timing::start(),
        };
        self.writers
            .get(writer)
            .ok_or(MailboxError::Unavailable)?
            .send_async(job)
            .await
            .map_err(unavailable)?;
        stored.await.map_err(unavailable)?
    }

    fn device_locked(&self) -> bool {
        true
    }

    async fn wake_seq(
        &self,
        d: &DeviceId,
        after: u64,
        attached: u64,
    ) -> Result<Option<u64>, MailboxError> {
        let inner = &self.inner;
        let device = inner.secrets.device(d.as_bytes());
        let trx = inner.begin().map_err(unavailable)?;
        let (from, to) = inner.layout.seqs(b'N', &device, after, u64::MAX);
        let now = now_ms();
        for (key, value) in rows(&trx, &from, &to, 0, true).await.map_err(unavailable)? {
            let plain = inner.secrets.open(&key, &value)?;
            let (stamp, deadline) = plain
                .split_first_chunk::<8>()
                .ok_or(MailboxError::Unavailable)?;
            if songbird_delivery_rules::handover::came_during(u64::from_be_bytes(*stamp), attached)
                && u64::from_be_bytes(deadline.try_into().map_err(unavailable)?) > now
            {
                return Ok(Layout::seq_of(&key));
            }
        }
        Ok(None)
    }
    async fn enrollment_epoch(&self) -> Result<u64, MailboxError> {
        let trx = self.inner.begin().map_err(unavailable)?;
        let value = trx
            .get(&self.inner.layout.key(b'X', &[]), true)
            .await
            .map_err(unavailable)?;
        value.map_or(Ok(0), |v| number(&v).ok_or(MailboxError::Unavailable))
    }

    async fn enroll(
        &self,
        d: &DeviceId,
        current: &[u8],
        next: &[u8],
        epoch: u64,
    ) -> Result<bool, MailboxError> {
        if !songbird_keys::kem::xwing_public_key_ok(current)
            || (!next.is_empty()
                && (!songbird_keys::kem::xwing_public_key_ok(next)
                    || lock::key_id(current) == lock::key_id(next)))
        {
            return Err(MailboxError::Unavailable);
        }
        let inner = &self.inner;
        let device = inner.secrets.device(d.as_bytes());
        let c = inner.layout.key(b'C', &[&device]);
        let p = inner.layout.key(b'P', &[&device]);
        let result = transact!(inner, |trx| {
            let fence = trx.get(&inner.layout.key(b'X', &[]), false).await?;
            if fence.map_or(Some(0), |v| number(&v)) != Some(epoch) {
                return Ok(None);
            }
            let public = trx.get(&p, false).await?;
            let count = trx.get(&c, false).await?;
            let mut counter = match (public, count) {
                (None, None) => Counter::default(),
                (Some(old), Some(bytes)) => {
                    let Some(counter) = Counter::decode(&bytes) else {
                        return Ok(None);
                    };
                    if counter.key != lock::key_id(&old) {
                        return Ok(None);
                    }
                    // Retry after a committed rotation whose AuthOk never arrived.
                    if !next.is_empty() && &*old == next {
                        return Ok(Some(true));
                    }
                    if &*old != current {
                        return Ok(None);
                    }
                    if next.is_empty() {
                        return Ok(Some(false));
                    }
                    let (from, to) = inner.layout.all(b'M', &device);
                    if !rows(trx, &from, &to, 1, false).await?.is_empty() {
                        return Ok(Some(false));
                    }
                    let (from, to) = inner.layout.all(b'K', &device);
                    trx.clear_range(&from, &to);
                    counter
                }
                _ => return Ok(None),
            };
            let active = if next.is_empty() { current } else { next };
            counter.key = lock::key_id(active);
            counter.key_since = counter.last;
            trx.set(&p, active);
            trx.set(&c, &counter.encode());
            Ok(Some(!next.is_empty()))
        })?;
        result.ok_or(MailboxError::Unavailable)
    }
    async fn fetch_after(
        &self,
        d: &DeviceId,
        after: u64,
        n: usize,
    ) -> Result<Vec<Stored>, MailboxError> {
        self.fetch(d, after, n, false).await
    }
    async fn delivery_page(
        &self,
        d: &DeviceId,
        after: u64,
        n: usize,
    ) -> Result<Vec<Stored>, MailboxError> {
        self.fetch(d, after, n, true).await
    }

    fn ack_up_to(
        &self,
        device: &DeviceId,
        up_to_seq: u64,
    ) -> impl Future<Output = Result<(), MailboxError>> + Send {
        let device = self.inner.secrets.device(device.as_bytes());
        std::future::ready(self.acks.try_send((device, up_to_seq)).map_err(unavailable))
    }

    async fn expire_older_than(&self, age: Duration) -> Result<u64, MailboxError> {
        let now = now_ms();
        self.inner.sweep_sent(now).await?;
        let due = self.inner.sweep_deadlines(now).await?;
        let old = self
            .inner
            .sweep_age(now.saturating_sub(millis(age)))
            .await?;
        Ok(due + old)
    }

    async fn store_generation(&self) -> Result<u64, MailboxError> {
        let trx = self.inner.begin().map_err(unavailable)?;
        let key = self.inner.layout.key(b'G', &[]);
        let value = trx.get(&key, true).await.map_err(unavailable)?;
        Ok(value.and_then(|v| number(&v)).unwrap_or(1))
    }

    async fn count_pending(&self, device: &DeviceId) -> Result<u64, MailboxError> {
        let device = self.inner.secrets.device(device.as_bytes());
        let trx = self.inner.begin().map_err(unavailable)?;
        self.inner.pending(&trx, &device).await.map_err(unavailable)
    }

    async fn forget(&self, devices: &[DeviceId]) -> Result<(), MailboxError> {
        let inner = &self.inner;
        for d in devices {
            let device = inner.secrets.device(d.as_bytes());
            transact!(inner, |trx| {
                inner.clear_owner(trx, d).await?;
                // No device tombstone. Concurrent enrollments must recheck the registry.
                trx.atomic_op(
                    &inner.layout.key(b'X', &[]),
                    &1u64.to_le_bytes(),
                    foundationdb::options::MutationType::Add,
                );
                let bodies = inner.bodies(trx, &device, u64::MAX).await?;
                inner.clear_deadlines(trx, &device, 0, u64::MAX).await?;
                let (from, to) = inner.layout.all(b'H', &device);
                for (key, _) in rows(trx, &from, &to, 0, false).await? {
                    if let Some(hour) = key.last_chunk::<8>() {
                        trx.clear(&inner.layout.key(b'T', &[hour, &device]));
                    }
                }
                trx.clear_range(&from, &to);
                for kind in *b"MSN" {
                    let (from, to) = inner.layout.seqs(kind, &device, 0, u64::MAX);
                    trx.clear_range(&from, &to);
                }
                for kind in *b"CFP" {
                    trx.clear(&inner.layout.key(kind, &[&device]));
                }
                let (from, to) = inner.layout.all(b'K', &device);
                trx.clear_range(&from, &to);
                inner.release(trx, &bodies).await
            })?;
        }
        Ok(())
    }

    async fn knows(&self, device: &DeviceId) -> Result<bool, MailboxError> {
        let device = self.inner.secrets.device(device.as_bytes());
        let trx = self.inner.begin().map_err(unavailable)?;
        for kind in *b"CFPKMSHLN" {
            let (from, to) = self.inner.layout.all(kind, &device);
            if !rows(&trx, &from, &to, 1, true)
                .await
                .map_err(unavailable)?
                .is_empty()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl Inner {
    async fn pending(&self, trx: &Transaction, device: &Tag) -> Result<u64, FdbError> {
        let (from, to) = self.layout.seqs(b'M', device, 0, u64::MAX);
        let mut batches = trx.get_ranges(range(&from, &to), true);
        let mut n = 0;
        while let Some(batch) = batches.try_next().await? {
            n += u64::try_from(batch.len()).unwrap_or(u64::MAX);
        }
        Ok(n)
    }

    /// When a send stored now may be forgotten.
    fn sent_until(now: u64) -> u64 {
        now.saturating_add(millis(IDEMPOTENCY_RETENTION))
    }

    fn deadline(now: u64, after: Option<Duration>) -> u64 {
        after.map_or(NEVER, |t| now.saturating_add(millis(t)))
    }
}

impl FdbMailbox {
    async fn fetch(
        &self,
        device: &DeviceId,
        after_seq: u64,
        limit: usize,
        with_starts: bool,
    ) -> Result<Vec<Stored>, MailboxError> {
        let inner = &self.inner;
        let device = inner.secrets.device(device.as_bytes());
        let (mut from, to) = inner.layout.seqs(b'M', &device, after_seq, u64::MAX);
        let trx = inner.begin().map_err(unavailable)?;
        let now = now_ms();
        let mut out = Vec::new();
        // Entries past their deadline are skipped, so a page may come up short.
        while out.len() < limit {
            let page = rows(&trx, &from, &to, limit - out.len(), true)
                .await
                .map_err(unavailable)?;
            let Some((last, _)) = page.last() else {
                break;
            };
            from = [last.as_slice(), &[0]].concat();
            let short = page.len() < limit - out.len();
            let each = page.iter().map(|(key, value)| async {
                let entry = Entry::decode(value).ok_or(MailboxError::Unavailable)?;
                if entry.deadline_ms <= now {
                    return Ok(None);
                }
                let envelope = match entry.body {
                    Body::Sealed(sealed) => lock::whole(&inner.secrets.open(key, sealed)?),
                    Body::Shared(id, sealed) => {
                        let lock = inner.secrets.open(key, sealed)?;
                        let place = inner.layout.key(b'B', &[&id]);
                        let sealed = trx.get(&place, true).await.map_err(unavailable)?;
                        let sealed = sealed.ok_or(MailboxError::Unavailable)?;
                        lock::by_key(&lock, &inner.secrets.open(&place, &sealed)?)
                    }
                };
                Ok(Some(Stored {
                    seq: Layout::seq_of(key).ok_or(MailboxError::Unavailable)?,
                    envelope: Bytes::from(envelope),
                }))
            });
            out.extend(try_join_all(each).await?.into_iter().flatten());
            if short {
                break;
            }
        }
        if with_starts && !out.is_empty() {
            let key = inner.layout.key(b'C', &[&device]);
            let counter = trx
                .get(&key, true)
                .await
                .map_err(unavailable)?
                .and_then(|v| Counter::decode(&v))
                .ok_or(MailboxError::Unavailable)?;
            let mut starts = HashMap::<[u8; 16], Vec<u8>>::new();
            for entry in &mut out {
                let id: [u8; 16] = entry
                    .envelope
                    .get(1..17)
                    .and_then(|v| v.try_into().ok())
                    .ok_or(MailboxError::Unavailable)?;
                let start = match starts.entry(id) {
                    std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        let key = inner.layout.key(b'K', &[&device, &counter.key, &id]);
                        let v = trx
                            .get(&key, true)
                            .await
                            .map_err(unavailable)?
                            .filter(|s| s.len() == xwing::CIPHERTEXT)
                            .ok_or(MailboxError::Unavailable)?;
                        e.insert(v.to_vec())
                    }
                };
                entry.envelope = Bytes::from([start.as_slice(), entry.envelope.as_ref()].concat());
            }
        }
        Ok(out)
    }
}
