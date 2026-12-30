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
//!   The messenger does one thing at a time, so an answer that was lost would hold that up: as
//!   the app goes, no read or send waits longer than [`PATIENCE`], and what failed is tried again
//!   until [`LEAVING`] is over. [`Wakes::put_away`] tells the app when it may close.
//! - After a read that brought nothing new, the wake-up may have been the service's last one
//!   before it dropped the address. Registrations older than a day are confirmed again then.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use songbird_app_core::mls::private::wake::{Registered, Renew};
use tokio::sync::{Notify, watch};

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
/// The most an app that is put away takes to leave its addresses.
const LEAVING: Duration = Duration::from_secs(8);
/// How long it waits for one answer meanwhile. Whatever was asked may have arrived all the same,
/// as with any answer that is lost.
const PATIENCE: Duration = Duration::from_secs(3);
/// Before the first of the tries again on the way out; each next one waits twice as long.
const TRY_AGAIN: Duration = Duration::from_millis(250);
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
    /// The app is being put away, and hasn't left its addresses yet.
    leaving: watch::Sender<bool>,
    renew: Mutex<Renew>,
}

impl Default for Wakes {
    fn default() -> Self {
        Self {
            changed: Notify::new(),
            leaving: watch::Sender::new(false),
            renew: Mutex::new(Renew::No),
        }
    }
}

/// Whether the app is being put away, for what waits on the network meanwhile.
#[derive(Debug, Clone)]
pub(crate) struct Leaving(watch::Receiver<bool>);

impl Leaving {
    /// Ends when an answer that was asked for at `since` isn't worth waiting for any more.
    /// Never, while the app stays.
    pub(crate) async fn gives_up(mut self, since: tokio::time::Instant) {
        loop {
            if self.0.wait_for(|leaving| *leaving).await.is_err() {
                std::future::pending::<()>().await; // nobody can say so any more
            }
            tokio::select! {
                () = tokio::time::sleep_until(since + PATIENCE) => return,
                _ = self.0.wait_for(|leaving| !*leaving) => {} // it is back
            }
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
        self.leaving.send_replace(!in_front);
        self.changed();
    }

    /// Whether the app is being put away.
    pub(crate) fn leaving(&self) -> Leaving {
        Leaving(self.leaving.subscribe())
    }

    /// The app closes soon: leaves its addresses, once more if it did as it left the front (that
    /// may be a while ago), and waits until that is done as well as it can be. At most a little
    /// longer than [`LEAVING`].
    pub(crate) async fn put_away(&self) {
        let mut leaving = self.leaving.subscribe();
        self.moved(false);
        let done = leaving.wait_for(|leaving| !*leaving);
        let _ = tokio::time::timeout(LEAVING + SHORTEST_SLEEP, done).await;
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
/// the next plan is for the right one. Answers whether nothing is left that is to go again.
pub(crate) async fn register(actor: &Actor, limit: &groups::Limit) -> bool {
    let Ok(Ok(due)) = actor.with(|m| m.due_group_wakes(wire::now_ms())).await else {
        return false;
    };
    let (mut waiting, mut stale) = (0_u32, false);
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
                stale |= groups::catch_up(actor, g, limit).await;
            }
            Ok(Some(Registered::Later) | None) => waiting += 1,
            Err(_) => return false,
        }
    }
    if waiting > 0 {
        log::info!("group notifications: {waiting} registrations wait to go again");
    }
    waiting == 0 && !stale
}

/// For a phone that was woken by an invitation, and is closed again soon: waits, within `limit`,
/// for the change that comes right after it.
pub(crate) async fn follow_invitation(actor: &Actor, limit: &groups::Limit) -> bool {
    let (mut news, mut wait) = (false, Duration::from_millis(500));
    while !limit.is_reached() && matches!(actor.with(|m| m.invited_just_now()).await, Ok(Ok(true)))
    {
        tokio::select! {
            () = limit.clone().reached() => break,
            () = tokio::time::sleep(wait) => {}
        }
        wait = (wait * 2).min(Duration::from_secs(2));
        let joined = actor
            .run(|m| Box::pin(async move { m.retry_private_invitations().await }))
            .await;
        news |= matches!(joined, Ok(Ok(joined)) if !joined.is_empty());
    }
    news
}

