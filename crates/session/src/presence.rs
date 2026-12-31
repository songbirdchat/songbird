//! Presence (PROTOCOL §10.5): the user's own, told to their contacts, and theirs,
//! shown.
//!
//! One [`Presencer`] (`songbird_content::presence`) holds the sender's rules: who may see what,
//! debouncing, targeted refreshes, and **invisible sends nothing at all**. It hears the
//! user's choice ([`Core::set_presence`]), the privacy settings (online and last seen
//! audiences), and the app coming to the front or going away ([`Core::set_app_focused`]).
//!
//! What it decides to send goes in bounded sealed batches to allowed contacts' devices
//! (`PUT /v1/ephemeral/sealed`): no device signature, each payload sealed by app-core
//! (`Messenger::seal_for`, sealed sender), the XOR of the recipients' access keys in
//! `Unidentified-Access-Key`. Only contacts who shared their profile key are addressed
//! (`Messenger::presence_peers`). The router knows which sockets it holds. Only contacts
//! can read the status a client chooses to share.

use crate::chats::ChatKind;
use crate::views::Views;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use songbird_content::presence::{Audience, Choice, Outgoing, Presencer, State};
use songbird_proto::ephemeral::SealedBatch;
use songbird_types::DeviceId;
use tokio::runtime::Handle;

use crate::actor::{Actor, WeakActor};
use crate::core::{Core, CoreError};
use crate::http::Request;
use crate::kv;
use crate::net::{CoreNet, api_deadline};
use crate::observable::Observable;
use crate::settings::{self, Settings};

/// Where this device keeps the user's choice.
const KEY: &str = "app.presence";

/// What the user chose for themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PresenceChoice {
    /// Online while the app is in front.
    #[default]
    Online,
    /// Away.
    Away,
    /// Busy.
    Busy,
    /// Invisible: nothing is ever sent, not even "offline".
    Invisible,
}

impl From<PresenceChoice> for Choice {
    fn from(c: PresenceChoice) -> Self {
        match c {
            PresenceChoice::Online => Self::Online,
            PresenceChoice::Away => Self::Away,
            PresenceChoice::Busy => Self::Busy,
            PresenceChoice::Invisible => Self::Invisible,
        }
    }
}

/// What a contact's presence shows, from what their app last said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// Their app is in front.
    Online,
    /// They set away.
    Away,
    /// They set busy.
    Busy,
    /// Offline since this minute (ms).
    LastSeen(u64),
    /// Offline, and they don't share when (or this account shares its own with nobody).
    Recently,
}

/// A contact presence may reach: their account, devices and access key.
#[derive(Debug, Clone)]
struct Peer {
    account: [u8; 16],
    devices: Vec<[u8; 16]>,
    access_key: [u8; 16],
}

/// What sending needs, while a session is open.
#[derive(Clone)]
struct Ctx {
    actor: WeakActor,
    net: CoreNet,
    handle: Handle,
}

type Id = [u8; 16];
const STALE: Duration = Duration::from_secs(180);
const VISIBLE_LIMIT: usize = 24;

#[derive(Clone, Copy, Debug)]
struct Observation {
    seen: Seen,
    sent: u64,
    arrived: Instant,
}

/// A signed-in desktop must not disappear when a phone goes to sleep.
/// Compare timestamps only within the same device, never across clocks.
#[derive(Default)]
struct Observations(HashMap<Id, HashMap<Id, Observation>>);

impl Observations {
    fn record(&mut self, account: Id, device: Id, next: Observation) -> Option<Seen> {
        let devices = self.0.entry(account).or_default();
        if devices.get(&device).is_some_and(|old| {
            old.sent >= next.sent && next.arrived.saturating_duration_since(old.arrived) < STALE
        }) {
            return None;
        }
        devices.insert(device, next);
        Some(Self::aggregate(devices, next.arrived))
    }
    fn aggregate(devices: &HashMap<Id, Observation>, now: Instant) -> Seen {
        let mut last = None;
        let mut active = None;
        for value in devices.values() {
            match value.seen {
                Seen::LastSeen(t) => last = Some(last.map_or(t, |prev: u64| prev.max(t))),
                Seen::Recently => {}
                s if now.saturating_duration_since(value.arrived) < STALE => {
                    let priority = |state| match state {
                        Seen::Busy => 3,
                        Seen::Online => 2,
                        Seen::Away => 1,
                        _ => 0,
                    };
                    if active.is_none_or(|a| priority(s) > priority(a)) {
                        active = Some(s);
                    }
                }
                _ => {}
            }
        }
        active
            .or_else(|| last.map(Seen::LastSeen))
            .unwrap_or(Seen::Recently)
    }
    fn mask_last_seen(&mut self) {
        for devices in self.0.values_mut() {
            for value in devices.values_mut() {
                value.seen = reciprocal(value.seen, Audience::Nobody);
            }
        }
    }
}

