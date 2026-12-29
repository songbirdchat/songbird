//! Private groups v1: one append-only log per group, read and written over HTTPS with no name on
//! the request (`docs/PROTOCOL.md` §6). The service orders opaque entries and holds no roster;
//! who is in a group is known only on its members' devices.
//!
//! A device holds a cursor and reads one slot at a time. What it posts stays in its own outbox
//! until it reads that very entry back: an answer alone never moves a status. The requests are
//! the real codec's. Keys and signatures are not: a read key is a label for its epoch, a
//! signature is zeros, and this module says who could read an entry, not how it is sealed.

use std::collections::{BTreeMap, BTreeSet};

use bytes::Bytes;
use songbird_chat_state::receipts;
use songbird_delivery_rules::limits::MAX_ENVELOPE_AGE;
use songbird_proto::private_group::rpc;

use crate::calls::Signal;
use crate::engine::settings::{
    ADDRESSES_LAST_MS, CONFIRM_OPENED_MS, CONFIRM_WOKEN_MS, INVITE_FRESH_MS, INVITE_LOOK_MS,
    LOOK_AWAY_MS, NETWORK_RETRY_MS, POLL_MS, REGISTER_MS, REGISTER_PASS_MS, SYNC_ROUNDS,
    WAKE_SPREAD_MS,
};
use crate::engine::{
    App, Ask, Body, Chat, Engine, Packet, Reply, Target, Task, envelope, ms, packet_of,
};
use crate::event::Kind;
use crate::scenario::{Effect, Hook};

/// Who is in a group: people, and which of their devices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Leaves {
    pub(crate) people: BTreeSet<usize>,
    pub(crate) leaves: BTreeSet<usize>,
}

/// A change of a group's members.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Add(usize),
    Remove(usize),
    /// A newly linked device of someone already in it.
    AddDevice(usize),
    /// A device its account no longer has.
    DropDevice(usize),
}

/// One entry of a log, as stored.
#[derive(Debug, Clone)]
pub(crate) struct Slot {
    pub(crate) packet: usize,
    /// The epoch whose key reads it.
    pub(crate) epoch: u64,
    pub(crate) at: u64,
    event: u64,
}

/// A group's log at the service. It has no members: the service is never told them.
#[derive(Debug, Clone)]
pub(crate) struct Log {
    pub(crate) epoch: u64,
    pub(crate) last: u64,
    pub(crate) slots: BTreeMap<u64, Slot>,
    /// Whose addresses it holds, for this epoch only. The service sees how many there are; the
    /// model writes down whose, to know which phone the push service will reach.
    addresses: BTreeSet<usize>,
    /// Since when it holds any.
    since: u64,
}

impl Log {
    /// A group that has existed for a while: its devices left their addresses long ago.
    pub(crate) fn of(all: &Leaves, world: &crate::world::World) -> Self {
        let woken = |d: &usize| world.devices[*d].platform.is_woken_by_push();
        Self {
            epoch: 1,
            last: 0,
            slots: BTreeMap::new(),
            addresses: all.leaves.iter().copied().filter(woken).collect(),
            since: 0,
        }
    }
}

/// A group as one device has verified it.
#[derive(Debug, Clone)]
pub(crate) struct Member {
    pub(crate) people: BTreeSet<usize>,
    pub(crate) leaves: BTreeSet<usize>,
    pub(crate) epoch: u64,
    /// The last slot applied.
    pub(crate) seq: u64,
    /// This device is in it.
    pub(crate) active: bool,
    /// It has said that it waits for a change's keys.
    waits_keys: bool,
    /// How often a look connected for them.
    fetches: u32,
    /// When it last knew that it had read everything.
    known_at: u64,
    /// What its chat says about messages that are gone.
    pub(crate) gap: Option<Gap>,
    /// The epoch it left its address for, and when it last did.
    registered: u64,
    registered_at: u64,
}

/// What a chat's history lacks (`app-core`'s `mls::private::gap`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gap {
    /// Away too long to know.
    Possible,
    /// Entries are gone. Nothing newer is read or sent without a new invitation.
    Certain,
}

/// Away for this long, an empty next slot may be one that was thrown away: a day less than the
/// log keeps them.
const AWAY_MS: u64 = 29 * 24 * 3_600 * 1_000;

/// How often a look connects for the keys of one change.
const FETCHES: u32 = 3;

/// The slots after the next one that a device looks at, close together first.
fn further(k: u64) -> Option<u64> {
    let next = (k + 1).max(k + k / 2);
    (next <= 100_000).then_some(next)
}

/// Something for the group, durable on its device until read back.
#[derive(Debug, Clone)]
pub(crate) struct Post {
    pub(crate) group: usize,
    pub(crate) packet: usize,
    /// The devices in the group when it was written: it never goes to another by itself.
    leaves: BTreeSet<usize>,
    /// The only epoch it may go in: a call's ring belongs to its moment.
    bound: Option<u64>,
    lasts: u64,
    /// Someone joined since: it waits for its author to say.
    pub(crate) held: bool,
    at: u64,
    attempts: u64,
    cause: u64,
}

/// A change of members on its way, durable until its entry is read back. Everyone else gets what
/// they need for it first, and only then is it written (`admin/handout.rs`).
#[derive(Debug, Clone)]
pub(crate) struct Change {
    pub(crate) group: usize,
    op: Op,
    attempts: u64,
    packet: Option<usize>,
    told: Option<Told>,
    cause: u64,
}

/// What was handed out for a change.
#[derive(Debug, Clone)]
struct Told {
    /// The epoch the change makes, and the slot it was meant for.
    epoch: u64,
    slot: u64,
    at: u64,
    /// Outbox entries.
    packets: BTreeSet<u64>,
}

/// An invitation to a group that may never get the change it is for.
#[derive(Debug, Clone)]
pub(crate) struct Invite {
    packet: usize,
    at: u64,
}

/// One pass over one group's log (`sync_native`).
#[derive(Debug, Clone)]
pub(crate) struct Sync {
    group: usize,
    rounds: u32,
    stage: Stage,
    /// A write was made and its slot not read yet.
    written: bool,
    cause: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Reading,
    /// After an empty slot and a long absence: whether the group is still at this epoch.
    Checking,
    /// Whether anything can be read this many slots after the next one.
    Further(u64),
    Posting,
    Changing,
    /// Leaving its address, for this epoch.
    Registering(u64),
    /// Whether the change an invitation is for was made: something came after it, or it is the
    /// last.
    After,
    Last,
}

/// What the service knows an entry by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    /// Its author said that it is worth a notice.
    Notice,
    Silent,
    /// A change of members.
    Change,
}

/// A group's ID in this run.
fn group_id(g: usize) -> [u8; 16] {
    let mut id = *b"sim-group------0";
    id[15] = u8::try_from(g).unwrap_or(u8::MAX);
    id
}

fn group_of(id: [u8; 16]) -> Option<usize> {
    (id[..15] == *b"sim-group------").then_some(usize::from(id[15]))
}

