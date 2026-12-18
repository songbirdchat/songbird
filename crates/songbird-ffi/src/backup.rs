//! Backups, restore and the transfer to a new phone for the apps (PHX-M2, D-0224): the
//! settings, the recovery key, a backup now, restoring (which recovers the account on a new
//! device), and the transfer's steps. Backups and the transfer cross as a snapshot and a stream
//! each.
#![allow(
    clippy::needless_pass_by_value,
    reason = "BoltFFI's exports take their arguments as owned values from the other side"
)]

use std::sync::Arc;

use boltffi::{EventSubscription, data, export};
use songbird_session as core;
use songbird_session::Core;

use crate::{CoreFailure, STREAM_BUFFER, SongbirdCore, feed_opened};

/// Where backups go.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupPlace {
    /// Songbird's vault, on the account's server.
    Server,
    /// A folder on this device.
    Folder,
    /// A Nextcloud (or any `WebDAV`) server.
    Nextcloud,
    /// An S3 bucket.
    S3,
    /// iCloud Drive (not yet: GAP-7).
    ICloudDrive,
    /// Google Drive (not yet: GAP-7).
    GoogleDrive,
    /// `OneDrive` (not yet: GAP-7).
    OneDrive,
    /// Dropbox (not yet: GAP-7).
    Dropbox,
}

impl From<core::BackupDestination> for BackupPlace {
    fn from(d: core::BackupDestination) -> Self {
        use core::BackupDestination as D;
        match d {
            D::Server => Self::Server,
            D::Folder => Self::Folder,
            D::Nextcloud => Self::Nextcloud,
            D::S3 => Self::S3,
            D::ICloudDrive => Self::ICloudDrive,
            D::GoogleDrive => Self::GoogleDrive,
            D::OneDrive => Self::OneDrive,
            D::Dropbox => Self::Dropbox,
        }
    }
}

impl From<BackupPlace> for core::BackupDestination {
    fn from(d: BackupPlace) -> Self {
        use BackupPlace as P;
        match d {
            P::Server => Self::Server,
            P::Folder => Self::Folder,
            P::Nextcloud => Self::Nextcloud,
            P::S3 => Self::S3,
            P::ICloudDrive => Self::ICloudDrive,
            P::GoogleDrive => Self::GoogleDrive,
            P::OneDrive => Self::OneDrive,
            P::Dropbox => Self::Dropbox,
        }
    }
}

/// How often scheduled backups run.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupEvery {
    Day,
    Week,
    Month,
}

/// A Nextcloud (`WebDAV`) sign-in.
#[data]
#[derive(Clone, Default, PartialEq, Eq)]
pub struct NextcloudLogin {
    /// The `WebDAV` folder's address.
    pub url: String,
    pub user: String,
    /// An app password.
    pub password: String,
}

impl std::fmt::Debug for NextcloudLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NextcloudLogin").finish_non_exhaustive()
    }
}

/// An S3 bucket's sign-in.
#[data]
#[derive(Clone, Default, PartialEq, Eq)]
pub struct S3Login {
    pub endpoint: String,
    pub bucket: String,
    /// `us-east-1` when empty.
    pub region: String,
    pub access_key: String,
    pub secret_key: String,
}

impl std::fmt::Debug for S3Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Login").finish_non_exhaustive()
    }
}

/// The backup settings (this device's own).
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSettings {
    /// Scheduled backups run.
    pub on: bool,
    pub place: BackupPlace,
    /// The files this device has go in too.
    pub include_media: bool,
    pub every: BackupEvery,
    /// The folder for [`BackupPlace::Folder`]; empty for the app's own.
    pub folder: String,
    pub nextcloud: NextcloudLogin,
    pub s3: S3Login,
    /// A second copy after each backup: Songbird's servers or a folder, never `place`.
    pub second: Option<BackupPlace>,
}

