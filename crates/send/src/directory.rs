//! Device directory: which devices exist, which account each belongs to, and their
//! authentication keys.
//!
//! Loaded from the account registry in SurrealDB and patched with what changed there
//! ([`LiveDirectory`]: readers take no lock), or read from a static file (development and CI
//! only; refused in staging and production by configuration validation).

use std::collections::HashSet;
use std::io::Read as _;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use serde::Deserialize;
use songbird_accounts::blocks::AccessRow;
use songbird_accounts::{DirectoryRow, DirectoryStep, Registry, RegistryError};
use songbird_proto::PUBLIC_KEY_LEN;
use songbird_types::{AccountId, DeviceId};
use tokio::sync::{Notify, watch};
use tokio::time::Instant;

use crate::shards::Shards;

/// Largest directory file accepted (checked before reading).
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// Above this many recipients the device-list check uses hash sets instead of linear scans.
const LINEAR_MAX: usize = 32;

/// Shortest time between two registry reads prompted by notices: a burst of changes is read
/// together, and a flood of notices cannot become a flood of queries. A lone change waits for
/// nothing.
const NOTICE_GAP: Duration = Duration::from_millis(5);

/// Directory loading errors. Never echo file contents.
#[derive(Debug, thiserror::Error)]
pub enum DirectoryError {
    /// The file could not be read.
    #[error("cannot read device directory: {0}")]
    Io(#[from] std::io::Error),
    /// Over [`MAX_FILE_BYTES`].
    #[error("device directory larger than {MAX_FILE_BYTES} bytes")]
    TooLarge,
    /// Not valid TOML of the expected shape.
    #[error("device directory is malformed")]
    Malformed,
    /// An entry has a bad ID or key (index given, never the value).
    #[error("device directory entry {0} is invalid")]
    Entry(usize),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    devices: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    auth_key: String,
    /// Owning account; absent means the device is an account of its own.
    #[serde(default)]
    account: Option<String>,
}

#[derive(Clone, Copy)]
struct Device {
    key: [u8; PUBLIC_KEY_LEN],
    account: AccountId,
    listing: Listing,
}

/// Whether an account's signed list names a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Listing {
    /// Senders encrypt to it.
    Listed,
    /// Linked, not in the list yet: it authenticates, but no sender is asked to encrypt to it
    /// and a send addressing it is refused as extra.
    Pending,
}

/// An account's devices.
#[derive(Clone, Default)]
struct Members {
    listed: Vec<DeviceId>,
    pending: Vec<DeviceId>,
}

/// The sender's view of some accounts' devices is out of date (`SendResult` status 2).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Mismatch {
    /// Devices of the addressed accounts the send left out.
    pub missing: Vec<DeviceId>,
    /// Addressed devices that do not exist.
    pub extra: Vec<DeviceId>,
}

/// An account's send settings: who may send to it without a request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Access {
    /// Its unidentified-access key, if it set a profile: a sender holding it is a contact.
    pub key: Option<[u8; 16]>,
    /// Anyone may send to it without a request (the profile's "anyone may send").
    pub open: bool,
    /// Message requests to it are dropped (silently).
    pub requests_off: bool,
    /// Group adds need its access key.
    pub groups_contacts: bool,
    /// Group adds need a parent's approval signed by this key.
    pub approval_key: Option<[u8; 32]>,
}

impl Access {
    /// An open account: what a static development directory gives every account, so sends
    /// between its devices need no keys.
    pub const OPEN: Self = Self {
        key: None,
        open: true,
        requests_off: false,
        groups_contacts: false,
        approval_key: None,
    };
}

impl From<AccessRow> for Access {
    fn from(r: AccessRow) -> Self {
        Self {
            key: r.key,
            open: r.open,
            requests_off: r.requests_off,
            groups_contacts: r.groups_contacts,
            approval_key: r.approval_key,
        }
    }
}

/// Known devices, their accounts and Ed25519 authentication public keys. A clone shares
/// everything it does not change.
#[derive(Clone, Default)]
pub struct Directory {
    devices: Shards<DeviceId, Device>,
    accounts: Shards<AccountId, Members>,
    /// Accounts' send settings (from their profiles and request policy).
    access: Shards<AccountId, Access>,
    /// For an account with no entry: open in a static directory, closed from the registry.
    default_access: Access,
    /// The registry version this reflects at least (0: not from the registry).
    version: i64,
}