struct Lane {
    observations: Observations,
    visible: VecDeque<Id>,
    mounted: VecDeque<Id>,
    rules: Presencer,
    audiences: (Audience, Audience),
    peers: Vec<Peer>,
    ctx: Option<Ctx>,
    /// A poll is already waiting on a timer.
    waiting: bool,
}

/// The user's presence and their contacts', for the session's life.
pub(crate) struct Presence {
    choice: Observable<PresenceChoice>,
    seen: Observable<HashMap<[u8; 16], Seen>>,
    lane: Mutex<Lane>,
}

impl std::fmt::Debug for Presence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Presence")
            .field("choice", &self.choice.get())
            .finish_non_exhaustive()
    }
}

/// Only contacts hold the access keys: "everyone" reaches contacts.
fn audience(a: settings::Audience) -> Audience {
    match a {
        settings::Audience::Nobody => Audience::Nobody,
        settings::Audience::Everyone | settings::Audience::Contacts => Audience::Contacts,
    }
}

/// (online, last seen) from the privacy settings; "same as last seen" makes online follow it.
fn audiences(s: &Settings) -> (Audience, Audience) {
    let last = audience(s.last_seen);
    let online = if s.online_same_as_last_seen {
        last
    } else {
        audience(s.online)
    };
    (online, last)
}

/// WhatsApp's reciprocity: who shares their last seen with nobody sees nobody's.
fn reciprocal(seen: Seen, own_last_seen: Audience) -> Seen {
    match seen {
        Seen::LastSeen(_) if own_last_seen == Audience::Nobody => Seen::Recently,
        s => s,
    }
}

fn shown(p: &songbird_content::presence::Presence) -> Seen {
    match songbird_content::presence::shown(p) {
        Some(State::Online) => Seen::Online,
        Some(State::Away) => Seen::Away,
        Some(State::Busy) => Seen::Busy,
        _ if p.last_seen_ms > 0 => Seen::LastSeen(p.last_seen_ms),
        _ => Seen::Recently,
    }
}

/// Split on both wire limits. Each chunk combines the access keys of
/// exactly the accounts included, once per account even across a split.
fn batches(
    out: &Outgoing,
    peers: &[Peer],
    mut sealed: HashMap<(Id, Id), Vec<u8>>,
) -> Vec<(SealedBatch, Id)> {
    use songbird_proto::ephemeral::{MAX_BODY, MAX_DEVICES, MAX_PAYLOAD};
    let mut result = Vec::new();
    let mut events = Vec::new();
    let mut keys = Vec::new();
    let mut size = 3;
    for peer in peers.iter().filter(|p| out.to.contains(&p.account)) {
        let mut included = false;
        for d in &peer.devices {
            let Some(payload) = sealed.remove(&(peer.account, *d)) else {
                continue;
            };
            if payload.is_empty() || payload.len() > MAX_PAYLOAD {
                continue;
            }
            let len = 18 + payload.len();
            if events.len() >= MAX_DEVICES || size + len > MAX_BODY {
                result.push((
                    SealedBatch {
                        events: std::mem::take(&mut events),
                    },
                    songbird_keys::sealed::combine(keys.iter()),
                ));
                keys.clear();
                included = false;
                size = 3;
            }
            if !included {
                keys.push(peer.access_key);
                included = true;
            }
            events.push((DeviceId::from_bytes(*d), payload));
            size += len;
        }
    }
    if !events.is_empty() {
        result.push((
            SealedBatch { events },
            songbird_keys::sealed::combine(keys.iter()),
        ));
    }
    result
}

impl Presence {
    pub(crate) fn new() -> Self {
        let s = Settings::default();
        let a = audiences(&s);
        Self {
            choice: Observable::new(PresenceChoice::default()),
            seen: Observable::new(HashMap::new()),
            lane: Mutex::new(Lane {
                observations: Observations::default(),
                visible: VecDeque::default(),
                mounted: VecDeque::default(),
                rules: Presencer::new(Choice::Online, a.0, a.1, BTreeSet::new()),
                audiences: a,
                peers: Vec::new(),
                ctx: None,
                waiting: false,
            }),
        }
    }

