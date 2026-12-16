//! What the core asks of this desktop: the vault key, from the system's secure store
//! (BE-7, BE-27): the Keychain on macOS, DPAPI on Windows, the Secret Service on Linux.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use songbird_device::secure;
use songbird_session::{Platform, PlatformError, VaultKey};

/// Set when the vault key isn't under the system's secure store (Linux with no keyring): the
/// app says so on the Privacy page and in Server connection (BE-7).
static UNPROTECTED: AtomicBool = AtomicBool::new(false);

/// Whether the vault key is kept outside the system's secure store on this computer.
#[must_use]
pub fn vault_unprotected() -> bool {
    UNPROTECTED.load(Ordering::Relaxed)
}

/// This desktop, for the core.
#[derive(Debug)]
pub struct Desktop {
    data_dir: PathBuf,
}

impl Desktop {
    /// The platform over the app's data directory (where Windows keeps the key DPAPI wrapped).
    #[must_use]
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }
}

/// The wrapped key's file (Windows: DPAPI's output, useless to another user or machine).
const WRAPPED: &str = "vault-key.wrapped";
/// The key's own file where no secure store exists (Linux with no keyring), or a development
/// build was told to use one.
const PLAIN: &str = "vault-key";

struct Keep<'a>(&'a Path);

impl secure::Keep for Keep<'_> {
    fn load(&self) -> Option<Vec<u8>> {
        std::fs::read(self.0.join(WRAPPED)).ok()
    }

    fn save(&self, wrapped: &[u8]) -> bool {
        match write_private(&self.0.join(WRAPPED), wrapped) {
            Ok(()) => true,
            Err(e) => {
                log::error!("the wrapped vault key couldn't be kept: {}", e.kind());
                false
            }
        }
    }
}

/// Writes `bytes` to `path`, readable by this user only: to a new file beside it, flushed to
/// the disk, then renamed over it, so a crash leaves the old key or the new one, never half of
/// one (PHX-M6).
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("new");
    // A leftover from a crash: gone first, so the new file is made with this user's mode.
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut f = options.open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// The key kept in a file of this user's own: read, or made now.
fn file_key(path: &Path) -> Result<VaultKey, PlatformError> {
    if let Ok(bytes) = std::fs::read(path).map(zeroize::Zeroizing::new) {
        let key: [u8; 32] = bytes
            .as_slice()
            .try_into()
            .map_err(|_| PlatformError::Refused("the kept key is damaged".into()))?;
        return Ok(VaultKey::new(key));
    }
    let mut key = VaultKey::new([0u8; 32]);
    aws_lc_rs::rand::SecureRandom::fill(&aws_lc_rs::rand::SystemRandom::new(), key.as_mut())
        .map_err(|_| PlatformError::Unavailable("no randomness".into()))?;
    write_private(path, key.as_ref())
        .map_err(|e| PlatformError::Unavailable(e.kind().to_string()))?;
    Ok(key)
}

impl Platform for Desktop {
    fn vault_key(&self) -> Result<VaultKey, PlatformError> {
        // A development build may keep the key in a file: an unsigned binary rebuilt every few
        // minutes would otherwise ask the Keychain for a password each time (D-0282). Release
        // builds have no such switch.
        #[cfg(feature = "dev-tls")]
        if std::env::var_os("SONGBIRD_DEV_FILE_VAULT_KEY").is_some() {
            return file_key(&self.data_dir.join(PLAIN));
        }
        match secure::vault_key(&Keep(&self.data_dir)) {
            Ok(key) => Ok(key),
            // Linux with no Secret Service (a bare window manager, a container): the key is
            // this user's own file, and the app says the keys aren't under a keyring (BE-7).
            Err(secure::Error::Unavailable) if cfg!(target_os = "linux") => {
                UNPROTECTED.store(true, Ordering::Relaxed);
                file_key(&self.data_dir.join(PLAIN))
            }
            Err(secure::Error::Unavailable) => Err(PlatformError::Unavailable(
                "this computer's secure store can't be used".into(),
            )),
            Err(secure::Error::Refused) => Err(PlatformError::Refused(
                "this computer's secure store refused the key".into(),
            )),
        }
    }
}