impl std::fmt::Debug for Directory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Directory")
            .field("devices", &self.devices.len())
            .field("accounts", &self.accounts.len())
            .field("access", &self.access.len())
            .field("default_access", &self.default_access)
            .field("version", &self.version)
            .finish()
    }
}

/// The account a device forms on its own (static files without an `account` field).
fn own_account(d: &DeviceId) -> AccountId {
    AccountId::from_bytes(*d.as_bytes())
}

impl Directory {
    /// An empty directory (no device can authenticate).
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Loads the static directory file.
    ///
    /// # Errors
    /// [`DirectoryError`].
    pub fn load(path: &Path) -> Result<Self, DirectoryError> {
        let f = std::fs::File::open(path)?;
        if f.metadata()?.len() > MAX_FILE_BYTES {
            return Err(DirectoryError::TooLarge);
        }
        let mut text = String::new();
        f.take(MAX_FILE_BYTES + 1).read_to_string(&mut text)?;
        Self::parse(&text)
    }

    /// Parses directory TOML.
    ///
    /// # Errors
    /// [`DirectoryError`].
    pub fn parse(text: &str) -> Result<Self, DirectoryError> {
        let file: File = toml::from_str(text).map_err(|_| DirectoryError::Malformed)?;
        let mut entries = Vec::with_capacity(file.devices.len());
        for (i, e) in file.devices.iter().enumerate() {
            let id = DeviceId::parse_hex(&e.id).map_err(|_| DirectoryError::Entry(i))?;
            let mut key = [0u8; PUBLIC_KEY_LEN];
            hex::decode_to_slice(&e.auth_key, &mut key).map_err(|_| DirectoryError::Entry(i))?;
            let account = match &e.account {
                Some(a) => AccountId::parse_hex(a).map_err(|_| DirectoryError::Entry(i))?,
                None => own_account(&id),
            };
            entries.push((id, key, account));
        }
        let dir = Self::from_accounts(entries.iter().copied());
        if dir.devices.len() != entries.len() {
            // A duplicate device ID: report the first repeat.
            let mut seen = HashSet::new();
            let i = entries
                .iter()
                .position(|(id, _, _)| !seen.insert(*id))
                .unwrap_or(0);
            return Err(DirectoryError::Entry(i));
        }
        Ok(dir)
    }

    fn insert(&mut self, id: DeviceId, device: Device) {
        self.devices.insert(id, device);
        if let Some(members) = self.accounts.entry(device.account) {
            let list = match device.listing {
                Listing::Listed => &mut members.listed,
                Listing::Pending => &mut members.pending,
            };
            // Kept in order, each once.
            if let Err(at) = list.binary_search(&id) {
                list.insert(at, id);
            }
        }
    }

    fn insert_row(&mut self, r: DirectoryRow) {
        let listing = if r.pending {
            Listing::Pending
        } else {
            Listing::Listed
        };
        self.insert(
            r.device,
            Device {
                key: r.key,
                account: r.account,
                listing,
            },
        );
    }

    /// Forgets an account: its devices and its send settings.
    fn remove_account(&mut self, account: &AccountId) {
        self.access.remove(account);
        let Some(members) = self.accounts.remove(account) else {
            return;
        };
        for d in members.listed.iter().chain(&members.pending) {
            self.devices.remove(d);
        }
    }

    /// Builds a directory where every device is an account of its own (tests, load generator).
    #[must_use]
    pub fn from_keys(keys: impl IntoIterator<Item = (DeviceId, [u8; PUBLIC_KEY_LEN])>) -> Self {
        Self::from_accounts(keys.into_iter().map(|(d, k)| (d, k, own_account(&d))))
    }

    /// Sets accounts' send settings; an account without one is closed (no key, requests
    /// allowed). What the registry gives.
    #[must_use]
    pub fn with_access(mut self, rows: impl IntoIterator<Item = (AccountId, Access)>) -> Self {
        self.default_access = Access::default();
        self.access = Shards::default();
        for (account, access) in rows {
            self.access.insert(account, access);
        }
        self
    }

    /// An account's send settings.
    #[must_use]
    pub fn access(&self, account: &AccountId) -> Access {
        self.access
            .get(account)
            .copied()
            .unwrap_or(self.default_access)
    }

