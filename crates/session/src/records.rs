//! The account's record store (PROTOCOL §10): settings, chat-list state, saved
//! contacts, stars and the account's groups, as encrypted records the server sees only as padded
//! ciphertext. Merged last writer wins on a hybrid logical clock (`songbird-sync`).
//!
//! The replica is saved in the store after every change, so an edit survives a restart before
//! any server sees it; a sync runs soon after each edit and every 30 s while connected. Edits
//! made while a sync holds the replica are queued and applied on top when it returns, with newer
//! stamps, so they win; reads meanwhile see the replica as the sync took it, with those edits.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use songbird_proto::storage::{self as wire, Head, ID_LEN, Ids, Record, Write};
use songbird_sync::{Remote, Replica, StorageKey, SyncError, WriteOutcome};
use tokio::sync::Notify;

use crate::actor::Actor;
use crate::kv;
use crate::net::CoreNet;
use crate::wire as w;

/// How often a connected core syncs (another device's edits arrive within this).
pub(crate) const PERIOD: Duration = Duration::from_secs(30);
/// How long after an edit the sync starts (edits in a burst go together).
const SETTLE: Duration = Duration::from_millis(300);

struct Engine {
    /// The replica; `None` while a sync holds it.
    replica: Option<Replica>,
    /// While a sync holds the replica: a copy as it took it, which reads go to meanwhile (a
    /// read that found nothing would move no chat to a new pack, or sweep a photo in use).
    held: Option<Replica>,
    /// Edits made while a sync held the replica (`None`: a deletion).
    queued: Vec<(String, Option<String>)>,
    /// A key from the main phone that arrived while a sync held the replica.
    next_key: Option<StorageKey>,
}

impl Engine {
    /// The replica to read: this device's own, or while a sync holds it the copy it took.
    fn readable(&self) -> Option<&Replica> {
        self.replica.as_ref().or(self.held.as_ref())
    }

    /// Reapply edits on top of a sync result or a local checkpoint. Only
    /// completing the sync consumes the queue.
    fn overlay(&self, mut replica: Replica) -> Replica {
        if let Some(key) = &self.next_key {
            replica = fresh(key.clone());
        }
        for (k, v) in &self.queued {
            let done = match v {
                Some(v) => replica.set(k, v.clone().into_bytes(), now_ms()),
                None => replica.delete(k, now_ms()),
            };
            if let Err(err) = done {
                log::warn!("a queued record wasn't kept: {err}");
            }
        }
        replica
    }

    /// A sync may outlive the app. Persist local edits against its starting
    /// point until we have the merged result.
    fn snapshot(&self) -> songbird_app_core::Result<Vec<u8>> {
        let replica = self.readable().ok_or(songbird_app_core::Error::Malformed)?;
        if self.queued.is_empty() && self.next_key.is_none() {
            Ok(replica.save())
        } else {
            Ok(self.overlay(replica.clone()).save())
        }
    }

    /// Hands the replica to a sync, keeping a copy for reads until it comes back.
    fn hold(&mut self) -> Option<Replica> {
        let replica = self.replica.take()?;
        self.held = Some(replica.clone());
        Some(replica)
    }
}

/// The record store as this device holds it.
pub(crate) struct Records {
    engine: Arc<Mutex<Engine>>,
    handle: tokio::runtime::Handle,
    actor: Actor,
    net: CoreNet,
    /// Retry incomplete scene installs even if the next sync has no new keys.
    pub(crate) pending_scenes: crate::scenes::Pending,
    /// Wakes the sync loop.
    wake: Notify,
    /// One sync (or rotation) at a time.
    syncing: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for Records {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Records").finish_non_exhaustive()
    }
}

fn now_ms() -> u64 {
    w::now_ms()
}

/// An empty replica under `key`. Empty, not this device's records re-keyed: a device that just
/// linked has only defaults stamped now, which would overwrite the account's real settings.
fn fresh(key: StorageKey) -> Replica {
    Replica::new(key, w::random())
}

