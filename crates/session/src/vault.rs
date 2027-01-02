//! Device secrets at rest.
//! [`crate::Platform`] supplies the vault key from the platform's secure store.
//! Encrypting the entire file also protects the account and server names.
//!
//! File: `SBV1` | nonce (12) | AES-256-GCM(vault key, nonce, items, aad = [`AAD`]).
//! Items: count (u16) then, each, name length (u8) | name | value length (u32) | value.
//!
//! Every change is written to a temporary file in the same directory, flushed to disk and
//! renamed over the old one, so a crash leaves the old vault or the new one, never half of
//! either. A file that doesn't open under the key is never overwritten: the key may be the
//! wrong one for now (another key store, a restore), and writing would destroy what it seals.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use zeroize::Zeroizing;

use crate::platform::VaultKey;

/// The vault's file in the core's data directory.
pub(crate) const FILE: &str = "songbird-vault.bin";
const MAGIC: &[u8; 4] = b"SBV1";
const AAD: &[u8] = b"songbird.v1/core-vault\0";
const NONCE_LEN: usize = 12;
/// The most a vault may hold: a handful of seeds and keys, far below this.
const MAX_FILE: usize = 1 << 20;
const MAX_ITEMS: usize = 1024;

/// Why the vault couldn't be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VaultError {
    /// The file doesn't open under this key (another key, or not a vault). Nothing was changed.
    #[error("the vault doesn't open with this device's key")]
    Locked,
    /// The file is damaged (too short, too long, or its items don't parse after opening).
    #[error("the vault is damaged")]
    Damaged,
    /// Reading or writing the file failed.
    #[error("the vault couldn't be read or written: {0}")]
    Io(String),
    /// A name or value beyond the vault's bounds.
    #[error("the vault can't hold that")]
    TooLarge,
}

type Items = BTreeMap<String, Zeroizing<Vec<u8>>>;

/// The vault of one data directory.
pub(crate) struct Vault {
    path: PathBuf,
    key: LessSafeKey,
    items: Mutex<Items>,
}

impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Names only say which secrets exist; even those stay out of logs.
        f.debug_struct("Vault").finish_non_exhaustive()
    }
}

fn io(e: &std::io::Error) -> VaultError {
    VaultError::Io(e.kind().to_string())
}

impl Vault {
    /// Opens the vault in `dir` under `key`, or an empty one when there is no file yet.
    ///
    /// # Errors
    /// [`VaultError::Locked`] when the file doesn't open under `key`; [`VaultError::Damaged`]
    /// or [`VaultError::Io`] otherwise.
    pub(crate) fn open(dir: &Path, key: &VaultKey) -> Result<Self, VaultError> {
        let unbound = UnboundKey::new(&AES_256_GCM, &key[..]).map_err(|_| VaultError::Locked)?;
        let key = LessSafeKey::new(unbound);
        // The data directory may not exist yet (an app's first launch): made here, owner-only.
        let mut mkdir = std::fs::DirBuilder::new();
        mkdir.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut mkdir, 0o700);
        mkdir.create(dir).map_err(|e| io(&e))?;
        let path = dir.join(FILE);
        let items = match std::fs::read(&path) {
            Ok(bytes) => open_items(&key, &bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Items::new(),
            Err(e) => return Err(io(&e)),
        };
        Ok(Self {
            path,
            key,
            items: Mutex::new(items),
        })
    }

    fn items(&self) -> std::sync::MutexGuard<'_, Items> {
        self.items.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The value of `name`.
    #[must_use]
    pub(crate) fn get(&self, name: &str) -> Option<Zeroizing<Vec<u8>>> {
        self.items().get(name).cloned()
    }

    /// The value of `name` as exactly `N` bytes.
    #[must_use]
    pub(crate) fn get_array<const N: usize>(&self, name: &str) -> Option<Zeroizing<[u8; N]>> {
        let v = self.get(name)?;
        let mut out = Zeroizing::new([0u8; N]);
        if v.len() != N {
            return None;
        }
        out.copy_from_slice(&v);
        Some(out)
    }

    /// Sets several values at once, in one write.
    ///
    /// # Errors
    /// [`VaultError::TooLarge`] or [`VaultError::Io`]; the vault is unchanged then.
    pub(crate) fn put_all(&self, values: &[(&str, &[u8])]) -> Result<(), VaultError> {
        let mut items = self.items();
        let mut next = items.clone();
        for (name, value) in values {
            next.insert((*name).to_owned(), Zeroizing::new(value.to_vec()));
        }
        self.write(&next)?;
        *items = next;
        Ok(())
    }

