//! Walks a history once and tests every property as it goes.

use std::collections::{BTreeMap, BTreeSet};

use songbird_sim_core::{Event, Kind, RunEnd, World};

use crate::{Counts, Finding, Tally};

/// A property's identity and meaning.
#[derive(Debug, Clone, Copy)]
pub struct Invariant {
    /// Its ID in reports.
    pub id: &'static str,
    /// What it says.
    pub says: &'static str,
}

macro_rules! invariants {
    ($($konst:ident = $id:literal, $says:literal;)*) => {
        $(pub(crate) const $konst: &str = $id;)*
        /// Every property the checker knows.
        pub const INVARIANTS: &[Invariant] = &[$(Invariant { id: $id, says: $says },)*];
    };
}

invariants! {
    STORE_FIRST = "store-first", "No device reads an acceptance before the store committed that message.";
    SLOT = "one-entry-per-slot", "A group's log takes one entry at each number, and one after another.";
    LOG_ORDER = "log-in-order", "A device applies a group's log entry by entry, skipping none.";
    WIDER = "no-wider-audience", "A group message never reaches someone who joined after it was written, unless its author said so.";
    LISTED = "only-listed-devices", "A direct message is stored for exactly the devices on the list in force for its recipient.";
    FILE = "only-whole-files-open", "A file is shown only when every part was stored and nothing of it was altered.";
    RING = "no-stale-ring", "A device rings only within two minutes of the call, and never for an offer the service had thrown away.";
    ONE_CALL = "one-call-at-a-time", "A device is in one call at most.";
    ROOM = "media-only-in-the-room", "Sound and pictures flow only between devices the room let in, and only for members of the group as it was when the call began.";
    ACK_SAVED = "ack-saved", "An acknowledgement covers only envelopes the device had already saved or let go.";
    ACK_SENT = "ack-within-sent", "An acknowledgement never reaches past what the session sent.";
    SEQ = "seq-without-gaps", "Each device's envelopes are numbered one after another.";
    ORDER = "saved-in-order", "Within one client's life a device saves envelopes in rising order.";
    ONE_COPY = "one-copy", "A message appears at most once on a device, whatever is sent again.";
    AUDIENCE = "right-audience", "A direct message is stored for exactly the devices of the other person; a group's entry is read only by devices of its members at that epoch.";
    SHOWN = "shown-to-members", "A message appears only on a device it was stored for, or was written on.";
    HONEST = "honest-status", "Delivered means a device of every waiting person saved it; read means one of them opened it.";
    FORWARD = "status-forward", "A message the server took never goes back to sending or failed.";
    READ_OFF = "read-receipts-off", "Nobody with read receipts off sends one, or is shown one.";
    EPOCH = "one-change-per-epoch", "Each accepted group change moves the group forward by one epoch.";
    WINDOW = "bounded-in-flight", "No more than 256 envelopes are sent and unacknowledged on a connection.";
    SILENT_GAP = "no-silent-gap", "A device that can't read a group's next entry because it was thrown away says so, and only then.";
    WOKEN = "closed-phone-woken", "A phone whose app is put away is woken for every message to it and to its groups, whatever happened to their members and even as it closes, and has it.";
    RETENTION = "retention", "Nothing older than 30 days is delivered.";
    NEWEST = "newest-connection-wins", "A connection a device made earlier never takes over from one it made later.";
    PROGRESS = "progress", "Once what it needs is healthy, every device gets everything stored for it within the budget.";
}

const RING_MS: u64 = 120_000;
/// How long someone who left a group may still be on their way out of its call.
const LEAVE_MS: u64 = 5_000;
/// What reached a group's log this shortly before a run's time was up isn't late.
const MOMENT_MS: u64 = 5_000;
const RETENTION_MS: u64 = 30 * 24 * 3_600 * 1_000;
const MAX_IN_FLIGHT: u64 = 256;
/// Findings kept per property; the tally counts them all.
const KEEP: usize = 8;

type Members = BTreeSet<String>;

#[derive(Debug, Clone)]
struct Sent {
    author: String,
    chat: String,
    /// The members the author's device knew then: whose receipts its status waits for.
    waits_for: Members,
    /// A group's devices then: who it was written to.
    written_to: Members,
    /// Who it was stored for, once it was: only they can ever have it.
    stored_for: Members,
    /// The slot and epoch of a group message, once it has one.
    slot: Option<(u64, u64)>,
}

/// A group's log, as it was written.
/// A call.
#[derive(Debug, Clone, Default)]
struct CallState {
    chat: String,
    started: u64,
    /// The epoch of a group's call, once someone is in its room.
    epoch: Option<u64>,
    /// Devices in the room.
    inside: BTreeSet<String>,
    /// Those of them who left the group, and when.
    leaving: BTreeMap<String, u64>,
    closed: bool,
}

/// A file.
#[derive(Debug, Clone, Default)]
struct FileState {
    parts: BTreeSet<u64>,
    of: u64,
    altered: bool,
}

#[derive(Debug, Clone, Default)]
struct LogState {
    last: u64,
    /// Slot to (label, when, event).
    entries: BTreeMap<u64, (String, u64, u64)>,
}

#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts about a device, each named"
)]
#[derive(Debug, Clone, Default)]
struct DeviceState {
    /// `seq` to (label, stored at, event).
    queued: BTreeMap<u64, (String, u64, u64)>,
    /// What had been stored for it when it was removed.
    had: BTreeSet<String>,
    /// `seq` to when the service throws it away, when it was asked to.
    lasts: BTreeMap<u64, u64>,
    /// Taken off its person's list. It may not know, and may still read a group's log, which
    /// asks nobody who they are, until the group changes its keys.
    removed: bool,
    /// The call it is in, or that rings.
    call: Option<String>,
    last_queued: u64,
    /// Handled: saved, a known copy, or let go.
    handled: BTreeSet<u64>,
    last_saved: u64,
    session_sent: u64,
    session_acked: u64,
    in_session: bool,
    /// The dialling that led to the session: later ones have higher numbers.
    dialled: u64,
    signal: bool,
    running: bool,
    reading: bool,
    connected: bool,
    /// Awake for a push.
    woken: bool,
    /// Put away while it was connected, and when. Its signal stayed since.
    away: Option<u64>,
    /// When its connection began, and that moment for the one it was put away with.
    joined: u64,
    mail_since: u64,
    /// Group alias to the newest epoch it knows.
    epochs: BTreeMap<String, u64>,
    /// Group alias to the last slot it applied; absent once it is out.
    cursors: BTreeMap<String, u64>,
    /// Groups whose chat says that messages are missing.
    missed: BTreeSet<String>,
}