/// Stands for an epoch's read key: a label, not a secret.
fn access(g: usize, epoch: u64) -> [u8; 16] {
    let mut k = *b"sim-read0-------";
    k[8] = u8::try_from(g).unwrap_or(u8::MAX);
    k[9..].copy_from_slice(&epoch.to_be_bytes()[1..]);
    k
}

fn number(b: &mut &[u8]) -> Option<u64> {
    let (n, rest) = b.split_first_chunk::<8>()?;
    *b = rest;
    Some(u64::from_be_bytes(*n))
}

/// The bytes of a change before its entry: positions, then fields this model leaves at zero.
const ADD_HEAD: usize = 280;
const MEMBERS_HEAD: usize = 344;
/// A post's: its position, whether it is worth a notice, and a 64-byte signature.
const POST_HEAD: usize = 89;

impl Engine {
    pub(crate) fn logs(&self) -> &[Log] {
        &self.server.groups
    }

    /// The device's own state of a group, while it is in it.
    fn mine(&self, d: usize, g: usize) -> Option<&Member> {
        self.devices[d].disk.groups.get(&g).filter(|m| m.active)
    }

    pub(crate) fn first_members(all: &Leaves) -> Member {
        Member {
            people: all.people.clone(),
            leaves: all.leaves.clone(),
            epoch: 1,
            seq: 0,
            active: true,
            waits_keys: false,
            fetches: 0,
            known_at: 0,
            gap: None,
            registered: 1,
            registered_at: 0,
        }
    }

    /// Whether something of the device's own waits to go to a group by itself.
    pub(crate) fn posts_waiting(&self, d: usize) -> bool {
        let disk = &self.devices[d].disk;
        disk.change.is_some() || disk.posts.iter().any(|p| !p.held)
    }

    /// Puts something for a group in the device's outbox and looks at the group's log.
    pub(crate) fn post(&mut self, d: usize, g: usize, body: Body, label: String, cause: u64) {
        if let Some(leaves) = self.mine(d, g).map(|m| m.leaves.clone()) {
            self.post_to(d, g, body, label, leaves, None, cause);
        }
    }

    /// The same, for the devices it was written to; or, with `bound`, for one epoch and a minute.
    #[allow(clippy::too_many_arguments, reason = "an outbox row's fields")]
    pub(crate) fn post_to(
        &mut self,
        d: usize,
        g: usize,
        body: Body,
        label: String,
        leaves: BTreeSet<usize>,
        bound: Option<u64>,
        cause: u64,
    ) {
        let Some(epoch) = self.mine(d, g).map(|m| m.epoch) else {
            return;
        };
        let packet = self.packets.len();
        self.packets.push(Packet {
            body,
            from: d,
            label,
            chat: Chat::Group(g),
            epoch,
            members: Leaves::default(),
            position: 0,
        });
        let at = self.now;
        let lasts = if bound.is_some() {
            u64::from(Self::offer_lasts()) * 1_000
        } else {
            ms(MAX_ENVELOPE_AGE)
        };
        self.devices[d].disk.posts.push(Post {
            group: g,
            packet,
            leaves,
            bound,
            lasts,
            held: false,
            at,
            attempts: 0,
            cause,
        });
        self.sync_group(d, g, cause);
    }

    /// Starts a change of members (`change_private`).
    pub(crate) fn change(&mut self, d: usize, group: usize, op: Op, cause: u64) {
        let change = Change {
            group,
            op,
            attempts: 0,
            packet: None,
            told: None,
            cause,
        };
        self.devices[d].disk.changes.push_back(change);
        self.next_change(d, cause);
    }

    /// One change at a time: another waits until this one is made or dropped.
    fn next_change(&mut self, d: usize, cause: u64) {
        let disk = &mut self.devices[d].disk;
        if disk.change.is_none() {
            disk.change = disk.changes.pop_front();
        }
        if let Some(g) = disk.change.as_ref().map(|c| c.group) {
            self.sync_group(d, g, cause);
        }
    }

    /// The author's answer about a message that waits because the group grew.
    pub(crate) fn review(&mut self, d: usize, m: usize, send: bool, cause: u64) {
        let Some(i) = self.held(d, m) else {
            return;
        };
        let g = self.devices[d].disk.posts[i].group;
        if !send {
            self.drop_post(d, i, "cancelled", cause);
            return;
        }
        let Some(now) = self.mine(d, g).map(|m| m.leaves.clone()) else {
            return;
        };
        let post = &mut self.devices[d].disk.posts[i];
        post.leaves.clone_from(&now);
        post.held = false;
        post.cause = cause;
        // Its audience is now what its author has just seen.
        let audience = self.audience(d, m);
        if let Some(o) = self.devices[d]
            .disk
            .rows
            .get_mut(&m)
            .and_then(|r| r.outgoing.as_mut())
        {
            *o = songbird_chat_state::status::Outgoing::new(audience);
        }
        let label = self.messages[m].alias.clone();
        self.see_at(Kind::Approved, d, &[cause], |e| e.item = Some(label));
        self.sync_group(d, g, cause);
    }

    /// Where a message of this device's waits for its author, if it does.
    pub(crate) fn held(&self, d: usize, m: usize) -> Option<usize> {
        self.devices[d].disk.posts.iter().position(|p| {
            p.held && matches!(self.packets[p.packet].body, Body::Message(x) if x == m)
        })
    }

    /// Has something of the device's own go with the pass under way, or with one of its own.
    fn sync_group(&mut self, d: usize, g: usize, cause: u64) {
        if self.devices[d].sync.as_ref().is_none_or(|s| s.group != g) {
            self.look(d, g, cause);
        }
    }

    /// Asks for a pass over a group's log, after what the device is doing now. One under way may
    /// have had its last answer before what this one is to find was written.
    pub(crate) fn look(&mut self, d: usize, g: usize, cause: u64) {
        if self.devices[d].app != App::Running || (self.mine(d, g).is_none() && !self.invited(d, g))
        {
            return;
        }
        let dev = &mut self.devices[d];
        if !dev.syncs.iter().any(|(x, _)| *x == g) {
            dev.syncs.push_back((g, cause));
        }
        self.pump(d, cause);
    }

    /// `groups::sync`: every group, after a connection.
    pub(crate) fn sync_all(&mut self, d: usize, cause: u64) {
        let all: BTreeSet<usize> = self.devices[d]
            .disk
            .groups
            .iter()
            .filter(|(_, m)| m.active)
            .map(|(g, _)| *g)
            .chain(self.devices[d].disk.invites.keys().copied())
            .collect::<BTreeSet<_>>();
        for g in all {
            self.look(d, g, cause);
            self.register_later(d, g);
        }
    }

    // ------------------------------------------------------------ wake-ups

    /// The device leaves its address with a group whose current members it knows, at a random
    /// moment: members who read a change together don't answer it together.
    pub(crate) fn register_later(&mut self, d: usize, g: usize) {
        let dev = &self.devices[d];
        if dev.app != App::Running || !self.owes_address(d, g) {
            return;
        }
        let within = match (dev.leaves_by, dev.pass) {
            (Some(_), _) => 1,
            (None, true) => REGISTER_PASS_MS,
            (None, false) => REGISTER_MS,
        };
        let life = dev.life;
        if self.devices[d].registers.insert(g) {
            let wait = 1 + self.wakes.below(within);
            self.after(
                wait,
                Task::Register {
                    device: d,
                    life,
                    group: g,
                },
            );
        }
    }

