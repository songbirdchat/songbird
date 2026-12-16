//! Crash reports for the apps (D-0170, SET-2, SET-9): the core keeps its own panics; the app
//! hands over the crashes the platform saw in its own code (iOS's `MetricKit`). Both are
//! scrubbed on the device and sent only while "Crash reports" is on.
#![allow(
    clippy::needless_pass_by_value,
    reason = "BoltFFI's exports take their arguments as owned values from the other side"
)]

use boltffi::export;

use crate::SongbirdCore;

#[export]
impl SongbirdCore {
    /// Keeps a crash the platform saw in the app's own code: its kind, signal and the names
    /// of the binaries on its stack, in words. The core scrubs it again, keeps one at a time,
    /// and sends it now (or once the session opens) if crash reports are on.
    pub fn record_platform_crash(&self, text: String) {
        if let Ok(core) = self.core() {
            core.record_platform_crash(&text);
        }
    }
}