#[derive(Debug)]
pub(crate) struct History<'a> {
    world: &'a World,
    pub(crate) counts: Counts,
    tallies: BTreeMap<&'static str, (u64, u64)>,
    pub(crate) findings: Vec<Finding>,
    devices: BTreeMap<String, DeviceState>,
    /// Group alias to the devices in it at each epoch, from 1.
    rosters: BTreeMap<String, Vec<Members>>,
    /// Person alias to their devices on the signed list, and on the one in force.
    signed: BTreeMap<String, Members>,
    lists: BTreeMap<String, Members>,
    calls: BTreeMap<String, CallState>,
    files: BTreeMap<String, FileState>,
    sent: BTreeMap<String, Sent>,
    stored: BTreeMap<String, u64>,
    /// (item, device) to events that showed it.
    shown: BTreeMap<(String, String), Vec<u64>>,
    /// (item, person) who opened the chat after it was shown to them.
    opened: BTreeSet<(String, String)>,
    status: BTreeMap<(String, String), String>,
    logs: BTreeMap<String, LogState>,
    /// (item, device) a log entry was applied for.
    applied: BTreeSet<(String, String)>,
    /// Group messages whose author hasn't answered yet.
    held: BTreeSet<String>,
    read_off: BTreeSet<String>,
    /// The audience of the commit being stored: devices still to be queued, and its event.
    due: Option<(String, u64, BTreeSet<String>)>,
    /// When a service last went down, or a fault last fired.
    troubled: Option<u64>,
    /// The latest event's time.
    now: u64,
    pub(crate) services_up: BTreeMap<String, bool>,
    pub(crate) armed: Vec<(u64, Option<String>)>,
    /// What caused each fault that fired, the arming included.
    fired: BTreeSet<u64>,
}

fn people(devices: &Members) -> Members {
    devices.iter().map(|d| person_of(d).to_owned()).collect()
}

fn person_of(device: &str) -> &str {
    device.split_once('.').map_or(device, |(p, _)| p)
}

impl<'a> History<'a> {
    pub(crate) fn new(world: &'a World) -> Self {
        let devices = world
            .devices
            .iter()
            .map(|d| {
                let me = person_of(&d.alias);
                let s = DeviceState {
                    in_session: !d.spare,
                    connected: !d.spare,
                    signal: true,
                    running: !d.spare,
                    reading: true,
                    epochs: world
                        .groups
                        .iter()
                        .filter(|g| {
                            !d.spare
                                && g.members
                                    .iter()
                                    .any(|m| world.people.get(*m).is_some_and(|p| p.alias == me))
                        })
                        .map(|g| (g.alias.clone(), 1))
                        .collect(),
                    ..DeviceState::default()
                };
                let cursors = s.epochs.keys().map(|g| (g.clone(), 0)).collect();
                let s = DeviceState { cursors, ..s };
                (d.alias.clone(), s)
            })
            .collect();
        let lists: BTreeMap<String, Members> = world
            .people
            .iter()
            .map(|p| {
                let of = |d: &&songbird_sim_core::world::DeviceSpec| {
                    !d.spare && person_of(&d.alias) == p.alias
                };
                let theirs = world.devices.iter().filter(of).map(|d| d.alias.clone());
                (p.alias.clone(), theirs.collect())
            })
            .collect();
        let rosters = world
            .groups
            .iter()
            .map(|g| {
                let m: Members = g
                    .members
                    .iter()
                    .filter_map(|m| lists.get(&world.people.get(*m)?.alias))
                    .flatten()
                    .cloned()
                    .collect();
                (g.alias.clone(), vec![m])
            })
            .collect();
        let logs = world
            .groups
            .iter()
            .map(|g| (g.alias.clone(), LogState::default()))
            .collect();
        Self {
            world,
            signed: lists.clone(),
            lists,
            calls: BTreeMap::new(),
            files: BTreeMap::new(),
            logs,
            applied: BTreeSet::new(),
            held: BTreeSet::new(),
            counts: Counts::default(),
            tallies: INVARIANTS.iter().map(|i| (i.id, (0, 0))).collect(),
            findings: Vec::new(),
            devices,
            rosters,
            sent: BTreeMap::new(),
            stored: BTreeMap::new(),
            shown: BTreeMap::new(),
            opened: BTreeSet::new(),
            status: BTreeMap::new(),
            read_off: BTreeSet::new(),
            due: None,
            troubled: None,
            now: 0,
            services_up: BTreeMap::from([("delivery".into(), true), ("store".into(), true)]),
            armed: Vec::new(),
            fired: BTreeSet::new(),
        }
    }

    pub(crate) fn tallies(&self) -> Vec<Tally> {
        INVARIANTS
            .iter()
            .map(|i| {
                let (checked, broken) = self.tallies.get(i.id).copied().unwrap_or_default();
                Tally {
                    invariant: i.id.into(),
                    checked,
                    broken,
                }
            })
            .collect()
    }

    /// Records one test of `id`; `says` is made only when it failed.
    fn hold(
        &mut self,
        id: &'static str,
        ok: bool,
        e: &Event,
        says: impl FnOnce() -> (String, String, Vec<u64>),
    ) {
        self.hold_at(id, ok, Some(e.id), &subject(e), e.item.clone(), says);
    }

    fn hold_at(
        &mut self,
        id: &'static str,
        ok: bool,
        event: Option<u64>,
        actor: &str,
        item: Option<String>,
        says: impl FnOnce() -> (String, String, Vec<u64>),
    ) {
        let t = self.tallies.entry(id).or_default();
        t.0 += 1;
        if ok {
            return;
        }
        t.1 += 1;
        if self.findings.iter().filter(|f| f.invariant == id).count() < KEEP {
            let (expected, actual, mut history) = says();
            history.extend(event);
            history.sort_unstable();
            history.dedup();
            self.findings.push(Finding {
                invariant: id.into(),
                event,
                actor: actor.into(),
                item,
                expected,
                actual,
                history,
            });
        }
    }

    fn roster(&self, group: &str) -> Members {
        self.rosters
            .get(group)
            .and_then(|r| r.last())
            .cloned()
            .unwrap_or_default()
    }

    /// The devices of a direct message's recipient, on the list the service uses.
    fn devices_of(&self, person: &str) -> BTreeSet<String> {
        self.lists.get(person).cloned().unwrap_or_default()
    }

    /// The members a device knows a group to have.
    fn known(&self, device: &str, group: &str) -> Members {
        let epoch = self
            .devices
            .get(device)
            .and_then(|d| d.epochs.get(group))
            .copied()
            .unwrap_or(0);
        people(&self.at_epoch(group, epoch))
    }

