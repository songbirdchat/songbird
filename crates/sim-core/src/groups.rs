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

use crate::engine::settings::{NETWORK_RETRY_MS, POLL_MS, SYNC_ROUNDS};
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
}

impl Default for Log {
    fn default() -> Self {
        Self {
            epoch: 1,
            last: 0,
            slots: BTreeMap::new(),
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

/// A change of members on its way, durable until its entry is read back.
#[derive(Debug, Clone)]
pub(crate) struct Change {
    pub(crate) group: usize,
    op: Op,
    attempts: u64,
    packet: Option<usize>,
    cause: u64,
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
    Posting,
    Changing,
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
/// A post's: its position and a 64-byte signature.
const POST_HEAD: usize = 88;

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
        self.devices[d].disk.change = Some(Change {
            group,
            op,
            attempts: 0,
            packet: None,
            cause,
        });
        self.sync_group(d, group, cause);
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
        if self.devices[d].app != App::Running || self.mine(d, g).is_none() {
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
        if self.devices[d].pass {
            return;
        }
        let all: Vec<usize> = self.devices[d]
            .disk
            .groups
            .iter()
            .filter(|(_, m)| m.active)
            .map(|(g, _)| *g)
            .collect();
        for g in all {
            self.look(d, g, cause);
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
            || self.mine(d, g).is_none()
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
        let wait = 1 + self.timing.below(POLL_MS * turns);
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
        if self.mine(d, group).is_none() {
            return self.next_sync(d);
        }
        self.devices[d].sync = Some(Sync {
            group,
            rounds: 0,
            stage: Stage::Reading,
            written: false,
            cause,
        });
        self.read_slot(d);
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
            Stage::Reading => return None,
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
            (Stage::Reading, 204) => self.at_the_end(d, &s, cause),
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
                self.end_sync(d, cause);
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
                    self.end_sync(d, cause);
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
            let wire = rpc::post(group_id(g), epoch, epoch, seq, &[0; 64], &envelope(packet));
            self.write(d, Stage::Posting, wire, id);
            return;
        }
    }

    fn write(&mut self, d: usize, stage: Stage, wire: Vec<u8>, cause: u64) {
        if let Some(s) = self.devices[d].sync.as_mut() {
            s.stage = stage;
        }
        self.ask(d, None, Ask::Log(wire.into()), cause);
    }

    fn write_change(&mut self, d: usize, g: usize, now: &Leaves, epoch: u64, seq: u64) {
        let Some(mut c) = self.devices[d].disk.change.take() else {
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
        let stale = c.packet.is_some_and(|p| self.packets[p].epoch != epoch + 1);
        if stale || done {
            self.see_at(Kind::SendRefused, d, &[c.cause], |e| {
                e.item = Some(label);
                e.outcome = Some("changed_meanwhile".into());
            });
            self.end_sync(d, c.cause);
            return;
        }
        // Built on the slot before it: a post that takes the slot first means building it again.
        let packet = self.packets.len();
        self.packets.push(Packet {
            body: Body::Commit,
            from: d,
            label: label.clone(),
            chat: Chat::Group(g),
            epoch: epoch + 1,
            members: after,
            position: seq + 1,
        });
        c.packet = Some(packet);
        c.attempts += 1;
        let (attempts, first) = (c.attempts, c.cause);
        self.devices[d].disk.change = Some(c);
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
            || self.devices[d].disk.keys.contains(&(g, packet.epoch));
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

    /// Moves to the epoch a verified change makes.
    fn follow(&mut self, d: usize, g: usize, packet: &Packet, cause: u64) {
        let me = self.world.devices[d].person;
        let now = packet.members.clone();
        let before = self
            .mine(d, g)
            .map(|m| m.leaves.clone())
            .unwrap_or_default();
        self.learn_group(d, g, &now, packet.epoch, cause);
        self.devices[d].disk.keys.remove(&(g, packet.epoch));
        if let Some(m) = self.devices[d].disk.groups.get_mut(&g) {
            m.waits_keys = false;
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
        // The entry won: only now does each device get what it needs to follow, sealed to it.
        self.devices[d].disk.change = None;
        for p in &now.people {
            let theirs: BTreeSet<usize> = now
                .leaves
                .iter()
                .copied()
                .filter(|x| self.world.devices[*x].person == *p && *x != d)
                .collect();
            if theirs.is_empty() {
                continue;
            }
            let kind = if theirs.is_subset(&before) {
                "keys"
            } else {
                "welcome"
            };
            let who = self.world.people[*p].alias.clone();
            let target = if *p == me {
                Target::Own
            } else {
                Target::Person(*p)
            };
            self.enqueue_packet(
                d,
                Packet {
                    body: Body::Keys { group: g },
                    from: d,
                    label: format!("{}:{kind}:{who}", packet.label),
                    chat: Chat::Direct(*p),
                    epoch: packet.epoch,
                    members: now.clone(),
                    position: packet.position,
                },
                target,
                cause,
            );
        }
    }

    /// The sealed packet that goes with a change: a welcome to who is new, keys to the rest.
    pub(crate) fn take_keys(&mut self, d: usize, g: usize, packet: &Packet, cause: u64) {
        if !packet.members.leaves.contains(&d) {
            return;
        }
        let known = self.devices[d].disk.groups.get(&g);
        if known.is_some_and(|m| m.epoch >= packet.epoch) {
            return;
        }
        if known.is_some_and(|m| m.active) {
            self.devices[d].disk.keys.insert((g, packet.epoch));
        } else {
            // New here, or back: from the entry after the one that added it.
            self.learn_group(d, g, &packet.members, packet.epoch, cause);
            if let Some(m) = self.devices[d].disk.groups.get_mut(&g) {
                m.seq = packet.position;
                m.active = true;
            }
        }
        self.poll_later(d, g);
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
                self.append(r, g, (epoch, after), p, frame.kind != rpc::POST, cause);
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
    fn append(&mut self, r: usize, g: usize, at: (u64, u64), p: usize, change: bool, cause: u64) {
        let (epoch, after) = at;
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
            if change {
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
