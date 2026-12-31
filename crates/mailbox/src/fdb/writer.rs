//! Stores sends: each writer gathers what waits and commits it in one transaction (group commit),
//! so a busy node pays for one commit per batch, and an idle one stores a send at once.

use std::collections::{HashMap, HashSet, hash_map};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use crate::{MailboxError, Payload, StoreOutcome, StoreRequest};
use aws_lc_rs::rand;
use foundationdb::{FdbError, Transaction};
use futures_channel::oneshot;
use futures_util::future::{try_join, try_join_all};

use super::layout::{Body, BodyId, Counter, Entry, Sent, Tag, number};
use super::lock::{BodyKey, Chain};
use super::xwing;
use super::{BUCKET_MS, Inner, now_ms, unavailable};

type Outcome = Result<StoreOutcome, MailboxError>;

/// Bytes gathered for one transaction (`FoundationDB` takes 10 MB, and is at its best below 1).
const BATCH_BYTES: usize = 1 << 20;
/// Devices a writer keeps a chain for (about 200 bytes each). Past it all begin again.
const MAX_CHAINS: usize = 100_000;
/// Chains one task begins: a fan-out to strangers is spread over the cores.
const CHAINS_PER_TASK: usize = 64;
/// Devices a writer remembers having noted.
const MAX_NOTED: usize = 100_000;
/// Keys, small values and conflict ranges of one entry, about.
const ENTRY_BYTES: usize = 500;
/// Sends that may wait for one writer.
pub(crate) const QUEUE: usize = 4_096;

/// A short-lived hint for batching sends that would conflict on device counters.
/// No I/O under the lock. Other nodes and single sends bypass it entirely.
#[derive(Default)]
pub(crate) struct Fanout(Mutex<HashMap<Tag, (usize, usize)>>);

pub(crate) struct Route<'a> {
    pub(crate) writer: usize,
    fanout: &'a Fanout,
    tags: Vec<Tag>,
}

impl Fanout {
    pub(crate) fn route(&self, tags: &[Tag], writers: usize) -> Route<'_> {
        let mut active = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Prefer a writer already working on a shared device. Otherwise reuse
        // chains for a stable recipient set, even if its order changes.
        let writer = tags
            .iter()
            .find_map(|d| active.get(d).map(|p| p.0))
            .unwrap_or_else(|| {
                let Some(tag) = tags.iter().min() else {
                    return 0;
                };
                usize::from(u16::from_be_bytes([tag[14], tag[15]])) % writers
            });
        for d in tags {
            active.entry(*d).or_insert((writer, 0)).1 += 1;
        }
        Route {
            writer,
            fanout: self,
            tags: tags.to_vec(),
        }
    }
}

// Cancellation merely loses a hint. FoundationDB still arbitrates every race.
impl Drop for Route<'_> {
    fn drop(&mut self) {
        let mut active = self
            .fanout
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for d in &self.tags {
            if let hash_map::Entry::Occupied(mut e) = active.entry(*d) {
                e.get_mut().1 -= 1;
                if e.get().1 == 0 {
                    e.remove();
                }
            }
        }
    }
}

pub(crate) struct Job {
    pub(crate) enqueued: Option<std::time::Instant>,
    pub(crate) req: StoreRequest,
    /// The recipients' keyed hashes, in order.
    pub(crate) tags: Vec<Tag>,
    pub(crate) answer: oneshot::Sender<Outcome>,
}

impl Job {
    /// About what it adds to the transaction.
    fn bytes(&self) -> usize {
        let envelopes: usize = match &self.req.payload {
            Payload::PerDevice(items) => items.iter().map(|i| i.envelope.len()).sum(),
            Payload::Shared { body, .. } => body.len(),
        };
        envelopes + self.tags.len() * ENTRY_BYTES
    }
}

struct Writer {
    inner: Arc<Inner>,
    /// Marks its commits, so one whose outcome is unknown can be looked up.
    id: [u8; 16],
    batch: u64,
    /// The hour, and the devices a commit has noted in it.
    noted: (u64, HashSet<Tag>),
    /// Each device's chain of message keys. Only here: never stored.
    chains: HashMap<Tag, Chain>,
}