    /// The devices it knows to be in it.
    fn known_devices(&self, device: &str, group: &str) -> Members {
        let epoch = self
            .devices
            .get(device)
            .and_then(|d| d.epochs.get(group))
            .copied()
            .unwrap_or(0);
        self.at_epoch(group, epoch)
    }

    #[allow(clippy::too_many_lines, reason = "one arm for each kind of event")]
    pub(crate) fn take(&mut self, e: &Event) {
        self.now = e.t;
        // A commit names its whole audience before anything else can happen.
        if e.kind != Kind::Queued {
            self.close_commit();
        }
        match e.kind {
            Kind::Command => self.command(e),
            Kind::HookArmed => self.armed.push((e.id, e.outcome.clone())),
            Kind::HookHit => {
                self.counts.hook_hits += 1;
                self.troubled = Some(e.t);
                self.fired.extend(e.parents.iter().copied());
            }
            Kind::ServiceDown | Kind::ServiceUp => {
                if e.kind == Kind::ServiceDown {
                    self.troubled = Some(e.t);
                }
                self.services_up
                    .insert(e.actor.clone(), e.kind == Kind::ServiceUp);
            }
            Kind::Submitted => self.submitted(e),
            Kind::RequestSent => self.counts.requests += 1,
            Kind::Stored => self.commit(e),
            Kind::Queued => self.queued(e),
            Kind::Accepted | Kind::Replied => self.accepted(e),
            Kind::GroupChanged => {
                self.group_changed(e);
                self.note_leavers(e.chat.as_deref().unwrap_or_default(), e.t);
            }
            Kind::EpochSeen => self.epoch_seen(e),
            Kind::Appended => self.appended(e),
            Kind::Applied => self.applied(e),
            Kind::Missed => self.missed(e),
            Kind::SlotTaken => self.counts.slots_lost += 1,
            Kind::ListSigned => self.list_signed(e),
            Kind::ListInForce => {
                if let Some(p) = &e.device {
                    let now = self.signed.get(p).cloned().unwrap_or_default();
                    let was = self.lists.insert(p.clone(), now.clone());
                    // What waited for a removed device is thrown away. What it has already, it
                    // may still save.
                    for x in was.unwrap_or_default().difference(&now) {
                        if let Some(d) = self.devices.get_mut(x) {
                            let waited = std::mem::take(&mut d.queued);
                            d.had.extend(waited.into_values().map(|(label, ..)| label));
                            d.removed = true;
                        }
                    }
                    for x in &now {
                        if let Some(d) = self.devices.get_mut(x) {
                            d.removed = false;
                        }
                    }
                }
            }
            Kind::ListRefused => self.counts.lists_refused += 1,
            Kind::PushSent => self.counts.wake_ups += 1,
            Kind::SignedOut => {
                if let Some(d) = self.devices.get_mut(&e.actor) {
                    d.running = false;
                    d.queued.clear();
                    d.cursors.clear();
                }
            }
            Kind::PartStored => {
                if let (Some(i), Some(n), Some(of)) = (&e.item, e.seq, e.n) {
                    let f = self.files.entry(i.clone()).or_default();
                    f.parts.insert(n);
                    f.of = of;
                }
            }
            Kind::FileAltered => {
                if let Some(i) = &e.item {
                    self.files.entry(i.clone()).or_default().altered = true;
                }
            }
            Kind::FileOpened => self.file_opened(e),
            Kind::FileRefused => self.counts.files_refused += 1,
            Kind::CallStarted => {
                if let (Some(i), Some(c)) = (&e.item, &e.chat) {
                    let state = CallState {
                        chat: c.clone(),
                        started: e.t,
                        epoch: self
                            .devices
                            .get(&e.actor)
                            .and_then(|d| d.epochs.get(c))
                            .copied(),
                        ..CallState::default()
                    };
                    self.calls.insert(i.clone(), state);
                }
                self.enter_call(e);
            }
            Kind::CallRinging => {
                self.rang(e);
                self.enter_call(e);
            }
            Kind::CallAnswered => self.counts.calls_answered += 1,
            Kind::CallMoved => self.enter_call(e),
            Kind::CallEnded => {
                if let Some(d) = self.devices.get_mut(&e.actor) {
                    d.call = None;
                }
            }
            Kind::RoomJoined => self.room_joined(e),
            Kind::RoomLeft => self.room_left(e),
            Kind::RoomClosed => {
                if let Some(c) = e.item.as_ref().and_then(|i| self.calls.get_mut(i)) {
                    c.closed = true;
                    c.inside.clear();
                    c.leaving.clear();
                }
            }
            Kind::MediaFlows => self.media_flows(e),
            Kind::Held => {
                self.counts.held += 1;
                self.held.extend(e.item.clone());
            }
            Kind::Approved => self.approved(e),
            Kind::SendRefused => {
                if e.outcome.as_deref() == Some("cancelled")
                    && let Some(i) = &e.item
                {
                    self.held.remove(i);
                }
            }
            Kind::SessionOpen => {
                self.session_open(e);
                if let Some(d) = e.device.as_ref().and_then(|d| self.devices.get_mut(d)) {
                    d.in_session = true;
                    d.joined = e.t;
                    d.session_sent = e.seq.unwrap_or(0);
                    d.session_acked = d.session_sent;
                }
            }
            Kind::SessionClosed => {
                if let Some(d) = e.device.as_ref().and_then(|d| self.devices.get_mut(d)) {
                    d.in_session = false;
                    if e.outcome.as_deref() != Some("replaced") {
                        d.dialled = 0;
                    }
                }
            }
            Kind::Offered => self.offered(e),
            Kind::Received => self.counts.received += 1,
            Kind::Gap => self.counts.gaps += 1,
            Kind::NoticeRepeat => self.counts.notices_repeated += 1,
            Kind::RepeatDropped => self.counts.repeats_dropped += 1,
            Kind::Saved | Kind::CopyDropped | Kind::Discarded => self.handled(e),
            Kind::Shown => self.showed(e),
            Kind::AckSent => self.ack_sent(e),
            Kind::AckApplied => self.ack_applied(e),
            Kind::AckRefused => self.hold(ACK_SENT, false, e, || {
                (
                    "an ACK within what was sent".into(),
                    format!("an ACK up to {} was refused", e.seq.unwrap_or(0)),
                    e.parents.clone(),
                )
            }),
            Kind::ReceiptSent => self.receipt_sent(e),
            Kind::Status => self.status(e),
            Kind::Opened => {
                let person = person_of(&e.actor).to_owned();
                let chat = e.chat.clone().unwrap_or_default();
                let seen: Vec<String> = self
                    .shown
                    .keys()
                    .filter(|(i, d)| *d == e.actor && self.in_chat(i, &person, &chat))
                    .map(|(i, _)| i.clone())
                    .collect();
                self.opened
                    .extend(seen.into_iter().map(|i| (i, person.clone())));
            }
            // A voice note played is a message read, whether the chat was open or not.
            Kind::Played => {
                if let Some(i) = &e.item {
                    let person = person_of(&e.actor).to_owned();
                    self.opened.insert((i.clone(), person));
                }
            }
            Kind::RouteDown | Kind::RouteUp => {
                if let Some(d) = self.devices.get_mut(&e.actor) {
                    d.signal = e.kind == Kind::RouteUp;
                    d.away = None;
                }
            }
            Kind::Suspended | Kind::Crashed | Kind::Started => {
                if let Some(d) = self.devices.get_mut(&e.actor) {
                    d.running = e.kind == Kind::Started;
                    // A pass that was woken ends with this too: it is away since it was put away.
                    if e.kind != Kind::Suspended {
                        d.away = None;
                    } else if !d.woken && d.connected {
                        // Keys that came for an open connection, and that the app closed
                        // without, wake nobody until the next: a gap of its own (README).
                        let left = d.queued.iter().any(|(s, (item, ..))| {
                            !d.handled.contains(s) && !self.sent.contains_key(item)
                        });
                        d.away = (!left).then_some(e.t);
                        d.mail_since = d.joined;
                    }
                    d.woken = false;
                    d.connected = false;
                    d.reading = true;
                    if e.kind == Kind::Crashed {
                        d.call = None;
                    }
                }
            }
            Kind::Connected => {
                if let Some(d) = self.devices.get_mut(&e.actor) {
                    // A client that starts over is told what it resumes after.
                    d.last_saved = d.last_saved.min(e.seq.unwrap_or(0));
                    d.connected = true;
                }
            }
            Kind::Disconnected => {
                if let Some(d) = self.devices.get_mut(&e.actor) {
                    d.connected = false;
                }
            }
            Kind::Woken | Kind::Looked => {
                if let Some(d) = self.devices.get_mut(&e.actor) {
                    d.woken = true;
                }
            }
            _ => {}
        }
    }

