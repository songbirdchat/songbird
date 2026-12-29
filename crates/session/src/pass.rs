//! The notification extension's pass.
//!
//! A push says nothing: it only wakes the phone. On iOS the notification extension
//! then starts a headless core ([`crate::Runs::Pass`]) on the store it shares with the app,
//! and runs one pass: connect as this device, take what waits (stored, acknowledged, and a
//! Delivered receipt sent for each message, as the app does), read the private groups, let the notice rules decide what
//! each deserves, close the connection cleanly and hand the notices back. The extension stops
//! the core before it shows anything, so the store and its lock are let go before iOS suspends
//! it.
//!
//! The rules are the app's own (`notify.rs`): hidden content, the app lock or a locked chat give
//! "Songbird / New message" with no sender; a muted or archived chat, or messages turned off,
//! give no notice at all. Nothing the server sent decides anything.
//!
//! A phone can also be left behind: the last wake-up of its address was lost, and nobody will wake
//! it again. So a few times a day, when the system lets it, it looks at its private groups by
//! itself ([`Core::look`]), and says nothing of its own. It connects only for the keys of a change
//! that it can't read on without: delivery then sees a phone that nothing woke.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use songbird_app_core::mls::private::wake::Renew;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::core::{Core, CoreError, Failure, Lifecycle, Session};
use crate::delivery::Link;
use crate::group_wakes;
use crate::groups::Limit;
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
/// What a look leaves for reading on and registering once it has the keys that it lacked.
const AFTER_KEYS: Duration = Duration::from_secs(5);
/// What reading the private groups may take: the rest of the budget is for what they brought.
const GROUPS: Duration = Duration::from_secs(10);
/// A call that a group's log started decides its notice after the read ended.
const SETTLE: Duration = Duration::from_millis(300);
/// The longest random wait before registering with a group whose members changed, when there is
/// nothing to show meanwhile.
const REGISTER: Duration = Duration::from_secs(8);
/// What registering may take once it started.
const REGISTERING: Duration = Duration::from_secs(3);
/// Notices kept for one pass: the newest per chat, at most this many chats.
const MAX_NOTICES: usize = 16;

