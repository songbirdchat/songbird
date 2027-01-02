//! Encrypted profiles, avatars and unidentified-access keys.

use bytes::Bytes;
use songbird_surreal::Value;
use songbird_types::{AccountId, DeviceId};

use crate::{Registry, RegistryError, bytes, id16, id32, int, rows, var};

/// A recipient account's sealed-sender settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessKey {
    /// The account.
    pub account: AccountId,
    /// Its unidentified-access key, if it set a profile.
    pub key: Option<[u8; 16]>,
    /// Anyone may send to it sealed.
    pub open: bool,
}

impl Registry {
    /// Stores an account's encrypted profile, its access key and whether anyone may send to it
    /// (sealed or identified, without a request); the version must exceed the stored one. Bumps
    /// the directory version: the send path checks access keys from the directory snapshot.
    /// The primary's call ([`Registry::put_profile_as`]).
    ///
    /// # Errors
    /// [`RegistryError::Rollback`].
    pub async fn put_profile(
        &self,
        account: &AccountId,
        version: u64,
        blob: &[u8],
        access_key: &[u8; 16],
        open: bool,
    ) -> Result<(), RegistryError> {
        self.put_profile_as(account, version, blob, access_key, open, true)
            .await
    }

    /// [`Registry::put_profile`] from a device that may or may not be the primary. Opening the
    /// account ("anyone may send", false to true) loosens who reaches it, so only the primary may;
    /// a linked device may keep it as it is or close it. Checked in the transaction.
    ///
    /// # Errors
    /// [`RegistryError::Rollback`]; [`RegistryError::NotPrimary`] for a linked device opening the
    /// account; [`RegistryError::Supervised`] for opening an account whose parent turned message
    /// requests off (an open account would let strangers in without a request).
    pub async fn put_profile_as(
        &self,
        account: &AccountId,
        version: u64,
        blob: &[u8],
        access_key: &[u8; 16],
        open: bool,
        primary: bool,
    ) -> Result<(), RegistryError> {
        // A concurrent update of directory:v can abort an otherwise fresh
        // profile. Retry the whole transaction so every guard is checked again.
        self.retry(
            concat!(
                "BEGIN TRANSACTION;
                 IF account:[$a].deleting != false { THROW 'songbird:rollback' };
                 IF (account:[$a].profile_v ?? -1) >= $v { THROW 'songbird:rollback' };
                 IF $o AND !$primary AND !(account:[$a].uak_open ?? false) {
                   THROW 'songbird:primary' };
                 IF $o AND (account:[$a].sv_requests ?? false) { THROW 'songbird:supervised' };
                 UPDATE account:[$a] SET profile = $p, profile_v = $v, uak = $k, uak_open = $o
                   RETURN NONE;",
                directory_changed!("[$a]"),
                "COMMIT TRANSACTION;"
            ),
            || {
                vec![
                    var("a", bytes(account.as_bytes())),
                    var("v", int(version)),
                    var("p", bytes(blob)),
                    var("k", bytes(access_key)),
                    var("o", Value::Bool(open)),
                    var("primary", Value::Bool(primary)),
                ]
            },
            |k| match k {
                "Thrown:rollback" => Some(RegistryError::Rollback),
                "Thrown:primary" => Some(RegistryError::NotPrimary),
                "Thrown:supervised" => Some(RegistryError::Supervised),
                _ => None,
            },
            |_| Ok(()),
        )
        .await
        .inspect(|()| self.note_directory_change())
    }

    /// An account's encrypted profile and its version (none for an account being deleted).
    ///
    /// # Errors
    /// [`RegistryError`].
    pub async fn profile(
        &self,
        account: &AccountId,
    ) -> Result<Option<(Bytes, u64)>, RegistryError> {
        let v = self
            .db
            .query1(
                "SELECT profile, profile_v FROM ONLY account:[$a] WHERE deleting = false;",
                vec![var("a", bytes(account.as_bytes()))],
            )
            .await?;
        let (Some(b), Some(n)) = (
            v.get("profile").and_then(|b| b.as_bytes().cloned()),
            v.get("profile_v")
                .and_then(Value::as_i64)
                .and_then(|n| u64::try_from(n).ok()),
        ) else {
            return Ok(None);
        };
        Ok(Some((b, n)))
    }

    /// Records an avatar object **before** it is uploaded, already marked replaced, so an upload
    /// that never completes (or a crash before [`Registry::make_avatar_current`]) is swept.
    ///
    /// # Errors
    /// [`RegistryError`].
    pub async fn reserve_avatar(
        &self,
        account: &AccountId,
        id: &[u8; 32],
    ) -> Result<(), RegistryError> {
        self.db
            .query(
                "CREATE avatar:[$i] SET account = $a, at = time::now(), replaced_at = time::now()
                   RETURN NONE;",
                vec![var("a", bytes(account.as_bytes())), var("i", bytes(id))],
            )
            .await?;
        Ok(())
    }