    /// Whether `item` is in the chat `person` calls `chat`.
    fn in_chat(&self, item: &str, person: &str, chat: &str) -> bool {
        self.sent
            .get(item)
            .is_some_and(|s| s.chat == chat || (s.chat == person && s.author == chat))
    }

    fn list_signed(&mut self, e: &Event) {
        let Some(d) = e.device.clone() else {
            return;
        };
        let theirs = self.signed.entry(person_of(&d).to_owned()).or_default();
        if e.outcome.as_deref() == Some("linked") {
            theirs.insert(d);
        } else {
            theirs.remove(&d);
        }
    }

    fn file_opened(&mut self, e: &Event) {
        self.counts.files_opened += 1;
        let f = e
            .item
            .as_ref()
            .and_then(|i| self.files.get(i))
            .cloned()
            .unwrap_or_default();
        let have = u64::try_from(f.parts.len()).unwrap_or(0);
        self.hold(FILE, have == f.of && f.of > 0 && !f.altered, e, || {
            (
                "a whole file, as it was sent".into(),
                if f.altered {
                    "an altered one opened".into()
                } else {
                    format!("{have} of {} parts were stored", f.of)
                },
                e.parents.clone(),
            )
        });
    }

    fn enter_call(&mut self, e: &Event) {
        let Some(item) = e.item.clone() else {
            return;
        };
        let was = self.devices.get(&e.actor).and_then(|d| d.call.clone());
        let ok = was.as_ref().is_none_or(|w| *w == item);
        self.hold(ONE_CALL, ok, e, || {
            (
                "one call".into(),
                format!("{item} while in {}", was.clone().unwrap_or_default()),
                e.parents.clone(),
            )
        });
        if let Some(d) = self.devices.get_mut(&e.actor) {
            d.call = Some(item);
        }
    }

    fn rang(&mut self, e: &Event) {
        self.counts.rings += 1;
        let c = e
            .item
            .as_ref()
            .and_then(|i| self.calls.get(i))
            .cloned()
            .unwrap_or_default();
        let age = e.t.saturating_sub(c.started);
        self.hold(RING, age <= RING_MS, e, || {
            (
                "a ring within two minutes of the call".into(),
                format!("it rang {} s after", age / 1_000),
                e.parents.clone(),
            )
        });
    }

    fn room_joined(&mut self, e: &Event) {
        let (Some(i), Some(d)) = (e.item.clone(), e.device.clone()) else {
            return;
        };
        let c = self.calls.get(&i).cloned().unwrap_or_default();
        // A group's: a member at the epoch it began in, which is still the group's.
        let ok = c.epoch.is_none_or(|epoch| {
            let now = self.rosters.get(&c.chat).map_or(0, Vec::len);
            self.at_epoch(&c.chat, epoch).contains(&d)
                && usize::try_from(epoch).is_ok_and(|x| x == now)
        });
        self.hold(ROOM, ok && !c.closed, e, || {
            (
                "only members of the group as it was".into(),
                format!("{d} was let in"),
                e.parents.clone(),
            )
        });
        if let Some(c) = self.calls.get_mut(&i) {
            c.inside.insert(d);
        }
    }

    fn media_flows(&mut self, e: &Event) {
        let (Some(i), Some(from)) = (e.item.clone(), e.device.clone()) else {
            return;
        };
        let c = self.calls.get(&i).cloned().unwrap_or_default();
        let ok = c.inside.contains(&from) && c.inside.contains(&e.actor) && !c.closed;
        self.hold(ROOM, ok, e, || {
            (
                "both in the room".into(),
                format!("{} plays {from}", e.actor),
                e.parents.clone(),
            )
        });
    }

    fn session_open(&mut self, e: &Event) {
        let Some(device) = e.device.clone() else {
            return;
        };
        let by = e.parents.iter().copied().max().unwrap_or(0);
        let had = self.devices.get(&device).map_or(0, |d| d.dialled);
        self.hold(NEWEST, by == 0 || by >= had, e, || {
            (
                format!("{device} keeps the connection it made last"),
                "an older one, slow to arrive, replaced it".into(),
                vec![had, by],
            )
        });
        if let Some(d) = self.devices.get_mut(&device) {
            d.dialled = by;
        }
    }

