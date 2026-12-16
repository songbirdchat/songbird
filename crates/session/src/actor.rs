//! The one `Messenger`, as an actor (PHX-plan.md).
//!
//! app-core's `Net` is used through generics with `async fn` in the trait, so the `Messenger`'s
//! futures aren't `Send` and can't run on the core's multi-threaded runtime. It lives instead on
//! a thread of its own, with a current-thread runtime, and takes jobs one at a time: every
//! change to the store happens in order, on that thread, and nothing else ever touches it.
//! Callers anywhere (the delivery reader, the call controller, the app through the FFI) send a
//! job and await its answer. HTTP and delivery work the jobs start runs on the core's runtime
//! (`Http::send` and the delivery client spawn there), so the actor's thread mostly waits.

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
pub struct Actor {
    jobs: mpsc::UnboundedSender<Job>,
}

/// A handle to the actor that doesn't keep it alive.
#[derive(Debug, Clone)]
pub(crate) struct WeakActor(mpsc::WeakUnboundedSender<Job>);

impl WeakActor {
    /// The actor, while something else keeps it alive.
    pub(crate) fn upgrade(&self) -> Option<Actor> {
        self.0.upgrade().map(|jobs| Actor { jobs })
    }
}

/// The actor's thread, joined on [`ActorThread::join`].
#[derive(Debug)]
pub struct ActorThread(Option<JoinHandle<()>>);

impl ActorThread {
    /// Waits for the thread to end: after every [`Actor`] handle is gone and the queued jobs
    /// ran. The messenger (and its store) is dropped on its own thread before this returns.
    pub fn join(mut self) {
        if let Some(t) = self.0.take() {
            let _ = t.join();
        }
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
    /// Starts the actor's thread and opens the messenger there with `open`.
    ///
    /// # Errors
    /// `SpawnError`: no thread, or `open` failed (its error).
    pub fn spawn<E, F>(open: F) -> Result<(Self, ActorThread), SpawnError<E>>
    where
        E: Send + 'static,
        F: FnOnce() -> Result<Core, E> + Send + 'static,
    {
        let (jobs, mut queue) = mpsc::unbounded_channel::<Job>();
        let (opened_tx, opened_rx) = std::sync::mpsc::sync_channel::<Result<(), SpawnError<E>>>(1);
        let thread = std::thread::Builder::new()
            .name("songbird-messenger".into())
            .spawn(move || {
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
                    while let Some(job) = queue.recv().await {
                        job(&mut messenger).await;
                    }
                    drop(messenger);
                });
            })
            .map_err(SpawnError::Thread)?;
        match opened_rx.recv() {
            Ok(Ok(())) => Ok((Self { jobs }, ActorThread(Some(thread)))),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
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
        self.jobs.send(job).map_err(|_| Stopped)?;
        rx.await.map_err(|_| Stopped)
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
        WeakActor(self.jobs.downgrade())
    }

    /// Whether the actor still takes jobs.
    #[must_use]
    pub fn is_running(&self) -> bool {
        !self.jobs.is_closed()
    }
}