    /// Builds a directory with explicit accounts, every one open (static files and tests only;
    /// refused in staging and production by configuration validation).
    #[must_use]
    pub fn from_accounts(
        entries: impl IntoIterator<Item = (DeviceId, [u8; PUBLIC_KEY_LEN], AccountId)>,
    ) -> Self {
        let mut dir = Self {
            default_access: Access::OPEN,
            ..Self::default()
        };
        for (id, key, account) in entries {
            dir.insert(
                id,
                Device {
                    key,
                    account,
                    listing: Listing::Listed,
                },
            );
        }
        dir
    }

    /// Marks devices as pending (linked, not yet vouched for by a signed device list): they
    /// still authenticate, but leave their account's recipient set. Unknown IDs are ignored.
    #[must_use]
    pub fn with_pending(mut self, pending: impl IntoIterator<Item = DeviceId>) -> Self {
        for id in pending {
            let Some(device) = self.devices.get(&id).copied() else {
                continue;
            };
            if let Some(members) = self.accounts.entry(device.account) {
                members.listed.retain(|x| *x != id);
            }
            self.insert(
                id,
                Device {
                    listing: Listing::Pending,
                    ..device
                },
            );
        }
        self
    }

    /// Loads the registry's enabled devices, pending ones marked.
    ///
    /// # Errors
    /// The registry failed.
    pub async fn from_registry(registry: &Registry) -> Result<Self, RegistryError> {
        // The version first: whatever changes while the rest is read is read again as a change
        // since that version.
        let version = registry.directory_version().await?;
        // One query for devices and pending flags, so a device removed in between is never loaded
        // as a recipient.
        let rows = registry.load_directory().await?;
        let access = registry.load_access().await?;
        let mut dir = Self {
            version,
            ..Self::default()
        };
        for r in rows {
            dir.insert_row(r);
        }
        for r in access {
            dir.access.insert(r.account, r.into());
        }
        Ok(dir)
    }

    /// This directory at registry version `version`, where `accounts` changed and have exactly
    /// `devices` and `access` now.
    #[must_use]
    pub fn patched(
        &self,
        version: i64,
        accounts: &[AccountId],
        devices: impl IntoIterator<Item = DirectoryRow>,
        access: impl IntoIterator<Item = AccessRow>,
    ) -> Self {
        let mut next = self.clone();
        next.version = version;
        for a in accounts {
            next.remove_account(a);
        }
        for r in devices {
            next.insert_row(r);
        }
        for r in access {
            next.access.insert(r.account, r.into());
        }
        next
    }

    /// The registry version this directory reflects at least (0: not from the registry).
    #[must_use]
    pub const fn version(&self) -> i64 {
        self.version
    }

    /// Number of devices.
    #[must_use]
    pub fn len(&self) -> usize {
        self.devices.len()
    }

    /// Whether the directory is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }

    /// Whether `device` exists.
    #[must_use]
    pub fn contains(&self, device: &DeviceId) -> bool {
        self.devices.get(device).is_some()
    }

    /// The account `device` belongs to.
    #[must_use]
    pub fn account_of(&self, device: &DeviceId) -> Option<AccountId> {
        self.devices.get(device).map(|d| d.account)
    }

    /// The account of a device its account's signed list vouches for: `None` for an unknown or
    /// still pending device (groups admit listed devices only).
    #[must_use]
    pub fn listed_account(&self, device: &DeviceId) -> Option<AccountId> {
        self.devices
            .get(device)
            .filter(|d| d.listing == Listing::Listed)
            .map(|d| d.account)
    }

