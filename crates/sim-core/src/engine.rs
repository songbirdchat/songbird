//! The engine: one logical scheduler over devices, links, sessions and a mailbox.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use bytes::Bytes;
use songbird_chat_state::Account;
use songbird_chat_state::receipts;
use songbird_chat_state::status::{Level, Outgoing, Status};
use songbird_delivery_rules::backoff::{Backoff, BackoffConfig};
use songbird_delivery_rules::inbound::Inbound;
use songbird_delivery_rules::limits::{IDEMPOTENCY_RETENTION, MAX_ENVELOPE_AGE};
use songbird_delivery_rules::ordering::{Cursor, LiveAction};
use songbird_delivery_rules::outbox::{first_wait, next_wait};
use songbird_delivery_rules::window;
use songbird_proto::close::{self, CloseCode, Reconnect};
use songbird_proto::control;
use songbird_proto::frame::{
    Recipient, RejectReason, SendFrame, SendHints, SendPayload, SendStatus,
};
use songbird_proto::{
    ClientFrame, Limits, NONCE_LEN, PROTOCOL_VERSION, SIGNATURE_LEN, ServerFrame,
};
use songbird_types::DeviceId;

use crate::calls::{Call, Live, Room, Signal};
use crate::event::{Event, Kind};
use crate::files::{File, Have, Object, Transfer, Upload};
use crate::groups::{Change, Invite, Leaves, Log, Member, Op, Post, Sync};
use crate::rng::Stream;
use crate::scenario::{Command, Effect, Hook, Service};
use crate::world::World;

/// The service settings the engine runs with: `SessionConfig`'s and `MailboxConfig`'s defaults
/// (a native test compares them).
pub mod settings {
    /// `session.max_unacked`.
    pub const MAX_UNACKED: u64 = 256;
    /// `session.live_inbox`.
    pub const LIVE_INBOX: usize = 256;
    /// `session.drain_page`.
    pub const DRAIN_PAGE: u64 = 256;
    /// `session.safety_sweep_secs`.
    pub const SAFETY_SWEEP_MS: u64 = 120_000;
    /// `session.write_timeout_ms`.
    pub const WRITE_TIMEOUT_MS: u64 = 30_000;
    /// `session.idle_timeout_secs`.
    pub const IDLE_TIMEOUT_MS: u64 = 60_000;
    /// The client's `ack_delay`.
    pub const ACK_DELAY_MS: u64 = 10;
    /// `messenger::NETWORK_RETRY_MS`.
    pub const NETWORK_RETRY_MS: u32 = 2_000;
    /// The send path's `RETRY_MS`.
    pub const RETRY_MS: u32 = 1_000;
    /// `net::api_deadline` for a small body.
    pub const REQUEST_DEADLINE_MS: u64 = 20_000;
    /// Envelopes the model lets a connection hold unread before a write blocks. A real socket
    /// holds bytes, not envelopes; this is an assumption of the model.
    pub const SOCKET_ENVELOPES: usize = 32;
    /// How often an app in front looks at its groups (`follow_private_groups`).
    pub const POLL_MS: u64 = 2_000;
    /// How often a computer whose app is in the background looks at each of its groups: at a
    /// random moment between these (`group_wakes::LOOK_AWAY`).
    pub const LOOK_AWAY_MS: (u64, u64) = (30_000, 90_000);
    /// The slots one pass over a group reads (`sync_native`).
    pub const SYNC_ROUNDS: u32 = 64;
    /// `messenger::KEYS_RETRY_MS`.
    pub const KEYS_RETRY_MS: u32 = 1_000;
    /// Modelled time for a new device to publish its keys.
    pub const KEYS_MS: u64 = 900;
    /// Modelled time for a wake-up to reach a phone.
    pub const PUSH_MS: u64 = 700;
    /// The services' `push_debounce_ms`.
    pub const PUSH_WINDOW_MS: u64 = 5_000;
    /// How long Apple and Google keep a push for a phone they can't reach: the newest one.
    pub const PUSH_KEPT_MS: u64 = 24 * 3_600 * 1_000;
    /// The api starts a group's wake-ups at random moments within this (`group_wake::SPREAD`).
    pub const WAKE_SPREAD_MS: u64 = 2_000;
    /// A device leaves its address with a group at a random moment within this after a change:
    /// in front (`group_wakes::IN_FRONT`), and in a pass (`pass::REGISTER`).
    pub const REGISTER_MS: u64 = 30_000;
    pub const REGISTER_PASS_MS: u64 = 8_000;
    /// How soon a device that was invited looks again for the change (`deferred::FIRST_LOOK`), and
    /// for how long. Written later than that, they are told again (`handout::FRESH`).
    pub const INVITE_LOOK_MS: u64 = 1_000;
    pub const INVITE_FRESH_MS: u64 = 20_000;
    /// How long a phone's app runs on after it is put away (`wentAway` on iOS), and at most, when
    /// it couldn't leave its addresses yet (`group_wakes::LEAVING`).
    pub const LEAVING_MS: u64 = 2_000;
    pub const LEAVING_MOST_MS: u64 = 8_000;
    /// How long it waits for one answer meanwhile, and before it asks again
    /// (`group_wakes::PATIENCE`, `TRY_AGAIN`).
    pub const LEAVING_ANSWER_MS: u64 = 3_000;
    pub const LEAVING_AGAIN_MS: u64 = 250;
    /// A device confirms its address again when it was woken and nothing was new, at most
    /// daily, or when its app is opened, at most weekly (`Renew`).
    pub const CONFIRM_WOKEN_MS: u64 = 24 * 3_600 * 1_000;
    pub const CONFIRM_OPENED_MS: u64 = 7 * 24 * 3_600 * 1_000;
    /// A group's addresses end after 25 days, with one last wake-up.
    pub const ADDRESSES_LAST_MS: u64 = 25 * 24 * 3_600 * 1_000;
    /// What the notification extension gives a pass.
    pub const PASS_BUDGET_MS: u64 = 20_000;
    /// `pass::QUIET`.
    pub const PASS_QUIET_MS: u64 = 800;
    /// `api.media.part_size`.
    pub const PART_SIZE: u64 = 16 << 20;
    /// `uploads::RETRY`, doubled each time.
    pub const FILE_RETRY_MS: u32 = 2_000;
    /// `uploads::TRIES`.
    pub const FILE_TRIES: u32 = 4;
    /// How long a call's stored offer is kept (`EXPIRES`, in seconds).
    pub const OFFER_LASTS_S: u32 = 60;
    /// The relay's `departure_timeout`: how long a room keeps a place, and stays after the last.
    pub const ROOM_LINGERS_MS: u64 = 20_000;
    /// Modelled time without new pictures before a tile says so.
    pub const STALL_MS: u64 = 600;
    /// Modelled speed of a link, when nothing else is said.
    pub const LINK_KBPS: u64 = 20_000;
    /// Modelled time for the store to commit.
    pub const STORE_MS: u64 = 4;
    /// Modelled time for the app to save.
    pub const SAVE_MS: u64 = 6;
    /// One save in this many meets a busy app…
    pub const SLOW_SAVE_ONE_IN: u64 = 50;
    /// …and takes up to this much longer: long enough for a reconnect to overtake it.
    pub const SLOW_SAVE_MS: u64 = 1_500;
    /// Modelled time for the router to tell a session.
    pub const ROUTE_MS: u64 = 2;
    /// Retransmission timeout of the modelled reliable connection.
    pub const RTO_MS: u64 = 200;
    /// Losses in a row after which the modelled connection is reset.
    pub const RESET_AFTER: u32 = 6;
}
use settings::{
    ACK_DELAY_MS, ADDRESSES_LAST_MS, DRAIN_PAGE, IDLE_TIMEOUT_MS, KEYS_RETRY_MS, LEAVING_AGAIN_MS,
    LEAVING_ANSWER_MS, LEAVING_MOST_MS, LEAVING_MS, LINK_KBPS, LIVE_INBOX, MAX_UNACKED,
    NETWORK_RETRY_MS, REQUEST_DEADLINE_MS, RESET_AFTER, RETRY_MS, ROUTE_MS, RTO_MS,
    SAFETY_SWEEP_MS, SAVE_MS, SLOW_SAVE_MS, SLOW_SAVE_ONE_IN, SOCKET_ENVELOPES, STORE_MS,
    WRITE_TIMEOUT_MS,
};

/// What an envelope refers to: never ciphertext, and nothing the service model may read.
const REFERENCE: &[u8; 16] = b"sim-envelope-ref";
/// The most a device's mailbox holds (`mailbox.max_per_device`'s default).
const MAX_PER_DEVICE: usize = 10_000;

/// A chat: a group, or the other person of a direct one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Chat {
    Direct(usize),
    Group(usize),
}

/// A logical message.
#[derive(Debug, Clone)]
pub(crate) struct Message {
    pub(crate) alias: String,
    pub(crate) fixture: String,
    pub(crate) author: usize,
    pub(crate) to: Chat,
    pub(crate) sent: u64,
    pub(crate) file: Option<File>,
}

/// What a packet carries, readable only at endpoints.
#[derive(Debug, Clone)]
pub(crate) enum Body {
    Message(usize),
    /// A sent message, for the author's own other devices.
    Transcript(usize),
    /// Receipts from `person`: per author, the messages and their level.
    Receipt {
        person: usize,
        marks: Vec<(usize, Level)>,
    },
    /// The group's members after a change, and its epoch: an entry of its log.
    Commit,
    /// An invitation: what a device needs to join with that change, sealed to it.
    Welcome {
        group: usize,
    },
    /// To the admins, in the group's log: this device is no longer on its account's list, take
    /// it out.
    Retire {
        group: usize,
        device: usize,
    },
    /// A reaction to a message, or its end.
    React {
        message: usize,
        person: usize,
        reaction: String,
    },
    /// New words for a message, by its author.
    Edit {
        message: usize,
        fixture: String,
        revision: u32,
    },
    /// What a device says about a call.
    Call {
        call: usize,
        signal: Signal,
        from: usize,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct Packet {
    pub(crate) body: Body,
    /// The device that made it (its own echo is let go).
    pub(crate) from: usize,
    pub(crate) label: String,
    pub(crate) chat: Chat,
    /// The group epoch it was sealed in, or the one a change makes.
    pub(crate) epoch: u64,
    /// Members after a change, and their devices in the group.
    pub(crate) members: Leaves,
    /// The slot of the change it belongs to.
    pub(crate) position: u64,
}

/// An outbox entry: durable on its device.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    packet: usize,
    key: [u8; 16],
    target: Target,
    attempts: u64,
    /// Kept until it goes (messages and queued receipts), or tried once.
    kept: bool,
    /// It has had its try; the outbox's timer or the next connection gives it another.
    waits: bool,
    /// Tries in a row that the service answered with another list of devices.
    pub(crate) tries: u8,
    cause: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    Person(usize),
    Own,
}

/// A message as one device has it.
#[derive(Debug, Clone)]
pub(crate) struct Row {
    pub(crate) shown_at: u64,
    pub(crate) read: bool,
    /// On the author's devices.
    pub(crate) outgoing: Option<Outgoing>,
    pub(crate) status: Option<Status>,
    pub(crate) file: Option<Have>,
    /// Who reacted, and how.
    pub(crate) reactions: BTreeMap<usize, String>,
    /// The words now, when they were changed, and how often.
    pub(crate) edited: Option<(String, u32)>,
    pub(crate) played: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum App {
    Running,
    Suspended,
    Stopped,
}

#[derive(Debug, Clone)]
pub(crate) struct Link {
    pub(crate) up: bool,
    pub(crate) latency: u64,
    pub(crate) jitter: u64,
    pub(crate) loss: u8,
    pub(crate) kbps: u64,
}

/// What a device's app keeps through a restart.
#[derive(Debug, Clone, Default)]
pub(crate) struct Disk {
    pub(crate) rows: BTreeMap<usize, Row>,
    pub(crate) outbox: BTreeMap<u64, Entry>,
    /// Receipts to send: (chat, message) to level.
    receipts: BTreeMap<(Chat, usize), (Level, u64)>,
    /// Receipts for a message this device does not have yet.
    early: BTreeMap<usize, Vec<(usize, Level)>>,
    /// Groups as this device has verified them.
    pub(crate) groups: BTreeMap<usize, Member>,
    /// What it has to post, oldest first.
    pub(crate) posts: Vec<Post>,
    /// A change of members it is making.
    pub(crate) change: Option<Change>,
    /// Those after it.
    pub(crate) changes: std::collections::VecDeque<Change>,
    /// Groups it is invited to, until their logs say that it was added.
    pub(crate) invites: BTreeMap<usize, Invite>,
    /// People's devices, as last read.
    pub(crate) lists: BTreeMap<usize, BTreeSet<usize>>,
    /// Files still to go up.
    pub(crate) uploads: Vec<Upload>,
    /// Calls that are over, how, and when.
    pub(crate) calls: Vec<(usize, String, u64)>,
}

#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts about a device, each named"
)]
#[derive(Debug, Clone)]
pub(crate) struct Device {
    pub(crate) app: App,
    pub(crate) link: Link,
    pub(crate) stalled: bool,
    pub(crate) open: Option<Chat>,
    pub(crate) disk: Disk,
    /// Bumped whenever the client or app restarts; older timers and saves are void.
    pub(crate) life: u64,
    pub(crate) conn: Option<usize>,
    pub(crate) connected: bool,
    /// Since when it is connected, and until when it was before. Meanwhile it follows its groups.
    pub(crate) connected_at: u64,
    pub(crate) followed_until: u64,
    inbound: Inbound,
    backoff: Backoff,
    ack_due: bool,
    receipts_due: bool,
    pub(crate) request: Option<usize>,
    outbox_wait: Option<Duration>,
    /// The pass over a group's log under way. The app does one thing on the network at a time.
    pub(crate) sync: Option<Sync>,
    /// Awake for a moment because of a wake-up; the app is not in front.
    pub(crate) pass: bool,
    /// When something last came during that, and when it began.
    pub(crate) heard_at: u64,
    pub(crate) woken_at: u64,
    /// It is being put away, and how long it may take over it.
    pub(crate) leaves_by: Option<u64>,
    /// The groups it hasn't read since: it may not close yet.
    pub(crate) to_read: BTreeSet<usize>,
    /// The pass is the phone's own look at its groups: no push, no connection, and nothing sent.
    pub(crate) looking: bool,
    /// A computer's app that isn't in front. It stays connected.
    pub(crate) behind: bool,
    /// Another push came during the pass: one more follows it.
    pub(crate) woken_again: bool,
    /// Groups it is about to leave its address with.
    pub(crate) registers: BTreeSet<usize>,
    /// Taken off its person's list.
    pub(crate) removed: bool,
    /// It has learned so, and signed out.
    pub(crate) gone: bool,
    /// The file going up or coming down, and a count that voids older timers.
    pub(crate) transfer: Option<Transfer>,
    pub(crate) transfers: u64,
    /// The call it is in, or that rings.
    pub(crate) live: Option<Live>,
    /// A call that goes on on another device of the same person.
    pub(crate) elsewhere: Option<(usize, usize)>,
    /// Groups waiting for their pass, and why.
    pub(crate) syncs: std::collections::VecDeque<(usize, u64)>,
    /// Groups whose next useful poll is already set.
    pub(crate) polls: BTreeSet<usize>,
    /// When the last save finishes: saves go one at a time.
    pub(crate) saving_until: u64,
    /// Envelopes in the connection while the app isn't reading.
    held: Vec<(Bytes, u64)>,
}

