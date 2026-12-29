//! Linked devices, and wake-ups.
//!
//! A person's main device signs the list of their devices; a sender encrypts for exactly the
//! devices on the list it knows. The sending service follows the signed lists a little later. A
//! send that names other devices than the service's list is stored for nobody: the sender reads
//! the list and sends the same thing again with the same key (`messenger::deliver`).
//!
//! A wake-up tells a phone whose app is put away to look (`session::pass`): it connects, takes in
//! what waits, reads its groups, sends its delivered receipts and goes. The service can't know
//! who is in a private group, so a device leaves a sealed address with each. A change of members
//! ends them all, with one last wake-up, and a phone leaves a new one when it has read the change.

use std::collections::BTreeSet;

use songbird_delivery_rules::handover::{BACK_WITHIN, LOOKS, came_during};
use songbird_proto::close::CloseCode;
use songbird_proto::control::DeviceMismatch;
use songbird_proto::frame::SendStatus;

use crate::engine::settings::{
    AFTER_KEYS_MS, KEYS_MS, KEYS_RETRY_MS, PASS_BUDGET_MS, PASS_QUIET_MS, PUSH_KEPT_MS, PUSH_MS,
    PUSH_WINDOW_MS,
};
use crate::engine::{
    App, Ask, Body, Chat, Engine, Left, Reply, Target, Task, device_id, device_of, ms,
};
use crate::event::Kind;
use crate::groups::Op;

/// How often a send is tried again at once after the service named other devices.
const MISMATCH_RETRIES: u8 = 3;