    /// It hasn't left its address for the members the group has now, or long ago: the service may
    /// have dropped it since.
    fn owes_address(&self, d: usize, g: usize) -> bool {
        let confirm = if self.devices[d].pass && !self.devices[d].looking {
            CONFIRM_WOKEN_MS
        } else {
            CONFIRM_OPENED_MS
        };
        let woken = self.world.devices[d].platform.is_woken_by_push();
        self.mine(d, g).is_some_and(|m| {
            woken
                && m.gap.is_none()
                && m.leaves.contains(&d)
                && (m.registered != m.epoch || self.now.saturating_sub(m.registered_at) >= confirm)
        })
    }

    /// The service ends the addresses it has held for 25 days as a change of members does.
    pub(crate) fn on_addresses_end(&mut self, g: usize, since: u64) {
        let log = &self.server.groups[g];
        if log.since != since || log.addresses.is_empty() {
            return;
        }
        if !self.forgets_addresses(true) {
            self.wake_group(g, 0);
        }
        self.server.groups[g].addresses.clear();
    }

    pub(crate) fn on_register(&mut self, d: usize, g: usize) {
        // After a look at the log: the address is for the members the group has now.
        if self.devices[d].registers.contains(&g) {
            self.look(d, g, 0);
        }
    }

    /// Wakes every address of a group. Nothing in it says which group, or why.
    fn wake_group(&mut self, g: usize, cause: u64) {
        for device in self.server.groups[g].addresses.clone() {
            let wait = 1 + self.wakes.below(WAKE_SPREAD_MS);
            self.after(wait, Task::GroupWake { device, cause });
        }
    }

    /// The outbox's turn for groups (`flush_private`).
    pub(crate) fn sync_waiting(&mut self, d: usize, cause: u64) {
        let disk = &self.devices[d].disk;
        let mut waiting: Vec<usize> = disk
            .posts
            .iter()
            .filter(|p| !p.held)
            .map(|p| p.group)
            .collect();
        waiting.extend(disk.change.as_ref().map(|c| c.group));
        waiting.sort_unstable();
        waiting.dedup();
        for g in waiting {
            self.sync_group(d, g, cause);
        }
    }

    /// `follow_private_groups`: an app in front, with a connection, looks at the open group every
    /// two seconds and at one more in turn. The polls that would find nothing are left out; the
    /// one that finds something comes at a moment drawn from the same interval.
    pub(crate) fn poll_later(&mut self, d: usize, g: usize) {
        if self.devices[d].app != App::Running
            || self.devices[d].pass
            || !self.devices[d].connected
            || (self.mine(d, g).is_none() && !self.invited(d, g))
            || !self.devices[d].polls.insert(g)
        {
            return;
        }
        let groups = self.devices[d]
            .disk
            .groups
            .values()
            .filter(|m| m.active)
            .count();
        let turns = if self.devices[d].open == Some(Chat::Group(g)) {
            1
        } else {
            u64::try_from(groups).unwrap_or(1).max(1)
        };
        let wait = if self.devices[d].behind {
            // In the background each group has a moment of its own, about once a minute.
            let (from, to) = LOOK_AWAY_MS;
            from + self.timing.below(to - from)
        } else {
            1 + self.timing.below(POLL_MS * turns)
        };
        let life = self.devices[d].life;
        self.after(
            wait,
            Task::Poll {
                device: d,
                life,
                group: g,
            },
        );
    }

    pub(crate) fn on_poll(&mut self, d: usize, g: usize) {
        self.devices[d].polls.remove(&g);
        if self.devices[d].connected {
            self.look(d, g, 0);
        }
    }

    // ------------------------------------------------------------ one pass

    /// Takes the next group's turn. `false` when there is none.
    pub(crate) fn next_sync(&mut self, d: usize) -> bool {
        let Some((group, cause)) = self.devices[d].syncs.pop_front() else {
            return false;
        };
        let invited = self.invited(d, group);
        if self.mine(d, group).is_none() && !invited {
            return self.next_sync(d);
        }
        self.devices[d].sync = Some(Sync {
            group,
            rounds: 0,
            stage: Stage::Reading,
            written: false,
            cause,
        });
        if invited {
            self.look_after(d, group, cause);
        } else {
            self.read_slot(d);
        }
        true
    }

    fn read_slot(&mut self, d: usize) {
        let Some(s) = self.devices[d].sync.clone() else {
            return;
        };
        let Some((epoch, seq)) = self.mine(d, s.group).map(|m| (m.epoch, m.seq)) else {
            self.end_sync(d, s.cause);
            return;
        };
        if let Some(s) = self.devices[d].sync.as_mut() {
            s.stage = Stage::Reading;
        }
        let wire = rpc::record(group_id(s.group), epoch, seq + 1, &access(s.group, epoch));
        self.ask(d, None, Ask::Log(wire.into()), s.cause);
    }

    fn end_sync(&mut self, d: usize, cause: u64) {
        self.devices[d].sync = None;
        self.pump(d, cause);
    }

    /// The pass ends as a network failure would end it: what waits is tried again later.
    pub(crate) fn sync_failed(&mut self, d: usize) {
        let Some(s) = self.devices[d].sync.take() else {
            return;
        };
        if self.posts_waiting(d) {
            self.try_later(d, NETWORK_RETRY_MS);
        }
        // The next poll looks again.
        self.poll_later(d, s.group);
    }

    /// The label of what the device is writing to a log, for the trace.
    pub(crate) fn writing(&self, d: usize) -> Option<String> {
        let s = self.devices[d].sync.as_ref()?;
        let p = match s.stage {
            Stage::Reading
            | Stage::Checking
            | Stage::Further(_)
            | Stage::Registering(_)
            | Stage::After
            | Stage::Last => return None,
            Stage::Posting => {
                self.devices[d]
                    .disk
                    .posts
                    .iter()
                    .find(|p| p.group == s.group)?
                    .packet
            }
            Stage::Changing => self.devices[d].disk.change.as_ref()?.packet?,
        };
        Some(self.packets[p].label.clone())
    }

    /// An entry on its way to the app can meet the same faults as an envelope. `true` when the
    /// answer is dealt with (later, or never).
    pub(crate) fn slot_fault(&mut self, d: usize, r: usize, reply: &Reply, cause: u64) -> bool {
        let Reply::Log(200, body) = reply else {
            return false;
        };
        let Some(p) = packet_of(body) else {
            return false;
        };
        let label = self.packets[p].label.clone();
        match self.fault(Hook::BeforeLocalSave, d, &[label], cause) {
            Some((Effect::Delay, delay, _)) => {
                self.after(
                    delay,
                    Task::Answer {
                        request: r,
                        reply: reply.clone(),
                        cause,
                    },
                );
                true
            }
            Some((_, _, hit)) => {
                self.crash(d, hit);
                true
            }
            None => false,
        }
    }

