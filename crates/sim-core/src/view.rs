//! What can be shown of a run. The teaching view sees everything; a service's view is built from
//! its own allowlist of fields and cannot hold anything else.

use serde::Serialize;

use crate::calls::Phase;
use crate::engine::{App, Body, Chat, Engine, Entry, account, level_name, status_name};
use crate::files::Have;
use crate::groups::Gap;
use crate::world::Platform;

/// The most of each list a snapshot holds.
const MOST: usize = 256;

/// The whole stage, for the person watching: endpoints and services at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    /// Virtual time.
    pub now: u64,
    /// Observations so far.
    pub events: u64,
    /// Devices.
    pub devices: Vec<DeviceView>,
    /// Services.
    pub services: ServicesView,
    /// Armed faults.
    pub faults: Vec<FaultView>,
    /// Read receipts, by person alias.
    pub read_receipts: std::collections::BTreeMap<String, bool>,
}

/// A device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeviceView {
    /// `lia.phone`.
    pub alias: String,
    /// `lia`.
    pub person: String,
    /// What it is.
    pub platform: Platform,
    /// `running`, `suspended` or `stopped`.
    pub app: &'static str,
    /// It has a route.
    pub signal: bool,
    /// It has an authenticated connection.
    pub connected: bool,
    /// It isn't reading.
    pub stalled: bool,
    /// The chat open on it.
    pub open: Option<String>,
    /// Its link.
    pub link: LinkView,
    /// Its messages, oldest first.
    pub messages: Vec<MessageView>,
    /// Things in its outbox, oldest first.
    pub outbox: Vec<String>,
    /// Messages that wait for their author: someone joined the group since.
    pub held: Vec<String>,
    /// Awake only for a moment, because of a wake-up.
    pub pass: bool,
    /// A computer's app that isn't in front.
    pub behind: bool,
    /// Not linked, or removed from its account.
    pub linked: bool,
    /// The call it is in, or that rings here.
    pub call: Option<CallView>,
    /// A call that goes on on another device of the same person.
    pub elsewhere: Option<(String, String)>,
    /// Calls that are over: which, how, and when.
    pub calls: Vec<(String, String, u64)>,
    /// Its person's other devices, as it knows them.
    pub knows: std::collections::BTreeMap<String, Vec<String>>,
    /// Groups it is in, with the epoch it knows.
    pub groups: std::collections::BTreeMap<String, GroupView>,
    /// Envelopes waiting for it at the service.
    pub waiting: Vec<WaitingView>,
    /// How many wait in all.
    pub waiting_total: usize,
}

/// A link's shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LinkView {
    /// One way.
    pub latency_ms: u64,
    /// Added at random.
    pub jitter_ms: u64,
    /// Chance of loss.
    pub loss_percent: u8,
    /// How much it carries.
    pub kbps: u64,
}

/// A call on a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CallView {
    /// Its alias.
    pub id: String,
    /// The chat it is in, as this device sees it.
    pub chat: String,
    /// `calling`, `ringing`, `incoming`, `connecting` or `connected`.
    pub phase: &'static str,
    /// With pictures.
    pub video: bool,
    /// Muted here.
    pub muted: bool,
    /// The camera here.
    pub camera: bool,
    /// When it connected.
    pub since: Option<u64>,
    /// This device's own media doesn't reach the room now.
    pub reconnecting: bool,
    /// The others.
    pub tiles: Vec<TileView>,
}

/// Another device in a call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TileView {
    /// Its alias.
    pub device: String,
    /// New sound and pictures arrive.
    pub flowing: bool,
    /// Since when that is so.
    pub since: u64,
    /// Muted there.
    pub muted: bool,
    /// Its camera sends.
    pub camera: bool,
}

/// A file with a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileView {
    /// `uploading`, `ready`, `downloading`, `refused` or `gone`.
    pub state: &'static str,
    /// Parts stored, while it goes up.
    pub done: u64,
    /// Parts in all.
    pub total: u64,
}

/// A group on a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupView {
    /// Its members' aliases.
    pub members: Vec<String>,
    /// Its epoch.
    pub epoch: u64,
    /// Whether this device is in it.
    pub member: bool,
    /// The last entry of its log read here.
    pub read_up_to: u64,
    /// Entries after that one.
    pub behind: u64,
    /// The chat says that messages are missing (`certain`) or may be (`possible`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<&'static str>,
}