impl Records {
    /// The replica the store keeps, or a new one under a fresh storage key.
    pub(crate) async fn load(
        handle: tokio::runtime::Handle,
        actor: Actor,
        net: CoreNet,
    ) -> Arc<Self> {
        let saved = actor
            .with(|m| kv::get_bytes(&m.store, kv::key::RECORDS))
            .await
            .ok()
            .flatten();
        let replica = saved
            .and_then(|b| Replica::load(&b).ok())
            .unwrap_or_else(|| fresh(StorageKey::from_bytes(w::random())));
        let this = Arc::new(Self {
            engine: Arc::new(Mutex::new(Engine {
                replica: Some(replica),
                held: None,
                queued: Vec::new(),
                next_key: None,
            })),
            handle,
            actor,
            net,
            pending_scenes: crate::scenes::Pending::default(),
            wake: Notify::new(),
            syncing: tokio::sync::Mutex::new(()),
        });
        this.save();
        this
    }

    pub(crate) fn actor(&self) -> &Actor {
        &self.actor
    }

    fn engine(&self) -> std::sync::MutexGuard<'_, Engine> {
        self.engine.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[cfg(test)]
    pub(crate) fn hold_for_test(&self) -> Replica {
        self.engine().hold().unwrap()
    }

    /// Saves the replica in the store (in the actor's order, after earlier saves).
    fn save(&self) {
        self.handle.spawn(self.save_job());
    }