impl From<core::BackupConfig> for BackupSettings {
    fn from(c: core::BackupConfig) -> Self {
        Self {
            on: c.on,
            place: c.destination.into(),
            include_media: c.include_media,
            every: match c.frequency {
                core::BackupFrequency::Daily => BackupEvery::Day,
                core::BackupFrequency::Weekly => BackupEvery::Week,
                core::BackupFrequency::Monthly => BackupEvery::Month,
            },
            folder: c.folder,
            // The sign-in's secrets stay in the core: a screen gets them back empty, and an
            // empty one sent back keeps the saved one where it still fits (`keep_secrets`).
            nextcloud: NextcloudLogin {
                url: c.nextcloud.url,
                user: c.nextcloud.user,
                password: String::new(),
            },
            s3: S3Login {
                endpoint: c.s3.endpoint,
                bucket: c.s3.bucket,
                region: c.s3.region,
                access_key: c.s3.access_key,
                secret_key: String::new(),
            },
            second: c.second.map(Into::into),
        }
    }
}

impl From<BackupSettings> for core::BackupConfig {
    fn from(s: BackupSettings) -> Self {
        Self {
            on: s.on,
            destination: s.place.into(),
            include_media: s.include_media,
            frequency: match s.every {
                BackupEvery::Day => core::BackupFrequency::Daily,
                BackupEvery::Week => core::BackupFrequency::Weekly,
                BackupEvery::Month => core::BackupFrequency::Monthly,
            },
            folder: s.folder,
            nextcloud: core::NextcloudAccount {
                url: s.nextcloud.url,
                user: s.nextcloud.user,
                password: s.nextcloud.password,
            },
            s3: core::S3Account {
                endpoint: s.s3.endpoint,
                bucket: s.s3.bucket,
                region: s.s3.region,
                access_key: s.s3.access_key,
                secret_key: s.s3.secret_key,
            },
            second: s.second.map(Into::into),
        }
    }
}

/// Fills the secrets a screen sent back empty from `saved`, only where they still sign in to
/// the same place: the same Nextcloud address and user, the same S3 endpoint, bucket and access
/// key. A changed address never gets the old password, so it can't be sent to a new host.
fn keep_secrets(new: &mut core::BackupConfig, saved: &core::BackupConfig) {
    if new.nextcloud.password.is_empty()
        && new.nextcloud.url == saved.nextcloud.url
        && new.nextcloud.user == saved.nextcloud.user
    {
        new.nextcloud.password.clone_from(&saved.nextcloud.password);
    }
    if new.s3.secret_key.is_empty()
        && new.s3.endpoint == saved.s3.endpoint
        && new.s3.bucket == saved.s3.bucket
        && new.s3.access_key == saved.s3.access_key
    {
        new.s3.secret_key.clone_from(&saved.s3.secret_key);
    }
}

/// How far the old phone's transfer has got: records written, of `total`.
#[data]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransferProgress {
    pub done: u32,
    pub total: u32,
}

/// Backups as the screens show them.
#[data]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupState {
    /// A backup goes on.
    pub running: bool,
    /// Its records written, of `total` (an estimate).
    pub done: u32,
    pub total: u32,
    /// When the last one finished (ms; 0: never).
    pub last_ms: u64,
    /// What it uploaded (bytes).
    pub last_bytes: u64,
    /// Why the last one failed, in words.
    pub problem: Option<String>,
    /// What kind of failure that was, for its fix (BK-2).
    pub problem_kind: BackupProblemKind,
}

/// What kind of failure a backup's was (BK-2).
#[data]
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

impl From<core::BackupStatus> for BackupState {
    fn from(s: core::BackupStatus) -> Self {
        Self {
            running: s.running.is_some(),
            done: s.running.map_or(0, |p| p.done),
            total: s.running.map_or(0, |p| p.total),
            last_ms: s.last_ms,
            last_bytes: s.last_bytes,
            problem: s.problem,
            problem_kind: match s.problem_kind {
                core::BackupProblemKind::Other => BackupProblemKind::Other,
                core::BackupProblemKind::StorageFull => BackupProblemKind::StorageFull,
                core::BackupProblemKind::SignedOut => BackupProblemKind::SignedOut,
            },
        }
    }
}

/// What a backup did.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupResult {
    pub records: u64,
    pub media: u64,
    /// Bytes of new chunks uploaded.
    pub uploaded: u64,
    pub plaintext: u64,
}

/// What a restore or a transfer put back.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreResult {
    pub chats: u32,
    pub messages: u32,
    /// The account was recovered on this device.
    pub account_recovered: bool,
}