    fn lane(&self) -> std::sync::MutexGuard<'_, Lane> {
        self.lane.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A session opened: the choice this device kept, the settings, the contacts; then it
    /// follows the settings for the session's life.
    pub(crate) async fn start(
        self: &Arc<Self>,
        actor: &Actor,
        net: &CoreNet,
        settings: &Observable<Settings>,
        focused: bool,
    ) {
        let choice: PresenceChoice = actor
            .with(|m| kv::get_or_default(&m.store, KEY))
            .await
            .unwrap_or_default();
        self.choice.set(choice);
        self.seen.set(HashMap::new());
        let a = audiences(&settings.get());
        {
            let mut lane = self.lane();
            lane.visible.clear();
            lane.mounted.clear();
            lane.observations.0.clear();
            lane.rules = Presencer::new(choice.into(), a.0, a.1, BTreeSet::new());
            lane.audiences = a;
            lane.peers.clear();
            lane.waiting = false;
            lane.ctx = Some(Ctx {
                actor: actor.downgrade(),
                net: net.clone(),
                handle: Handle::current(),
            });
            if focused {
                lane.rules.foreground(crate::wire::now_ms());
            }
        }
        // The privacy settings, followed while the session lives.
        let mut changes = settings.changes();
        let me = Arc::clone(self);
        let alive = actor.downgrade();
        tokio::spawn(async move {
            while let Some(s) = changes.next().await {
                if alive.upgrade().is_none() {
                    return;
                }
                me.set_audiences(audiences(&s));
            }
        });
        self.refresh().await;
    }

    /// The session closed: nothing more goes out.
    pub(crate) fn stop(&self) {
        let mut lane = self.lane();
        lane.ctx = None;
        lane.observations.0.clear();
        lane.visible.clear();
        lane.mounted.clear();
        lane.peers.clear();
        self.seen.set(HashMap::new());
    }

    fn set_audiences(self: &Arc<Self>, a: (Audience, Audience)) {
        {
            let mut lane = self.lane();
            // The same audiences again (another setting changed) change nothing.
            if lane.audiences == a {
                return;
            }
            lane.audiences = a;
            if a.1 == Audience::Nobody {
                lane.observations.mask_last_seen();
            }
            lane.rules.set_audiences(a.0, a.1, crate::wire::now_ms());
        }
        if a.1 == Audience::Nobody {
            self.seen.update(|seen| {
                let mut changed = false;
                for s in seen.values_mut() {
                    let r = reciprocal(*s, Audience::Nobody);
                    changed |= r != *s;
                    *s = r;
                }
                changed
            });
        }
        self.pump();
    }

    /// Reads the reachable contacts from app-core again (at start, on each connection, when a
    /// chat with a new contact begins) and tells the rules who they are.
    pub(crate) async fn refresh(self: &Arc<Self>) {
        let Some(actor) = self.lane().ctx.as_ref().and_then(|c| c.actor.upgrade()) else {
            return;
        };
        let Ok(Ok(got)) = actor
            .run(|m| Box::pin(async move { m.presence_peers().await }))
            .await
        else {
            return;
        };
        {
            let mut lane = self.lane();
            lane.peers = got
                .into_iter()
                .map(|(account, devices, access_key)| Peer {
                    account,
                    devices,
                    access_key,
                })
                .collect();
            let Lane {
                peers,
                observations,
                ..
            } = &mut *lane;
            observations.0.retain(|a, devices| {
                let Some(peer) = peers.iter().find(|p| p.account == *a) else {
                    return false;
                };
                devices.retain(|d, _| peer.devices.contains(d));
                !devices.is_empty()
            });
            self.publish(observations, Instant::now());
            let to = lane.peers.iter().map(|p| p.account).collect();
            lane.rules.set_contacts(to);
        }
        self.pump();
    }

    /// The app came to the front (`true`) or went away.
    pub(crate) fn set_focused(self: &Arc<Self>, focused: bool) {
        {
            let mut lane = self.lane();
            let now = crate::wire::now_ms();
            if focused {
                lane.rules.foreground(now);
            } else {
                lane.rules.background(now);
            }
        }
        self.pump();
    }

