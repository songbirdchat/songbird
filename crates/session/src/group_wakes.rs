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
//! - A muted group keeps its address: its calls still ring, and the server can't tell who muted
//!   it. The phone is woken, decides that there is nothing to show, and stays quiet. Only a group
//!   that is archived for good leaves none.
//! - A device that gets no pushes (a computer, or notifications are off) does none of this. A
//!   computer in the background looks at its groups instead ([`look_away`]).
//! - An app that is put away is closed a moment later (`park` on iOS), and its phone then depends
//!   on what it left. So on the way out it reads the groups once more and registers at once.
//! - After a read that brought nothing new, the wake-up may have been the service's last one
//!   before it dropped the address. Registrations older than a day are confirmed again then.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use songbird_app_core::mls::private::KeysWaiting;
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

/// The groups whose messages don't notify now: muted, or archived and kept so. The others are
/// read first.
pub(crate) fn quiet(records: &Records, views: &Views) -> HashSet<[u8; 16]> {
    let now = chats::now_ms();
    let muted = chats::states(records)
        .into_iter()
        .filter(|(_, s)| s.muted_at(now))
        .map(|(chat, _)| chat);
    muted.chain(archived(records, views)).collect()
}

/// The groups this device leaves no address with: archived, and kept so. A muted group isn't
/// one of them, because its calls ring.
pub(crate) fn archived(records: &Records, views: &Views) -> HashSet<[u8; 16]> {
    if !views.settings.get().keep_archived {
        return HashSet::new();
    }
    chats::states(records)
        .into_iter()
        .filter(|(_, s)| s.archived)
        .map(|(chat, _)| chat)
        .collect()
}

/// Reads every private group (after a connect, or a push while connected), then has the
/// registrations looked at.
pub(crate) async fn read(actor: &Actor, views: &Views) {
    let news = groups::sync_woken(actor, &[], &groups::Limit::none(), || false).await;
    if news {
        views.touch();
    }
    views.wakes.were_read(views.focus.get(), news);
}