impl From<core::RestoreSummary> for RestoreResult {
    fn from(s: core::RestoreSummary) -> Self {
        Self {
            chats: s.chats,
            messages: s.messages,
            account_recovered: s.account_recovered,
        }
    }
}

/// The transfer to a new phone.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferStage {
    Idle,
    /// The new phone waits: the code to show as a QR code.
    Waiting {
        code: String,
    },
    /// Both phones show these six digits; the new phone's user says whether they match.
    Compare {
        digits: u32,
    },
    Moving,
    Done {
        result: RestoreResult,
    },
    /// It stopped, in words; nothing changed on the new phone.
    Failed {
        reason: String,
    },
}

impl From<core::TransferState> for TransferStage {
    fn from(s: core::TransferState) -> Self {
        use core::TransferState as T;
        match s {
            T::Idle => Self::Idle,
            T::Waiting { code } => Self::Waiting { code },
            T::Compare { digits } => Self::Compare { digits },
            T::Moving => Self::Moving,
            T::Done(r) => Self::Done { result: r.into() },
            T::Failed(reason) => Self::Failed { reason },
        }
    }
}

/// The backup streams.
pub(crate) struct Streams {
    backups: Arc<EventSubscription<BackupState>>,
    transfers: Arc<EventSubscription<TransferStage>>,
}

impl Streams {
    pub(crate) fn new() -> Self {
        Self {
            backups: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            transfers: Arc::new(EventSubscription::new(STREAM_BUFFER)),
        }
    }

    pub(crate) fn feed(&self, core: &Core) {
        feed_opened(
            core,
            core.backup_status().changes(),
            &self.backups,
            BackupState::from,
        );
        feed_opened(
            core,
            core.transfer_state().changes(),
            &self.transfers,
            TransferStage::from,
        );
    }
}

#[export]
impl SongbirdCore {
    /// Why backups can't go to `place` yet, in words; none when they can.
    pub fn backup_place_unavailable(&self, place: BackupPlace) -> Option<String> {
        core::BackupDestination::from(place)
            .unavailable_reason()
            .map(str::to_owned)
    }

    /// This device's recovery key, as shown (made the first time it's asked for).
    pub fn recovery_key(&self) -> Result<String, CoreFailure> {
        Ok(self.core()?.recovery_key()?)
    }

    /// The backup settings, the sign-in's password and secret key left empty: they never come
    /// back out of the core.
    pub async fn backup_settings(&self) -> Result<BackupSettings, CoreFailure> {
        self.on_core(|core| async move { core.backup_config().await })
            .await
            .map(BackupSettings::from)
    }