pub(crate) async fn run(inner: Arc<Inner>, rx: flume::Receiver<Job>) {
    let mut id = [0; 16];
    if rand::fill(&mut id).is_err() {
        // Without an ID nothing may be stored; every send is refused as retryable.
        return;
    }
    let mut w = Writer {
        inner,
        id,
        batch: 0,
        noted: (0, HashSet::new()),
        chains: HashMap::new(),
    };
    let mut counted = false;
    while let Ok(first) = rx.recv_async().await {
        let mut bytes = first.bytes();
        let mut jobs = vec![first];
        while jobs.len() < w.inner.cfg.max_batch && bytes < BATCH_BYTES {
            let Ok(job) = rx.try_recv() else { break };
            bytes += job.bytes();
            jobs.push(job);
        }
        w.batch += 1;
        // Taken before the batch: at worst a device is noted again.
        let hour = now_ms() / BUCKET_MS;
        match w.store(&jobs).await {
            Ok(outcomes) => {
                if !counted && jobs.iter().any(|job| job.tags.len() > 1) {
                    w.inner.stats.fanout_writers.fetch_add(1, Ordering::Relaxed);
                    counted = true;
                }
                w.note(&jobs, &outcomes, hour);
                for (job, outcome) in jobs.into_iter().zip(outcomes) {
                    let _ = job.answer.send(outcome);
                }
            }
            Err(e) => {
                for job in jobs {
                    let _ = job.answer.send(Err(e.clone()));
                }
            }
        }
    }
}

/// What the batch reads, then changes as its sends are taken one after the other.
struct View {
    sent: HashMap<[u8; 32], Option<Sent>>,
    epochs: HashMap<[u8; 16], u64>,
    counters: HashMap<Tag, DeviceState>,
    steps: HashMap<Tag, u32>,
    prefetched: HashMap<Tag, Option<Vec<u8>>>,
}

/// One counter read and at most one counter mutation per device per transaction.
/// Increment only after the entire job has been staged successfully.
struct DeviceState {
    counter: Counter,
    pending: u64,
    changed: bool,
}

impl Writer {
    /// Remembers whom a committed batch noted. Only if the hour is still the one before it: a
    /// batch that crossed into the next hour noted its devices there.
    fn note(&mut self, jobs: &[Job], outcomes: &[Outcome], hour: u64) {
        if now_ms() / BUCKET_MS != hour {
            return;
        }
        if self.noted.0 != hour || self.noted.1.len() > MAX_NOTED {
            self.noted = (hour, HashSet::new());
        }
        for (job, outcome) in jobs.iter().zip(outcomes) {
            if outcome.as_ref().is_ok_and(|o| !o.replayed) {
                self.noted.1.extend(&job.tags);
            }
        }
    }

    async fn store(&mut self, jobs: &[Job]) -> Result<Vec<Outcome>, MailboxError> {
        let inner = Arc::clone(&self.inner);
        let mut trx = inner.begin().map_err(unavailable)?;
        // A rotating device and multiple writers can otherwise spend most of
        // the transaction timeout sleeping after counter conflicts. Retain the
        // binding’s randomized retry and the original total deadline.
        trx.set_option(foundationdb::options::TransactionOption::MaxRetryDelay(20))
            .map_err(unavailable)?;
        // What an earlier attempt answered, while its commit's outcome is unknown.
        let first = super::timing::start();
        let mut unsure: Option<Vec<Outcome>> = None;
        loop {
            let attempt = super::timing::start();
            let finish = |commit, error| {
                if let Some(job) = jobs.first() {
                    super::timing::finish(job.enqueued, first, attempt, commit, jobs.len(), error);
                }
            };
            let error = match self.attempt(&trx, jobs, unsure.is_some()).await {
                Ok(None) => return unsure.ok_or(MailboxError::Unavailable),
                Ok(Some(outcomes)) => {
                    let commit = super::timing::start().or_else(|| {
                        inner
                            .cfg
                            .observe_commit
                            .as_ref()
                            .map(|_| std::time::Instant::now())
                    });
                    match trx.commit().await {
                        Ok(_) => {
                            if let (Some(observe), Some(start)) =
                                (&inner.cfg.observe_commit, commit)
                                && outcomes
                                    .iter()
                                    .any(|o| o.as_ref().is_ok_and(|s| !s.replayed))
                            {
                                observe(start.elapsed());
                            }
                            finish(commit, 0);
                            inner.stats.commits.fetch_add(1, Ordering::Relaxed);
                            self.stored(jobs, &outcomes);
                            return Ok(outcomes);
                        }
                        Err(e) => {
                            finish(commit, e.code());
                            if e.is_maybe_committed() {
                                unsure = Some(outcomes);
                            }
                            inner.stats.retries.fetch_add(1, Ordering::Relaxed);
                            trx = e.on_error().await.map_err(unavailable)?;
                            continue;
                        }
                    }
                }
                Err(e) => {
                    finish(None, e.code());
                    e
                }
            };
            inner.stats.retries.fetch_add(1, Ordering::Relaxed);
            trx = trx.on_error(error).await.map_err(unavailable)?;
        }
    }

