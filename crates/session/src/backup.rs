//! Backups, restore, account recovery and the transfer to a new phone (PROTOCOL §11, §4.11).
//!
//! The format, the stores and the runs are `songbird-backup-format` and
//! `songbird-backup-storage`; this module chooses the store for the user's destination, gathers
//! what the account holds into a backup, puts a restored one back, and drives account recovery
//! and the transfer.
//!
//! - **The recovery key** is made on first use and kept in the vault. Everything a backup holds
//!   is encrypted under keys derived from it; no server ever sees it.
//! - **What a backup holds**, in the canonical order (PROTOCOL §11.5):
//!   - the account: its ID, the account identity key's seed (on the main phone), the record
//!     store's key and the username;
//!   - the profile;
//!   - every synced record (settings `s/`, contacts `k/`, chat state `c/`, the
//!     profile `a/`) and every device-only setting (`d/<name>`);
//!   - every chat and message app-core keeps, as its `Content` protobuf, with the files this
//!     device has when "Include media" is on (read from a second connection to the
//!     store, on the backup's own thread). Disappearing and view-once messages stay out.
//! - **Where it goes**: Songbird's vault (with blinded day passes), a folder on this
//!   device, Nextcloud (`WebDAV`) or any S3 bucket. The cloud drives wait for Songbird's own
//!   sign-in with each service.
//! - **Restoring on a new device** recovers the account first: the backup's account identity
//!   key signs this device in as the main phone (§4.11), with the account's PIN if it has one,
//!   or with the old phone's hand-over in a transfer. The record store's key comes back, so the
//!   synced records follow by themselves; the messages and files come from the backup.
//! - **The transfer** moves a one-time backup over the local network (§11.9): the new phone
//!   listens and shows a code, the old one connects, both show the same six digits, and
//!   nothing is answered or applied before the new phone's user says they match.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use songbird_backup_format::object::Seen;
use songbird_backup_format::reader::{Backup, MemoryStaging};
use songbird_backup_format::schema::{self, Platform, record::Body as Rec};
use songbird_backup_format::{BackupKeys, OsRng, RecoveryKey};
use songbird_backup_storage::local::LocalStore;
use songbird_backup_storage::run::{self, Options, RunError};
use songbird_backup_storage::s3::{S3Config, S3Store};
use songbird_backup_storage::transfer::{self, Code, Hello, PipeStore};
use songbird_backup_storage::vault::{Passes, VaultStore};
use songbird_backup_storage::webdav::{WebDavConfig, WebDavStore};
use songbird_backup_storage::{BackupStore, StoreError};
use zeroize::Zeroizing;

use crate::actor::Actor;
use crate::core::{Account, Core, CoreError, Session, Shared, item};
use crate::kv;
use crate::net::CoreNet;
use crate::observable::Observable;
use crate::wire;

/// The vault item holding the recovery key's secret.
const RECOVERY_SECRET: &str = "recovery_secret";
/// How long after a session opens the first scheduled check runs.
const FIRST_CHECK: Duration = Duration::from_secs(60);
/// How often a scheduled backup is checked for.
const CHECK_EVERY: Duration = Duration::from_secs(600);
/// Uploads and downloads in flight at once.
pub(crate) const CONCURRENCY: usize = 4;

// ---------------------------------------------------------------------- settings

/// Where backups go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BackupDestination {
    /// Songbird's vault, on the account's server.
    #[default]
    Server,
    /// A folder on this device.
    Folder,
    /// A Nextcloud (or any `WebDAV`) server.
    Nextcloud,
    /// An S3 bucket.
    S3,
    /// iCloud Drive (waits for the iPhone and Mac apps' container).
    ICloudDrive,
    /// Google Drive (waits for Songbird's own sign-in with Google).
    GoogleDrive,
    /// `OneDrive`.
    OneDrive,
    /// Dropbox.
    Dropbox,
}

impl BackupDestination {
    /// Whether backups can go there yet.
    #[must_use]
    pub const fn available(self) -> bool {
        matches!(
            self,
            Self::Server | Self::Folder | Self::Nextcloud | Self::S3
        )
    }

    /// Why they can't, in words (`None` when they can).
    #[must_use]
    pub const fn unavailable_reason(self) -> Option<&'static str> {
        match self {
            Self::GoogleDrive | Self::OneDrive | Self::Dropbox => {
                Some("Songbird can’t sign in to this service yet. Choose another backup location.")
            }
            Self::ICloudDrive => Some(
                "Direct iCloud Drive backups aren’t available yet. Choose another backup location.",
            ),
            _ => None,
        }
    }
}

/// How often scheduled backups run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BackupFrequency {
    /// Every day.
    #[default]
    Daily,
    /// Every week.
    Weekly,
    /// Every month (30 days).
    Monthly,
}

impl BackupFrequency {
    const fn period_ms(self) -> u64 {
        match self {
            Self::Daily => 86_400_000,
            Self::Weekly => 7 * 86_400_000,
            Self::Monthly => 30 * 86_400_000,
        }
    }
}

/// A Nextcloud (`WebDAV`) account for backups.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NextcloudAccount {
    /// The `WebDAV` folder's address (`https://cloud.example.com/remote.php/dav/files/ana/`).
    pub url: String,
    /// The user name.
    pub user: String,
    /// The password (an app password).
    pub password: String,
}

impl std::fmt::Debug for NextcloudAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NextcloudAccount").finish_non_exhaustive()
    }
}

/// An S3 bucket for backups.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct S3Account {
    /// The endpoint (`https://s3.example.com`).
    pub endpoint: String,
    /// The bucket.
    pub bucket: String,
    /// The region (`us-east-1` when empty).
    pub region: String,
    /// The access key.
    pub access_key: String,
    /// The secret key.
    pub secret_key: String,
}

impl std::fmt::Debug for S3Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Account").finish_non_exhaustive()
    }
}

/// The backup settings. Device-only: each device backs up its own way. Kept in the store,
/// under the vault's store key, with the destination's sign-in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupConfig {
    /// Scheduled backups run.
    pub on: bool,
    /// Where they go.
    pub destination: BackupDestination,
    /// The files this device has go in too.
    pub include_media: bool,
    /// How often.
    pub frequency: BackupFrequency,
    /// The folder for [`BackupDestination::Folder`]; empty for the app's own (`backups` in its
    /// data directory).
    pub folder: String,
    /// The Nextcloud account.
    pub nextcloud: NextcloudAccount,
    /// The S3 bucket.
    pub s3: S3Account,
    /// A second copy, made after each backup: Songbird's servers or a folder on this
    /// device, never the main destination. Encrypted the same way.
    pub second: Option<BackupDestination>,
}

impl Default for BackupConfig {
    fn default() -> Self {
        Self {
            on: false,
            destination: BackupDestination::default(),
            include_media: true,
            frequency: BackupFrequency::default(),
            folder: String::new(),
            nextcloud: NextcloudAccount::default(),
            s3: S3Account::default(),
            second: None,
        }
    }
}

/// The last backup, kept.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
struct Last {
    ms: u64,
    bytes: u64,
}

/// A backup going on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupProgress {
    /// Records written.
    pub done: u32,
    /// Records in all (an estimate: messages, chats and settings).
    pub total: u32,
}

/// Backups as the screens show them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupStatus {
    /// A backup going on.
    pub running: Option<BackupProgress>,
    /// When the last one finished (ms since the epoch; 0: never).
    pub last_ms: u64,
    /// How much it backed up (plaintext bytes over every stream): a run that found nothing new
    /// uploads nothing, but the backup is still this size.
    pub last_bytes: u64,
    /// Why the last one failed, in words (`None` once one passes).
    pub problem: Option<String>,
    /// What kind of failure that was, for the fix the screen offers.
    pub problem_kind: BackupProblemKind,
}

/// What kind of failure a backup's was: each has its own fix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackupProblemKind {
    /// Anything else: try again.
    #[default]
    Other,
    /// The backup place is full: free up space there, or choose another place.
    StorageFull,
    /// The backup place refused this device's sign-in: sign in again.
    SignedOut,
}

/// What a backup did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BackupDone {
    /// Records written.
    pub records: u64,
    /// Distinct files.
    pub media: u64,
    /// Bytes of new chunks uploaded.
    pub uploaded: u64,
    /// Plaintext bytes over every stream.
    pub plaintext: u64,
}

/// What a restore put back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RestoreSummary {
    /// Chats.
    pub chats: u32,
    /// Messages.
    pub messages: u32,
    /// The account was recovered on this device (it had none).
    pub account_recovered: bool,
}

/// The transfer to a new phone, as the screens show it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TransferState {
    /// None.
    #[default]
    Idle,
    /// The new phone waits for the old one: the code to show (as a QR code).
    Waiting {
        /// The code's text.
        code: String,
    },
    /// Both phones show these six digits; the new phone's user says whether they match.
    Compare {
        /// The digits.
        digits: u32,
    },
    /// The backup is on its way, or being put back.
    Moving,
    /// Done: what came over.
    Done(RestoreSummary),
    /// It stopped, in words. Nothing was changed on the new phone.
    Failed(String),
}

pub(crate) fn refused(said: &str) -> CoreError {
    CoreError::Refused(said.to_owned())
}