    /// Removes every item, in one write: with the store's key gone, what the store held can't be
    /// read again even where its file outlives the erase.
    ///
    /// # Errors
    /// [`VaultError::Io`].
    pub(crate) fn clear(&self) -> Result<(), VaultError> {
        let mut items = self.items();
        let next = Items::new();
        self.write(&next)?;
        *items = next;
        Ok(())
    }

    /// Sets `name` to `value`.
    ///
    /// # Errors
    /// As [`Vault::put_all`].
    pub(crate) fn put(&self, name: &str, value: &[u8]) -> Result<(), VaultError> {
        self.put_all(&[(name, value)])
    }

    /// Reject a stale connection writing after account erasure or another rotation.
    pub(crate) fn replace_device_item(
        &self,
        device: &[u8; 16],
        name: &str,
        previous: Option<&[u8]>,
        value: &[u8],
    ) -> Result<(), VaultError> {
        let mut items = self.items();
        if items.get(crate::core::item::DEVICE).map(|v| v.as_slice()) != Some(device)
            || items.get(name).map(|v| v.as_slice()) != previous
        {
            return Err(VaultError::Damaged);
        }
        let mut next = items.clone();
        next.insert(name.to_owned(), Zeroizing::new(value.to_vec()));
        self.write(&next)?;
        *items = next;
        Ok(())
    }
    fn write(&self, items: &Items) -> Result<(), VaultError> {
        let plain = encode(items)?;
        let nonce: [u8; NONCE_LEN] = crate::wire::random();
        let mut sealed = plain.to_vec();
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(AAD),
                &mut sealed,
            )
            .map_err(|_| VaultError::TooLarge)?;
        let mut file = Vec::with_capacity(MAGIC.len() + NONCE_LEN + sealed.len());
        file.extend_from_slice(MAGIC);
        file.extend_from_slice(&nonce);
        file.extend_from_slice(&sealed);
        if file.len() > MAX_FILE {
            return Err(VaultError::TooLarge);
        }
        let dir = self
            .path
            .parent()
            .ok_or(VaultError::Io("no directory".into()))?;
        let tmp = dir.join(format!("{FILE}.tmp"));
        {
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create(true).truncate(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
            let mut f = opts.open(&tmp).map_err(|e| io(&e))?;
            f.write_all(&file).map_err(|e| io(&e))?;
            f.sync_all().map_err(|e| io(&e))?;
        }
        std::fs::rename(&tmp, &self.path).map_err(|e| io(&e))?;
        // The rename itself, on disk (where the platform allows opening a directory).
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
        Ok(())
    }
}

fn open_items(key: &LessSafeKey, bytes: &[u8]) -> Result<Items, VaultError> {
    if bytes.len() > MAX_FILE {
        return Err(VaultError::Damaged);
    }
    let rest = bytes.strip_prefix(MAGIC).ok_or(VaultError::Locked)?;
    let (nonce, sealed) = rest
        .split_at_checked(NONCE_LEN)
        .ok_or(VaultError::Damaged)?;
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| VaultError::Damaged)?;
    let mut buf = Zeroizing::new(sealed.to_vec());
    let plain = key
        .open_in_place(nonce, Aad::from(AAD), &mut buf)
        .map_err(|_| VaultError::Locked)?;
    decode(plain)
}

fn encode(items: &Items) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    if items.len() > MAX_ITEMS {
        return Err(VaultError::TooLarge);
    }
    let mut out = Zeroizing::new(Vec::new());
    let count = u16::try_from(items.len()).map_err(|_| VaultError::TooLarge)?;
    out.extend_from_slice(&count.to_be_bytes());
    for (name, value) in items {
        let n = u8::try_from(name.len()).map_err(|_| VaultError::TooLarge)?;
        let v = u32::try_from(value.len()).map_err(|_| VaultError::TooLarge)?;
        out.push(n);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&v.to_be_bytes());
        out.extend_from_slice(value);
    }
    Ok(out)
}

