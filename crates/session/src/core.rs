//! The core: one per process, owning the runtime its work runs on.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::{Handle, Runtime};
use tokio::task::JoinHandle;

use crate::observable::Observable;
use crate::platform::{Platform, PlatformError};

/// Where the core is in its life.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lifecycle {
    /// Started; checking it has what it needs.
    Starting,
    /// Running.
    Ready,
    /// The platform couldn't give what the core needs; the app shows why and can start again.
    Failed(PlatformError),
    /// Stopped by the app.
    Stopped,
}

/// Why the core couldn't start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The operating system refused the core's threads.
    #[error("the core's runtime: {0}")]
    Runtime(#[from] std::io::Error),
}

/// The core. The app starts one at launch (with PushKit and CallKit on iOS, from the
/// `Application` and the services on Android, at `main` on desktop) and keeps it for the life
/// of the process; a window is never needed.
pub struct Core {
    runtime: Option<Runtime>,
    lifecycle: Arc<Observable<Lifecycle>>,
    platform: Arc<dyn Platform>,
}

impl fmt::Debug for Core {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Core")
            .field("lifecycle", &self.lifecycle.get())
            .finish_non_exhaustive()
    }
}

/// The core's worker threads: its work is I/O and crypto in bursts, not a server's load.
const WORKERS: usize = 2;
/// How long [`Core::stop`] lets running work finish.
const STOP_GRACE: Duration = Duration::from_secs(2);

impl Core {
    /// Starts the core over `platform`. It returns at once, in [`Lifecycle::Starting`]: the
    /// checks that ask the platform (the vault key, which can wait on the Keychain before the
    /// phone's first unlock) run on the core's threads, never the caller's, and end in
    /// [`Lifecycle::Ready`] or [`Lifecycle::Failed`].
    ///
    /// # Errors
    /// [`StartError::Runtime`] when the operating system refuses the threads.
    pub fn start(platform: Arc<dyn Platform>) -> Result<Self, StartError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(WORKERS)
            .thread_name("songbird-core")
            .enable_time()
            .build()?;
        let lifecycle = Arc::new(Observable::new(Lifecycle::Starting));
        {
            let lifecycle = Arc::clone(&lifecycle);
            let platform = Arc::clone(&platform);
            runtime.spawn(async move {
                // The store (M1) opens with this key; until then the core checks it can get
                // one, so a missing key shows at launch rather than at the first message.
                let key = tokio::task::spawn_blocking(move || platform.vault_key()).await;
                lifecycle.update(|state| {
                    if *state != Lifecycle::Starting {
                        return false; // stopped meanwhile
                    }
                    *state = match key {
                        Ok(Ok(_key)) => Lifecycle::Ready,
                        Ok(Err(e)) => Lifecycle::Failed(e),
                        Err(join) => {
                            Lifecycle::Failed(PlatformError::Unavailable(join.to_string()))
                        }
                    };
                    true
                });
            });
        }
        Ok(Self {
            runtime: Some(runtime),
            lifecycle,
            platform,
        })
    }

    /// Where the core is in its life, now and from now on.
    #[must_use]
    pub fn lifecycle(&self) -> &Observable<Lifecycle> {
        &self.lifecycle
    }

    /// The platform the core was started over.
    #[must_use]
    pub fn platform(&self) -> &Arc<dyn Platform> {
        &self.platform
    }

    /// A handle to the core's runtime, for work started from outside it.
    ///
    /// # Panics
    /// Never: the runtime lives until the core is stopped, which consumes it.
    #[must_use]
    pub fn handle(&self) -> Handle {
        match &self.runtime {
            Some(runtime) => runtime.handle().clone(),
            None => unreachable!("the runtime lives until stop() consumes the core"),
        }
    }

    /// Runs `work` on the core's threads.
    pub fn spawn<F>(&self, work: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.handle().spawn(work)
    }

    /// Stops the core: readers see [`Lifecycle::Stopped`], and running work gets a short
    /// grace period before the threads end.
    pub fn stop(mut self) {
        self.lifecycle.set(Lifecycle::Stopped);
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(STOP_GRACE);
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            self.lifecycle.set(Lifecycle::Stopped);
            // Dropping a runtime may happen on one of its own threads or in async code;
            // shutting down in the background is safe from anywhere.
            runtime.shutdown_background();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::platform::VaultKey;

    struct Keychain {
        key: Result<[u8; 32], PlatformError>,
        asked: AtomicUsize,
    }

    impl Platform for Keychain {
        fn vault_key(&self) -> Result<VaultKey, PlatformError> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            self.key.clone().map(VaultKey::new)
        }
    }

    fn keychain(key: Result<[u8; 32], PlatformError>) -> Arc<Keychain> {
        Arc::new(Keychain {
            key,
            asked: AtomicUsize::new(0),
        })
    }

    /// The first lifecycle state after `Starting`, or `None` after 5 s.
    fn settled(core: &Core) -> Option<Lifecycle> {
        let mut changes = core.lifecycle().changes();
        core.handle().block_on(async {
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    match changes.next().await {
                        Some(Lifecycle::Starting) => {}
                        other => return other,
                    }
                }
            })
            .await
            .ok()
            .flatten()
        })
    }

    #[test]
    fn it_is_ready_once_the_platform_gives_a_vault_key() {
        let platform = keychain(Ok([7; 32]));
        let core = Core::start(platform.clone()).unwrap();
        assert_eq!(settled(&core), Some(Lifecycle::Ready));
        assert_eq!(platform.asked.load(Ordering::SeqCst), 1);
        core.stop();
    }

    #[test]
    fn it_fails_with_the_platforms_reason() {
        let reason = PlatformError::Unavailable("before first unlock".into());
        let core = Core::start(keychain(Err(reason.clone()))).unwrap();
        assert_eq!(settled(&core), Some(Lifecycle::Failed(reason)));
    }

    #[test]
    fn work_runs_on_the_cores_threads() {
        let core = Core::start(keychain(Ok([1; 32]))).unwrap();
        let name = core
            .handle()
            .block_on(core.spawn(async { std::thread::current().name().map(str::to_owned) }))
            .unwrap();
        assert_eq!(name.as_deref(), Some("songbird-core"));
    }

    #[test]
    fn readers_see_the_core_stop() {
        let core = Core::start(keychain(Ok([1; 32]))).unwrap();
        assert_eq!(settled(&core), Some(Lifecycle::Ready));
        let mut changes = core.lifecycle().changes();
        assert_eq!(changes.try_next(), Some(Lifecycle::Ready));
        core.stop();
        assert_eq!(changes.try_next(), Some(Lifecycle::Stopped));
    }
}