/// A run's failure, in the words the screens show.
fn explain(e: &RunError) -> CoreError {
    refused(match e {
        RunError::Store(StoreError::Full) => {
            "Your backup space is full. Plus has more room, and nothing already backed up is removed."
        }
        RunError::Store(StoreError::PassVerification) => {
            "Songbird couldn’t verify the backup service. Check for an app update before trying again."
        }
        RunError::Store(StoreError::PassRefused) => {
            "Songbird couldn’t authorize this backup. Try again on your main phone."
        }
        RunError::Store(StoreError::Unauthorized) => {
            "The backup place refused this device. Check the account details and try again."
        }
        RunError::Store(StoreError::NotFound) | RunError::Empty => {
            "There's no backup there for this recovery key."
        }
        RunError::Store(StoreError::Unavailable { .. } | StoreError::Io(_)) => {
            "Couldn't reach the backup place. Check your connection and try again."
        }
        RunError::Store(StoreError::Conflict { .. }) => {
            "Another device changed the backup at the same time. Try again."
        }
        RunError::Store(StoreError::Throttled { .. }) => {
            "Too many tries. Wait a moment and try again."
        }
        RunError::Format(songbird_backup_format::Error::TooNew) => {
            "This backup was made by a newer Songbird. Update Songbird, then try again."
        }
        RunError::Format(
            songbird_backup_format::Error::Rollback | songbird_backup_format::Error::Fork,
        )
        | RunError::Lost => {
            "The backup there is older than one this device made. Nothing was changed."
        }
        RunError::Format(_) => "This backup looks damaged, so nothing was restored.",
        _ => "The backup stopped. Try again.",
    })
}

pub(crate) fn options() -> Options {
    Options {
        concurrency: CONCURRENCY,
        app_version: env!("CARGO_PKG_VERSION").into(),
        platform: if cfg!(target_os = "ios") {
            Platform::Ios
        } else if cfg!(target_os = "android") {
            Platform::Android
        } else if cfg!(target_os = "macos") {
            Platform::Macos
        } else if cfg!(target_os = "windows") {
            Platform::Windows
        } else {
            Platform::Linux
        },
        now_ms: wire::now_ms(),
    }
}

/// Checks a configuration's addresses before anything is kept or reached.
fn validate(c: &BackupConfig) -> Result<(), CoreError> {
    let web = |u: &str| {
        let u = u.trim();
        u.starts_with("https://")
            || u.strip_prefix("http://").is_some_and(|rest| {
                songbird_backup_storage::http::plain_http_allowed(
                    rest.split('/').next().unwrap_or_default(),
                )
            })
    };
    match c.destination {
        BackupDestination::Nextcloud if !web(&c.nextcloud.url) => Err(CoreError::Invalid(
            "the server address should start with https://",
        )),
        BackupDestination::S3 if !web(&c.s3.endpoint) => Err(CoreError::Invalid(
            "the endpoint should look like https://s3.example.com",
        )),
        BackupDestination::S3 if c.s3.bucket.trim().is_empty() => {
            Err(CoreError::Invalid("give the bucket's name"))
        }
        d if !d.available() => Err(CoreError::Invalid(
            "backups can't go there yet: Songbird needs its own sign-in with it first",
        )),
        _ => match c.second {
            Some(d) if d == c.destination => {
                Err(CoreError::Invalid("that's already your main destination"))
            }
            Some(BackupDestination::Server | BackupDestination::Folder) | None => Ok(()),
            Some(_) => Err(CoreError::Invalid(
                "a second copy goes to Songbird's servers or a folder on this device",
            )),
        },
    }
}

// ---------------------------------------------------------------------- the stores

/// The core's HTTP client as the backup stores' (S3, `WebDAV` and the vault speak through it).
struct StoreHttp(crate::http::Http);

#[async_trait::async_trait]
impl songbird_backup_storage::http::Http for StoreHttp {
    async fn send(
        &self,
        req: songbird_backup_storage::http::Request,
    ) -> Result<songbird_backup_storage::http::Response, StoreError> {
        // A chunk is at most a few MiB: a minute, and its body's time on a slow link.
        let deadline = Duration::from_secs(60) + crate::net::api_deadline(req.body.len());
        let mut r = crate::http::Request::new(&req.method, req.url);
        for (k, v) in req.headers {
            // The body below carries its own length.
            if !k.eq_ignore_ascii_case("content-length") {
                r = r.header(&k, v);
            }
        }
        if !req.body.is_empty() || matches!(req.method.as_str(), "PUT" | "POST") {
            r = r.body(req.body);
        }
        let resp = self
            .0
            .send(r, deadline)
            .await
            .map_err(|e| StoreError::Io(std::io::Error::other(e.to_string())))?;
        Ok(songbird_backup_storage::http::Response {
            status: resp.status,
            headers: resp.headers,
            body: resp.body,
        })
    }
}

/// Day passes and creation tokens for the vault, asked as this account (`tokens.rs`).
struct CorePasses {
    net: CoreNet,
    actor: Actor,
}

fn pass_error(e: &CoreError) -> StoreError {
    match e {
        CoreError::Messenger(songbird_app_core::Error::Server(429)) => StoreError::Throttled {
            retry_after_ms: 60_000,
        },
        CoreError::Messenger(songbird_app_core::Error::Network) => {
            StoreError::Io(std::io::Error::other("network"))
        }
        CoreError::Messenger(songbird_app_core::Error::Server(401 | 403)) => {
            StoreError::PassRefused
        }
        CoreError::Messenger(songbird_app_core::Error::Server(status)) => {
            StoreError::Unavailable { status: *status }
        }
        CoreError::Refused(_) => StoreError::PassVerification,
        _ => StoreError::Unavailable { status: 0 },
    }
}

#[async_trait::async_trait]
impl Passes for CorePasses {
    async fn day_pass(&self, day: u32) -> Result<serde_json::Value, StoreError> {
        crate::tokens::day_pass(&self.net, &self.actor, day)
            .await
            .map_err(|e| pass_error(&e))
    }

    async fn creation(&self) -> Result<serde_json::Value, StoreError> {
        crate::tokens::creation_token(&self.net, &self.actor)
            .await
            .map_err(|e| pass_error(&e))
    }
}

/// A short name for one recovery key's backups (the first 8 bytes of its vault ID, hex).
fn short_id(keys: &BackupKeys) -> String {
    wire::hex(keys.vault_id.get(..8).unwrap_or_default())
}

/// The store for `config`'s destination under `keys`. `session`: this account's, for the
/// vault's passes (a restore on a new device reads without them).
fn store_for(
    shared: &Shared,
    session: Option<&Session>,
    config: &BackupConfig,
    keys: &BackupKeys,
) -> Result<Arc<dyn BackupStore>, CoreError> {
    let http: Arc<dyn songbird_backup_storage::http::Http> =
        Arc::new(StoreHttp(crate::core::http_for(shared, shared.endpoint())?));
    match config.destination {
        BackupDestination::Server => {
            let passes = session.map(|s| -> Arc<dyn Passes> {
                Arc::new(CorePasses {
                    net: s.net.clone(),
                    actor: s.actor.clone(),
                })
            });
            Ok(Arc::new(VaultStore::new(
                http,
                shared.endpoint().api.clone(),
                keys,
                passes,
            )))
        }
        BackupDestination::Folder => {
            let base = if config.folder.trim().is_empty() {
                shared.data_dir().join("backups")
            } else {
                PathBuf::from(config.folder.trim())
            };
            Ok(Arc::new(LocalStore::new(base.join(short_id(keys)))))
        }
        BackupDestination::Nextcloud => Ok(Arc::new(
            WebDavStore::new(
                http,
                &WebDavConfig {
                    url: format!(
                        "{}/{}",
                        config.nextcloud.url.trim().trim_end_matches('/'),
                        &wire::hex(&keys.vault_id)[..16]
                    ),
                    user: config.nextcloud.user.clone(),
                    password: Zeroizing::new(config.nextcloud.password.clone()),
                },
            )
            .map_err(|_| CoreError::Invalid("the server address should start with https://"))?,
        )),
        BackupDestination::S3 => Ok(Arc::new(
            S3Store::new(
                http,
                S3Config {
                    endpoint: config.s3.endpoint.trim().trim_end_matches('/').to_owned(),
                    bucket: config.s3.bucket.trim().to_owned(),
                    region: if config.s3.region.trim().is_empty() {
                        "us-east-1".into()
                    } else {
                        config.s3.region.trim().to_owned()
                    },
                    access_key: Zeroizing::new(config.s3.access_key.clone()),
                    secret_key: Zeroizing::new(config.s3.secret_key.clone()),
                    prefix: format!("songbird/{}/", &wire::hex(&keys.vault_id)[..16]),
                },
            )
            .map_err(|_| {
                CoreError::Invalid("the endpoint should look like https://s3.example.com")
            })?,
        )),
        other => Err(refused(other.unavailable_reason().unwrap_or_default())),
    }
}

/// Where the rollback state of a backup at `dest` is kept: per recovery key and destination,
/// since each destination's backup has its own generations.
fn seen_key(keys: &BackupKeys, dest: BackupDestination) -> String {
    format!("{}/{dest:?}", wire::hex(&keys.vault_id))
}

