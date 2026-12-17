//! The notification extension's pass (D-0342, GAP-4).
//!
//! A push says nothing (D-0036): it only wakes the phone. On iOS the notification extension
//! then starts a headless core ([`crate::Config::headless`]) on the store it shares with the app,
//! and runs one pass: connect as this device, take what waits (stored, acknowledged, and a
//! Delivered receipt sent for each message, as the app does), let the notice rules decide what
//! each deserves, close the connection cleanly and hand the notices back. The extension stops
//! the core before it shows anything, so the store and its lock are let go before iOS suspends
//! it.
//!
//! The rules are the app's own (`notify.rs`): hidden content, the app lock or a locked chat give
//! "Songbird / New message" with no sender; a muted or archived chat, or messages turned off,
//! give no notice at all. Nothing the server sent decides anything.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use crate::core::{Core, CoreError, Failure, Lifecycle};
use crate::delivery::Link;
use crate::notify::Notice;
use crate::storelock::LockError;

/// No frame for this long after the connection is up: the server has nothing more waiting.
const QUIET: Duration = Duration::from_millis(800);
/// How often the pass looks.
const TICK: Duration = Duration::from_millis(50);
/// What the clean close may take (the last ACK and the close frame).
const CLOSE: Duration = Duration::from_secs(1);
/// What one photo may take to fetch, within the budget.
const PHOTO: Duration = Duration::from_secs(3);
/// Notices kept for one pass: the newest per chat, at most this many chats.
const MAX_NOTICES: usize = 16;

/// What a pass found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pass {
    /// The notices, oldest first: at most one per chat (the newest), at most [`MAX_NOTICES`].
    pub notices: Vec<PassNotice>,
    /// This account (a group's notice names it among the recipients).
    pub me: [u8; 16],
    /// The app icon's badge after the pass.
    pub badge: u32,
    /// Frames that came in on the connection (envelopes, and the connection's own), for the
    /// extension's log.
    pub frames: u64,
}

/// A notice and the photos it is drawn with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassNotice {
    pub notice: Notice,
    /// The sender's photo, opened; only when the notice names its sender.
    pub photo: Option<Vec<u8>>,
    /// The group's photo, opened; only for a group's notice that shows its content.
    pub group_photo: Option<Vec<u8>>,
}

/// Why a pass found nothing to show.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PassError {
    /// The app has the store (it is running, and shows its own notices).
    #[error("the app has the store open")]
    Busy,
    /// No account on this device.
    #[error("there's no account on this device")]
    NoAccount,
    /// The core couldn't open the store, or reach the server, in time.
    #[error("{0}")]
    Failed(String),
}

/// The notices a headless core decides, kept as they are decided, and how many are still being
/// decided: the pass waits for those before it ends.
#[derive(Debug, Default)]
pub(crate) struct Collected {
    notices: Mutex<Vec<Notice>>,
    deciding: AtomicUsize,
}

/// One notice being decided; the pass waits until none is.
#[derive(Debug)]
pub(crate) struct Deciding(Arc<Collected>);

impl Deciding {
    /// Keeps the notice decided.
    pub(crate) fn keep(&self, notice: Notice) {
        self.0.keep(notice);
    }
}