    pub(crate) fn on_log_answer(&mut self, d: usize, status: u16, body: &Bytes, cause: u64) {
        let Some(s) = self.devices[d].sync.clone() else {
            self.pump(d, cause);
            return;
        };
        match (s.stage, status) {
            (Stage::Reading, 200) => {
                let Some(p) = packet_of(body) else {
                    return;
                };
                if self.apply_slot(d, s.group, p, cause) {
                    let Some(s) = self.devices[d].sync.as_mut() else {
                        return;
                    };
                    s.rounds += 1;
                    s.written = false;
                    if s.rounds >= SYNC_ROUNDS {
                        // `groups::sync` goes over it again; other groups have their turn first.
                        let g = s.group;
                        self.devices[d].sync = None;
                        self.sync_group(d, g, cause);
                    } else {
                        self.read_slot(d);
                    }
                }
            }
            (Stage::Reading, 204) => {
                if self.away_too_long(d, s.group) {
                    self.check_head(d, &s);
                } else {
                    if let Some(m) = self.devices[d].disk.groups.get_mut(&s.group) {
                        m.known_at = self.now;
                    }
                    self.at_the_end(d, &s, cause);
                }
            }
            // Its key still opens the head: no change was missed. Perhaps messages were.
            (Stage::Checking, 200) => self.read_further(d, &s, 1),
            // Its key is an old one, or a later entry is there and the next one isn't.
            (Stage::Checking, 204) | (Stage::Further(_), 200) => {
                self.missed(d, s.group, Gap::Certain, cause);
                self.at_the_end(d, &s, cause);
            }
            (Stage::Further(k), 204) => {
                if let Some(next) = further(k) {
                    self.read_further(d, &s, next);
                } else {
                    self.missed(d, s.group, Gap::Possible, cause);
                    self.at_the_end(d, &s, cause);
                }
            }
            (Stage::After, 204) => {
                let Some(epoch) = self.invitation(d, s.group).map(|p| p.epoch) else {
                    self.end_sync(d, cause);
                    return;
                };
                let key = access(s.group, epoch);
                let wire = rpc::encode(rpc::HEAD, group_id(s.group), &[&key]);
                self.write(d, Stage::Last, wire, cause);
            }
            (Stage::After | Stage::Last, 200) => self.join(d, s.group, cause),
            // Not made yet, or never.
            (Stage::Last, 204) => {
                self.devices[d].sync = None;
                self.look_again(d, s.group);
                self.pump(d, cause);
            }
            (Stage::Registering(epoch), 200) => {
                if let Some(m) = self.devices[d].disk.groups.get_mut(&s.group) {
                    m.registered = epoch;
                    m.registered_at = self.now;
                }
                if self.devices[d].leaves_by.is_some() && self.posts_waiting(d) {
                    self.look(d, s.group, cause);
                }
                self.end_sync(d, cause);
            }
            // The members changed meanwhile: read that, and answer it in its turn.
            (Stage::Registering(_), 409) => {
                self.register_later(d, s.group);
                self.read_slot(d);
            }
            // A taken slot is read back like one's own: it says who won.
            (Stage::Posting | Stage::Changing, 200 | 409) => {
                if let Some(s) = self.devices[d].sync.as_mut() {
                    s.written = true;
                }
                self.read_slot(d);
            }
            _ => {
                self.sync_failed(d);
                self.pump(d, cause);
            }
        }
    }

    /// Whether an empty slot may be one that was thrown away.
    fn away_too_long(&self, d: usize, g: usize) -> bool {
        #[cfg(feature = "planted-defects")]
        if self.has(crate::engine::Defect::TrustsSilence) {
            return false;
        }
        // An app that is there asks all the time (see `poll_later`): once it has caught up, it
        // knows for as long as it stays.
        let dev = &self.devices[d];
        self.mine(d, g).is_some_and(|m| {
            m.gap.is_none()
                && m.known_at < dev.connected_at
                && self.now.saturating_sub(m.known_at.max(dev.followed_until)) >= AWAY_MS
        })
    }

    fn check_head(&mut self, d: usize, s: &Sync) {
        let Some(epoch) = self.mine(d, s.group).map(|m| m.epoch) else {
            return;
        };
        let wire = rpc::encode(rpc::HEAD, group_id(s.group), &[&access(s.group, epoch)]);
        self.write(d, Stage::Checking, wire, s.cause);
    }

    fn read_further(&mut self, d: usize, s: &Sync, k: u64) {
        let Some((epoch, seq)) = self.mine(d, s.group).map(|m| (m.epoch, m.seq)) else {
            return;
        };
        let wire = rpc::record(
            group_id(s.group),
            epoch,
            seq + 1 + k,
            &access(s.group, epoch),
        );
        self.write(d, Stage::Further(k), wire, s.cause);
    }

    /// The chat says that messages are gone, or may be.
    fn missed(&mut self, d: usize, g: usize, gap: Gap, cause: u64) {
        let alias = self.world.groups[g].alias.clone();
        if let Some(m) = self.devices[d].disk.groups.get_mut(&g) {
            m.gap = Some(gap);
            m.known_at = self.now;
        }
        let id = self.see_at(Kind::Missed, d, &[cause], |e| {
            e.chat = Some(alias);
            e.outcome = Some(
                if gap == Gap::Certain {
                    "certain"
                } else {
                    "possible"
                }
                .into(),
            );
        });
        if gap == Gap::Certain {
            // What waited was sealed to a group this device can't follow.
            while let Some(i) = self.devices[d].disk.posts.iter().position(|x| x.group == g) {
                self.drop_post(d, i, "missed", id);
            }
            let disk = &mut self.devices[d].disk;
            disk.changes.retain(|c| c.group != g);
            if disk.change.as_ref().is_some_and(|c| c.group == g) {
                disk.change = None;
                self.next_change(d, id);
            }
        }
    }