    /// The devices of `account` its signed list vouches for (pending ones left out): who a call
    /// to the account may wake.
    pub fn listed_devices<'a>(
        &'a self,
        account: &AccountId,
    ) -> impl Iterator<Item = DeviceId> + 'a {
        self.accounts
            .get(account)
            .into_iter()
            .flat_map(|m| &m.listed)
            .copied()
    }

    /// Whether `signature` over `msg` verifies under `device`'s key. An unknown device and a bad
    /// signature are indistinguishable to the caller (no device-existence oracle).
    #[must_use]
    pub fn verify(&self, device: &DeviceId, msg: &[u8], signature: &[u8]) -> bool {
        // Verify against a fixed dummy key for unknown devices so both paths cost the same.
        const DUMMY: [u8; PUBLIC_KEY_LEN] = [0x5a; PUBLIC_KEY_LEN];
        let (key, known) = self
            .devices
            .get(device)
            .map_or((&DUMMY, false), |d| (&d.key, true));
        let ok = UnparsedPublicKey::new(&ED25519, key)
            .verify(msg, signature)
            .is_ok();
        ok && known
    }

    /// The device-list check: every addressed device must exist, and
    /// a send that addresses an account must address all of its devices (except the sender).
    ///
    /// # Errors
    /// [`Mismatch`] listing missing and extra devices; the client re-encrypts and retries.
    pub fn check_devices(
        &self,
        sender: &DeviceId,
        recipients: &[DeviceId],
    ) -> Result<(), Mismatch> {
        let mut m = Mismatch::default();
        // Accounts addressed: a send addresses one or a few, kept inline.
        // Large groups spill to a vector.
        let mut accounts = SmallAccounts::default();
        for r in recipients {
            match self.devices.get(r) {
                Some(d) if d.listing == Listing::Listed => accounts.insert(d.account),
                _ => m.extra.push(*r),
            }
        }
        let set: Option<HashSet<&DeviceId>> =
            (recipients.len() > LINEAR_MAX).then(|| recipients.iter().collect());
        let addressed = |d: &DeviceId| match &set {
            Some(s) => s.contains(d),
            None => recipients.contains(d),
        };
        for a in accounts.iter() {
            for d in self.accounts.get(a).into_iter().flat_map(|x| &x.listed) {
                if d != sender && !addressed(d) {
                    m.missing.push(*d);
                }
            }
        }
        if m.missing.is_empty() && m.extra.is_empty() {
            Ok(())
        } else {
            Err(m)
        }
    }
}

/// The directory sessions read, swapped when the registry changes. Readers take no lock
/// (`arc-swap`): authentication and the device-list check load the current snapshot.
#[derive(Debug)]
pub struct LiveDirectory {
    current: arc_swap::ArcSwap<Directory>,
    /// Another node may have changed the registry.
    notice: Notify,
}

impl From<Directory> for LiveDirectory {
    fn from(d: Directory) -> Self {
        Self {
            current: arc_swap::ArcSwap::from_pointee(d),
            notice: Notify::new(),
        }
    }
}

impl LiveDirectory {
    /// The current snapshot, owned (off the hot path: an `Arc` to keep across `await`s or
    /// threads).
    #[must_use]
    pub fn snapshot(&self) -> Arc<Directory> {
        self.current.load_full()
    }

    /// The current snapshot.
    pub fn load(&self) -> arc_swap::Guard<Arc<Directory>> {
        self.current.load()
    }

    /// Replaces the snapshot.
    pub fn store(&self, d: Directory) {
        self.current.store(Arc::new(d));
    }

    /// Says the registry may have changed: its follower ([`follow_registry`]) looks now instead
    /// of at its next poll. Never waits, and notices that arrive together count as one.
    pub fn notice(&self) {
        self.notice.notify_one();
    }
}

/// Keeps a [`LiveDirectory`] and the store generation in step with the registry until `stop`.
///
/// It looks as soon as this process changes the registry or [`LiveDirectory::notice`] says
/// another did, and every `every` regardless, so a lost notice delays a change and never hides
/// it. Each look reads only what changed; the directory is loaded whole when the registry's
/// change log does not reach back far enough or the store generation moved (a restore). A failed
/// look keeps the last snapshot (sessions keep working; a deleted device stays authenticated
/// until the registry is back, which the runbook covers).
pub async fn follow_registry(
    registry: Arc<Registry>,
    live: Arc<LiveDirectory>,
    generation: Arc<AtomicU64>,
    every: Duration,
    mut stop: watch::Receiver<bool>,
) {
    let mut here = registry.directory_changed_here();
    let mut tick = tokio::time::interval(every);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_look = Instant::now();
    // The restore this follower has seen, apart from `generation`, which others raise too.
    let mut seen_generation = None;
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            // Never an error: `registry` holds the sender.
            _ = here.changed() => tokio::time::sleep_until(last_look + NOTICE_GAP).await,
            () = live.notice.notified() => {
                tokio::time::sleep_until(last_look + NOTICE_GAP).await;
            }
            _ = stop.changed() => return,
        }
        // Changes up to here are in what is read next.
        here.mark_unchanged();
        last_look = Instant::now();
        match look(&registry, &live, &mut seen_generation).await {
            Ok(g) => {
                // It only ever grows.
                generation.fetch_max(g, Ordering::AcqRel);
            }
            Err(e) => tracing::warn!(error = %e, "directory poll failed"),
        }
    }
}

