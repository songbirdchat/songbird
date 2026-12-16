//! The account's record store (PROTOCOL §10, Prompt 9 M5): settings, chat-list state, saved
//! contacts, stars and the account's groups, as encrypted records the server sees only as padded
//! ciphertext. Merged last writer wins on a hybrid logical clock (`songbird-sync`). Carried over
//! from the NSH app's `records.rs` engine.
//!
//! The replica is saved in the store after every change, so an edit survives a restart before
//! any server sees it; a sync runs soon after each edit and every 30 s while connected. Edits
//! made while a sync holds the replica are queued and applied on top when it returns, with newer
//! stamps, so they win.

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
    /// Edits made while a sync held the replica (`None`: a deletion).
    queued: Vec<(String, Option<String>)>,
    /// A key from the main phone that arrived while a sync held the replica.
    next_key: Option<StorageKey>,
}

/// The record store as this device holds it.
pub(crate) struct Records {
    engine: Mutex<Engine>,
    handle: tokio::runtime::Handle,
    actor: Actor,
    net: CoreNet,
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
            engine: Mutex::new(Engine {
                replica: Some(replica),
                queued: Vec::new(),
                next_key: None,
            }),
            handle,
            actor,
            net,
            wake: Notify::new(),
            syncing: tokio::sync::Mutex::new(()),
        });
        this.save();
        this
    }

    fn engine(&self) -> std::sync::MutexGuard<'_, Engine> {
        self.engine.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Saves the replica in the store (in the actor's order, after earlier saves).
    fn save(&self) {
        let bytes = self.engine().replica.as_ref().map(Replica::save);
        if let Some(bytes) = bytes {
            let actor = self.actor.clone();
            self.handle.spawn(async move {
                let _ = actor
                    .with(move |m| kv::put_bytes(&m.store, kv::key::RECORDS, &bytes))
                    .await;
            });
        }
    }

    /// One record's value, as text.
    pub(crate) fn get(&self, key: &str) -> Option<String> {
        let e = self.engine();
        if let Some((_, v)) = e.queued.iter().rev().find(|(k, _)| k == key) {
            return v.clone();
        }
        e.replica
            .as_ref()?
            .get(key)
            .and_then(|v| String::from_utf8(v.to_vec()).ok())
    }

    /// Every live record under `prefix`, as text, sorted; edits queued behind a sync in flight
    /// are the newest.
    pub(crate) fn under(&self, prefix: &str) -> Vec<(String, String)> {
        let e = self.engine();
        let mut out: Vec<(String, String)> = e
            .replica
            .as_ref()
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
        let mut changed = false;
        {
            let mut e = self.engine();
            for (key, value) in edits {
                let current = match e.queued.iter().rev().find(|(k, _)| *k == key) {
                    Some((_, v)) => v.clone(),
                    None => e
                        .replica
                        .as_ref()
                        .and_then(|r| r.get(&key))
                        .and_then(|v| String::from_utf8(v.to_vec()).ok()),
                };
                if current == value {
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
        if changed {
            self.save();
            self.wake.notify_one();
        }
    }

    /// One record.
    pub(crate) fn put(&self, key: &str, value: Option<String>) {
        self.put_many(vec![(key.to_owned(), value)]);
    }

    /// The account's storage key, as the main phone sends it to a device it links.
    pub(crate) fn storage_key(&self) -> Option<[u8; 32]> {
        let e = self.engine();
        match &e.next_key {
            Some(k) => Some(*k.as_bytes()),
            None => e.replica.as_ref().map(|r| *r.key().as_bytes()),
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
        let Some(mut replica) = self.engine().replica.take() else {
            return Ok(Vec::new());
        };
        let result = songbird_sync::sync(&mut replica, &Store(&self.net), now_ms()).await;
        let queued = self.give_back(replica);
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
        let Some(mut replica) = self.engine().replica.take() else {
            return Err(SyncError::Busy);
        };
        let key = StorageKey::from_bytes(w::random());
        let result = songbird_sync::rotate(&mut replica, &Store(&self.net), key, now_ms()).await;
        self.give_back(replica);
        result
    }

    /// Returns the replica with the edits queued meanwhile (or a fresh one under a key that
    /// arrived meanwhile); answers whether edits were queued.
    fn give_back(&self, mut replica: Replica) -> bool {
        let queued = {
            let mut e = self.engine();
            if let Some(key) = e.next_key.take() {
                replica = fresh(key);
            }
            let queued = std::mem::take(&mut e.queued);
            for (k, v) in &queued {
                let _ = match v {
                    Some(v) => replica.set(k, v.clone().into_bytes(), now_ms()),
                    None => replica.delete(k, now_ms()),
                };
            }
            e.replica = Some(replica);
            !queued.is_empty()
        };
        self.save();
        queued
    }

    /// Syncs after each edit (settled) and every [`PERIOD`] while `connected` says so, calling
    /// `changed` with what another device changed. Ends when the records are dropped.
    pub(crate) fn run(
        self: &Arc<Self>,
        connected: impl Fn() -> bool + Send + 'static,
        changed: impl Fn(Vec<String>) + Send + Sync + 'static,
        failed: impl Fn(SyncError) + Send + Sync + 'static,
    ) {
        let weak = Arc::downgrade(self);
        self.handle.spawn(async move {
            loop {
                let Some(this) = weak.upgrade() else { return };
                let woken = tokio::time::timeout(PERIOD, this.wake.notified())
                    .await
                    .is_ok();
                if woken {
                    tokio::time::sleep(SETTLE).await;
                }
                if !connected() {
                    continue;
                }
                match this.sync().await {
                    Ok(keys) if !keys.is_empty() => changed(keys),
                    Ok(_) => {}
                    Err(e) => {
                        log::info!("records didn't sync: {e}");
                        failed(e);
                    }
                }
            }
        });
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