    /// Nothing after the cursor: a change of members goes, then the oldest post.
    fn at_the_end(&mut self, d: usize, s: &Sync, cause: u64) {
        let g = s.group;
        if s.written {
            self.sync_failed(d);
            self.pump(d, cause);
            return;
        }
        let Some((now, epoch, seq)) = self.mine(d, g).map(|m| {
            let now = Leaves {
                people: m.people.clone(),
                leaves: m.leaves.clone(),
            };
            (now, m.epoch, m.seq)
        }) else {
            self.end_sync(d, cause);
            return;
        };
        if self.devices[d].looking {
            self.leave_address(d, g, epoch, cause);
            return;
        }
        // On the way out the address goes before what the device has to say (`leave`).
        if self.devices[d].leaves_by.is_some()
            && self.devices[d].registers.contains(&g)
            && self.owes_address(d, g)
        {
            self.leave_address(d, g, epoch, cause);
            return;
        }
        if self.devices[d]
            .disk
            .change
            .as_ref()
            .is_some_and(|c| c.group == g)
        {
            self.write_change(d, g, &now, epoch, seq);
            return;
        }
        loop {
            let Some(i) = self.devices[d].disk.posts.iter().position(|p| p.group == g) else {
                self.leave_address(d, g, epoch, cause);
                return;
            };
            let post = self.devices[d].disk.posts[i].clone();
            if self.now.saturating_sub(post.at) >= post.lasts
                || post.bound.is_some_and(|e| e != epoch)
            {
                self.drop_post(d, i, "expired", cause);
                continue;
            }
            let label = self.packets[post.packet].label.clone();
            if post.held || !now.leaves.is_subset(&post.leaves) {
                if matches!(self.packets[post.packet].body, Body::Message(_)) {
                    if !post.held {
                        self.devices[d].disk.posts[i].held = true;
                        self.see_at(Kind::Held, d, &[post.cause, cause], |e| {
                            e.item = Some(label);
                        });
                    }
                    self.leave_address(d, g, epoch, cause);
                    return;
                }
                // Never a receipt to someone it wasn't meant for.
                self.drop_post(d, i, "audience_grew", cause);
                continue;
            }
            let mut packet = post.packet;
            if self.packets[packet].epoch != epoch {
                let mut again = self.packets[packet].clone();
                again.epoch = epoch;
                packet = self.packets.len();
                self.packets.push(again);
                self.see_at(Kind::SealedAgain, d, &[post.cause], |e| {
                    e.item = Some(label.clone());
                    e.n = Some(epoch);
                });
            }
            let post = &mut self.devices[d].disk.posts[i];
            post.packet = packet;
            post.attempts += 1;
            let (attempts, first) = (post.attempts, post.cause);
            let id = self.see_at(Kind::RequestSent, d, &[first, cause], |e| {
                e.item = Some(label);
                e.n = Some(attempts);
            });
            let notify = match &self.packets[packet].body {
                Body::Message(_) => true,
                Body::Call { signal, .. } => *signal == Signal::Offer,
                _ => false,
            };
            let slot = rpc::Slot {
                epoch,
                rev: epoch,
                seq,
                notify,
            };
            let wire = rpc::entry(rpc::POST, group_id(g), slot, &[0; 64], &envelope(packet));
            self.write(d, Stage::Posting, wire, id);
            return;
        }
    }

    /// Nothing is left to do in a group: the device leaves its address, if its moment came.
    fn leave_address(&mut self, d: usize, g: usize, epoch: u64, cause: u64) {
        let due = self.devices[d].registers.remove(&g) && self.owes_address(d, g);
        if !due {
            self.end_sync(d, cause);
            return;
        }
        let address = [0; rpc::ADDRESS_LEN];
        let wire = rpc::wake(group_id(g), epoch, &access(g, epoch), &address);
        self.write(d, Stage::Registering(epoch), wire, cause);
    }

    fn write(&mut self, d: usize, stage: Stage, wire: Vec<u8>, cause: u64) {
        if let Some(s) = self.devices[d].sync.as_mut() {
            s.stage = stage;
        }
        self.ask(d, None, Ask::Log(wire.into()), cause);
    }

    fn write_change(&mut self, d: usize, g: usize, now: &Leaves, epoch: u64, seq: u64) {
        let Some(c) = self.devices[d].disk.change.clone() else {
            return;
        };
        let alias = self.world.groups[g].alias.clone();
        let label = format!("{alias}:epoch-{}", epoch + 1);
        let mut after = now.clone();
        let theirs = |p: usize| self.published(p);
        let (done, add) = match c.op {
            Op::Add(p) => {
                after.leaves.extend(theirs(p));
                (!after.people.insert(p), true)
            }
            Op::Remove(p) => {
                after.leaves.retain(|x| self.world.devices[*x].person != p);
                (!after.people.remove(&p), false)
            }
            Op::AddDevice(x) => (!after.leaves.insert(x), true),
            Op::DropDevice(x) => (!after.leaves.remove(&x), false),
        };
        // Another change won meanwhile, and this one was made for the group before it.
        let stale = c.told.as_ref().is_some_and(|t| t.epoch != epoch + 1)
            || c.packet.is_some_and(|p| self.packets[p].epoch != epoch + 1);
        if stale || done {
            self.devices[d].disk.change = None;
            self.see_at(Kind::SendRefused, d, &[c.cause], |e| {
                e.item = Some(label);
                e.outcome = Some("changed_meanwhile".into());
            });
            self.next_change(d, c.cause);
            self.end_sync(d, c.cause);
            return;
        }
        let change = Packet {
            body: Body::Commit,
            from: d,
            label: label.clone(),
            chat: Chat::Group(g),
            epoch: epoch + 1,
            members: after,
            position: seq + 1,
        };
        // What everyone needs for it goes first: this device may die at any moment.
        let told = c.told.as_ref().map(|t| t.slot);
        if told.is_none() && !self.changes_first() {
            self.hand_out(d, g, now, &change, false, c.cause);
        } else if add && told.is_some() && told != Some(seq + 1) {
            // An invitation names the very slot, and a post took it.
            self.hand_out(d, g, now, &change, true, c.cause);
        }
        if self.still_telling(d) {
            self.end_sync(d, c.cause);
            return;
        }
        // Built on the slot before it: a post that takes the slot first means building it again.
        let packet = self.packets.len();
        self.packets.push(change);
        let Some(c) = self.devices[d].disk.change.as_mut() else {
            return;
        };
        c.packet = Some(packet);
        c.attempts += 1;
        let (attempts, first) = (c.attempts, c.cause);
        let id = self.see_at(Kind::RequestSent, d, &[first], |e| {
            e.item = Some(label);
            e.n = Some(attempts);
        });
        let head = if add { ADD_HEAD } else { MEMBERS_HEAD };
        let wire = rpc::encode(
            if add { rpc::ADD } else { rpc::MEMBERS },
            group_id(g),
            &[
                &epoch.to_be_bytes(),
                &epoch.to_be_bytes(),
                &seq.to_be_bytes(),
                &vec![0; head - 24],
                &envelope(packet),
            ],
        );
        self.write(d, Stage::Changing, wire, id);
    }

    /// Seals to every other device what it needs to follow a change that isn't made yet: a
    /// welcome to who is new, keys to the rest.
    fn hand_out(
        &mut self,
        d: usize,
        g: usize,
        before: &Leaves,
        change: &Packet,
        only_new: bool,
        cause: u64,
    ) {
        let me = self.world.devices[d].person;
        let mut packets = BTreeSet::new();
        for p in &change.members.people {
            let theirs: BTreeSet<usize> = change
                .members
                .leaves
                .iter()
                .copied()
                .filter(|x| self.world.devices[*x].person == *p && *x != d)
                .collect();
            let welcome = !theirs.is_subset(&before.leaves);
            if theirs.is_empty() || (only_new && !welcome) {
                continue;
            }
            let kind = if welcome { "welcome" } else { "keys" };
            let who = self.world.people[*p].alias.clone();
            let target = if *p == me {
                Target::Own
            } else {
                Target::Person(*p)
            };
            let sealed = Packet {
                body: Body::Keys { group: g, welcome },
                label: format!("{}:{kind}:{who}", change.label),
                chat: Chat::Direct(*p),
                ..change.clone()
            };
            packets.insert(self.enqueue_packet(d, sealed, target, cause));
        }
        let at = self.now;
        if let Some(c) = self.devices[d].disk.change.as_mut() {
            c.told = Some(Told {
                epoch: change.epoch,
                slot: change.position,
                at,
                packets,
            });
        }
    }