/// Plans what is left to register; answers how long until the first is due.
pub(crate) async fn plan(
    actor: &Actor,
    silent: HashSet<[u8; 16]>,
    key: [u8; 32],
    within: Duration,
    renew: Renew,
) -> Option<Duration> {
    let now = wire::now_ms();
    let planned = actor
        .with(move |m| m.plan_group_wakes(&key, |g| silent.contains(g), now, within, renew))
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

/// When a change is looked for after its keys came, each time since the look before. The keys
/// come first, and the change usually a second or two later; one that was given up never comes.
const LOOKS: [Duration; 6] = [
    Duration::ZERO,
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_mins(1),
    Duration::from_mins(5),
];

/// The changes that were looked for: how often, and when next.
#[derive(Debug, Default)]
pub(crate) struct Looked(HashMap<Vec<u8>, (usize, Instant)>);

impl Looked {
    /// Whether to look for `change` now.
    fn due(&mut self, change: &[u8], now: Instant) -> bool {
        let (looks, next) = self.0.entry(change.to_vec()).or_insert((0, now));
        if *looks >= LOOKS.len() || now < *next {
            return false;
        }
        *looks += 1;
        *next = now + LOOKS.get(*looks).copied().unwrap_or_default();
        true
    }

    /// Forgets the changes that aren't awaited any more.
    fn keep(&mut self, waiting: &[KeysWaiting]) {
        self.0
            .retain(|change, _| waiting.iter().any(|w| &w.change == change));
    }

    /// How long until there is one to look for again.
    fn next(&self, now: Instant) -> Option<Duration> {
        self.0
            .values()
            .filter(|(looks, _)| *looks < LOOKS.len())
            .map(|(_, next)| next.saturating_duration_since(now))
            .min()
    }
}

/// Reads the groups whose changes this device got the keys for, and has not read yet. It can
/// only follow a change, and register again, with both.
pub(crate) async fn follow_keys(actor: &Actor, looked: &mut Looked, limit: &groups::Limit) -> bool {
    let Ok(Ok(waiting)) = actor.with(|m| m.private_keys_waiting()).await else {
        return false;
    };
    looked.keep(&waiting);
    let mut news = false;
    for w in waiting {
        if looked.due(&w.change, Instant::now()) {
            news |= groups::catch_up(actor, w.group, limit).await;
        }
    }
    news
}

/// For a phone that was woken by keys or an invitation, and is closed again soon: waits, within
/// `limit`, for the change that comes right after them.
pub(crate) async fn follow_changes(actor: &Actor, limit: &groups::Limit) -> bool {
    let (mut news, mut wait) = (false, Duration::from_millis(500));
    let mut looked = Looked::default();
    loop {
        news |= follow_keys(actor, &mut looked, limit).await;
        if limit.is_reached() || !matches!(actor.with(|m| m.change_expected()).await, Ok(Ok(true)))
        {
            return news;
        }
        tokio::select! {
            () = limit.clone().reached() => return news,
            () = tokio::time::sleep(wait) => {}
        }
        wait = (wait * 2).min(Duration::from_secs(2));
        looked = Looked::default();
        let joined = actor
            .run(|m| Box::pin(async move { m.retry_private_invitations().await }))
            .await;
        news |= matches!(joined, Ok(Ok(joined)) if !joined.is_empty());
    }
}

/// The app is being put away: what is still to register goes now, because there may be no later.
/// Then a last look at the groups, for a change of members that wasn't read yet: the push for it
/// came while the app was in front.
///
/// What this phone still has to say, receipts above all, goes after that: it goes at the next
/// wake-up too, but without its address there is none.
async fn leave(actor: &Actor, records: &Records, views: &Views, key: [u8; 32]) {
    let limit = groups::Limit::reads_only();
    let mut news = true;
    while std::mem::take(&mut news) {
        let _ = plan(
            actor,
            archived(records, views),
            key,
            Duration::ZERO,
            Renew::No,
        )
        .await;
        register(actor, &limit).await;
        news = groups::sync(actor, &limit).await;
        if news {
            views.touch();
        }
    }
    if groups::sync(actor, &groups::Limit::none()).await {
        views.touch();
    }
}

/// Keeps the registrations current while the app's core runs.
pub(crate) fn follow(shared: &Arc<Shared>, actor: &Actor, records: &Arc<Records>, key: [u8; 32]) {
    let (weak_actor, weak_records) = (actor.downgrade(), Arc::downgrade(records));
    let (views, link) = (Arc::clone(&shared.views), Arc::clone(&shared.link));
    shared.handle.spawn(async move {
        let (mut due, mut looked) = (None::<Duration>, Looked::default());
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
            if follow_keys(&actor, &mut looked, &groups::Limit::none()).await {
                views.touch();
            }
            if views.wakes.leaving.swap(false, Ordering::Relaxed) {
                leave(&actor, &records, &views, key).await;
            }
            register(&actor, &groups::Limit::none()).await;
            let within = if views.focus.get() { IN_FRONT } else { AWAY };
            let renew = views.wakes.take_renew();
            due = plan(&actor, archived(&records, &views), key, within, renew).await;
            if let Some(next) = looked.next(Instant::now()) {
                due = Some(due.map_or(next, |due| due.min(next)));
            }
        }
    });
}

/// Between two looks of a computer in the background at one group, at random.
const LOOK_AWAY: Range<u64> = 30_000..90_000;

/// When a computer in the background looks at each of its groups next.
#[derive(Debug, Default)]
struct Rounds(HashMap<[u8; 16], Instant>);

impl Rounds {
    /// Each of `groups` has its own moment, drawn again after every look, so that the looks of
    /// one computer don't come together.
    fn follow(&mut self, groups: &[[u8; 16]], now: Instant) {
        self.0.retain(|g, _| groups.contains(g));
        for g in groups {
            self.0.entry(*g).or_insert_with(|| now + draw(LOOK_AWAY));
        }
    }

    /// The group to look at now, if there is one.
    fn take(&mut self, now: Instant) -> Option<[u8; 16]> {
        let (g, _) = self
            .0
            .iter()
            .filter(|(_, at)| **at <= now)
            .min_by_key(|(_, at)| **at)?;
        let g = *g;
        self.0.insert(g, now + draw(LOOK_AWAY));
        Some(g)
    }

