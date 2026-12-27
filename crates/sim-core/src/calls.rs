//! Calls. The offer travels like a message and is thrown away after a minute; sound and pictures
//! go through a relay that forwards what it can't open. The policy is `crates/session/src/calls.rs`'s:
//! one call at a time, busy for a second one, a ring that ends by itself, a group's call that ends
//! when its members change, another of the person's own devices that carries a call on.
//!
//! Media is modelled as facts, not frames: who hears and sees whom, and since when not. How long
//! an offer may ring is the shared rule. Frame encryption is not here.

use std::collections::BTreeMap;

use songbird_chat_state::calls::{MAX_RING_MS, ring_left_ms};

use crate::engine::settings::{OFFER_LASTS_S, ROOM_LINGERS_MS, STALL_MS};
use crate::engine::{App, Ask, Body, Chat, Engine, Reply, Target, Task};
use crate::event::Kind;

/// A call.
#[derive(Debug, Clone)]
pub(crate) struct Call {
    pub(crate) alias: String,
    pub(crate) by: usize,
    pub(crate) chat: Chat,
    pub(crate) video: bool,
    pub(crate) sent: u64,
    ring_until: u64,
    /// A group's: its keys come from this epoch.
    pub(crate) epoch: u64,
}

/// What a device says about a call, end to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Signal {
    Offer,
    Answer,
    Decline,
    Busy,
    HangUp,
    /// To the person's other devices: the call goes on on this one, or no longer does.
    Here,
    Over,
}

/// A device in a room.
#[derive(Debug, Clone)]
pub(crate) struct Leg {
    /// Its media reaches the relay.
    pub(crate) up: bool,
    pub(crate) muted: bool,
    pub(crate) camera: bool,
    since: u64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Room {
    pub(crate) closed: bool,
    pub(crate) legs: BTreeMap<usize, Leg>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Asking for a room.
    Calling,
    /// Their devices ring.
    Ringing,
    /// It rings here.
    Incoming,
    Connecting,
    Connected,
}

/// What one device sees of another in the call.
#[derive(Debug, Clone)]
pub(crate) struct Sight {
    pub(crate) flowing: bool,
    /// Since when it is so: the last new picture, when it isn't flowing.
    pub(crate) since: u64,
}

/// The call a device is in, or that rings on it.
#[derive(Debug, Clone)]
pub(crate) struct Live {
    pub(crate) call: usize,
    pub(crate) phase: Phase,
    pub(crate) muted: bool,
    pub(crate) camera: bool,
    pub(crate) sees: BTreeMap<usize, Sight>,
    pub(crate) since: Option<u64>,
    /// Its own media doesn't reach the room now.
    pub(crate) lost: bool,
    /// The device it takes the call over from.
    from: Option<usize>,
}

impl Engine {
    pub(crate) fn call(&mut self, d: usize, chat: Chat, video: bool, alias: &str, cause: u64) {
        let call = self.calls.len();
        let epoch = match chat {
            Chat::Group(g) => self.devices[d].disk.groups.get(&g).map_or(0, |m| m.epoch),
            Chat::Direct(_) => 0,
        };
        self.calls.push(Call {
            alias: alias.into(),
            by: d,
            chat,
            video,
            sent: self.now,
            ring_until: self.now + MAX_RING_MS,
            epoch,
        });
        self.enter(d, call, Phase::Calling, None);
        let (label, name) = (alias.to_owned(), self.chat_alias(d, chat));
        let id = self.see_at(Kind::CallStarted, d, &[cause], |e| {
            e.item = Some(label);
            e.chat = Some(name);
            e.outcome = Some(if video { "video" } else { "voice" }.into());
        });
        self.server.rooms.insert(call, Room::default());
        self.ask(d, None, Ask::Room { call }, id);
    }

    fn enter(&mut self, d: usize, call: usize, phase: Phase, from: Option<usize>) {
        let camera = self.calls[call].video;
        self.devices[d].live = Some(Live {
            call,
            phase,
            muted: false,
            camera,
            sees: BTreeMap::new(),
            since: None,
            lost: false,
            from,
        });
    }