async fn seen(actor: &Actor, keys: &BackupKeys, dest: BackupDestination) -> Option<Seen> {
    let k = seen_key(keys, dest);
    actor
        .with(move |m| {
            let all: HashMap<String, (u64, String)> =
                kv::get_or_default(&m.store, kv::key::BACKUP_SEEN);
            let (generation, hash) = all.get(&k)?.clone();
            Some(Seen {
                generation,
                hash: wire::unhex_array(&hash)?,
            })
        })
        .await
        .ok()
        .flatten()
}

async fn save_seen(actor: &Actor, keys: &BackupKeys, dest: BackupDestination, s: Option<Seen>) {
    let k = seen_key(keys, dest);
    let _ = actor
        .with(move |m| {
            let mut all: HashMap<String, (u64, String)> =
                kv::get_or_default(&m.store, kv::key::BACKUP_SEEN);
            match s {
                Some(s) => {
                    all.insert(k, (s.generation, wire::hex(&s.hash)));
                }
                None => {
                    all.remove(&k);
                }
            }
            kv::put(&m.store, kv::key::BACKUP_SEEN, &all)
        })
        .await;
}

// ---------------------------------------------------------------------- what a backup holds

/// Everything a backup writes: the records gathered on the actor, and app-core's store, read
/// on the backup's own thread from a second connection.
pub(crate) struct Snapshot {
    pub(crate) records: Vec<Rec>,
    /// The store's file and key.
    pub(crate) core: Option<(PathBuf, Zeroizing<[u8; 32]>)>,
    /// Each chat's list state and title: (title, archived, pinned, muted until).
    pub(crate) chats: HashMap<[u8; 16], (String, bool, bool, u64)>,
    pub(crate) media: bool,
    /// Records in all, for the progress bar.
    pub(crate) total: u32,
}

/// Gathers the account's records (PROTOCOL §11.5's order up to the chats).
async fn snapshot(shared: &Shared, session: &Session, media: bool) -> Result<Snapshot, CoreError> {
    // Edits not yet synced go first, so the backup and the account's records agree.
    // A snapshot can be the first reader of another device's changes while
    // delivery is parked. Once merged, the next sync won't report those keys.
    // Apply them before reading the profile or exporting the account state.
    match session.records.sync().await {
        Ok(keys) if !keys.is_empty() => {
            crate::services::apply_synced(
                &session.actor,
                &session.records,
                &session.net,
                &shared.views,
                &keys,
            )
            .await;
        }
        Ok(_) => {}
        Err(e) => log::info!("the records didn't sync before a backup: {e}"),
    }
    let vault = shared.vault().ok_or(CoreError::NotReady)?;
    let account = shared.account_now().ok_or(CoreError::NoAccount)?;
    let me = shared.views.profile.get();
    // The record types zero themselves on drop, so they're filled in, not built with `..`.
    let mut acct = schema::Account::default();
    acct.account_id = account.id.to_vec();
    acct.identity_seed = vault
        .get(item::IDENTITY_SEED)
        .map(|s| s.to_vec())
        .unwrap_or_default();
    acct.storage_key = session
        .records
        .storage_key()
        .await
        .map(|k| k.to_vec())
        .unwrap_or_default();
    acct.username = me.username.clone().unwrap_or_default();
    acct.server_name = shared.endpoint().api_name.clone();
    let mut records = vec![Rec::Account(acct)];
    records.push(Rec::Profile(schema::Profile {
        name: me.name.clone(),
        about: me.about.clone(),
        status_text: me
            .status
            .as_ref()
            .map(|s| s.text.clone())
            .unwrap_or_default(),
        ..schema::Profile::default()
    }));
    for (k, v) in session.records.under("") {
        records.push(Rec::Setting(schema::Setting {
            key: k,
            value: v.into_bytes(),
        }));
    }
    let device: HashMap<String, String> = session
        .actor
        .with(|m| kv::get_or_default(&m.store, kv::key::DEVICE_SETTINGS))
        .await?;
    let mut device: Vec<_> = device.into_iter().collect();
    device.sort();
    for (k, v) in device {
        records.push(Rec::Setting(schema::Setting {
            key: format!("d/{k}"),
            value: v.into_bytes(),
        }));
    }
    let chats = shared
        .views
        .chats
        .get()
        .into_iter()
        .map(|c| {
            (
                c.id,
                (
                    c.title,
                    c.state.archived,
                    c.state.pinned,
                    c.state.muted_until,
                ),
            )
        })
        .collect();
    let kept = session
        .actor
        .with(|m| m.store.backup_count().unwrap_or(0))
        .await?;
    let store_key = vault
        .get_array::<32>(item::STORE_KEY)
        .ok_or(CoreError::NotReady)?;
    let total = u32::try_from(records.len())
        .unwrap_or(u32::MAX)
        .saturating_add(kept);
    Ok(Snapshot {
        records,
        core: Some((shared.store_path(), store_key)),
        chats,
        media,
        total,
    })
}

fn core_status(s: songbird_app_core::store::Status) -> schema::MessageStatus {
    use songbird_app_core::store::Status as S;
    match s {
        S::Failed => schema::MessageStatus::Failed,
        S::Sending => schema::MessageStatus::Unknown,
        S::Sent => schema::MessageStatus::Sent,
        S::Delivered => schema::MessageStatus::Delivered,
        S::Read | S::Played => schema::MessageStatus::Read,
    }
}

fn status_of(s: i32) -> songbird_app_core::store::Status {
    use songbird_app_core::store::Status as S;
    match schema::MessageStatus::try_from(s) {
        Ok(schema::MessageStatus::Sent) => S::Sent,
        Ok(schema::MessageStatus::Delivered | schema::MessageStatus::Received) => S::Delivered,
        Ok(schema::MessageStatus::Read) => S::Read,
        // A send that never finished is put back failed, so the user can see and retry it.
        _ => S::Failed,
    }
}

/// Feeds a snapshot to the writer, counting records for the progress bar: the records, then
/// every chat app-core keeps, then every message with its files.
pub(crate) fn write_all(
    w: &mut songbird_backup_format::writer::Writer<'_, run::ChannelSinkHandle>,
    snap: Snapshot,
    done: &AtomicU32,
) -> Result<(), songbird_backup_format::Error> {
    let store_error = |what: &str| songbird_backup_format::Error::Store(what.into());
    let mut n = 0u32;
    let mut count = || {
        n = n.saturating_add(1);
        done.store(n, Ordering::Relaxed);
    };
    for r in snap.records {
        w.record(r)?;
        count();
    }
    let core = snap
        .core
        .as_ref()
        .map(|(path, key)| {
            songbird_app_core::store::Store::open(path, key).map_err(|_| store_error("messages"))
        })
        .transpose()?;
    let Some(st) = core else {
        return Ok(());
    };
    // Everyone this device can show by name, so a restored or linked device can too.
    for c in contacts_of(&st).map_err(|_| store_error("contacts"))? {
        w.record(Rec::Contact(c))?;
        count();
    }
    for (id, group) in st.backup_chats().map_err(|_| store_error("chats"))? {
        let state = snap.chats.get(&id);
        w.record(Rec::Chat(schema::Chat {
            chat_id: id.to_vec(),
            kind: if group {
                schema::ChatKind::Group
            } else {
                schema::ChatKind::Direct
            }
            .into(),
            title: state.map(|s| s.0.clone()).unwrap_or_default(),
            archived: state.is_some_and(|s| s.1),
            pinned: state.is_some_and(|s| s.2),
            muted_until_ms: state.map_or(0, |s| s.3),
            // Not a message request when it comes back.
            accepted: !group && st.is_accepted(&id).unwrap_or(false),
            ..schema::Chat::default()
        }))?;
        count();
    }
    let mut failed = None;
    let r = st.backup_messages(|k| {
        let mut refs = Vec::new();
        if snap.media {
            let pointers = songbird_app_core::messenger::attachments_of(&k.row.content);
            for idx in &k.files {
                let Ok(Some(bytes)) = st.file(&k.row.author, &k.row.id, *idx) else {
                    continue;
                };
                let p = usize::try_from(*idx).ok().and_then(|i| pointers.get(i));
                let meta = schema::Media {
                    mime: p.map(|p| p.content_type.clone()).unwrap_or_default(),
                    file_name: p.map(|p| p.file_name.clone()).unwrap_or_default(),
                    width: p.map_or(0, |p| p.width),
                    height: p.map_or(0, |p| p.height),
                    duration_ms: p.map_or(0, |p| p.duration_ms),
                    ..schema::Media::default()
                };
                match w.media(meta, &mut bytes.as_slice()) {
                    Ok(r) => refs.push(r.to_vec()),
                    Err(e) => {
                        failed = Some(e);
                        return Err(songbird_app_core::Error::Storage);
                    }
                }
            }
        }
        let rec = Rec::Message(schema::Message {
            poll: snapshot_poll(&st, &k.row)?,
            chat_id: k.row.chat.to_vec(),
            message_id: k.row.id.to_vec(),
            sender: k.row.author.to_vec(),
            sent_ms: k.row.sent_ms,
            received_ms: k.row.stored_ms,
            content: k.row.content,
            media: refs,
            status: core_status(k.row.status).into(),
            starred: false,
        });
        if let Err(e) = w.record(rec) {
            failed = Some(e);
            return Err(songbird_app_core::Error::Storage);
        }
        count();
        Ok(())
    });
    if let Some(e) = failed {
        return Err(e);
    }
    r.map_err(|_| store_error("messages"))
}