    /// Connected again: once in front, the app says so and asks its contacts for theirs.
    pub(crate) fn connected(self: &Arc<Self>, focused: bool) {
        let me = Arc::clone(self);
        tokio::spawn(async move {
            me.refresh().await;
            if focused {
                me.set_focused(true);
            }
        });
    }

    fn publish(&self, observations: &Observations, now: Instant) {
        self.seen.update(|map| {
            let len = map.len();
            map.retain(|a, _| observations.0.contains_key(a));
            let mut changed = len != map.len();
            for (account, devices) in &observations.0 {
                let s = Observations::aggregate(devices, now);
                changed |= map.insert(*account, s) != Some(s);
            }
            changed
        });
    }

    /// Piggyback on the session's minute tick. Opening a chat or scrolling
    /// never directly emits a request identifying the conversation.
    pub(crate) fn tick(self: &Arc<Self>, views: &Views) {
        let open = views.conversation.project(|c| c.chat);
        let recent = views.chats.project(|chats| {
            chats
                .iter()
                .filter(|c| {
                    c.kind == ChatKind::Direct
                        && !c.blocked
                        && !c.request
                        && !c.locked
                        && !c.state.archived
                })
                .map(|c| c.id)
                .take(VISIBLE_LIMIT)
                .collect::<Vec<_>>()
        });
        let out = {
            let mut lane = self.lane();
            if lane.ctx.is_none() {
                return;
            }
            self.publish(&lane.observations, Instant::now());
            let mut active = Vec::new();
            let Lane {
                visible, mounted, ..
            } = &mut *lane;
            for a in open
                .into_iter()
                .chain(mounted.iter().copied())
                .chain(visible.drain(..))
                .chain(recent)
            {
                if !active.contains(&a) {
                    active.push(a);
                }
            }
            lane.rules.refresh(crate::wire::now_ms(), active)
        };
        if let Some(out) = out {
            self.send(out);
        }
    }

    /// A contact's presence arrived: shown on them, and answered once if they asked.
    pub(crate) fn received(
        self: &Arc<Self>,
        account: Id,
        device: Id,
        sent_at_ms: u64,
        p: &songbird_content::presence::Presence,
    ) {
        let reply = {
            let mut lane = self.lane();
            if !lane
                .peers
                .iter()
                .any(|x| x.account == account && x.devices.contains(&device))
                || songbird_content::presence::shown(p).is_none()
            {
                return;
            }
            let observation = Observation {
                seen: reciprocal(shown(p), lane.audiences.1),
                sent: sent_at_ms,
                arrived: Instant::now(),
            };
            let Some(seen) = lane.observations.record(account, device, observation) else {
                return;
            };
            self.seen.update(|m| m.insert(account, seen) != Some(seen));
            lane.rules.received(account, p, crate::wire::now_ms())
        };
        if let Some(out) = reply {
            self.send(out);
        }
    }

    /// Sends what is due, and comes back when the debounce allows the next.
    fn pump(self: &Arc<Self>) {
        let now = crate::wire::now_ms();
        let (out, wait) = {
            let mut lane = self.lane();
            if lane.ctx.is_none() {
                return;
            }
            let out = lane.rules.poll(now);
            let wait = match lane.rules.next_poll() {
                Some(at) if !lane.waiting => {
                    lane.waiting = true;
                    lane.ctx.as_ref().map(|c| (c.handle.clone(), at))
                }
                _ => None,
            };
            (out, wait)
        };
        if let Some(out) = out {
            self.send(out);
        }
        if let Some((handle, at)) = wait {
            let me = Arc::clone(self);
            handle.spawn(async move {
                tokio::time::sleep(Duration::from_millis(at.saturating_sub(now).max(1))).await;
                me.lane().waiting = false;
                me.pump();
            });
        }
    }

