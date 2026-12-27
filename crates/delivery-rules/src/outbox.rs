//! The waits between tries of an outbox while the link stays up.

use std::time::Duration;

/// The shortest wait between tries.
pub const MIN_WAIT: Duration = Duration::from_millis(500);
/// The longest.
pub const MAX_WAIT: Duration = Duration::from_secs(120);

/// The first wait, from what the send that was left waiting said (milliseconds).
#[must_use]
pub fn first_wait(told_ms: u32) -> Duration {
    Duration::from_millis(u64::from(told_ms)).clamp(MIN_WAIT, MAX_WAIT)
}

/// The wait after one more try that left something waiting.
#[must_use]
pub fn next_wait(wait: Duration) -> Duration {
    wait.saturating_mul(2).min(MAX_WAIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_double_within_their_bounds() {
        assert_eq!(first_wait(0), MIN_WAIT);
        assert_eq!(first_wait(u32::MAX), MAX_WAIT);
        let mut w = first_wait(1_000);
        let mut seen = vec![w.as_secs()];
        for _ in 0..8 {
            w = next_wait(w);
            seen.push(w.as_secs());
        }
        assert_eq!(seen, [1, 2, 4, 8, 16, 32, 64, 120, 120]);
    }
}
