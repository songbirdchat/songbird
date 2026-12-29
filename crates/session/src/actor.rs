//! The one `Messenger`, as an actor.
//!
//! app-core's `Net` is used through generics with `async fn` in the trait, so the `Messenger`'s
//! futures aren't `Send` and can't run on the core's multi-threaded runtime. It lives instead on
//! a thread of its own, with a current-thread runtime, and takes jobs one at a time: every
//! change to the store happens in order, on that thread, and nothing else ever touches it.
//! Callers anywhere (the delivery reader, the call controller, the app through the FFI) send a
//! job and await its answer. HTTP and delivery work the jobs start runs on the core's runtime
//! (`Http::send` and the delivery client spawn there), so the actor's thread mostly waits.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;

use futures_util::future::LocalBoxFuture;
use songbird_app_core::messenger::Messenger;
use tokio::sync::{mpsc, oneshot};

use crate::net::CoreNet;

/// The messenger the actor owns.
pub(crate) type Core = Messenger<CoreNet>;

type Job = Box<dyn for<'a> FnOnce(&'a mut Core) -> LocalBoxFuture<'a, ()> + Send>;

/// The actor stopped (the core is stopping), or its job panicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the messenger stopped")]
pub struct Stopped;

/// The messenger's actor. Dropping the last handle ends its thread once queued jobs finish.
#[derive(Debug, Clone)]
pub struct Actor(Arc<Inbox>);

#[derive(Debug)]
struct Inbox {
    jobs: mpsc::UnboundedSender<Job>,
    retired: AtomicBool,
}

/// A handle to the actor that doesn't keep it alive.
#[derive(Debug, Clone)]
pub(crate) struct WeakActor(Weak<Inbox>);

impl WeakActor {
    /// The actor, while something else keeps it alive.
    pub(crate) fn upgrade(&self) -> Option<Actor> {
        self.0.upgrade().map(Actor).filter(Actor::is_running)
    }
}

/// The actor's thread, joined on [`ActorThread::join`] or ended by [`ActorThread::close`].
#[derive(Debug)]
pub struct ActorThread {
    thread: Option<JoinHandle<()>>,
    /// Ends the thread after the job running now, whatever handles remain.
    close: Option<oneshot::Sender<()>>,
    /// Said by the thread once the messenger, its store and what it holds are dropped.
    ended: std::sync::mpsc::Receiver<()>,
}

impl ActorThread {
    /// Stop accepting work after the current job without blocking the runtime.
    pub(crate) fn request_close(&mut self) {
        if let Some(close) = self.close.take() {
            let _ = close.send(());
        }
    }

    /// Waits for the thread to end: after every [`Actor`] handle is gone and the queued jobs
    /// ran. The messenger (and its store) is dropped on its own thread before this returns.
    pub fn join(mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }

    /// Ends the thread once the job running now finishes, even while handles remain (they
    /// answer [`Stopped`] from then on), and waits up to `wait` for the messenger, the store and
    /// what the thread holds (the store's lock) to be dropped. `false`: still running after
    /// `wait` (a job that didn't end); it drops them when it does.
    pub fn close(mut self, wait: std::time::Duration) -> bool {
        self.request_close();
        // A closed channel says the same as a message: the thread is gone.
        let ended = !matches!(
            self.ended.recv_timeout(wait),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        );
        if ended && let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        ended
    }
}

/// Tells [`ActorThread::close`] the thread let go of everything, as it ends.
struct Ended(std::sync::mpsc::SyncSender<()>);

impl Drop for Ended {
    fn drop(&mut self) {
        let _ = self.0.try_send(());
    }
}

/// Why the actor couldn't start.
#[derive(Debug, thiserror::Error)]
pub enum SpawnError<E> {
    /// The operating system refused the thread or its runtime.
    #[error("the messenger's thread: {0}")]
    Thread(std::io::Error),
    /// Opening the messenger failed.
    #[error("{0}")]
    Open(E),
}

impl Actor {
    fn new(jobs: mpsc::UnboundedSender<Job>) -> Self {
        Self(Arc::new(Inbox {
            jobs,
            retired: AtomicBool::new(false),
        }))
    }

    /// Invalidate outstanding refreshes before clearing the account's views.
    pub(crate) fn retire(&self) {
        self.0.retired.store(true, Ordering::Release);
    }

