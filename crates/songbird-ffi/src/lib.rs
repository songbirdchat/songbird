//! The core for SwiftUI and Compose (D-0190): `songbird-session` through BoltFFI, chosen by
//! benchmark on the iPhone (D-0191). Desktop uses `songbird-session` directly.
//!
//! What the apps see:
//! - [`SongbirdCore`]: the one core of the process. Swift and Kotlin start it at launch with
//!   their [`PlatformHost`], read [`SongbirdCore::state`] and watch [`SongbirdCore::states`]
//!   (an `AsyncStream` in Swift, a `Flow` in Kotlin);
//! - [`PlatformHost`]: what the core asks of the app, implemented once in Swift and once in
//!   Kotlin.
//!
//! This crate only translates: each export calls the core and converts types, so nothing here
//! needs its own tests beyond the conversions. M1 adds the core's services.
#![allow(
    unsafe_code,
    reason = "BoltFFI's #[export] and #[data] expand to the extern \"C\" ABI; no hand-written unsafe code is here"
)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use boltffi::{EventSubscription, data, export};
use songbird_session::{Core, Lifecycle, Platform, PlatformError, VaultKey};

boltffi::scaffolding!();

/// Where the core is in its life, as the apps see it.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreState {
    /// Started; checking it has what it needs.
    Starting,
    /// Running.
    Ready,
    /// The platform couldn't give what the core needs.
    Failed { reason: String },
    /// Stopped by the app.
    Stopped,
}

impl From<Lifecycle> for CoreState {
    fn from(state: Lifecycle) -> Self {
        match state {
            Lifecycle::Starting => Self::Starting,
            Lifecycle::Ready => Self::Ready,
            Lifecycle::Failed(e) => Self::Failed {
                reason: e.to_string(),
            },
            Lifecycle::Stopped => Self::Stopped,
        }
    }
}

/// Why the core couldn't start.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartFailure {
    /// A core is already running in this process; there is one per process.
    AlreadyRunning,
    /// The operating system refused the core's threads.
    Runtime { reason: String },
}

impl std::fmt::Display for StartFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyRunning => f.write_str("a core is already running in this process"),
            Self::Runtime { reason } => write!(f, "the core's runtime: {reason}"),
        }
    }
}

impl std::error::Error for StartFailure {}

/// What the core asks of the app. Swift and Kotlin implement it once each.
#[export]
pub trait PlatformHost: Send + Sync {
    /// The 32-byte vault key from the Keychain (iOS) or the Keystore (Android): the one kept,
    /// or a new one made and kept now. An empty answer means the key store can't give one now
    /// (before the phone's first unlock, for example); `reason` then says why.
    fn vault_key(&self) -> KeyAnswer;
}

/// The platform's answer to [`PlatformHost::vault_key`].
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyAnswer {
    /// The key, or empty.
    pub key: Vec<u8>,
    /// Why there is no key; empty with a key.
    pub reason: String,
}

/// The app's [`PlatformHost`] as the core's [`Platform`].
struct Host(Arc<dyn PlatformHost>);

impl Platform for Host {
    fn vault_key(&self) -> Result<VaultKey, PlatformError> {
        let answer = self.0.vault_key();
        if answer.key.is_empty() {
            return Err(PlatformError::Unavailable(answer.reason));
        }
        let len = answer.key.len();
        let key: [u8; 32] = answer
            .key
            .try_into()
            .map_err(|_| PlatformError::Refused(format!("a vault key of {len} bytes, not 32")))?;
        Ok(VaultKey::new(key))
    }
}

/// Set while a core runs: there is one per process.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// How many states the stream holds for a slow reader. The core's state changes a handful of
/// times in a process's life; the stream drops none of them (see [`SongbirdCore::start`]).
const STATE_BUFFER: usize = 64;

/// The core of this process.
#[export]
pub struct SongbirdCore {
    core: Mutex<Option<Core>>,
    states: Arc<EventSubscription<CoreState>>,
}

impl std::fmt::Debug for SongbirdCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SongbirdCore")
            .field("state", &self.state())
            .finish_non_exhaustive()
    }
}