    fn command(&mut self, e: &Event) {
        match (e.outcome.as_deref(), &e.device) {
            (Some("read_receipts"), Some(p)) => {
                if e.n == Some(1) {
                    self.read_off.remove(p);
                } else {
                    self.read_off.insert(p.clone());
                }
            }
            // It may run on for a moment, or for a call: it no longer looks for silent entries.
            (Some("suspend"), Some(d)) => {
                if let Some(d) = self.devices.get_mut(d) {
                    d.running = false;
                }
            }
            (Some("stall"), Some(d)) => {
                if let Some(d) = self.devices.get_mut(d) {
                    d.reading = e.n != Some(1);
                }
            }
            (Some("heal"), _) => {
                for d in self.devices.values_mut() {
                    d.reading = true;
                }
            }
            _ => {}
        }
    }

    fn submitted(&mut self, e: &Event) {
        let (Some(item), Some(chat)) = (e.item.clone(), e.chat.clone()) else {
            return;
        };
        self.counts.messages += 1;
        let author = person_of(&e.actor).to_owned();
        let mut waits_for = if self.rosters.contains_key(&chat) {
            self.known(&e.actor, &chat)
        } else {
            Members::from([chat.clone()])
        };
        waits_for.remove(&author);
        let written_to = if self.rosters.contains_key(&chat) {
            self.known_devices(&e.actor, &chat)
        } else {
            Members::new()
        };
        self.sent.insert(
            item,
            Sent {
                author,
                chat,
                waits_for,
                written_to,
                stored_for: Members::new(),
                slot: None,
            },
        );
    }

    fn commit(&mut self, e: &Event) {
        let Some(label) = e.item.clone() else {
            return;
        };
        if let Some(s) = self.sent.get(&label) {
            self.counts.accepted += u64::from(!self.stored.contains_key(&label));
            let people = Members::from([s.chat.clone()]);
            self.due = Some((label.clone(), e.id, self.devices_of(&s.chat)));
            if let Some(s) = self.sent.get_mut(&label) {
                s.stored_for.extend(people);
            }
        }
        self.stored.entry(label).or_insert(e.id);
    }

    /// The members of a group at an epoch, from the changes in the trace.
    fn at_epoch(&self, group: &str, epoch: u64) -> Members {
        usize::try_from(epoch)
            .ok()
            .and_then(|e| e.checked_sub(1))
            .and_then(|i| self.rosters.get(group)?.get(i))
            .cloned()
            .unwrap_or_default()
    }

    fn appended(&mut self, e: &Event) {
        let (Some(g), Some(slot), Some(epoch), Some(label)) =
            (e.chat.clone(), e.seq, e.n, e.item.clone())
        else {
            return;
        };
        let last = self.logs.get(&g).map_or(0, |l| l.last);
        self.counts.entries += 1;
        self.hold(SLOT, slot == last + 1, e, || {
            (
                format!("entry {} of {g}", last + 1),
                format!("entry {slot}"),
                e.parents.clone(),
            )
        });
        if let Some(l) = self.logs.get_mut(&g) {
            l.last = slot;
            l.entries.insert(slot, (label.clone(), e.t, e.id));
        }
        let here = self.at_epoch(&g, epoch);
        if let Some(s) = self.sent.get(&label).cloned() {
            self.counts.accepted += u64::from(!self.stored.contains_key(&label));
            let extra: Vec<String> = here.difference(&s.written_to).cloned().collect();
            self.hold(WIDER, extra.is_empty(), e, || {
                (
                    "only people its author wrote to".into(),
                    format!("{} can read it too", extra.join(", ")),
                    e.parents.clone(),
                )
            });
            if let Some(s) = self.sent.get_mut(&label) {
                s.stored_for = people(&here);
                s.slot = Some((slot, epoch));
            }
        }
        self.stored.entry(label).or_insert(e.id);
    }

    fn applied(&mut self, e: &Event) {
        let (Some(g), Some(slot), Some(epoch)) = (e.chat.clone(), e.seq, e.n) else {
            return;
        };
        let device = e.actor.clone();
        let last = self
            .devices
            .get(&device)
            .and_then(|d| d.cursors.get(&g))
            .copied();
        self.hold(LOG_ORDER, last == slot.checked_sub(1), e, || {
            (
                last.map_or_else(
                    || format!("nothing from {g}: this device isn't in it"),
                    |l| format!("entry {} of {g}", l + 1),
                ),
                format!("entry {slot}"),
                e.parents.clone(),
            )
        });
        let member = self.at_epoch(&g, epoch).contains(&device);
        self.hold(AUDIENCE, member, e, || {
            (
                format!("only members at epoch {epoch}"),
                format!("read on {device}"),
                e.parents.clone(),
            )
        });
        let written = self
            .logs
            .get(&g)
            .and_then(|l| l.entries.get(&slot))
            .cloned();
        let same = written
            .as_ref()
            .is_some_and(|w| Some(&w.0) == e.item.as_ref());
        self.hold(SLOT, same, e, || {
            (
                format!("what was written at {slot}"),
                e.item.clone().unwrap_or_else(|| "nothing".into()),
                e.parents.clone(),
            )
        });
        let age = written.map_or(0, |w| e.t.saturating_sub(w.1));
        self.hold(RETENTION, age <= RETENTION_MS, e, || {
            (
                "nothing older than 30 days".into(),
                format!("{} days old", age / 86_400_000),
                e.parents.clone(),
            )
        });
        if let Some(d) = self.devices.get_mut(&device) {
            d.cursors.insert(g, slot);
        }
        self.applied.extend(e.item.clone().map(|i| (i, device)));
    }

    fn epoch_seen(&mut self, e: &Event) {
        let (Some(g), Some(n)) = (e.chat.clone(), e.n) else {
            return;
        };
        // The slot that made this epoch: the one after which someone new begins.
        let label = format!("{g}:epoch-{n}");
        let made = self.logs.get(&g).and_then(|l| {
            l.entries
                .iter()
                .find(|(_, (l, _, _))| *l == label)
                .map(|(s, _)| *s)
        });
        let Some(d) = self.devices.get_mut(&e.actor) else {
            return;
        };
        d.epochs.insert(g.clone(), n);
        if e.outcome.as_deref() == Some("removed") {
            d.cursors.remove(&g);
        } else if let Some(made) = made {
            if d.missed.remove(&g) {
                // Invited again: it goes on from there.
                d.cursors.insert(g, made);
            } else {
                d.cursors.entry(g).or_insert(made);
            }
        }
    }

    /// Whether the entry after a device's cursor was thrown away.
    fn next_is_gone(&self, d: &DeviceState, group: &str) -> bool {
        d.cursors.get(group).is_some_and(|at| {
            self.logs
                .get(group)
                .and_then(|l| l.entries.get(&(at + 1)))
                .is_some_and(|(_, t, _)| self.now.saturating_sub(*t) > RETENTION_MS)
        })
    }