    /// The chains these messages use were stored with them.
    fn stored(&mut self, jobs: &[Job], outcomes: &[Outcome]) {
        for (job, outcome) in jobs.iter().zip(outcomes) {
            if outcome.as_ref().is_ok_and(|o| !o.replayed) {
                for d in &job.tags {
                    if let Some(c) = self.chains.get_mut(d) {
                        c.unstored = None;
                    }
                }
            }
        }
    }

    /// Begins a chain for every device of the batch that has none, or whose chain is for a key
    /// it has replaced or has too few steps left.
    async fn begin_chains(&mut self, trx: &Transaction, view: &mut View) -> Result<(), FdbError> {
        let steps = &view.steps;
        if self.chains.len() + steps.len() > MAX_CHAINS {
            self.chains.clear();
        }
        let missing = steps.iter().filter(|(d, n)| {
            let counter = view.counters.get(*d).map(|v| v.counter);
            let chain = self.chains.get(*d);
            counter.is_none_or(|c| {
                c.last == 0 || chain.is_none_or(|chain| chain.to != c.key || chain.left() < **n)
            })
        });
        let layout = &self.inner.layout;
        let keys = try_join_all(missing.map(|(d, _)| {
            let known = view.prefetched.remove(d);
            async move {
                if let Some(key) = known {
                    return Ok(key.map(|value| (*d, value)));
                }
                // A cached chain can also become stale following key rotation.
                // Its ID was read with the counter, so a replaced key makes the commit conflict.
                let public = trx.get(&layout.key(b'P', &[d]), true).await?;
                Ok::<_, FdbError>(public.map(|p| (*d, p.to_vec())))
            }
        }))
        .await?;
        let keys: Vec<_> = keys.into_iter().flatten().collect();
        let tasks: Vec<_> = keys
            .chunks(CHAINS_PER_TASK)
            .map(|some| {
                let some = some.to_vec();
                async move {
                    let work = move || {
                        some.iter()
                            .filter_map(|(d, value)| {
                                let (public, _) = value.split_at_checked(xwing::PUBLIC)?;
                                Some((*d, Chain::begin(public).ok()?))
                            })
                            .collect::<Vec<_>>()
                    };
                    compio::runtime::spawn_blocking(work)
                        .await
                        .unwrap_or_default()
                }
            })
            .collect();
        for chains in futures_util::future::join_all(tasks).await {
            // One that failed leaves its devices without a chain: their sends are refused.
            self.chains.extend(chains);
        }
        Ok(())
    }

    /// Reads what the batch needs and writes it; `None` if it is committed already.
    async fn attempt(
        &mut self,
        trx: &Transaction,
        jobs: &[Job],
        look: bool,
    ) -> Result<Option<Vec<Outcome>>, FdbError> {
        let inner = Arc::clone(&self.inner);
        let marker = inner.layout.key(b'W', &[&self.id]);
        if look {
            let done = trx.get(&marker, false).await?;
            if done.and_then(|v| number(&v)) == Some(self.batch) {
                return Ok(None);
            }
        }
        let mut view = self.read(trx, jobs).await?;
        self.begin_chains(trx, &mut view).await?;
        let now = now_ms();
        let mut outcomes: Vec<_> = jobs
            .iter()
            .map(|job| self.take(trx, &mut view, job, now))
            .collect();
        // A burst to the same group can touch each counter and chain many
        // times. Only publish the final state, preserving all message rows.
        let hour = now / BUCKET_MS;
        for (d, state) in &view.counters {
            if !state.changed {
                continue;
            }
            trx.set(&inner.layout.key(b'C', &[d]), &state.counter.encode());
            if let Some(chain) = self.chains.get(d)
                && let Some(start) = &chain.unstored
            {
                trx.set(&inner.layout.key(b'K', &[d, &chain.to, &chain.id]), start);
            }
            if self.noted.0 != hour || !self.noted.1.contains(d) {
                trx.set(&inner.layout.key(b'H', &[d, &hour.to_be_bytes()]), &[]);
                trx.set(&inner.layout.key(b'T', &[&hour.to_be_bytes(), d]), &[]);
            }
        }
        // An idempotency record outlives the messages it names. Check only replays,
        // including a retry of an earlier send in this transaction (read your writes).
        // F may lag an ACK, and expiry can remove individual entries.
        let mut checks = Vec::new();
        for (job, outcome) in jobs.iter().zip(&mut outcomes) {
            let Ok(out) = outcome else { continue };
            if !out.replayed {
                continue;
            }
            for (device, seq) in job.tags.iter().zip(&mut out.seqs) {
                let key = inner.layout.key(b'M', &[device, &seq.to_be_bytes()]);
                checks.push(async move {
                    let row = trx.get(&key, true).await?;
                    if row
                        .as_deref()
                        .and_then(Entry::decode)
                        .is_none_or(|e| e.deadline_ms <= now)
                    {
                        *seq = 0;
                    }
                    Ok::<_, FdbError>(())
                });
            }
        }
        try_join_all(checks).await?;
        // Pure replays are read-only. Only a batch writing new mail needs
        // a marker to resolve an ambiguous commit. Keep the marker on an
        // unknown-result retry so that the original attempt is fenced.
        if look
            || outcomes
                .iter()
                .any(|o| o.as_ref().is_ok_and(|s| !s.replayed))
        {
            trx.set(&marker, &self.batch.to_le_bytes());
        }
        Ok(Some(outcomes))
    }