/// What a pass found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pass {
    /// The notices, oldest first: at most one per chat (the newest), at most 16 chats.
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

    /// Whether there is something to show already.
    fn any(&self) -> bool {
        !self
            .notices
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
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
    /// Runs the notification extension's pass on a headless core: waits for the store,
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
        let (session, me) = self.pass_session()?;
        // What waits, until quiet, and the private groups meanwhile: the push doesn't say which
        // of the two it was for. One failing takes nothing from the other.
        let delivery = session.delivery.clone();
        let groups = Limit::new(deadline.min(Instant::now() + GROUPS), &cut);
        let (quiet, news) = tokio::join!(
            until_quiet(&delivery, deadline, &cut),
            self.read_groups(&session, &collected, &groups),
        );
        let (reached, frames) = quiet?;
        // Keys and invitations come right before the change they are for.
        let news = group_wakes::follow_changes(&session.actor, &groups).await || news;
        if news && !cut_now() {
            tokio::time::sleep(SETTLE).await;
        }
        // What the inbox queued on the messenger ends first, then the notices being decided
        // (they read the store through it), within the budget.
        let _ = session.actor.with(|_| ()).await;
        while !collected.settled() && Instant::now() < deadline && !cut_now() {
            tokio::time::sleep(TICK).await;
        }
        if reached {
            let renew = if news || collected.any() {
                Renew::No
            } else {
                Renew::Woken // maybe the service's last one before it drops the address
            };
            let hurry = || collected.any();
            let limits = |until| Limit::new(until, &cut);
            self.register_groups(&session, renew, hurry, deadline, limits)
                .await;
        }
        // The Delivered receipts for what came go now, not on the inbox's timer, which stopping
        // would cancel. Cut short, they stay queued in the store: the app sends them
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

    /// Looks at the private groups of a phone that nothing woke, and leaves its address again
    /// where it is missing or a week old. This is how a phone comes back whose last wake-up was
    /// lost, without anyone opening the app.
    ///
    /// It only reads and registers: what this phone has to say waits, receipts among it. It
    /// connects only where the log of a group has a change whose keys it lacks: they lie in the
    /// mailbox. It then takes and confirms what waits there, and closes the connection again. If
    /// the connection is there already, or this device gets no pushes, there is nothing to do. A
    /// core with a screen says its notices as events
    /// ([`crate::CoreEvent::Notice`]); a headless one answers them, without photos, because
    /// those would have to be fetched. Ends as [`Self::pass`] does.
    ///
    /// # Errors
    /// [`PassError`].
    pub async fn look(
        &self,
        budget: Duration,
        cut: watch::Receiver<bool>,
    ) -> Result<Pass, PassError> {
        let deadline = Instant::now() + budget;
        let asks = self.shared().asks();
        self.pass_store_open(deadline, &cut).await?;
        let (session, me) = self.pass_session()?;
        let mut frames = 0;
        let views = &self.shared().views;
        let collected = self.shared().collected.clone();
        let wakeable = session.actor.with(|m| m.has_push_address()).await;
        if session.delivery.link().get() == Link::Off && matches!(wakeable, Ok(Ok(true))) {
            let limits = |until| Limit::new(until, &cut).reading();
            let order = self.reading_order(&session).await;
            let until = deadline.min(Instant::now() + GROUPS);
            let (mut news, answered) =
                crate::groups::sync_unasked(&session.actor, &order, &limits(until)).await;
            if answered && self.lacks_keys(&session).await {
                frames = self.fetch_keys(&session, asks, deadline, &cut).await;
                if frames > 0 {
                    news = true;
                    let until = deadline.min(Instant::now() + GROUPS);
                    crate::groups::sync_unasked(&session.actor, &order, &limits(until)).await;
                }
            }
            if news {
                views.touch();
                tokio::time::sleep(SETTLE).await;
            }
            let _ = session.actor.with(|_| ()).await;
            while collected.as_ref().is_some_and(|c| !c.settled()) && !limits(deadline).is_reached()
            {
                tokio::time::sleep(TICK).await;
            }
            if !answered {
                return Err(PassError::Failed(
                    "the server wasn't reached in time".into(),
                ));
            }
            let hurry = || collected.as_ref().is_some_and(|c| c.any());
            self.register_groups(&session, Renew::Opened, hurry, deadline, limits)
                .await;
            crate::chats::refresh(&session.actor, &session.records, &views.chats).await;
        }
        let notices = collected.map(|c| c.take()).unwrap_or_default();
        Ok(Pass {
            notices: notices
                .into_iter()
                .map(|notice| PassNotice {
                    notice,
                    photo: None,
                    group_photo: None,
                })
                .collect(),
            me,
            badge: self.badge(),
            frames,
        })
    }

    /// Whether a group that may notify has a change this phone can't read, for want of its keys.
    async fn lacks_keys(&self, session: &Session) -> bool {
        let archived = group_wakes::archived(&session.records, &self.shared().views);
        let missing = session
            .actor
            .with(move |m| m.private_keys_missing(|g| archived.contains(g)))
            .await;
        matches!(missing, Ok(Ok(true)))
    }

    /// Connects, takes what waits, and closes the connection again. Answers the frames that
    /// came. An app that opens meanwhile makes its own connection, and this one ends.
    async fn fetch_keys(
        &self,
        session: &Session,
        asks: u64,
        deadline: Instant,
        cut: &watch::Receiver<bool>,
    ) -> u64 {
        let until = deadline.checked_sub(AFTER_KEYS).unwrap_or(deadline);
        if Instant::now() >= until || !self.shared().run_errand(session, asks) {
            return 0;
        }
        let (reached, frames) = match until_quiet(&session.errand, until, cut).await {
            Ok(done) => done,
            Err(e) => {
                log::info!("the keys of a change weren't fetched: {e}");
                (false, 0)
            }
        };
        session.errand.close_cleanly(CLOSE).await;
        if self.shared().asks() != asks {
            return frames; // the app reads on by itself
        }
        if reached {
            let _ = session.actor.with(|m| m.private_keys_fetched()).await;
        }
        // It rings: the app needs its own connection for that, and closes it afterwards.
        if !self.shared().headless && self.shared().call.get().is_some() {
            let _ = self.reconnect();
        }
        frames
    }

    /// The session of the account on this device, and the account.
    fn pass_session(&self) -> Result<(Arc<Session>, [u8; 16]), PassError> {
        let session = match self.session() {
            Ok(s) => s,
            Err(CoreError::NoAccount) => return Err(PassError::NoAccount),
            Err(e) => return Err(PassError::Failed(e.to_string())),
        };
        let me = self.account().get().ok_or(PassError::NoAccount)?.id;
        Ok((session, me))
    }

    /// The chats in the order their groups are read: those that may notify first, and the
    /// latest first.
    async fn reading_order(&self, session: &Session) -> Vec<[u8; 16]> {
        let views = &self.shared().views;
        crate::chats::refresh(&session.actor, &session.records, &views.chats).await;
        let quiet = group_wakes::quiet(&session.records, views);
        let mut order: Vec<[u8; 16]> = views.chats.get().iter().map(|c| c.id).collect();
        order.sort_by_key(|chat| quiet.contains(chat));
        order
    }

    /// Reads the private groups once the network is there, those that may notify first and the
    /// latest chats before the others. Answers whether there was anything new.
    async fn read_groups(&self, session: &Session, collected: &Collected, limit: &Limit) -> bool {
        let link = session.delivery.link();
        while link.get() != Link::Connected {
            if limit.is_reached() || matches!(link.get(), Link::Off | Link::Refused(_)) {
                return false;
            }
            tokio::time::sleep(TICK).await;
        }
        let order = self.reading_order(session).await;
        crate::groups::sync_woken(&session.actor, &order, limit, || collected.any()).await
    }

    /// Registers this device again with the groups that dropped its address: this is what keeps
    /// a phone notified whose app stays closed after a change of members. What is left undone is
    /// planned in the store, for the next pass or the app. `hurry`: someone is waiting to read
    /// a message. `limits`: the limit that ends at a moment.
    async fn register_groups(
        &self,
        session: &Session,
        mut renew: Renew,
        hurry: impl Fn() -> bool,
        deadline: Instant,
        limits: impl Fn(Instant) -> Limit,
    ) {
        let Some(key) = group_wakes::push_key(session.net.endpoint()) else {
            return;
        };
        let latest = deadline
            .checked_sub(REGISTERING)
            .unwrap_or(deadline)
            .min(Instant::now() + REGISTER);
        let plan = |within, renew| {
            let archived = group_wakes::archived(&session.records, &self.shared().views);
            group_wakes::plan(&session.actor, archived, key, within, renew)
        };
        while let Some(wait) = plan(latest.saturating_duration_since(Instant::now()), renew).await {
            renew = Renew::No;
            let due = Instant::now() + wait;
            if due > latest {
                return; // the service asked to wait
            }
            // At a random moment, unless someone is waiting to read a message.
            while !limits(due).is_reached() && !hurry() {
                tokio::time::sleep(TICK).await;
            }
            let last = hurry() || Instant::now() >= latest;
            if last {
                let _ = plan(Duration::ZERO, Renew::No).await;
            }
            let limit = limits(deadline.min(Instant::now() + REGISTERING));
            if limit.is_reached() {
                return;
            }
            group_wakes::register(&session.actor, &limit).await;
            if last {
                return;
            }
        }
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