    /// `PUT /v1/ephemeral/sealed` with the batch for `out`: each addressed device's payload
    /// sealed by app-core first. Best effort, like every ephemeral event: nothing to retry.
    fn send(self: &Arc<Self>, out: Outgoing) {
        let (ctx, peers) = {
            let lane = self.lane();
            let Some(ctx) = lane.ctx.clone() else { return };
            let peers: Vec<Peer> = lane
                .peers
                .iter()
                .filter(|p| out.to.contains(&p.account))
                .cloned()
                .collect();
            (ctx, peers)
        };
        if peers.is_empty() {
            return;
        }
        let Some(actor) = ctx.actor.upgrade() else {
            return;
        };
        let me = Arc::downgrade(self);
        ctx.handle.clone().spawn(async move {
            let Ok(content) =
                songbird_app_core::messenger::Messenger::<CoreNet>::presence_content(&out.presence)
            else {
                return;
            };
            let targets = peers.clone();
            let sealed = actor
                .run(move |m| {
                    Box::pin(async move {
                        let mut sealed = HashMap::new();
                        for p in &targets {
                            for d in &p.devices {
                                if let Ok(b) = m.seal_for(&p.account, d, &content).await {
                                    sealed.insert((p.account, *d), b);
                                }
                            }
                        }
                        sealed
                    })
                })
                .await
                .unwrap_or_default();
            for (batch, key) in batches(&out, &peers, sealed) {
                if !me.upgrade().is_some_and(|this| {
                    let lane = this.lane();
                    lane.ctx.is_some() && lane.rules.still_allowed(&out)
                }) {
                    return;
                }
                let Ok(body) = batch.encode() else { continue };
                let api = ctx.net.api();
                let deadline = api_deadline(body.len());
                let request = Request::new("PUT", api.url("/v1/ephemeral/sealed"))
                    .header("unidentified-access-key", crate::wire::hex(&key))
                    .header("content-type", "application/octet-stream")
                    .body(body)
                    // On a connection of its own: a kept one, or a resumed TLS session, would tie
                    // the batch to this device's signed requests.
                    .unlinked();
                match api.send(request, deadline).await {
                    Ok(r) if r.status >= 400 => log::debug!("presence answered {}", r.status),
                    Ok(_) => {}
                    Err(e) => log::debug!("presence: {e}"),
                }
            }
        });
    }
}

impl Core {
    /// Native lists report when a direct chat enters or leaves the viewport.
    /// This hint never changes permissions or causes an immediate send.
    pub fn set_contact_visible(&self, account: [u8; 16], visible: bool) {
        let mut lane = self.shared().views.presence.lane();
        lane.mounted.retain(|a| a != &account);
        if visible {
            lane.mounted.push_front(account);
            lane.mounted.truncate(VISIBLE_LIMIT);
        }
    }

    /// Record a rendered direct chat for the next private, batched refresh.
    /// No network I/O on scroll. Contact permission is checked again at send.
    pub fn note_visible_contact(&self, account: [u8; 16]) {
        let mut lane = self.shared().views.presence.lane();
        lane.visible.retain(|a| a != &account);
        lane.visible.push_front(account);
        lane.visible.truncate(VISIBLE_LIMIT);
    }

    /// What the user chose for themselves, now and from now on.
    #[must_use]
    pub fn presence(&self) -> &Observable<PresenceChoice> {
        &self.shared().views.presence.choice
    }

    /// The contacts' presence as their apps last said, now and from now on (only contacts
    /// presence may reach; last seen hidden while this account shares its own with nobody).
    #[must_use]
    pub fn contact_presence(&self) -> &Observable<HashMap<[u8; 16], Seen>> {
        &self.shared().views.presence.seen
    }