/// A bubble.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MessageView {
    /// `m1`.
    pub id: String,
    /// Its chat, as this device sees it.
    pub chat: String,
    /// Its author's alias.
    pub author: String,
    /// The prepared text's name.
    pub fixture: String,
    /// When it was sent.
    pub sent: u64,
    /// When it appeared here.
    pub shown: u64,
    /// It was read here.
    pub read: bool,
    /// Its file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<FileView>,
    /// Who reacted, and how.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<(String, String)>,
    /// Its words were changed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub edited: bool,
    /// Played here.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub played: bool,
    /// On the author's devices: the status the shared rule gives.
    pub status: Option<&'static str>,
    /// On the author's devices: each person still in the chat and their receipt.
    pub info: Vec<(String, Option<&'static str>)>,
}

/// An envelope waiting, in the teaching view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WaitingView {
    /// Its number in the device's mailbox.
    pub seq: u64,
    /// What it is, which only this view knows.
    pub item: String,
    /// When it was stored.
    pub since: u64,
}

/// The services.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServicesView {
    /// The delivery process runs.
    pub delivery: bool,
    /// The store answers.
    pub store: bool,
    /// The object store answers.
    pub objects: bool,
    /// Wake-ups go out.
    pub push: bool,
    /// The media relay forwards.
    pub media: bool,
    /// How far the sending service's device lists are behind.
    pub list_lag_ms: u64,
    /// Files in the object store: bytes as stored, and devices that haven't confirmed.
    pub files: usize,
    /// Devices with a session.
    pub sessions: usize,
    /// Envelopes stored and not acknowledged.
    pub waiting: usize,
}

/// An armed fault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FaultView {
    /// Where.
    pub hook: crate::scenario::Hook,
    /// For which device.
    pub device: String,
    /// What it does.
    pub effect: crate::scenario::Effect,
    /// About which message.
    pub covers: Option<String>,
    /// Times left.
    pub left: u32,
}

/// What the services hold: `docs/THREAT_MODEL.md` §1's rows for mailboxes, sessions and the
/// private group log, and nothing else. A group's members are not among them. Devices are numbered; there are no names, words, authors, reactions or chat names here,
/// because the type has no field for them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceView {
    /// Mailboxes with something waiting.
    pub mailboxes: Vec<ServiceMailbox>,
    /// Sessions.
    pub sessions: Vec<ServiceSession>,
    /// Group logs, by number.
    pub logs: Vec<ServiceLog>,
    /// Files, by number.
    pub objects: Vec<ServiceObject>,
    /// Rooms with someone in them, by number.
    pub rooms: Vec<ServiceRoom>,
}

/// One device's mailbox, as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServiceMailbox {
    /// The device's opaque ID, shown as a number.
    pub device: usize,
    /// Envelopes: sequence number and store time. The bytes are opaque.
    pub envelopes: Vec<ServiceEnvelope>,
}

/// One stored envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ServiceEnvelope {
    /// Its number.
    pub seq: u64,
    /// When it was stored.
    pub stored_at: u64,
}

/// One live connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ServiceSession {
    /// The device.
    pub device: usize,
    /// Highest number written to it.
    pub sent: u64,
    /// Highest number it acknowledged.
    pub acked: u64,
}

/// One stored file. Its key is not here: it travels inside the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ServiceObject {
    /// Its opaque ID, shown as a number.
    pub object: usize,
    /// Its length, padded and sealed.
    pub bytes: u64,
    /// When it was stored.
    pub stored_at: u64,
    /// How many devices still have to say they have it.
    pub due: usize,
}

/// One call's room at the media relay. Participants have a name of the room's own, not a device's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServiceRoom {
    /// The room, shown as a number.
    pub room: usize,
    /// How many are in it.
    pub participants: usize,
}

/// One group's log, as stored: which group, and when something was written to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServiceLog {
    /// The group's opaque ID, shown as a number.
    pub group: usize,
    /// Its epoch.
    pub epoch: u64,
    /// Its latest entries. The bytes are opaque and nobody's name is on them.
    pub entries: Vec<ServiceEnvelope>,
}

