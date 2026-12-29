//! Mail handed to a device whose connection then ended.
//!
//! An app can close with mail on its way: the envelope went to a session that held the device, so
//! nobody was woken, and no confirmation came back. The mail is safe in the mailbox, but a phone
//! whose app is closed would hear of it only with the next message. So the service looks again a
//! moment after a connection ends: if the device didn't confirm the mail and isn't connected, it
//! gets the wake-up it would have got had the app closed a moment earlier.
//!
//! What counts is mail that people see and that arrived *during* the connection. Mail from before
//! it already had its wake-up, which is also what keeps a device that never confirms anything from
//! being woken over and over.

use std::time::Duration;

/// How long a device has to come back and confirm before it is looked at again.
pub const BACK_WITHIN: Duration = Duration::from_secs(5);

/// How often a device that is connected again but still hasn't confirmed is looked at. After that
/// its app is running and has had the mail for a minute: a wake-up would change nothing.
pub const LOOKS: u32 = 12;

/// How far apart the clocks of the service that stamped the mail and of the one that held the
/// connection may be.
pub const CLOCK_MARGIN_MS: u64 = 2_000;

/// Whether mail the service took in at `stamped_at_ms` came during a connection that began at
/// `attached_at_ms`, so that it had no wake-up of its own.
#[must_use]
pub const fn came_during(stamped_at_ms: u64, attached_at_ms: u64) -> bool {
    stamped_at_ms.saturating_add(CLOCK_MARGIN_MS) >= attached_at_ms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mail_of_this_connection_counts() {
        assert!(came_during(100_000, 90_000));
        assert!(came_during(90_000, 90_000));
        assert!(came_during(88_000, 90_000), "within what clocks may differ");
        assert!(!came_during(87_999, 90_000), "it had its own wake-up");
        // Of a later connection of the same device it is mail from before.
        assert!(!came_during(100_000, 103_000));
    }
}