#[derive(Debug, Clone)]
struct Conn {
    device: usize,
    /// The device's end is open.
    client: bool,
    /// The service's end is open.
    server: bool,
    /// Frames in flight are lost.
    cut: bool,
    /// The service's order of its `Hello`s: a device's later connections have higher ones.
    opened: u64,
    to_client: u64,
    to_server: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct Session {
    pub(crate) conn: usize,
    /// When it began.
    since: u64,
    pub(crate) cursor: Cursor,
    pub(crate) acked: u64,
    window_full: bool,
    needs_drain: bool,
    lagged: bool,
    /// Envelopes written and not read by a stalled device.
    unread: usize,
    blocked: Option<u64>,
    inbox: usize,
}

/// A connection that ended with mail the device hadn't confirmed (`handover::settle`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Left {
    /// The highest `seq` it confirmed, and when the connection began.
    pub(crate) acked: u64,
    pub(crate) since: u64,
    /// Looks still to come.
    pub(crate) looks: u32,
    /// The service's stops until then: one that stops forgets it.
    pub(crate) stops: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct Stored {
    pub(crate) seq: u64,
    pub(crate) at: u64,
    pub(crate) packet: usize,
    /// The event that queued it.
    event: u64,
    /// When the service throws it away, when it was asked to.
    pub(crate) expires: u64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Mailbox {
    last_seq: u64,
    pub(crate) entries: std::collections::VecDeque<Stored>,
}

#[derive(Debug, Clone)]
struct Record {
    at: u64,
    devices: Vec<usize>,
    seqs: Vec<u64>,
}

#[derive(Debug, Clone)]
pub(crate) struct Server {
    pub(crate) up: bool,
    pub(crate) store_up: bool,
    pub(crate) boxes: Vec<Mailbox>,
    records: BTreeMap<[u8; 16], Record>,
    pub(crate) sessions: BTreeMap<usize, Session>,
    pub(crate) groups: Vec<Log>,
    /// The device lists the sending service uses, and the version of the signed ones.
    pub(crate) lists: Vec<BTreeSet<usize>>,
    pub(crate) versions: Vec<u64>,
    /// How far behind the signed lists it is.
    pub(crate) lag: u64,
    /// Devices whose keys can be fetched.
    pub(crate) keys: Vec<bool>,
    pub(crate) objects_up: bool,
    pub(crate) push_up: bool,
    pub(crate) media_up: bool,
    pub(crate) objects: BTreeMap<usize, Object>,
    pub(crate) rooms: BTreeMap<usize, Room>,
    /// When a device was last woken, and those with one more wake-up to come.
    pub(crate) woken: BTreeMap<usize, u64>,
    pub(crate) late: BTreeSet<usize>,
    /// Those whose one more is for a group: the push service sends it without looking.
    pub(crate) late_groups: BTreeSet<usize>,
    /// Pushes Apple or Google keep for a phone without a signal, and since when.
    pub(crate) kept: BTreeMap<usize, u64>,
    /// `Hello`s sent.
    opened: u64,
    /// How often the delivery service stopped: what it only had in mind went with it.
    pub(crate) stops: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct Request {
    pub(crate) device: usize,
    entry: Option<u64>,
    what: Ask,
    dead: bool,
    life: u64,
    sent: u64,
    at: u64,
}

#[derive(Debug, Clone)]
pub(crate) enum Ask {
    /// A send to mailboxes.
    Send(Bytes),
    /// `POST /v1/log`.
    Log(Bytes),
    /// A new signed device list.
    Sign { device: usize, add: bool },
    /// Reads a person's list; `extra` were too many for the service.
    List {
        person: usize,
        extra: BTreeSet<usize>,
    },
    /// A ticket for a call's room.
    Room { call: usize },
}

/// An HTTPS answer.
#[derive(Debug, Clone)]
pub(crate) enum Reply {
    /// A `SendResult`.
    Send(Bytes),
    /// The log's: a status and a body.
    Log(u16, Bytes),
    /// Whether it was done.
    Done(bool),
}

#[derive(Debug, Clone)]
pub(crate) struct Armed {
    pub(crate) hook: Hook,
    pub(crate) device: usize,
    pub(crate) covers: Option<String>,
    pub(crate) left: u32,
    pub(crate) effect: Effect,
    delay: u64,
    event: u64,
}

#[derive(Debug, Clone)]
pub(crate) enum Task {
    Dial {
        device: usize,
        life: u64,
        cause: u64,
    },
    Accept {
        conn: usize,
        cause: u64,
    },
    ToClient {
        conn: usize,
        frame: Bytes,
        cause: u64,
    },
    ToServer {
        conn: usize,
        frame: Bytes,
        cause: u64,
    },
    Save {
        device: usize,
        life: u64,
        seq: u64,
        packet: usize,
        cause: u64,
    },
    AckTimer {
        device: usize,
        life: u64,
    },
    ReceiptTimer {
        device: usize,
        life: u64,
    },
    OutboxTimer {
        device: usize,
        life: u64,
    },
    Request {
        request: usize,
    },
    Commit {
        request: usize,
        cause: u64,
    },
    Answer {
        request: usize,
        reply: Reply,
        cause: u64,
    },
    /// The app's look at a group that will find something.
    Poll {
        device: usize,
        life: u64,
        group: usize,
    },
    Deadline {
        request: usize,
    },
    List {
        person: usize,
        cause: u64,
    },
    Keys {
        device: usize,
        cause: u64,
    },
    Push {
        device: usize,
        cause: u64,
    },
    LatePush {
        device: usize,
    },
    /// The service looks again at mail it handed over on a connection that ended.
    Handover {
        device: usize,
        left: Left,
    },
    /// An app on its way out has waited long enough for this answer.
    Hurry {
        request: usize,
    },
    /// It tries again what failed.
    LeaveAgain {
        device: usize,
        life: u64,
    },
    /// The device leaves its address with a group.
    Register {
        device: usize,
        life: u64,
        group: usize,
    },
    /// A group's addresses are 25 days old.
    AddressesEnd {
        group: usize,
        since: u64,
    },
    /// The push service opens an address left with a group.
    GroupWake {
        device: usize,
        cause: u64,
    },
    PassEnd {
        device: usize,
        life: u64,
    },
    Piece {
        device: usize,
        ticket: u64,
        arrived: bool,
    },
    AgainPiece {
        device: usize,
        ticket: u64,
    },
    RingOver {
        device: usize,
        call: usize,
    },
    Leg {
        device: usize,
        call: usize,
        cause: u64,
    },
    LegBack {
        device: usize,
        call: usize,
        cause: u64,
    },
    LegGone {
        device: usize,
        call: usize,
        since: u64,
    },
    Stall {
        device: usize,
        call: usize,
        cause: u64,
    },
    RoomOver {
        call: usize,
    },
    Notice {
        device: usize,
        seq: u64,
        cause: u64,
    },
    Sweep {
        device: usize,
        conn: usize,
    },
    Retry {
        device: usize,
        conn: usize,
    },
    Idle {
        conn: usize,
    },
    WriteTimeout {
        device: usize,
        conn: usize,
        since: u64,
    },
}

impl Task {
    /// The same task with no cause: what caused it is before the story starts.
    fn fresh(mut self) -> Self {
        if let Self::Dial { cause, .. }
        | Self::Accept { cause, .. }
        | Self::ToClient { cause, .. }
        | Self::ToServer { cause, .. } = &mut self
        {
            *cause = 0;
        }
        self
    }

    /// The order of things due at the same moment: what arrives, then what finishes, then what
    /// was only waiting for time to pass.
    const fn phase(&self) -> u8 {
        match self {
            Self::Accept { .. }
            | Self::ToClient { .. }
            | Self::ToServer { .. }
            | Self::Request { .. }
            | Self::Answer { .. }
            | Self::Push { .. }
            | Self::GroupWake { .. }
            | Self::Leg { .. }
            | Self::LegBack { .. }
            | Self::Notice { .. } => 1,
            Self::Save { .. }
            | Self::Commit { .. }
            | Self::List { .. }
            | Self::Keys { .. }
            | Self::Piece { .. } => 2,
            Self::Dial { .. }
            | Self::AckTimer { .. }
            | Self::ReceiptTimer { .. }
            | Self::OutboxTimer { .. }
            | Self::Poll { .. }
            | Self::LatePush { .. }
            | Self::Handover { .. }
            | Self::Register { .. }
            | Self::Hurry { .. }
            | Self::LeaveAgain { .. }
            | Self::AddressesEnd { .. }
            | Self::PassEnd { .. }
            | Self::AgainPiece { .. }
            | Self::RingOver { .. }
            | Self::LegGone { .. }
            | Self::Stall { .. }
            | Self::RoomOver { .. }
            | Self::Deadline { .. }
            | Self::Sweep { .. }
            | Self::Retry { .. }
            | Self::Idle { .. }
            | Self::WriteTimeout { .. } => 3,
        }
    }
}

/// Why a command was refused. The world is unchanged.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Refusal(pub String);

fn no(why: impl Into<String>) -> Refusal {
    Refusal(why.into())
}

/// A deliberate mistake, for proving that the checks see it.
#[cfg(feature = "planted-defects")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Defect {
    /// The app shows a message again when its ID is already known.
    ShowsCopies,
    /// The app confirms an envelope before it is saved.
    AcksBeforeSaving,
    /// The service answers before the store commits.
    RepliesBeforeStoring,
    /// The service stores a message for whichever devices the sender names.
    TakesOldLists,
    /// The app shows a file without checking it.
    OpensAlteredFiles,
    /// The service keeps a call's offer past its minute, and the phone rings for it.
    RingsWhenever,
    /// A group's room stays open when its members change.
    KeepsOldRooms,
    /// The app takes an empty slot of a group's log for the end, however long it was away.
    TrustsSilence,
    /// A group's addresses end, at a change of members or after 25 days, without a last wake-up.
    ForgetsAddresses,
    /// A change of members doesn't carry what the others need to follow it: its author sends
    /// them that after.
    KeysComeAfter,
    /// Mail handed to an app as it closes counts as arrived: nobody is woken for it.
    ForgetsClosing,
    /// An app that is put away goes on waiting for an answer that was lost, and closes over it.
    WaitsAsItCloses,
}

/// A running world. Cloning it is a checkpoint.
#[derive(Debug, Clone)]
pub struct Engine {
    pub(crate) world: World,
    pub(crate) now: u64,
    queue: BTreeMap<(u64, u8, u64), Task>,
    next_task: u64,
    pub(crate) events: Vec<Event>,
    pub(crate) messages: Vec<Message>,
    pub(crate) packets: Vec<Packet>,
    pub(crate) devices: Vec<Device>,
    conns: Vec<Conn>,
    pub(crate) server: Server,
    /// Who is in each group now: what the simulator knows and no service does.
    pub(crate) rosters: Vec<Leaves>,
    pub(crate) calls: Vec<Call>,
    pub(crate) requests: Vec<Request>,
    pub(crate) hooks: Vec<Armed>,
    hits: u64,
    pub(crate) read_receipts: Vec<bool>,
    next_entry: u64,
    net: Stream,
    /// When devices answer a change of a group, and when a group's wake-ups start.
    pub(crate) wakes: Stream,
    pub(crate) timing: Stream,
    keys: Stream,
    steps: u64,
    limits: Limits,
    #[cfg(feature = "planted-defects")]
    defect: Option<Defect>,
}

pub(crate) fn ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// A person's account ID in this run.
pub(crate) fn account(person: usize) -> Account {
    let mut a = *b"sim-account-0000";
    a[12..].copy_from_slice(&u32::try_from(person).unwrap_or(u32::MAX).to_be_bytes());
    a
}

pub(crate) fn device_id(device: usize) -> DeviceId {
    let mut d = *b"sim-device--0000";
    d[12..].copy_from_slice(&u32::try_from(device).unwrap_or(u32::MAX).to_be_bytes());
    DeviceId::from_bytes(d)
}

pub(crate) fn device_of(id: &DeviceId) -> Option<usize> {
    let (tag, n) = id.as_bytes().split_at_checked(12)?;
    (tag == b"sim-device--").then_some(())?;
    usize::try_from(u32::from_be_bytes(n.try_into().ok()?)).ok()
}

pub(crate) fn envelope(packet: usize) -> Bytes {
    let mut b = REFERENCE.to_vec();
    b.extend_from_slice(&u64::try_from(packet).unwrap_or(u64::MAX).to_be_bytes());
    b.into()
}

pub(crate) fn packet_of(envelope: &[u8]) -> Option<usize> {
    let n = envelope.strip_prefix(REFERENCE.as_slice())?;
    usize::try_from(u64::from_be_bytes(n.try_into().ok()?)).ok()
}

impl Engine {
    /// A world at rest: every device online and connected, nothing waiting.
    #[must_use]
    pub fn new(world: World, seed: u64) -> Self {
        let n = world.devices.len();
        let rosters: Vec<Leaves> = world
            .groups
            .iter()
            .map(|g| Leaves {
                people: g.members.iter().copied().collect(),
                leaves: g
                    .members
                    .iter()
                    .flat_map(|p| world.people[*p].devices.iter().copied())
                    .collect(),
            })
            .collect();
        let lists: Vec<BTreeSet<usize>> = world
            .people
            .iter()
            .map(|p| p.devices.iter().copied().collect())
            .collect();
        let devices = (0..n)
            .map(|d| {
                let spare = world.devices[d].spare;
                let mine = rosters
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| m.leaves.contains(&d))
                    .map(|(g, m)| (g, Self::first_members(m)))
                    .collect();
                Device {
                    app: if spare { App::Stopped } else { App::Running },
                    link: Link {
                        up: true,
                        latency: 40,
                        jitter: 15,
                        loss: 0,
                        kbps: LINK_KBPS,
                    },
                    stalled: false,
                    open: None,
                    disk: Disk {
                        groups: mine,
                        lists: lists.iter().cloned().enumerate().collect(),
                        ..Disk::default()
                    },
                    life: 0,
                    conn: None,
                    connected: false,
                    connected_at: 0,
                    followed_until: 0,
                    inbound: Inbound::new(0),
                    backoff: Backoff::new(BackoffConfig::default()),
                    ack_due: false,
                    receipts_due: false,
                    request: None,
                    outbox_wait: None,
                    sync: None,
                    syncs: std::collections::VecDeque::new(),
                    polls: BTreeSet::new(),
                    pass: false,
                    looking: false,
                    behind: false,
                    heard_at: 0,
                    woken_at: 0,
                    leaves_by: None,
                    to_read: BTreeSet::new(),
                    woken_again: false,
                    registers: BTreeSet::new(),
                    removed: false,
                    gone: false,
                    transfer: None,
                    transfers: 0,
                    live: None,
                    elsewhere: None,
                    saving_until: 0,
                    held: Vec::new(),
                }
            })
            .collect();
        let mut e = Self {
            now: 0,
            queue: BTreeMap::new(),
            next_task: 0,
            events: Vec::new(),
            messages: Vec::new(),
            packets: Vec::new(),
            devices,
            conns: Vec::new(),
            server: Server {
                up: true,
                store_up: true,
                boxes: vec![Mailbox::default(); n],
                records: BTreeMap::new(),
                sessions: BTreeMap::new(),
                groups: rosters.iter().map(|r| Log::of(r, &world)).collect(),
                versions: vec![1; lists.len()],
                lists,
                lag: 0,
                keys: world.devices.iter().map(|d| !d.spare).collect(),
                objects_up: true,
                push_up: true,
                media_up: true,
                objects: BTreeMap::new(),
                rooms: BTreeMap::new(),
                woken: BTreeMap::new(),
                late: BTreeSet::new(),
                late_groups: BTreeSet::new(),
                kept: BTreeMap::new(),
                opened: 0,
                stops: 0,
            },
            rosters,
            calls: Vec::new(),
            requests: Vec::new(),
            hooks: Vec::new(),
            hits: 0,
            read_receipts: vec![true; world.people.len()],
            next_entry: 0,
            net: Stream::new(seed, "net"),
            timing: Stream::new(seed, "timing"),
            wakes: Stream::new(seed, "wake-ups"),
            keys: Stream::new(seed, "idempotency-labels"),
            steps: 0,
            limits: Limits::DEFAULT,
            world,
            #[cfg(feature = "planted-defects")]
            defect: None,
        };
        // Every connection is made through the handshake itself, before time starts.
        for d in 0..n {
            e.dial(d, 0);
        }
        // Until every device is connected and every greeting has arrived.
        while !e.quiet() {
            if e.step().is_none() {
                break;
            }
        }
        e.rebase();
        for group in 0..e.server.groups.len() {
            e.after(ADDRESSES_LAST_MS, Task::AddressesEnd { group, since: 0 });
        }
        e
    }

    /// Makes now the start: the opening handshakes are set-up, not part of the story.
    fn rebase(&mut self) {
        let start = self.now;
        self.queue = std::mem::take(&mut self.queue)
            .into_iter()
            .map(|((t, p, n), task)| ((t.saturating_sub(start), p, n), task.fresh()))
            .collect();
        self.now = 0;
        self.steps = 0;
        self.events.clear();
        for c in &mut self.conns {
            c.to_client = 0;
            c.to_server = 0;
        }
    }

    /// Plants a deliberate mistake.
    #[cfg(feature = "planted-defects")]
    pub const fn plant(&mut self, d: Defect) {
        self.defect = Some(d);
    }

    #[cfg(feature = "planted-defects")]
    pub(crate) fn has(&self, d: Defect) -> bool {
        self.defect == Some(d)
    }

    /// Virtual time.
    #[must_use]
    pub const fn now(&self) -> u64 {
        self.now
    }

    /// Scheduler steps so far.
    #[must_use]
    pub const fn steps(&self) -> u64 {
        self.steps
    }

    /// Everything observed.
    #[must_use]
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// The world it started from.
    #[must_use]
    pub const fn world(&self) -> &World {
        &self.world
    }

    /// How many faults fired.
    #[must_use]
    pub const fn hook_hits(&self) -> u64 {
        self.hits
    }

    /// Whether an armed fault is still waiting.
    #[must_use]
    pub fn hooks_waiting(&self) -> bool {
        self.hooks.iter().any(|h| h.left > 0)
    }

    /// When the next thing is due.
    #[must_use]
    pub fn next_due(&self) -> Option<u64> {
        self.queue.first_key_value().map(|((t, _, _), _)| *t)
    }

    /// Whether nothing more will reach a device by itself: no message, receipt or ACK is on its
    /// way, and no session has something to send that only its safety sweep would find.
    #[must_use]
    pub fn quiet(&self) -> bool {
        self.at_rest(false)
    }

    /// Whether nothing will happen before the next command, except that devices without a signal
    /// try to connect.
    #[must_use]
    pub fn uneventful(&self) -> bool {
        self.at_rest(true)
    }

    fn at_rest(&self, dials_in_vain: bool) -> bool {
        let still = self.queue.values().all(|t| match t {
            Task::Dial { device, .. } => dials_in_vain && !self.devices[*device].link.up,
            Task::Sweep { .. }
            | Task::Idle { .. }
            | Task::RoomOver { .. }
            | Task::AddressesEnd { .. } => true,
            // It is back, and has the mail or gets it from its session.
            Task::Handover { device, .. } => self.server.sessions.contains_key(device),
            // A place that was taken again, or a ring that was answered: nothing will come of it.
            Task::RingOver { device, call } => !self.rings(*device, *call),
            Task::LegGone {
                device,
                call,
                since,
            } => !self.waits_for_leg(*device, *call, *since),
            // A request nobody will answer: the device goes on when it gives up.
            Task::Deadline { request } => {
                self.devices[self.requests[*request].device].request != Some(*request)
            }
            _ => false,
        });
        still
            && self.server.sessions.iter().all(|(d, s)| {
                self.server.boxes[*d]
                    .entries
                    .back()
                    .is_none_or(|e| e.seq <= s.cursor.last_sent())
            })
    }

    pub(crate) fn at(&mut self, due: u64, task: Task) {
        self.next_task += 1;
        self.queue
            .insert((due.max(self.now), task.phase(), self.next_task), task);
    }

    pub(crate) fn after(&mut self, wait: u64, task: Task) {
        self.at(self.now.saturating_add(wait), task);
    }

    /// Records an observation; the caller fills in what it knows.
    pub(crate) fn see(
        &mut self,
        kind: Kind,
        actor: &str,
        parents: &[u64],
        fill: impl FnOnce(&mut Event),
    ) -> u64 {
        let id = u64::try_from(self.events.len())
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        let mut e = Event {
            id,
            parents: parents
                .iter()
                .copied()
                .filter(|p| *p > 0)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            t: self.now,
            kind,
            actor: actor.to_owned(),
            device: None,
            item: None,
            chat: None,
            seq: None,
            n: None,
            outcome: None,
        };
        fill(&mut e);
        self.events.push(e);
        id
    }

    pub(crate) fn see_at(
        &mut self,
        kind: Kind,
        device: usize,
        parents: &[u64],
        fill: impl FnOnce(&mut Event),
    ) -> u64 {
        let alias = self.world.devices[device].alias.clone();
        self.see(kind, &alias, parents, fill)
    }

    pub(crate) fn serve(
        &mut self,
        kind: Kind,
        device: usize,
        parents: &[u64],
        fill: impl FnOnce(&mut Event),
    ) -> u64 {
        let alias = self.world.devices[device].alias.clone();
        self.see(kind, "delivery", parents, |e| {
            e.device = Some(alias);
            fill(e);
        })
    }

    pub(crate) fn chat_alias(&self, viewer: usize, chat: Chat) -> String {
        match chat {
            Chat::Group(g) => self.world.groups[g].alias.clone(),
            Chat::Direct(p) => {
                let _ = viewer;
                self.world.people[p].alias.clone()
            }
        }
    }

    /// Takes the next due thing and does it. `None` when nothing is scheduled.
    pub fn step(&mut self) -> Option<u64> {
        let ((t, _, _), task) = self.queue.pop_first()?;
        self.now = t;
        self.steps += 1;
        self.run(task);
        Some(t)
    }

    /// Moves time on without doing anything (nothing was due before `t`).
    pub fn idle_until(&mut self, t: u64) {
        if self.next_due().is_none_or(|d| d > t) {
            self.now = self.now.max(t);
        }
    }

    // ------------------------------------------------------------ commands

    /// Applies a command now, or refuses it with a reason and changes nothing.
    ///
    /// # Errors
    /// [`Refusal`].
    pub fn apply(&mut self, c: &Command) -> Result<u64, Refusal> {
        c.check(&self.world).map_err(|e| no(e.to_string()))?;
        self.allowed(c)?;
        let (name, device) = describe(c);
        let cause = self.see(Kind::Command, "control", &[], |e| {
            e.outcome = Some(name.into());
            e.device = device;
            e.n = switch(c);
        });
        self.perform(c, cause);
        Ok(cause)
    }

    fn dev(&self, alias: &str) -> usize {
        self.world.device(alias).unwrap_or(0)
    }

    fn chat_from(&self, to: &str) -> Chat {
        self.world.group(to).map_or_else(
            || Chat::Direct(self.world.who(to).unwrap_or(0)),
            Chat::Group,
        )
    }

    fn allowed(&self, c: &Command) -> Result<(), Refusal> {
        let running = |d: usize, what: &str| {
            (self.devices[d].app == App::Running)
                .then_some(())
                .ok_or_else(|| no(format!("the app isn't open, so it can't {what}")))
        };
        match c {
            Command::Disconnect { device } if !self.devices[self.dev(device)].link.up => {
                Err(no("it already has no signal"))
            }
            Command::Reconnect { device } if self.devices[self.dev(device)].link.up => {
                Err(no("it already has a signal"))
            }
            Command::Suspend { device } => running(self.dev(device), "be put away"),
            Command::Background { device } => {
                let d = self.dev(device);
                running(d, "go to the background")?;
                if self.world.devices[d].platform.is_woken_by_push() {
                    return Err(no("a phone's app is put away instead"));
                }
                (!self.devices[d].behind)
                    .then_some(())
                    .ok_or_else(|| no("it is already in the background"))
            }
            Command::Look { device } => {
                let d = self.dev(device);
                if !self.world.devices[d].platform.is_woken_by_push() {
                    Err(no("only a phone looks by itself"))
                } else if self.devices[d].app != App::Suspended {
                    Err(no("the app isn't put away"))
                } else if !self.devices[d].link.up {
                    Err(no("it has no signal"))
                } else {
                    Ok(())
                }
            }
            Command::Resume { device }
                if self.devices[self.dev(device)].app != App::Suspended
                    && !self.devices[self.dev(device)].behind
                    && !self.devices[self.dev(device)].pass =>
            {
                Err(no("the app isn't put away"))
            }
            Command::Crash { device } if self.devices[self.dev(device)].app == App::Stopped => {
                Err(no("the app is already closed"))
            }
            Command::Start { device } if self.devices[self.dev(device)].app != App::Stopped => {
                Err(no("the app is already open"))
            }
            Command::Start { device } if !self.is_linked(self.dev(device)) => {
                Err(no("this device isn't linked to an account"))
            }
            Command::Stall { device, .. } => running(self.dev(device), "stop reading"),
            Command::Send { from, to, id, .. } | Command::SendFile { from, to, id, .. } => {
                let d = self.dev(from);
                running(d, "send")?;
                if self.messages.iter().any(|m| m.alias == *id) {
                    return Err(no(format!("there is already a message `{id}`")));
                }
                match self.chat_from(to) {
                    Chat::Direct(p) if p == self.world.devices[d].person => {
                        Err(no("a message to yourself isn't part of this simulation"))
                    }
                    Chat::Group(g) if !self.in_group(d, g) => {
                        Err(no("this device isn't in the group any more"))
                    }
                    Chat::Group(g) if !self.may_write(d, g) => {
                        Err(no("only its owner writes in this group"))
                    }
                    _ => Ok(()),
                }
            }
            Command::Open { device, .. } => running(self.dev(device), "open a chat"),
            Command::AlterFile { id } => self
                .message(id)
                .and_then(|m| self.server.objects.get(&m))
                .filter(|o| o.whole)
                .map(|_| ())
                .ok_or_else(|| no("the store has no such file now")),
            Command::React { device, id, .. } | Command::Play { device, id } => {
                let d = self.dev(device);
                running(d, "do that")?;
                let m = self
                    .message(id)
                    .filter(|m| self.devices[d].disk.rows.contains_key(m))
                    .ok_or_else(|| no("that message isn't on this device"))?;
                let reacts = matches!(c, Command::React { .. });
                match self.messages[m].to {
                    Chat::Group(g) if reacts && !self.may_write(d, g) => {
                        Err(no("only its owner writes in this group"))
                    }
                    _ => Ok(()),
                }
            }
            Command::Edit { device, id, .. } => {
                let d = self.dev(device);
                running(d, "do that")?;
                let me = self.world.devices[d].person;
                self.message(id)
                    .filter(|m| {
                        self.messages[*m].author == me && self.devices[d].disk.rows.contains_key(m)
                    })
                    .map(|_| ())
                    .ok_or_else(|| no("only its author can change a message"))
            }
            Command::LinkDevice { by, device } | Command::Revoke { by, device } => {
                let (b, d) = (self.dev(by), self.dev(device));
                running(b, "change its devices")?;
                let add = matches!(c, Command::LinkDevice { .. });
                let person = self.world.devices[b].person;
                if self.world.devices[d].person != person {
                    return Err(no("that device belongs to someone else"));
                }
                if self.world.people[person].devices.first() != Some(&b) {
                    return Err(no("only the main device signs the list"));
                }
                if b == d {
                    return Err(no("the main device can't change itself"));
                }
                if self.devices[d].removed {
                    // Linked again, it would be another device with keys of its own.
                    return Err(no("a device that was removed can't come back as itself"));
                }
                if self.is_linked(d) == add {
                    return Err(no(if add {
                        "it is linked already"
                    } else {
                        "it isn't linked"
                    }));
                }
                if self.devices[b].request.is_some() || !self.devices[b].connected {
                    return Err(no("this needs a connection with nothing else on its way"));
                }
                Ok(())
            }
            Command::Invite { by, group, device } => {
                let (b, d, g) = (
                    self.dev(by),
                    self.dev(device),
                    self.world.group(group).unwrap_or(0),
                );
                running(b, "change the group")?;
                if !self.in_group(b, g) {
                    return Err(no("this device isn't in the group"));
                }
                if self.world.devices[b].person != self.world.devices[d].person
                    || !self.is_linked(d)
                {
                    return Err(no(
                        "only a linked device of the same person can be brought in",
                    ));
                }
                if self.rosters[g].leaves.contains(&d) {
                    return Err(no("it is in the group already"));
                }
                if !self.server.keys[d] || !self.devices[b].connected || self.posts_waiting(b) {
                    return Err(no(
                        "this needs its keys, and a connection with nothing else on its way",
                    ));
                }
                Ok(())
            }
            Command::Call { from, to, id, .. } => {
                let d = self.dev(from);
                running(d, "call")?;
                if self.devices[d].live.is_some() {
                    return Err(no("this device is in a call already"));
                }
                if self.calls.iter().any(|x| x.alias == *id) {
                    return Err(no(format!("there is already a call `{id}`")));
                }
                match self.chat_from(to) {
                    Chat::Direct(p) if p == self.world.devices[d].person => {
                        Err(no("nobody calls themselves"))
                    }
                    Chat::Group(g) if !self.may_write(d, g) => {
                        Err(no("only its owner writes in this group"))
                    }
                    Chat::Group(g) if !self.in_group(d, g) => {
                        Err(no("this device isn't in the group"))
                    }
                    _ if !self.devices[d].link.up || self.devices[d].request.is_some() => {
                        Err(no("this needs a connection with nothing else on its way"))
                    }
                    _ => Ok(()),
                }
            }
            Command::Answer { device } => {
                let d = self.dev(device);
                if self.devices[d]
                    .live
                    .as_ref()
                    .is_none_or(|l| l.phase != crate::calls::Phase::Incoming)
                {
                    return Err(no("nothing rings here"));
                }
                if !self.devices[d].link.up || self.devices[d].request.is_some() {
                    return Err(no("this needs a connection with nothing else on its way"));
                }
                Ok(())
            }
            Command::HangUp { device }
            | Command::Mute { device, .. }
            | Command::Camera { device, .. } => self.devices[self.dev(device)]
                .live
                .as_ref()
                .map(|_| ())
                .ok_or_else(|| no("this device isn't in a call")),
            Command::SwitchHere { device } => {
                let d = self.dev(device);
                running(d, "carry the call on")?;
                if self.devices[d].live.is_some() || self.devices[d].elsewhere.is_none() {
                    return Err(no(
                        "no call of this person goes on elsewhere, as this device knows",
                    ));
                }
                if !self.devices[d].link.up || self.devices[d].request.is_some() {
                    return Err(no("this needs a connection with nothing else on its way"));
                }
                Ok(())
            }
            Command::Remove { by, group, person } | Command::Add { by, group, person } => {
                let (d, g) = (self.dev(by), self.world.group(group).unwrap_or(0));
                let p = self.world.who(person).unwrap_or(0);
                running(d, "change the group")?;
                let owner = self.world.groups[g].members.first().copied();
                if owner != Some(self.world.devices[d].person) {
                    return Err(no("only the group's owner can change its members here"));
                }
                if !self.in_group(d, g) {
                    return Err(no("this device isn't in the group any more"));
                }
                if !self.devices[d].connected || self.posts_waiting(d) {
                    return Err(no("this needs a connection with nothing else on its way"));
                }
                let member = self.rosters[g].people.contains(&p);
                match c {
                    Command::Remove { .. } if !member => Err(no("they aren't in the group")),
                    Command::Remove { .. } if owner == Some(p) => {
                        Err(no("the owner can't remove themselves here"))
                    }
                    Command::Add { .. } if member => Err(no("they are already in the group")),
                    _ => Ok(()),
                }
            }
            Command::Review { device, id, .. } => {
                let d = self.dev(device);
                running(d, "decide")?;
                self.messages
                    .iter()
                    .position(|m| m.alias == *id)
                    .and_then(|m| self.held(d, m))
                    .map(|_| ())
                    .ok_or_else(|| no("that message isn't waiting for a decision"))
            }
            Command::Service { service, up } => {
                let is = match service {
                    Service::Delivery => self.server.up,
                    Service::Store => self.server.store_up,
                    Service::Objects => self.server.objects_up,
                    Service::Push => self.server.push_up,
                    Service::Media => self.server.media_up,
                };
                (is != *up)
                    .then_some(())
                    .ok_or_else(|| no("it is already so"))
            }
            Command::Arm {
                covers: Some(m), ..
            } if m.is_empty() => Err(no("covers nothing")),
            _ => Ok(()),
        }
    }

    fn perform(&mut self, c: &Command, cause: u64) {
        let front = self.used(c, cause);
        self.carry_out(c, cause);
        // What it is told to do goes first; then it catches up.
        if let Some((d, id)) = front.filter(|(d, _)| self.devices[*d].connected) {
            self.try_again(d, id);
            self.sync_all(d, id);
            self.transfer(d, id);
        }
    }

    fn carry_out(&mut self, c: &Command, cause: u64) {
        match c {
            Command::Disconnect { device } => self.route_down(self.dev(device), cause),
            Command::Reconnect { device } => self.route_up(self.dev(device), cause),
            Command::Suspend { device } => self.suspend(self.dev(device), cause),
            Command::Background { device } => {
                let d = self.dev(device);
                self.devices[d].behind = true;
                self.devices[d].open = None;
                self.see_at(Kind::Behind, d, &[cause], |_| {});
            }
            Command::Look { device } => self.look_by_itself(self.dev(device), cause),
            // One on its way out was put away first: it opens again.
            Command::Resume { device }
                if self.devices[self.dev(device)].behind
                    && !self.devices[self.dev(device)].pass =>
            {
                let d = self.dev(device);
                self.devices[d].behind = false;
                let id = self.see_at(Kind::Started, d, &[cause], |_| {});
                if self.devices[d].connected {
                    self.sync_all(d, id);
                }
            }
            Command::Resume { device } | Command::Start { device } => {
                self.start(self.dev(device), cause);
            }
            Command::Crash { device } => self.crash(self.dev(device), cause),
            Command::Stall { device, on } => self.stall(self.dev(device), *on, cause),
            Command::Send {
                from,
                to,
                fixture,
                id,
            } => self.submit(self.dev(from), self.chat_from(to), fixture, id, None, cause),
            Command::SendFile {
                from,
                to,
                fixture,
                id,
                bytes,
            } => {
                let file = Self::file_of(*bytes);
                self.submit(
                    self.dev(from),
                    self.chat_from(to),
                    fixture,
                    id,
                    Some(file),
                    cause,
                );
            }
            Command::AlterFile { id } => {
                if let Some(m) = self.message(id)
                    && let Some(o) = self.server.objects.get_mut(&m)
                {
                    o.altered = true;
                    let label = id.clone();
                    self.see(Kind::FileAltered, "objects", &[cause], |e| {
                        e.item = Some(label);
                    });
                }
            }
            Command::React {
                device,
                id,
                reaction,
            } => {
                if let Some(m) = self.message(id) {
                    self.react(self.dev(device), m, reaction, cause);
                }
            }
            Command::Edit {
                device,
                id,
                fixture,
            } => {
                if let Some(m) = self.message(id) {
                    self.edit(self.dev(device), m, fixture, cause);
                }
            }
            Command::Play { device, id } => {
                if let Some(m) = self.message(id) {
                    self.play(self.dev(device), m, cause);
                }
            }
            Command::LinkDevice { by, device } => {
                self.sign_list(self.dev(by), self.dev(device), true, cause);
            }
            Command::Revoke { by, device } => {
                self.sign_list(self.dev(by), self.dev(device), false, cause);
            }
            Command::Invite { by, group, device } => {
                let (g, d) = (self.world.group(group).unwrap_or(0), self.dev(device));
                self.change(self.dev(by), g, Op::AddDevice(d), cause);
            }
            Command::Directory { lag_ms } => self.server.lag = u64::from(*lag_ms),
            Command::Call {
                from,
                to,
                video,
                id,
            } => self.call(self.dev(from), self.chat_from(to), *video, id, cause),
            Command::Answer { device } => self.pick_up(self.dev(device), cause),
            Command::HangUp { device } => self.hang_up(self.dev(device), cause),
            Command::Mute { device, on } => self.switch_media(self.dev(device), false, *on, cause),
            Command::Camera { device, on } => self.switch_media(self.dev(device), true, *on, cause),
            Command::SwitchHere { device } => self.switch_here(self.dev(device), cause),
            Command::Open { device, chat } => {
                let (d, chat) = (self.dev(device), self.chat_from(chat));
                self.devices[d].open = Some(chat);
                self.read(d, chat, cause);
                if let Chat::Group(g) = chat {
                    // What it hasn't read yet is fetched as the chat opens.
                    self.look(d, g, cause);
                }
            }
            Command::Close { device } => {
                let d = self.dev(device);
                self.devices[d].open = None;
            }
            Command::ReadReceipts { person, on } => {
                let p = self.world.who(person).unwrap_or(0);
                self.read_receipts[p] = *on;
                for d in self.world.people[p].devices.clone() {
                    let all: Vec<usize> = self.devices[d].disk.rows.keys().copied().collect();
                    for m in all {
                        self.settle(d, m, &[cause]);
                    }
                }
            }
            Command::Remove { by, group, person } | Command::Add { by, group, person } => {
                let (d, group) = (self.dev(by), self.world.group(group).unwrap_or(0));
                let person = self.world.who(person).unwrap_or(0);
                let add = matches!(c, Command::Add { .. });
                self.change(
                    d,
                    group,
                    if add {
                        Op::Add(person)
                    } else {
                        Op::Remove(person)
                    },
                    cause,
                );
            }
            Command::Review { device, id, send } => {
                let d = self.dev(device);
                if let Some(m) = self.messages.iter().position(|m| m.alias == *id) {
                    self.review(d, m, *send, cause);
                }
            }
            Command::Link {
                device,
                latency_ms,
                jitter_ms,
                loss_percent,
                kbps,
            } => {
                let d = self.dev(device);
                let l = &mut self.devices[d].link;
                l.kbps = kbps.map_or(LINK_KBPS, u64::from);
                l.latency = u64::from(*latency_ms);
                l.jitter = u64::from(*jitter_ms);
                l.loss = *loss_percent;
            }
            Command::Arm {
                hook,
                device,
                covers,
                times,
                effect,
                delay_ms,
            } => {
                let d = self.dev(device);
                let event = self.see_at(Kind::HookArmed, d, &[cause], |e| {
                    e.item.clone_from(covers);
                    e.outcome = Some(name_of(*hook));
                });
                self.hooks.push(Armed {
                    hook: *hook,
                    device: d,
                    covers: covers.clone(),
                    left: *times,
                    effect: *effect,
                    delay: u64::from(delay_ms.unwrap_or(0)),
                    event,
                });
            }
            Command::Service { service, up } => self.service(*service, *up, cause),
            Command::Heal {} => self.heal(cause),
        }
    }

    fn heal(&mut self, cause: u64) {
        let h = self.see(Kind::Healed, "control", &[cause], |_| {});
        self.hooks.clear();
        if !self.server.store_up {
            self.service(Service::Store, true, h);
        }
        for (s, up) in [
            (Service::Delivery, self.server.up),
            (Service::Objects, self.server.objects_up),
            (Service::Push, self.server.push_up),
            (Service::Media, self.server.media_up),
        ] {
            if !up {
                self.service(s, true, h);
            }
        }
        self.server.lag = 0;
        for d in 0..self.devices.len() {
            let l = &mut self.devices[d].link;
            (l.latency, l.jitter, l.loss, l.kbps) = (40, 15, 0, LINK_KBPS);
            if self.devices[d].stalled {
                self.stall(d, false, h);
            }
            if !self.devices[d].link.up {
                self.route_up(d, h);
            }
            let front = self.devices[d].app == App::Running && !self.devices[d].pass;
            if !front && self.is_linked(d) {
                self.start(d, h);
            }
        }
    }

    /// Fires an armed fault at `hook`, if one matches.
    pub(crate) fn fault(
        &mut self,
        hook: Hook,
        device: usize,
        items: &[String],
        cause: u64,
    ) -> Option<(Effect, u64, u64)> {
        let i = self.hooks.iter().position(|h| {
            h.hook == hook
                && h.device == device
                && h.left > 0
                && h.covers.as_ref().is_none_or(|c| items.contains(c))
        })?;
        let h = &mut self.hooks[i];
        h.left -= 1;
        let (effect, delay, armed) = (h.effect, h.delay, h.event);
        let covers = h.covers.clone().or_else(|| items.first().cloned());
        self.hits += 1;
        let id = self.see_at(Kind::HookHit, device, &[armed, cause], |e| {
            e.item = covers;
            e.outcome = Some(name_of(hook));
        });
        Some((effect, delay, id))
    }

    // ------------------------------------------------------------ the device's app and client

    pub(crate) fn route_down(&mut self, d: usize, cause: u64) {
        self.devices[d].link.up = false;
        let id = self.see_at(Kind::RouteDown, d, &[cause], |_| {});
        self.leg_down(d, id);
        self.cut(d, id);
        self.fail_request(d, id);
        self.transfer_failed(d, id);
    }

    /// The device's connection is gone without a close: both ends' bytes in flight are lost. The
    /// device knows at once (its system says so); the service learns from its idle timeout, or
    /// from the next connection.
    fn cut(&mut self, d: usize, cause: u64) {
        let Some(c) = self.devices[d].conn.take() else {
            return;
        };
        self.conns[c].cut = true;
        self.conns[c].client = false;
        self.devices[d].held.clear();
        self.after(IDLE_TIMEOUT_MS, Task::Idle { conn: c });
        self.offline(d, "no_route", cause);
    }

    /// The client's connection ended; it backs off and tries again while the app runs.
    fn offline(&mut self, d: usize, why: &str, cause: u64) {
        let was = std::mem::take(&mut self.devices[d].connected);
        self.devices[d].conn = None;
        self.devices[d].ack_due = false;
        if was {
            self.see_at(Kind::Disconnected, d, &[cause], |e| {
                e.outcome = Some(why.into());
            });
        }
        if self.devices[d].app == App::Running {
            let wait = {
                let t = &mut self.timing;
                self.devices[d].backoff.next(None, || t.unit())
            };
            let life = self.devices[d].life;
            self.after(
                ms(wait).max(1),
                Task::Dial {
                    device: d,
                    life,
                    cause,
                },
            );
        }
    }

    fn route_up(&mut self, d: usize, cause: u64) {
        self.devices[d].link.up = true;
        let id = self.see_at(Kind::RouteUp, d, &[cause], |_| {});
        self.leg_up(d, id);
        self.hand_over(d, id);
        // A phone's app starts a new client; the desktop's client is already trying.
        if self.devices[d].app == App::Running && self.world.devices[d].platform.restarts_client() {
            self.new_client(d, id);
        }
    }

    /// `Delivery::reconnect`: a new client, `ResumeState::default()`.
    pub(crate) fn new_client(&mut self, d: usize, cause: u64) {
        if let Some(c) = self.devices[d].conn.take() {
            self.close_client(c, cause);
        }
        let dev = &mut self.devices[d];
        dev.life += 1;
        if dev.connected {
            dev.followed_until = self.now;
        }
        dev.connected = false;
        dev.inbound = Inbound::new(0);
        dev.backoff.reset();
        dev.ack_due = false;
        dev.receipts_due = false;
        dev.polls.clear();
        dev.held.clear();
        // Saves under way finish in the app's own time; the new client's follow them.
        self.dial(d, cause);
    }

    /// The device closes its end: the service hears it one trip later.
    pub(crate) fn close_client(&mut self, c: usize, cause: u64) {
        self.conns[c].client = false;
        let d = self.conns[c].device;
        if !self.conns[c].cut && self.conns[c].server {
            // An empty frame stands for the transport's close.
            self.carry_up(d, c, Bytes::new(), cause);
        }
    }

    /// The app is put away. A phone with groups takes a moment over it: it reads them once more
    /// and leaves its address where it hasn't yet, because nothing of it runs afterwards.
    fn suspend(&mut self, d: usize, cause: u64) {
        let dev = &mut self.devices[d];
        let groups: BTreeSet<usize> = (dev.disk.groups.iter())
            .filter(|(_, m)| m.active)
            .map(|(g, _)| *g)
            .collect();
        // A connection that is being made again doesn't matter: this goes over others.
        if !(dev.connected || dev.link.up) || groups.is_empty() || dev.pass {
            dev.pass = false;
            self.put_away(d, cause);
            return;
        }
        dev.pass = true;
        dev.behind = false;
        dev.open = None;
        dev.woken_at = self.now;
        dev.leaves_by = Some(self.now + LEAVING_MS);
        dev.to_read = groups;
        dev.registers.clear();
        dev.polls.clear();
        self.hurry(d);
        self.sync_all(d, cause);
        self.pass_on(d);
    }

    pub(crate) fn put_away(&mut self, d: usize, cause: u64) {
        let id = self.see_at(Kind::Suspended, d, &[cause], |_| {});
        // A clean close sends the last coalesced ACK first.
        self.flush_ack(d, id);
        if let Some(c) = self.devices[d].conn.take() {
            self.close_client(c, id);
        }
        self.stop_app(d, App::Suspended, id);
    }

    pub(crate) fn crash(&mut self, d: usize, cause: u64) {
        let id = self.see_at(Kind::Crashed, d, &[cause], |_| {});
        // Nothing says goodbye to the room: it keeps the place for a while.
        self.leg_down(d, id);
        self.devices[d].live = None;
        if let Some(c) = self.devices[d].conn.take() {
            self.close_client(c, id);
        }
        self.stop_app(d, App::Stopped, id);
    }

    pub(crate) fn stop_app(&mut self, d: usize, to: App, cause: u64) {
        let dev = &mut self.devices[d];
        dev.app = to;
        dev.life += 1;
        if dev.connected {
            dev.followed_until = self.now;
        }
        dev.connected = false;
        dev.stalled = false;
        dev.open = None;
        dev.ack_due = false;
        dev.receipts_due = false;
        dev.held.clear();
        dev.saving_until = self.now;
        dev.pass = false;
        dev.looking = false;
        dev.behind = false;
        dev.leaves_by = None;
        dev.woken_again = false;
        self.fail_request(d, cause);
        self.transfer_failed(d, cause);
        self.devices[d].transfer = None;
        let dev = &mut self.devices[d];
        dev.outbox_wait = None;
        dev.sync = None;
        dev.syncs.clear();
        dev.polls.clear();
        dev.registers.clear();
    }

    fn start(&mut self, d: usize, cause: u64) {
        let id = self.see_at(Kind::Started, d, &[cause], |_| {});
        self.devices[d].app = App::Running;
        self.devices[d].behind = false;
        self.devices[d].pass = false;
        self.devices[d].looking = false;
        self.devices[d].leaves_by = None;
        self.devices[d].woken_again = false;
        self.new_client(d, id);
    }

    /// Someone uses an app that was only awake for a push, or on its way out: it is in front.
    fn used(&mut self, c: &Command, cause: u64) -> Option<(usize, u64)> {
        let (Command::Send { from: device, .. }
        | Command::SendFile { from: device, .. }
        | Command::Call { from: device, .. }
        | Command::Answer { device }
        | Command::SwitchHere { device }
        | Command::Open { device, .. }
        | Command::React { device, .. }
        | Command::Edit { device, .. }
        | Command::Play { device, .. }
        | Command::Review { device, .. }
        | Command::Invite { by: device, .. }
        | Command::LinkDevice { by: device, .. }
        | Command::Revoke { by: device, .. }
        | Command::Remove { by: device, .. }
        | Command::Add { by: device, .. }) = c
        else {
            return None;
        };
        let d = self.dev(device);
        self.devices[d].behind = false;
        if !self.devices[d].pass {
            return None;
        }
        let id = self.see_at(Kind::Started, d, &[cause], |_| {});
        self.devices[d].pass = false;
        self.devices[d].leaves_by = None;
        self.devices[d].woken_again = false;
        if std::mem::take(&mut self.devices[d].looking) {
            // It only read its groups: now it connects.
            self.new_client(d, id);
        }
        Some((d, id))
    }

    fn stall(&mut self, d: usize, on: bool, cause: u64) {
        self.devices[d].stalled = on;
        if on {
            return;
        }
        for (frame, c) in std::mem::take(&mut self.devices[d].held) {
            self.client_frame(d, &frame, c);
        }
        if let Some(s) = self.server.sessions.get_mut(&d) {
            s.unread = 0;
            s.blocked = None;
            s.inbox = 0;
            if std::mem::take(&mut s.lagged) || s.needs_drain {
                self.drain(d, cause);
            }
        }
    }

    fn dial(&mut self, d: usize, cause: u64) {
        let dev = &self.devices[d];
        if dev.app != App::Running || dev.conn.is_some() {
            return;
        }
        let up = dev.link.up;
        if !up || !self.server.up {
            self.offline(d, "unreachable", cause);
            return;
        }
        let id = self.see_at(Kind::Dialing, d, &[cause], |_| {});
        let c = self.conns.len();
        self.conns.push(Conn {
            device: d,
            client: true,
            server: true,
            cut: false,
            opened: 0,
            to_client: 0,
            to_server: 0,
        });
        self.devices[d].conn = Some(c);
        // TCP, TLS and the upgrade: two round trips before the server says Hello.
        let wait = 4 * self.devices[d].link.latency;
        self.after(wait.max(1), Task::Accept { conn: c, cause: id });
    }

    /// One trip over a reliable ordered connection: a lost packet is sent again after a growing
    /// timeout, and too many in a row reset the connection (`None`).
    pub(crate) fn trip(&mut self, d: usize) -> Option<u64> {
        let (latency, jitter, loss) = {
            let l = &self.devices[d].link;
            (l.latency, l.jitter, l.loss)
        };
        let mut wait = latency + self.net.below(jitter + 1);
        let mut again = 0;
        while self.net.chance(loss) {
            again += 1;
            if again >= RESET_AFTER {
                return None;
            }
            wait += RTO_MS << again;
        }
        Some(wait)
    }

    fn carry_down(&mut self, d: usize, c: usize, f: &ServerFrame, cause: u64) {
        let Some(wait) = self.trip(d) else {
            self.reset(d, c, cause);
            return;
        };
        let due = (self.now + wait).max(self.conns[c].to_client);
        self.conns[c].to_client = due;
        let frame = f.to_bytes();
        self.at(
            due,
            Task::ToClient {
                conn: c,
                frame,
                cause,
            },
        );
    }

    fn carry_up(&mut self, d: usize, c: usize, frame: Bytes, cause: u64) {
        let Some(wait) = self.trip(d) else {
            self.reset(d, c, cause);
            return;
        };
        let due = (self.now + wait).max(self.conns[c].to_server);
        self.conns[c].to_server = due;
        self.at(
            due,
            Task::ToServer {
                conn: c,
                frame,
                cause,
            },
        );
    }

    /// Too much loss: the connection breaks at both ends.
    fn reset(&mut self, d: usize, c: usize, cause: u64) {
        self.conns[c].cut = true;
        self.end_session(c, "reset", cause);
        if self.devices[d].conn == Some(c) {
            self.conns[c].client = false;
            self.offline(d, "reset", cause);
        }
    }

    fn client_frame(&mut self, d: usize, frame: &Bytes, cause: u64) {
        let Ok(f) = ServerFrame::decode(frame, &self.limits) else {
            return;
        };
        match f {
            ServerFrame::Hello(h) => {
                let up = self.devices[d].inbound.acked();
                self.devices[d].inbound.ack_sent(up);
                let auth = ClientFrame::Auth(control::Auth {
                    device_id: device_id(d).as_bytes().to_vec(),
                    // The model checks no signature; the codec checks the field's shape.
                    signature: vec![0; SIGNATURE_LEN],
                    last_acked_seq: up,
                    client_version: "songbird-sim/1".into(),
                    mailbox_key: vec![],
                    next_mailbox_key: vec![],
                    protocol_version: h
                        .protocol_versions
                        .first()
                        .copied()
                        .unwrap_or(PROTOCOL_VERSION),
                });
                if let Some(c) = self.devices[d].conn {
                    self.carry_up(d, c, auth.to_bytes(), cause);
                }
            }
            ServerFrame::AuthOk(ok) => {
                self.devices[d].connected = true;
                self.devices[d].connected_at = self.now;
                self.devices[d].backoff.reset();
                let id = self.see_at(Kind::Connected, d, &[cause], |e| {
                    e.seq = Some(ok.resume_after_seq);
                });
                // `CoreInbox::connected`: the outbox, then the receipts waiting.
                self.devices[d].outbox_wait = None;
                self.pass_on(d);
                let whole = !self.devices[d].pass;
                if whole {
                    self.try_again(d, id);
                }
                self.sync_all(d, id);
                if whole {
                    self.transfer(d, id);
                }
                self.send_receipts_soon(d);
            }
            ServerFrame::Deliver { seq, envelope } => {
                self.pass_on(d);
                let Some(p) = packet_of(&envelope) else {
                    return;
                };
                let label = self.packets[p].label.clone();
                let got = self.see_at(Kind::Received, d, &[cause], |e| {
                    e.item = Some(label.clone());
                    e.seq = Some(seq);
                });
                if !self.devices[d].inbound.on_deliver(seq) {
                    self.see_at(Kind::RepeatDropped, d, &[got], |e| {
                        e.item = Some(label);
                        e.seq = Some(seq);
                    });
                    return;
                }
                #[cfg(feature = "planted-defects")]
                if self.has(Defect::AcksBeforeSaving) {
                    self.confirm(d, seq, got);
                }
                let busy = if self.timing.below(SLOW_SAVE_ONE_IN) == 0 {
                    self.timing.below(SLOW_SAVE_MS)
                } else {
                    0
                };
                let due = self.devices[d].saving_until.max(self.now) + SAVE_MS + busy;
                self.devices[d].saving_until = due;
                let life = self.devices[d].life;
                self.at(
                    due,
                    Task::Save {
                        device: d,
                        life,
                        seq,
                        packet: p,
                        cause: got,
                    },
                );
            }
            // `LockedDeliver` is of protocol 2; the simulation speaks 1.
            ServerFrame::LockedDeliver { .. }
            | ServerFrame::SendResult { .. }
            | ServerFrame::Ephemeral { .. }
            | ServerFrame::Attention { .. }
            | ServerFrame::Error(_) => {}
        }
    }

    /// `Messenger::receive`, then the ACK: everything is stored before the client may confirm.
    fn save(&mut self, d: usize, seq: u64, p: usize, cause: u64) {
        let label = self.packets[p].label.clone();
        if let Some((effect, delay, hit)) = self.fault(
            Hook::BeforeLocalSave,
            d,
            std::slice::from_ref(&label),
            cause,
        ) {
            if effect == Effect::Delay {
                self.busy(d, seq, p, delay, cause);
            } else {
                self.crash(d, hit);
            }
            return;
        }
        let done = self.take_in(d, p, seq, cause);
        if let Some((_, _, hit)) = self.fault(Hook::AfterLocalSave, d, &[label], done) {
            self.crash(d, hit);
            return;
        }
        self.confirm(d, seq, done);
    }

    /// The app is held up: this save finishes late, and those behind it wait their turn.
    fn busy(&mut self, d: usize, seq: u64, packet: usize, delay: u64, cause: u64) {
        let life = self.devices[d].life;
        let behind: Vec<(u64, u8, u64)> = self
            .queue
            .iter()
            .filter(|(_, t)| matches!(t, Task::Save { device, life: l, .. } if *device == d && *l == life))
            .map(|(k, _)| *k)
            .collect();
        self.after(
            delay,
            Task::Save {
                device: d,
                life,
                seq,
                packet,
                cause,
            },
        );
        for (t, phase, n) in behind {
            if let Some(task) = self.queue.remove(&(t, phase, n)) {
                self.at(t + delay, task);
            }
        }
        self.devices[d].saving_until = self.devices[d].saving_until.max(self.now) + delay;
    }

    fn confirm(&mut self, d: usize, seq: u64, _cause: u64) {
        let dev = &mut self.devices[d];
        dev.inbound.confirm(seq);
        if dev.connected && dev.inbound.owes_ack() && !dev.ack_due {
            dev.ack_due = true;
            let life = dev.life;
            self.after(ACK_DELAY_MS, Task::AckTimer { device: d, life });
        }
    }

    fn flush_ack(&mut self, d: usize, cause: u64) {
        let dev = &mut self.devices[d];
        dev.ack_due = false;
        let (Some(c), true, true) = (dev.conn, dev.connected, dev.inbound.owes_ack()) else {
            return;
        };
        let up_to_seq = dev.inbound.acked();
        dev.inbound.ack_sent(up_to_seq);
        let id = self.see_at(Kind::AckSent, d, &[cause], |e| e.seq = Some(up_to_seq));
        self.carry_up(d, c, ClientFrame::Ack { up_to_seq }.to_bytes(), id);
    }

    /// Saves one envelope's content; returns the event that says so.
    fn take_in(&mut self, d: usize, p: usize, seq: u64, cause: u64) -> u64 {
        let packet = self.packets[p].clone();
        let me = self.world.devices[d].person;
        let chat = self.chat_alias(d, packet.chat);
        let label = packet.label.clone();
        let fill = |e: &mut Event| {
            e.item = Some(label.clone());
            e.seq = Some(seq);
            e.chat = Some(chat.clone());
        };
        match packet.body {
            Body::Message(m) | Body::Transcript(m) => {
                let known = self.devices[d].disk.rows.contains_key(&m);
                if known {
                    let id = self.see_at(Kind::CopyDropped, d, &[cause], fill);
                    self.shown_again(d, m, id);
                    return id;
                }
                let id = self.see_at(Kind::Saved, d, &[cause], fill);
                self.keep_message(d, m, id);
                id
            }
            Body::Receipt { person, marks } => {
                let id = self.see_at(Kind::Saved, d, &[cause], fill);
                for (m, level) in marks {
                    if self.messages[m].author != me {
                        continue;
                    }
                    if self.devices[d].disk.rows.contains_key(&m) {
                        self.receipt(d, m, person, level, id);
                    } else {
                        self.devices[d]
                            .disk
                            .early
                            .entry(m)
                            .or_default()
                            .push((person, level));
                    }
                }
                id
            }
            Body::Welcome { group } => {
                let id = self.see_at(Kind::Saved, d, &[cause], fill);
                self.take_welcome(d, group, p, id);
                id
            }
            Body::React {
                message,
                person,
                reaction,
            } => {
                let id = self.see_at(Kind::Saved, d, &[cause], fill);
                self.reacted(d, message, person, &reaction, id);
                id
            }
            Body::Edit {
                message,
                fixture,
                revision,
            } => {
                let id = self.see_at(Kind::Saved, d, &[cause], fill);
                self.edited(d, message, &fixture, revision, id);
                id
            }
            Body::Call { call, signal, from } => {
                let id = self.see_at(Kind::Saved, d, &[cause], fill);
                self.on_signal(d, call, signal, from, id);
                id
            }
            // Never in a mailbox.
            Body::Commit | Body::Retire { .. } => cause,
        }
    }

    /// A message this device didn't have: it is shown, and its author told.
    pub(crate) fn keep_message(&mut self, d: usize, m: usize, id: u64) {
        let mine = self.messages[m].author == self.world.devices[d].person;
        let outgoing = mine.then(|| {
            // Written on another of this person's devices: the service has it.
            let mut o = Outgoing::new(self.audience(d, m));
            o.accepted();
            o
        });
        self.show(d, m, outgoing, id);
        self.fetch(d, m, id);
        if mine {
            for (from, level) in self.devices[d].disk.early.remove(&m).unwrap_or_default() {
                self.receipt(d, m, from, level, id);
            }
            return;
        }
        let chat = self.chat_for(d, m);
        self.devices[d]
            .disk
            .receipts
            .insert((chat, m), (Level::Delivered, id));
        self.send_receipts_soon(d);
        if self.devices[d].open == Some(chat) {
            self.read(d, chat, id);
        }
    }

    /// Where a build with the planted mistake shows a copy.
    #[allow(
        unused_variables,
        clippy::needless_pass_by_ref_mut,
        clippy::unused_self,
        reason = "does nothing without the planted mistake"
    )]
    pub(crate) fn shown_again(&mut self, d: usize, m: usize, cause: u64) {
        #[cfg(feature = "planted-defects")]
        if self.has(Defect::ShowsCopies) {
            let label = self.messages[m].alias.clone();
            let chat = self.chat_alias(d, self.chat_for(d, m));
            self.see_at(Kind::Shown, d, &[cause], |e| {
                e.item = Some(label);
                e.chat = Some(chat);
            });
        }
    }

    /// The chat a message is in, as device `d` sees it.
    pub(crate) fn chat_for(&self, d: usize, m: usize) -> Chat {
        let msg = &self.messages[m];
        match msg.to {
            Chat::Direct(p) if p == self.world.devices[d].person => Chat::Direct(msg.author),
            c => c,
        }
    }

    pub(crate) fn in_group(&self, d: usize, g: usize) -> bool {
        self.devices[d]
            .disk
            .groups
            .get(&g)
            .is_some_and(|m| m.active)
    }

    /// Who a message went to, as device `d` knows it now.
    pub(crate) fn audience(&self, d: usize, m: usize) -> Vec<Account> {
        self.members_now(d, m)
            .into_iter()
            .filter(|p| *p != self.messages[m].author)
            .map(account)
            .collect()
    }

    pub(crate) fn members_now(&self, d: usize, m: usize) -> Vec<usize> {
        match self.messages[m].to {
            Chat::Direct(p) => vec![p],
            Chat::Group(g) => self.devices[d]
                .disk
                .groups
                .get(&g)
                .map(|m| m.people.iter().copied().collect())
                .unwrap_or_default(),
        }
    }

    fn show(&mut self, d: usize, m: usize, outgoing: Option<Outgoing>, cause: u64) {
        let (label, chat) = (
            self.messages[m].alias.clone(),
            self.chat_alias(d, self.chat_for(d, m)),
        );
        let read = outgoing.is_some();
        self.devices[d].disk.rows.insert(
            m,
            Row {
                shown_at: self.now,
                read,
                outgoing,
                status: None,
                file: None,
                reactions: BTreeMap::new(),
                edited: None,
                played: false,
            },
        );
        self.see_at(Kind::Shown, d, &[cause], |e| {
            e.item = Some(label);
            e.chat = Some(chat);
        });
        self.settle(d, m, &[cause]);
    }

    pub(crate) fn receipt(&mut self, d: usize, m: usize, from: usize, level: Level, cause: u64) {
        let (label, who) = (
            self.messages[m].alias.clone(),
            self.world.people[from].alias.clone(),
        );
        let id = self.see_at(Kind::ReceiptApplied, d, &[cause], |e| {
            e.item = Some(label);
            e.device = Some(who);
            e.outcome = Some(level_name(level).into());
        });
        if let Some(o) = self.devices[d]
            .disk
            .rows
            .get_mut(&m)
            .and_then(|r| r.outgoing.as_mut())
        {
            o.receipt(account(from), level);
        }
        self.settle(d, m, &[id]);
    }

    /// Asks the shared status rule what to show, and records a change.
    pub(crate) fn settle(&mut self, d: usize, m: usize, causes: &[u64]) {
        let members: BTreeSet<Account> = self.members_now(d, m).into_iter().map(account).collect();
        let on = self.read_receipts[self.world.devices[d].person];
        let label = self.messages[m].alias.clone();
        let Some(row) = self.devices[d].disk.rows.get_mut(&m) else {
            return;
        };
        let Some(o) = &row.outgoing else {
            return;
        };
        let next = o.status(&members, on);
        if row.status == Some(next) {
            return;
        }
        row.status = Some(next);
        self.see_at(Kind::Status, d, causes, |e| {
            e.item = Some(label);
            e.outcome = Some(status_name(next).into());
        });
    }

    pub(crate) fn learn_group(&mut self, d: usize, g: usize, now: &Leaves, epoch: u64, cause: u64) {
        if self.devices[d]
            .disk
            .groups
            .get(&g)
            .is_some_and(|m| m.epoch >= epoch)
        {
            return;
        }
        let member = now.leaves.contains(&d);
        self.devices[d]
            .disk
            .groups
            .entry(g)
            .and_modify(|m| {
                m.people.clone_from(&now.people);
                m.leaves.clone_from(&now.leaves);
                m.epoch = epoch;
            })
            .or_insert_with(|| Self::first_members(now))
            .epoch = epoch;
        let alias = self.world.groups[g].alias.clone();
        self.see_at(Kind::EpochSeen, d, &[cause], |e| {
            e.chat = Some(alias);
            e.n = Some(epoch);
            e.outcome = Some(if member { "member" } else { "removed" }.into());
        });
        self.register_later(d, g);
        let mine: Vec<usize> = self.devices[d]
            .disk
            .rows
            .keys()
            .copied()
            .filter(|m| self.messages[*m].to == Chat::Group(g))
            .collect();
        for m in mine {
            self.settle(d, m, &[cause]);
        }
    }

    fn read(&mut self, d: usize, chat: Chat, cause: u64) {
        let unread: Vec<usize> = self.devices[d]
            .disk
            .rows
            .iter()
            .filter(|(m, r)| !r.read && self.chat_for(d, **m) == chat)
            .map(|(m, _)| *m)
            .collect();
        let alias = self.chat_alias(d, chat);
        let n = u64::try_from(unread.len()).unwrap_or(u64::MAX);
        let id = self.see_at(Kind::Opened, d, &[cause], |e| {
            e.chat = Some(alias);
            e.n = Some(n);
        });
        if unread.is_empty() {
            return;
        }
        for m in &unread {
            if let Some(r) = self.devices[d].disk.rows.get_mut(m) {
                r.read = true;
            }
        }
        // Reciprocal, and off means not sent.
        if !self.read_receipts[self.world.devices[d].person] {
            return;
        }
        let marks: Vec<(usize, Level)> = unread.iter().map(|m| (*m, Level::Read)).collect();
        if let Chat::Group(_) = chat {
            // A group's are kept until they go, and go now.
            for (m, level) in marks {
                self.devices[d].disk.receipts.insert((chat, m), (level, id));
            }
            self.flush_receipts(d, id);
        } else {
            // A direct read receipt is tried once (`send_receipt`).
            self.post_receipt(d, chat, marks, false, id);
        }
    }

    fn send_receipts_soon(&mut self, d: usize) {
        if self.devices[d].receipts_due || self.devices[d].disk.receipts.is_empty() {
            return;
        }
        self.devices[d].receipts_due = true;
        let draw = u8::try_from(self.timing.below(256)).unwrap_or(0);
        let life = self.devices[d].life;
        self.after(
            ms(receipts::delay(draw)),
            Task::ReceiptTimer { device: d, life },
        );
    }

    /// `Messenger::flush_receipts`: groups first, one message each; then one per author.
    fn flush_receipts(&mut self, d: usize, cause: u64) {
        if self.devices[d].app != App::Running {
            return;
        }
        let waiting = std::mem::take(&mut self.devices[d].disk.receipts);
        let mut by_chat: BTreeMap<Chat, (Vec<(usize, Level)>, u64)> = BTreeMap::new();
        for ((chat, m), (level, id)) in waiting {
            let slot = by_chat.entry(chat).or_insert((Vec::new(), id));
            slot.0.push((m, level));
        }
        let groups: Vec<_> = by_chat.into_iter().rev().collect();
        for (chat, (marks, id)) in groups {
            if let Chat::Group(g) = chat {
                // Above 32 people a group sends no receipts.
                if !self.sends_receipts(d, g) {
                    continue;
                }
            }
            self.post_receipt(d, chat, marks, true, if id > 0 { id } else { cause });
        }
    }

    fn post_receipt(
        &mut self,
        d: usize,
        chat: Chat,
        marks: Vec<(usize, Level)>,
        kept: bool,
        cause: u64,
    ) {
        let person = self.world.devices[d].person;
        let first = marks.first().map_or(0, |(m, _)| *m);
        let level = marks.first().map_or(Level::Delivered, |(_, l)| *l);
        let label = format!("{}:receipt", self.messages[first].alias);
        let n = u64::try_from(marks.len()).unwrap_or(u64::MAX);
        let alias = self.chat_alias(d, chat);
        let id = self.see_at(Kind::ReceiptSent, d, &[cause], |e| {
            e.item = Some(label.clone());
            e.chat = Some(alias);
            e.n = Some(n);
            e.outcome = Some(level_name(level).into());
        });
        let body = Body::Receipt { person, marks };
        match chat {
            Chat::Direct(p) => self.enqueue(d, body, label, chat, Target::Person(p), kept, id),
            Chat::Group(g) => self.post(d, g, body, label, id),
        }
    }

    pub(crate) fn message(&self, alias: &str) -> Option<usize> {
        self.messages.iter().position(|m| m.alias == alias)
    }

    /// Sends an action about a message where the message went: its chat, and one's own devices.
    fn act(&mut self, d: usize, m: usize, body: Body, what: &str, cause: u64) {
        let label = format!("{}:{what}", self.messages[m].alias);
        let me = self.world.devices[d].person;
        match self.chat_for(d, m) {
            Chat::Group(g) => self.post(d, g, body, label, cause),
            Chat::Direct(p) => {
                let chat = Chat::Direct(p);
                self.enqueue(
                    d,
                    body.clone(),
                    label.clone(),
                    chat,
                    Target::Person(p),
                    true,
                    cause,
                );
                if self.listed(d, me).len() > 1 {
                    self.enqueue(
                        d,
                        body,
                        format!("{label}:own"),
                        chat,
                        Target::Own,
                        true,
                        cause,
                    );
                }
            }
        }
    }

    fn react(&mut self, d: usize, m: usize, reaction: &str, cause: u64) {
        let person = self.world.devices[d].person;
        self.reacted(d, m, person, reaction, cause);
        let body = Body::React {
            message: m,
            person,
            reaction: reaction.into(),
        };
        self.act(d, m, body, "reaction", cause);
    }

    pub(crate) fn reacted(&mut self, d: usize, m: usize, person: usize, how: &str, cause: u64) {
        let Some(row) = self.devices[d].disk.rows.get_mut(&m) else {
            return;
        };
        if how.is_empty() {
            row.reactions.remove(&person);
        } else {
            row.reactions.insert(person, how.into());
        }
        let (label, who) = (
            self.messages[m].alias.clone(),
            self.world.people[person].alias.clone(),
        );
        self.see_at(Kind::Reacted, d, &[cause], |e| {
            e.item = Some(label);
            e.device = Some(who);
            e.outcome = Some(how.into());
        });
    }

    fn edit(&mut self, d: usize, m: usize, fixture: &str, cause: u64) {
        let revision = self.devices[d]
            .disk
            .rows
            .get(&m)
            .and_then(|r| r.edited.as_ref())
            .map_or(1, |(_, n)| n + 1);
        self.edited(d, m, fixture, revision, cause);
        let body = Body::Edit {
            message: m,
            fixture: fixture.into(),
            revision,
        };
        self.act(d, m, body, "edit", cause);
    }

    /// The newest words win, whatever order they come in.
    pub(crate) fn edited(&mut self, d: usize, m: usize, fixture: &str, revision: u32, cause: u64) {
        let Some(row) = self.devices[d].disk.rows.get_mut(&m) else {
            return;
        };
        if row.edited.as_ref().is_some_and(|(_, n)| *n >= revision) {
            return;
        }
        row.edited = Some((fixture.into(), revision));
        let label = self.messages[m].alias.clone();
        self.see_at(Kind::Edited, d, &[cause], |e| {
            e.item = Some(label);
            e.n = Some(u64::from(revision));
        });
    }

    fn play(&mut self, d: usize, m: usize, cause: u64) {
        let mine = self.messages[m].author == self.world.devices[d].person;
        let first = self.devices[d]
            .disk
            .rows
            .get_mut(&m)
            .is_some_and(|r| !std::mem::replace(&mut r.played, true));
        let label = self.messages[m].alias.clone();
        let id = self.see_at(Kind::Played, d, &[cause], |e| e.item = Some(label));
        let chat = self.chat_for(d, m);
        let says = !matches!(chat, Chat::Group(g) if !self.may_write(d, g));
        if first && !mine && says && self.read_receipts[self.world.devices[d].person] {
            self.post_receipt(d, chat, vec![(m, Level::Played)], true, id);
        }
    }

    fn submit(
        &mut self,
        d: usize,
        to: Chat,
        fixture: &str,
        id: &str,
        file: Option<File>,
        cause: u64,
    ) {
        let has_file = file.is_some();
        let m = self.messages.len();
        self.messages.push(Message {
            alias: id.into(),
            fixture: fixture.into(),
            author: self.world.devices[d].person,
            to,
            sent: self.now,
            file,
        });
        let chat = self.chat_alias(d, to);
        let ev = self.see_at(Kind::Submitted, d, &[cause], |e| {
            e.item = Some(id.into());
            e.chat = Some(chat);
        });
        let outgoing = Outgoing::new(self.audience(d, m));
        self.show(d, m, Some(outgoing), ev);
        if has_file {
            self.send_file(d, m, ev);
            return;
        }
        let body = Body::Message(m);
        match to {
            Chat::Direct(p) => self.enqueue(d, body, id.into(), to, Target::Person(p), true, ev),
            Chat::Group(g) => self.post(d, g, body, id.into(), ev),
        }
    }

    #[allow(clippy::too_many_arguments, reason = "an outbox row's fields")]
    pub(crate) fn enqueue(
        &mut self,
        d: usize,
        body: Body,
        label: String,
        chat: Chat,
        target: Target,
        kept: bool,
        cause: u64,
    ) {
        let packet = Packet {
            body,
            from: d,
            label,
            chat,
            epoch: 0,
            members: Leaves::default(),
            position: 0,
        };
        self.put_out(d, packet, target, kept, cause);
    }

    /// Something sealed to other devices that goes with a change of a group.
    pub(crate) fn enqueue_packet(
        &mut self,
        d: usize,
        p: Packet,
        target: Target,
        cause: u64,
    ) -> u64 {
        self.put_out(d, p, target, true, cause);
        self.next_entry
    }

    /// Whether an outbox entry is there and has someone who can take it.
    pub(crate) fn can_go(&self, d: usize, n: u64) -> bool {
        let entry = self.devices[d].disk.outbox.get(&n);
        entry.is_some_and(|e| {
            let to = self.recipients(d, e.target);
            !to.is_empty() && to.iter().all(|x| self.server.keys[*x])
        })
    }

    fn put_out(&mut self, d: usize, packet: Packet, target: Target, kept: bool, cause: u64) {
        self.packets.push(packet);
        let packet = self.packets.len() - 1;
        self.next_entry += 1;
        let key = self.key();
        self.devices[d].disk.outbox.insert(
            self.next_entry,
            Entry {
                packet,
                key,
                target,
                attempts: 0,
                kept,
                waits: false,
                tries: 0,
                cause,
            },
        );
        self.pump(d, cause);
    }

    /// A label standing in for a random idempotency key. Not a key: nothing is secret here.
    fn key(&mut self) -> [u8; 16] {
        let mut k = [0; 16];
        k[..8].copy_from_slice(&self.keys.draw().to_be_bytes());
        k[8..].copy_from_slice(&self.keys.draw().to_be_bytes());
        k
    }

    /// Everything in the outboxes gets another try (`flush_queued`).
    fn try_again(&mut self, d: usize, cause: u64) {
        for e in self.devices[d].disk.outbox.values_mut() {
            e.waits = false;
            e.tries = 0;
        }
        self.pump(d, cause);
        self.sync_waiting(d, cause);
    }

    /// The app's next request, one at a time: the pass over a group it is in the middle of, then
    /// the oldest direct entry not tried yet, then the next group.
    pub(crate) fn pump(&mut self, d: usize, cause: u64) {
        let dev = &self.devices[d];
        if dev.app != App::Running || dev.request.is_some() || dev.sync.is_some() {
            return;
        }
        let next = (dev.disk.outbox.iter()).find(|(_, e)| !e.waits && !dev.looking);
        let Some(n) = next.map(|(n, _)| *n) else {
            if dev.link.up {
                self.next_sync(d);
            } else if !dev.syncs.is_empty() {
                self.devices[d].syncs.clear();
                self.leave_again(d);
                if self.posts_waiting(d) {
                    self.try_later(d, NETWORK_RETRY_MS);
                }
            }
            return;
        };
        if !dev.link.up {
            self.nothing_goes(d);
            self.left_waiting(d, n, NETWORK_RETRY_MS);
            return;
        }
        let Some(mut e) = self.devices[d].disk.outbox.get(&n).cloned() else {
            return;
        };
        let to = self.recipients(d, e.target);
        if to.is_empty() {
            self.devices[d].disk.outbox.remove(&n);
            self.told(d, n, cause);
            self.pump(d, cause);
            return;
        }
        if to.iter().any(|x| !self.server.keys[*x]) {
            // A device of theirs has no keys out yet: the message waits for them.
            self.left_waiting(d, n, KEYS_RETRY_MS);
            self.pump(d, cause);
            return;
        }
        let label = self.packets[e.packet].label.clone();
        e.attempts += 1;
        let (attempts, first) = (e.attempts, e.cause);
        let frame = self.frame(d, &e);
        self.devices[d].disk.outbox.insert(n, e);
        let id = self.see_at(Kind::RequestSent, d, &[first, cause], |ev| {
            ev.item = Some(label);
            ev.n = Some(attempts);
        });
        self.ask(d, Some(n), Ask::Send(frame), id);
    }

    /// The devices an entry goes to, as this device knows them.
    fn recipients(&self, d: usize, t: Target) -> Vec<usize> {
        let p = match t {
            Target::Person(p) => p,
            Target::Own => self.world.devices[d].person,
        };
        self.listed(d, p).into_iter().filter(|x| *x != d).collect()
    }

    /// The real `Send` frame of an outbox entry.
    fn frame(&self, d: usize, e: &Entry) -> Bytes {
        let body = envelope(e.packet);
        let to = self.recipients(d, e.target);
        let payload = SendPayload::PerDevice(
            to.into_iter()
                .map(|x| Recipient {
                    device: device_id(x),
                    envelope: body.clone(),
                })
                .collect(),
        );
        let (loud, offer) = match &self.packets[e.packet].body {
            // An invitation goes through the api's own send, which wakes too.
            Body::Message(_) | Body::Welcome { .. } => (true, false),
            Body::Call { signal, .. } => (*signal == Signal::Offer, true),
            _ => (false, false),
        };
        let hints = SendHints {
            silent: !loud,
            expire_after_s: offer.then_some(Self::offer_lasts()),
            ..SendHints::default()
        };
        ClientFrame::Send(SendFrame {
            req_id: u32::try_from(self.requests.len()).unwrap_or(u32::MAX),
            idempotency_key: e.key,
            hints,
            payload,
        })
        .to_bytes()
    }

    pub(crate) fn give_up(&mut self, d: usize, entry: u64, why: &str, cause: u64) {
        let Some(e) = self.devices[d].disk.outbox.remove(&entry) else {
            return;
        };
        self.told(d, entry, cause);
        let label = self.packets[e.packet].label.clone();
        let id = self.see_at(Kind::SendRefused, d, &[cause], |ev| {
            ev.item = Some(label);
            ev.outcome = Some(why.into());
        });
        if let Body::Message(m) = self.packets[e.packet].body {
            if let Some(o) = self.devices[d]
                .disk
                .rows
                .get_mut(&m)
                .and_then(|r| r.outgoing.as_mut())
            {
                o.failed();
            }
            self.settle(d, m, &[id]);
        }
    }

    /// Without a network nothing else in the outbox is tried either.
    fn nothing_goes(&mut self, d: usize) {
        for e in self.devices[d].disk.outbox.values_mut() {
            e.waits = true;
        }
    }

    pub(crate) fn left_waiting(&mut self, d: usize, entry: u64, told: u32) {
        if self.devices[d]
            .disk
            .outbox
            .get(&entry)
            .is_some_and(|e| !e.kept)
        {
            self.devices[d].disk.outbox.remove(&entry);
        } else if let Some(e) = self.devices[d].disk.outbox.get_mut(&entry) {
            e.waits = true;
        }
        self.try_later(d, told);
    }

    pub(crate) fn try_later(&mut self, d: usize, told: u32) {
        // `outbox::start`: tried again only while the link is up; offline, the next connect
        // flushes it.
        if self.devices[d].outbox_wait.is_none() {
            let wait = first_wait(told);
            self.devices[d].outbox_wait = Some(wait);
            let life = self.devices[d].life;
            self.after(ms(wait), Task::OutboxTimer { device: d, life });
        }
    }

    fn outbox_timer(&mut self, d: usize) {
        let Some(wait) = self.devices[d].outbox_wait else {
            return;
        };
        let idle = self.devices[d].disk.outbox.is_empty() && !self.posts_waiting(d);
        if !self.devices[d].connected || idle {
            self.devices[d].outbox_wait = None;
            return;
        }
        let wait = next_wait(wait);
        self.devices[d].outbox_wait = Some(wait);
        let life = self.devices[d].life;
        self.try_again(d, 0);
        self.after(ms(wait), Task::OutboxTimer { device: d, life });
    }

    // ------------------------------------------------------------ requests (HTTPS)

    pub(crate) fn ask(&mut self, d: usize, entry: Option<u64>, what: Ask, cause: u64) {
        let r = self.requests.len();
        self.requests.push(Request {
            device: d,
            entry,
            what,
            dead: false,
            life: self.devices[d].life,
            sent: cause,
            at: self.now,
        });
        self.devices[d].request = Some(r);
        self.after(REQUEST_DEADLINE_MS, Task::Deadline { request: r });
        self.hurry(d);
        if let Some(wait) = self.trip(d) {
            self.after(wait, Task::Request { request: r });
        }
    }

    /// An app that is being put away doesn't wait long for a lost answer (`Leaving::gives_up`).
    fn hurry(&mut self, d: usize) {
        let Some(r) = self.devices[d].request else {
            return;
        };
        // What the user asked for, such as a call or a new device, isn't cut short.
        let asked = &self.requests[r];
        if self.devices[d].leaves_by.is_none() || !matches!(asked.what, Ask::Log(_) | Ask::Send(_))
        {
            return;
        }
        #[cfg(feature = "planted-defects")]
        if self.has(Defect::WaitsAsItCloses) {
            return;
        }
        let wait = (asked.at + LEAVING_ANSWER_MS).saturating_sub(self.now);
        self.after(wait.max(1), Task::Hurry { request: r });
    }

    /// Whether an app on its way out has something left to read or an address to leave.
    pub(crate) fn has_to_stay(&self, d: usize) -> bool {
        #[cfg(feature = "planted-defects")]
        if self.has(Defect::WaitsAsItCloses) {
            return false;
        }
        let dev = &self.devices[d];
        let most = dev.woken_at + LEAVING_MOST_MS;
        dev.leaves_by.is_some()
            && self.now < most
            && (!dev.to_read.is_empty()
                || (dev.disk.groups.iter()).any(|(g, m)| m.active && self.owes_address(d, *g)))
    }

    /// What it couldn't read, or leave, on its way out goes again a moment later.
    pub(crate) fn leave_again(&mut self, d: usize) {
        if self.has_to_stay(d) {
            let life = self.devices[d].life;
            self.after(LEAVING_AGAIN_MS, Task::LeaveAgain { device: d, life });
        }
    }

    /// The device stops waiting for its request: a network failure to the app. What already
    /// reached the service stays there.
    fn fail_request(&mut self, d: usize, cause: u64) {
        let Some(r) = self.devices[d].request.take() else {
            return;
        };
        self.requests[r].dead = true;
        let entry = self.requests[r].entry;
        if matches!(self.requests[r].what, Ask::Log(_)) {
            // A read that got no answer is only read again; a write is worth telling.
            if let Some(label) = self.writing(d) {
                let sent = self.requests[r].sent;
                self.see_at(Kind::RequestLost, d, &[sent, cause], |e| {
                    e.item = Some(label);
                });
            }
            self.devices[d].syncs.clear();
            self.sync_failed(d);
            self.pump(d, cause);
            return;
        }
        if let Ask::Room { call } = self.requests[r].what {
            // The ticket never came: a network failure ends the attempt.
            if self.devices[d]
                .live
                .as_ref()
                .is_some_and(|l| l.call == call)
            {
                self.end(d, "failed", cause);
            }
        }
        let label = entry
            .and_then(|n| self.devices[d].disk.outbox.get(&n))
            .map(|e| self.packets[e.packet].label.clone());
        self.see_at(Kind::RequestLost, d, &[self.requests[r].sent, cause], |e| {
            e.item = label;
        });
        if let Some(n) = entry {
            self.nothing_goes(d);
            self.left_waiting(d, n, NETWORK_RETRY_MS);
        }
        self.pump(d, cause);
    }

    pub(crate) fn answer_with(&mut self, r: usize, reply: Reply, cause: u64) {
        let d = self.requests[r].device;
        if let Some(wait) = self.trip(d) {
            self.after(
                wait,
                Task::Answer {
                    request: r,
                    reply,
                    cause,
                },
            );
        }
    }

    fn answer(&mut self, r: usize, status: SendStatus, cause: u64) {
        let frame = ServerFrame::SendResult {
            req_id: u32::try_from(r).unwrap_or(u32::MAX),
            status,
        }
        .to_bytes();
        self.answer_with(r, Reply::Send(frame), cause);
    }

    fn reject(&mut self, r: usize, reason: RejectReason, retry: u32, cause: u64) {
        let d = self.requests[r].device;
        let why = if reason == RejectReason::Unavailable {
            "unavailable"
        } else {
            "refused"
        };
        let id = self.serve(Kind::Rejected, d, &[cause], |e| {
            e.outcome = Some(why.into());
        });
        self.answer(
            r,
            SendStatus::Rejected {
                reason,
                retry_after_ms: retry,
            },
            id,
        );
    }

    /// The send path's checks, then the store's commit.
    fn on_request(&mut self, r: usize) {
        let (d, dead) = (self.requests[r].device, self.requests[r].dead);
        if dead && !self.devices[d].link.up {
            return; // It was on the wire when the route went.
        }
        if !self.server.up {
            return; // Nobody answers; the device's deadline passes.
        }
        let cause = self.requests[r].sent;
        #[cfg(feature = "planted-defects")]
        if self.has(Defect::RepliesBeforeStoring) && self.requests[r].entry.is_some() {
            let label = self.requests[r]
                .entry
                .and_then(|n| self.devices[d].disk.outbox.get(&n))
                .map(|e| self.packets[e.packet].label.clone());
            let id = self.serve(Kind::Replied, d, &[cause], |e| e.item = label);
            self.answer(r, SendStatus::Accepted, id);
        }
        self.after(STORE_MS, Task::Commit { request: r, cause });
    }

    #[allow(
        clippy::too_many_lines,
        reason = "the send path's checks, in the order the service makes them"
    )]
    fn on_commit(&mut self, r: usize, cause: u64) {
        let d = self.requests[r].device;
        let bytes = match self.requests[r].what.clone() {
            Ask::Send(b) => b,
            Ask::Log(b) => {
                self.on_log(r, &b, cause);
                return;
            }
            Ask::Sign { device, add } => {
                self.on_sign(r, device, add, cause);
                return;
            }
            Ask::List { .. } => {
                let up = self.server.store_up;
                self.answer_with(r, Reply::Done(up), cause);
                return;
            }
            Ask::Room { call } => {
                self.on_ticket(r, call, cause);
                return;
            }
        };
        let Ok(ClientFrame::Send(s)) = ClientFrame::decode(&bytes, &self.limits) else {
            self.reject(r, RejectReason::TooLarge, 0, cause);
            return;
        };
        let SendPayload::PerDevice(items) = &s.payload else {
            return;
        };
        let Some(first) = items.first() else {
            return;
        };
        let devices: Vec<usize> = items.iter().filter_map(|i| device_of(&i.device)).collect();
        let body = first.envelope.clone();
        let Some(p) = packet_of(&body) else {
            return;
        };
        let label = self.packets[p].label.clone();
        if let Some(status) = self.mismatch(d, &devices) {
            let id = self.serve(Kind::ListRefused, d, &[cause], |e| e.item = Some(label));
            self.answer(r, status, id);
            return;
        }
        let refused = self.fault(
            Hook::BeforeStoreCommit,
            d,
            std::slice::from_ref(&label),
            cause,
        );
        if refused.is_some() || !self.server.store_up {
            self.reject(
                r,
                RejectReason::Unavailable,
                RETRY_MS,
                refused.map_or(cause, |x| x.2),
            );
            return;
        }
        let keep = ms(IDEMPOTENCY_RETENTION);
        let now = self.now;
        self.server
            .records
            .retain(|_, x| now.saturating_sub(x.at) <= keep);
        let (done, seqs) = if let Some(rec) = self.server.records.get(&s.idempotency_key) {
            if rec.devices != devices {
                self.reject(r, RejectReason::IdempotencyConflict, 0, cause);
                return;
            }
            let seqs = rec.seqs.clone();
            let id = self.see(Kind::Replayed, "store", &[cause], |e| {
                e.item = Some(label.clone());
            });
            (id, seqs)
        } else {
            if devices
                .iter()
                .any(|x| self.server.boxes[*x].entries.len() >= MAX_PER_DEVICE)
            {
                self.reject(r, RejectReason::Unavailable, RETRY_MS, cause);
                return;
            }
            let lasts = s.hints.expire_after_s.map(|x| u64::from(x) * 1_000);
            let (id, seqs) = self.store(p, &devices, &label, lasts, cause);
            self.server.records.insert(
                s.idempotency_key,
                Record {
                    at: now,
                    devices: devices.clone(),
                    seqs: seqs.clone(),
                },
            );
            (id, seqs)
        };
        // Stored; only now the answer, then the routing.
        let lost = self.fault(Hook::BeforeSendReply, d, std::slice::from_ref(&label), done);
        if let Some((effect, _, hit)) = lost {
            if effect == Effect::DropAndDisconnect && self.devices[d].link.up {
                self.route_down(d, hit);
            }
        } else {
            let id = self.serve(Kind::Replied, d, &[done], |e| e.item = Some(label));
            self.answer(r, SendStatus::Accepted, id);
        }
        self.route(&devices, &seqs, done);
        if !s.hints.silent {
            let ring = s.hints.expire_after_s.is_some();
            for x in devices {
                if !self.server.sessions.contains_key(&x) {
                    self.wake(x, ring, done);
                }
            }
        }
    }

    /// One transaction: every device's next `seq`, together.
    fn store(
        &mut self,
        p: usize,
        devices: &[usize],
        label: &str,
        lasts: Option<u64>,
        cause: u64,
    ) -> (u64, Vec<u64>) {
        let expires = lasts.map_or(u64::MAX, |x| self.now + x);
        #[cfg(feature = "planted-defects")]
        let expires = if self.has(Defect::RingsWhenever) {
            u64::MAX
        } else {
            expires
        };
        let n = u64::try_from(devices.len()).unwrap_or(u64::MAX);
        let id = self.see(Kind::Stored, "store", &[cause], |e| {
            e.item = Some(label.into());
            e.n = Some(n);
        });
        let mut seqs = Vec::with_capacity(devices.len());
        for x in devices {
            let seq = self.server.boxes[*x].last_seq + 1;
            self.server.boxes[*x].last_seq = seq;
            let alias = self.world.devices[*x].alias.clone();
            let event = self.see(Kind::Queued, "store", &[id], |e| {
                e.item = Some(label.into());
                e.device = Some(alias);
                e.seq = Some(seq);
                e.n = lasts;
            });
            self.server.boxes[*x].entries.push_back(Stored {
                expires,
                seq,
                at: self.now,
                packet: p,
                event,
            });
            seqs.push(seq);
        }
        (id, seqs)
    }

    pub(crate) fn route(&mut self, devices: &[usize], seqs: &[u64], cause: u64) {
        for (x, seq) in devices.iter().zip(seqs) {
            let Some(s) = self.server.boxes[*x].entries.iter().find(|s| s.seq == *seq) else {
                continue; // Already acknowledged: a replay has nothing left to route.
            };
            let (label, event) = (self.packets[s.packet].label.clone(), s.event);
            if !self.server.sessions.contains_key(x) {
                self.serve(Kind::Waiting, *x, &[event], |e| {
                    e.item = Some(label);
                    e.seq = Some(*seq);
                });
                continue;
            }
            let wait = ROUTE_MS + self.net.below(3);
            let task = Task::Notice {
                device: *x,
                seq: *seq,
                cause: event,
            };
            match self.fault(Hook::BeforeRouterNotice, *x, &[label], cause) {
                Some((Effect::Drop, _, _)) => {}
                Some((Effect::Delay, delay, _)) => self.after(wait + delay, task),
                Some(_) => {
                    self.after(wait, task.clone());
                    self.after(wait + 1, task);
                }
                None => self.after(wait, task),
            }
        }
    }

    fn on_answer(&mut self, r: usize, reply: &Reply, cause: u64) {
        let asked = self.requests[r].clone();
        let d = asked.device;
        if asked.dead || asked.life != self.devices[d].life || !self.devices[d].link.up {
            // A new client does not end the app's request; only the app's end or the route does.
            if asked.dead || self.devices[d].app != App::Running || !self.devices[d].link.up {
                return;
            }
        }
        if let (Reply::Done(ok), what) = (reply, &asked.what) {
            let (ok, what) = (*ok, what.clone());
            if self.devices[d].request == Some(r) {
                self.devices[d].request = None;
            }
            self.requests[r].dead = true;
            self.on_done(d, asked.entry, &what, ok, cause);
            return;
        }
        if self.slot_fault(d, r, reply, cause) {
            return;
        }
        if self.devices[d].request == Some(r) {
            self.devices[d].request = None;
        }
        self.requests[r].dead = true;
        let frame = match reply {
            Reply::Send(f) => f,
            Reply::Log(status, body) => {
                self.on_log_answer(d, *status, body, cause);
                return;
            }
            Reply::Done(_) => return,
        };
        let Ok(ServerFrame::SendResult { status, .. }) = ServerFrame::decode(frame, &self.limits)
        else {
            return;
        };
        let Some(n) = asked.entry else {
            return;
        };
        let Some(e) = self.devices[d].disk.outbox.get(&n).cloned() else {
            return;
        };
        match status {
            SendStatus::Accepted => self.on_accepted(d, n, &e, cause),
            SendStatus::DeviceMismatch(m) => {
                self.refresh_list(d, n, &m, cause);
                return;
            }
            // It waits for as long as the server says, in a direct chat or a group.
            SendStatus::Rejected {
                reason,
                retry_after_ms,
            } if reason.is_retryable() => {
                let label = self.packets[e.packet].label.clone();
                self.see_at(Kind::SendRefused, d, &[cause], |ev| {
                    ev.item = Some(label);
                    ev.outcome = Some("waits".into());
                });
                // The rest of the outbox has its turn all the same.
                self.left_waiting(d, n, retry_after_ms);
            }
            SendStatus::Rejected { .. } => self.give_up(d, n, "failed", cause),
        }
        self.pump(d, cause);
    }

    /// An answer that is only yes or no.
    fn on_done(&mut self, d: usize, entry: Option<u64>, what: &Ask, ok: bool, cause: u64) {
        match what {
            Ask::Sign { device, add } if ok => self.on_signed(d, *device, *add, cause),
            Ask::List { person, extra } if ok => {
                self.on_list_read(d, entry, *person, extra, cause);
                return;
            }
            Ask::List { .. } => {
                if let Some(n) = entry {
                    self.left_waiting(d, n, NETWORK_RETRY_MS);
                }
            }
            Ask::Room { call } => self.on_ticket_answer(d, *call, ok, cause),
            _ => {}
        }
        self.pump(d, cause);
    }

    fn on_accepted(&mut self, d: usize, n: u64, e: &Entry, cause: u64) {
        self.devices[d].disk.outbox.remove(&n);
        let label = self.packets[e.packet].label.clone();
        let id = self.see_at(Kind::Accepted, d, &[cause], |ev| {
            ev.item = Some(label.clone());
            ev.n = Some(e.attempts);
        });
        self.told(d, n, id);
        let Body::Message(m) = self.packets[e.packet].body else {
            return;
        };
        if let Some(o) = self.devices[d]
            .disk
            .rows
            .get_mut(&m)
            .and_then(|r| r.outgoing.as_mut())
        {
            o.accepted();
        }
        self.settle(d, m, &[id]);
        // `sync_sent`: a direct message's transcript to the sender's own other devices. A group
        // message they read from its log.
        let person = self.world.devices[d].person;
        if let Chat::Direct(_) = self.messages[m].to
            && self.listed(d, person).len() > 1
        {
            let chat = self.messages[m].to;
            self.enqueue(
                d,
                Body::Transcript(m),
                format!("{label}:transcript"),
                chat,
                Target::Own,
                true,
                id,
            );
        }
    }

    // ------------------------------------------------------------ the delivery service

    fn on_accept(&mut self, c: usize, cause: u64) {
        let d = self.conns[c].device;
        if self.conns[c].cut || !self.conns[c].client || !self.server.up {
            return;
        }
        self.server.opened += 1;
        self.conns[c].opened = self.server.opened;
        let hello = ServerFrame::Hello(control::Hello {
            nonce: vec![0; NONCE_LEN],
            server_time_ms: self.now,
            protocol_versions: vec![PROTOCOL_VERSION],
            store_generation: 1,
            server_name: "delivery.sim".into(),
        });
        self.carry_down(d, c, &hello, cause);
    }

    fn server_frame(&mut self, c: usize, frame: &Bytes, cause: u64) {
        let d = self.conns[c].device;
        if frame.is_empty() {
            self.end_session(c, "closed", cause);
            return;
        }
        match ClientFrame::decode(frame, &self.limits) {
            Ok(ClientFrame::Auth(a)) => self.on_auth(d, c, &a, cause),
            Ok(ClientFrame::Ack { up_to_seq }) => self.on_ack(d, c, up_to_seq, cause),
            _ => {}
        }
    }

    fn on_auth(&mut self, d: usize, c: usize, a: &control::Auth, cause: u64) {
        if a.validate().is_err() {
            return;
        }
        // A device that was removed is refused, once the service has the new list.
        let person = self.world.devices[d].person;
        if !self.is_linked(d) && !self.server.lists[person].contains(&d) {
            self.conns[c].server = false;
            self.sign_out(d, cause);
            return;
        }
        // The device holds everything up to `last_acked_seq`: treated as an ACK (invariant 3).
        if a.last_acked_seq > 0 && self.server.store_up {
            self.delete_up_to(d, a.last_acked_seq, "auth", cause);
        }
        // One live connection per device: the one opened last keeps it (invariant 4). An
        // older one whose `Auth` comes late is closed.
        let held = self.server.sessions.get(&d).map(|s| s.conn);
        if held.is_some_and(|h| self.conns[h].opened > self.conns[c].opened) {
            self.conns[c].server = false;
            self.serve(Kind::LateConnection, d, &[cause], |_| {});
            return;
        }
        if self.server.sessions.contains_key(&d) {
            self.close_with(d, CloseCode::Replaced, cause);
        }
        let id = self.serve(Kind::SessionOpen, d, &[cause], |e| {
            e.seq = Some(a.last_acked_seq);
        });
        self.server.sessions.insert(
            d,
            Session {
                conn: c,
                since: self.now,
                cursor: Cursor::new(a.last_acked_seq),
                acked: a.last_acked_seq,
                window_full: false,
                needs_drain: false,
                lagged: false,
                unread: 0,
                blocked: None,
                inbox: 0,
            },
        );
        let ok = ServerFrame::AuthOk(control::AuthOk {
            store_generation: 1,
            mailbox_rotated: false,
            resume_after_seq: a.last_acked_seq,
        });
        self.carry_down(d, c, &ok, id);
        self.drain(d, id);
        self.sweep_later(d, c);
    }

    fn sweep_later(&mut self, d: usize, c: usize) {
        // ±20 %, as the service's.
        let wait = SAFETY_SWEEP_MS * 4 / 5 + self.timing.below(SAFETY_SWEEP_MS * 2 / 5);
        self.after(wait, Task::Sweep { device: d, conn: c });
    }

    fn end_session(&mut self, c: usize, why: &str, cause: u64) {
        self.conns[c].server = false;
        let d = self.conns[c].device;
        if self.server.sessions.get(&d).is_some_and(|s| s.conn == c) {
            let ended = self.server.sessions.remove(&d);
            self.serve(Kind::SessionClosed, d, &[cause], |e| {
                e.outcome = Some(why.into());
            });
            if let Some(s) = ended.filter(|_| why != "stopped") {
                self.handed_over(d, s.acked, s.since);
            }
        }
    }

    /// The service closes a connection with a code; the client decides from the code.
    pub(crate) fn close_with(&mut self, d: usize, code: CloseCode, cause: u64) {
        let Some(c) = self.server.sessions.get(&d).map(|s| s.conn) else {
            return;
        };
        self.end_session(c, close_name(code), cause);
        if self.devices[d].conn != Some(c) {
            return;
        }
        // The close frame itself is not timed: the device learns at once.
        self.conns[c].client = false;
        self.devices[d].conn = None;
        self.devices[d].held.clear();
        if self.devices[d].connected {
            self.devices[d].followed_until = self.now;
        }
        self.devices[d].connected = false;
        self.see_at(Kind::Disconnected, d, &[cause], |e| {
            e.outcome = Some(close_name(code).into());
        });
        let hint = close::parse_retry(&close::retry_reason(RETRY_MS));
        let wait = match CloseCode::reconnect(code.code()) {
            // `Client` stops for good; the app's next `reconnect` starts another.
            Reconnect::Never => return,
            Reconnect::Now => Backoff::now_jitter(self.timing.unit()),
            Reconnect::Backoff => {
                let hint = (code == CloseCode::SlowConsumer)
                    .then_some(hint)
                    .flatten()
                    .map(|m| Duration::from_millis(u64::from(m)));
                let t = &mut self.timing;
                self.devices[d].backoff.next(hint, || t.unit())
            }
        };
        let life = self.devices[d].life;
        self.after(
            ms(wait).max(1),
            Task::Dial {
                device: d,
                life,
                cause,
            },
        );
    }

    fn on_ack(&mut self, d: usize, c: usize, up_to: u64, cause: u64) {
        let Some(s) = self.server.sessions.get(&d).filter(|s| s.conn == c) else {
            return;
        };
        if !s.cursor.ack_allowed(up_to) {
            let id = self.serve(Kind::AckRefused, d, &[cause], |e| e.seq = Some(up_to));
            self.close_with(d, CloseCode::ProtocolError, id);
            return;
        }
        let covered: Vec<String> = self.server.boxes[d]
            .entries
            .iter()
            .take_while(|s| s.seq <= up_to)
            .map(|s| self.packets[s.packet].label.clone())
            .collect();
        if let Some((effect, _, hit)) = self.fault(Hook::BeforeMailboxAckApply, d, &covered, cause)
        {
            self.serve(Kind::AckLost, d, &[hit], |e| {
                e.seq = Some(up_to);
                e.item = covered.first().cloned();
            });
            if effect == Effect::DropAndDisconnect {
                self.route_down(d, hit);
            }
            return;
        }
        if !self.server.store_up {
            // Not fatal: the next ACK, or the next `Auth`, repeats it.
            self.serve(Kind::AckLost, d, &[cause], |e| {
                e.seq = Some(up_to);
                e.outcome = Some("store_down".into());
            });
            return;
        }
        self.delete_up_to(d, up_to, "ack", cause);
        let mut resume = false;
        if let Some(s) = self.server.sessions.get_mut(&d) {
            s.acked = s.acked.max(up_to);
            if s.window_full && window::room(s.cursor.last_sent(), s.acked, MAX_UNACKED) > 0 {
                s.window_full = false;
                resume = true;
            }
        }
        if resume {
            self.drain(d, cause);
        }
    }

    fn delete_up_to(&mut self, d: usize, up_to: u64, how: &str, cause: u64) {
        let b = &mut self.server.boxes[d];
        let mut n = 0;
        while b.entries.front().is_some_and(|s| s.seq <= up_to) {
            b.entries.pop_front();
            n += 1;
        }
        self.serve(Kind::AckApplied, d, &[cause], |e| {
            e.seq = Some(up_to);
            e.n = Some(n);
            e.outcome = Some(how.into());
        });
    }

    /// Writes an envelope to the device's connection. `false` when the write can't go on.
    fn offer(&mut self, d: usize, seq: u64, packet: usize, how: &str, cause: u64) {
        let Some(s) = self.server.sessions.get_mut(&d) else {
            return;
        };
        let c = s.conn;
        if self.devices[d].stalled {
            s.unread += 1;
        }
        let label = self.packets[packet].label.clone();
        let id = self.serve(Kind::Offered, d, &[cause], |e| {
            e.item = Some(label);
            e.seq = Some(seq);
            e.outcome = Some(how.into());
        });
        let f = ServerFrame::Deliver {
            seq,
            envelope: envelope(packet),
        };
        self.carry_down(d, c, &f, id);
    }

    /// Whether the session can write now; a full socket starts the write timeout.
    fn writable(&mut self, d: usize) -> bool {
        let now = self.now;
        let Some(s) = self.server.sessions.get_mut(&d) else {
            return false;
        };
        if s.unread < SOCKET_ENVELOPES {
            return true;
        }
        if s.blocked.is_none() {
            s.blocked = Some(now);
            let conn = s.conn;
            self.after(
                WRITE_TIMEOUT_MS,
                Task::WriteTimeout {
                    device: d,
                    conn,
                    since: now,
                },
            );
        }
        false
    }

    fn on_notice(&mut self, d: usize, seq: u64, cause: u64) {
        let Some(packet) = self.server.boxes[d]
            .entries
            .iter()
            .find(|s| s.seq == seq && s.expires > self.now)
            .map(|s| s.packet)
        else {
            // Acknowledged meanwhile; the notice still reaches the session's cursor.
            if let Some(s) = self.server.sessions.get_mut(&d)
                && s.cursor.on_live(seq) == LiveAction::Duplicate
            {
                self.serve(Kind::NoticeRepeat, d, &[cause], |e| e.seq = Some(seq));
            }
            return;
        };
        let label = self.packets[packet].label.clone();
        if !self.server.sessions.contains_key(&d) {
            return;
        }
        if !self.writable(d) {
            let mut lagged = false;
            if let Some(s) = self.server.sessions.get_mut(&d) {
                s.inbox += 1;
                // Everything behind the blocked write is in the mailbox too.
                s.needs_drain = true;
                if s.inbox > LIVE_INBOX && !s.lagged {
                    s.lagged = true;
                    lagged = true;
                }
            }
            if lagged {
                self.serve(Kind::Lagged, d, &[cause], |_| {});
            }
            return;
        }
        let Some(s) = self.server.sessions.get_mut(&d) else {
            return;
        };
        if seq > s.cursor.last_sent()
            && window::room(s.cursor.last_sent(), s.acked, MAX_UNACKED) == 0
        {
            s.window_full = true;
            return;
        }
        match s.cursor.on_live(seq) {
            LiveAction::Send => self.offer(d, seq, packet, "live", cause),
            LiveAction::Duplicate => {
                self.serve(Kind::NoticeRepeat, d, &[cause], |e| {
                    e.seq = Some(seq);
                    e.item = Some(label);
                });
            }
            LiveAction::Gap => {
                let id = self.serve(Kind::Gap, d, &[cause], |e| {
                    e.seq = Some(seq);
                    e.item = Some(label);
                });
                self.drain(d, id);
            }
        }
    }

    /// Everything in the mailbox after the cursor, page by page.
    fn drain(&mut self, d: usize, cause: u64) {
        let Some(from) = self.server.sessions.get(&d).map(|s| s.cursor.last_sent()) else {
            return;
        };
        let old = self.now.saturating_sub(ms(MAX_ENVELOPE_AGE));
        if self.server.store_up {
            let b = &mut self.server.boxes[d];
            let before = b.entries.len();
            let now = self.now;
            b.entries
                .retain(|s| (s.at > old || old == 0) && s.expires > now);
            let gone = u64::try_from(before - b.entries.len()).unwrap_or(0);
            if gone > 0 {
                self.serve(Kind::Expired, d, &[cause], |e| e.n = Some(gone));
            }
        }
        let waiting = self.server.boxes[d]
            .entries
            .iter()
            .filter(|s| s.seq > from)
            .count();
        let mut id = 0;
        if waiting > 0 || !self.server.store_up {
            let n = u64::try_from(waiting).unwrap_or(u64::MAX);
            id = self.serve(Kind::Drain, d, &[cause], |e| {
                e.seq = Some(from);
                e.n = Some(n);
            });
        }
        loop {
            if !self.server.store_up {
                let Some(s) = self.server.sessions.get_mut(&d) else {
                    return;
                };
                s.needs_drain = true;
                let conn = s.conn;
                self.after(1_000, Task::Retry { device: d, conn });
                return;
            }
            let Some(s) = self.server.sessions.get_mut(&d) else {
                return;
            };
            let from = s.cursor.last_sent();
            let room = window::room(from, s.acked, MAX_UNACKED);
            if room == 0 {
                s.window_full = true;
                return;
            }
            let limit = usize::try_from(DRAIN_PAGE.min(room)).unwrap_or(usize::MAX);
            let batch: Vec<Stored> = self.server.boxes[d]
                .entries
                .iter()
                .filter(|s| s.seq > from)
                .take(limit)
                .cloned()
                .collect();
            for e in &batch {
                if !self.writable(d) {
                    if let Some(s) = self.server.sessions.get_mut(&d) {
                        s.needs_drain = true;
                    }
                    return;
                }
                let Some(s) = self.server.sessions.get_mut(&d) else {
                    return;
                };
                if s.cursor.on_drained(e.seq) {
                    self.offer(
                        d,
                        e.seq,
                        e.packet,
                        "drained",
                        if id > 0 { id } else { e.event },
                    );
                }
            }
            if batch.len() < limit {
                if let Some(s) = self.server.sessions.get_mut(&d) {
                    s.needs_drain = false;
                }
                return;
            }
        }
    }

    fn service(&mut self, s: Service, up: bool, cause: u64) {
        let name = match s {
            Service::Delivery => "delivery",
            Service::Store => "store",
            Service::Objects => "objects",
            Service::Push => "push",
            Service::Media => "media",
        };
        let kind = if up {
            Kind::ServiceUp
        } else {
            Kind::ServiceDown
        };
        let id = self.see(kind, name, &[cause], |_| {});
        match s {
            Service::Store => self.server.store_up = up,
            Service::Push => self.server.push_up = up,
            Service::Objects => {
                self.server.objects_up = up;
                for d in 0..self.devices.len() {
                    if up {
                        self.transfer(d, id);
                    } else {
                        self.transfer_failed(d, id);
                    }
                }
            }
            Service::Media => {
                self.server.media_up = up;
                self.media(up, id);
            }
            Service::Delivery => {
                self.server.up = up;
                if !up {
                    self.server.stops += 1;
                    // The process stops: its sessions and connections go, the store stays.
                    let open: Vec<usize> = self.server.sessions.keys().copied().collect();
                    for d in open {
                        if let Some(c) = self.server.sessions.get(&d).map(|s| s.conn) {
                            self.conns[c].cut = true;
                            self.end_session(c, "stopped", id);
                        }
                    }
                    for d in 0..self.devices.len() {
                        if let Some(c) = self.devices[d].conn {
                            self.conns[c].cut = true;
                            self.conns[c].client = false;
                            self.devices[d].held.clear();
                            self.offline(d, "service_stopped", id);
                        }
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ the scheduler

    #[allow(
        clippy::too_many_lines,
        reason = "one arm per kind of task, read top to bottom"
    )]
    fn run(&mut self, task: Task) {
        match task {
            Task::Dial {
                device,
                life,
                cause,
            } => {
                if self.devices[device].life == life {
                    self.dial(device, cause);
                }
            }
            Task::Accept { conn, cause } => self.on_accept(conn, cause),
            Task::ToClient { conn, frame, cause } => {
                let d = self.conns[conn].device;
                if self.conns[conn].cut
                    || !self.conns[conn].client
                    || self.devices[d].conn != Some(conn)
                {
                    self.lost_offer(d, &frame, cause);
                } else if self.devices[d].stalled {
                    self.devices[d].held.push((frame, cause));
                } else {
                    self.client_frame(d, &frame, cause);
                }
            }
            Task::ToServer { conn, frame, cause } => {
                let c = &self.conns[conn];
                if !c.cut && c.server && self.server.up {
                    self.server_frame(conn, &frame, cause);
                } else if let Ok(ClientFrame::Ack { up_to_seq }) =
                    ClientFrame::decode(&frame, &self.limits)
                {
                    let d = c.device;
                    self.serve(Kind::AckLost, d, &[cause], |e| {
                        e.seq = Some(up_to_seq);
                        e.outcome = Some("in_flight".into());
                    });
                }
            }
            Task::Save {
                device,
                life,
                seq,
                packet,
                cause,
            } => {
                let dev = &self.devices[device];
                // A new client drops the old one's queue; what it had not saved comes again.
                if dev.life == life && dev.app == App::Running {
                    self.save(device, seq, packet, cause);
                }
            }
            Task::AckTimer { device, life } => {
                if self.devices[device].life == life && self.devices[device].ack_due {
                    let from = self
                        .events
                        .iter()
                        .rev()
                        .take(4096)
                        .find(|e| {
                            matches!(e.kind, Kind::Saved | Kind::CopyDropped | Kind::Discarded)
                                && e.actor == self.world.devices[device].alias
                        })
                        .map_or(0, |e| e.id);
                    self.flush_ack(device, from);
                }
            }
            Task::ReceiptTimer { device, life } => {
                if self.devices[device].life == life {
                    self.devices[device].receipts_due = false;
                    self.flush_receipts(device, 0);
                }
            }
            Task::OutboxTimer { device, life } => {
                if self.devices[device].life == life {
                    self.outbox_timer(device);
                } else if self.devices[device].outbox_wait.is_some() {
                    // The app is the same, only its client is new: keep the timer.
                    let life = self.devices[device].life;
                    self.after(1, Task::OutboxTimer { device, life });
                }
            }
            Task::Request { request } => self.on_request(request),
            Task::Commit { request, cause } => self.on_commit(request, cause),
            Task::Answer {
                request,
                reply,
                cause,
            } => self.on_answer(request, &reply, cause),
            Task::Poll {
                device,
                life,
                group,
            } => {
                if self.devices[device].life == life {
                    self.on_poll(device, group);
                }
            }
            Task::Deadline { request } => {
                let d = self.requests[request].device;
                if self.devices[d].request == Some(request) {
                    self.fail_request(d, 0);
                }
            }
            Task::Notice { device, seq, cause } => self.on_notice(device, seq, cause),
            Task::List { person, cause } => self.on_list(person, cause),
            Task::Keys { device, cause } => self.on_keys(device, cause),
            Task::Push { device, cause } => self.on_push(device, cause),
            Task::LatePush { device } => self.on_late_push(device),
            Task::Handover { device, left } => self.on_handover(device, left),
            Task::GroupWake { device, cause } => {
                if !self.wake(device, false, cause) {
                    self.server.late_groups.insert(device);
                }
            }
            Task::AddressesEnd { group, since } => self.on_addresses_end(group, since),
            Task::Hurry { request } => {
                let d = self.requests[request].device;
                if self.devices[d].request == Some(request) && self.devices[d].leaves_by.is_some() {
                    self.fail_request(d, 0);
                }
            }
            Task::LeaveAgain { device, life } => {
                if self.devices[device].life == life
                    && self.devices[device].sync.is_none()
                    && self.has_to_stay(device)
                {
                    self.sync_all(device, 0);
                }
            }
            Task::Register {
                device,
                life,
                group,
            } => {
                if self.devices[device].life == life {
                    self.on_register(device, group);
                }
            }
            Task::PassEnd { device, life } => {
                if self.devices[device].life == life {
                    self.on_pass_end(device);
                }
            }
            Task::Piece {
                device,
                ticket,
                arrived,
            } => self.on_piece(device, ticket, arrived),
            Task::AgainPiece { device, ticket } => self.on_again(device, ticket),
            Task::RingOver { device, call } => self.on_ring_over(device, call),
            Task::Leg {
                device,
                call,
                cause,
            } => self.on_leg(device, call, cause),
            Task::LegBack {
                device,
                call,
                cause,
            } => self.on_leg_back(device, call, cause),
            Task::LegGone {
                device,
                call,
                since,
            } => self.on_leg_gone(device, call, since),
            Task::Stall {
                device,
                call,
                cause,
            } => self.on_stall(device, call, cause),
            Task::RoomOver { call } => self.on_room_over(call),
            Task::Sweep { device, conn } => {
                if self
                    .server
                    .sessions
                    .get(&device)
                    .is_some_and(|s| s.conn == conn)
                {
                    self.drain(device, 0);
                    self.sweep_later(device, conn);
                }
            }
            Task::Retry { device, conn } => {
                if self
                    .server
                    .sessions
                    .get(&device)
                    .is_some_and(|s| s.conn == conn && s.needs_drain)
                {
                    self.drain(device, 0);
                }
            }
            Task::Idle { conn } => {
                if self.conns[conn].server {
                    self.end_session(conn, "idle", 0);
                }
            }
            Task::WriteTimeout {
                device,
                conn,
                since,
            } => {
                if self
                    .server
                    .sessions
                    .get(&device)
                    .is_some_and(|s| s.conn == conn && s.blocked == Some(since))
                {
                    self.close_with(device, CloseCode::SlowConsumer, 0);
                }
            }
        }
    }

    fn lost_offer(&mut self, d: usize, frame: &Bytes, cause: u64) {
        if let Ok(ServerFrame::Deliver { seq, envelope }) = ServerFrame::decode(frame, &self.limits)
        {
            let label = packet_of(&envelope).map(|p| self.packets[p].label.clone());
            self.see_at(Kind::OfferLost, d, &[cause], |e| {
                e.seq = Some(seq);
                e.item = label;
            });
        }
    }
}

impl Device {
    /// It has receipts that haven't gone.
    pub(crate) fn receipts_waiting(&self) -> bool {
        self.receipts_due || !self.disk.receipts.is_empty()
    }
}

impl Engine {
    fn rings(&self, d: usize, call: usize) -> bool {
        use crate::calls::Phase::{Incoming, Ringing};
        self.devices[d]
            .live
            .as_ref()
            .is_some_and(|l| l.call == call && matches!(l.phase, Incoming | Ringing))
    }

    fn waits_for_leg(&self, d: usize, call: usize, _since: u64) -> bool {
        self.server
            .rooms
            .get(&call)
            .and_then(|r| r.legs.get(&d))
            .is_some_and(|l| !l.up)
    }
}

impl Entry {
    pub(crate) const fn packet(&self) -> usize {
        self.packet
    }
}

fn name_of(h: Hook) -> String {
    serde_json::to_value(h)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

const fn close_name(c: CloseCode) -> &'static str {
    match c {
        CloseCode::SlowConsumer => "slow_consumer",
        CloseCode::ProtocolError => "protocol_error",
        CloseCode::Replaced => "replaced",
        CloseCode::Draining => "draining",
        _ => "closed",
    }
}

pub(crate) const fn level_name(l: Level) -> &'static str {
    match l {
        Level::Delivered => "delivered",
        Level::Read => "read",
        Level::Played => "played",
    }
}

pub(crate) const fn status_name(s: Status) -> &'static str {
    match s {
        Status::Sending => "sending",
        Status::Failed => "failed",
        Status::Sent => "sent",
        Status::Delivered => "delivered",
        Status::Read => "read",
        Status::Played => "played",
    }
}

