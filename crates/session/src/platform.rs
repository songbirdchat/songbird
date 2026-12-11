//! What the core asks of the platform.

use zeroize::Zeroizing;

/// The 32-byte key the store is sealed with. It lives in the Keychain (iOS, macOS), the
/// Keystore (Android), DPAPI (Windows) or the Secret Service (Linux); the core never keeps it
/// on disk.
pub type VaultKey = Zeroizing<[u8; 32]>;

/// What only the platform can do. Each app implements it once: in Swift and Kotlin through
/// `songbird-ffi`, in Rust on desktop.
pub trait Platform: Send + Sync {
    /// The vault key: the one kept, or a new one made and kept now.
    ///
    /// # Errors
    /// [`PlatformError`] when the platform's key store can't give one (locked, refused).
    fn vault_key(&self) -> Result<VaultKey, PlatformError>;
}

/// Why the platform couldn't do what the core asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlatformError {
    /// The key store is locked or unavailable now (before first unlock, for example).
    #[error("the platform's key store is unavailable: {0}")]
    Unavailable(String),
    /// The platform refused.
    #[error("the platform refused: {0}")]
    Refused(String),
}