    /// Sets online, away, busy or invisible, kept on this device and told to the contacts the
    /// privacy settings allow (invisible tells nobody anything).
    ///
    /// # Errors
    /// [`CoreError::NotReady`] with no session; the store's.
    pub async fn set_presence(&self, choice: PresenceChoice) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| kv::put(&m.store, KEY, &choice))
            .await
            .map_err(CoreError::Stopped)?
            .map_err(CoreError::Messenger)?;
        let p = &self.shared().views.presence;
        p.choice.set(choice);
        p.lane()
            .rules
            .set_choice(choice.into(), crate::wire::now_ms());
        p.pump();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANA: [u8; 16] = [1; 16];

    #[test]
    fn aggregate_devices_ignore_reorders_and_age_out_crashes() {
        let t = Instant::now();
        let state = |seen, sent| Observation {
            seen,
            sent,
            arrived: t,
        };
        let mut observations = Observations::default();
        let (phone, desktop) = ([3; 16], [4; 16]);
        assert_eq!(
            observations.record(ANA, phone, state(Seen::Online, 5)),
            Some(Seen::Online)
        );
        assert_eq!(
            observations.record(ANA, desktop, state(Seen::Busy, 1)),
            Some(Seen::Busy)
        );
        assert_eq!(
            observations.record(ANA, phone, state(Seen::LastSeen(60_000), 6)),
            Some(Seen::Busy)
        );
        assert_eq!(
            observations.record(ANA, phone, state(Seen::Online, 4)),
            None
        );
        let devices = observations.0.get(&ANA).expect("known");
        assert_eq!(
            Observations::aggregate(devices, t + STALE),
            Seen::LastSeen(60_000)
        );
        observations.mask_last_seen();
        assert_eq!(
            Observations::aggregate(observations.0.get(&ANA).expect("known"), t + STALE),
            Seen::Recently
        );
        assert_eq!(
            observations.record(
                ANA,
                phone,
                Observation {
                    seen: Seen::Away,
                    sent: 2,
                    arrived: t + STALE
                }
            ),
            Some(Seen::Away)
        );
    }

    #[test]
    fn split_batches_recompute_access_keys_and_respect_both_limits() {
        let out = Outgoing {
            presence: songbird_content::presence::Presence::default(),
            to: BTreeSet::from([ANA]),
        };
        let devices: Vec<_> = (0..1030u128).map(u128::to_be_bytes).collect();
        let peer = Peer {
            account: ANA,
            devices: devices.clone(),
            access_key: [9; 16],
        };
        for size in [1, 4096] {
            let sealed = devices.iter().map(|d| ((ANA, *d), vec![1; size])).collect();
            let all = batches(&out, std::slice::from_ref(&peer), sealed);
            assert!(all.len() > 1);
            assert_eq!(
                all.iter().map(|(b, _)| b.events.len()).sum::<usize>(),
                devices.len()
            );
            assert!(
                all.iter()
                    .all(|(b, key)| b.encode().is_ok() && *key == peer.access_key)
            );
        }
    }

    #[test]
    fn last_seen_follows_reciprocity() {
        let p = songbird_content::presence::Presence {
            state: i32::from(State::Offline),
            last_seen_ms: 120_000,
            wants_reply: false,
        };
        assert_eq!(shown(&p), Seen::LastSeen(120_000));
        assert_eq!(reciprocal(shown(&p), Audience::Nobody), Seen::Recently);
        assert_eq!(
            reciprocal(shown(&p), Audience::Contacts),
            Seen::LastSeen(120_000)
        );
        let hidden = songbird_content::presence::Presence {
            last_seen_ms: 0,
            ..p
        };
        assert_eq!(shown(&hidden), Seen::Recently);
    }

    #[test]
    fn everyone_reaches_only_contacts_and_online_can_follow_last_seen() {
        let mut s = Settings {
            last_seen: settings::Audience::Nobody,
            online: settings::Audience::Everyone,
            ..Settings::default()
        };
        assert_eq!(audiences(&s), (Audience::Contacts, Audience::Nobody));
        s.online_same_as_last_seen = true;
        assert_eq!(audiences(&s), (Audience::Nobody, Audience::Nobody));
    }

    #[test]
    fn a_batch_addresses_only_sealed_devices_and_combines_their_keys() {
        let out = Outgoing {
            presence: songbird_content::presence::Presence {
                state: 1,
                last_seen_ms: 0,
                wants_reply: false,
            },
            to: BTreeSet::from([ANA, [2; 16]]),
        };
        let peers = [
            Peer {
                account: ANA,
                devices: vec![[10; 16], [11; 16]],
                access_key: [0xAA; 16],
            },
            Peer {
                account: [2; 16],
                devices: vec![[20; 16]],
                access_key: [0x0F; 16],
            },
            Peer {
                account: [3; 16],
                devices: vec![[30; 16]],
                access_key: [0xFF; 16],
            },
        ];
        let sealed: HashMap<_, _> = [
            ((ANA, [10; 16]), vec![7; 8]),
            ((ANA, [11; 16]), vec![7; 8]),
            (([2; 16], [20; 16]), vec![7; 8]),
            (([3; 16], [30; 16]), vec![7; 8]),
        ]
        .into();
        let (b, key) = batches(&out, &peers, sealed).pop().expect("a batch");
        assert_eq!(b.events.len(), 3);
        assert_eq!(key, [0xAA ^ 0x0F; 16]);
        assert!(b.encode().is_ok());
        assert!(batches(&out, &peers, HashMap::new()).is_empty());
    }
}