fn snapshot_poll(
    st: &songbird_app_core::store::Store,
    row: &songbird_app_core::store::MessageRow,
) -> songbird_app_core::Result<Option<schema::PollState>> {
    if songbird_app_core::messenger::poll_in(&row.content).is_none() {
        return Ok(None);
    }
    let heads = st.poll_heads(&row.author, &row.id)?;
    let mut votes = st.votes(&row.author, &row.id)?;
    votes.sort_unstable_by_key(|v| v.0);
    Ok(Some(schema::PollState {
        votes: votes
            .into_iter()
            .map(|(voter, counter, options)| schema::PollVote {
                voter: voter.to_vec(),
                counter,
                options,
            })
            .collect(),
        closed: heads.is_some(),
        heads: heads
            .unwrap_or_default()
            .into_iter()
            .map(|(voter, counter)| schema::PollVote {
                voter: voter.to_vec(),
                counter,
                options: Vec::new(),
            })
            .collect(),
    }))
}

// A history transfer can race the live stream. Merge by voter counter and
// keep the first closure. Bind the snapshot to the exact retained message.
fn merge_poll(
    st: &songbird_app_core::store::Store,
    row: &schema::Message,
    chat: [u8; 16],
    author: [u8; 16],
    id: [u8; 16],
) -> songbird_app_core::Result<()> {
    use songbird_content::validate::{MAX_MEMBERS, MAX_POLL_OPTIONS};
    let Some(state) = &row.poll else {
        return Ok(());
    };
    if state.votes.len() > MAX_MEMBERS
        || state.heads.len() > MAX_MEMBERS
        || (!state.closed && !state.heads.is_empty())
        || st
            .message(&author, &id)?
            .is_none_or(|m| m.chat != chat || m.content != row.content)
    {
        return Ok(());
    }
    let Some(poll) = songbird_app_core::messenger::poll_in(&row.content) else {
        return Ok(());
    };
    let mut seen = std::collections::HashSet::new();
    let mut parse = |v: &schema::PollVote| {
        let voter = <[u8; 16]>::try_from(v.voter.as_slice()).ok()?;
        (v.counter > 0 && i64::try_from(v.counter).is_ok() && seen.insert(voter))
            .then_some((voter, v.counter))
    };
    let Some(heads) = state
        .heads
        .iter()
        .map(&mut parse)
        .collect::<Option<Vec<_>>>()
    else {
        return Ok(());
    };
    seen.clear();
    let mut ballots = Vec::new();
    for v in &state.votes {
        let Ok(voter) = <[u8; 16]>::try_from(v.voter.as_slice()) else {
            return Ok(());
        };
        let mut options = std::collections::HashSet::new();
        if v.counter == 0
            || i64::try_from(v.counter).is_err()
            || !seen.insert(voter)
            || v.options.len() > MAX_POLL_OPTIONS
            || (!poll.multiple_choice && v.options.len() > 1)
            || !v.options.iter().all(|o| {
                usize::try_from(*o).is_ok_and(|i| i < poll.options.len()) && options.insert(o)
            })
        {
            return Ok(());
        }
        ballots.push((voter, v));
    }
    let existing = st.poll_heads(&author, &id)?;
    for (voter, v) in ballots {
        if existing
            .as_ref()
            .is_none_or(|h| h.contains(&(voter, v.counter)))
        {
            st.put_vote(&author, &id, &voter, v.counter, &v.options)?;
        }
    }
    if state.closed {
        st.close_poll(&author, &id, &heads)?;
    }
    Ok(())
}

/// A contact record for every account whose profile key this device holds, with what it last
/// opened of their profile.
fn contacts_of(
    st: &songbird_app_core::store::Store,
) -> songbird_app_core::Result<Vec<schema::Contact>> {
    let names: crate::profile::Names = kv::get_or_default(st, kv::key::NAMES);
    let mut out = Vec::new();
    for (account, key) in st.profile_keys()? {
        let known = names.get(&wire::hex(&account));
        let (avatar_id, avatar_key) = known.and_then(|k| k.avatar.clone()).unwrap_or_default();
        out.push(schema::Contact {
            contact_id: account.to_vec(),
            account_id: account.to_vec(),
            name: String::new(),
            notes: String::new(),
            buddy_groups: Vec::new(),
            identity_key: Vec::new(),
            verified: false,
            profile_key: key.to_vec(),
            profile_name: known.map(|k| k.name.clone()).unwrap_or_default(),
            username: known.map(|k| k.username.clone()).unwrap_or_default(),
            avatar_id,
            avatar_key,
        });
    }
    Ok(out)
}

/// Keeps the profile keys and names a backup or the phone's history carries, without
/// overwriting what this device learnt itself; answers the accounts whose key it kept, whose
/// profiles are fetched afresh.
fn import_contacts(
    st: &songbird_app_core::store::Store,
    records: &[Rec],
) -> songbird_app_core::Result<Vec<[u8; 16]>> {
    let mut names: crate::profile::Names = kv::get_or_default(st, kv::key::NAMES);
    let mut fresh = Vec::new();
    let mut changed = false;
    for r in records {
        let Rec::Contact(c) = r else { continue };
        let Ok(account) = <[u8; 16]>::try_from(c.account_id.as_slice()) else {
            continue;
        };
        if let Ok(key) = <[u8; 32]>::try_from(c.profile_key.as_slice()) {
            let key = Zeroizing::new(key);
            if st.adopt_profile_key(&account, &key)? {
                fresh.push(account);
            }
        }
        let entry = names.entry(wire::hex(&account)).or_default();
        // Bounded as a fetched profile is: one name, one photo reference.
        let name: String = c
            .profile_name
            .trim()
            .chars()
            .take(crate::profile::MAX_NAME_CHARS)
            .collect();
        if entry.name.is_empty() && !name.is_empty() {
            entry.name = name;
            changed = true;
        }
        if entry.username.is_empty() && !c.username.is_empty() && c.username.len() <= 64 {
            entry.username.clone_from(&c.username);
            changed = true;
        }
        if entry.avatar.is_none() && c.avatar_id.len() == 32 && c.avatar_key.len() == 32 {
            entry.avatar = Some((c.avatar_id.clone(), c.avatar_key.clone()));
            changed = true;
        }
    }
    if changed {
        kv::put(st, kv::key::NAMES, &names).map_err(|_| songbird_app_core::Error::Storage)?;
    }
    Ok(fresh)
}

/// A verified backup, read whole.
pub(crate) struct Restored {
    pub(crate) records: Vec<Rec>,
    pub(crate) media: HashMap<[u8; 32], Zeroizing<Vec<u8>>>,
}

impl Restored {
    fn account(&self) -> Option<&schema::Account> {
        self.records.iter().find_map(|r| match r {
            Rec::Account(a) => Some(a),
            _ => None,
        })
    }

    fn count(&self, f: impl Fn(&Rec) -> bool) -> u32 {
        u32::try_from(self.records.iter().filter(|r| f(r)).count()).unwrap_or(u32::MAX)
    }
}

/// Every media file of a verified backup, by reference.
fn media_of(
    b: &Backup<'_>,
) -> Result<HashMap<[u8; 32], Zeroizing<Vec<u8>>>, songbird_backup_format::Error> {
    use std::io::Read as _;
    let mut out = HashMap::new();
    for blob in b.blobs() {
        let (r, bytes) = blob?;
        out.insert(r, Zeroizing::new(bytes.to_vec()));
    }
    for r in b.media_streams() {
        if let Some(mut s) = b.media(&r) {
            let mut v = Zeroizing::new(Vec::new());
            s.read_to_end(&mut v)?;
            s.finish()?;
            out.insert(r, v);
        }
    }
    Ok(out)
}

/// Downloads and verifies the backup `keys` open at `store`; nothing is applied.
pub(crate) async fn fetch(
    store: Arc<dyn BackupStore>,
    keys: Arc<BackupKeys>,
    previous: Option<Seen>,
) -> Result<(Restored, Seen), RunError> {
    let r = run::restore(
        store,
        Arc::clone(&keys),
        previous,
        MemoryStaging::default(),
        CONCURRENCY,
    )
    .await?;
    let b = Backup::new(&keys, &r.opened.manifest, &r.staging);
    let records = b
        .records()
        .map(|x| x.map(|r| r.body))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect();
    let media = media_of(&b)?;
    Ok((Restored { records, media }, r.opened.seen()))
}

