//! The vault key: 32 random bytes the system's secure store keeps for this app on this device
//! (D-0172). The app encrypts its device secrets (identity seeds, the message store's key, the
//! recovery key, …) under it, so app storage alone opens nothing.
//!
//! - **macOS**: an item in the login keychain, never synced to iCloud Keychain (the
//!   data-protection keychain needs the signed app; PHX-M6).
//! - **Windows**: wrapped by DPAPI for this user; the wrapped bytes are the app's to keep.
//! - **Linux**: an item in the Secret Service (GNOME Keyring, KWallet).

#![forbid(unsafe_code)]

use zeroize::Zeroizing;

/// Why the vault key can't be had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// This system has no secure store the app can use (no keyring service, an unsupported
    /// platform), or the wrapped key couldn't be kept.
    Unavailable,
    /// The store is there but refused: its key is locked (the person dismissed the prompt),
    /// damaged or another device's, or it wouldn't take a new one. Never a reason to make a
    /// key elsewhere: the store's key may be the one the vault needs.
    Refused,
}

/// Where a platform that wraps the key (Windows) keeps the wrapped bytes: the app's
/// own storage.
pub trait Keep {
    /// The wrapped key kept, if any.
    fn load(&self) -> Option<Vec<u8>>;
    /// Keeps the wrapped key; false when it couldn't be kept (the key then isn't used: a key
    /// that isn't kept would be lost at the next start, with all it locked).
    fn save(&self, wrapped: &[u8]) -> bool;
}

/// The vault key: the one the store keeps, or a new one made and kept now.
///
/// # Errors
/// [`Error`].
#[allow(unused_variables, reason = "only the wrapping platforms use `keep`")]
pub fn vault_key(keep: &dyn Keep) -> Result<Zeroizing<[u8; 32]>, Error> {
    #[cfg(target_os = "macos")]
    return crate::apple::vault_key();
    #[cfg(target_os = "windows")]
    return crate::windows::vault_key(keep);
    #[cfg(target_os = "linux")]
    return crate::linux::vault_key();
    #[allow(unreachable_code, reason = "other platforms")]
    Err(Error::Unavailable)
}

/// A new random key.
pub(crate) fn fresh() -> Result<Zeroizing<[u8; 32]>, Error> {
    let mut k = Zeroizing::new([0u8; 32]);
    crate::random(k.as_mut())?;
    Ok(k)
}
