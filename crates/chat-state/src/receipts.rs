//! How long a recipient's app gathers receipts before sending them (PROTOCOL §5.6).

use std::time::Duration;

/// The batching window of 1:1 chats and groups up to [`LARGE_GROUP`] members.
pub const WINDOW_MS: u64 = 1_000;
/// The batching window of larger groups (the M2 load test: in a 1,024-member group it takes
/// receipts from 66 % to 47 % of all envelopes when members chat in bursts).
pub const LARGE_GROUP_WINDOW_MS: u64 = 10_000;
/// Groups above this many members batch over [`LARGE_GROUP_WINDOW_MS`].
pub const LARGE_GROUP: usize = 32;

/// The batching window for a chat of `members` members (2 for a 1:1 chat).
#[must_use]
pub const fn window_for(members: usize) -> u64 {
    if members > LARGE_GROUP {
        LARGE_GROUP_WINDOW_MS
    } else {
        WINDOW_MS
    }
}

/// How long the apps wait before sending the delivered receipts that are waiting, from
/// a random byte: 250 to 1,270 ms, so a backlog's go together. This is the wait the apps use;
/// [`window_for`] is the reference coalescer's.
#[must_use]
pub fn delay(draw: u8) -> Duration {
    Duration::from_millis(250 + 4 * u64::from(draw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_stays_within_its_bounds() {
        assert_eq!(delay(0), Duration::from_millis(250));
        assert_eq!(delay(u8::MAX), Duration::from_millis(1_270));
    }
}
