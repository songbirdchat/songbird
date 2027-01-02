//! Bounded, executor-independent lanes for delivery. A signal belongs to a
//! single session. Coalesce repeated notifications while its flags are set.
use futures_util::task::AtomicWaker;
use std::sync::atomic::{AtomicBool, Ordering};
#[derive(Debug, Default)]
pub(super) struct Notify {
    ready: AtomicBool,
    waker: AtomicWaker,
}
impl Notify {
    pub(super) fn notify_one(&self) {
        if !self.ready.swap(true, Ordering::AcqRel) {
            self.waker.wake();
        }
    }
    pub(super) async fn notified(&self) {
        std::future::poll_fn(|cx| {
            self.waker.register(cx.waker());
            if self.ready.swap(false, Ordering::AcqRel) {
                std::task::Poll::Ready(())
            } else {
                std::task::Poll::Pending
            }
        })
        .await;
    }
}
// A single consumer per attachment lets us reuse one waker across reads.
// The last sender closes the queue, leaving buffered messages readable.
pub(super) mod mpsc {
    use concurrent_queue::{ConcurrentQueue, PopError, PushError};
    use futures_util::task::AtomicWaker;
    use std::{sync::Arc, task::Poll};
    pub(crate) mod error {
        pub(crate) use concurrent_queue::PushError as TrySendError;
    }
    #[derive(Debug)]
    struct Lane<T> {
        queue: ConcurrentQueue<T>,
        reader: AtomicWaker,
    }
    #[derive(Debug)]
    struct Writers<T>(Arc<Lane<T>>);
    impl<T> Drop for Writers<T> {
        fn drop(&mut self) {
            self.0.queue.close();
            self.0.reader.wake();
        }
    }
    #[derive(Debug, Clone)]
    pub(crate) struct Sender<T>(Arc<Writers<T>>);
    impl<T> Sender<T> {
        pub(crate) fn try_send(&self, item: T) -> Result<(), PushError<T>> {
            let lane = &self.0.0;
            lane.queue.push(item)?;
            lane.reader.wake();
            Ok(())
        }
    }
    /// Bounded inbox with a single receiver.
    #[derive(Debug)]
    pub struct Receiver<T>(Arc<Lane<T>>);
    impl<T> Drop for Receiver<T> {
        fn drop(&mut self) {
            self.0.queue.close();
            self.0.reader.take();
        }
    }
    impl<T> Receiver<T> {
        /// Returns None after the last sender drops and the backlog is drained.
        pub async fn recv(&mut self) -> Option<T> {
            std::future::poll_fn(|cx| {
                self.0.reader.register(cx.waker());
                match self.try_recv() {
                    Ok(item) => Poll::Ready(Some(item)),
                    Err(PopError::Closed) => Poll::Ready(None),
                    Err(PopError::Empty) => Poll::Pending,
                }
            })
            .await
        }
        /// Checks the queue without waiting.
        pub fn try_recv(&mut self) -> Result<T, PopError> {
            self.0.queue.pop()
        }
    }
    pub(crate) fn channel<T>(size: usize) -> (Sender<T>, Receiver<T>) {
        let lane = Arc::new(Lane {
            queue: ConcurrentQueue::bounded(size),
            reader: AtomicWaker::new(),
        });
        (Sender(Arc::new(Writers(lane.clone()))), Receiver(lane))
    }
}