    /// Makes an uploaded avatar the account's current one; the previous one is marked replaced in
    /// the same transaction (the worker deletes replaced ones after an hour).
    ///
    /// # Errors
    /// [`RegistryError`].
    pub async fn make_avatar_current(
        &self,
        account: &AccountId,
        id: &[u8; 32],
    ) -> Result<(), RegistryError> {
        // A profile write or another upload can touch the account at commit.
        // Retry only the database transaction, including both ownership checks.
        self.retry(
            "BEGIN TRANSACTION;
                 IF account:[$a].deleting != false { THROW 'songbird:gone' };
                 IF avatar:[$i].account != $a { THROW 'songbird:gone' };
                 UPDATE avatar SET replaced_at = time::now()
                   WHERE account = $a AND replaced_at = NONE RETURN NONE;
                 UPDATE avatar:[$i] SET replaced_at = NONE RETURN NONE;
                 UPDATE account:[$a] SET avatar = $i RETURN NONE;
                 COMMIT TRANSACTION;",
            || vec![var("a", bytes(account.as_bytes())), var("i", bytes(id))],
            |_| None,
            |_| Ok(()),
        )
        .await
    }

    /// [`Registry::reserve_avatar`] then [`Registry::make_avatar_current`] (tests, tools).
    ///
    /// # Errors
    /// [`RegistryError`].
    pub async fn add_avatar(
        &self,
        account: &AccountId,
        id: &[u8; 32],
    ) -> Result<(), RegistryError> {
        self.reserve_avatar(account, id).await?;
        self.make_avatar_current(account, id).await
    }

    /// Whether an avatar object is an account's current one (only those are served).
    ///
    /// # Errors
    /// [`RegistryError`].
    pub async fn avatar_current(&self, id: &[u8; 32]) -> Result<bool, RegistryError> {
        let all = self
            .db
            .query(
                "LET $acc = avatar:[$i].account;
                 RETURN $acc != NONE AND account:[$acc].avatar = $i
                   AND account:[$acc].deleting = false;",
                vec![var("i", bytes(id))],
            )
            .await?;
        Ok(matches!(all.last(), Some(Value::Bool(true))))
    }

    /// Every avatar object of an account (for its deletion).
    ///
    /// # Errors
    /// [`RegistryError`].
    pub async fn avatars_of(&self, account: &AccountId) -> Result<Vec<[u8; 32]>, RegistryError> {
        let v = self
            .db
            .query1(
                "SELECT VALUE meta::id(id)[0] FROM avatar WHERE account = $a;",
                vec![var("a", bytes(account.as_bytes()))],
            )
            .await?;
        rows(v)
            .iter()
            .map(|x| id32(x).ok_or(RegistryError::Shape))
            .collect()
    }

    /// Avatar objects replaced (or never completed) more than an hour ago.
    ///
    /// # Errors
    /// [`RegistryError`].
    pub async fn stale_avatars(&self, limit: usize) -> Result<Vec<[u8; 32]>, RegistryError> {
        let v = self
            .db
            .query1(
                "SELECT VALUE meta::id(id)[0] FROM avatar
                   WHERE replaced_at != NONE AND replaced_at < time::now() - 1h LIMIT $n;",
                vec![var("n", int(u64::try_from(limit).unwrap_or(u64::MAX)))],
            )
            .await?;
        rows(v)
            .iter()
            .map(|x| id32(x).ok_or(RegistryError::Shape))
            .collect()
    }

    /// Removes an avatar record (after its object is deleted).
    ///
    /// # Errors
    /// [`RegistryError`].
    pub async fn delete_avatar(&self, id: &[u8; 32]) -> Result<(), RegistryError> {
        self.db
            .query("DELETE avatar:[$i] RETURN NONE;", vec![var("i", bytes(id))])
            .await?;
        Ok(())
    }

    /// The sealed-sender settings of the accounts that own `devices` (enabled, listed devices;
    /// accounts being deleted are left out).
    ///
    /// # Errors
    /// [`RegistryError`].
    pub async fn access_keys(&self, devices: &[DeviceId]) -> Result<Vec<AccessKey>, RegistryError> {
        let ds: Vec<Value> = devices.iter().map(|d| bytes(d.as_bytes())).collect();
        // Each device read by its record ID: a `WHERE meta::id(id)[0] INSIDE $ds` filter scans the
        // whole device table, on every sealed send (16 s at 30,000 devices, SEALED-load).
        let v = self
            .db
            .query1(
                "RETURN array::distinct(array::filter(array::map($ds, |$d|
                   (SELECT VALUE account FROM ONLY device:[$d]
                      WHERE disabled = false AND pending != true)), |$v| $v != NONE));",
                vec![var("ds", Value::Array(ds))],
            )
            .await?;
        let mut accounts: Vec<[u8; 16]> = rows(v).iter().filter_map(id16).collect();
        accounts.sort_unstable();
        accounts.dedup();
        let mut out = Vec::with_capacity(accounts.len());
        for a in accounts {
            let r = self
                .db
                .query1(
                    "SELECT uak, uak_open FROM ONLY account:[$a] WHERE deleting = false;",
                    vec![var("a", bytes(&a))],
                )
                .await?;
            if r.is_absent() {
                continue;
            }
            out.push(AccessKey {
                account: AccountId::from_bytes(a),
                key: r
                    .get("uak")
                    .and_then(|b| b.as_bytes())
                    .and_then(|b| <[u8; 16]>::try_from(b.as_ref()).ok()),
                open: matches!(r.get("uak_open"), Some(Value::Bool(true))),
            });
        }
        Ok(out)
    }
}