    /// Whether something handed out for its change is still on its way. A device without keys
    /// holds nobody up: it gets its packet later.
    fn still_telling(&self, d: usize) -> bool {
        let disk = &self.devices[d].disk;
        let told = disk.change.as_ref().and_then(|c| c.told.as_ref());
        told.is_some_and(|t| t.packets.iter().any(|n| self.can_go(d, *n)))
    }

    /// A packet went, or can't: the change it was for may be next.
    pub(crate) fn told(&mut self, d: usize, entry: u64, cause: u64) {
        let change = self.devices[d].disk.change.as_ref();
        let g = change
            .filter(|c| c.told.as_ref().is_some_and(|t| t.packets.contains(&entry)))
            .map(|c| c.group);
        if let Some(g) = g
            && !self.still_telling(d)
        {
            self.sync_group(d, g, cause);
        }
    }

    /// Lets go of a post that won't go. A message says so.
    fn drop_post(&mut self, d: usize, i: usize, why: &str, cause: u64) {
        let post = self.devices[d].disk.posts.remove(i);
        let label = self.packets[post.packet].label.clone();
        if let Body::Message(m) = self.packets[post.packet].body {
            let id = self.see_at(Kind::SendRefused, d, &[cause], |e| {
                e.item = Some(label);
                e.outcome = Some(why.into());
            });
            if let Some(o) = self.devices[d]
                .disk
                .rows
                .get_mut(&m)
                .and_then(|r| r.outgoing.as_mut())
            {
                o.failed();
            }
            self.settle(d, m, &[id]);
        } else {
            self.see_at(Kind::Discarded, d, &[cause], |e| {
                e.item = Some(label);
                e.outcome = Some(why.into());
            });
        }
    }

    /// Applies the slot after the cursor, with the cursor, in one transaction. `false` ends the
    /// pass.
    fn apply_slot(&mut self, d: usize, g: usize, p: usize, cause: u64) -> bool {
        let packet = self.packets[p].clone();
        let Some(seq) = self.mine(d, g).map(|m| m.seq + 1) else {
            self.end_sync(d, cause);
            return false;
        };
        let (label, epoch) = (packet.label.clone(), packet.epoch);
        let alias = self.world.groups[g].alias.clone();
        let change = matches!(packet.body, Body::Commit);
        if change && !self.may_follow(d, g, &packet, cause) {
            self.end_sync(d, cause);
            return false;
        }
        let id = self.see_at(Kind::Applied, d, &[cause], |e| {
            e.item = Some(label.clone());
            e.chat = Some(alias);
            e.seq = Some(seq);
            // The epoch whose key reads this slot: a change is read with the one before it.
            e.n = Some(epoch - u64::from(change));
        });
        if let Some(m) = self.devices[d].disk.groups.get_mut(&g) {
            m.seq = seq;
            // It is still there, so all that came after it is too.
            m.gap = None;
            m.known_at = self.now;
        }
        match packet.body {
            Body::Commit => self.follow(d, g, &packet, id),
            _ if packet.from == d => self.read_back(d, p, seq, id),
            Body::Message(m) => self.take_post(d, m, id),
            Body::Receipt { person, marks } => {
                for (m, level) in marks {
                    if self.messages[m].author == self.world.devices[d].person
                        && self.devices[d].disk.rows.contains_key(&m)
                    {
                        self.receipt(d, m, person, level, id);
                    }
                }
            }
            Body::React {
                message,
                person,
                reaction,
            } => self.reacted(d, message, person, &reaction, id),
            Body::Edit {
                message,
                fixture,
                revision,
            } => self.edited(d, message, &fixture, revision, id),
            Body::Call { call, signal, from } => self.on_signal(d, call, signal, from, id),
            Body::Transcript(_) | Body::Keys { .. } | Body::Retire { .. } => {}
        }
        if let Some((_, _, hit)) = self.fault(Hook::AfterLocalSave, d, &[label], id) {
            self.crash(d, hit);
            return false;
        }
        if self.mine(d, g).is_none() {
            self.end_sync(d, id);
            return false;
        }
        true
    }

    /// One's own post, at the slot it was signed for: now it is Sent.
    fn read_back(&mut self, d: usize, p: usize, seq: u64, cause: u64) {
        let Some(i) = self.devices[d]
            .disk
            .posts
            .iter()
            .position(|x| x.packet == p)
        else {
            return;
        };
        let post = self.devices[d].disk.posts.remove(i);
        let label = self.packets[p].label.clone();
        let id = self.see_at(Kind::Accepted, d, &[cause], |e| {
            e.item = Some(label);
            e.n = Some(post.attempts);
            e.seq = Some(seq);
        });
        if let Body::Message(m) = self.packets[p].body {
            if let Some(o) = self.devices[d]
                .disk
                .rows
                .get_mut(&m)
                .and_then(|r| r.outgoing.as_mut())
            {
                o.accepted();
            }
            self.settle(d, m, &[id]);
        }
    }

    /// Whether the device can check a change: its author has it, someone removed needs nothing
    /// more, and everyone else needs what the author sends each of them with it.
    fn may_follow(&mut self, d: usize, g: usize, packet: &Packet, cause: u64) -> bool {
        let ready = packet.from == d
            || !packet.members.leaves.contains(&d)
            || self.devices[d]
                .disk
                .keys
                .contains(&(g, packet.epoch, packet.from));
        if ready {
            return true;
        }
        let alias = self.world.groups[g].alias.clone();
        let said = self.devices[d]
            .disk
            .groups
            .get_mut(&g)
            .is_none_or(|m| std::mem::replace(&mut m.waits_keys, true));
        if !said {
            self.see_at(Kind::AwaitsKeys, d, &[cause], |e| {
                e.chat = Some(alias);
                e.n = Some(packet.epoch);
            });
        }
        false
    }

    /// Whether a look should connect for the keys of a change (`private_keys_missing`).
    pub(crate) fn lacks_keys(&self, d: usize) -> bool {
        let mut groups = self.devices[d].disk.groups.values();
        groups.any(|m| m.active && m.gap.is_none() && m.waits_keys && m.fetches < FETCHES)
    }

    /// The look connected for them (`private_keys_fetched`).
    pub(crate) fn keys_fetched(&mut self, d: usize) {
        for m in self.devices[d].disk.groups.values_mut() {
            m.fetches += u32::from(m.waits_keys);
        }
    }

