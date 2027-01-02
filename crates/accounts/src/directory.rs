//! The directory change log: which accounts' devices or send settings changed, so a node patches
//! its snapshot instead of reading every device again.
//!
//! Each transaction that changes what [`Registry::load_directory`] or
//! [`Registry::load_access`] answers raises `directory:v` and writes one `dirlog` row under the
//! new version, in that same transaction ([`directory_changed!`]). A row names accounts only: no
//! time, no kind of change. The transaction also deletes the row [`LOG_KEPT`] versions back, so
//! the log is bounded and needs no sweep; deleting an account deletes the rows that name it.
//!
//! A reader further behind than the log reaches, or one that finds a version without a row,
//! loads the directory whole.

use songbird_surreal::Value;
use songbird_types::{AccountId, DeviceId};
use tokio::sync::watch;

use crate::blocks::AccessRow;
use crate::{AUTH_KEY_LEN, Registry, RegistryError, first_int, id16, id32, int, u64_of, var};

/// `SurrealQL` that raises the directory version and logs `$accounts` (an array expression) as
/// changed. Every transaction that changes a device's account, key, pending or disabled state,
/// or an account's send settings, contains it. Keep the literal in step with [`LOG_KEPT`].
macro_rules! directory_changed {
    ($accounts:literal) => {
        concat!(
            "
                 LET $dirv = (UPDATE ONLY directory:v SET version += 1 RETURN VALUE version);
                 UPSERT dirlog:[$dirv] SET accounts = ",
            $accounts,
            " RETURN NONE;
                 DELETE dirlog:[$dirv - 1024] RETURN NONE;
                 "
        )
    };
}

/// Changes the log holds: how far behind a reader may be and still catch up from it.
pub(crate) const LOG_KEPT: u64 = 1_024;

/// An enabled device, as delivery's directory holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirectoryRow {
    /// The device.
    pub device: DeviceId,
    /// Its account.
    pub account: AccountId,
    /// Its Ed25519 authentication key.
    pub key: [u8; AUTH_KEY_LEN],
    /// Linked, not yet in a signed list.
    pub pending: bool,
}

/// What happened to the directory since a version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirectoryStep {
    /// Nothing.
    Unchanged,
    /// These accounts changed. `devices` and `access` are all they have now: an account in
    /// neither is gone.
    Changed {
        /// The accounts, each once.
        accounts: Vec<AccountId>,
        /// Their enabled devices.
        devices: Vec<DirectoryRow>,
        /// Their send settings.
        access: Vec<AccessRow>,
    },
    /// The log does not reach back that far: load the directory whole.
    Unknown,
}

/// The answer to [`Registry::directory_changes`], read in one snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryPoll {
    /// The directory version now.
    pub version: i64,
    /// The store generation now ([`Registry::store_generation`]).
    pub generation: u64,
    /// What changed.
    pub step: DirectoryStep,
}

fn device_rows(v: &Value) -> Result<Vec<DirectoryRow>, RegistryError> {
    v.as_array()
        .ok_or(RegistryError::Shape)?
        .iter()
        .map(|r| {
            Ok(DirectoryRow {
                device: r
                    .get("d")
                    .and_then(id16)
                    .map(DeviceId::from_bytes)
                    .ok_or(RegistryError::Shape)?,
                account: r
                    .get("a")
                    .and_then(id16)
                    .map(AccountId::from_bytes)
                    .ok_or(RegistryError::Shape)?,
                key: r.get("k").and_then(id32).ok_or(RegistryError::Shape)?,
                pending: matches!(r.get("p"), Some(Value::Bool(true))),
            })
        })
        .collect()
}

impl Registry {
    /// Ticks after each directory change committed through this handle: what a process wakes its
    /// own follower with, and tells the other nodes about. Changes made elsewhere do not tick.
    #[must_use]
    pub fn directory_changed_here(&self) -> watch::Receiver<u64> {
        self.directory.subscribe()
    }

    /// Notes a committed directory change.
    pub(crate) fn note_directory_change(&self) {
        self.directory.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// The directory version: raised by every change to accounts or devices.
    ///
    /// # Errors
    /// [`RegistryError`].
    pub async fn directory_version(&self) -> Result<i64, RegistryError> {
        let v = self
            .db
            .query1("SELECT VALUE version FROM ONLY directory:v;", Vec::new())
            .await?;
        first_int(&v).ok_or(RegistryError::Shape)
    }

    /// What changed in the directory since version `since`: one round trip, one snapshot, and
    /// work in proportion to the change.
    ///
    /// # Errors
    /// [`RegistryError`].
    pub async fn directory_changes(&self, since: i64) -> Result<DirectoryPoll, RegistryError> {
        let results = self
            .db
            .query(
                "BEGIN TRANSACTION;
                 LET $v = (SELECT VALUE version FROM ONLY directory:v);
                 LET $log = IF $v > $since AND $v - $since <= $kept {
                   (SELECT VALUE accounts FROM dirlog:[$since + 1]..=[$v])
                 } ELSE { [] };
                 LET $ids = array::distinct(array::flatten($log));
                 RETURN [
                   $v,
                   (SELECT VALUE generation FROM ONLY store:g),
                   array::len($log),
                   $ids,
                   IF array::len($ids) = 0 { [] } ELSE {
                     (SELECT meta::id(id)[0] AS d, account AS a, key AS k, pending AS p FROM device
                       WHERE account INSIDE $ids AND disabled = false)
                   },
                   IF array::len($ids) = 0 { [] } ELSE {
                     (SELECT meta::id(id)[0] AS a, uak, uak_open, requests_off, grp_contacts,
                         grp_approval
                       FROM $ids.map(|$i| type::record('account', [$i])) WHERE deleting = false)
                   }
                 ];
                 COMMIT TRANSACTION;",
                vec![var("since", Value::Int(since)), var("kept", int(LOG_KEPT))],
            )
            .await?;
        // The transaction's one array answer; its `LET`s answer nothing.
        let answer = results
            .iter()
            .rev()
            .find_map(Value::as_array)
            .ok_or(RegistryError::Shape)?;
        let [version, generation, logged, accounts, devices, access] = answer else {
            return Err(RegistryError::Shape);
        };
        let version = version.as_i64().ok_or(RegistryError::Shape)?;
        let step = if version == since {
            DirectoryStep::Unchanged
        } else if logged.as_i64() == version.checked_sub(since) {
            DirectoryStep::Changed {
                accounts: accounts
                    .as_array()
                    .ok_or(RegistryError::Shape)?
                    .iter()
                    .map(|a| {
                        id16(a)
                            .map(AccountId::from_bytes)
                            .ok_or(RegistryError::Shape)
                    })
                    .collect::<Result<_, _>>()?,
                devices: device_rows(devices)?,
                access: AccessRow::read_all(access)?,
            }
        } else {
            DirectoryStep::Unknown
        };
        Ok(DirectoryPoll {
            version,
            generation: u64_of(generation).ok_or(RegistryError::Shape)?,
            step,
        })
    }

    /// Every enabled device, in one snapshot: delivery's directory.
    ///
    /// # Errors
    /// [`RegistryError`].
    pub async fn load_directory(&self) -> Result<Vec<DirectoryRow>, RegistryError> {
        let v = self
            .db
            .query1(
                "SELECT meta::id(id)[0] AS d, account AS a, key AS k, pending AS p FROM device
                   WHERE disabled = false;",
                Vec::new(),
            )
            .await?;
        device_rows(&v)
    }
}
