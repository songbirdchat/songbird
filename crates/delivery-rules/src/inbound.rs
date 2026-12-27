//! The client's side of a mailbox: each `seq` handed to the app once, and cumulative ACKs only
//! for what the app stored (PROTOCOL §3.3, §3.4).

/// How far one client has got through its mailbox. Lives as long as the client does: an app that
/// starts a new client starts from [`Inbound::new`]`(0)`, and then drops repeats by the message
/// ID inside the envelope instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inbound {
    /// Highest `seq` the app confirmed durable.
    acked: u64,
    /// Highest ACK sent on the current connection.
    sent_ack: u64,
    /// Highest `seq` handed to the app.
    delivered: u64,
}

impl Inbound {
    /// Resumes after what the app already acknowledged.
    #[must_use]
    pub const fn new(acked: u64) -> Self {
        Self {
            acked,
            sent_ack: acked,
            delivered: acked,
        }
    }

    /// Highest `seq` the app confirmed durable: `Auth.last_acked_seq` of the next connection.
    #[must_use]
    pub const fn acked(&self) -> u64 {
        self.acked
    }

    /// Highest `seq` handed to the app.
    #[must_use]
    pub const fn delivered(&self) -> u64 {
        self.delivered
    }

    /// Whether an arriving `seq` goes to the app. `false`: it was already handed over (sent again
    /// after a reconnect, before the ACK landed).
    pub const fn on_deliver(&mut self, seq: u64) -> bool {
        if seq <= self.delivered {
            return false;
        }
        self.delivered = seq;
        true
    }

    /// The app stored everything up to `seq`. Never acknowledges beyond what was handed over.
    pub const fn confirm(&mut self, seq: u64) {
        let seq = if seq < self.delivered {
            seq
        } else {
            self.delivered
        };
        if seq > self.acked {
            self.acked = seq;
        }
    }

    /// Whether an ACK is owed on this connection.
    #[must_use]
    pub const fn owes_ack(&self) -> bool {
        self.acked > self.sent_ack
    }

    /// `up_to` was acknowledged on this connection, by an `Ack` or by `Auth.last_acked_seq`.
    pub const fn ack_sent(&mut self, up_to: u64) {
        self.sent_ack = up_to;
    }

    /// The store generation grew: `seq` numbering starts over (PROTOCOL §3.6).
    pub const fn restart(&mut self) {
        *self = Self::new(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_repeat_is_dropped_and_an_ack_never_runs_ahead() {
        let mut i = Inbound::new(4);
        assert!(!i.on_deliver(4));
        assert!(i.on_deliver(5));
        assert!(!i.on_deliver(5));
        i.confirm(9);
        assert_eq!(i.acked(), 5, "only what was handed over");
        assert!(i.owes_ack());
        i.ack_sent(5);
        assert!(!i.owes_ack());
        i.restart();
        assert!(i.on_deliver(1));
    }

    proptest! {
        /// Whatever arrives, the app sees each `seq` once and rising, and an ACK never covers
        /// one the app did not confirm.
        #[test]
        fn once_rising_and_confirmed(
            steps in proptest::collection::vec((any::<bool>(), 0u64..40), 0..200)
        ) {
            let mut i = Inbound::new(0);
            let (mut last, mut confirmed) = (0, 0);
            for (deliver, n) in steps {
                if deliver {
                    if i.on_deliver(n) {
                        prop_assert!(n > last);
                        last = n;
                    }
                } else {
                    i.confirm(n);
                    confirmed = confirmed.max(n.min(last));
                }
                prop_assert_eq!(i.acked(), confirmed);
                prop_assert!(i.acked() <= i.delivered());
            }
        }
    }
}