    /// Moves to the epoch a verified change makes.
    fn follow(&mut self, d: usize, g: usize, packet: &Packet, cause: u64) {
        let now = packet.members.clone();
        let before = self
            .mine(d, g)
            .map(|m| m.leaves.clone())
            .unwrap_or_default();
        self.learn_group(d, g, &now, packet.epoch, cause);
        // Those of a change that lost its place are worthless.
        let keys = &mut self.devices[d].disk.keys;
        keys.retain(|(x, epoch, _)| *x != g || *epoch > packet.epoch);
        if let Some(m) = self.devices[d].disk.groups.get_mut(&g) {
            m.waits_keys = false;
            m.fetches = 0;
            m.active = now.leaves.contains(&d);
        }
        // A call's room is for the members it began with.
        let call = self.devices[d].live.as_ref().map(|l| l.call);
        #[cfg(feature = "planted-defects")]
        let call = call.filter(|_| !self.has(crate::engine::Defect::KeepsOldRooms));
        if call.is_some_and(|c| self.calls[c].chat == Chat::Group(g)) {
            self.end(d, "members_changed", cause);
        }
        if !now.leaves.contains(&d) {
            // `departed`: nothing more goes from here.
            while let Some(i) = self.devices[d].disk.posts.iter().position(|x| x.group == g) {
                self.drop_post(d, i, "not_a_member", cause);
            }
            return;
        }
        if packet.from != d {
            return;
        }
        let made = self.devices[d].disk.change.take();
        let late = made
            .and_then(|c| c.told)
            .is_none_or(|t| self.now.saturating_sub(t.at) > INVITE_FRESH_MS);
        if late {
            // Who is new may have stopped looking, so they are told again.
            let before = Leaves {
                leaves: before,
                ..Leaves::default()
            };
            self.hand_out(d, g, &before, packet, !self.changes_first(), cause);
        }
        self.next_change(d, cause);
    }

