//! The core's own records, kept in the account's store (`SQLCipher`, under the vault's store key)
//! beside app-core's: what this device knows that app-core doesn't keep (contacts' names, drafts,
//! the synced-records replica, device-only settings). Every key is under `app.`, so none can
//! meet one of app-core's. Read and written only on the actor's thread, like the rest of the
//! store.

use serde::Serialize;
use serde::de::DeserializeOwned;
use songbird_app_core::store::Store;

/// The keys the core uses.
pub(crate) mod key {
    /// Contacts' names: their profile's name and the username typed to reach them.
    pub(crate) const NAMES: &str = "app.names";
    /// The names the user saved, by username (lowercase): the address book's, kept where names
    /// are read (`contacts.rs` writes them, from the synced records).
    pub(crate) const SAVED_NAMES: &str = "app.saved_names";
    /// This account's own profile (name, about, status, links) and username.
    pub(crate) const PROFILE: &str = "app.profile";
    /// The synced-records replica ([`crate::records`]).
    pub(crate) const RECORDS: &str = "app.records";
    /// Settings that stay on this device.
    pub(crate) const DEVICE_SETTINGS: &str = "app.device_settings";
    /// Unsent drafts per chat.
    pub(crate) const DRAFTS: &str = "app.drafts";
    /// The app lock's salt and passcode hash (`applock.rs`): this device's only.
    pub(crate) const APP_LOCK: &str = "app.app_lock";
    /// The app lock's wrong guesses and the wait left.
    pub(crate) const APP_LOCK_TRIES: &str = "app.app_lock_tries";
    /// Chats locked on this device (never synced: a lock is about who holds the device).
    pub(crate) const LOCKED: &str = "app.locked";
    /// Names this device gave the account's devices.
    pub(crate) const DEVICE_NAMES: &str = "app.device_names";
    /// Names the account's other devices gave themselves, by device (hex).
    pub(crate) const HEARD_NAMES: &str = "app.heard_device_names";
    /// The name this device last told the others.
    pub(crate) const NAME_TOLD: &str = "app.device_name_told";
    /// When the call history was last cleared, on any of this account's devices.
    pub(crate) const CALL_HISTORY_CLEARED: &str = "app.call_history_cleared";
    /// Calls taken out of the history (the latest 300), so a late copy doesn't bring one back.
    pub(crate) const CALL_HISTORY_REMOVED: &str = "app.call_history_removed";
    /// The invite codes this account made (the server keeps no per-inviter list).
    pub(crate) const MY_INVITES: &str = "app.my_invites";
    /// The username link (PROTOCOL §4.3).
    pub(crate) const USERNAME_LINK: &str = "app.username_link";
    /// The call history.
    pub(crate) const CALL_HISTORY: &str = "app.call_history";
    /// Whether the history from the main phone was taken here: once only.
    pub(crate) const HISTORY_TAKEN: &str = "app.history_taken";
    /// The backup settings (device-only, with the destination's sign-in).
    pub(crate) const BACKUP: &str = "app.backup";
    /// Each backup's last generation and manifest hash seen, against rollback.
    pub(crate) const BACKUP_SEEN: &str = "app.backup_seen";
    /// When the last backup finished, and what it uploaded.
    pub(crate) const BACKUP_LAST: &str = "app.backup_last";
    /// The token key a development build pinned on first use (`tokens.rs`).
    pub(crate) const TOKEN_PIN: &str = "app.token_pin";
    /// The vault's day passes fetched ahead, by UTC day.
    pub(crate) const VAULT_PASSES: &str = "app.vault_passes";
    /// The plan as last read (`plans.rs`).
    pub(crate) const PLAN: &str = "app.plan";
    /// The EU payment provider's subscriber secret (hex): this device's payment, never the
    /// account's.
    pub(crate) const SUBSCRIBER: &str = "app.subscriber";
    /// The store's proof of a purchase.
    pub(crate) const STORE_PROOF: &str = "app.store_proof";
    /// Next month's plan token and when to redeem it.
    pub(crate) const NEXT_TOKEN: &str = "app.next_token";
    /// The family this device made: its id, management token and seats.
    pub(crate) const FAMILY: &str = "app.family";
    /// The seat link this device was given in someone's family.
    pub(crate) const SEAT: &str = "app.family_seat";
    /// The support tickets this device opened, with their bearers and reply keys.
    pub(crate) const TICKETS: &str = "app.tickets";
    /// Network usage since the last reset (`usage.rs`): this device's only.
    pub(crate) const NETWORK_USAGE: &str = "app.network_usage";
    /// Files deleted from this device to free space (`usage.rs`), as `author id:index` in hex:
    /// the server keeps a file only until everyone has it, so these can't come back.
    pub(crate) const REMOVED_FILES: &str = "app.removed_files";
    /// The support key a development build pinned.
    pub(crate) const SUPPORT_PIN: &str = "app.support_pin";
    /// The scene packs installed before were put in the records (once).
    pub(crate) const SCENES_RECORDED: &str = "app.scenes_recorded";
}

/// The value under `key`, or `None` when absent or not what `T` reads (a newer core's record).
pub(crate) fn get<T: DeserializeOwned>(store: &Store, key: &str) -> Option<T> {
    let bytes = store.secret(key).ok()??;
    if bytes.as_slice() == CLEARED {
        return None;
    }
    match serde_json::from_slice(&bytes) {
        Ok(v) => Some(v),
        Err(e) => {
            log::warn!("{key} doesn't read: {e}");
            None
        }
    }
}

/// The value under `key`, or its default.
pub(crate) fn get_or_default<T: DeserializeOwned + Default>(store: &Store, key: &str) -> T {
    get(store, key).unwrap_or_default()
}

/// Keeps `value` under `key`.
///
/// # Errors
/// The store's.
pub(crate) fn put<T: Serialize + ?Sized>(
    store: &Store,
    key: &str,
    value: &T,
) -> songbird_app_core::Result<()> {
    let bytes = serde_json::to_vec(value).map_err(|_| songbird_app_core::Error::Malformed)?;
    store.put_secret(key, &bytes)
}

/// What a cleared key holds (the store keeps no deletes for these).
const CLEARED: &[u8] = b"null";

/// Clears `key`: [`get`] reads `None` after.
///
/// # Errors
/// The store's.
pub(crate) fn clear(store: &Store, key: &str) -> songbird_app_core::Result<()> {
    store.put_secret(key, CLEARED)
}

/// Raw bytes under `key`.
pub(crate) fn get_bytes(store: &Store, key: &str) -> Option<zeroize::Zeroizing<Vec<u8>>> {
    store.secret(key).ok().flatten()
}

/// Keeps raw bytes under `key`.
///
/// # Errors
/// The store's.
pub(crate) fn put_bytes(store: &Store, key: &str, value: &[u8]) -> songbird_app_core::Result<()> {
    store.put_secret(key, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip_and_unreadable_ones_are_none() {
        let store = Store::memory(&[3; 32]).unwrap();
        assert_eq!(get::<Vec<String>>(&store, key::DRAFTS), None);
        put(&store, key::DRAFTS, &vec!["a".to_owned()]).unwrap();
        assert_eq!(
            get::<Vec<String>>(&store, key::DRAFTS),
            Some(vec!["a".to_owned()])
        );
        assert_eq!(get::<u64>(&store, key::DRAFTS), None);
        assert_eq!(get_or_default::<u64>(&store, key::NAMES), 0);
    }
}
