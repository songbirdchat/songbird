//! The app lock (SET-10, the NSH app's `backend/lock.rs` and `features/lock.rs`): six digits
//! kept only on this device. The passcode is never sent and never stored: only a random salt and
//! PBKDF2-HMAC-SHA256 of it (600,000 rounds, OWASP's figure), checked in constant time.
//!
//! Wrong guesses wait longer and longer (30 s after five, doubling, at most about 8.5 hours).
//! The count and the wait still to serve are kept in the store, so closing the app resets
//! neither; the wait counts down on the monotonic clock, so moving the phone's clock forward
//! skips nothing (D-0108).
//!
//! The core also says when the lock is due: at start when it's on, and when the app comes back
//! after the delay the user chose, measured on both clocks (the wall clock counts while the
//! phone sleeps; the monotonic one can't be set), and whenever the wall clock went backwards.

use std::num::NonZeroU32;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use aws_lc_rs::pbkdf2;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::core::{Core, CoreError};
use crate::kv;
use crate::settings::LockAfter;
use crate::wire;

const ROUNDS: u32 = 600_000;
/// Digits in a passcode.
pub const PASSCODE_DIGITS: usize = 6;
/// Wrong guesses allowed before the first wait.
pub const FREE_TRIES: u32 = 5;
const SALT: usize = 16;
const HASH: usize = 32;

/// Whether the lock is on, and how the guesses stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LockStatus {
    /// A passcode is set and the lock is on.
    pub on: bool,
    /// Wrong guesses since the last right one.
    pub wrong: u32,
    /// The wait before the next guess (ms); 0 when one may be made now.
    pub wait_ms: u64,
}

/// What a passcode opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unlock {
    /// It was right.
    Opened,
    /// It was wrong: the count, and the wait it earned (ms).
    Wrong {
        /// Wrong guesses since the last right one.
        wrong: u32,
        /// The wait before the next guess (ms).
        wait_ms: u64,
    },
    /// A wait is still running: nothing was checked.
    Waiting {
        /// The wait left (ms).
        wait_ms: u64,
    },
}

/// The guesses as kept in the store.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
struct Tries {
    wrong: u32,
    left_ms: u64,
}

/// This process's view: the guesses (with the wait's end on the monotonic clock), and when the
/// app went away.
#[derive(Debug, Default)]
pub(crate) struct AppLock {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    /// Whether a passcode is stored, once read from the store.
    set: Option<bool>,
    /// Wrong guesses and when their wait ends, once read from the store.
    tries: Option<(u32, Instant)>,
    /// When the app went away: the wall clock (ms) and the monotonic one.
    away: Option<(u64, Instant)>,
}

impl AppLock {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Another account, or none: forget this one's guesses.
    pub(crate) fn reset(&self) {
        *self.state() = State::default();
    }
}

/// Reads whether a passcode is stored, and the guesses, as the session opens: first in the
/// actor's queue, so the lock's status never waits behind a network job (a slow server once
/// held a cold start on a blank screen for 51 s).
pub(crate) async fn load(actor: &crate::actor::Actor, lock: &AppLock) {
    let read = actor
        .with(|m| {
            let set =
                kv::get_bytes(&m.store, kv::key::APP_LOCK).is_some_and(|v| v.len() == SALT + HASH);
            let kept: Option<Tries> = kv::get(&m.store, kv::key::APP_LOCK_TRIES);
            (set, kept)
        })
        .await;
    if let Ok((set, kept)) = read {
        let mut state = lock.state();
        state.set = Some(set);
        let t = kept.unwrap_or_default();
        state
            .tries
            .get_or_insert_with(|| (t.wrong, Instant::now() + Duration::from_millis(t.left_ms)));
    }
}

fn rounds() -> NonZeroU32 {
    NonZeroU32::new(ROUNDS).unwrap_or(NonZeroU32::MIN)
}

fn valid(code: &str) -> bool {
    code.len() == PASSCODE_DIGITS && code.bytes().all(|b| b.is_ascii_digit())
}

fn derive(code: &[u8], salt: &[u8; SALT]) -> [u8; HASH] {
    let mut out = [0u8; HASH];
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, rounds(), salt, code, &mut out);
    out
}