    fn in_call(&self, d: usize, call: usize) -> bool {
        self.devices[d]
            .live
            .as_ref()
            .is_some_and(|l| l.call == call)
    }

    fn phase(&self, d: usize) -> Option<Phase> {
        self.devices[d].live.as_ref().map(|l| l.phase)
    }

    fn set_phase(&mut self, d: usize, p: Phase) {
        if let Some(l) = self.devices[d].live.as_mut() {
            l.phase = p;
        }
    }

    /// The API's answer to a request for a ticket: the room, if this device may be in it.
    pub(crate) fn on_ticket(&mut self, r: usize, call: usize, cause: u64) {
        let d = self.requests[r].device;
        let c = &self.calls[call];
        let member = match c.chat {
            Chat::Direct(p) => {
                let mine = self.world.devices[d].person;
                self.is_linked(d) && (mine == p || mine == self.world.devices[c.by].person)
            }
            Chat::Group(g) => {
                self.rosters[g].leaves.contains(&d) && self.server.groups[g].epoch == c.epoch
            }
        };
        let open = self.server.rooms.get(&call).is_some_and(|x| !x.closed);
        let ok = member && open && self.server.store_up;
        self.answer_with(r, Reply::Done(ok), cause);
    }

    pub(crate) fn on_ticket_answer(&mut self, d: usize, call: usize, ok: bool, cause: u64) {
        if !self.in_call(d, call) {
            return;
        }
        if !ok {
            self.end(d, "failed", cause);
            return;
        }
        let c = self.calls[call].clone();
        match self.phase(d) {
            Some(Phase::Calling) => {
                self.set_phase(d, Phase::Ringing);
                self.signal(d, call, Signal::Offer, cause);
                if matches!(c.chat, Chat::Direct(_)) {
                    self.after(MAX_RING_MS, Task::RingOver { device: d, call });
                }
            }
            Some(Phase::Connecting)
                if self.devices[d]
                    .live
                    .as_ref()
                    .is_some_and(|l| l.from.is_none()) =>
            {
                self.signal(d, call, Signal::Answer, cause);
            }
            _ => {}
        }
        // To the relay: a few trips more.
        let wait = 3 * self.devices[d].link.latency + 80;
        self.after(
            wait,
            Task::Leg {
                device: d,
                call,
                cause,
            },
        );
    }

    fn signal(&mut self, d: usize, call: usize, s: Signal, cause: u64) {
        let c = self.calls[call].clone();
        let me = self.world.devices[d].person;
        let word = match s {
            Signal::Offer => "offer",
            Signal::Answer => "answer",
            Signal::Decline => "decline",
            Signal::Busy => "busy",
            Signal::HangUp => "hang-up",
            Signal::Here => "here",
            Signal::Over => "over",
        };
        let label = format!("{}:{word}", c.alias);
        let body = Body::Call {
            call,
            signal: s,
            from: d,
        };
        let own = self.listed(d, me).len() > 1;
        let to_own = matches!(
            s,
            Signal::Answer | Signal::Decline | Signal::Here | Signal::Over
        );
        if own && to_own {
            self.enqueue(
                d,
                body.clone(),
                label.clone(),
                Chat::Direct(me),
                Target::Own,
                true,
                cause,
            );
        }
        if matches!(s, Signal::Here | Signal::Over) {
            return;
        }
        match c.chat {
            Chat::Group(g) => {
                // Only the ring and its end go to a group; joining is seen in the room.
                if matches!(s, Signal::Offer | Signal::HangUp)
                    && let Some(leaves) = self.devices[d]
                        .disk
                        .groups
                        .get(&g)
                        .map(|m| m.leaves.clone())
                {
                    self.post_to(d, g, body, label, leaves, Some(c.epoch), cause);
                }
            }
            Chat::Direct(p) => {
                let other = if p == me {
                    self.world.devices[c.by].person
                } else {
                    p
                };
                self.enqueue(
                    d,
                    body,
                    label,
                    Chat::Direct(other),
                    Target::Person(other),
                    true,
                    cause,
                );
            }
        }
    }