    async fn read(&self, trx: &Transaction, jobs: &[Job]) -> Result<View, FdbError> {
        let (inner, layout) = (&self.inner, &self.inner.layout);
        let idempotency: HashSet<_> = jobs
            .iter()
            .filter_map(|j| j.req.idempotency_key.as_ref())
            .map(|k| inner.secrets.idempotency(k))
            .collect();
        let groups: HashSet<_> = jobs
            .iter()
            .filter_map(|j| j.req.mls.as_ref())
            .map(|m| inner.secrets.group(&m.group))
            .collect();
        let mut devices = HashMap::<Tag, u32>::new();
        for d in jobs.iter().flat_map(|j| &j.tags) {
            *devices.entry(*d).or_default() += 1;
        }
        let sent = try_join_all(idempotency.into_iter().map(|id| async move {
            let v = trx.get(&layout.key(b'I', &[&id]), false).await?;
            Ok::<_, FdbError>((id, v.and_then(|v| Sent::decode(&v))))
        }));
        let epochs = try_join_all(groups.into_iter().map(|g| async move {
            let v = trx.get(&layout.key(b'E', &[&g]), false).await?;
            Ok::<_, FdbError>((g, v.and_then(|v| number(&v)).unwrap_or(0)))
        }));
        let counters = try_join_all(devices.iter().map(|(&d, &added)| async move {
            // A cold or exhausted chain always needs the public key. Fetch
            // it at the same read version as the conflicting counter read.
            let counter = layout.key(b'C', &[&d]);
            let key = async {
                if self.chains.get(&d).is_none_or(|c| c.left() < added) {
                    let bytes = trx.get(&layout.key(b'P', &[&d]), true).await?;
                    return Ok::<_, FdbError>(Some((d, bytes.map(|b| b.to_vec()))));
                }
                Ok(None)
            };
            let (last, public) = try_join(trx.get(&counter, false), key).await?;
            let last = last.and_then(|v| Counter::decode(&v)).unwrap_or_default();
            // The high-water mark bounds pending from above, even with no ACKs.
            // Include the entire batch so it cannot produce a spurious Full.
            let over = |n: u64| n.saturating_add(u64::from(added)) > inner.cfg.max_per_device;
            let mut pending = last.last;
            if over(pending) {
                let acked = trx.get(&layout.key(b'F', &[&d]), true).await?;
                pending = pending.saturating_sub(acked.and_then(|v| number(&v)).unwrap_or(0));
                if over(pending) {
                    pending = inner.pending(trx, &d).await?;
                }
            }
            Ok::<_, FdbError>((d, last, pending, public))
        }));
        let ((sent, epochs), counters) = try_join(try_join(sent, epochs), counters).await?;
        Ok(View {
            steps: devices,
            sent: sent.into_iter().collect(),
            epochs: epochs.into_iter().collect(),
            counters: counters
                .iter()
                .map(|(d, counter, pending, _)| {
                    (
                        *d,
                        DeviceState {
                            counter: *counter,
                            pending: *pending,
                            changed: false,
                        },
                    )
                })
                .collect(),
            prefetched: counters.into_iter().filter_map(|row| row.3).collect(),
        })
    }

