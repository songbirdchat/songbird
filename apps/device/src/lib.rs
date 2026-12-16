//! Songbird on a computer's own services (D-0172): one interface per service over macOS's,
//! Windows' and Linux's frameworks, for the desktop app (`apps/desktop`). The phones' apps use
//! their platform's APIs in Swift and Kotlin (D-0190); their Rust modules went with the NSH app
//! (D-0306).
//!
//! - [`secure`]: the vault key, kept by the system's secure store (the Keychain, DPAPI, the
//!   Secret Service). The app encrypts its device secrets under it.
//! - [`biometrics`]: Touch ID, Windows Hello.
//! - [`icon`]: the app's icon, chosen by the person (the Dock, the taskbar).
//! - [`passkeys`]: the platform's passkeys (WebAuthn), for the account's second factor.
//! - [`photos`]: saving a photo or video the person chose (or received, with "Save to photos").
//! - [`location`]: one position, when the person asks to share where they are (Windows, Linux;
//!   the desktop reads CoreLocation itself on macOS).
//! - [`screen`]: keeping the app's windows out of screenshots and screen recording.
//!
//! `unsafe` is allowed in the platform modules only, each block saying why it holds.

#[cfg(target_os = "macos")]
mod apple;
pub mod biometrics;
pub mod icon;
#[cfg(target_os = "linux")]
mod linux;
pub mod location;
pub mod passkeys;
pub mod photos;
pub mod screen;
pub mod secure;
#[cfg(target_os = "windows")]
mod windows;

/// Fills `out` with random bytes from the system.
///
/// # Errors
/// When the system has no randomness to give (it always has).
pub(crate) fn random(out: &mut [u8]) -> Result<(), secure::Error> {
    getrandom::fill(out).map_err(|_| secure::Error::Unavailable)
}