    /// A chat says that messages are missing.
    fn missed(&mut self, e: &Event) {
        let Some(g) = e.chat.clone() else {
            return;
        };
        let certain = e.outcome.as_deref() == Some("certain");
        let gone = self
            .devices
            .get(&e.actor)
            .is_some_and(|d| self.next_is_gone(d, &g));
        self.hold(SILENT_GAP, gone || !certain, e, || {
            (
                format!("an entry of {g} that was thrown away unread"),
                "nothing is missing".into(),
                e.parents.clone(),
            )
        });
        self.counts.gaps_told += 1;
        if let Some(d) = self.devices.get_mut(&e.actor) {
            d.missed.insert(g);
        }
    }

    fn approved(&mut self, e: &Event) {
        let Some(item) = e.item.clone() else {
            return;
        };
        self.held.remove(&item);
        let Some(chat) = self.sent.get(&item).map(|s| s.chat.clone()) else {
            return;
        };
        let mut now = self.known(&e.actor, &chat);
        let devices = self.known_devices(&e.actor, &chat);
        if let Some(s) = self.sent.get_mut(&item) {
            now.remove(&s.author);
            s.waits_for = now;
            s.written_to = devices;
        }
    }

    fn queued(&mut self, e: &Event) {
        let (Some(device), Some(seq), Some(label)) = (e.device.clone(), e.seq, e.item.clone())
        else {
            return;
        };
        self.counts.envelopes += 1;
        if let Some((l, _, due)) = &mut self.due
            && *l == label
        {
            let expected = due.remove(&device);
            self.hold(LISTED, expected, e, || {
                (
                    "only devices of people in the chat".into(),
                    format!("stored for {device}, which is not in it (or twice)"),
                    e.parents.clone(),
                )
            });
        }
        let last = self.devices.get(&device).map_or(0, |d| d.last_queued);
        self.hold(SEQ, seq == last + 1, e, || {
            (
                format!("number {} for {device}", last + 1),
                format!("number {seq}"),
                Vec::new(),
            )
        });
        if let Some(d) = self.devices.get_mut(&device) {
            d.last_queued = seq;
            d.queued.insert(seq, (label, e.t, e.id));
            if let Some(ms) = e.n {
                d.lasts.insert(seq, e.t + ms);
            }
        }
    }

    /// Everyone the last commit was for must have been given it.
    fn close_commit(&mut self) {
        if let Some((label, id, left)) = self.due.take() {
            let missing: Vec<String> = left.into_iter().collect();
            self.hold_at(
                LISTED,
                missing.is_empty(),
                Some(id),
                "store",
                Some(label),
                || {
                    (
                        "an envelope for every device in the chat".into(),
                        format!("none for {}", missing.join(", ")),
                        Vec::new(),
                    )
                },
            );
        }
    }

    fn accepted(&mut self, e: &Event) {
        let Some(item) = e.item.clone() else {
            return;
        };
        let ok = self.stored.contains_key(&item);
        self.hold(STORE_FIRST, ok, e, || {
            (
                format!("{item} stored before it is accepted"),
                "accepted with nothing stored".into(),
                e.parents.clone(),
            )
        });
    }

    /// The devices in a group's call that are no longer in the group.
    fn note_leavers(&mut self, group: &str, t: u64) {
        let members = self.roster(group);
        for c in self
            .calls
            .values_mut()
            .filter(|c| c.chat == group && c.epoch.is_some())
        {
            for d in c.inside.difference(&members) {
                c.leaving.entry(d.clone()).or_insert(t);
            }
        }
    }

    fn room_left(&mut self, e: &Event) {
        let (Some(i), Some(d)) = (e.item.clone(), e.device.clone()) else {
            return;
        };
        let Some(c) = self.calls.get_mut(&i) else {
            return;
        };
        c.inside.remove(&d);
        let since = c.leaving.remove(&d);
        let ok = since.is_none_or(|t| e.t.saturating_sub(t) <= LEAVE_MS);
        self.hold(ROOM, ok, e, || {
            (
                "out of the call when the group changed".into(),
                format!(
                    "{d} stayed {} s",
                    e.t.saturating_sub(since.unwrap_or(0)) / 1_000
                ),
                e.parents.clone(),
            )
        });
    }

    fn group_changed(&mut self, e: &Event) {
        let (Some(g), Some(who), Some(epoch)) = (e.chat.clone(), e.device.clone(), e.n) else {
            return;
        };
        let have = self.rosters.get(&g).map_or(0, Vec::len);
        let ok = usize::try_from(epoch).is_ok_and(|n| n == have + 1);
        self.hold(EPOCH, ok, e, || {
            (
                format!("epoch {}", have + 1),
                format!("epoch {epoch}"),
                e.parents.clone(),
            )
        });
        let mut next = self.roster(&g);
        // A person with all their devices, or one device.
        let whose = if self.world.device(&who).is_some() {
            Members::from([who])
        } else if e.outcome.as_deref() == Some("added") {
            self.signed.get(&who).cloned().unwrap_or_default()
        } else {
            next.iter()
                .filter(|d| person_of(d) == who)
                .cloned()
                .collect()
        };
        if e.outcome.as_deref() == Some("added") {
            next.extend(whose);
        } else {
            next.retain(|d| !whose.contains(d));
        }
        if let Some(r) = self.rosters.get_mut(&g) {
            r.push(next);
        }
    }

    fn offered(&mut self, e: &Event) {
        self.counts.offers += 1;
        let (Some(device), Some(seq)) = (e.device.clone(), e.seq) else {
            return;
        };
        let Some(d) = self.devices.get_mut(&device) else {
            return;
        };
        d.session_sent = d.session_sent.max(seq);
        let flight = d.session_sent.saturating_sub(d.session_acked);
        let age = d
            .queued
            .get(&seq)
            .map_or(0, |(_, at, _)| e.t.saturating_sub(*at));
        let over = d.lasts.get(&seq).filter(|x| **x <= e.t).copied();
        if d.lasts.contains_key(&seq) {
            self.hold(RING, over.is_none(), e, || {
                (
                    "an offer thrown away after its minute".into(),
                    format!(
                        "handed over {} s later",
                        e.t.saturating_sub(over.unwrap_or(0)) / 1_000
                    ),
                    e.parents.clone(),
                )
            });
        }
        self.hold(WINDOW, flight <= MAX_IN_FLIGHT, e, || {
            (
                format!("at most {MAX_IN_FLIGHT} in flight"),
                format!("{flight}"),
                Vec::new(),
            )
        });
        self.hold(RETENTION, age <= RETENTION_MS, e, || {
            (
                "nothing older than 30 days".into(),
                format!("{} days old", age / 86_400_000),
                e.parents.clone(),
            )
        });
    }

