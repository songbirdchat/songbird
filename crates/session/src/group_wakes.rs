//! Private groups while the app is closed: this device's push address, registered with each.
//!
//! The server doesn't know who is in a private group, so it can wake only the devices that left
//! an address for it. What is registered, when, and how it ends is app-core's
//! (`mls/private/wake.rs`). Here is what makes it happen:
//!
//! - The app's core plans again after anything that may matter: the groups were read, a chat was
//!   muted, archived or changed, the address changed, the app came to the front or left it.
//!   Planning is cheap, and changes nothing when nothing changed.
//! - A notification pass ([`crate::Core::pass`]) does it once, before it ends: this is what keeps
//!   a phone registered whose app stays closed.
//! - A device that gets no pushes (a computer, or notifications are off) does none of this.
//! - An app that is put away is closed a moment later (`park` on iOS), and its phone then depends
//!   on what it left. So on the way out it reads the groups once more and registers at once.
//! - After a read that brought nothing new, the wake-up may have been the service's last one
//!   before it dropped the address. Registrations older than a day are confirmed again then.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use songbird_app_core::mls::private::wake::{Registered, Renew};
use tokio::sync::Notify;

use crate::actor::Actor;
use crate::core::Shared;
use crate::delivery::Link;
use crate::endpoint::Endpoint;
use crate::records::Records;
use crate::views::Views;
use crate::{chats, groups, wire};

/// The random wait before a registration while the app is in front.
const IN_FRONT: Duration = Duration::from_secs(30);
/// And away: the app may be closed any moment.
const AWAY: Duration = Duration::from_secs(1);
/// Planned again at least this often, whatever the clock did.
const LONGEST_SLEEP: Duration = Duration::from_mins(15);
/// And at most this often.
const SHORTEST_SLEEP: Duration = Duration::from_secs(1);

/// The push service's public key of the Songbird deployment.
const SHIPPED_PUSH_KEY: &str = include_str!("../../../config/testflight/push-public.hex");

/// The key push addresses are sealed to on this endpoint, if this build knows it. It comes with
/// the app and never from the api: an api that could name the key could read the addresses.
pub(crate) fn push_key(endpoint: &Endpoint) -> Option<[u8; 32]> {
    if endpoint.api.trim_end_matches('/') == "https://api.songbird.chat" {
        wire::unhex_array(SHIPPED_PUSH_KEY.trim())
    } else {
        endpoint.push_key
    }
}

/// What asks for a new plan.
#[derive(Debug)]
pub(crate) struct Wakes {
    changed: Notify,
    leaving: AtomicBool,
    renew: Mutex<Renew>,
}

impl Default for Wakes {
    fn default() -> Self {
        Self {
            changed: Notify::new(),
            leaving: AtomicBool::new(false),
            renew: Mutex::new(Renew::No),
        }
    }
}

impl Wakes {
    /// Something changed that may matter to a registration.
    pub(crate) fn changed(&self) {
        self.changed.notify_one();
    }

    /// The app came to the front, or is being put away.
    pub(crate) fn moved(&self, in_front: bool) {
        self.leaving.store(!in_front, Ordering::Relaxed);
        self.changed();
    }

    /// The groups were read; `news`: there was something new.
    fn were_read(&self, in_front: bool, news: bool) {
        let renew = match (in_front, news) {
            (true, _) => Renew::Opened,
            (false, false) => Renew::Woken,
            (false, true) => Renew::No,
        };
        let mut asked = self.renew.lock().unwrap_or_else(PoisonError::into_inner);
        // A wake-up without news renews the most, so nothing replaces it.
        if renew == Renew::Woken || *asked == Renew::No {
            *asked = renew;
        }
        drop(asked);
        self.changed();
    }

    fn take_renew(&self) -> Renew {
        std::mem::replace(
            &mut *self.renew.lock().unwrap_or_else(PoisonError::into_inner),
            Renew::No,
        )
    }
}

/// The groups that may not notify now: muted, or archived and kept so.
pub(crate) fn quiet(records: &Records, views: &Views) -> HashSet<[u8; 16]> {
    let (now, keep_archived) = (chats::now_ms(), views.settings.get().keep_archived);
    chats::states(records)
        .into_iter()
        .filter(|(_, s)| s.muted_at(now) || (s.archived && keep_archived))
        .map(|(chat, _)| chat)
        .collect()
}

/// Reads every private group (after a connect, or a push while connected), then has the
/// registrations looked at.
pub(crate) async fn read(actor: &Actor, views: &Views) {
    let news = groups::sync(actor, &groups::Limit::none()).await;
    if news {
        views.touch();
    }
    views.wakes.were_read(views.focus.get(), news);
}

/// Plans what is left to register; answers how long until the first is due.
pub(crate) async fn plan(
    actor: &Actor,
    quiet: HashSet<[u8; 16]>,
    key: [u8; 32],
    within: Duration,
    renew: Renew,
) -> Option<Duration> {
    let now = wire::now_ms();
    let planned = actor
        .with(move |m| m.plan_group_wakes(&key, |g| quiet.contains(g), now, within, renew))
        .await
        .ok()?;
    match planned {
        Ok(due) => due.map(|due| Duration::from_millis(due.saturating_sub(now))),
        Err(e) => {
            log::warn!("group notifications weren't planned: {e}");
            None
        }
    }
}