    pub(crate) fn save_job(&self) -> impl Future<Output = ()> + Send + 'static {
        // A scheduled job may arrive after a newer write. Take the snapshot
        // inside the store actor, in the same order as the writes themselves.
        let engine = Arc::clone(&self.engine);
        let actor = self.actor.clone();
        async move {
            let _ = actor
                .with(move |m| {
                    let bytes = engine
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .snapshot()?;
                    kv::put_bytes(&m.store, kv::key::RECORDS, &bytes)
                })
                .await;
        }
    }

    /// One record's value, as text.
    pub(crate) fn get(&self, key: &str) -> Option<String> {
        let e = self.engine();
        if let Some((_, v)) = e.queued.iter().rev().find(|(k, _)| k == key) {
            return v.clone();
        }
        e.readable()?
            .get(key)
            .and_then(|v| String::from_utf8(v.to_vec()).ok())
    }

    /// Every live record under `prefix`, as text, sorted; edits queued behind a sync in flight
    /// are the newest.
    pub(crate) fn under(&self, prefix: &str) -> Vec<(String, String)> {
        let e = self.engine();
        let mut out: Vec<(String, String)> = e
            .readable()
            .map(|r| {
                r.with_prefix(prefix)
                    .into_iter()
                    .filter_map(|(k, v)| Some((k, String::from_utf8(v).ok()?)))
                    .collect()
            })
            .unwrap_or_default();
        for (k, v) in e.queued.iter().filter(|(k, _)| k.starts_with(prefix)) {
            out.retain(|(key, _)| key != k);
            if let Some(v) = v {
                out.push((k.clone(), v.clone()));
            }
        }
        out.sort();
        out
    }

    /// Sets (`Some`) or deletes (`None`) records; saved at once, synced soon after. A record that
    /// already holds the value is left alone (no new stamp, nothing to sync).
    pub(crate) fn put_many(&self, edits: Vec<(String, Option<String>)>) {
        if self.edit_many(edits) {
            self.save();
            self.wake.notify_one();
        }
    }

    /// On the store actor: a successful settings change must be visible to a
    /// notification pass even if the app stops as soon as the call returns.
    pub(crate) fn put_settings(
        &self,
        store: &songbird_app_core::store::Store,
        edits: Vec<(String, Option<String>)>,
    ) -> songbird_app_core::Result<()> {
        self.edit_many(edits);
        let bytes = self.engine().snapshot()?;
        kv::put_bytes(store, kv::key::RECORDS, &bytes)?;
        self.wake.notify_one();
        Ok(())
    }

    fn edit_many(&self, edits: Vec<(String, Option<String>)>) -> bool {
        let mut changed = false;
        {
            let mut e = self.engine();
            for (key, value) in edits {
                let unchanged = match e.queued.iter().rev().find(|(k, _)| *k == key) {
                    Some((_, v)) => *v == value,
                    // While syncing, a missing replica means the value is unknown.
                    // Queue even a deletion so it wins over the returned copy.
                    None => e
                        .replica
                        .as_ref()
                        .is_some_and(|r| r.get(&key) == value.as_ref().map(String::as_bytes)),
                };
                if unchanged {
                    continue;
                }
                changed = true;
                match e.replica.as_mut() {
                    Some(r) => {
                        let done = match &value {
                            Some(v) => r.set(&key, v.clone().into_bytes(), now_ms()),
                            None => r.delete(&key, now_ms()),
                        };
                        if let Err(err) = done {
                            log::warn!("a record wasn't kept: {err}");
                        }
                    }
                    None => e.queued.push((key, value)),
                }
            }
        }
        changed
    }

    /// One record.
    pub(crate) fn put(&self, key: &str, value: Option<String>) {
        self.put_many(vec![(key.to_owned(), value)]);
    }

    /// The account's storage key, as the main phone sends it to a device it links.
    pub(crate) async fn storage_key(&self) -> Option<[u8; 32]> {
        // Rotation can replace the key while the replica is away. Wait for
        // its result before exporting a key for provisioning or backup.
        let _one = self.syncing.lock().await;
        let e = self.engine();
        match &e.next_key {
            Some(k) => Some(*k.as_bytes()),
            None => e.readable().map(|r| *r.key().as_bytes()),
        }
    }

    /// On a device that just linked: the account's storage key. This device's own replica is
    /// dropped for an empty one under the account's key; the first sync fills it.
    pub(crate) fn adopt_key(&self, key: [u8; 32]) {
        let key = StorageKey::from_bytes(key);
        {
            let mut e = self.engine();
            if e.replica.is_some() {
                e.replica = Some(fresh(key));
                e.queued.clear();
            } else {
                e.next_key = Some(key);
            }
        }
        self.save();
        self.wake.notify_one();
    }

    /// Asks for a sync soon.
    pub(crate) fn schedule(&self) {
        self.wake.notify_one();
    }

    /// One sync now: the keys whose value changed on this device.
    ///
    /// # Errors
    /// [`SyncError`]; the replica keeps every local edit for the next try.
    pub(crate) async fn sync(&self) -> Result<Vec<String>, SyncError> {
        let _one = self.syncing.lock().await;
        let Some(mut replica) = self.engine().hold() else {
            return Ok(Vec::new());
        };
        let result = songbird_sync::sync(&mut replica, &Store(&self.net), now_ms()).await;
        let queued = self.give_back(replica);
        self.save_job().await;
        if queued {
            self.wake.notify_one();
        }
        result
    }

    /// On the main phone when it is the account's only device again: every record rewritten
    /// under a new storage key in one write, so a logged-out device can't read what comes next.
    ///
    /// # Errors
    /// [`SyncError`]; the old key stays in use.
    pub(crate) async fn rotate_key(&self) -> Result<(), SyncError> {
        let _one = self.syncing.lock().await;
        let Some(mut replica) = self.engine().hold() else {
            return Err(SyncError::Busy);
        };
        let key = StorageKey::from_bytes(w::random());
        let result = songbird_sync::rotate(&mut replica, &Store(&self.net), key, now_ms()).await;
        self.give_back(replica);
        self.save_job().await;
        result
    }

    /// Returns the replica with the edits queued meanwhile (or a fresh one under a key that
    /// arrived meanwhile); answers whether edits were queued.
    fn give_back(&self, replica: Replica) -> bool {
        let mut e = self.engine();
        let queued = !e.queued.is_empty();
        e.replica = Some(e.overlay(replica));
        e.next_key = None;
        e.queued.clear();
        e.held = None;
        queued
    }

    /// Syncs after each edit (settled) and every [`PERIOD`] while `connected` says so, calling
    /// `changed` with what another device changed and `problem` with what the screens should
    /// say: `None` after every sync that went through, `Some` once a failure is worth saying
    /// (see [`Failures`]). Ends when the records are dropped.
    pub(crate) fn run(
        self: &Arc<Self>,
        connected: impl Fn() -> bool + Send + 'static,
        changed: impl Fn(Vec<String>) + Send + Sync + 'static,
        problem: impl Fn(Option<SyncError>) + Send + Sync + 'static,
    ) {
        let weak = Arc::downgrade(self);
        self.handle.spawn(async move {
            let mut failures = Failures::default();
            loop {
                let Some(this) = weak.upgrade() else { return };
                if !this.actor.is_running() {
                    return;
                }
                let wait = failures.retry_in().unwrap_or(PERIOD);
                let woken = tokio::time::timeout(wait, this.wake.notified())
                    .await
                    .is_ok();
                if woken {
                    tokio::time::sleep(SETTLE).await;
                }
                if !this.actor.is_running() {
                    return;
                }
                if !connected() {
                    continue;
                }
                match this.sync().await {
                    Ok(keys) => {
                        if failures.succeeded() {
                            problem(None);
                        }
                        if !keys.is_empty() || this.pending_scenes.needs_retry() {
                            changed(keys);
                        }
                    }
                    Err(e) => {
                        log::info!("records didn't sync: {e}");
                        if let Some(e) = failures.failed(e) {
                            problem(Some(e));
                        }
                    }
                }
            }
        });
    }
}