    fn handled(&mut self, e: &Event) {
        if e.kind == Kind::CopyDropped {
            self.counts.repeats_dropped += 1;
        }
        let Some(seq) = e.seq else {
            return;
        };
        let last = self.devices.get(&e.actor).map_or(0, |d| d.last_saved);
        self.hold(ORDER, seq > last, e, || {
            (
                format!("a number after {last}"),
                format!("{seq}"),
                e.parents.clone(),
            )
        });
        if let Some(d) = self.devices.get_mut(&e.actor) {
            d.last_saved = seq;
            d.handled.insert(seq);
        }
    }

    fn showed(&mut self, e: &Event) {
        let Some(item) = e.item.clone() else {
            return;
        };
        self.counts.shown += 1;
        let key = (item.clone(), e.actor.clone());
        let before = self.shown.get(&key).cloned().unwrap_or_default();
        self.hold(ONE_COPY, before.is_empty(), e, || {
            (
                "one bubble".into(),
                format!("{} on {}", before.len() + 1, e.actor),
                before.clone(),
            )
        });
        let wrote = self
            .sent
            .get(&item)
            .is_some_and(|s| s.author == person_of(&e.actor));
        let stored_for = self.applied.contains(&(item.clone(), e.actor.clone()))
            || self.devices.get(&e.actor).is_some_and(|d| {
                let mut labels = d.queued.values().map(|(l, _, _)| l).chain(&d.had);
                labels.any(|l| *l == item || l.strip_suffix(":transcript") == Some(item.as_str()))
            });
        self.hold(SHOWN, wrote || stored_for, e, || {
            (
                "a device the message was stored for".into(),
                format!("{} was not in its audience", e.actor),
                e.parents.clone(),
            )
        });
        self.shown.entry(key).or_default().push(e.id);
    }

    fn ack_sent(&mut self, e: &Event) {
        let Some(up_to) = e.seq else {
            return;
        };
        let missing: Vec<(u64, u64)> = self.devices.get(&e.actor).map_or_else(Vec::new, |d| {
            d.queued
                .range(..=up_to)
                .filter(|(s, (_, at, _))| {
                    !d.handled.contains(s)
                        && e.t.saturating_sub(*at) <= RETENTION_MS
                        && d.lasts.get(s).is_none_or(|l| *l > e.t)
                })
                .map(|(s, (_, _, id))| (*s, *id))
                .collect()
        });
        self.hold(ACK_SAVED, missing.is_empty(), e, || {
            (
                format!("everything up to {up_to} saved on {}", e.actor),
                format!("number {} was not", missing.first().map_or(0, |(s, _)| *s)),
                missing.iter().map(|(_, id)| *id).collect(),
            )
        });
    }

    fn ack_applied(&mut self, e: &Event) {
        let (Some(device), Some(up_to)) = (e.device.clone(), e.seq) else {
            return;
        };
        let by_ack = e.outcome.as_deref() == Some("ack");
        let sent = self.devices.get(&device).map_or(0, |d| d.session_sent);
        if by_ack {
            self.hold(ACK_SENT, up_to <= sent, e, || {
                (
                    format!("at most {sent}, the last sent"),
                    format!("{up_to}"),
                    e.parents.clone(),
                )
            });
        }
        if let Some(d) = self.devices.get_mut(&device) {
            if by_ack {
                d.session_acked = d.session_acked.max(up_to);
            }
            d.queued.retain(|s, _| *s > up_to || !d.handled.contains(s));
        }
    }

    fn receipt_sent(&mut self, e: &Event) {
        self.counts.receipts += 1;
        if e.outcome.as_deref() != Some("read") {
            return;
        }
        let off = self.read_off.contains(person_of(&e.actor));
        self.hold(READ_OFF, !off, e, || {
            (
                "no read receipt".into(),
                format!("{} sent one", e.actor),
                e.parents.clone(),
            )
        });
    }

    fn status(&mut self, e: &Event) {
        let (Some(item), Some(now)) = (e.item.clone(), e.outcome.clone()) else {
            return;
        };
        let key = (item.clone(), e.actor.clone());
        let was = self.status.insert(key, now.clone());
        let taken = matches!(
            was.as_deref(),
            Some("sent" | "delivered" | "read" | "played")
        );
        let back = matches!(now.as_str(), "sending" | "failed");
        self.hold(FORWARD, !(taken && back), e, || {
            (
                "a status that stays taken".into(),
                format!("{} became {now}", was.clone().unwrap_or_default()),
                e.parents.clone(),
            )
        });
        if !matches!(now.as_str(), "delivered" | "read" | "played") {
            return;
        }
        if now != "delivered" {
            let off = self.read_off.contains(person_of(&e.actor));
            self.hold(READ_OFF, !off, e, || {
                (
                    "at most delivered".into(),
                    format!("{now} on {}", e.actor),
                    e.parents.clone(),
                )
            });
        }
        let Some(s) = self.sent.get(&item).cloned() else {
            return;
        };
        // Those it went to who are still in the chat, as this device knows it.
        let still = if self.rosters.contains_key(&s.chat) {
            self.known(&e.actor, &s.chat)
        } else {
            s.waits_for.clone()
        };
        let lacking: Vec<String> = s
            .waits_for
            .intersection(&still)
            .filter(|p| s.stored_for.contains(*p))
            .filter(|p| {
                if now == "delivered" {
                    !self
                        .shown
                        .keys()
                        .any(|(i, d)| *i == item && person_of(d) == p.as_str())
                } else {
                    !self.opened.contains(&(item.clone(), (*p).clone()))
                }
            })
            .cloned()
            .collect();
        self.hold(HONEST, lacking.is_empty(), e, || {
            (
                format!("{now} by everyone it waits for"),
                format!("not by {}", lacking.join(", ")),
                e.parents.clone(),
            )
        });
    }