/// A switch's position, for the trace.
fn switch(c: &Command) -> Option<u64> {
    match c {
        Command::Stall { on, .. } | Command::ReadReceipts { on, .. } => Some(u64::from(*on)),
        Command::Service { up, .. } => Some(u64::from(*up)),
        Command::Review { send, .. } => Some(u64::from(*send)),
        _ => None,
    }
}

/// A command's name and the device it is about, for the trace.
fn describe(c: &Command) -> (&'static str, Option<String>) {
    match c {
        Command::Disconnect { device } => ("disconnect", Some(device.clone())),
        Command::Reconnect { device } => ("reconnect", Some(device.clone())),
        Command::Suspend { device } => ("suspend", Some(device.clone())),
        Command::Resume { device } => ("resume", Some(device.clone())),
        Command::Background { device } => ("background", Some(device.clone())),
        Command::Look { device } => ("look", Some(device.clone())),
        Command::Crash { device } => ("crash", Some(device.clone())),
        Command::Start { device } => ("start", Some(device.clone())),
        Command::Stall { device, .. } => ("stall", Some(device.clone())),
        Command::Send { from, .. } => ("send", Some(from.clone())),
        Command::Open { device, .. } => ("open", Some(device.clone())),
        Command::Close { device } => ("close", Some(device.clone())),
        Command::ReadReceipts { person, .. } => ("read_receipts", Some(person.clone())),
        Command::Remove { person, .. } => ("remove", Some(person.clone())),
        Command::Add { person, .. } => ("add", Some(person.clone())),
        Command::Review { device, .. } => ("review", Some(device.clone())),
        Command::Link { device, .. } => ("link", Some(device.clone())),
        Command::Arm { device, .. } => ("arm", Some(device.clone())),
        Command::Service { .. } => ("service", None),
        Command::Heal {} => ("heal", None),
        Command::SendFile { from, .. } => ("send_file", Some(from.clone())),
        Command::AlterFile { .. } => ("alter_file", None),
        Command::React { device, .. } => ("react", Some(device.clone())),
        Command::Edit { device, .. } => ("edit", Some(device.clone())),
        Command::Play { device, .. } => ("play", Some(device.clone())),
        Command::LinkDevice { device, .. } => ("link_device", Some(device.clone())),
        Command::Revoke { device, .. } => ("revoke", Some(device.clone())),
        Command::Invite { device, .. } => ("invite", Some(device.clone())),
        Command::Directory { .. } => ("directory", None),
        Command::Call { from, .. } => ("call", Some(from.clone())),
        Command::Answer { device } => ("answer", Some(device.clone())),
        Command::HangUp { device } => ("hang_up", Some(device.clone())),
        Command::Mute { device, .. } => ("mute", Some(device.clone())),
        Command::Camera { device, .. } => ("camera", Some(device.clone())),
        Command::SwitchHere { device } => ("switch_here", Some(device.clone())),
    }
}