    #[cfg_attr(
        not(feature = "planted-defects"),
        allow(clippy::unused_self, reason = "a planted defect reads it")
    )]
    fn changes_first(&self) -> bool {
        #[cfg(feature = "planted-defects")]
        return self.has(crate::engine::Defect::ChangesFirst);
        #[cfg(not(feature = "planted-defects"))]
        false
    }

    fn invited(&self, d: usize, g: usize) -> bool {
        self.devices[d].disk.invites.contains_key(&g)
    }

    fn invitation(&self, d: usize, g: usize) -> Option<&Packet> {
        let i = self.devices[d].disk.invites.get(&g)?;
        Some(&self.packets[i.packet])
    }

    /// Whether it was invited a moment ago, and looks for the change.
    pub(crate) fn invited_lately(&self, d: usize) -> bool {
        let invites = &self.devices[d].disk.invites;
        invites
            .values()
            .any(|i| self.now.saturating_sub(i.at) <= INVITE_FRESH_MS)
    }

    /// Looks for the change an invitation is for: the slot after it can be read with the keys the
    /// change makes.
    fn look_after(&mut self, d: usize, g: usize, cause: u64) {
        let Some((epoch, slot)) = self.invitation(d, g).map(|p| (p.epoch, p.position)) else {
            self.end_sync(d, cause);
            return;
        };
        let wire = rpc::record(group_id(g), epoch, slot + 1, &access(g, epoch));
        self.write(d, Stage::After, wire, cause);
    }

    /// The change is a moment behind the invitation. Later, a connection or a wake-up looks.
    fn look_again(&mut self, d: usize, g: usize) {
        let dev = &self.devices[d];
        if dev.app == App::Running && self.invited_lately(d) && !dev.polls.contains(&g) {
            let life = dev.life;
            self.devices[d].polls.insert(g);
            self.after(
                INVITE_LOOK_MS,
                Task::Poll {
                    device: d,
                    life,
                    group: g,
                },
            );
        }
    }

    /// The change was made: the device is in the group, from the entry after it.
    fn join(&mut self, d: usize, g: usize, cause: u64) {
        let Some(packet) = self.invitation(d, g).cloned() else {
            self.end_sync(d, cause);
            return;
        };
        // The keys of an epoch belong to one change. Here they are a label, so this says which.
        let slot = self.server.groups[g].slots.get(&packet.position);
        let same = slot.is_some_and(|s| {
            let made = &self.packets[s.packet];
            matches!(made.body, Body::Commit)
                && (made.from, made.epoch) == (packet.from, packet.epoch)
                && made.members == packet.members
        });
        self.devices[d].disk.invites.remove(&g);
        if !same {
            self.end_sync(d, cause);
            return;
        }
        let now = self.now;
        self.learn_group(d, g, &packet.members, packet.epoch, cause);
        if let Some(m) = self.devices[d].disk.groups.get_mut(&g) {
            m.seq = packet.position;
            m.active = true;
            m.gap = None;
            m.known_at = now;
        }
        self.read_slot(d);
    }

    /// The sealed packet for a change that is about to be made: a welcome to who is new, keys to
    /// the rest.
    pub(crate) fn take_keys(&mut self, d: usize, g: usize, p: usize, cause: u64) {
        let packet = self.packets[p].clone();
        if !packet.members.leaves.contains(&d) {
            return;
        }
        let known = self.devices[d].disk.groups.get(&g);
        if known.is_some_and(|m| m.epoch >= packet.epoch) {
            return;
        }
        // With entries gone, only an invitation goes on: the keys of a change can't be checked.
        let lost = known.is_some_and(|m| m.active && m.gap == Some(Gap::Certain));
        let welcome = matches!(packet.body, Body::Keys { welcome: true, .. });
        if lost && !welcome {
            return;
        }
        if known.is_some_and(|m| m.active) && !lost {
            self.devices[d]
                .disk
                .keys
                .insert((g, packet.epoch, packet.from));
        } else {
            // New here, or back. The change may never be made, so the log is asked first.
            let at = self.now;
            let invite = Invite { packet: p, at };
            self.devices[d].disk.invites.insert(g, invite);
        }
        if self.devices[d].pass {
            self.look(d, g, cause);
        } else {
            self.poll_later(d, g);
        }
    }

    fn take_post(&mut self, d: usize, m: usize, cause: u64) {
        let known = self.devices[d].disk.rows.contains_key(&m);
        let label = self.messages[m].alias.clone();
        if known {
            let id = self.see_at(Kind::CopyDropped, d, &[cause], |e| e.item = Some(label));
            self.shown_again(d, m, id);
            return;
        }
        self.keep_message(d, m, cause);
    }

    /// Above 32 people a group sends no receipts.
    pub(crate) fn sends_receipts(&self, d: usize, g: usize) -> bool {
        self.mine(d, g)
            .is_some_and(|m| m.people.len() <= receipts::LARGE_GROUP)
    }

    // ------------------------------------------------------------ the log service

    /// `Registry::private_rpc` for the operations a conversation uses.
    pub(crate) fn on_log(&mut self, r: usize, wire: &[u8], cause: u64) {
        let Some(frame) = rpc::Frame::parse(wire) else {
            self.log_answer(r, 400, Bytes::new(), cause);
            return;
        };
        let Some(g) = group_of(frame.target).filter(|g| *g < self.server.groups.len()) else {
            self.log_answer(r, 404, Bytes::new(), cause);
            return;
        };
        let mut b = frame.payload;
        match frame.kind {
            rpc::RECORD => {
                let (Some(epoch), Some(seq)) = (number(&mut b), number(&mut b)) else {
                    return;
                };
                self.serve_slot(r, g, (epoch, seq), b, cause);
            }
            rpc::HEAD => {
                let epoch = self.server.groups[g].epoch;
                let (status, body) = if !self.server.store_up {
                    (503, Bytes::new())
                } else if b == access(g, epoch) {
                    (200, epoch.to_be_bytes().repeat(2).into())
                } else {
                    (204, Bytes::new())
                };
                self.log_answer(r, status, body, cause);
            }
            rpc::WAKE => {
                let Some(epoch) = number(&mut b) else {
                    return;
                };
                let from = self.requests[r].device;
                let now = self.now;
                let log = &mut self.server.groups[g];
                let first = log.addresses.is_empty();
                let status = if !self.server.store_up {
                    503
                } else if log.epoch == epoch && b.starts_with(&access(g, epoch)) {
                    log.addresses.insert(from);
                    200
                } else {
                    409
                };
                if status == 200 && first {
                    self.server.groups[g].since = now;
                    let end = Task::AddressesEnd {
                        group: g,
                        since: now,
                    };
                    self.after(ADDRESSES_LAST_MS, end);
                }
                if status == 200 {
                    let alias = self.world.groups[g].alias.clone();
                    self.see(Kind::AddressKept, "log", &[cause], |e| {
                        e.chat = Some(alias);
                        e.n = Some(epoch);
                    });
                }
                self.log_answer(r, status, Bytes::new(), cause);
            }
            rpc::POST | rpc::ADD | rpc::MEMBERS => {
                let head = match frame.kind {
                    rpc::POST => POST_HEAD,
                    rpc::ADD => ADD_HEAD,
                    _ => MEMBERS_HEAD,
                };
                let (Some(epoch), Some(_rev), Some(after)) =
                    (number(&mut b), number(&mut b), number(&mut b))
                else {
                    return;
                };
                let Some(p) = b.get(head - 24..).and_then(packet_of) else {
                    return;
                };
                let what = if frame.kind != rpc::POST {
                    Entry::Change
                } else if frame.notifies() {
                    Entry::Notice
                } else {
                    Entry::Silent
                };
                self.append(r, g, (epoch, after), p, what, cause);
            }
            _ => self.log_answer(r, 400, Bytes::new(), cause),
        }
    }

    fn serve_slot(&mut self, r: usize, g: usize, at: (u64, u64), key: &[u8], cause: u64) {
        let (epoch, seq) = at;
        if !self.server.store_up {
            self.log_answer(r, 503, Bytes::new(), cause);
            return;
        }
        let old = self.now.saturating_sub(ms(MAX_ENVELOPE_AGE));
        let slot = self.server.groups[g]
            .slots
            .get(&seq)
            .filter(|s| s.epoch == epoch && key == access(g, s.epoch) && (s.at > old || old == 0));
        match slot.map(|s| (s.packet, s.event)) {
            Some((p, event)) => self.log_answer(r, 200, envelope(p), event),
            None => self.log_answer(r, 204, Bytes::new(), cause),
        }
    }

    /// Appends at exactly the next slot, or says the slot is taken.
    fn append(
        &mut self,
        r: usize,
        g: usize,
        (epoch, after): (u64, u64),
        p: usize,
        what: Entry,
        cause: u64,
    ) {
        let change = what == Entry::Change;
        let d = self.requests[r].device;
        let label = self.packets[p].label.clone();
        let refused = self.fault(
            Hook::BeforeStoreCommit,
            d,
            std::slice::from_ref(&label),
            cause,
        );
        if refused.is_some() || !self.server.store_up {
            let id = self.see(
                Kind::Rejected,
                "log",
                &[refused.map_or(cause, |x| x.2)],
                |e| e.outcome = Some("unavailable".into()),
            );
            self.log_answer(r, 503, Bytes::new(), id);
            return;
        }
        let (alias, seq) = (self.world.groups[g].alias.clone(), after + 1);
        let log = &self.server.groups[g];
        let done = if log.epoch == epoch && log.last == after {
            let id = self.see(Kind::Appended, "log", &[cause], |e| {
                e.chat = Some(alias);
                e.item = Some(label.clone());
                e.seq = Some(seq);
                e.n = Some(epoch);
            });
            let now = self.now;
            let log = &mut self.server.groups[g];
            log.last = seq;
            log.epoch += u64::from(change);
            log.slots.insert(
                seq,
                Slot {
                    packet: p,
                    epoch,
                    at: now,
                    event: id,
                },
            );
            if what != Entry::Silent && !self.forgets_addresses(change) {
                self.wake_group(g, id);
            }
            if change {
                // They were for the members before it: that was their last wake-up.
                self.server.groups[g].addresses.clear();
                self.changed(d, g, p, id);
            }
            for x in 0..self.devices.len() {
                if x != d {
                    self.poll_later(x, g);
                }
            }
            id
        } else if log.slots.get(&seq).is_some_and(|s| s.packet == p) {
            self.see(Kind::Replayed, "log", &[cause], |e| {
                e.item = Some(label.clone());
            })
        } else {
            let id = self.see(Kind::SlotTaken, "log", &[cause], |e| {
                e.chat = Some(alias);
                e.item = Some(label);
                e.seq = Some(seq);
            });
            self.log_answer(r, 409, Bytes::new(), id);
            return;
        };
        let lost = self.fault(Hook::BeforeSendReply, d, std::slice::from_ref(&label), done);
        if let Some((effect, _, hit)) = lost {
            if effect == Effect::DropAndDisconnect && self.devices[d].link.up {
                self.route_down(d, hit);
            }
            return;
        }
        self.log_answer(r, 200, Bytes::new(), done);
    }

    #[cfg_attr(
        not(feature = "planted-defects"),
        allow(clippy::unused_self, reason = "a planted defect reads it")
    )]
    fn forgets_addresses(&self, change: bool) -> bool {
        #[cfg(feature = "planted-defects")]
        return change && self.has(crate::engine::Defect::ForgetsAddresses);
        #[cfg(not(feature = "planted-defects"))]
        {
            let _ = change;
            false
        }
    }

    /// What a change was, for whoever watches: its author knows, the service doesn't.
    fn changed(&mut self, d: usize, g: usize, p: usize, cause: u64) {
        let now = self.packets[p].members.clone();
        let before = std::mem::replace(&mut self.rosters[g], now.clone());
        let add = now.leaves.len() > before.leaves.len();
        let person = now.people.symmetric_difference(&before.people).next();
        let device = now.leaves.symmetric_difference(&before.leaves).next();
        let who = person.map_or_else(
            || device.map(|x| self.world.devices[*x].alias.clone()),
            |p| Some(self.world.people[*p].alias.clone()),
        );
        let (alias, epoch) = (
            self.world.groups[g].alias.clone(),
            self.server.groups[g].epoch,
        );
        self.see_at(Kind::GroupChanged, d, &[cause], |e| {
            e.chat = Some(alias);
            e.device = who;
            e.n = Some(epoch);
            e.outcome = Some(if add { "added" } else { "removed" }.into());
        });
        self.retire_rooms(g, cause);
    }

    fn log_answer(&mut self, r: usize, status: u16, body: Bytes, cause: u64) {
        self.answer_with(r, Reply::Log(status, body), cause);
    }
}