/// One look at the registry; answers its store generation.
async fn look(
    registry: &Registry,
    live: &LiveDirectory,
    seen_generation: &mut Option<u64>,
) -> Result<u64, RegistryError> {
    let current = live.snapshot();
    let poll = registry.directory_changes(current.version()).await?;
    let restored = seen_generation.is_some_and(|g| g != poll.generation);
    match poll.step {
        // A restored registry may have reached the same version by other changes.
        _ if restored => live.store(Directory::from_registry(registry).await?),
        DirectoryStep::Unchanged => {}
        DirectoryStep::Changed {
            accounts,
            devices,
            access,
        } => live.store(current.patched(poll.version, &accounts, devices, access)),
        DirectoryStep::Unknown => live.store(Directory::from_registry(registry).await?),
    }
    *seen_generation = Some(poll.generation);
    Ok(poll.generation)
}

/// A set of accounts, inline up to [`SmallAccounts::INLINE`] (no allocation for an ordinary send).
#[derive(Default)]
struct SmallAccounts {
    inline: [Option<AccountId>; SmallAccounts::INLINE],
    spill: Vec<AccountId>,
}

impl SmallAccounts {
    const INLINE: usize = 8;

    fn insert(&mut self, a: AccountId) {
        if self.iter().any(|x| *x == a) {
            return;
        }
        match self.inline.iter_mut().find(|s| s.is_none()) {
            Some(slot) => *slot = Some(a),
            None => self.spill.push(a),
        }
    }

    fn iter(&self) -> impl Iterator<Item = &AccountId> {
        self.inline.iter().flatten().chain(self.spill.iter())
    }
}