/// How long to wait before the next guess after `wrong` wrong ones.
#[must_use]
pub(crate) fn wait_after(wrong: u32) -> Duration {
    if wrong < FREE_TRIES {
        return Duration::ZERO;
    }
    let doublings = (wrong - FREE_TRIES).min(10);
    Duration::from_secs(30u64 << doublings)
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// How long the app may be away before it locks again.
fn delay(after: LockAfter) -> u64 {
    match after {
        LockAfter::Immediately => 0,
        LockAfter::Minute => 60_000,
        LockAfter::Hour => 3_600_000,
    }
}

/// Whether being away from `left` (wall ms, monotonic) to now (`now_ms`, `now`) reaches
/// `delay_ms`: on either clock, or with the wall clock gone backwards.
fn due(left: (u64, Instant), now_ms: u64, now: Instant, delay_ms: u64) -> bool {
    let Some(wall) = now_ms.checked_sub(left.0) else {
        return true;
    };
    let mono = millis(now.saturating_duration_since(left.1));
    wall.max(mono) >= delay_ms
}

impl Core {
    /// Whether the app lock is on, and the guesses' count and wait. Opening the app with it on
    /// shows the lock screen.
    ///
    /// # Errors
    /// [`CoreError::NotReady`] with no session; the store's.
    pub async fn app_lock_status(&self) -> Result<LockStatus, CoreError> {
        let (set, wrong, wait_ms) = self.lock_tries().await?;
        let on = set && self.shared().views.settings.get().app_lock;
        Ok(LockStatus { on, wrong, wait_ms })
    }

    /// Sets the passcode (six digits) and turns the lock on. The digits stay on this device.
    ///
    /// # Errors
    /// The passcode's form; the store's.
    pub async fn set_app_passcode(&self, code: String) -> Result<(), CoreError> {
        let code = Zeroizing::new(code);
        if !valid(&code) {
            return Err(CoreError::Invalid("the passcode is six digits"));
        }
        let s = self.session()?;
        let salt: [u8; SALT] = wire::random();
        let hash = tokio::task::spawn_blocking(move || derive(code.as_bytes(), &salt))
            .await
            .map_err(|_| CoreError::Invalid("the passcode couldn't be kept"))?;
        let mut stored = Zeroizing::new(Vec::with_capacity(SALT + HASH));
        stored.extend_from_slice(&salt);
        stored.extend_from_slice(&hash);
        s.actor
            .with(move |m| {
                kv::put_bytes(&m.store, kv::key::APP_LOCK, &stored)?;
                kv::clear(&m.store, kv::key::APP_LOCK_TRIES)
            })
            .await??;
        {
            let mut state = self.shared().views.app_lock.state();
            state.set = Some(true);
            state.tries = Some((0, Instant::now()));
        }
        let mut next = self.shared().views.settings.get();
        next.app_lock = true;
        self.set_settings(next).await
    }

    /// Checks a passcode on the lock screen. During a wait nothing is checked.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] with the lock off; the store's.
    pub async fn check_app_passcode(&self, code: String) -> Result<Unlock, CoreError> {
        let code = Zeroizing::new(code);
        let (set, wrong, wait_ms) = self.lock_tries().await?;
        if !set {
            return Err(CoreError::Invalid("app lock is off"));
        }
        if wait_ms > 0 {
            return Ok(Unlock::Waiting { wait_ms });
        }
        let s = self.session()?;
        let stored = s
            .actor
            .with(|m| kv::get_bytes(&m.store, kv::key::APP_LOCK))
            .await?;
        let parts = stored.as_ref().and_then(|v| {
            let (salt, hash) = v.split_first_chunk::<SALT>()?;
            (hash.len() == HASH).then(|| (*salt, Zeroizing::new(hash.to_vec())))
        });
        let right = match parts {
            Some((salt, hash)) if valid(&code) => tokio::task::spawn_blocking(move || {
                pbkdf2::verify(
                    pbkdf2::PBKDF2_HMAC_SHA256,
                    rounds(),
                    &salt,
                    code.as_bytes(),
                    &hash,
                )
                .is_ok()
            })
            .await
            .unwrap_or(false),
            _ => false,
        };
        if right {
            self.app_lock_opened().await?;
            return Ok(Unlock::Opened);
        }
        let wrong = wrong.saturating_add(1);
        let wait = wait_after(wrong);
        self.shared().views.app_lock.state().tries = Some((wrong, Instant::now() + wait));
        self.keep_tries(Tries {
            wrong,
            left_ms: millis(wait),
        })
        .await?;
        Ok(Unlock::Wrong {
            wrong,
            wait_ms: millis(wait),
        })
    }

    /// The device's own check (Face ID, a fingerprint) opened the lock: the count starts again.
    /// The screens don't offer it during a wait.
    ///
    /// # Errors
    /// The store's.
    pub async fn app_lock_opened(&self) -> Result<(), CoreError> {
        self.shared().views.app_lock.state().tries = Some((0, Instant::now()));
        self.keep_tries(Tries::default()).await
    }

    /// Turns the lock off with the passcode: the stored hash is erased.
    ///
    /// # Errors
    /// As [`Core::check_app_passcode`].
    pub async fn turn_off_app_lock(&self, code: String) -> Result<Unlock, CoreError> {
        let answer = self.check_app_passcode(code).await?;
        if answer != Unlock::Opened {
            return Ok(answer);
        }
        let s = self.session()?;
        s.actor
            .with(|m| {
                kv::clear(&m.store, kv::key::APP_LOCK)?;
                kv::clear(&m.store, kv::key::APP_LOCK_TRIES)
            })
            .await??;
        self.shared().views.app_lock.state().set = Some(false);
        let mut next = self.shared().views.settings.get();
        next.app_lock = false;
        next.app_lock_biometrics = false;
        self.set_settings(next).await?;
        Ok(Unlock::Opened)
    }

    /// The app went to the background.
    pub fn app_went_away(&self) {
        self.shared().views.app_lock.state().away = Some((wire::now_ms(), Instant::now()));
    }

    /// The app came back: answers whether the lock is due (it's on, and the app was away for at
    /// least the delay the user chose).
    #[must_use]
    pub fn app_came_back(&self) -> bool {
        let views = &self.shared().views;
        let Some(left) = views.app_lock.state().away.take() else {
            return false;
        };
        let settings = views.settings.get();
        settings.app_lock
            && due(
                left,
                wire::now_ms(),
                Instant::now(),
                delay(settings.app_lock_after),
            )
    }

    /// Whether a passcode is stored, the wrong guesses, and the wait left (ms), saving what's
    /// left so a restart resumes it.
    async fn lock_tries(&self) -> Result<(bool, u32, u64), CoreError> {
        let s = self.session()?;
        // Read as the session opened (`load`); the store only if that read failed.
        let known = {
            let state = self.shared().views.app_lock.state();
            state.set.zip(state.tries)
        };
        let (set, (wrong, until)) = if let Some(k) = known {
            k
        } else {
            load(&s.actor, &self.shared().views.app_lock).await;
            let state = self.shared().views.app_lock.state();
            // Still unread: the store failed. Never answer "off" for a lock we couldn't read.
            state
                .set
                .zip(state.tries)
                .ok_or(CoreError::Stopped(crate::actor::Stopped))?
        };
        let now = Instant::now();
        let left = millis(until.saturating_duration_since(now));
        if wrong > 0 {
            self.keep_tries(Tries {
                wrong,
                left_ms: left,
            })
            .await?;
        }
        Ok((set, wrong, left))
    }

    async fn keep_tries(&self, tries: Tries) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| kv::put(&m.store, kv::key::APP_LOCK_TRIES, &tries))
            .await??;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passcode_is_kept_only_as_a_salted_slow_hash() {
        let salt: [u8; SALT] = wire::random();
        let other: [u8; SALT] = wire::random();
        let h = derive(b"123456", &salt);
        assert_ne!(h, derive(b"123457", &salt));
        assert_ne!(h, derive(b"123456", &other));
        assert!(pbkdf2::verify(pbkdf2::PBKDF2_HMAC_SHA256, rounds(), &salt, b"123456", &h).is_ok());
    }

    #[test]
    fn only_six_digits_make_a_passcode() {
        assert!(valid("024680"));
        assert!(!valid("12345"));
        assert!(!valid("1234567"));
        assert!(!valid("12345a"));
        assert!(!valid("١٢٣٤٥٦"));
    }

    #[test]
    fn wrong_guesses_wait_longer_and_longer() {
        assert_eq!(wait_after(4).as_secs(), 0);
        assert_eq!(wait_after(5).as_secs(), 30);
        assert_eq!(wait_after(6).as_secs(), 60);
        assert_eq!(wait_after(100).as_secs(), 30 << 10);
    }

    #[test]
    fn the_lock_is_due_on_either_clock_or_a_clock_set_back() {
        let then = Instant::now();
        let later = then + Duration::from_secs(61);
        // A minute on the monotonic clock, though the wall clock says nothing passed.
        assert!(due((1_000_000, then), 1_000_000, later, 60_000));
        // A minute on the wall clock while the phone slept.
        assert!(due((1_000_000, then), 1_061_000, then, 60_000));
        // Not yet.
        assert!(!due(
            (1_000_000, then),
            1_030_000,
            then + Duration::from_secs(30),
            60_000
        ));
        // The wall clock went backwards.
        assert!(due((1_000_000, then), 999_000, then, 3_600_000));
        // Immediately means at once.
        assert!(due((1_000_000, then), 1_000_000, then, 0));
    }
}