    /// A signal from another device, or from a group's log.
    pub(crate) fn on_signal(&mut self, d: usize, call: usize, s: Signal, from: usize, cause: u64) {
        let me = self.world.devices[d].person;
        let sender = self.world.devices[from].person;
        let c = self.calls[call].clone();
        match s {
            Signal::Offer => self.on_offer(d, call, cause),
            Signal::Answer if self.in_call(d, call) => {
                if sender == me {
                    if self.phase(d) == Some(Phase::Incoming) {
                        self.end(d, "answered_elsewhere", cause);
                    }
                } else if self.phase(d) == Some(Phase::Ringing) {
                    self.set_phase(d, Phase::Connecting);
                }
            }
            Signal::Decline | Signal::Busy | Signal::HangUp if self.in_call(d, call) => {
                let incoming = self.phase(d) == Some(Phase::Incoming);
                if matches!(c.chat, Chat::Group(_)) {
                    if incoming && sender == self.world.devices[c.by].person {
                        self.end(d, "missed", cause);
                    }
                    return;
                }
                let why = match s {
                    Signal::Decline if sender == me => "declined",
                    Signal::Decline => "they_declined",
                    Signal::Busy => "busy",
                    _ if incoming => "missed",
                    _ => "hung_up",
                };
                self.end(d, why, cause);
            }
            Signal::Here => self.devices[d].elsewhere = Some((call, from)),
            Signal::Over if self.devices[d].elsewhere == Some((call, from)) => {
                self.devices[d].elsewhere = None;
            }
            _ => {}
        }
    }

    fn on_offer(&mut self, d: usize, call: usize, cause: u64) {
        let c = self.calls[call].clone();
        if self.world.devices[c.by].person == self.world.devices[d].person {
            return;
        }
        let left = ring_left_ms(c.sent, c.ring_until, self.now);
        #[cfg(feature = "planted-defects")]
        let left = if self.has(crate::engine::Defect::RingsWhenever) {
            left.max(30_000)
        } else {
            left
        };
        let label = c.alias.clone();
        if left == 0 {
            self.see_at(Kind::CallTooLate, d, &[cause], |e| e.item = Some(label));
            return;
        }
        if self.devices[d].live.is_some() {
            if matches!(c.chat, Chat::Direct(_)) {
                self.signal(d, call, Signal::Busy, cause);
            }
            return;
        }
        self.enter(d, call, Phase::Incoming, None);
        let chat = match c.chat {
            Chat::Direct(_) => Chat::Direct(self.world.devices[c.by].person),
            g @ Chat::Group(_) => g,
        };
        let name = self.chat_alias(d, chat);
        self.see_at(Kind::CallRinging, d, &[cause], |e| {
            e.item = Some(label);
            e.chat = Some(name);
            e.n = Some(left);
        });
        self.after(left, Task::RingOver { device: d, call });
    }

    pub(crate) fn on_ring_over(&mut self, d: usize, call: usize) {
        if !self.in_call(d, call) {
            return;
        }
        match self.phase(d) {
            Some(Phase::Incoming) => self.end(d, "missed", 0),
            Some(Phase::Ringing) => self.end(d, "no_answer", 0),
            _ => {}
        }
    }

    pub(crate) fn pick_up(&mut self, d: usize, cause: u64) {
        let Some(call) = self.devices[d].live.as_ref().map(|l| l.call) else {
            return;
        };
        self.set_phase(d, Phase::Connecting);
        let label = self.calls[call].alias.clone();
        let id = self.see_at(Kind::CallAnswered, d, &[cause], |e| e.item = Some(label));
        self.ask(d, None, Ask::Room { call }, id);
    }

    pub(crate) fn hang_up(&mut self, d: usize, cause: u64) {
        let Some((call, phase)) = self.devices[d].live.as_ref().map(|l| (l.call, l.phase)) else {
            return;
        };
        match phase {
            Phase::Incoming => {
                if matches!(self.calls[call].chat, Chat::Direct(_)) {
                    self.signal(d, call, Signal::Decline, cause);
                }
                self.end(d, "declined", cause);
            }
            Phase::Calling | Phase::Ringing => self.end(d, "no_answer", cause),
            Phase::Connecting | Phase::Connected => self.end(d, "hung_up", cause),
        }
    }