/// Writes restored chats, messages and their files into app-core's store. One message the
/// store refuses (a timer, view-once) is skipped, not fatal.
pub(crate) fn import_into(
    st: &mut songbird_app_core::store::Store,
    records: &[Rec],
    media: &HashMap<[u8; 32], Zeroizing<Vec<u8>>>,
) -> songbird_app_core::Result<Vec<[u8; 16]>> {
    let fresh = import_contacts(st, records)?;
    for r in records {
        if let Rec::Chat(c) = r
            && let Ok(id) = <[u8; 16]>::try_from(c.chat_id.as_slice())
        {
            st.restore_chat(&id, c.kind == i32::from(schema::ChatKind::Group))?;
            if c.accepted {
                st.set_accepted(&id)?;
            }
        }
    }
    for r in records {
        let Rec::Message(m) = r else { continue };
        let (Ok(chat), Ok(author), Ok(id)) = (
            <[u8; 16]>::try_from(m.chat_id.as_slice()),
            <[u8; 16]>::try_from(m.sender.as_slice()),
            <[u8; 16]>::try_from(m.message_id.as_slice()),
        ) else {
            continue;
        };
        match st.restore_message(
            &chat,
            &author,
            &m.content,
            m.received_ms,
            status_of(m.status),
        ) {
            Ok(_) => merge_poll(st, m, chat, author, id)?,
            Err(songbird_app_core::Error::Malformed) => continue,
            Err(e) => return Err(e),
        }
        for (idx, r) in m.media.iter().enumerate() {
            let (Ok(r), Ok(idx)) = (<[u8; 32]>::try_from(r.as_slice()), u32::try_from(idx)) else {
                continue;
            };
            if let Some(bytes) = media.get(&r) {
                st.put_file(&author, &id, idx, bytes)?;
            }
        }
    }
    Ok(fresh)
}

/// Fetches the profiles of accounts whose keys a restore or the history brought, one after
/// another (the screens are told every few), so each shows with their current name and photo
/// without anyone writing again.
pub(crate) fn refresh_profiles(
    handle: &tokio::runtime::Handle,
    actor: &Actor,
    net: &CoreNet,
    views: &Arc<crate::views::Views>,
    accounts: Vec<[u8; 16]>,
) {
    if accounts.is_empty() {
        return;
    }
    let (actor, net, views) = (actor.clone(), net.clone(), Arc::clone(views));
    handle.spawn(async move {
        for (n, account) in accounts.into_iter().enumerate() {
            crate::profile::refresh(&actor, &net, account).await;
            if n % 8 == 7 {
                views.touch();
            }
        }
        views.touch();
    });
}

// ---------------------------------------------------------------------- account recovery

/// A recovery token for `account` and the device it names (`POST /v1/account/recover/token`).
async fn recovery_token(
    api: &crate::net::Api,
    account: &[u8; 16],
) -> Result<([u8; 32], [u8; 16]), CoreError> {
    let body = serde_json::json!({ "account": wire::hex(account) })
        .to_string()
        .into_bytes();
    let r = api
        .unsigned(
            "POST",
            "/v1/account/recover/token",
            Some(("application/json", body)),
            crate::net::api_deadline(0),
        )
        .await
        .map_err(|_| CoreError::Messenger(songbird_app_core::Error::Network))?;
    if r.status != 200 {
        return Err(crate::answers::explain(r.status, &r.body));
    }
    token_and_device(&r.body).ok_or_else(|| refused("The server's answer was incomplete."))
}

/// `{"token": hex, "device": hex}`, as the recovery and hand-over tokens come.
fn token_and_device(body: &[u8]) -> Option<([u8; 32], [u8; 16])> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    let token = v.get("token")?.as_str().and_then(wire::unhex_array::<32>)?;
    let device = v
        .get("device")?
        .as_str()
        .and_then(wire::unhex_array::<16>)?;
    Some((token, device))
}

/// On a device with no account: makes it the account's main phone again with the backup's
/// account identity key (PROTOCOL §4.11), with `handover` from the old phone (a transfer) or
/// the account's PIN if it has one. Keeps the account in the vault and opens its session under
/// the backup's record store key.
async fn recover(
    shared: &Arc<Shared>,
    a: &schema::Account,
    handover: Option<([u8; 32], [u8; 16])>,
    pin: Option<String>,
) -> Result<Account, CoreError> {
    use songbird_keys::xeddsa::Signer as XSigner;
    use songbird_proto::devices::{
        Factor, LINK_AUTH_CONTEXT, LINK_IDENTITY_CONTEXT, LinkRequest, RECOVER_CONTEXT,
        RecoverRequest, link_transcript,
    };
    let damaged = || refused("The backup's account is damaged.");
    let account: [u8; 16] = a.account_id.as_slice().try_into().map_err(|_| damaged())?;
    let seed: Zeroizing<[u8; 32]> = Zeroizing::new(
        a.identity_seed
            .as_slice()
            .try_into()
            .map_err(|_| refused("This backup was made on a linked device: restore it on the account's main phone, or link this device instead."))?,
    );
    let endpoint = shared.endpoint().clone();
    if !a.server_name.is_empty() && a.server_name != endpoint.api_name {
        return Err(refused(
            "This backup's account is on another Songbird server.",
        ));
    }
    let api = shared.unsigned_api()?;
    let network = || CoreError::Messenger(songbird_app_core::Error::Network);
    let (token, device) = match handover {
        Some(h) => h,
        None => recovery_token(&api, &account).await?,
    };
    let auth_seed = Zeroizing::new(wire::random::<32>());
    let ident_seed = Zeroizing::new(wire::random::<32>());
    let no_key = || refused("This device couldn't make a key.");
    let auth = wire::ed25519(&auth_seed).ok_or_else(no_key)?;
    let account_key = wire::ed25519(&seed).ok_or_else(damaged)?;
    let ident = XSigner::new(&ident_seed);
    let mut identity_key = [0u8; 33];
    identity_key[0] = 0x05;
    identity_key[1..].copy_from_slice(&ident.public());
    let mut link = LinkRequest {
        token,
        device: songbird_types::DeviceId::from_bytes(device),
        auth_key: wire::public(&auth).ok_or_else(no_key)?,
        identity_key,
        auth_sig: [0; 64],
        identity_sig: [0; 64],
        confirm: [0; 32],
        factor: pin
            .filter(|p| !p.trim().is_empty())
            .map_or(Factor::None, |p| Factor::Pin(p.trim().to_owned())),
    };
    let tr = |c: &[u8], l: &LinkRequest| {
        link_transcript(
            c,
            &endpoint.api_name,
            &l.token,
            &l.device,
            &l.auth_key,
            &l.identity_key,
        )
        .map_err(|_| refused("The server's name is too long."))
    };
    let sig = auth.sign(&tr(LINK_AUTH_CONTEXT, &link)?);
    link.auth_sig.copy_from_slice(sig.as_ref());
    link.identity_sig = ident.sign(&tr(LINK_IDENTITY_CONTEXT, &link)?, &wire::random());
    let mut account_sig = [0u8; 64];
    account_sig.copy_from_slice(account_key.sign(&tr(RECOVER_CONTEXT, &link)?).as_ref());
    let body = RecoverRequest {
        account: songbird_types::AccountId::from_bytes(account),
        account_sig,
        link,
    }
    .encode();
    let r = api
        .unsigned(
            "POST",
            "/v1/account/recover",
            Some(("application/octet-stream", body)),
            crate::net::api_deadline(0),
        )
        .await
        .map_err(|_| network())?;
    if r.status == 403 && r.body.windows(6).any(|w| w == b"factor") {
        return Err(refused("This account has a PIN. Enter it to restore."));
    }
    if !(200..300).contains(&r.status) {
        return Err(crate::answers::explain(r.status, &r.body));
    }
    let storage_key = <[u8; 32]>::try_from(a.storage_key.as_slice()).ok();
    let found = Account {
        id: account,
        device,
    };
    crate::core::keep_recovered(shared, found, &seed, &auth_seed, &ident_seed, storage_key).await?;
    Ok(found)
}