    pub(crate) fn finish(&mut self, end: RunEnd) {
        self.close_commit();
        let up = self.services_up.values().all(|u| *u);
        let ended = matches!(end, RunEnd::Settled | RunEnd::OutOfTime);
        let mut late = Vec::new();
        for (alias, d) in &self.devices {
            let healthy = up && d.signal && d.running && d.reading && !d.removed;
            // Saved but not yet deleted: the next ACK or connection does it (session.rs,
            // `ClientFrame::Ack`). Nobody is waiting for it.
            let done = d.queued.keys().filter(|s| d.handled.contains(s)).count();
            self.counts.saved_not_deleted += u64::try_from(done).unwrap_or(u64::MAX);
            let left: Vec<_> = d
                .queued
                .iter()
                .filter(|(s, (_, at, _))| {
                    !d.handled.contains(s)
                        && self.now.saturating_sub(*at) <= RETENTION_MS
                        && d.lasts.get(s).is_none_or(|l| *l > self.now)
                })
                .map(|(s, (l, _, id))| (*s, l.clone(), *id))
                .collect();
            let n = u64::try_from(left.len()).unwrap_or(u64::MAX);
            if healthy {
                self.counts.outstanding += n;
            } else {
                self.counts.waiting_for_absent += n;
            }
            if healthy && ended {
                late.push((alias.clone(), left));
                let mut owed = self.unread(d);
                if end == RunEnd::OutOfTime {
                    // The run stopped in the middle of it: not late, only not done.
                    owed.retain(|(_, _, _, at)| self.now.saturating_sub(*at) >= MOMENT_MS);
                }
                let owed = owed.into_iter().map(|(s, l, id, _)| (s, l, id)).collect();
                late.push((alias.clone(), owed));
            }
        }
        if ended {
            self.old_rooms();
            self.silent_gaps();
            self.unwoken();
        }
        for (alias, left) in late {
            let first = left.first().cloned();
            self.hold_at(
                PROGRESS,
                left.is_empty(),
                first.as_ref().map(|f| f.2),
                &alias,
                first.map(|f| f.1),
                || {
                    (
                        "nothing left waiting for a device that can take it".into(),
                        format!("{} left", left.len()),
                        left.iter().take(16).map(|l| l.2).collect(),
                    )
                },
            );
        }
    }

    /// A device that is there, and lacks an entry it can never get, has said so.
    fn silent_gaps(&mut self) {
        let mut found = Vec::new();
        for (alias, d) in &self.devices {
            if !(d.signal && d.running && d.reading) || d.removed {
                continue;
            }
            for g in d.cursors.keys() {
                let told = d.missed.contains(g) || !self.next_is_gone(d, g);
                found.push((alias.clone(), g.clone(), told));
            }
        }
        for (alias, group, told) in found {
            self.hold_at(SILENT_GAP, told, None, &alias, Some(group), || {
                (
                    "the chat says that messages are missing".into(),
                    "it looks complete".into(),
                    Vec::new(),
                )
            });
        }
    }

    /// A phone that was reachable since a message was written, and whose app stayed closed, has
    /// read it, and has the mail that came since it last connected. When a wake-up service or the network failed meanwhile, the push may be lost:
    /// the next one makes good for it, so nothing is asked then.
    fn unwoken(&mut self) {
        let mut found = Vec::new();
        for (alias, d) in &self.devices {
            let phone = self
                .world
                .devices
                .iter()
                .any(|x| x.alias == *alias && x.platform.is_woken_by_push());
            let Some(since) = d.away.filter(|_| phone && d.signal && !d.removed) else {
                continue;
            };
            if self.troubled.is_some_and(|t| t >= since) {
                continue;
            }
            let mail = d.queued.iter().find(|(s, (item, t, _))| {
                *t >= d.mail_since && !d.handled.contains(s) && self.sent.contains_key(item)
            });
            found.push((
                alias.clone(),
                mail.map(|(_, (item, _, id))| (item.clone(), *id)),
            ));
            for (g, at) in &d.cursors {
                // Someone who was removed meanwhile is not to be woken for what comes after.
                if !self.roster(g).contains(alias) {
                    continue;
                }
                let left = self.logs.get(g).and_then(|l| {
                    l.entries
                        .range(at + 1..)
                        .map(|(_, e)| e)
                        .find(|(item, t, _)| *t >= since && self.sent.contains_key(item))
                });
                found.push((alias.clone(), left.map(|(item, _, id)| (item.clone(), *id))));
            }
        }
        for (alias, left) in found {
            let (item, event) = left.map_or((None, None), |(i, e)| (Some(i), Some(e)));
            self.hold_at(WOKEN, event.is_none(), event, &alias, item, || {
                (
                    "a wake-up, and the message read".into(),
                    "it lies with the service and the phone doesn't know".into(),
                    Vec::new(),
                )
            });
        }
    }

    /// Nobody who left a group may still be in one of its calls.
    fn old_rooms(&mut self) {
        let mut still = Vec::new();
        for (id, c) in &self.calls {
            if c.closed || c.epoch.is_none() {
                continue;
            }
            let members = self.roster(&c.chat);
            let out: Vec<String> = c.inside.difference(&members).cloned().collect();
            still.push((id.clone(), out));
        }
        for (id, out) in still {
            let who = out.first().cloned().unwrap_or_default();
            self.hold_at(ROOM, out.is_empty(), None, &who, Some(id), || {
                (
                    "only members in the group's call".into(),
                    format!("{} still in it", out.join(", ")),
                    Vec::new(),
                )
            });
        }
    }

    /// What a member device has not read of its groups' logs. Nobody away is an excuse: a
    /// change carries the keys for it.
    fn unread(&self, d: &DeviceState) -> Vec<(u64, String, u64, u64)> {
        let mut owed = Vec::new();
        for (g, at) in &d.cursors {
            let Some(l) = self.logs.get(g) else {
                continue;
            };
            let next = l.entries.get(&(at + 1));
            // After an entry that is gone, only a new invitation helps: nothing is owed.
            if next.is_some_and(|(_, t, _)| self.now.saturating_sub(*t) > RETENTION_MS) {
                continue;
            }
            owed.extend(
                l.entries
                    .range(at + 1..)
                    .map(|(s, (label, at, id))| (*s, label.clone(), *id, *at)),
            );
        }
        owed
    }

    /// Armed faults that never fired.
    pub(crate) fn unfired(&self) -> usize {
        self.armed
            .iter()
            .filter(|(id, _)| !self.fired.contains(id))
            .count()
    }

    /// Bubbles of the message shown most often on a device.
    pub(crate) fn copies_on(&self, device: &str) -> u64 {
        self.shown
            .iter()
            .filter(|((_, d), _)| d == device)
            .map(|(_, v)| u64::try_from(v.len()).unwrap_or(u64::MAX))
            .max()
            .unwrap_or(0)
    }

    /// Different messages on a device.
    pub(crate) fn messages_on(&self, device: &str) -> u64 {
        let n = self.shown.keys().filter(|(_, d)| d == device).count();
        u64::try_from(n).unwrap_or(u64::MAX)
    }

    /// Messages whose newest status somewhere is `s`.
    pub(crate) fn with_status(&self, s: &str) -> u64 {
        let items: BTreeSet<&String> = self
            .status
            .iter()
            .filter(|(_, v)| *v == s)
            .map(|((i, _), _)| i)
            .collect();
        u64::try_from(items.len()).unwrap_or(u64::MAX)
    }
}

fn subject(e: &Event) -> String {
    e.device.clone().unwrap_or_else(|| e.actor.clone())
}
