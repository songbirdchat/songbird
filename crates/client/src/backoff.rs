//! Reconnect backoff with the OS's randomness: the rule is `songbird-delivery-rules`'.

use std::time::Duration;

use songbird_delivery_rules::backoff as rules;

pub use rules::BackoffConfig;

/// Backoff state across reconnect attempts.
#[derive(Debug, Clone)]
pub struct Backoff(rules::Backoff);

impl Backoff {
    /// Fresh state.
    #[must_use]
    pub const fn new(cfg: BackoffConfig) -> Self {
        Self(rules::Backoff::new(cfg))
    }

    /// Call after a successful connection.
    pub const fn reset(&mut self) {
        self.0.reset();
    }

    /// The next wait: uniform in `[0, min(max, initial · 2^attempt)]` ("full jitter", so a fleet
    /// of clients disconnected together spreads out), then at least `hint` plus up to 10 % of it.
    pub fn next(&mut self, hint: Option<Duration>) -> Duration {
        self.0.next(hint, unit)
    }

    /// Wait for a "reconnect now" close: a small jitter so a drained node's clients do not all
    /// arrive in the same millisecond.
    #[must_use]
    pub fn now_jitter() -> Duration {
        rules::Backoff::now_jitter(unit())
    }
}

/// Uniform in `[0, 1)` from the OS random source (jitter only; not security sensitive, but the
/// OS source avoids a dependency and is fast enough at reconnect rates).
fn unit() -> f64 {
    let r = getrandom::u32().unwrap_or(0);
    f64::from(r) / (f64::from(u32::MAX) + 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_and_caps() {
        let cfg = BackoffConfig {
            initial: Duration::from_millis(100),
            max: Duration::from_secs(1),
        };
        let mut b = Backoff::new(cfg);
        for _ in 0..50 {
            assert!(b.next(None) <= Duration::from_secs(1));
        }
        b.reset();
        assert!(b.next(None) <= Duration::from_millis(100));
    }

    #[test]
    fn honours_retry_hint() {
        let mut b = Backoff::new(BackoffConfig::default());
        for _ in 0..20 {
            let w = b.next(Some(Duration::from_secs(5)));
            assert!(w >= Duration::from_secs(5) && w <= Duration::from_secs(31));
        }
    }
}