    /// Carries on here the call another of the person's devices is in.
    pub(crate) fn switch_here(&mut self, d: usize, cause: u64) {
        let Some((call, from)) = self.devices[d].elsewhere else {
            return;
        };
        self.enter(d, call, Phase::Connecting, Some(from));
        self.ask(d, None, Ask::Room { call }, cause);
    }

    /// The device's media reaches the relay for the first time.
    pub(crate) fn on_leg(&mut self, d: usize, call: usize, cause: u64) {
        if !self.in_call(d, call) {
            return;
        }
        let open = self.server.rooms.get(&call).is_some_and(|r| !r.closed);
        if !open || !self.devices[d].link.up || !self.server.media_up {
            self.end(d, "failed", cause);
            return;
        }
        let Some(l) = self.devices[d].live.clone() else {
            return;
        };
        let now = self.now;
        if let Some(r) = self.server.rooms.get_mut(&call) {
            r.legs.insert(
                d,
                Leg {
                    up: true,
                    muted: l.muted,
                    camera: l.camera,
                    since: now,
                },
            );
        }
        let (label, epoch) = (self.calls[call].alias.clone(), self.calls[call].epoch);
        let id = self.serve(Kind::RoomJoined, d, &[cause], |e| {
            e.item = Some(label.clone());
            e.n = (epoch > 0).then_some(epoch);
        });
        if let Some(from) = l.from {
            // The room's own channel tells the other device; it leaves by itself.
            let alias = self.world.devices[from].alias.clone();
            self.see_at(Kind::CallMoved, d, &[id], |e| {
                e.item = Some(label);
                e.device = Some(alias);
            });
            let since = self.devices[from].live.as_ref().and_then(|x| x.since);
            if let Some(x) = self.devices[d].live.as_mut() {
                x.since = since;
            }
            if self.in_call(from, call) {
                self.end(from, "moved", id);
            }
            self.devices[d].elsewhere = None;
        }
        self.see_each_other(call, d, id);
        self.signal(d, call, Signal::Here, id);
    }

    /// Everyone in the room with working media gets everyone else's.
    fn see_each_other(&mut self, call: usize, d: usize, cause: u64) {
        let Some(room) = self.server.rooms.get(&call).cloned() else {
            return;
        };
        if !self.server.media_up || !room.legs.get(&d).is_some_and(|l| l.up) {
            return;
        }
        let me = self.world.devices[d].person;
        for (x, leg) in &room.legs {
            if *x == d || !leg.up || self.world.devices[*x].person == me {
                continue;
            }
            for (viewer, source) in [(d, *x), (*x, d)] {
                self.flows(viewer, source, cause);
            }
        }
    }

    fn flows(&mut self, viewer: usize, source: usize, cause: u64) {
        let now = self.now;
        let Some(l) = self.devices[viewer].live.as_mut() else {
            return;
        };
        if l.sees.get(&source).is_some_and(|s| s.flowing) {
            return;
        }
        l.phase = Phase::Connected;
        l.since.get_or_insert(now);
        l.lost = false;
        l.sees.insert(
            source,
            Sight {
                flowing: true,
                since: now,
            },
        );
        let (label, alias) = (
            self.calls[l.call].alias.clone(),
            self.world.devices[source].alias.clone(),
        );
        self.see_at(Kind::MediaFlows, viewer, &[cause], |e| {
            e.item = Some(label);
            e.device = Some(alias);
        });
    }

    fn stalls(&mut self, viewer: usize, source: usize, cause: u64) {
        let now = self.now;
        let Some(l) = self.devices[viewer].live.as_mut() else {
            return;
        };
        let Some(s) = l.sees.get_mut(&source).filter(|s| s.flowing) else {
            return;
        };
        s.flowing = false;
        s.since = now;
        let (label, alias) = (
            self.calls[l.call].alias.clone(),
            self.world.devices[source].alias.clone(),
        );
        self.see_at(Kind::MediaStalled, viewer, &[cause], |e| {
            e.item = Some(label);
            e.device = Some(alias);
        });
    }

