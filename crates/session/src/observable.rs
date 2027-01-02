//! State as a snapshot plus a stream of changes.

use tokio::sync::watch;

/// A value the core owns and the apps watch. Readers get the value now ([`Observable::get`])
/// and every later value ([`Observable::changes`]); a slow reader skips to the newest value
/// rather than queueing old ones, which is what a screen wants.
#[derive(Debug)]
pub struct Observable<T> {
    tx: watch::Sender<T>,
}

impl<T: Clone + Send + Sync + 'static> Observable<T> {
    /// An observable starting at `value`.
    #[must_use]
    pub fn new(value: T) -> Self {
        Self {
            tx: watch::Sender::new(value),
        }
    }

    /// The value now.
    #[must_use]
    pub fn get(&self) -> T {
        self.tx.borrow().clone()
    }

    /// Read a small projection without cloning a chat list or message window.
    pub(crate) fn project<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        read(&self.tx.borrow())
    }

    /// Replaces the value and wakes every reader.
    pub fn set(&self, value: T) {
        self.tx.send_replace(value);
    }

    /// Changes `value` in place, waking readers only if `change` returns `true`.
    pub fn update(&self, change: impl FnOnce(&mut T) -> bool) {
        self.tx.send_if_modified(change);
    }

    /// The values from now on: the first [`Changes::next`] gives the current value.
    #[must_use]
    pub fn changes(&self) -> Changes<T> {
        let mut rx = self.tx.subscribe();
        rx.mark_changed();
        Changes { rx }
    }
}

/// The stream of an [`Observable`]'s values.
#[derive(Debug)]
pub struct Changes<T> {
    rx: watch::Receiver<T>,
}

impl<T: Clone> Changes<T> {
    /// The next value not yet seen, or `None` once the observable is gone.
    pub async fn next(&mut self) -> Option<T> {
        self.rx.changed().await.ok()?;
        Some(self.rx.borrow_and_update().clone())
    }

    /// The next value not yet seen, without waiting: `None` when every value was seen.
    pub fn try_next(&mut self) -> Option<T> {
        // Read through the value itself: `has_changed` errs once the observable is gone, even
        // with a last value not yet seen (the core's `Stopped`).
        let value = self.rx.borrow_and_update();
        value.has_changed().then(|| value.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_reader_gets_the_value_now_then_each_change() {
        let state = Observable::new(1);
        let mut changes = state.changes();
        assert_eq!(changes.next().await, Some(1));
        state.set(2);
        assert_eq!(changes.next().await, Some(2));
        assert_eq!(state.get(), 2);
    }

    #[tokio::test]
    async fn a_slow_reader_skips_to_the_newest_value() {
        let state = Observable::new(0);
        let mut changes = state.changes();
        for i in 1..=100 {
            state.set(i);
        }
        assert_eq!(changes.next().await, Some(100));
        assert_eq!(changes.try_next(), None);
    }

    #[tokio::test]
    async fn an_update_that_changes_nothing_wakes_no_one() {
        let state = Observable::new(5);
        let mut changes = state.changes();
        assert_eq!(changes.next().await, Some(5));
        state.update(|_| false);
        assert_eq!(changes.try_next(), None);
        state.update(|v| {
            *v += 1;
            true
        });
        assert_eq!(changes.try_next(), Some(6));
    }

    #[tokio::test]
    async fn the_stream_ends_with_the_observable() {
        let state = Observable::new(0);
        let mut changes = state.changes();
        assert_eq!(changes.next().await, Some(0));
        drop(state);
        assert_eq!(changes.next().await, None);
    }
}