/// Transient failures one after another before the screens hear of one: a blip (a request
/// that met a dropped connection as the phone woke, a 503 while the server restarts) is tried
/// again shortly and said nowhere.
const QUIET_FAILURES: u32 = 3;

/// The sync loop's failures since its last success: when to try again and when to say so.
#[derive(Debug, Default)]
pub(crate) struct Failures {
    /// Failures one after another.
    count: u32,
    /// Whether the screens were told of one.
    said: bool,
}

impl Failures {
    /// Records a failure; answers it when the screens should hear of it now.
    pub(crate) fn failed(&mut self, e: SyncError) -> Option<SyncError> {
        self.count = self.count.saturating_add(1);
        let transient = matches!(e, SyncError::Remote | SyncError::Stale | SyncError::Busy);
        if transient && self.count < QUIET_FAILURES {
            return None;
        }
        self.said = true;
        Some(e)
    }

    /// Records a success; answers whether the screens were told of a failure to take back.
    pub(crate) fn succeeded(&mut self) -> bool {
        self.count = 0;
        std::mem::take(&mut self.said)
    }

    /// After a failure, the next try comes sooner than [`PERIOD`]: 2 s, 4 s, 8 s, then 16 s.
    pub(crate) fn retry_in(&self) -> Option<Duration> {
        match self.count {
            0 => None,
            n => Some(Duration::from_secs(1 << n.min(4)).min(PERIOD)),
        }
    }
}

/// The record store over HTTP, signed by this device.
struct Store<'a>(&'a CoreNet);

impl Store<'_> {
    async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(u16, Vec<u8>), SyncError> {
        let r = self
            .0
            .signed(method, path, body)
            .await
            .map_err(|_| SyncError::Remote)?;
        Ok((r.status, r.body))
    }
}

impl Remote for Store<'_> {
    async fn head(&self) -> Result<Head, SyncError> {
        match self.call("GET", "/v1/storage", None).await? {
            (200, b) => Head::decode(&b).map_err(|_| SyncError::Tampered),
            _ => Err(SyncError::Remote),
        }
    }

    async fn ids(&self) -> Result<Ids, SyncError> {
        match self.call("GET", "/v1/storage/ids", None).await? {
            (200, b) => Ids::decode(&b).map_err(|_| SyncError::Tampered),
            _ => Err(SyncError::Remote),
        }
    }

    async fn read(&self, ids: &[[u8; ID_LEN]]) -> Result<Vec<Record>, SyncError> {
        let body = wire::encode_read(ids).map_err(|_| SyncError::Malformed)?;
        match self.call("POST", "/v1/storage/read", Some(body)).await? {
            (200, b) => wire::decode_records(&b).map_err(|_| SyncError::Tampered),
            _ => Err(SyncError::Remote),
        }
    }

    async fn write(&self, write: &Write) -> Result<WriteOutcome, SyncError> {
        let (status, b) = self
            .call("PUT", "/v1/storage", Some(write.encode()))
            .await?;
        let v: serde_json::Value = serde_json::from_slice(&b).unwrap_or_default();
        match (status, v.get("error").and_then(serde_json::Value::as_str)) {
            (200, _) => Ok(WriteOutcome::Applied(
                v.get("version")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0),
            )),
            (409, Some("version")) => Ok(WriteOutcome::Conflict(
                v.get("version")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0),
            )),
            (409, Some("full")) => Ok(WriteOutcome::Full),
            _ => Err(SyncError::Remote),
        }
    }
}