    /// Keeps the backup settings (checked first). An empty password or secret key keeps the
    /// saved one while the place is the same.
    pub async fn set_backup_settings(&self, settings: BackupSettings) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move {
            let mut config = core::BackupConfig::from(settings);
            keep_secrets(&mut config, &core.backup_config().await?);
            core.set_backup_config(config).await
        })
        .await
    }

    /// Backups now.
    pub fn backup_state(&self) -> BackupState {
        self.core()
            .map(|c| BackupState::from(c.backup_status().get()))
            .unwrap_or_default()
    }

    /// Backups from now on.
    #[ffi_stream(item = BackupState)]
    pub fn backup_states(&self) -> Arc<EventSubscription<BackupState>> {
        Arc::clone(&self.backups.backups)
    }

    /// Backs up now.
    pub async fn back_up_now(&self) -> Result<BackupResult, CoreFailure> {
        self.on_core(|core| async move { core.back_up_now().await })
            .await
            .map(|d| BackupResult {
                records: d.records,
                media: d.media,
                uploaded: d.uploaded,
                plaintext: d.plaintext,
            })
    }

    /// Stops the backup going on, if any: when the platform ends the app's background time
    /// (iOS's expiration handler, Android's `onStopJob`). The last backup stays whole.
    pub fn stop_backup(&self) {
        if let Ok(c) = self.core() {
            c.stop_backup();
        }
    }

    /// Deletes the backup where the settings point, and turns scheduled backups off.
    pub async fn delete_backup(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.delete_backup().await })
            .await
    }

    /// Restores the backup `key` opens at `from`; on a device with no account, recovers the
    /// account first (with `pin` when it has one).
    pub async fn restore_backup(
        &self,
        from: BackupSettings,
        key: String,
        pin: Option<String>,
    ) -> Result<RestoreResult, CoreFailure> {
        self.on_core(move |core| async move {
            let mut from = core::BackupConfig::from(from);
            // A device with no account has no saved settings, so nothing to fill.
            let saved = core.backup_config().await.unwrap_or_default();
            keep_secrets(&mut from, &saved);
            core.restore_backup(from, key, pin).await
        })
        .await
        .map(RestoreResult::from)
    }

    /// The old phone's progress while it sends (BK-7): records written and in all; both 0 when
    /// nothing is being sent.
    pub fn transfer_progress(&self) -> TransferProgress {
        self.core()
            .ok()
            .and_then(|c| c.transfer_progress())
            .map_or_else(TransferProgress::default, |p| TransferProgress {
                done: p.done,
                total: p.total,
            })
    }

    /// The transfer now.
    pub fn transfer_stage(&self) -> TransferStage {
        self.core().map_or(TransferStage::Idle, |c| {
            TransferStage::from(c.transfer_state().get())
        })
    }

    /// The transfer from now on.
    #[ffi_stream(item = TransferStage)]
    pub fn transfer_stages(&self) -> Arc<EventSubscription<TransferStage>> {
        Arc::clone(&self.backups.transfers)
    }

    /// The new phone: listens on the local network; the code to show as a QR code.
    pub async fn transfer_listen(&self) -> Result<String, CoreFailure> {
        self.on_core(|core| async move { core.transfer_listen().await })
            .await
    }

    /// The new phone's user says whether both phones show the same digits.
    pub fn transfer_confirm(&self, same: bool) -> Result<(), CoreFailure> {
        self.core()?.transfer_confirm(same);
        Ok(())
    }

    /// The old phone: connects to the scanned code; the six digits both phones show.
    pub async fn transfer_connect(&self, code: String) -> Result<u32, CoreFailure> {
        self.on_core(move |core| async move { core.transfer_connect(code).await })
            .await
    }

    /// The old phone, once the digits matched: sends everything.
    pub async fn transfer_send(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.transfer_send().await })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved() -> core::BackupConfig {
        let mut c = core::BackupConfig::default();
        c.nextcloud.url = "https://cloud.example/remote.php/dav/files/ana".into();
        c.nextcloud.user = "ana".into();
        c.nextcloud.password = "app-password".into();
        c.s3.endpoint = "https://s3.example".into();
        c.s3.bucket = "songbird".into();
        c.s3.access_key = "AKIA".into();
        c.s3.secret_key = "secret".into();
        c
    }

    #[test]
    fn the_secrets_never_come_back_out() {
        let shown = BackupSettings::from(saved());
        assert_eq!(shown.nextcloud.password, "");
        assert_eq!(shown.s3.secret_key, "");
        assert_eq!(shown.nextcloud.user, "ana");
    }

    #[test]
    fn an_empty_secret_keeps_the_saved_one_for_the_same_place() {
        let mut back = core::BackupConfig::from(BackupSettings::from(saved()));
        keep_secrets(&mut back, &saved());
        assert_eq!(back.nextcloud.password, "app-password");
        assert_eq!(back.s3.secret_key, "secret");
    }

    #[test]
    fn a_new_place_never_gets_the_old_secret() {
        let mut back = core::BackupConfig::from(BackupSettings::from(saved()));
        back.nextcloud.url = "https://elsewhere.example/dav".into();
        back.s3.endpoint = "https://other.example".into();
        keep_secrets(&mut back, &saved());
        assert_eq!(back.nextcloud.password, "");
        assert_eq!(back.s3.secret_key, "");
    }

    #[test]
    fn a_typed_secret_wins() {
        let mut back = core::BackupConfig::from(BackupSettings::from(saved()));
        back.nextcloud.password = "new-password".into();
        keep_secrets(&mut back, &saved());
        assert_eq!(back.nextcloud.password, "new-password");
    }
}