    /// The device lost its way to the relay: its picture stops for everyone, and theirs for it.
    pub(crate) fn leg_down(&mut self, d: usize, cause: u64) {
        let Some(call) = self.devices[d].live.as_ref().map(|l| l.call) else {
            return;
        };
        let now = self.now;
        let Some(leg) = self
            .server
            .rooms
            .get_mut(&call)
            .and_then(|r| r.legs.get_mut(&d))
            .filter(|l| l.up)
        else {
            return;
        };
        leg.up = false;
        leg.since = now;
        if let Some(l) = self.devices[d].live.as_mut() {
            l.lost = true;
        }
        self.after(
            STALL_MS,
            Task::Stall {
                device: d,
                call,
                cause,
            },
        );
        self.after(
            ROOM_LINGERS_MS,
            Task::LegGone {
                device: d,
                call,
                since: now,
            },
        );
    }

    pub(crate) fn on_stall(&mut self, d: usize, call: usize, cause: u64) {
        let Some(room) = self.server.rooms.get(&call).cloned() else {
            return;
        };
        if room.legs.get(&d).is_none_or(|l| l.up) {
            return;
        }
        for x in room.legs.keys().filter(|x| **x != d) {
            self.stalls(*x, d, cause);
            self.stalls(d, *x, cause);
        }
    }

    /// The way is back: the same place in the same room, if it is still kept.
    pub(crate) fn leg_up(&mut self, d: usize, cause: u64) {
        let Some(call) = self.devices[d].live.as_ref().map(|l| l.call) else {
            return;
        };
        let wait = 3 * self.devices[d].link.latency + 60;
        self.after(
            wait,
            Task::LegBack {
                device: d,
                call,
                cause,
            },
        );
    }

    pub(crate) fn on_leg_back(&mut self, d: usize, call: usize, cause: u64) {
        if !self.in_call(d, call) || !self.devices[d].link.up || !self.server.media_up {
            return;
        }
        let Some(leg) = self
            .server
            .rooms
            .get_mut(&call)
            .and_then(|r| r.legs.get_mut(&d))
            .filter(|l| !l.up)
        else {
            return;
        };
        leg.up = true;
        if let Some(l) = self.devices[d].live.as_mut() {
            l.lost = false;
        }
        self.see_each_other(call, d, cause);
    }

    /// The room kept its place long enough.
    pub(crate) fn on_leg_gone(&mut self, d: usize, call: usize, since: u64) {
        let gone = self
            .server
            .rooms
            .get(&call)
            .and_then(|r| r.legs.get(&d))
            .is_some_and(|l| !l.up && l.since == since);
        if !gone {
            return;
        }
        self.leave_room(d, call, 0);
        if self.in_call(d, call) {
            self.end(d, "failed", 0);
        }
    }

    pub(crate) fn media(&mut self, up: bool, cause: u64) {
        let rooms: Vec<(usize, Vec<usize>)> = self
            .server
            .rooms
            .iter()
            .map(|(c, r)| (*c, r.legs.keys().copied().collect()))
            .collect();
        for d in rooms.into_iter().flat_map(|(_, d)| d) {
            if up {
                self.leg_up(d, cause);
            } else {
                self.leg_down(d, cause);
            }
        }
    }

    fn leave_room(&mut self, d: usize, call: usize, cause: u64) {
        let Some(room) = self.server.rooms.get_mut(&call) else {
            return;
        };
        if room.legs.remove(&d).is_none() {
            return;
        }
        let left: Vec<usize> = room.legs.keys().copied().collect();
        let label = self.calls[call].alias.clone();
        let id = self.serve(Kind::RoomLeft, d, &[cause], |e| e.item = Some(label));
        for x in &left {
            if let Some(l) = self.devices[*x].live.as_mut() {
                l.sees.remove(&d);
            }
        }
        if left.is_empty() {
            self.after(ROOM_LINGERS_MS, Task::RoomOver { call });
        }
        // The other person left a direct call: it is over, unless another device of theirs goes on.
        if matches!(self.calls[call].chat, Chat::Direct(_)) {
            let gone = self.world.devices[d].person;
            let on = left.iter().any(|x| self.world.devices[*x].person == gone);
            let answered = self.devices[d]
                .live
                .as_ref()
                .is_none_or(|l| l.phase == Phase::Connected);
            if !on && answered {
                for x in left {
                    if self.phase(x) == Some(Phase::Connected) {
                        self.end(x, "hung_up", id);
                    }
                }
            }
        }
    }

