//! Accepted messages without a delivery receipt, bounded in number and age: what a
//! client sends again when the server's store was restored.
//!
//! Times are durations since any fixed moment of the caller's.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

/// An idempotency key.
pub type Key = [u8; 16];

/// How many early receipts are remembered (a few seconds of sends; more only costs a resend
/// the recipient drops by message ID).
pub const EARLY_RECEIPTS: usize = 4096;

/// The log's bounds.
#[derive(Debug, Clone, Copy)]
pub struct LogLimits {
    /// Most messages kept (the oldest go first when full); 0 keeps none.
    pub capacity: usize,
    /// How long a message stays without a delivery receipt.
    pub max_age: Duration,
}

#[derive(Debug, Clone)]
struct Logged<T> {
    value: T,
    /// Its place in the order: unique, so a key logged again is not confused with its past.
    nth: u64,
}

/// The log. `T` is what it takes to send the message again.
#[derive(Debug, Clone)]
pub struct SendLog<T> {
    entries: HashMap<Key, Logged<T>>,
    /// Insertion order, for dropping the oldest; stale places are skipped.
    order: VecDeque<(Key, Duration, u64)>,
    /// Receipts that arrived before their send was logged: the recipient can confirm before
    /// this client has read its own `SendResult`, or between a disconnect and the app's retry.
    /// Bounded; the oldest are forgotten first.
    early: HashSet<Key>,
    early_order: VecDeque<Key>,
    next: u64,
}

impl<T> Default for SendLog<T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            early: HashSet::new(),
            early_order: VecDeque::new(),
            next: 0,
        }
    }
}

impl<T> SendLog<T> {
    /// Logs an accepted send.
    pub fn insert(&mut self, key: Key, value: T, now: Duration, limits: &LogLimits) {
        self.prune(now, limits);
        // A retried send replayed by the server keeps its first entry (and evicts nothing); a
        // send already confirmed by its recipient needs no entry.
        if limits.capacity == 0 || self.entries.contains_key(&key) || self.early.remove(&key) {
            return;
        }
        while self.entries.len() >= limits.capacity {
            if !self.drop_oldest() {
                break;
            }
        }
        let nth = self.next;
        self.next = self.next.saturating_add(1);
        self.entries.insert(key, Logged { value, nth });
        self.order.push_back((key, now, nth));
    }

    /// Drops the oldest place and its entry, if it still has it; `false` when there is none.
    fn drop_oldest(&mut self) -> bool {
        let Some((k, _, nth)) = self.order.pop_front() else {
            return false;
        };
        if self.entries.get(&k).is_some_and(|e| e.nth == nth) {
            self.entries.remove(&k);
        }
        true
    }

    /// Drops a refused resend.
    pub fn remove(&mut self, key: &Key) {
        self.entries.remove(key);
    }

    /// A delivery receipt: the entry goes; a receipt for a send not logged yet is remembered.
    pub fn confirm(&mut self, key: Key) {
        if self.entries.remove(&key).is_some() || !self.early.insert(key) {
            return;
        }
        self.early_order.push_back(key);
        while self.early_order.len() > EARLY_RECEIPTS {
            if let Some(old) = self.early_order.pop_front() {
                self.early.remove(&old);
            }
        }
    }

    /// Drops entries as old as the maximum age.
    pub fn prune(&mut self, now: Duration, limits: &LogLimits) {
        while self
            .order
            .front()
            .is_some_and(|(_, at, _)| now.saturating_sub(*at) >= limits.max_age)
        {
            self.drop_oldest();
        }
    }

    /// Every logged message, in the order first sent (PROTOCOL §3.6).
    pub fn oldest_first(&self) -> impl Iterator<Item = (Key, &T)> {
        self.order.iter().filter_map(|(k, _, nth)| {
            self.entries
                .get(k)
                .filter(|e| e.nth == *nth)
                .map(|e| (*k, &e.value))
        })
    }

    /// Whether a send is logged.
    #[must_use]
    pub fn contains(&self, key: &Key) -> bool {
        self.entries.contains_key(key)
    }

    /// How many messages are logged.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing is logged.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: Duration = Duration::from_secs(1_000);

    const fn limits(capacity: usize) -> LogLimits {
        LogLimits {
            capacity,
            max_age: Duration::from_secs(60),
        }
    }

    #[test]
    fn the_log_is_bounded_by_count_and_age_and_keeps_first_entries() {
        let c = limits(3);
        let mut log = SendLog::default();
        for k in 1..=3u8 {
            log.insert([k; 16], k, T0, &c);
        }
        // A replayed send keeps its entry (and its place).
        log.insert([1; 16], 9, T0, &c);
        assert_eq!(log.len(), 3);
        assert_eq!(
            log.oldest_first().map(|(_, v)| *v).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        // Full: the oldest goes.
        log.insert([4; 16], 4, T0, &c);
        assert_eq!(log.len(), 3);
        assert!(!log.contains(&[1; 16]));
        // A receipt removes one.
        log.confirm([2; 16]);
        assert_eq!(
            log.oldest_first().map(|(_, v)| *v).collect::<Vec<_>>(),
            [3, 4]
        );
        // Past the maximum age everything goes.
        log.prune(T0 + Duration::from_secs(61), &c);
        assert!(log.is_empty());
        // A removed key re-sent later is logged again.
        log.insert([2; 16], 2, T0, &c);
        assert_eq!(log.len(), 1);
    }

    #[test]
    fn a_receipt_before_the_send_result_keeps_the_send_out_of_the_log() {
        let c = limits(10);
        let mut log = SendLog::default();
        // The recipient confirmed before this client read its `SendResult`.
        log.confirm([7; 16]);
        log.insert([7; 16], (), T0, &c);
        assert_eq!(log.len(), 0);
        // Remembered once: a later send with that key is logged as usual.
        log.insert([7; 16], (), T0, &c);
        assert_eq!(log.len(), 1);
        // Early receipts are bounded.
        for i in 0..=EARLY_RECEIPTS {
            let mut k = [0u8; 16];
            k[..8].copy_from_slice(&i.to_be_bytes());
            log.confirm(k);
        }
        assert_eq!(log.early.len(), EARLY_RECEIPTS);
        assert_eq!(log.early_order.len(), EARLY_RECEIPTS);
    }
}