/// Renders a directory file (used by tests).
#[must_use]
pub fn render(entries: &[(DeviceId, [u8; PUBLIC_KEY_LEN])]) -> String {
    let mut out = String::with_capacity(entries.len().saturating_mul(120));
    out.push_str("# Static device directory (development and CI only).\n");
    for (id, key) in entries {
        out.push_str("[[devices]]\nid = \"");
        out.push_str(&id.to_hex_unredacted());
        out.push_str("\"\nauth_key = \"");
        out.push_str(&hex::encode(key));
        out.push_str("\"\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};

    fn dev(b: u8) -> DeviceId {
        DeviceId::from_bytes([b; 16])
    }

    #[test]
    fn verifies_known_devices_only() {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[3; 32]).unwrap();
        let mut pk = [0u8; 32];
        pk.copy_from_slice(pair.public_key().as_ref());
        let dir = Directory::parse(&render(&[(dev(1), pk)])).unwrap();
        assert_eq!(dir.len(), 1);
        let sig = pair.sign(b"msg");
        assert!(dir.verify(&dev(1), b"msg", sig.as_ref()));
        assert!(!dir.verify(&dev(1), b"other", sig.as_ref()));
        assert!(!dir.verify(&dev(2), b"msg", sig.as_ref()));
        assert!(!dir.verify(&dev(1), b"msg", &[0; 64]));
    }

    #[test]
    fn rejects_bad_files_without_echoing_them() {
        assert!(matches!(
            Directory::parse("devices = 3"),
            Err(DirectoryError::Malformed)
        ));
        let e = Directory::parse("[[devices]]\nid = \"zz\"\nauth_key = \"00\"\n").unwrap_err();
        assert_eq!(e.to_string(), "device directory entry 0 is invalid");
        let dup = render(&[(dev(1), [0; 32]), (dev(1), [1; 32])]);
        assert!(matches!(
            Directory::parse(&dup),
            Err(DirectoryError::Entry(1))
        ));
    }

    #[test]
    fn device_list_check() {
        let alice = AccountId::from_bytes([0xA; 16]);
        let bob = AccountId::from_bytes([0xB; 16]);
        let dir = Directory::from_accounts([
            (dev(1), [0; 32], alice),
            (dev(2), [0; 32], alice),
            (dev(3), [0; 32], bob),
            (dev(4), [0; 32], bob),
        ]);
        // Alice's device 1 to Bob (both devices) and her own other device: complete.
        assert_eq!(
            dir.check_devices(&dev(1), &[dev(3), dev(4), dev(2)]),
            Ok(())
        );
        // Not syncing to her own devices is allowed (her account is not addressed).
        assert_eq!(dir.check_devices(&dev(1), &[dev(3), dev(4)]), Ok(()));
        // Bob's device 4 left out, an unknown device added.
        let m = dir.check_devices(&dev(1), &[dev(3), dev(9)]).unwrap_err();
        assert_eq!(m.missing, vec![dev(4)]);
        assert_eq!(m.extra, vec![dev(9)]);
        // Large sends use sets and give the same answer.
        let mut many: Vec<DeviceId> = (100..200).map(dev).collect();
        many.push(dev(3));
        let m = dir.check_devices(&dev(1), &many).unwrap_err();
        assert_eq!(m.missing, vec![dev(4)]);
        assert_eq!(m.extra.len(), 100);
    }

    #[test]
    fn pending_devices_authenticate_but_are_not_recipients() {
        let bob = AccountId::from_bytes([0xB; 16]);
        let alice = AccountId::from_bytes([0xA; 16]);
        let dir = Directory::from_accounts([
            (dev(1), [0; 32], alice),
            (dev(3), [0; 32], bob),
            (dev(4), [0; 32], bob),
        ])
        .with_pending([dev(4), dev(9)]);
        // Still known (it authenticates), but no one must encrypt to it.
        assert!(dir.contains(&dev(4)));
        assert_eq!(dir.check_devices(&dev(1), &[dev(3)]), Ok(()));
        // Addressing it is refused as extra, as for a device that does not exist.
        let m = dir.check_devices(&dev(1), &[dev(3), dev(4)]).unwrap_err();
        assert_eq!(m.extra, vec![dev(4)]);
        assert_eq!(m.missing, Vec::<DeviceId>::new());
        // The pending device itself may send to its account's listed devices.
        assert_eq!(dir.check_devices(&dev(4), &[dev(3)]), Ok(()));
    }

    fn row(device: DeviceId, account: AccountId, pending: bool) -> DirectoryRow {
        DirectoryRow {
            device,
            account,
            key: [9; 32],
            pending,
        }
    }

    fn access(account: AccountId, requests_off: bool) -> AccessRow {
        AccessRow {
            account,
            key: Some([1; 16]),
            open: false,
            requests_off,
            groups_contacts: false,
            approval_key: None,
        }
    }

    #[test]
    fn a_patch_replaces_exactly_the_changed_accounts() {
        let [alice, bob, carol] = [0xA, 0xB, 0xC].map(|b| AccountId::from_bytes([b; 16]));
        let before = Directory::default().patched(
            1,
            &[],
            [
                row(dev(1), alice, false),
                row(dev(3), bob, false),
                row(dev(4), bob, true),
                row(dev(5), carol, false),
            ],
            [
                access(alice, false),
                access(bob, false),
                access(carol, false),
            ],
        );
        // Bob's device 4 got listed, 3 was removed and 6 linked; Carol deleted her account.
        let after = before.patched(
            4,
            &[bob, carol],
            [row(dev(4), bob, false), row(dev(6), bob, true)],
            [access(bob, true)],
        );
        assert_eq!(after.version(), 4);
        assert_eq!(after.listed_devices(&bob).collect::<Vec<_>>(), [dev(4)]);
        assert_eq!(after.listed_account(&dev(6)), None);
        assert!(after.contains(&dev(6)), "pending, but it authenticates");
        assert!(!after.contains(&dev(3)) && !after.contains(&dev(5)));
        assert!(after.access(&bob).requests_off);
        assert_eq!(after.access(&carol), Access::default(), "closed");
        assert_eq!(after.len(), 3);
        // Alice is untouched, and a reader of the older snapshot sees what it saw.
        assert_eq!(after.account_of(&dev(1)), Some(alice));
        assert_eq!(before.listed_devices(&bob).collect::<Vec<_>>(), [dev(3)]);
        assert!(before.contains(&dev(5)));
    }
}