    pub(crate) fn on_room_over(&mut self, call: usize) {
        let label = self.calls[call].alias.clone();
        if let Some(r) = self.server.rooms.get_mut(&call)
            && r.legs.is_empty()
            && !std::mem::replace(&mut r.closed, true)
        {
            self.see(Kind::RoomClosed, "media", &[], |e| e.item = Some(label));
        }
    }

    /// The call is over on this device.
    pub(crate) fn end(&mut self, d: usize, why: &str, cause: u64) {
        let Some(l) = self.devices[d].live.clone() else {
            return;
        };
        let c = self.calls[l.call].clone();
        let label = c.alias.clone();
        let n = l.since.map(|s| self.now - s);
        let id = self.see_at(Kind::CallEnded, d, &[cause], |e| {
            e.item = Some(label);
            e.outcome = Some(why.into());
            e.n = n;
        });
        let told = self.devices[d].app == App::Running;
        let ringing = matches!(l.phase, Phase::Calling | Phase::Ringing);
        if told && ringing && why == "no_answer" {
            self.signal(d, l.call, Signal::HangUp, id);
        }
        self.leave_room(d, l.call, id);
        self.devices[d].live = None;
        let now = self.now;
        self.devices[d]
            .disk
            .calls
            .push((l.call, why.to_owned(), now));
        if told && why != "moved" && l.phase == Phase::Connected {
            self.signal(d, l.call, Signal::Over, id);
        }
    }

    pub(crate) fn switch_media(&mut self, d: usize, camera: bool, on: bool, cause: u64) {
        let Some(l) = self.devices[d].live.as_mut() else {
            return;
        };
        if camera {
            l.camera = on;
        } else {
            l.muted = on;
        }
        let (call, muted, cam) = (l.call, l.muted, l.camera);
        if let Some(leg) = self
            .server
            .rooms
            .get_mut(&call)
            .and_then(|r| r.legs.get_mut(&d))
        {
            leg.muted = muted;
            leg.camera = cam;
        }
        let label = self.calls[call].alias.clone();
        self.see_at(Kind::MediaSwitched, d, &[cause], |e| {
            e.item = Some(label);
            e.outcome = Some(
                match (camera, on) {
                    (true, true) => "camera_on",
                    (true, false) => "camera_off",
                    (false, true) => "muted",
                    (false, false) => "unmuted",
                }
                .into(),
            );
        });
    }

    /// A group's members changed: the room of its call goes, and so does the call here.
    pub(crate) fn retire_rooms(&mut self, g: usize, cause: u64) {
        #[cfg(feature = "planted-defects")]
        if self.has(crate::engine::Defect::KeepsOldRooms) {
            return;
        }
        for call in 0..self.calls.len() {
            if self.calls[call].chat != Chat::Group(g) {
                continue;
            }
            let label = self.calls[call].alias.clone();
            let Some(r) = self.server.rooms.get_mut(&call).filter(|r| !r.closed) else {
                continue;
            };
            r.closed = true;
            let id = self.see(Kind::RoomClosed, "media", &[cause], |e| {
                e.item = Some(label);
                e.outcome = Some("members_changed".into());
            });
            let legs: Vec<usize> = self
                .server
                .rooms
                .get(&call)
                .map(|r| r.legs.keys().copied().collect())
                .unwrap_or_default();
            for d in legs {
                self.end(d, "members_changed", id);
            }
        }
    }

    /// The seconds after which the service throws a call's offer away.
    pub(crate) const fn offer_lasts() -> u32 {
        OFFER_LASTS_S
    }
}