/// The app is being put away: what is still to register goes now, because there may be no later.
/// Then a last look at the groups, for a change of members that wasn't read yet: the push for it
/// came while the app was in front. What got no answer is tried again while there is time.
///
/// What this phone still has to say, receipts above all, goes after that: it goes at the next
/// wake-up too, but without its address there is none.
async fn leave(actor: &Actor, records: &Records, views: &Views, key: [u8; 32]) {
    let limit = groups::Limit::until(tokio::time::Instant::now() + LEAVING).reading();
    let mut wait = TRY_AGAIN;
    // Until it is done, or time is up, or the app is back in front.
    while !limit.is_reached() && *views.wakes.leaving.borrow() {
        let archived = archived(records, views);
        let _ = plan(actor, archived, key, Duration::ZERO, Renew::No).await;
        let registered = register(actor, &limit).await;
        let (news, read) = groups::sync_once(actor, &limit).await;
        if news {
            views.touch();
            continue; // perhaps a change of members: register for that one
        }
        if registered && read {
            break;
        }
        tokio::time::sleep(wait).await;
        wait *= 2;
    }
    views.wakes.leaving.send_replace(false);
    if groups::sync(actor, &groups::Limit::none()).await {
        views.touch();
    }
}

/// Keeps the registrations current while the app's core runs.
pub(crate) fn follow(shared: &Arc<Shared>, actor: &Actor, records: &Arc<Records>, key: [u8; 32]) {
    let (weak_actor, weak_records) = (actor.downgrade(), Arc::downgrade(records));
    let (views, link) = (Arc::clone(&shared.views), Arc::clone(&shared.link));
    shared.handle.spawn(async move {
        let mut due = None::<Duration>;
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
            // A lost answer often comes with a lost connection. An app on its way out can't wait
            // for that one: what it leaves goes over connections of its own.
            let leaving = *views.wakes.leaving.borrow();
            let reachable = match link.get() {
                Link::Connected => true,
                Link::Connecting | Link::Retrying => leaving,
                Link::Off | Link::Refused(_) => false,
            };
            if !reachable {
                views.wakes.leaving.send_replace(false);
                due = None; // the next connect reads the groups and asks again
                continue;
            }
            if !matches!(actor.with(|m| m.has_push_address()).await, Ok(Ok(true))) {
                // A computer, or notifications are off: nothing to register, and no reason to
                // read the groups more often than the app does.
                views.wakes.leaving.send_replace(false);
                due = None;
                continue;
            }
            if leaving {
                leave(&actor, &records, &views, key).await;
            }
            register(&actor, &groups::Limit::none()).await;
            let within = if views.focus.get() { IN_FRONT } else { AWAY };
            let renew = views.wakes.take_renew();
            due = plan(&actor, archived(&records, &views), key, within, renew).await;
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

    #[tokio::test(start_paused = true)]
    async fn only_an_app_on_its_way_out_gives_up_on_an_answer() {
        let w = Wakes::default();
        let since = tokio::time::Instant::now();
        let mut answer = std::pin::pin!(w.leaving().gives_up(since));
        let mut waits = async |secs| {
            let time = Duration::from_secs(secs);
            tokio::time::timeout(time, &mut answer).await.is_err()
        };
        assert!(waits(10).await, "in front it is waited for");
        w.moved(false);
        assert!(!waits(1).await, "it had its time");
        // Asked for as it goes: it has a moment, and all its time again if the app comes back.
        let mut answer = std::pin::pin!(w.leaving().gives_up(tokio::time::Instant::now()));
        let mut waits = async |secs| {
            let time = Duration::from_secs(secs);
            tokio::time::timeout(time, &mut answer).await.is_err()
        };
        assert!(waits(2).await);
        w.moved(true);
        assert!(waits(10).await);
        w.moved(false);
        assert!(!waits(1).await);
    }

    #[tokio::test(start_paused = true)]
    async fn an_app_closes_when_its_addresses_are_left_or_its_time_is_up() {
        let w = Arc::new(Wakes::default());
        let left = Arc::clone(&w);
        tokio::spawn(async move {
            left.changed.notified().await;
            tokio::time::sleep(Duration::from_secs(4)).await;
            left.leaving.send_replace(false);
        });
        let start = tokio::time::Instant::now();
        w.put_away().await;
        assert_eq!(start.elapsed().as_secs(), 4);
        // Nobody leaves them now.
        let start = tokio::time::Instant::now();
        w.put_away().await;
        assert!((8..10).contains(&start.elapsed().as_secs()));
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