/// Puts a verified backup back: recovers the account on a device that has none, then the
/// records the server doesn't already hold, the device's own settings, and every chat,
/// message and file. Restoring history cannot grant private group membership.
#[allow(clippy::too_many_lines, reason = "a restore's steps, in their order")]
async fn apply(
    shared: &Arc<Shared>,
    restored: Restored,
    handover: Option<([u8; 32], [u8; 16])>,
    pin: Option<String>,
) -> Result<RestoreSummary, CoreError> {
    let mut summary = RestoreSummary {
        chats: restored.count(|r| matches!(r, Rec::Chat(_))),
        messages: restored.count(|r| matches!(r, Rec::Message(_))),
        account_recovered: false,
    };
    match (shared.account_now(), restored.account()) {
        (None, Some(a)) => {
            recover(shared, a, handover, pin).await?;
            summary.account_recovered = true;
        }
        (None, None) => {
            return Err(refused(
                "This backup has no account in it. Create an account first, then restore.",
            ));
        }
        (Some(mine), Some(a)) if a.account_id.as_slice() != mine.id.as_slice() => {
            return Err(refused("This backup is another account's."));
        }
        (Some(_), _) => {}
    }
    let session = shared.current_session().ok_or(CoreError::NoAccount)?;
    // The account's records first, so a restored setting never overwrites a newer one.
    let mut keys = match session.records.sync().await {
        Ok(changed) => changed,
        Err(e) => {
            log::info!("the records couldn't be read before a restore: {e}");
            Vec::new()
        }
    };
    // A recovered account starts from nothing here: everything its records hold is applied.
    if summary.account_recovered {
        keys.extend(session.records.under("").into_iter().map(|(k, _)| k));
    }
    let mut edits = Vec::new();
    let mut device = Vec::new();
    for r in &restored.records {
        if let Rec::Setting(s) = r {
            let value = String::from_utf8_lossy(&s.value).into_owned();
            if let Some(name) = s.key.strip_prefix("d/") {
                device.push((name.to_owned(), value));
            } else if session.records.get(&s.key).is_none() {
                edits.push((s.key.clone(), Some(value)));
            }
        }
    }
    keys.extend(edits.iter().map(|(k, _)| k.clone()));
    if !device.is_empty() {
        keys.push("s/".to_owned()); // the settings are read again with the device's own
    }
    if !edits.is_empty() {
        session.records.put_many(edits);
    }
    if summary.account_recovered && !device.is_empty() {
        session
            .actor
            .with(move |m| {
                let mut kept: HashMap<String, String> =
                    kv::get_or_default(&m.store, kv::key::DEVICE_SETTINGS);
                kept.extend(device);
                kv::put(&m.store, kv::key::DEVICE_SETTINGS, &kept)
            })
            .await??;
    }
    // The profile, when the records didn't bring one (a backup from before they were synced).
    if summary.account_recovered
        && session
            .records
            .get(crate::profile::RECORD_PROFILE)
            .is_none()
        && let Some(p) = restored.records.iter().find_map(|r| match r {
            Rec::Profile(p) => Some(p.clone()),
            _ => None,
        })
    {
        let mut me = shared.views.profile.get();
        me.name = p.name;
        me.about = p.about;
        let profile = me.clone();
        session
            .actor
            .with(move |m| kv::put(&m.store, kv::key::PROFILE, &profile))
            .await??;
        shared.views.profile.set(me);
    }
    let Restored { records, media } = restored;
    let fresh = session
        .actor
        .with(move |m| import_into(&mut m.store, &records, &media))
        .await?
        .map_err(|_| refused("Your messages couldn't be written on this device."))?;
    refresh_profiles(
        &shared.handle,
        &session.actor,
        &session.net,
        &shared.views,
        fresh,
    );
    // A copy of history grants no membership. Only a verified Welcome can join.
    crate::services::apply_synced(
        &session.actor,
        &session.records,
        &session.net,
        &shared.views,
        &keys,
    )
    .await;
    crate::groups::sync(&session.actor).await;
    shared.views.touch();
    Ok(summary)
}

// ---------------------------------------------------------------------- runs

/// What a backup stopped by `stop_backup` answers.
const STOPPED: &str = "The backup was stopped before it finished. Your last backup is still there.";

/// Aborts its task when dropped.
struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Backs up to the configured destination now; `status` shows it going.
async fn run_backup(shared: &Arc<Shared>, session: &Arc<Session>) -> Result<BackupDone, CoreError> {
    let status = &shared.views.backup;
    let mut claimed = false;
    status.update(|s| {
        if s.running.is_some() {
            return false;
        }
        s.running = Some(BackupProgress { done: 0, total: 0 });
        s.problem_kind = BackupProblemKind::Other;
        claimed = true;
        true
    });
    if !claimed {
        return Err(refused("A backup is already going on."));
    }
    // Its own task, so `stop_backup` can end it when the platform takes the app's time away: a
    // run frozen with the app and never ended would keep "Backing up…" (and refuse Back up
    // now) until the process died. A run stopped at any point leaves the last backup whole.
    let work = shared.handle.spawn({
        let (shared, session) = (Arc::clone(shared), Arc::clone(session));
        async move {
            let result = back_up(&shared, &session, false).await;
            // The second copy, after the main one: its failure doesn't undo the main
            // backup, but it is said.
            let second = match &result {
                Ok(_) => back_up(&shared, &session, true).await.err(),
                Err(_) => None,
            };
            (result, second)
        }
    });
    *shared
        .backup_run
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(work.abort_handle());
    let outcome = work.await;
    shared
        .backup_run
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    let Ok((result, second)) = outcome else {
        // Stopped: nothing to tell beyond that; the next due run starts over.
        status.update(|s| {
            s.running = None;
            true
        });
        return Err(refused(STOPPED));
    };
    let now = wire::now_ms();
    status.update(|s| {
        s.running = None;
        match &result {
            Ok(d) => {
                s.last_ms = now;
                s.last_bytes = d.plaintext;
                s.problem = second
                    .as_ref()
                    .map(|e| format!("Backed up, but the second copy wasn't made. {e}"));
            }
            Err(e) => s.problem = Some(e.to_string()),
        }
        true
    });
    if let Ok(d) = &result {
        let last = Last {
            ms: now,
            bytes: d.plaintext,
        };
        let _ = session
            .actor
            .with(move |m| kv::put(&m.store, kv::key::BACKUP_LAST, &last))
            .await;
    }
    result
}

/// Only credentials the user can change warrant a sign-in prompt. Secondary
/// failures carry their own text because the main copy succeeded.
fn backup_problem(
    destination: BackupDestination,
    second: bool,
    error: &RunError,
) -> (BackupProblemKind, CoreError) {
    let kind = match error {
        RunError::Store(StoreError::Full) if !second => BackupProblemKind::StorageFull,
        RunError::Store(StoreError::Unauthorized) if destination == BackupDestination::Server => {
            return (
                BackupProblemKind::Other,
                explain(&RunError::Store(StoreError::PassRefused)),
            );
        }
        RunError::Store(StoreError::Unauthorized)
            if !second
                && matches!(
                    destination,
                    BackupDestination::Nextcloud | BackupDestination::S3
                ) =>
        {
            BackupProblemKind::SignedOut
        }
        _ => BackupProblemKind::Other,
    };
    (kind, explain(error))
}

/// One backup: to the main destination, or (`second`) to the second copy's, when there is one.
async fn back_up(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    second: bool,
) -> Result<BackupDone, CoreError> {
    let mut config: BackupConfig = session
        .actor
        .with(|m| kv::get_or_default(&m.store, kv::key::BACKUP))
        .await?;
    validate(&config)?;
    if second {
        let Some(d) = config.second else {
            return Ok(BackupDone::default());
        };
        config.destination = d;
    }
    let key = recovery_key(shared)?;
    let keys = Arc::new(
        key.derive()
            .map_err(|_| refused("The recovery key couldn't be read."))?,
    );
    let store = store_for(shared, Some(session), &config, &keys)?;
    let previous = seen(&session.actor, &keys, config.destination).await;
    let snap = snapshot(shared, session, config.include_media).await?;
    let total = snap.total;
    let done = Arc::new(AtomicU32::new(0));
    let watch = {
        let (done, status) = (Arc::clone(&done), Arc::clone(&shared.views));
        shared.handle.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(250)).await;
                let n = done.load(Ordering::Relaxed);
                status.backup.update(|s| match &mut s.running {
                    Some(p) if p.done != n || p.total != total => {
                        *p = BackupProgress {
                            done: n,
                            total: total.max(n),
                        };
                        true
                    }
                    _ => false,
                });
            }
        })
    };
    // Ended with this run, also when the run is stopped mid-way.
    let _watch = AbortOnDrop(watch);
    let k = Arc::clone(&keys);
    let result = run::backup(store, k, previous, options(), move |w| {
        write_all(w, snap, &done)
    })
    .await;
    match result {
        Ok(d) => {
            save_seen(&session.actor, &keys, config.destination, Some(d.seen)).await;
            Ok(BackupDone {
                records: d.stats.records,
                media: d.stats.media,
                uploaded: d.stats.new_bytes,
                plaintext: d.stats.plaintext_bytes,
            })
        }
        Err(e) => {
            log::info!("a backup failed: {e}");
            let (kind, message) = backup_problem(config.destination, second, &e);
            shared.views.backup.update(|s| {
                s.problem_kind = kind;
                true
            });
            Err(message)
        }
    }
}

/// This device's recovery key, made the first time it is asked for.
fn recovery_key(shared: &Shared) -> Result<RecoveryKey, CoreError> {
    let vault = shared.vault().ok_or(CoreError::NotReady)?;
    if let Some(k) = vault.get_array::<32>(RECOVERY_SECRET) {
        return Ok(RecoveryKey::from_secret(*k));
    }
    let k = RecoveryKey::generate(&mut OsRng)
        .map_err(|_| refused("This device couldn't make a recovery key."))?;
    vault.put(RECOVERY_SECRET, k.secret())?;
    Ok(k)
}