    /// One send of the batch: refused without a trace, or written.
    #[expect(
        clippy::too_many_lines,
        reason = "stage all row changes before applying any of them to the shared transaction"
    )]
    fn take(&mut self, trx: &Transaction, view: &mut View, job: &Job, now: u64) -> Outcome {
        let inner = Arc::clone(&self.inner);
        let layout = &inner.layout;
        // The retry may list the same devices in a different order. Store the fingerprint
        // and seqs in tag order, preserving the order of repeated entries for one device.
        let mut sorted: Vec<_> = job.tags.iter().copied().enumerate().collect();
        sorted.sort_by_key(|&(_, tag)| tag);
        let (order, tags): (Vec<_>, Vec<_>) = sorted.into_iter().unzip();
        let recipients = inner.secrets.recipients(&tags);
        let id = job
            .req
            .idempotency_key
            .as_ref()
            .map(|k| inner.secrets.idempotency(k));
        if let Some(earlier) = id.and_then(|id| view.sent.get(&id)?.as_ref())
            && earlier.expires_ms > now
        {
            if earlier.recipients != recipients {
                return Err(MailboxError::IdempotencyConflict);
            }
            if earlier.seqs.len() != order.len() {
                return Err(MailboxError::Unavailable);
            }
            let mut seqs = vec![0; order.len()];
            for (&i, &seq) in order.iter().zip(&earlier.seqs) {
                *seqs.get_mut(i).ok_or(MailboxError::Unavailable)? = seq;
            }
            return Ok(StoreOutcome {
                seqs,
                replayed: true,
            });
        }
        let group = job
            .req
            .mls
            .map(|m| (inner.secrets.group(&m.group), m.epoch));
        if let Some((g, epoch)) = &group
            && view.epochs.get(g).copied().unwrap_or(0) != *epoch
        {
            return Err(MailboxError::StaleEpoch);
        }
        // The fingerprint order is stable. Adjacent duplicates receive
        // consecutive sequences in request order, with no second grouping map.
        let mut seqs = vec![0; order.len()];
        let mut indices = order.iter();
        for same in tags.chunk_by(|a, b| a == b) {
            let device = same.first().ok_or(MailboxError::Unavailable)?;
            let state = view.counters.get(device).ok_or(MailboxError::Unavailable)?;
            let count = u64::try_from(same.len()).map_err(unavailable)?;
            if state.pending.saturating_add(count) > inner.cfg.max_per_device {
                return Err(MailboxError::Full);
            }
            let mut next = state.counter.last;
            for &i in indices.by_ref().take(same.len()) {
                next = next.checked_add(1).ok_or(MailboxError::Unavailable)?;
                *seqs.get_mut(i).ok_or(MailboxError::Unavailable)? = next;
            }
        }
        let deadline_ms = Inner::deadline(now, job.req.expires_after);
        let is_shared = matches!(job.req.payload, Payload::Shared { .. });
        let stamp_time = |bytes: &[u8]| {
            songbird_proto::envelope::Stamp::split(bytes)
                .ok()
                .map(|(stamp, _)| stamp.stamped_at_ms)
        };
        let shared_stamp = match &job.req.payload {
            Payload::Shared { body, .. } => stamp_time(body),
            Payload::PerDevice(_) => None,
        };
        let rows = 1
            + usize::from(shared_stamp.is_some())
            + 2 * usize::from(job.req.expires_after.is_some());
        let mut writes: Vec<(Vec<u8>, Vec<u8>)> = Vec::with_capacity(rows * job.tags.len() + 2);
        let shared: Option<(BodyId, BodyKey)> = match &job.req.payload {
            Payload::PerDevice(_) => None,
            Payload::Shared { body, .. } => {
                let mut id = [0; 16];
                rand::fill(&mut id).map_err(unavailable)?;
                let place = layout.key(b'B', &[&id]);
                let key = BodyKey::generate().map_err(unavailable)?;
                let sealed = inner
                    .secrets
                    .seal(&place, &key.seal(body).map_err(unavailable)?)?;
                writes.push((place, sealed));
                let refs = u64::try_from(job.tags.len()).map_err(unavailable)?;
                writes.push((layout.key(b'R', &[&id]), refs.to_le_bytes().to_vec()));
                Some((id, key))
            }
        };
        for (i, (d, seq)) in job.tags.iter().zip(&seqs).enumerate() {
            let place = layout.key(b'M', &[d, &seq.to_be_bytes()]);
            let counter = view
                .counters
                .get(d)
                .ok_or(MailboxError::Unavailable)?
                .counter;
            // None: the device never gave a key, and nothing is stored that the server could open.
            let chain = self
                .chains
                .get_mut(d)
                .filter(|c| {
                    c.to == counter.key
                        && counter.key != [0; 8]
                        && (counter.last > 0 || c.unstored.is_some())
                })
                .ok_or(MailboxError::Unavailable)?;
            let sealed;
            let body = if let Some((id, key)) = &shared {
                let lock = chain.lock_key(*seq, key).map_err(unavailable)?;
                sealed = inner.secrets.seal(&place, &lock)?;
                Body::Shared(*id, &sealed)
            } else {
                let e = job
                    .req
                    .payload
                    .envelope(i)
                    .ok_or(MailboxError::Unavailable)?;
                let lock = chain.lock_envelope(*seq, e).map_err(unavailable)?;
                sealed = inner.secrets.seal(&place, &lock)?;
                Body::Sealed(&sealed)
            };
            let entry = Entry {
                stored_ms: now,
                deadline_ms,
                body,
            };
            writes.push((place, entry.encode()));
            let stamped = if is_shared {
                shared_stamp
            } else {
                job.req
                    .payload
                    .envelope(i)
                    .and_then(|value| stamp_time(value))
            };
            if let Some(stamped_at_ms) = stamped {
                let at = layout.key(b'N', &[d, &seq.to_be_bytes()]);
                let hint = [stamped_at_ms.to_be_bytes(), deadline_ms.to_be_bytes()].concat();
                let sealed = inner.secrets.seal(&at, &hint)?;
                writes.push((at, sealed));
            }
            if job.req.expires_after.is_some() {
                let due = [&deadline_ms.to_be_bytes(), d.as_slice(), &seq.to_be_bytes()].concat();
                writes.push((
                    layout.key(b'L', &[d, &seq.to_be_bytes()]),
                    deadline_ms.to_be_bytes().to_vec(),
                ));
                writes.push((layout.key(b'D', &[&due]), Vec::new()));
            }
        }
        // No fallible work until this job has been applied to the view.
        for (key, value) in &writes {
            trx.set(key, value);
        }
        for (d, seq) in job.tags.iter().zip(&seqs) {
            if let Some(state) = view.counters.get_mut(d) {
                state.counter.last = *seq;
                if let Some((id, _)) = &shared {
                    trx.set(&layout.key(b'S', &[d, &seq.to_be_bytes()]), id);
                    state.counter.last_shared = *seq;
                }
                state.pending += 1;
                state.changed = true;
            }
        }
        if let Some((g, epoch)) = group {
            trx.set(&layout.key(b'E', &[&g]), &(epoch + 1).to_le_bytes());
            view.epochs.insert(g, epoch + 1);
        }
        if let Some(id) = id {
            if let Some(Some(old)) = view.sent.get(&id) {
                trx.clear(&layout.key(b'J', &[&old.expires_ms.to_be_bytes(), &id]));
            }
            let sent = Sent {
                expires_ms: Inner::sent_until(now),
                recipients,
                seqs: order
                    .iter()
                    .map(|&i| seqs.get(i).copied())
                    .collect::<Option<_>>()
                    .ok_or(MailboxError::Unavailable)?,
            };
            trx.set(&layout.key(b'I', &[&id]), &sent.encode());
            trx.set(
                &layout.key(b'J', &[&sent.expires_ms.to_be_bytes(), &id]),
                &[],
            );
            view.sent.insert(id, Some(sent));
        }
        Ok(StoreOutcome {
            seqs,
            replayed: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Fanout;

    #[test]
    fn affinity_only_lasts_while_sends_are_outstanding() {
        let routes = Fanout::default();
        let a = [[0; 16], [2; 16]];
        let b = [[1; 16], [3; 16]];
        let first = routes.route(&a, 4);
        let other = routes.route(&b, 4);
        assert_ne!(first.writer, other.writer);
        let overlap = routes.route(&[[4; 16], a[1], a[1]], 4);
        assert_eq!(overlap.writer, first.writer);
        drop(first);
        assert_eq!(routes.route(&[a[1], [5; 16]], 4).writer, overlap.writer);
        drop(overlap);
        drop(other);
        assert!(
            routes
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_empty()
        );
        assert_eq!(routes.route(&[b[1], b[0]], 4).writer, 1);
        assert_eq!(routes.route(&b, 1).writer, 0);
    }
}