impl Engine {
    /// The teaching view.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            now: self.now,
            events: u64::try_from(self.events.len()).unwrap_or(u64::MAX),
            devices: (0..self.devices.len())
                .map(|d| self.device_view(d))
                .collect(),
            services: ServicesView {
                delivery: self.server.up,
                store: self.server.store_up,
                objects: self.server.objects_up,
                push: self.server.push_up,
                media: self.server.media_up,
                list_lag_ms: self.server.lag,
                files: self.server.objects.len(),
                sessions: self.server.sessions.len(),
                waiting: self.server.boxes.iter().map(|b| b.entries.len()).sum(),
            },
            faults: self
                .hooks
                .iter()
                .filter(|h| h.left > 0)
                .map(|h| FaultView {
                    hook: h.hook,
                    device: self.world.devices[h.device].alias.clone(),
                    effect: h.effect,
                    covers: h.covers.clone(),
                    left: h.left,
                })
                .collect(),
            read_receipts: self
                .world
                .people
                .iter()
                .zip(&self.read_receipts)
                .map(|(p, on)| (p.alias.clone(), *on))
                .collect(),
        }
    }

    fn device_view(&self, d: usize) -> DeviceView {
        let (spec, dev) = (&self.world.devices[d], &self.devices[d]);
        let mut rows: Vec<_> = dev.disk.rows.iter().collect();
        rows.sort_by_key(|(m, r)| (r.shown_at, **m));
        let skip = rows.len().saturating_sub(MOST);
        let waiting = &self.server.boxes[d].entries;
        DeviceView {
            alias: spec.alias.clone(),
            person: self.world.people[spec.person].alias.clone(),
            platform: spec.platform,
            app: match dev.app {
                App::Running => "running",
                App::Suspended => "suspended",
                App::Stopped => "stopped",
            },
            signal: dev.link.up,
            connected: dev.connected,
            stalled: dev.stalled,
            open: dev.open.map(|c| self.chat_alias(d, c)),
            link: LinkView {
                latency_ms: dev.link.latency,
                jitter_ms: dev.link.jitter,
                loss_percent: dev.link.loss,
                kbps: dev.link.kbps,
            },
            pass: dev.pass,
            behind: dev.behind,
            // One that was removed goes on showing its account until it hears of it.
            linked: !dev.gone && (self.is_linked(d) || dev.removed),
            call: self.call_view(d),
            elsewhere: dev.elsewhere.map(|(c, x)| {
                (
                    self.calls[c].alias.clone(),
                    self.world.devices[x].alias.clone(),
                )
            }),
            calls: dev
                .disk
                .calls
                .iter()
                .rev()
                .take(MOST)
                .map(|(c, how, t)| (self.calls[*c].alias.clone(), how.clone(), *t))
                .collect(),
            knows: dev
                .disk
                .lists
                .iter()
                .filter(|_| self.world.people.len() < 16)
                .map(|(p, l)| {
                    let names = l.iter().map(|x| self.world.devices[*x].alias.clone());
                    (self.world.people[*p].alias.clone(), names.collect())
                })
                .collect(),
            messages: rows
                .into_iter()
                .skip(skip)
                .map(|(m, r)| self.message_view(d, *m, r))
                .collect(),
            outbox: dev
                .disk
                .outbox
                .values()
                .map(Entry::packet)
                .chain(dev.disk.posts.iter().filter(|p| !p.held).map(|p| p.packet))
                .take(MOST)
                .map(|p| self.packets[p].label.clone())
                .collect(),
            held: dev
                .disk
                .posts
                .iter()
                .filter(|p| p.held)
                .take(MOST)
                .map(|p| self.packets[p.packet].label.clone())
                .collect(),
            groups: dev
                .disk
                .groups
                .iter()
                .map(|(g, m)| {
                    let v = GroupView {
                        members: m
                            .people
                            .iter()
                            .map(|p| self.world.people[*p].alias.clone())
                            .collect(),
                        epoch: m.epoch,
                        member: m.active,
                        read_up_to: m.seq,
                        behind: if m.active && m.gap != Some(Gap::Certain) {
                            self.logs()[*g].last.saturating_sub(m.seq)
                        } else {
                            0
                        },
                        missing: m.gap.map(|x| match x {
                            Gap::Certain => "certain",
                            Gap::Possible => "possible",
                        }),
                    };
                    (self.world.groups[*g].alias.clone(), v)
                })
                .collect(),
            waiting: waiting
                .iter()
                .take(MOST)
                .map(|s| WaitingView {
                    seq: s.seq,
                    item: self.packets[s.packet].label.clone(),
                    since: s.at,
                })
                .collect(),
            waiting_total: waiting.len(),
        }
    }

    fn call_view(&self, d: usize) -> Option<CallView> {
        let l = self.devices[d].live.as_ref()?;
        let c = &self.calls[l.call];
        let chat = match c.chat {
            Chat::Direct(p) if p == self.world.devices[d].person => {
                Chat::Direct(self.world.devices[c.by].person)
            }
            x => x,
        };
        let room = self.server.rooms.get(&l.call);
        Some(CallView {
            id: c.alias.clone(),
            chat: self.chat_alias(d, chat),
            phase: match l.phase {
                Phase::Calling => "calling",
                Phase::Ringing => "ringing",
                Phase::Incoming => "incoming",
                Phase::Connecting => "connecting",
                Phase::Connected => "connected",
            },
            video: c.video,
            muted: l.muted,
            camera: l.camera,
            since: l.since,
            reconnecting: l.lost,
            tiles: l
                .sees
                .iter()
                .map(|(x, s)| {
                    let leg = room.and_then(|r| r.legs.get(x));
                    TileView {
                        device: self.world.devices[*x].alias.clone(),
                        flowing: s.flowing,
                        since: s.since,
                        muted: leg.is_some_and(|l| l.muted),
                        camera: leg.is_some_and(|l| l.camera),
                    }
                })
                .collect(),
        })
    }

    fn message_view(&self, d: usize, m: usize, r: &crate::engine::Row) -> MessageView {
        let msg = &self.messages[m];
        let members = self.members_now(d, m);
        let info = r.outgoing.as_ref().map_or_else(Vec::new, |o| {
            let now = members.iter().copied().map(account).collect();
            let levels = o.info(&now);
            members
                .iter()
                .filter(|p| **p != msg.author)
                .filter_map(|p| {
                    levels
                        .get(&account(*p))
                        .map(|l| (self.world.people[*p].alias.clone(), l.map(level_name)))
                })
                .take(MOST)
                .collect()
        });
        MessageView {
            id: msg.alias.clone(),
            chat: self.chat_alias(d, self.chat_for(d, m)),
            author: self.world.people[msg.author].alias.clone(),
            fixture: r
                .edited
                .as_ref()
                .map_or_else(|| msg.fixture.clone(), |(f, _)| f.clone()),
            file: msg.file.as_ref().zip(r.file).map(|(f, h)| FileView {
                state: match h {
                    Have::Going(_) => "uploading",
                    Have::Open => "ready",
                    Have::Coming => "downloading",
                    Have::Refused => "refused",
                    Have::Gone => "gone",
                },
                done: if let Have::Going(n) = h { n } else { f.parts },
                total: f.parts,
            }),
            reactions: r
                .reactions
                .iter()
                .map(|(p, how)| (self.world.people[*p].alias.clone(), how.clone()))
                .collect(),
            edited: r.edited.is_some(),
            played: r.played,
            sent: msg.sent,
            shown: r.shown_at,
            read: r.read,
            status: r.status.map(status_name),
            info,
        }
    }

    /// The delivery service's view, from its own tables only.
    #[must_use]
    pub fn service_view(&self) -> ServiceView {
        ServiceView {
            mailboxes: self
                .server
                .boxes
                .iter()
                .enumerate()
                .filter(|(_, b)| !b.entries.is_empty())
                .take(MOST)
                .map(|(device, b)| ServiceMailbox {
                    device,
                    envelopes: b
                        .entries
                        .iter()
                        .take(MOST)
                        .map(|s| ServiceEnvelope {
                            seq: s.seq,
                            stored_at: s.at,
                        })
                        .collect(),
                })
                .collect(),
            sessions: self
                .server
                .sessions
                .iter()
                .take(MOST)
                .map(|(d, s)| ServiceSession {
                    device: *d,
                    sent: s.cursor.last_sent(),
                    acked: s.acked,
                })
                .collect(),
            objects: self
                .server
                .objects
                .iter()
                .filter(|(_, o)| !o.parts.is_empty())
                .take(MOST)
                .map(|(m, o)| ServiceObject {
                    object: *m,
                    bytes: self.messages[*m].file.as_ref().map_or(0, |f| f.sealed),
                    stored_at: o.at,
                    due: o.due.len(),
                })
                .collect(),
            rooms: self
                .server
                .rooms
                .iter()
                .filter(|(_, r)| !r.legs.is_empty())
                .take(MOST)
                .map(|(c, r)| ServiceRoom {
                    room: *c,
                    participants: r.legs.len(),
                })
                .collect(),
            logs: self
                .logs()
                .iter()
                .enumerate()
                .map(|(group, l)| ServiceLog {
                    group,
                    epoch: l.epoch,
                    entries: l
                        .slots
                        .iter()
                        .rev()
                        .take(MOST)
                        .map(|(seq, s)| ServiceEnvelope {
                            seq: *seq,
                            stored_at: s.at,
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    /// Direct messages still in a mailbox: what recovery
    /// owes. The checks work it out again from the trace; this is only for showing.
    #[must_use]
    pub fn on_the_way(&self) -> usize {
        self.server
            .boxes
            .iter()
            .flat_map(|b| b.entries.iter())
            .filter(|s| matches!(self.packets[s.packet].body, Body::Message(_)))
            .count()
    }

    /// Whether a chat alias is a group.
    #[must_use]
    pub fn is_group(&self, alias: &str) -> bool {
        matches!(
            self.world.group(alias).map(Chat::Group),
            Some(Chat::Group(_))
        )
    }
}