/// Runs a backup whenever one is due (a minute after the session opens, then every ten
/// minutes), and keeps the vault's day passes topped up when backups go there.
pub(crate) fn schedule(shared: &Arc<Shared>) {
    let Some(session) = shared.current_session() else {
        return;
    };
    // The loop ends with this session (an erased account's never runs for the next one).
    let session = Arc::downgrade(&session);
    let shared2 = Arc::clone(shared);
    shared.handle.spawn(async move {
        let shared = shared2;
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            let Some(session) = session.upgrade() else {
                return;
            };
            let config: BackupConfig = session
                .actor
                .with(|m| kv::get_or_default(&m.store, kv::key::BACKUP))
                .await
                .unwrap_or_default();
            if config.on && config.destination.available() {
                if config.destination == BackupDestination::Server
                    && let Err(e) =
                        crate::tokens::prefetch_passes(&session.net, &session.actor).await
                {
                    log::info!("backup passes weren't fetched ahead: {e}");
                }
                let last = shared.views.backup.get().last_ms;
                if wire::now_ms().saturating_sub(last) >= config.frequency.period_ms()
                    && shared.views.backup.get().running.is_none()
                    && let Err(e) = run_backup(&shared, &session).await
                {
                    log::info!("a scheduled backup didn't run: {e}");
                }
            }
            drop(session);
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

/// Loads the last backup's time into the status (at session open).
pub(crate) async fn load(actor: &Actor, status: &Observable<BackupStatus>) {
    if let Ok(last) = actor
        .with(|m| kv::get_or_default::<Last>(&m.store, kv::key::BACKUP_LAST))
        .await
    {
        status.update(|s| {
            s.last_ms = last.ms;
            s.last_bytes = last.bytes;
            true
        });
    }
}

// ---------------------------------------------------------------------- transfer

/// The transfer in progress on this device.
#[derive(Default)]
pub(crate) struct Transfer {
    /// The old phone: its connection to the new one, until sent.
    sending: Option<transfer::Channel<tokio::net::TcpStream>>,
    /// The new phone: the user's answer to "do the digits match?".
    confirm: Option<tokio::sync::oneshot::Sender<bool>>,
    /// The old phone, while sending: records written so far, and in all.
    progress: Option<(Arc<AtomicU32>, u32)>,
}

impl std::fmt::Debug for Transfer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transfer").finish_non_exhaustive()
    }
}

/// This device's addresses on the local network (the default route's, and loopback for two
/// apps on one computer).
fn local_addrs() -> Vec<std::net::IpAddr> {
    let mut out = vec![];
    if let Ok(s) = std::net::UdpSocket::bind("0.0.0.0:0")
        && s.connect("192.0.2.1:9").is_ok()
        && let Ok(a) = s.local_addr()
        && !a.ip().is_unspecified()
    {
        out.push(a.ip());
    }
    out.push(std::net::IpAddr::from([127, 0, 0, 1]));
    out
}

/// The new phone, after listening: waits for the old one, shows the digits, receives and
/// verifies everything, and once the user said the digits match, recovers the account with the
/// old phone's hand-over and puts the backup back.
async fn receive_transfer(
    shared: Arc<Shared>,
    listener: tokio::net::TcpListener,
    code: Code,
    confirmed: tokio::sync::oneshot::Receiver<bool>,
) -> Result<RestoreSummary, CoreError> {
    let state = &shared.views.transfer;
    let stopped = || refused("The transfer didn't finish, so nothing was changed on this phone.");
    let ch = transfer::accept(&listener, &code)
        .await
        .map_err(|_| refused("The other phone couldn't connect."))?;
    state.set(TransferState::Compare { digits: ch.code() });
    let into_dir = shared
        .data_dir()
        .join(format!("transfer-{}", wire::hex(&wire::random::<8>())));
    let into: Arc<dyn BackupStore> = Arc::new(LocalStore::new(&into_dir));
    let verified: Arc<Mutex<Option<Restored>>> = Arc::default();
    let v2 = Arc::clone(&verified);
    let store = Arc::clone(&into);
    let state2 = Arc::clone(&shared.views);
    let received = transfer::receive(ch, into, move |h: Hello| async move {
        let Ok(keys) = RecoveryKey::from_secret(*h.secret).derive() else {
            return false;
        };
        // The user compares the digits before anything is answered.
        if confirmed.await != Ok(true) {
            return false;
        }
        state2.transfer.set(TransferState::Moving);
        let Ok((restored, _)) = fetch(store, Arc::new(keys), None).await else {
            return false;
        };
        *v2.lock().unwrap_or_else(PoisonError::into_inner) = Some(restored);
        true
    })
    .await;
    let _ = std::fs::remove_dir_all(&into_dir);
    let hello = received.map_err(|_| stopped())?;
    let restored = verified
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .ok_or_else(stopped)?;
    let handover = (*hello.handover != [0; 32]).then(|| (*hello.handover, hello.device));
    apply(&shared, restored, handover, None).await
}

/// A hand-over for the new phone, when this is the account's main phone:
/// `(account, token, device)`.
async fn handover(shared: &Shared, session: &Session) -> Option<([u8; 16], [u8; 32], [u8; 16])> {
    let account = shared.account_now()?;
    let r = session
        .net
        .signed("POST", "/v1/account/handover", None)
        .await
        .ok()?;
    if r.status != 200 {
        return None;
    }
    let (token, device) = token_and_device(&r.body)?;
    Some((account.id, token, device))
}

// ---------------------------------------------------------------------- the core's commands

impl Core {
    /// This device's recovery key as shown (16 groups of four), made the first time it is
    /// asked for and kept in the vault.
    ///
    /// # Errors
    /// [`CoreError::NotReady`]; the vault's.
    pub fn recovery_key(&self) -> Result<String, CoreError> {
        Ok(recovery_key(self.shared())?.display().to_string())
    }

    /// The backup settings.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn backup_config(&self) -> Result<BackupConfig, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .with(|m| kv::get_or_default(&m.store, kv::key::BACKUP))
            .await?)
    }

    /// Keeps the backup settings (checked first: an address that isn't https, a destination
    /// that isn't available yet).
    ///
    /// # Errors
    /// [`CoreError::Invalid`]; the store's.
    pub async fn set_backup_config(&self, config: BackupConfig) -> Result<(), CoreError> {
        validate(&config)?;
        let s = self.session()?;
        s.actor
            .with(move |m| kv::put(&m.store, kv::key::BACKUP, &config))
            .await??;
        Ok(())
    }

    /// Backups as the screens show them, now and from now on.
    #[must_use]
    pub fn backup_status(&self) -> &Observable<BackupStatus> {
        &self.shared().views.backup
    }

    /// Backs up to the configured destination now (whether or not scheduled backups are on).
    ///
    /// # Errors
    /// The destination's refusal or the network's, in words.
    pub async fn back_up_now(&self) -> Result<BackupDone, CoreError> {
        let session = self.session()?;
        let shared = self.shared_arc();
        self.handle()
            .spawn(async move { run_backup(&shared, &session).await })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))?
    }

    /// Stops the backup going on, if any: for when the platform ends the app's background time
    /// (iOS's expiration, Android's job stop). The last finished backup stays as it was, and
    /// the next due run starts over, reusing what this one uploaded.
    pub fn stop_backup(&self) {
        let run = self
            .shared()
            .backup_run
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(run) = run {
            run.abort();
        }
    }

    /// Deletes the backup at the configured destination and turns scheduled backups off.
    ///
    /// # Errors
    /// The destination's refusal or the network's, in words.
    pub async fn delete_backup(&self) -> Result<(), CoreError> {
        let session = self.session()?;
        let shared = self.shared_arc();
        self.handle()
            .spawn(async move {
                let mut config: BackupConfig = session
                    .actor
                    .with(|m| kv::get_or_default(&m.store, kv::key::BACKUP))
                    .await?;
                let keys = recovery_key(&shared)?
                    .derive()
                    .map_err(|_| refused("The recovery key couldn't be read."))?;
                let store = store_for(&shared, Some(&session), &config, &keys)?;
                store
                    .destroy()
                    .await
                    .map_err(|e| explain(&RunError::Store(e)))?;
                save_seen(&session.actor, &keys, config.destination, None).await;
                // The second copy goes too: turning backups off leaves none behind.
                if let Some(d) = config.second {
                    let mut c = config.clone();
                    c.destination = d;
                    let removed = match store_for(&shared, Some(&session), &c, &keys) {
                        Ok(store) => store.destroy().await.is_ok(),
                        Err(_) => false,
                    };
                    if removed {
                        save_seen(&session.actor, &keys, d, None).await;
                    } else {
                        log::info!("the second backup copy wasn't deleted");
                    }
                }
                config.on = false;
                session
                    .actor
                    .with(move |m| kv::put(&m.store, kv::key::BACKUP, &config))
                    .await??;
                Ok(())
            })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))?
    }

    /// Restores the backup `key` opens at `from` (its destination and that destination's
    /// sign-in). On a device with no account, the account is recovered first, as its main
    /// phone, with `pin` when the account has one. Nothing changes unless the whole backup
    /// verifies. The key is kept as this device's recovery key afterwards.
    ///
    /// # Errors
    /// A key that doesn't check out; no backup there; a damaged backup; another account's; a
    /// PIN needed; the network's.
    pub async fn restore_backup(
        &self,
        from: BackupConfig,
        key: String,
        pin: Option<String>,
    ) -> Result<RestoreSummary, CoreError> {
        if !self.shared().ready() {
            return Err(CoreError::NotReady);
        }
        validate(&from)?;
        let key = RecoveryKey::parse(key.trim())
            .map_err(|_| refused("That key doesn't check out. Check it and try again."))?;
        let shared = self.shared_arc();
        self.handle()
            .spawn(async move {
                let _one = shared.registering.lock().await;
                let session = shared.current_session();
                let keys = Arc::new(
                    key.derive()
                        .map_err(|_| refused("The recovery key couldn't be read."))?,
                );
                let store = store_for(&shared, session.as_deref(), &from, &keys)?;
                let previous = match &session {
                    Some(s) => seen(&s.actor, &keys, from.destination).await,
                    None => None,
                };
                let (restored, seen_now) = fetch(store, Arc::clone(&keys), previous)
                    .await
                    .map_err(|e| explain(&e))?;
                let summary = apply(&shared, restored, None, pin).await?;
                let vault = shared.vault().ok_or(CoreError::NotReady)?;
                vault.put(RECOVERY_SECRET, key.secret())?;
                if let Some(s) = shared.current_session() {
                    save_seen(&s.actor, &keys, from.destination, Some(seen_now)).await;
                    let mut config = from;
                    config.on = true;
                    let _ = s
                        .actor
                        .with(move |m| kv::put(&m.store, kv::key::BACKUP, &config))
                        .await;
                }
                Ok(summary)
            })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))?
    }

    /// The transfer as the screens show it, now and from now on.
    #[must_use]
    pub fn transfer_state(&self) -> &Observable<TransferState> {
        &self.shared().views.transfer
    }

    /// The new phone (no account yet): listens on the local network and answers the code to
    /// show as a QR code. The transfer then goes on by itself ([`Core::transfer_state`]): the
    /// digits to compare, then [`Core::transfer_confirm`].
    ///
    /// # Errors
    /// This device already has an account; it couldn't listen.
    pub async fn transfer_listen(&self) -> Result<String, CoreError> {
        if !self.shared().ready() {
            return Err(CoreError::NotReady);
        }
        if self.shared().account_now().is_some() {
            return Err(CoreError::Registered);
        }
        let shared = self.shared_arc();
        let (listener, code) = self
            .handle()
            .spawn(async move { transfer::listen(local_addrs()).await })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))?
            .map_err(|_| refused("This phone couldn't listen on the local network."))?;
        let text = code.to_qr().to_string();
        let (yes, confirmed) = tokio::sync::oneshot::channel();
        shared
            .transfer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .confirm = Some(yes);
        shared
            .views
            .transfer
            .set(TransferState::Waiting { code: text.clone() });
        let s2 = Arc::clone(&shared);
        self.handle().spawn(async move {
            let done = receive_transfer(Arc::clone(&s2), listener, code, confirmed).await;
            s2.views.transfer.set(match done {
                Ok(summary) => TransferState::Done(summary),
                Err(e) => TransferState::Failed(e.to_string()),
            });
        });
        Ok(text)
    }

    /// The new phone's user says whether both phones show the same digits.
    pub fn transfer_confirm(&self, same: bool) {
        let tx = self
            .shared()
            .transfer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .confirm
            .take();
        if let Some(tx) = tx {
            let _ = tx.send(same);
        }
    }

    /// The old phone: connects to the code it scanned and answers the six digits both phones
    /// show.
    ///
    /// # Errors
    /// Not a transfer code; the new phone couldn't be reached.
    pub async fn transfer_connect(&self, code: String) -> Result<u32, CoreError> {
        self.session()?;
        let code = Code::parse(code.trim())
            .map_err(|_| refused("That isn't a Songbird transfer code."))?;
        let ch = self
            .handle()
            .spawn(async move { transfer::connect(&code).await })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))?
            .map_err(|_| {
                refused("Couldn't reach the new phone. Check both are on the same Wi\u{2011}Fi.")
            })?;
        let digits = ch.code();
        self.shared()
            .transfer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sending = Some(ch);
        Ok(digits)
    }

    /// The old phone's progress while it sends: records written and in all, or `None`
    /// when nothing is being sent.
    #[must_use]
    pub fn transfer_progress(&self) -> Option<BackupProgress> {
        let t = self
            .shared()
            .transfer
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        t.progress.as_ref().map(|(done, total)| {
            let done = done.load(Ordering::Relaxed);
            BackupProgress {
                done,
                total: (*total).max(done),
            }
        })
    }

    /// The old phone, after the user compared the digits: sends everything, with a hand-over
    /// that makes the new phone this account's main phone.
    ///
    /// # Errors
    /// No connection; it stopped on the way.
    pub async fn transfer_send(&self) -> Result<(), CoreError> {
        let session = self.session()?;
        let shared = self.shared_arc();
        let ch = shared
            .transfer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sending
            .take()
            .ok_or_else(|| refused("Connect to the new phone first."))?;
        self.handle()
            .spawn(async move {
                let failed =
                    || refused("The transfer didn't finish. Nothing changed on your new phone.");
                let mut hello = Hello {
                    account: [0; 16],
                    handover: Zeroizing::new([0; 32]),
                    device: [0; 16],
                    secret: Zeroizing::new(wire::random()),
                };
                if let Some((account, token, device)) = handover(&shared, &session).await {
                    hello.account = account;
                    *hello.handover = token;
                    hello.device = device;
                }
                let keys = Arc::new(
                    RecoveryKey::from_secret(*hello.secret)
                        .derive()
                        .map_err(|_| refused("This phone couldn't make a key."))?,
                );
                let snap = snapshot(&shared, &session, true).await?;
                let pipe = Arc::new(PipeStore::new(ch, &hello).await.map_err(|_| failed())?);
                let done = Arc::new(AtomicU32::new(0));
                let progress = |p| {
                    shared
                        .transfer
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .progress = p;
                };
                progress(Some((Arc::clone(&done), snap.total)));
                let sent = run::backup(pipe.clone(), keys, None, options(), move |w| {
                    write_all(w, snap, &done)
                })
                .await;
                let finished = match sent {
                    Ok(_) => pipe.finish().await.map_err(|_| failed()),
                    Err(_) => Err(failed()),
                };
                progress(None);
                finished
            })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_pass_failure_does_not_imply_sign_out() {
        for error in [
            refused("untrusted key"),
            songbird_app_core::Error::Server(503).into(),
            songbird_app_core::Error::Server(403).into(),
        ] {
            assert!(!matches!(pass_error(&error), StoreError::Unauthorized));
        }
    }

    #[test]
    fn only_a_primary_external_store_can_request_a_sign_in() {
        let denied = RunError::Store(StoreError::Unauthorized);
        let (kind, message) = backup_problem(BackupDestination::Server, false, &denied);
        assert_eq!(kind, BackupProblemKind::Other);
        assert!(message.to_string().contains("main phone"));
        for destination in [BackupDestination::Nextcloud, BackupDestination::S3] {
            assert_eq!(
                backup_problem(destination, false, &denied).0,
                BackupProblemKind::SignedOut
            );
        }
        assert_eq!(
            backup_problem(
                BackupDestination::Server,
                true,
                &RunError::Store(StoreError::Full)
            )
            .0,
            BackupProblemKind::Other
        );
    }

    #[test]
    fn backup_picker_explains_every_unavailable_destination() {
        use BackupDestination::{
            Dropbox, Folder, GoogleDrive, ICloudDrive, Nextcloud, OneDrive, S3, Server,
        };
        for dest in [
            Server,
            Folder,
            Nextcloud,
            S3,
            ICloudDrive,
            GoogleDrive,
            OneDrive,
            Dropbox,
        ] {
            assert_eq!(dest.available(), dest.unavailable_reason().is_none());
            if let Some(reason) = dest.unavailable_reason() {
                assert!(reason.contains("Choose another backup location"));
            }
        }
    }

    #[test]
    fn only_https_or_this_computer_is_reached_for_a_backup() {
        let mut c = BackupConfig {
            destination: BackupDestination::Nextcloud,
            ..BackupConfig::default()
        };
        c.nextcloud.url = "http://cloud.example.com/dav".into();
        assert!(validate(&c).is_err());
        c.nextcloud.url = "https://cloud.example.com/dav".into();
        assert!(validate(&c).is_ok());
        c.nextcloud.url = "http://127.0.0.1:8080/dav".into();
        assert!(validate(&c).is_ok());
        c.destination = BackupDestination::S3;
        c.s3.endpoint = "https://s3.example.com".into();
        assert!(validate(&c).is_err(), "a bucket is needed");
        c.s3.bucket = "b".into();
        assert!(validate(&c).is_ok());
        c.destination = BackupDestination::GoogleDrive;
        assert!(validate(&c).is_err());
    }

    #[test]
    fn a_second_copy_goes_to_the_servers_or_a_folder_never_the_main_place() {
        let mut c = BackupConfig {
            second: Some(BackupDestination::Folder),
            ..BackupConfig::default()
        };
        assert!(validate(&c).is_ok());
        c.second = Some(BackupDestination::Server);
        assert!(validate(&c).is_err(), "already the main destination");
        c.second = Some(BackupDestination::S3);
        assert!(validate(&c).is_err());
        c.destination = BackupDestination::Folder;
        c.second = Some(BackupDestination::Server);
        assert!(validate(&c).is_ok());
    }

    #[test]
    fn statuses_round_trip_and_an_unfinished_send_comes_back_failed() {
        use songbird_app_core::store::Status as S;
        for s in [S::Sent, S::Delivered, S::Read] {
            assert_eq!(status_of(core_status(s).into()), s);
        }
        assert_eq!(status_of(core_status(S::Sending).into()), S::Failed);
    }

    #[test]
    fn the_config_hides_its_passwords() {
        let mut c = BackupConfig::default();
        c.nextcloud.password = "hunter2".into();
        c.s3.secret_key = "s3cr3t".into();
        let shown = format!("{c:?}");
        assert!(
            !shown.contains("hunter2") && !shown.contains("s3cr3t"),
            "{shown}"
        );
    }
}