    pub(crate) fn publish<T: Clone + Send + Sync + 'static>(
        &self,
        view: &crate::observable::Observable<T>,
        update: impl FnOnce(&mut T) -> bool,
    ) {
        // Validate while holding the same watch write lock as Views::reset.
        // A refresh either finishes before reset or observes retirement.
        view.update(|value| self.is_running() && update(value));
    }

    pub(crate) fn replace<T: Clone + Send + Sync + 'static>(
        &self,
        view: &crate::observable::Observable<T>,
        value: T,
    ) {
        self.publish(view, |current| {
            *current = value;
            true
        });
    }

    /// Starts the actor's thread and opens the messenger there with `open`.
    ///
    /// # Errors
    /// `SpawnError`: no thread, or `open` failed (its error).
    pub fn spawn<E, F>(open: F) -> Result<(Self, ActorThread), SpawnError<E>>
    where
        E: Send + 'static,
        F: FnOnce() -> Result<Core, E> + Send + 'static,
    {
        Self::spawn_holding((), open)
    }

    /// [`Self::spawn`], the thread holding `keep` until the messenger is dropped: the store's
    /// lock across processes, released only once the store is closed.
    ///
    /// # Errors
    /// `SpawnError`: no thread, or `open` failed (its error).
    pub fn spawn_holding<K, E, F>(keep: K, open: F) -> Result<(Self, ActorThread), SpawnError<E>>
    where
        K: Send + 'static,
        E: Send + 'static,
        F: FnOnce() -> Result<Core, E> + Send + 'static,
    {
        let (jobs, mut queue) = mpsc::unbounded_channel::<Job>();
        let (opened_tx, opened_rx) = std::sync::mpsc::sync_channel::<Result<(), SpawnError<E>>>(1);
        let (close_tx, mut close_rx) = oneshot::channel::<()>();
        let (ended_tx, ended_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let thread = std::thread::Builder::new()
            .name("songbird-messenger".into())
            .spawn(move || {
                // Said however the thread ends (an open that failed too), once all below is
                // dropped: locals go in reverse order.
                let _ended = Ended(ended_tx);
                // Dropped after the messenger: the store is closed before the lock goes.
                let _keep = keep;
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = opened_tx.send(Err(SpawnError::Thread(e)));
                        return;
                    }
                };
                let mut messenger = match open() {
                    Ok(m) => m,
                    Err(e) => {
                        let _ = opened_tx.send(Err(SpawnError::Open(e)));
                        return;
                    }
                };
                let _ = opened_tx.send(Ok(()));
                runtime.block_on(async move {
                    // A thread handle dropped without `close` leaves the actor running until
                    // its handles are gone, as before.
                    let mut listening = true;
                    loop {
                        tokio::select! {
                            biased;
                            asked = &mut close_rx, if listening => {
                                if asked.is_ok() {
                                    break;
                                }
                                listening = false;
                            }
                            job = queue.recv() => match job {
                                Some(job) => job(&mut messenger).await,
                                None => break,
                            },
                        }
                    }
                    // Jobs still queued answer `Stopped` as their senders are dropped.
                    queue.close();
                    drop(queue);
                    drop(messenger);
                });
            })
            .map_err(SpawnError::Thread)?;
        let thread = ActorThread {
            thread: Some(thread),
            close: Some(close_tx),
            ended: ended_rx,
        };
        match opened_rx.recv() {
            Ok(Ok(())) => Ok((Self::new(jobs), thread)),
            Ok(Err(e)) => {
                thread.join();
                Err(e)
            }
            Err(_) => {
                thread.join();
                Err(SpawnError::Thread(std::io::Error::other(
                    "the messenger's thread ended while opening",
                )))
            }
        }
    }

    /// Runs `job` on the messenger, after every job sent before it, and answers its result.
    ///
    /// # Errors
    /// [`Stopped`] when the actor has stopped, or the job panicked.
    pub async fn run<R, F>(&self, job: F) -> Result<R, Stopped>
    where
        R: Send + 'static,
        F: for<'a> FnOnce(&'a mut Core) -> LocalBoxFuture<'a, R> + Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        let job: Job = Box::new(move |m: &mut Core| {
            Box::pin(async move {
                let _ = tx.send(job(m).await);
            })
        });
        if !self.is_running() {
            return Err(Stopped);
        }
        self.0.jobs.send(job).map_err(|_| Stopped)?;
        rx.await.map_err(|_| Stopped)
    }

    /// Queues `job` on the messenger, after every job sent before it, and waits for nothing.
    pub(crate) fn post(&self, job: impl FnOnce(&mut Core) + Send + 'static) {
        if self.is_running() {
            // The actor stopping drops the job, as it does every later one.
            let _ = self
                .0
                .jobs
                .send(Box::new(move |m| Box::pin(async move { job(m) })));
        }
    }

    /// Runs `read` on the messenger (no network): a shorthand for [`Self::run`].
    ///
    /// # Errors
    /// [`Stopped`].
    pub async fn with<R, F>(&self, read: F) -> Result<R, Stopped>
    where
        R: Send + 'static,
        F: FnOnce(&mut Core) -> R + Send + 'static,
    {
        self.run(move |m| Box::pin(async move { read(m) })).await
    }

    /// A handle that doesn't keep the actor alive (for the core's own background tasks, which
    /// must end with the session).
    #[must_use]
    pub(crate) fn downgrade(&self) -> WeakActor {
        WeakActor(Arc::downgrade(&self.0))
    }

    /// Whether the actor still takes jobs.
    #[must_use]
    pub fn is_running(&self) -> bool {
        !self.0.retired.load(Ordering::Acquire) && !self.0.jobs.is_closed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observable::Observable;

    #[test]
    fn a_refresh_completed_after_logout_cannot_restore_the_previous_account() {
        let (jobs, _queue) = mpsc::unbounded_channel();
        let actor = Actor::new(jobs);
        let pending = actor.clone();
        let weak = actor.downgrade();
        let chats = Observable::new(Vec::new());
        let publish = |id| {
            pending.publish(&chats, |list| {
                list.push(id);
                true
            });
        };
        publish(1);
        assert_eq!(chats.get(), [1]);
        actor.retire();
        chats.set(Vec::new());
        let mut changes = chats.changes();
        assert_eq!(changes.try_next(), Some(Vec::new()));
        publish(2);
        assert_eq!(chats.get(), Vec::<i32>::new());
        assert_eq!(changes.try_next(), None);
        assert!(weak.upgrade().is_none());
        chats.set(vec![3]);
        publish(4);
        pending.replace(&chats, vec![5]);
        assert_eq!(chats.get(), [3]);
    }
}