    /// How long until the next.
    fn wait(&self, now: Instant) -> Duration {
        let next = self.0.values().min();
        next.map_or(LONGEST_SLEEP, |at| at.saturating_duration_since(now))
    }
}

/// A moment in `ms`, at random.
fn draw(ms: Range<u64>) -> Duration {
    let some = u64::from_le_bytes(wire::random());
    let span = ms.end.saturating_sub(ms.start).max(1);
    Duration::from_millis(ms.start + some % span)
}

/// How long until a phone looks at its groups again although nothing woke it, at random: about
/// four times a day.
#[must_use]
pub fn next_look() -> Duration {
    draw(4 * 3_600_000..8 * 3_600_000)
}

/// A computer in the background: nothing wakes it, so it looks at each of its groups about once
/// a minute. It only reads; what it has to say to a group waits until the app is in front. In
/// front the app reads its groups anyway (`services.rs`).
pub(crate) fn look_away(shared: &Arc<Shared>, actor: &Actor) {
    let weak = actor.downgrade();
    let (views, link) = (Arc::clone(&shared.views), Arc::clone(&shared.link));
    shared.handle.spawn(async move {
        let mut rounds = Rounds::default();
        loop {
            // Looked at often enough to notice that the app left the front, or a new group.
            let wait = rounds.wait(Instant::now());
            tokio::time::sleep(wait.clamp(SHORTEST_SLEEP, Duration::from_secs(5))).await;
            let Some(actor) = weak.upgrade() else { return };
            if views.focus.get() || link.get() != Link::Connected {
                rounds = Rounds::default();
                continue;
            }
            rounds.follow(&groups::joined(&actor).await, Instant::now());
            if let Some(g) = rounds.take(Instant::now())
                && groups::catch_up(&actor, g, &groups::Limit::reads_only()).await
            {
                views.touch();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_looks_at_each_group_about_once_a_minute_and_not_at_all_together() {
        let start = Instant::now();
        let mut rounds = Rounds::default();
        let groups: Vec<[u8; 16]> = (0..8).map(|n| [n; 16]).collect();
        let mut seen = HashMap::<[u8; 16], Vec<u64>>::new();
        for s in 0..3600 {
            let now = start + Duration::from_secs(s);
            rounds.follow(&groups, now);
            while let Some(g) = rounds.take(now) {
                seen.entry(g).or_default().push(s);
            }
        }
        for looks in seen.values() {
            assert!((40..=120).contains(&looks.len()), "{} looks", looks.len());
            for pair in looks.windows(2) {
                let [a, b] = pair else { unreachable!() };
                assert!((30..=91).contains(&(b - a)), "{} s", b - a);
            }
        }
        assert_eq!(seen.len(), groups.len());
        let mut firsts: Vec<_> = seen.values().filter_map(|looks| looks.first()).collect();
        firsts.sort_unstable();
        firsts.dedup();
        assert!(firsts.len() > 1, "each group has its own moment");
        // A group left is not looked at again.
        rounds.follow(&[], start);
        assert_eq!(rounds.take(start + Duration::from_secs(9999)), None);
    }

    #[test]
    fn a_phone_looks_a_few_times_a_day() {
        for _ in 0..200 {
            let hours = next_look().as_secs() / 3600;
            assert!((4..8).contains(&hours), "{hours} h");
        }
    }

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
    fn a_change_is_looked_for_less_and_less_and_then_no_more() {
        let start = Instant::now();
        let mut looked = Looked::default();
        let mut at = Vec::new();
        for s in 0..2000 {
            let now = start + Duration::from_secs(s);
            if looked.due(b"change", now) {
                at.push(s);
                assert!(!looked.due(b"change", now), "once");
            }
        }
        assert_eq!(at, [0, 2, 7, 22, 82, 382]);
        assert_eq!(looked.next(start), None);
        // The next change starts over, and what was read is forgotten.
        assert!(looked.due(b"another", start));
        looked.keep(&[]);
        assert!(looked.0.is_empty());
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
