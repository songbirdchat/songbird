//! The un-acknowledged window: how many more envelopes a session may send.

/// Envelopes that may still be sent when `last_sent` is the highest `seq` written to the socket,
/// `acked` the highest acknowledged, and at most `max_unacked` may be in flight.
#[must_use]
pub const fn room(last_sent: u64, acked: u64, max_unacked: u64) -> u64 {
    max_unacked.saturating_sub(last_sent.saturating_sub(acked))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_fills_and_reopens() {
        assert_eq!(room(0, 0, 256), 256);
        assert_eq!(room(200, 0, 256), 56);
        assert_eq!(room(256, 0, 256), 0);
        assert_eq!(room(300, 0, 256), 0);
        assert_eq!(room(300, 300, 256), 256);
        // An ACK counted before its send (never by a real session) does not widen the window.
        assert_eq!(room(1, 9, 256), 256);
    }
}