impl Engine {
    /// A person's devices as device `d` knows them.
    pub(crate) fn listed(&self, d: usize, person: usize) -> BTreeSet<usize> {
        self.devices[d]
            .disk
            .lists
            .get(&person)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn published(&self, person: usize) -> BTreeSet<usize> {
        self.world.people[person].devices.iter().copied().collect()
    }

    pub(crate) fn is_linked(&self, d: usize) -> bool {
        self.world.people[self.world.devices[d].person]
            .devices
            .contains(&d)
    }

    /// The person's main device signs a list with `device` on it, or without.
    pub(crate) fn sign_list(&mut self, by: usize, device: usize, add: bool, cause: u64) {
        self.ask(by, None, Ask::Sign { device, add }, cause);
    }

    pub(crate) fn on_sign(&mut self, r: usize, device: usize, add: bool, cause: u64) {
        let by = self.requests[r].device;
        let person = self.world.devices[device].person;
        if !self.server.store_up || self.is_linked(device) == add {
            self.answer_with(r, Reply::Done(false), cause);
            return;
        }
        let list = &mut self.world.people[person].devices;
        if add {
            list.push(device);
        } else {
            list.retain(|x| *x != device);
            self.devices[device].removed = true;
        }
        self.server.versions[person] += 1;
        let version = self.server.versions[person];
        let alias = self.world.devices[device].alias.clone();
        let id = self.see_at(Kind::ListSigned, by, &[cause], |e| {
            e.device = Some(alias);
            e.n = Some(version);
            e.outcome = Some(if add { "linked" } else { "removed" }.into());
        });
        let lag = self.server.lag;
        self.after(lag, Task::List { person, cause: id });
        if add {
            // The new device starts with the lists, and no keys of its own out yet.
            let lists = (0..self.world.people.len())
                .map(|p| (p, self.published(p)))
                .collect();
            let dev = &mut self.devices[device];
            dev.disk.lists = lists;
            dev.app = App::Running;
            self.see_at(Kind::Started, device, &[id], |_| {});
            self.new_client(device, id);
            self.after(KEYS_MS, Task::Keys { device, cause: id });
        }
        self.answer_with(r, Reply::Done(true), id);
    }

    /// The sending service has caught up with a person's list.
    pub(crate) fn on_list(&mut self, person: usize, cause: u64) {
        let now = self.published(person);
        let before = std::mem::replace(&mut self.server.lists[person], now.clone());
        let (who, n) = (
            self.world.people[person].alias.clone(),
            u64::try_from(now.len()).unwrap_or(0),
        );
        let id = self.see(Kind::ListInForce, "delivery", &[cause], |e| {
            e.device = Some(who);
            e.n = Some(n);
        });
        for d in before.difference(&now).copied().collect::<Vec<_>>() {
            self.server.boxes[d].entries.clear();
            // Without a connection, the device learns it the next time it asks for one.
            if let Some(conn) = self.server.sessions.get(&d).map(|s| s.conn) {
                let hears = self.devices[d].conn == Some(conn);
                self.close_with(d, CloseCode::DeviceRemoved, id);
                if hears {
                    self.sign_out(d, id);
                }
            }
        }
    }

    /// The device has learned that it was removed: it clears its account and stops.
    pub(crate) fn sign_out(&mut self, d: usize, cause: u64) {
        if self.devices[d].gone {
            return;
        }
        self.devices[d].gone = true;
        self.see_at(Kind::SignedOut, d, &[cause], |_| {});
        if let Some(c) = self.devices[d].conn.take() {
            self.close_client(c, cause);
        }
        self.stop_app(d, App::Stopped, cause);
    }

    pub(crate) fn on_keys(&mut self, device: usize, cause: u64) {
        self.server.keys[device] = true;
        self.see_at(Kind::KeysPublished, device, &[cause], |_| {});
    }

    /// After a list was signed: the signer knows it, and a removed device leaves its groups.
    pub(crate) fn on_signed(&mut self, by: usize, device: usize, add: bool, cause: u64) {
        let person = self.world.devices[device].person;
        let list = self.published(person);
        self.devices[by].disk.lists.insert(person, list);
        if add {
            return;
        }
        for g in 0..self.world.groups.len() {
            if !self.rosters[g].leaves.contains(&device) {
                continue;
            }
            let owner = self.world.groups[g].members.first().copied();
            if owner == Some(person) {
                self.change(by, g, Op::DropDevice(device), cause);
            } else if let Some(owner) = owner {
                // Only an admin can take a device out: the owner's devices are told.
                let label = format!("{}:retire", self.world.devices[device].alias);
                self.enqueue(
                    by,
                    Body::Retire { group: g, device },
                    label,
                    Chat::Direct(owner),
                    Target::Person(owner),
                    true,
                    cause,
                );
            }
        }
    }

    /// Which devices a send leaves out or names too many of, against the service's list.
    pub(crate) fn mismatch(&self, from: usize, named: &[usize]) -> Option<SendStatus> {
        #[cfg(feature = "planted-defects")]
        if self.has(crate::engine::Defect::TakesOldLists) {
            return None;
        }
        let person = self.world.devices[*named.first()?].person;
        let mut want = self.server.lists[person].clone();
        want.remove(&from);
        let named: BTreeSet<usize> = named.iter().copied().collect();
        let ids = |a: &BTreeSet<usize>, b: &BTreeSet<usize>| -> Vec<Vec<u8>> {
            a.difference(b)
                .map(|x| device_id(*x).as_bytes().to_vec())
                .collect()
        };
        let m = DeviceMismatch {
            missing: ids(&want, &named),
            extra: ids(&named, &want),
            stale: Vec::new(),
        };
        (!m.missing.is_empty() || !m.extra.is_empty()).then_some(SendStatus::DeviceMismatch(m))
    }

    /// The service named other devices: read the current list.
    pub(crate) fn refresh_list(&mut self, d: usize, n: u64, m: &DeviceMismatch, cause: u64) {
        let device = m
            .missing
            .iter()
            .chain(&m.extra)
            .filter_map(|x| <[u8; 16]>::try_from(x.as_slice()).ok())
            .find_map(|x| device_of(&songbird_types::DeviceId::from_bytes(x)));
        let Some(person) = device.map(|x| self.world.devices[x].person) else {
            self.give_up(d, n, "failed", cause);
            return;
        };
        let extra = m
            .extra
            .iter()
            .filter_map(|x| <[u8; 16]>::try_from(x.as_slice()).ok())
            .filter_map(|x| device_of(&songbird_types::DeviceId::from_bytes(x)))
            .collect();
        self.ask(d, Some(n), Ask::List { person, extra }, cause);
    }

    pub(crate) fn on_list_read(
        &mut self,
        d: usize,
        n: Option<u64>,
        person: usize,
        extra: &BTreeSet<usize>,
        cause: u64,
    ) {
        let list = self.published(person);
        let still = !extra.is_empty() && extra.iter().all(|x| list.contains(x));
        self.devices[d].disk.lists.insert(person, list.clone());
        let who = self.world.people[person].alias.clone();
        let id = self.see_at(Kind::ListRead, d, &[cause], |e| {
            e.device = Some(who);
            e.n = Some(u64::try_from(list.len()).unwrap_or(0));
        });
        let Some(n) = n else {
            return;
        };
        let tries = self.devices[d].disk.outbox.get_mut(&n).map(|e| {
            e.tries += 1;
            e.tries
        });
        if still {
            // The list still names them: the service is behind it, not this device.
            self.left_waiting(d, n, KEYS_RETRY_MS);
        } else if tries.is_some_and(|t| t > MISMATCH_RETRIES) {
            self.give_up(d, n, "failed", id);
        }
        self.pump(d, id);
    }

    // ------------------------------------------------------------ wake-ups

    /// The push service sends a device a wake-up. `false`: not now but at the end of the window.
    pub(crate) fn wake(&mut self, d: usize, ring: bool, cause: u64) -> bool {
        // An app that runs shows its own notices, so a push changes nothing there. The model
        // leaves those out.
        let dev = &self.devices[d];
        let closed = dev.app == App::Suspended || dev.pass;
        let woken = self.world.devices[d].platform.is_woken_by_push();
        if !(self.server.push_up && closed && woken) {
            return true;
        }
        let last = self.server.woken.get(&d).copied();
        if !ring && last.is_some_and(|t| self.now.saturating_sub(t) < PUSH_WINDOW_MS) {
            // One more at the end of the window, if anything still waits then.
            let due = last.unwrap_or(0) + PUSH_WINDOW_MS;
            if self.server.late.insert(d) {
                self.at(due, Task::LatePush { device: d });
            }
            return false;
        }
        let now = self.now;
        self.server.woken.insert(d, now);
        let id = self.serve(Kind::PushSent, d, &[cause], |_| {});
        self.server.kept.insert(d, now);
        if self.devices[d].link.up {
            self.hand_over(d, id);
        }
        true
    }

    /// What Apple or Google have for the phone reaches it: one push, however many there were.
    pub(crate) fn hand_over(&mut self, d: usize, cause: u64) {
        let kept = self.server.kept.remove(&d);
        if kept.is_some_and(|at| self.now.saturating_sub(at) < PUSH_KEPT_MS) {
            self.after(PUSH_MS, Task::Push { device: d, cause });
        }
    }

    pub(crate) fn on_late_push(&mut self, d: usize) {
        self.server.late.remove(&d);
        let group = self.server.late_groups.remove(&d);
        let waiting =
            !self.server.boxes[d].entries.is_empty() && !self.server.sessions.contains_key(&d);
        if group || waiting {
            self.wake(d, false, 0);
        }
    }

    /// A connection ended: mail that came during it and wasn't confirmed may have reached an app
    /// that was closing. The service looks again in a moment.
    pub(crate) fn handed_over(&mut self, d: usize, acked: u64, since: u64) {
        #[cfg(feature = "planted-defects")]
        if self.has(crate::engine::Defect::ForgetsClosing) {
            return;
        }
        let left = Left {
            acked,
            since,
            looks: LOOKS,
            stops: self.server.stops,
        };
        if self.unconfirmed(d, left).is_some() {
            self.after(ms(BACK_WITHIN), Task::Handover { device: d, left });
        }
    }

    /// The first mail that came during that connection, is something people see, and is still
    /// there.
    fn unconfirmed(&self, d: usize, left: Left) -> Option<u64> {
        let mut mail = self.server.boxes[d].entries.iter();
        mail.find(|s| {
            s.seq > left.acked
                && matches!(self.packets[s.packet].body, Body::Message(_))
                && came_during(s.at, left.since)
        })
        .map(|s| s.seq)
    }

    pub(crate) fn on_handover(&mut self, d: usize, left: Left) {
        if left.stops != self.server.stops {
            return;
        }
        if self.server.store_up {
            let Some(seq) = self.unconfirmed(d, left) else {
                return;
            };
            if !self.server.sessions.contains_key(&d) {
                self.wake(d, false, 0);
                return;
            }
            // It is back: its session hands the mail over once more, and the app drops a copy.
            self.route(&[d], &[seq], 0);
        }
        if left.looks > 1 {
            let left = Left {
                looks: left.looks - 1,
                ..left
            };
            self.after(ms(BACK_WITHIN), Task::Handover { device: d, left });
        }
    }

    /// The phone gave the closed app a moment by itself (`Core::look`): it reads its groups and
    /// leaves its address where it owes one. It sends nothing else, and connects only for the keys
    /// of a change that it lacks ([`Self::on_pass_end`]).
    pub(crate) fn look_by_itself(&mut self, d: usize, cause: u64) {
        let dev = &mut self.devices[d];
        dev.app = App::Running;
        dev.life += 1;
        dev.pass = true;
        dev.looking = true;
        dev.errand = false;
        dev.woken_at = self.now;
        let id = self.see_at(Kind::Looked, d, &[cause], |_| {});
        self.sync_all(d, id);
        self.pass_on(d);
    }

    /// The phone woke: one pass.
    pub(crate) fn on_push(&mut self, d: usize, cause: u64) {
        if self.devices[d].pass {
            if self.devices[d].live.is_some() && self.devices[d].connected {
                // A call keeps the app running: it reads its groups itself (`Core::woken`).
                self.sync_all(d, cause);
            } else {
                self.devices[d].woken_again = true;
            }
            return;
        }
        if self.devices[d].app != App::Suspended || !self.devices[d].link.up {
            return;
        }
        self.devices[d].app = App::Running;
        self.devices[d].pass = true;
        self.devices[d].woken_at = self.now;
        self.see_at(Kind::Woken, d, &[cause], |_| {});
        self.new_client(d, cause);
        self.pass_on(d);
    }

    /// The pass lasts until nothing has come for a moment.
    pub(crate) fn pass_on(&mut self, d: usize) {
        if !self.devices[d].pass {
            return;
        }
        self.devices[d].heard_at = self.now;
        let life = self.devices[d].life;
        self.after(PASS_QUIET_MS, Task::PassEnd { device: d, life });
    }

    pub(crate) fn on_pass_end(&mut self, d: usize) {
        let dev = &self.devices[d];
        if !dev.pass || self.now < dev.heard_at + PASS_QUIET_MS {
            return;
        }
        let reads = dev.request.is_some() || dev.sync.is_some() || !dev.syncs.is_empty();
        if dev.looking
            && !dev.errand
            && !reads
            && self.now < dev.woken_at + PASS_BUDGET_MS - AFTER_KEYS_MS
            && self.lacks_keys(d)
        {
            // Once it has read on, it leaves its address as after any read.
            self.devices[d].errand = true;
            self.devices[d].registers.clear();
            self.new_client(d, 0);
            self.pass_on(d);
            return;
        }
        let connects = if dev.looking {
            dev.errand && !dev.connected
        } else {
            !dev.connected || dev.receipts_waiting()
        };
        let busy = connects || reads;
        // It stays to leave its address or to see that it was added, for as long as it is given.
        let registers = (!dev.registers.is_empty() || self.invited_lately(d))
            && self.now < dev.woken_at + PASS_BUDGET_MS - PASS_QUIET_MS;
        // It waits for its connection as long as it is given (`pass::until_quiet`).
        let patience = if dev.looking || !dev.connected {
            dev.woken_at + PASS_BUDGET_MS
        } else {
            dev.heard_at + 6 * PASS_QUIET_MS
        };
        let time_is_up = dev.leaves_by.is_some_and(|t| self.now >= t);
        // A phone that rings stays awake for it.
        if (!time_is_up && ((busy && self.now < patience) || registers)) || dev.live.is_some() {
            let life = dev.life;
            self.after(PASS_QUIET_MS / 2, Task::PassEnd { device: d, life });
            return;
        }
        let again = self.devices[d].woken_again;
        self.devices[d].pass = false;
        self.put_away(d, 0);
        if again {
            self.on_push(d, 0);
        }
    }
}