/// Registers what is due. A group that turned out to be at another revision is read, so that
/// the next plan is for the right one.
pub(crate) async fn register(actor: &Actor, limit: &groups::Limit) {
    let Ok(Ok(due)) = actor.with(|m| m.due_group_wakes(wire::now_ms())).await else {
        return;
    };
    let mut waiting = 0_u32;
    for g in due {
        let l = limit.clone();
        let done = actor
            .run(move |m| {
                Box::pin(async move {
                    tokio::select! {
                        biased;
                        () = l.reached() => None,
                        r = m.register_group_wake(g, wire::now_ms()) => r.ok(),
                    }
                })
            })
            .await;
        match done {
            Ok(Some(Registered::Yes)) => {}
            Ok(Some(Registered::Stale)) => {
                groups::catch_up(actor, g, limit).await;
            }
            Ok(Some(Registered::Later) | None) => waiting += 1,
            Err(_) => return,
        }
    }
    if waiting > 0 {
        log::info!("group notifications: {waiting} registrations wait to go again");
    }
}

/// Reads the groups whose changes this device got the keys for, and didn't look at since. The
/// two come apart: a phone woken for a change may read it before its keys are there, and can
/// only follow it, and register again, with both. `seen` has those that were looked at.
pub(crate) async fn follow_keys(
    actor: &Actor,
    seen: &mut HashSet<Vec<u8>>,
    limit: &groups::Limit,
) -> bool {
    let Ok(Ok(waiting)) = actor.with(|m| m.private_keys_waiting()).await else {
        return false;
    };
    let mut news = false;
    for (g, change) in waiting {
        if seen.insert(change) {
            news |= groups::catch_up(actor, g, limit).await;
        }
    }
    news
}

/// The app is being put away: what is still to register goes now, because there may be no later.
/// Then a last look at the groups, for a change of members that wasn't read yet: the push for it
/// came while the app was in front.
async fn leave(actor: &Actor, records: &Records, views: &Views, key: [u8; 32]) {
    let limit = groups::Limit::none();
    let mut news = true;
    while std::mem::take(&mut news) {
        let _ = plan(actor, quiet(records, views), key, Duration::ZERO, Renew::No).await;
        register(actor, &limit).await;
        news = groups::sync(actor, &limit).await;
        if news {
            views.touch();
        }
    }
}

/// Keeps the registrations current while the app's core runs.
pub(crate) fn follow(shared: &Arc<Shared>, actor: &Actor, records: &Arc<Records>, key: [u8; 32]) {
    let (weak_actor, weak_records) = (actor.downgrade(), Arc::downgrade(records));
    let (views, link) = (Arc::clone(&shared.views), Arc::clone(&shared.link));
    shared.handle.spawn(async move {
        let (mut due, mut seen) = (None::<Duration>, HashSet::new());
        loop {
            // Asked for, or the first is due.
            let sleep = due
                .unwrap_or(LONGEST_SLEEP)
                .clamp(SHORTEST_SLEEP, LONGEST_SLEEP);
            let _ = tokio::time::timeout(sleep, views.wakes.changed.notified()).await;
            let (Some(actor), Some(records)) = (weak_actor.upgrade(), weak_records.upgrade())
            else {
                return;
            };
            if link.get() != Link::Connected {
                due = None; // the next connect reads the groups and asks again
                continue;
            }
            if !matches!(actor.with(|m| m.has_push_address()).await, Ok(Ok(true))) {
                // A computer, or notifications are off: nothing to register, and no reason to
                // read the groups more often than the app does.
                views.wakes.leaving.store(false, Ordering::Relaxed);
                due = None;
                continue;
            }
            if follow_keys(&actor, &mut seen, &groups::Limit::none()).await {
                views.touch();
            }
            if views.wakes.leaving.swap(false, Ordering::Relaxed) {
                leave(&actor, &records, &views, key).await;
            }
            register(&actor, &groups::Limit::none()).await;
            let within = if views.focus.get() { IN_FRONT } else { AWAY };
            let renew = views.wakes.take_renew();
            due = plan(&actor, quiet(&records, &views), key, within, renew).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_key_is_for_the_shipped_server_only() {
        let mut e = Endpoint::public("example.org");
        assert_eq!(push_key(&e), None);
        e.push_key = Some([7; 32]);
        assert_eq!(push_key(&e), Some([7; 32]));
        // On the deployment, what a configuration says doesn't count.
        let mut e = Endpoint::public("songbird.chat");
        e.push_key = Some([7; 32]);
        assert_ne!(push_key(&e), Some([7; 32]));
    }

    #[test]
    fn a_wake_up_without_news_renews_and_nothing_takes_that_back() {
        let w = Wakes::default();
        w.were_read(false, true);
        assert_eq!(w.take_renew(), Renew::No);
        w.were_read(true, false);
        assert_eq!(w.take_renew(), Renew::Opened);
        w.were_read(false, false);
        w.were_read(true, true);
        w.were_read(false, true);
        assert_eq!(w.take_renew(), Renew::Woken);
        assert_eq!(w.take_renew(), Renew::No);
    }
}