#[export]
impl SongbirdCore {
    /// Starts the core over the app's `platform`. It returns at once, in `Starting`; the
    /// vault key is asked for on the core's threads.
    ///
    /// # Errors
    /// [`StartFailure::AlreadyRunning`] while another core runs in the process;
    /// [`StartFailure::Runtime`] when the threads are refused.
    pub fn start(platform: Arc<dyn PlatformHost>) -> Result<SongbirdCore, StartFailure> {
        if RUNNING.swap(true, Ordering::SeqCst) {
            return Err(StartFailure::AlreadyRunning);
        }
        let core = match Core::start(Arc::new(Host(platform))) {
            Ok(core) => core,
            Err(e) => {
                RUNNING.store(false, Ordering::SeqCst);
                return Err(StartFailure::Runtime {
                    reason: e.to_string(),
                });
            }
        };
        let states = Arc::new(EventSubscription::new(STATE_BUFFER));
        let mut changes = core.lifecycle().changes();
        let sink = Arc::clone(&states);
        core.spawn(async move {
            while let Some(state) = changes.next().await {
                let state = CoreState::from(state);
                // BoltFFI's buffer refuses an event when full: wait for the reader rather
                // than lose a state.
                while !sink.push_event(state.clone()) {
                    if !sink.is_active() {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            }
        });
        Ok(SongbirdCore {
            core: Mutex::new(Some(core)),
            states,
        })
    }

    /// Where the core is now.
    pub fn state(&self) -> CoreState {
        let core = self.core.lock().unwrap_or_else(PoisonError::into_inner);
        core.as_ref()
            .map_or(CoreState::Stopped, |core| core.lifecycle().get().into())
    }

    /// Every state from now on, starting with the current one. One reader per core: BoltFFI's
    /// stream has a single consumer.
    #[ffi_stream(item = CoreState)]
    pub fn states(&self) -> Arc<EventSubscription<CoreState>> {
        Arc::clone(&self.states)
    }

    /// Stops the core. A new one can be started afterwards.
    pub fn stop(&self) {
        let core = self
            .core
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(core) = core {
            core.stop();
            // The stream's feeder ended with the runtime; the last state is said here.
            let _ = self.states.push_event(CoreState::Stopped);
            RUNNING.store(false, Ordering::SeqCst);
        }
    }
}

impl Drop for SongbirdCore {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Answer(KeyAnswer);

    impl PlatformHost for Answer {
        fn vault_key(&self) -> KeyAnswer {
            self.0.clone()
        }
    }

    fn answer(key: Vec<u8>, reason: &str) -> Arc<dyn PlatformHost> {
        Arc::new(Answer(KeyAnswer {
            key,
            reason: reason.to_owned(),
        }))
    }

    #[test]
    fn the_platforms_answer_becomes_the_cores() {
        let host = Host(answer(vec![9; 32], ""));
        assert_eq!(host.vault_key().map(|k| *k), Ok([9; 32]));
        let host = Host(answer(Vec::new(), "before first unlock"));
        assert_eq!(
            host.vault_key().map(|k| *k),
            Err(PlatformError::Unavailable("before first unlock".into()))
        );
        let host = Host(answer(vec![1; 16], ""));
        assert_eq!(
            host.vault_key().map(|k| *k),
            Err(PlatformError::Refused(
                "a vault key of 16 bytes, not 32".into()
            ))
        );
    }

    #[test]
    fn states_cross_with_their_reason() {
        assert_eq!(CoreState::from(Lifecycle::Ready), CoreState::Ready);
        assert_eq!(
            CoreState::from(Lifecycle::Failed(PlatformError::Refused("no".into()))),
            CoreState::Failed {
                reason: "the platform refused: no".into()
            }
        );
    }

    /// One test drives the process-wide core, so no other test races it for `RUNNING`.
    #[test]
    fn one_core_per_process_and_its_states_reach_the_stream() {
        let core = SongbirdCore::start(answer(vec![3; 32], "")).unwrap();
        assert_eq!(
            SongbirdCore::start(answer(vec![3; 32], "")).err(),
            Some(StartFailure::AlreadyRunning)
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while core.state() != CoreState::Ready {
            assert!(std::time::Instant::now() < deadline, "never ready");
            std::thread::sleep(Duration::from_millis(5));
        }
        core.stop();
        assert_eq!(core.state(), CoreState::Stopped);
        let mut seen = Vec::new();
        while let Some(state) = core.states.pop_event() {
            seen.push(state);
        }
        assert_eq!(seen.first(), Some(&CoreState::Starting));
        assert!(seen.contains(&CoreState::Ready), "{seen:?}");
        assert_eq!(seen.last(), Some(&CoreState::Stopped));
        // Stopped, the process can start a core again.
        let again = SongbirdCore::start(answer(vec![3; 32], "")).unwrap();
        again.stop();
    }
}