fn decode(plain: &[u8]) -> Result<Items, VaultError> {
    fn take<'a>(b: &mut &'a [u8], n: usize) -> Result<&'a [u8], VaultError> {
        let (head, tail) = b.split_at_checked(n).ok_or(VaultError::Damaged)?;
        *b = tail;
        Ok(head)
    }
    let mut b = plain;
    let count = u16::from_be_bytes(
        take(&mut b, 2)?
            .try_into()
            .map_err(|_| VaultError::Damaged)?,
    );
    if usize::from(count) > MAX_ITEMS {
        return Err(VaultError::Damaged);
    }
    let mut items = Items::new();
    for _ in 0..count {
        let n = usize::from(*take(&mut b, 1)?.first().ok_or(VaultError::Damaged)?);
        let name = std::str::from_utf8(take(&mut b, n)?).map_err(|_| VaultError::Damaged)?;
        let v = u32::from_be_bytes(
            take(&mut b, 4)?
                .try_into()
                .map_err(|_| VaultError::Damaged)?,
        );
        let v = usize::try_from(v).map_err(|_| VaultError::Damaged)?;
        let value = take(&mut b, v)?;
        if items
            .insert(name.to_owned(), Zeroizing::new(value.to_vec()))
            .is_some()
        {
            return Err(VaultError::Damaged);
        }
    }
    if !b.is_empty() {
        return Err(VaultError::Damaged);
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(b: u8) -> VaultKey {
        VaultKey::new([b; 32])
    }

    #[test]
    fn values_survive_a_reopen_and_nothing_reads_in_the_clear() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path(), &key(1)).unwrap();
        assert_eq!(v.get("account"), None);
        v.put_all(&[("account", b"alice-account-16"), ("seed", &[7; 32])])
            .unwrap();
        let raw = std::fs::read(dir.path().join(FILE)).unwrap();
        assert!(raw.starts_with(MAGIC));
        assert!(!raw.windows(5).any(|w| w == b"alice"), "sealed, names too");
        assert!(!raw.windows(7).any(|w| w == b"account"));
        let again = Vault::open(dir.path(), &key(1)).unwrap();
        assert_eq!(
            again.get("account").as_deref().map(Vec::as_slice),
            Some(&b"alice-account-16"[..])
        );
        assert_eq!(again.get_array::<32>("seed").as_deref(), Some(&[7; 32]));
        assert_eq!(
            again.get_array::<16>("account").map(|a| *a),
            Some(*b"alice-account-16")
        );
        assert_eq!(again.get_array::<32>("account"), None);
    }

    #[test]
    fn a_first_launch_makes_the_data_directory_owner_only() {
        let parent = tempfile::tempdir().unwrap();
        let dir = parent.path().join("Application Support").join("Songbird");
        Vault::open(&dir, &key(1)).unwrap().put("x", b"y").unwrap();
        assert!(dir.join(FILE).is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "nobody else may list it");
        }
    }

    #[test]
    fn another_key_opens_nothing_and_overwrites_nothing() {
        let dir = tempfile::tempdir().unwrap();
        Vault::open(dir.path(), &key(1))
            .unwrap()
            .put("db", &[9; 32])
            .unwrap();
        let before = std::fs::read(dir.path().join(FILE)).unwrap();
        assert_eq!(
            Vault::open(dir.path(), &key(2)).err(),
            Some(VaultError::Locked)
        );
        assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), before);
        assert!(
            Vault::open(dir.path(), &key(1))
                .unwrap()
                .get("db")
                .is_some()
        );
    }

    #[test]
    fn a_tampered_or_foreign_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        Vault::open(dir.path(), &key(1))
            .unwrap()
            .put("x", b"y")
            .unwrap();
        let path = dir.path().join(FILE);
        let mut raw = std::fs::read(&path).unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 1;
        std::fs::write(&path, &raw).unwrap();
        assert_eq!(
            Vault::open(dir.path(), &key(1)).err(),
            Some(VaultError::Locked)
        );
        std::fs::write(&path, b"{\"not\":\"a vault\"}").unwrap();
        assert_eq!(
            Vault::open(dir.path(), &key(1)).err(),
            Some(VaultError::Locked)
        );
        std::fs::write(&path, b"SBV1short").unwrap();
        assert_eq!(
            Vault::open(dir.path(), &key(1)).err(),
            Some(VaultError::Damaged)
        );
    }

    #[test]
    fn items_parse_strictly() {
        let mut items = Items::new();
        items.insert("a".into(), Zeroizing::new(vec![1, 2]));
        let plain = encode(&items).unwrap();
        assert_eq!(decode(&plain).unwrap(), items);
        let mut longer = plain.to_vec();
        longer.push(0);
        assert_eq!(decode(&longer), Err(VaultError::Damaged));
        assert_eq!(decode(&plain[..plain.len() - 1]), Err(VaultError::Damaged));
        assert_eq!(decode(&[0xff, 0xff]), Err(VaultError::Damaged));
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_the_owners_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        Vault::open(dir.path(), &key(1))
            .unwrap()
            .put("x", b"y")
            .unwrap();
        let mode = std::fs::metadata(dir.path().join(FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
