//! Keeping the app out of screenshots and screen recording (D-0173).
//!
//! - **macOS**: the app's windows are left out of screen capture (`NSWindowSharingNone`).
//! - **Windows**: the app's windows are excluded from capture (`WDA_EXCLUDEFROMCAPTURE`).
//! - **Linux** has no such thing ([`can_block`] is false).

#![forbid(unsafe_code)]

/// Whether this platform can keep the app out of screenshots.
#[must_use]
pub fn can_block() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}

/// Keeps the app's windows out of screenshots and recordings (or lets them in again). Call it
/// on the UI thread, and again when the app opens a window.
#[allow(unused_variables, reason = "a no-op where the platform can't")]
pub fn protect(on: bool) {
    #[cfg(target_os = "macos")]
    crate::apple::protect_windows(on);
    #[cfg(target_os = "windows")]
    crate::windows::protect_windows(on);
}
