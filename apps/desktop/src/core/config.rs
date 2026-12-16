//! Where this desktop keeps its data and which backend it talks to.

use std::path::PathBuf;

use songbird_session::Endpoint;

/// The app's identifier (D-0202): the bundle id on macOS, the folder's name elsewhere.
pub const APP_ID: &str = "chat.songbird.app";

/// Where the core keeps the vault and the store: the platform's place for an app's private
/// data. `SONGBIRD_DATA_DIR` names another (a second copy of the app beside the first, for
/// testing two devices on one computer).
#[must_use]
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SONGBIRD_DATA_DIR") {
        return PathBuf::from(dir);
    }
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library/Application Support"))
    } else if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| home().map(|h| h.join(".local/share")))
    };
    base.unwrap_or_else(std::env::temp_dir).join(APP_ID)
}

/// The backend a new link registers on (BE-1): Songbird's public servers, or, in a
/// development build, the backend `SONGBIRD_DEV_ENDPOINT` names (the path of the
/// `endpoint.json` that `scripts/dev-app-backend.sh --lan` writes; D-0221). A linked device
/// keeps its account's own endpoint from then on (D-0235).
#[must_use]
pub fn endpoint() -> Endpoint {
    #[cfg(feature = "dev-tls")]
    if let Some(path) = std::env::var_os("SONGBIRD_DEV_ENDPOINT") {
        match std::fs::read(&path)
            .ok()
            .and_then(|json| Endpoint::from_json(&json))
        {
            Some(endpoint) => return endpoint,
            None => log::error!("SONGBIRD_DEV_ENDPOINT doesn't name a readable endpoint.json"),
        }
    }
    Endpoint::public("songbird.chat")
}