impl Drop for Deciding {
    fn drop(&mut self) {
        self.0.deciding.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Collected {
    /// Keeps a notice.
    pub(crate) fn keep(&self, notice: Notice) {
        self.notices
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(notice);
    }

    /// Says a notice is being decided, until the answer is dropped.
    pub(crate) fn deciding(self: &Arc<Self>) -> Deciding {
        self.deciding.fetch_add(1, Ordering::AcqRel);
        Deciding(Arc::clone(self))
    }

    /// Whether every notice started was decided.
    fn settled(&self) -> bool {
        self.deciding.load(Ordering::Acquire) == 0
    }

    /// The newest notice per chat, oldest first, at most [`MAX_NOTICES`].
    fn take(&self) -> Vec<Notice> {
        let all = std::mem::take(&mut *self.notices.lock().unwrap_or_else(PoisonError::into_inner));
        newest_per_chat(all)
    }
}

/// One notice per chat (a newer replaces the older, as on screen), in the order the chats last
/// had one; the newest [`MAX_NOTICES`] chats.
fn newest_per_chat(all: Vec<Notice>) -> Vec<Notice> {
    let mut kept: Vec<Notice> = Vec::new();
    for n in all {
        kept.retain(|k| k.chat != n.chat);
        kept.push(n);
    }
    let extra = kept.len().saturating_sub(MAX_NOTICES);
    kept.drain(..extra);
    kept
}

impl Core {
    /// Runs the notification extension's pass on a headless core (D-0342): waits for the store,
    /// takes what waits on the server until it has been quiet for a moment, closes the
    /// connection cleanly, and answers the notices with their photos. Ends early, keeping what
    /// was taken, when `cut` turns `true` (the app wants the store, or time is running out) or
    /// at `budget`. Stop the core afterwards: that closes the store and lets its lock go.
    ///
    /// # Errors
    /// [`PassError`].
    pub async fn pass(
        &self,
        budget: Duration,
        cut: watch::Receiver<bool>,
    ) -> Result<Pass, PassError> {
        let deadline = Instant::now() + budget;
        let collected = self
            .shared()
            .collected
            .clone()
            .ok_or_else(|| PassError::Failed("not a headless core".into()))?;
        let cut_now = || *cut.borrow();
        self.pass_store_open(deadline, &cut).await?;
        let session = match self.session() {
            Ok(s) => s,
            Err(CoreError::NoAccount) => return Err(PassError::NoAccount),
            Err(e) => return Err(PassError::Failed(e.to_string())),
        };
        let me = self.account().get().ok_or(PassError::NoAccount)?.id;
        // What waits, until quiet.
        let delivery = session.delivery.clone();
        let (reached, frames) = until_quiet(&delivery, deadline, &cut).await?;
        // What the inbox queued on the messenger ends first, then the notices being decided
        // (they read the store through it), within the budget.
        let _ = session.actor.with(|_| ()).await;
        while !collected.settled() && Instant::now() < deadline && !cut_now() {
            tokio::time::sleep(TICK).await;
        }
        // The Delivered receipts for what came go now, not on the inbox's timer, which stopping
        // would cancel (D-0340). Cut short, they stay queued in the store: the app sends them
        // as it connects.
        if reached && Instant::now() < deadline && !cut_now() {
            let flushed = session.actor.run(|m| {
                Box::pin(async move {
                    if let Err(e) = m.flush_receipts().await {
                        log::info!("delivered receipts wait for the app: {e}");
                    }
                })
            });
            let left = deadline.saturating_duration_since(Instant::now());
            if tokio::time::timeout(left, flushed).await.is_err() {
                log::info!("delivered receipts wait for the app: out of time");
            }
        }
        delivery.close_cleanly(CLOSE).await;
        if !reached {
            return Err(PassError::Failed(
                "the server wasn't reached in time".into(),
            ));
        }
        let mut notices = Vec::new();
        for notice in collected.take() {
            let photos_due = Instant::now() < deadline && !cut_now();
            let photo = match notice.from {
                Some(from) if photos_due => self.photo(self.avatar(from), deadline).await,
                _ => None,
            };
            let group_photo = if notice.group && photos_due {
                self.photo(self.group_photo(notice.chat), deadline).await
            } else {
                None
            };
            notices.push(PassNotice {
                notice,
                photo,
                group_photo,
            });
        }
        crate::chats::refresh(&session.actor, &session.records, &self.shared().views.chats).await;
        Ok(Pass {
            notices,
            me,
            badge: self.badge(),
            frames,
        })
    }

    /// Waits for the store to open (the lock, the vault, the session).
    async fn pass_store_open(
        &self,
        deadline: Instant,
        cut: &watch::Receiver<bool>,
    ) -> Result<(), PassError> {
        loop {
            match self.lifecycle().get() {
                Lifecycle::Ready => return Ok(()),
                Lifecycle::Failed(Failure::Lock(LockError::Busy)) => return Err(PassError::Busy),
                Lifecycle::Failed(f) => return Err(PassError::Failed(f.to_string())),
                Lifecycle::Stopped => return Err(PassError::Failed("stopped".into())),
                Lifecycle::Starting => {}
            }
            if Instant::now() >= deadline || *cut.borrow() {
                return Err(PassError::Failed("the store didn't open in time".into()));
            }
            tokio::time::sleep(TICK).await;
        }
    }

    /// A photo, if it comes within [`PHOTO`] and the pass's deadline.
    async fn photo(
        &self,
        fetch: impl Future<Output = Result<Option<Vec<u8>>, CoreError>>,
        deadline: Instant,
    ) -> Option<Vec<u8>> {
        let wait = deadline
            .saturating_duration_since(Instant::now())
            .min(PHOTO);
        match tokio::time::timeout(wait, fetch).await {
            Ok(Ok(photo)) => photo,
            Ok(Err(e)) => {
                log::info!("a notice's photo wasn't fetched: {e}");
                None
            }
            Err(_) => None,
        }
    }
}

/// Takes what waits on the connection until nothing has come for [`QUIET`] after it is up, or
/// the deadline, or a cut. Answers whether the server was reached, and the frames that came.
async fn until_quiet(
    delivery: &crate::delivery::Delivery,
    deadline: Instant,
    cut: &watch::Receiver<bool>,
) -> Result<(bool, u64), PassError> {
    let started = delivery.activity();
    let mut connected_at: Option<Instant> = None;
    let mut seen = started;
    let mut last = Instant::now();
    loop {
        let now = Instant::now();
        if now >= deadline || *cut.borrow() {
            break;
        }
        match delivery.link().get() {
            Link::Connected => {
                connected_at.get_or_insert(now);
            }
            Link::Refused(code) => {
                return Err(PassError::Failed(format!("delivery refused ({code})")));
            }
            Link::Off => break,
            Link::Connecting | Link::Retrying => {}
        }
        let activity = delivery.activity();
        if activity != seen {
            seen = activity;
            last = now;
        }
        if let Some(at) = connected_at
            && now.duration_since(at.max(last)) >= QUIET
        {
            break;
        }
        tokio::time::sleep(TICK).await;
    }
    Ok((connected_at.is_some(), seen.saturating_sub(started)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notify::NoticeKind;

    fn notice(chat: u8, body: &str) -> Notice {
        Notice {
            chat: [chat; 16],
            kind: NoticeKind::Message,
            title: "Ana".into(),
            body: body.into(),
            silent: false,
            tone: "Chirp".into(),
            from: None,
            from_name: String::new(),
            group: false,
        }
    }

    #[test]
    fn one_notice_per_chat_the_newest_in_the_order_they_came() {
        let kept = newest_per_chat(vec![notice(1, "a"), notice(2, "b"), notice(1, "c")]);
        let bodies: Vec<&str> = kept.iter().map(|n| n.body.as_str()).collect();
        assert_eq!(bodies, ["b", "c"]);
    }

    #[test]
    fn at_most_the_newest_sixteen_chats() {
        let all: Vec<Notice> = (0..40u8).map(|c| notice(c, "x")).collect();
        let kept = newest_per_chat(all);
        assert_eq!(kept.len(), MAX_NOTICES);
        assert_eq!(kept.first().map(|n| n.chat), Some([24; 16]));
    }
}