/// What a sync failure means, in words a screen can show.
#[must_use]
pub(crate) fn explain(e: SyncError) -> &'static str {
    match e {
        // Unreachable, or it answered with an error (a 503 while it restarts): either way it
        // syncs again by itself.
        SyncError::Remote => {
            "Settings couldn't sync with the server just now. They'll sync again by themselves."
        }
        SyncError::Full => "Settings couldn't sync: your settings storage is full.",
        SyncError::KeyChanged => "Settings sync is waiting for the new key from your main phone.",
        SyncError::Rollback | SyncError::Tampered => {
            "Settings sync stopped: the server's copy doesn't match. Your settings on this device are unchanged."
        }
        _ => "Settings couldn't sync. Try again later.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blip_is_tried_again_soon_and_said_nowhere() {
        let mut f = Failures::default();
        assert_eq!(f.retry_in(), None);
        assert!(f.failed(SyncError::Remote).is_none());
        assert_eq!(f.retry_in(), Some(Duration::from_secs(2)));
        assert!(!f.succeeded(), "nothing was said, so nothing to take back");
        assert_eq!(f.retry_in(), None);
    }

    #[test]
    fn a_failure_that_lasts_is_said_and_taken_back_by_the_next_success() {
        let mut f = Failures::default();
        assert!(f.failed(SyncError::Remote).is_none());
        assert!(f.failed(SyncError::Remote).is_none());
        assert_eq!(f.failed(SyncError::Remote), Some(SyncError::Remote));
        assert_eq!(f.retry_in(), Some(Duration::from_secs(8)));
        assert!(f.failed(SyncError::Remote).is_some());
        assert_eq!(f.retry_in(), Some(Duration::from_secs(16)));
        for _ in 0..20 {
            let _ = f.failed(SyncError::Remote);
        }
        assert_eq!(f.retry_in(), Some(Duration::from_secs(16)));
        // A sync that went through with nothing new takes the words back.
        assert!(f.succeeded());
        assert!(!f.succeeded());
    }

    #[test]
    fn records_stay_readable_while_a_sync_holds_the_replica() {
        let mut replica = fresh(StorageKey::from_bytes(w::random()));
        replica.set("c/01/state", b"pinned".to_vec(), 1).unwrap();
        let mut e = Engine {
            replica: Some(replica),
            held: None,
            queued: Vec::new(),
            next_key: None,
        };
        let taken = e.hold().expect("the replica");
        assert!(e.replica.is_none(), "the sync has it");
        let read = e
            .readable()
            .and_then(|r| r.get("c/01/state"))
            .map(<[u8]>::to_vec);
        assert_eq!(
            read.as_deref(),
            Some(&b"pinned"[..]),
            "still there for reads"
        );
        assert!(e.hold().is_none(), "one sync at a time");
        e.replica = Some(taken);
        e.held = None;
        assert!(e.readable().is_some());
    }

    #[test]
    fn a_lasting_problem_is_said_at_once() {
        let mut f = Failures::default();
        assert_eq!(f.failed(SyncError::Full), Some(SyncError::Full));
        assert_eq!(f.failed(SyncError::Tampered), Some(SyncError::Tampered));
        assert!(f.succeeded());
    }
}
