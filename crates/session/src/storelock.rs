//! One core at a time on a data directory, across processes (D-0342).
//!
//! On iOS the app and its notification extension share the store in the app group's container.
//! Each runs its own core, with its own view of the ratchets, the sequence numbers and the
//! outbox in memory, so two open at once would each write what the other then overwrites: a
//! ratchet stepped twice, a message lost. The lock makes them take turns. It is an advisory
//! `flock` on a file of its own beside the store, taken before the vault is read and released
//! only after the store is closed: the actor's thread holds it to the end (`Actor::spawn_holding`).
//!
//! iOS kills a process that suspends holding a lock on a file in a shared container
//! (`0xdead10cc`), so neither process may be suspended with a core running: the app stops its
//! core when it's put away, and the extension stops its own before it hands iOS the notice.
//! On the other platforms the lock only keeps a second copy of the app off the same store.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::time::Duration;

/// The lock's file in the data directory. It holds nothing: only its lock means anything.
pub(crate) const FILE: &str = "songbird.lock";

/// How often a core waiting for the lock asks again.
const POLL: Duration = Duration::from_millis(50);

/// The lock, held until dropped (the file closes, and the system releases it with the file:
/// also when the process dies).
#[derive(Debug)]
pub(crate) struct StoreLock(#[allow(dead_code, reason = "held for its lock")] File);

/// Why the lock wasn't taken.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LockError {
    /// Another process (or another core in this one) has the store open, for longer than this
    /// core would wait.
    #[error("another Songbird process has this device's messages open")]
    Busy,
    /// The lock's file couldn't be made or locked.
    #[error("the store's lock: {0}")]
    Io(String),
}

impl StoreLock {
    /// Takes the lock if it is free now.
    ///
    /// # Errors
    /// [`LockError::Io`]; `Ok(None)` while another holds it.
    pub(crate) fn try_take(dir: &Path) -> Result<Option<Self>, LockError> {
        std::fs::create_dir_all(dir).map_err(|e| LockError::Io(e.kind().to_string()))?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join(FILE))
            .map_err(|e| LockError::Io(e.kind().to_string()))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self(file))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(LockError::Io(e.kind().to_string())),
        }
    }

    /// Takes the lock, waiting for it up to `patience` (`None`: as long as it takes; the app,
    /// whose extension lets go within seconds).
    ///
    /// # Errors
    /// [`LockError`].
    pub(crate) async fn take(dir: &Path, patience: Option<Duration>) -> Result<Self, LockError> {
        let started = tokio::time::Instant::now();
        let mut said = false;
        loop {
            let dir2 = dir.to_owned();
            let taken = tokio::task::spawn_blocking(move || Self::try_take(&dir2))
                .await
                .map_err(|e| LockError::Io(e.to_string()))??;
            if let Some(lock) = taken {
                if said {
                    log::info!(
                        "the store is free after {} ms",
                        started.elapsed().as_millis()
                    );
                }
                return Ok(lock);
            }
            if patience.is_some_and(|p| started.elapsed() >= p) {
                return Err(LockError::Busy);
            }
            if !said {
                log::info!("the store is open in another process: waiting for it");
                said = true;
            }
            tokio::time::sleep(POLL).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // On macOS a concurrent child launch can briefly keep another test's file
    // descriptor alive. Keep that launch outside the immediate drop/reopen check.
    static LAUNCH: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_second_taker_waits_until_the_first_lets_go() {
        let _launch = LAUNCH.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let first = StoreLock::try_take(dir.path()).unwrap().expect("free");
        // Another open file description, as another process would have: refused.
        assert!(StoreLock::try_take(dir.path()).unwrap().is_none());
        drop(first);
        assert!(StoreLock::try_take(dir.path()).unwrap().is_some());
    }

    /// Where [`the_lock_holds_across_processes_until_the_holder_dies`] tells its child process
    /// to take the lock.
    const CHILD: &str = "SONGBIRD_STORELOCK_CHILD";

    /// The child process of the test below: takes the lock, says so, and holds it until killed.
    #[test]
    fn child_process_holds_the_lock() {
        use std::io::Write as _;
        let Some(dir) = std::env::var_os(CHILD) else {
            return; // run on its own: nothing to do
        };
        let lock = StoreLock::try_take(Path::new(&dir)).unwrap();
        let mut out = std::io::stdout().lock();
        writeln!(out, "{}", if lock.is_some() { "HELD" } else { "BUSY" }).unwrap();
        out.flush().unwrap();
        drop(out);
        std::thread::sleep(Duration::from_secs(60));
        drop(lock);
    }

    /// The app and the notification extension are two processes: one's lock keeps the other
    /// off, and a process killed holding it (iOS ends a suspended one that does, and jetsam an
    /// extension past its memory) lets it go with its death.
    #[test]
    fn the_lock_holds_across_processes_until_the_holder_dies() {
        use std::io::BufRead as _;
        let dir = tempfile::tempdir().unwrap();
        let launch = LAUNCH.lock().unwrap();
        // The test binary runs itself again as the child; nothing trusts the path beyond that.
        // nosemgrep: rust.lang.security.current-exe.current-exe
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "storelock::tests::child_process_holds_the_lock",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD, dir.path())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        drop(launch);
        let said = std::io::BufReader::new(child.stdout.take().unwrap())
            .lines()
            .map_while(Result::ok)
            // libtest writes the test's name before its output, on the same line.
            .find_map(|l| ["HELD", "BUSY"].into_iter().find(|w| l.ends_with(w)));
        assert_eq!(said, Some("HELD"), "the child took the lock");
        assert!(
            StoreLock::try_take(dir.path()).unwrap().is_none(),
            "another process's lock keeps this one off"
        );
        child.kill().unwrap(); // SIGKILL: no destructor runs
        child.wait().unwrap();
        assert!(
            StoreLock::try_take(dir.path()).unwrap().is_some(),
            "the lock went with the process"
        );
    }

    #[test]
    fn a_patient_taker_gives_up_as_busy_and_a_waiting_one_gets_it() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let held = StoreLock::try_take(dir.path()).unwrap().expect("free");
        let busy = rt.block_on(StoreLock::take(
            dir.path(),
            Some(Duration::from_millis(120)),
        ));
        assert_eq!(busy.unwrap_err(), LockError::Busy);
        let path = dir.path().to_owned();
        let got = rt.block_on(async move {
            let waiter = tokio::spawn(async move { StoreLock::take(&path, None).await });
            tokio::time::sleep(Duration::from_millis(150)).await;
            drop(held);
            waiter.await.unwrap()
        });
        assert!(got.is_ok());
    }
}
