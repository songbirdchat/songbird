//! The core for SwiftUI and Compose: `songbird-session` through BoltFFI, chosen by
//! benchmark on the iPhone. Desktop uses `songbird-session` directly.
//!
//! What the apps see:
//! - [`SongbirdCore`]: the one core of the process. Swift and Kotlin start it at launch with
//!   their [`PlatformHost`] and a [`CoreConfig`], with or without a screen;
//! - state as a snapshot and a stream each (an `AsyncStream` in Swift, a `Flow` in Kotlin): the
//!   core's life ([`CoreState`]), the account ([`AccountUpdate`]), the delivery connection
//!   ([`LinkState`]) and the call ([`CallUpdate`]); and what happens ([`CoreEvent`]);
//! - commands: registering, messages and calls. Those that wait on the network are `async`;
//!   reading state is not;
//! - [`PlatformHost`]: what the core asks of the app, implemented once in Swift and once in
//!   Kotlin.
//!
//! Ids cross as 16 bytes (`Data`, `ByteArray`), never strings: BoltFFI's strings are its slow
//! path. Each export calls the core and converts types; [`media`] is the call media.
#![allow(
    unsafe_code,
    reason = "BoltFFI's #[export] and #[data] expand to the extern \"C\" ABI; no hand-written unsafe code is here"
)]

#[cfg(target_os = "android")]
mod android;
mod backup;
mod crash;
mod maps;
pub mod media;
pub mod pass;
mod plans;
mod services;
mod stickers;
mod supervision;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use boltffi::{EventSubscription, data, export};
use songbird_session::{
    CallError, CallPhase, CallState, Changes, Config, Core, CoreError, EndReason, Endpoint,
    Lifecycle, Link, MessageRow, Platform, PlatformError, Received, RegisterError, Status,
    VaultKey,
};
use tokio::sync::broadcast;

use crate::media::{AudioInput, LiveKitMedia, MediaEvent};

boltffi::scaffolding!();

// ---------------------------------------------------------------------- records

/// Where the core is in its life, as the apps see it.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreState {
    /// Started; opening the vault and the account.
    Starting,
    /// Running.
    Ready,
    /// The core can't run (the vault key, the vault or the messages couldn't be opened).
    Failed { reason: String },
    /// Stopped by the app.
    Stopped,
}

impl From<Lifecycle> for CoreState {
    fn from(state: Lifecycle) -> Self {
        match state {
            Lifecycle::Starting => Self::Starting,
            Lifecycle::Ready => Self::Ready,
            Lifecycle::Failed(e) => Self::Failed {
                reason: e.to_string(),
            },
            Lifecycle::Stopped => Self::Stopped,
        }
    }
}

/// What the core needs at start.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreConfig {
    /// The app's private data directory (on iOS, the app group's container).
    pub data_dir: String,
    /// The api's base URL (`https://api.<domain>`; `http://` only to this machine).
    pub api: String,
    /// The api's `server_name`, which request signatures bind.
    pub api_name: String,
    /// Delivery's `host:port`.
    pub ws_addr: String,
    /// Delivery's `server_name`.
    pub ws_name: String,
    /// Billing's base URL.
    pub billing: String,
    /// A Songbird proxy every connection goes through, if set.
    pub proxy: Option<String>,
    /// The content relay link previews are fetched through (`content.<domain>`); `None`:
    /// no previews are fetched.
    pub content_relay: Option<String>,
    /// The push service's public key (32 bytes) on another server than Songbird's own, whose key
    /// the core ships; `None` there: a closed app isn't notified of private groups.
    pub push_key: Option<Vec<u8>>,
    /// Calls can be joined in this process (the app); `false` without a screen (the
    /// notification extension), where calls ring but aren't joined.
    pub media: bool,
    /// The core connects as soon as it is open. `false`: only at the first
    /// [`SongbirdCore::reconnect`] or [`SongbirdCore::woken`], for a process the system may have
    /// started only to look at the groups ([`SongbirdCore::look`]).
    pub connect: bool,
    /// A development machine's CA (PEM or DER), pinned to this endpoint's private addresses.
    /// Only a core built with `dev-tls` takes one; [`SongbirdCore::dev_config`]
    /// gives it. `None` in every other build.
    pub dev_ca: Option<Vec<u8>>,
}

/// A push key as the core takes it; one of another length is none.
pub(crate) fn push_key(key: Option<Vec<u8>>) -> Option<[u8; 32]> {
    key?.try_into().ok()
}

/// Why the core couldn't start.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartFailure {
    /// A core is already running in this process; there is one per process.
    AlreadyRunning,
    /// The operating system refused the core's threads.
    Runtime { reason: String },
    /// The configuration can't be used (an address isn't one, plain HTTP to another machine).
    Config { reason: String },
}

impl std::fmt::Display for StartFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyRunning => f.write_str("a core is already running in this process"),
            Self::Runtime { reason } => write!(f, "the core's runtime: {reason}"),
            Self::Config { reason } => write!(f, "the configuration: {reason}"),
        }
    }
}

impl std::error::Error for StartFailure {}

/// Why a command failed.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreFailure {
    /// The core is starting, failed or stopped.
    NotReady,
    /// There's no account on this device yet.
    NoAccount,
    /// This device already has an account.
    AlreadyRegistered,
    /// The server refused, with its status and its reason word (`invite`, `challenge`…).
    Refused { status: u16, reason: String },
    /// The invite code isn't in the server's format.
    InvalidInvite,
    /// The server couldn't be reached, or didn't answer in time; try again.
    Network,
    /// Another call goes on.
    Busy,
    /// There's no such call.
    NoCall,
    /// Calls can't be joined in this process.
    NoMedia,
    /// That chat can't be called.
    NotCallable,
    /// The call link doesn't work any more (revoked or expired).
    LinkGone,
    /// The call link's lobby is full.
    LobbyFull,
    /// An argument isn't valid (an id that isn't 16 bytes).
    InvalidArgument { reason: String },
    /// What was asked isn't allowed, with the reason to show ("a poll has 2 to 12 options").
    Rejected { reason: String },
    /// The server or the core refused, with the words to show ("That username is taken.").
    Explained { message: String },
    /// Anything else, said for the log (never content or keys).
    Failed { reason: String },
}

impl std::fmt::Display for CoreFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotReady => f.write_str("the core isn't ready"),
            Self::NoAccount => f.write_str("there's no account on this device"),
            Self::AlreadyRegistered => f.write_str("this device already has an account"),
            Self::Refused { status, reason } => write!(f, "the server refused ({status} {reason})"),
            Self::InvalidInvite => f.write_str("the invite code isn't in the right format"),
            Self::Network => f.write_str("the server couldn't be reached"),
            Self::Busy => f.write_str("another call is going on"),
            Self::NoCall => f.write_str("there's no such call"),
            Self::NoMedia => f.write_str("calls can't be joined here"),
            Self::NotCallable => f.write_str("this chat can't be called"),
            Self::LinkGone => f.write_str("this link doesn't work any more"),
            Self::LobbyFull => f.write_str("the lobby is full"),
            Self::InvalidArgument { reason } => write!(f, "invalid argument: {reason}"),
            Self::Rejected { reason } | Self::Failed { reason } => f.write_str(reason),
            Self::Explained { message } => f.write_str(message),
        }
    }
}

impl std::error::Error for CoreFailure {}

/// Why something wasn't sent with "Only send sealed" on, in the user's words.
fn not_sealed(why: songbird_session::SentAs) -> &'static str {
    use songbird_session::SentAs as S;
    match why {
        S::Request | S::Unknown | S::Own | S::Sealed => {
            "Only send sealed is on, and this chat has no key to seal it with yet: they \
             haven't written back. Turn it off in Privacy to send this."
        }
        S::Channel => {
            "Only send sealed is on, and channel posts always show the server who posts them. \
             Turn it off in Privacy to post."
        }
        S::ServerOff => {
            "Only send sealed is on, and this server doesn't take sealed messages. Turn it off \
             in Privacy to send this."
        }
        S::Refused => "Only send sealed is on, and the server refused to deliver this sealed.",
        S::GroupChanging => "Only send sealed is on, and the group is changing. Try again shortly.",
        S::Nudge => {
            "Only send sealed is on, and nudges always show the server who sent them. Turn it \
             off in Privacy to nudge."
        }
    }
}

impl From<CoreError> for CoreFailure {
    fn from(e: CoreError) -> Self {
        match e {
            CoreError::NotReady | CoreError::Stopped(_) => Self::NotReady,
            CoreError::NoAccount => Self::NoAccount,
            CoreError::Registered => Self::AlreadyRegistered,
            CoreError::Register(RegisterError::Refused { status, reason }) => Self::Refused {
                status,
                reason: reason.unwrap_or_default(),
            },
            CoreError::Register(RegisterError::Invite) => Self::InvalidInvite,
            CoreError::Register(RegisterError::Network(_))
            | CoreError::Messenger(songbird_session::MessengerError::Network) => Self::Network,
            CoreError::Messenger(songbird_session::MessengerError::NotSealed(why)) => {
                Self::Explained {
                    message: not_sealed(why).to_owned(),
                }
            }
            CoreError::Messenger(songbird_session::MessengerError::Server(status)) => {
                Self::Refused {
                    status,
                    reason: String::new(),
                }
            }
            CoreError::Call(c) => match c {
                CallError::Busy => Self::Busy,
                CallError::NoCall => Self::NoCall,
                CallError::NoMedia => Self::NoMedia,
                CallError::NotCallable => Self::NotCallable,
                CallError::LinkGone => Self::LinkGone,
                CallError::LobbyFull => Self::LobbyFull,
                CallError::Core(songbird_session::MessengerError::Network) => Self::Network,
                CallError::Stopped(_) => Self::NotReady,
                other @ CallError::Core(_) => Self::Failed {
                    reason: other.to_string(),
                },
            },
            CoreError::Invalid(reason) => Self::Rejected {
                reason: reason.to_owned(),
            },
            CoreError::Refused(message) => Self::Explained { message },
            other => Self::Failed {
                reason: other.to_string(),
            },
        }
    }
}

/// This device's account.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountInfo {
    /// The account (16 bytes).
    pub id: Vec<u8>,
    /// This device (16 bytes).
    pub device: Vec<u8>,
}

impl From<songbird_session::Account> for AccountInfo {
    fn from(a: songbird_session::Account) -> Self {
        Self {
            id: a.id.to_vec(),
            device: a.device.to_vec(),
        }
    }
}

/// The account, as its stream says it.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountUpdate {
    /// The account; none until one is registered.
    pub account: Option<AccountInfo>,
}

/// The delivery connection.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkState {
    /// Not connected, and not trying (no account yet, or stopped).
    Off,
    /// Connecting.
    Connecting,
    /// Connected: messages flow.
    Connected,
    /// Lost; trying again.
    Retrying,
    /// The server closed the connection for this device and won't take it back.
    Refused { code: u16 },
}

impl From<Link> for LinkState {
    fn from(l: Link) -> Self {
        match l {
            Link::Off => Self::Off,
            Link::Connecting => Self::Connecting,
            Link::Connected => Self::Connected,
            Link::Retrying => Self::Retrying,
            Link::Refused(code) => Self::Refused { code },
        }
    }
}

/// A message's status.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageStatus {
    /// The send failed.
    Failed,
    /// Not yet accepted by the server.
    Sending,
    /// Stored by the server.
    Sent,
    /// Delivered to a device.
    Delivered,
    /// Read.
    Read,
    /// Played (voice notes).
    Played,
}

impl From<Status> for MessageStatus {
    fn from(s: Status) -> Self {
        match s {
            Status::Failed => Self::Failed,
            Status::Sending => Self::Sending,
            Status::Sent => Self::Sent,
            Status::Delivered => Self::Delivered,
            Status::Read => Self::Read,
            Status::Played => Self::Played,
        }
    }
}

/// A message.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Its chat (16 bytes).
    pub chat: Vec<u8>,
    /// Its author's account (16 bytes).
    pub author: Vec<u8>,
    /// Its id (16 bytes).
    pub id: Vec<u8>,
    /// The sender's clock (ms).
    pub sent_ms: u64,
    /// When this device stored it (ms).
    pub stored_ms: u64,
    /// Its text (empty for other kinds).
    pub text: String,
    /// Its status.
    pub status: MessageStatus,
}

impl From<MessageRow> for Message {
    fn from(m: MessageRow) -> Self {
        Self {
            chat: m.chat.to_vec(),
            author: m.author.to_vec(),
            id: m.id.to_vec(),
            sent_ms: m.sent_ms,
            stored_ms: m.stored_ms,
            text: m.text,
            status: m.status.into(),
        }
    }
}

/// Why a call ended.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallEnd {
    /// Someone hung up.
    Hangup,
    /// Declined here (or on another of this account's devices).
    Declined,
    /// They declined.
    TheyDeclined,
    /// They were in another call.
    Busy,
    /// It rang here and stopped.
    Missed,
    /// Nobody answered.
    NoAnswer,
    /// Answered on another of this account's devices.
    AnsweredElsewhere,
    /// Removed from the room.
    Removed,
    /// The call couldn't go on.
    Failed,
    /// A call link's admin didn't let this device in from the lobby.
    NotAdmitted,
    /// Another of this account's devices took the call over (`CallInfo::elsewhere` names it).
    Moved,
}

impl From<EndReason> for CallEnd {
    fn from(r: EndReason) -> Self {
        match r {
            EndReason::Hangup => Self::Hangup,
            EndReason::Declined => Self::Declined,
            EndReason::TheyDeclined => Self::TheyDeclined,
            EndReason::Busy => Self::Busy,
            EndReason::Missed => Self::Missed,
            EndReason::NoAnswer => Self::NoAnswer,
            EndReason::AnsweredElsewhere => Self::AnsweredElsewhere,
            EndReason::Removed => Self::Removed,
            EndReason::Failed => Self::Failed,
            EndReason::NotAdmitted => Self::NotAdmitted,
            EndReason::Moved => Self::Moved,
        }
    }
}

/// Where a call is.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallStage {
    /// Calling out: setting up and reaching the other side.
    Calling,
    /// Calling out: their devices ring.
    Ringing,
    /// Ringing here.
    Incoming,
    /// Waiting in a call link's lobby.
    Lobby,
    /// Joining.
    Connecting,
    /// In the room with someone.
    Connected,
    /// Over.
    Ended { reason: CallEnd },
}

impl From<CallPhase> for CallStage {
    fn from(p: CallPhase) -> Self {
        match p {
            CallPhase::Calling => Self::Calling,
            CallPhase::Ringing => Self::Ringing,
            CallPhase::Incoming => Self::Incoming,
            CallPhase::Lobby => Self::Lobby,
            CallPhase::Connecting => Self::Connecting,
            CallPhase::Connected => Self::Connected,
            CallPhase::Ended(r) => Self::Ended { reason: r.into() },
        }
    }
}

/// A participant of the call.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallParticipant {
    /// Their identity in the room.
    pub identity: String,
    /// Their account (16 bytes), once their hello checked out (a call link's call: once their
    /// key came from the device their card names).
    pub account: Option<Vec<u8>>,
    /// The name their card gives in a call link's call (unverified unless `account` is a
    /// contact).
    pub name: Option<String>,
    /// Their media decrypts.
    pub decrypting: bool,
    /// Their microphone is muted.
    pub muted: bool,
    /// Their hand is raised.
    pub hand: bool,
}

/// Someone waiting in a call link's lobby, as their card says (unverified).
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LobbyGuest {
    /// Their place in the lobby (16 bytes; `admit` takes it).
    pub handle: Vec<u8>,
    /// The account their card names (16 bytes).
    pub account: Vec<u8>,
    /// The name their card gives (may be empty).
    pub name: String,
}

/// What a call link's call adds.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkCallInfo {
    /// This device made the link: it lets people in from the lobby.
    pub admin: bool,
    /// The link has a lobby.
    pub lobby: bool,
    /// The link's name, as its admin sent it (empty until then).
    pub title: String,
    /// Who waits in the lobby (the admin sees them).
    pub waiting: Vec<LobbyGuest>,
}

/// The call.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallInfo {
    /// The call (16 bytes).
    pub id: Vec<u8>,
    /// The other person of a 1:1 call (16 bytes).
    pub peer: Option<Vec<u8>>,
    /// The group of a group call (16 bytes).
    pub group: Option<Vec<u8>>,
    /// Video was offered.
    pub video: bool,
    /// Where it is.
    pub stage: CallStage,
    /// The verification code both sides see: four symbols of 6 bits each.
    pub code: Option<Vec<u8>>,
    /// This device's microphone is muted.
    pub muted: bool,
    /// The room's connection is being made again.
    pub reconnecting: bool,
    /// This device's hand is raised.
    pub hand: bool,
    /// Who else is in the room.
    pub participants: Vec<CallParticipant>,
    /// A call link's call: its link.
    pub link: Option<LinkCallInfo>,
    /// "Use less data for calls" is on (the call screen says "Using less data").
    pub low_data: bool,
    /// This account placed (or joined) the call; else it rang here.
    pub outgoing: bool,
    /// When it connected (ms since the epoch); carried on from another device: when it first
    /// connected there.
    pub since_ms: Option<u64>,
    /// The device of this account that answered it, or that it moved to ("Answered on …",
    /// "Moved to …"); empty when that device gave no name.
    pub elsewhere: Option<String>,
    /// "Move to…": the device asked to pick the call up, while it may.
    pub moving_to: Option<String>,
    /// The device this one took the call over from.
    pub carried_from: Option<String>,
}

/// A call going on on another of this account's devices, which this one may carry on
/// ("On a call with Mara on your iPhone · Switch here").
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallElsewhere {
    /// The call (16 bytes).
    pub call: Vec<u8>,
    /// The device it goes on on (16 bytes).
    pub device: Vec<u8>,
    /// That device's name (this device's label for it, else its own); empty when unknown.
    pub device_name: String,
    /// The other person of a 1:1 call (16 bytes).
    pub peer: Option<Vec<u8>>,
    /// The group of a group call (16 bytes).
    pub group: Option<Vec<u8>>,
    /// A call link's name.
    pub link_name: Option<String>,
    /// Video.
    pub video: bool,
    /// When it connected (that device's clock).
    pub since_ms: u64,
    /// That device asked this one to pick it up ("Move to…"): ring softly.
    pub asked: bool,
}

impl From<songbird_session::LiveElsewhere> for CallElsewhere {
    fn from(e: songbird_session::LiveElsewhere) -> Self {
        Self {
            call: e.call.to_vec(),
            device: e.device.to_vec(),
            device_name: e.device_name,
            peer: e.peer.map(|p| p.to_vec()),
            group: e.group.map(|g| g.to_vec()),
            link_name: e.link_name,
            video: e.video,
            since_ms: e.since_ms,
            asked: e.asked,
        }
    }
}

/// The call going on elsewhere, as its stream says it.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElsewhereUpdate {
    /// The call, or none.
    pub call: Option<CallElsewhere>,
}

impl From<CallState> for CallInfo {
    fn from(c: CallState) -> Self {
        Self {
            id: c.id.to_vec(),
            peer: c.peer.map(|p| p.to_vec()),
            group: c.group.map(|g| g.to_vec()),
            video: c.video,
            stage: c.phase.into(),
            code: c.code.map(|c| c.to_vec()),
            muted: c.muted,
            reconnecting: c.reconnecting,
            low_data: c.low_data,
            outgoing: c.outgoing,
            since_ms: c.since_ms,
            elsewhere: c.elsewhere,
            moving_to: c.moving_to,
            carried_from: c.carried_from,
            hand: c.hand,
            participants: c
                .participants
                .into_iter()
                .map(|p| CallParticipant {
                    identity: p.identity,
                    account: p.account.map(|a| a.to_vec()),
                    name: p.name,
                    decrypting: p.decrypting,
                    muted: p.muted,
                    hand: p.hand,
                })
                .collect(),
            link: c.link.map(|l| LinkCallInfo {
                admin: l.admin,
                lobby: l.lobby,
                title: l.title,
                waiting: l
                    .waiting
                    .into_iter()
                    .map(|w| LobbyGuest {
                        handle: w.handle.to_vec(),
                        account: w.account.to_vec(),
                        name: w.name,
                    })
                    .collect(),
            }),
        }
    }
}

/// What the call's media says beside the call's state: others' video, and who speaks.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallMediaEvent {
    /// A decoded frame of someone's camera (or screen, with `screen`): RGBA, `width * 4` bytes
    /// a row, to be turned `rotation` degrees clockwise for display. Frames a slow reader hasn't
    /// taken are dropped, never queued: the newest is what a tile shows.
    Frame {
        identity: String,
        screen: bool,
        width: u32,
        height: u32,
        rotation: u16,
        pixels: Vec<u8>,
    },
    /// Their camera (or screen) went off: no frames until the next.
    Off { identity: String, screen: bool },
    /// Who speaks now, loudest first, and this device's own level (0 to 100).
    Speaking { identities: Vec<String>, level: u8 },
    /// This device's screen is shared now, or no longer.
    Sharing { on: bool },
}

impl From<MediaEvent> for CallMediaEvent {
    fn from(e: MediaEvent) -> Self {
        match e {
            MediaEvent::Frame {
                identity,
                screen,
                width,
                height,
                rotation,
                pixels,
            } => Self::Frame {
                identity,
                screen,
                width,
                height,
                rotation,
                pixels,
            },
            MediaEvent::Off { identity, screen } => Self::Off { identity, screen },
            MediaEvent::Speaking { identities, level } => Self::Speaking { identities, level },
            MediaEvent::Sharing { on } => Self::Sharing { on },
        }
    }
}

/// The call, as its stream says it.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallUpdate {
    /// The call; none before the first (an ended call stays until the next).
    pub call: Option<CallInfo>,
}

/// What happened.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreEvent {
    /// A new message (incoming, or sent from another of this account's devices).
    Message { message: Message },
    /// One of this account's messages changed status.
    Status { id: Vec<u8>, status: MessageStatus },
    /// Someone started or stopped typing: in `chat` (their account for a 1:1 chat, else the
    /// group's id).
    Typing {
        chat: Vec<u8>,
        account: Vec<u8>,
        started: bool,
    },
    /// A chat changed otherwise (a reaction, an edit, a group's title): read it again.
    ChatChanged { chat: Vec<u8> },
    /// A fetched profile is ready to read.
    ProfileRefreshed { account: Vec<u8> },
    /// A story came or went, or someone saw or liked one of this account's.
    StoriesChanged,
    /// Something else changed: read the chats again.
    Changed,
    /// This device's keys are on the server: others can write to it.
    Published,
    /// The reader fell behind and missed events: read the chats again.
    Lagged,
    /// Something to show as a notification (the notification rules decided it).
    Notice { notice: Notification },
    /// Something about this account's security to show at once.
    Security { alert: SecurityAlert },
    /// A contact nudged this account (nudges are on for them): shake their chat.
    Nudged { account: Vec<u8> },
    /// Add file `idx` of message (`author`, `id`) to the photo library ("Save to photos" is on,
    /// and its chat is neither locked nor disappearing).
    SaveToPhotos {
        author: Vec<u8>,
        id: Vec<u8>,
        idx: u32,
        video: bool,
    },
}

/// Something about this account's security the user should know at once.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityAlert {
    /// `count` new devices were linked to this account: if it wasn't the user, remove them in
    /// Linked devices.
    NewDevices { count: u32 },
    /// Songbird's key log contradicts itself: the server may show this account something
    /// others don't see. Check safety numbers in person.
    KeyLogFork,
}

impl From<songbird_session::SecurityAlert> for SecurityAlert {
    fn from(a: songbird_session::SecurityAlert) -> Self {
        match a {
            songbird_session::SecurityAlert::NewDevices { count } => Self::NewDevices { count },
            songbird_session::SecurityAlert::KeyLogFork => Self::KeyLogFork,
        }
    }
}

/// What a notification is about.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Message,
    Reaction,
    Call,
}

/// A notification to show: one per chat, a newer one replacing the older.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub chat: Vec<u8>,
    pub kind: NoticeKind,
    pub title: String,
    pub body: String,
    pub silent: bool,
    /// The message tone or ringtone, by name.
    pub tone: String,
    /// Who it's from, for their photo on the notice; `None` when the content is hidden, and for
    /// a group's call.
    pub from: Option<Vec<u8>>,
    /// Their name (empty when `from` is `None`).
    pub from_name: String,
    /// A group's notice (the group's photo leads); `false` when the content is hidden.
    pub group: bool,
}

impl From<songbird_session::Notice> for Notification {
    fn from(n: songbird_session::Notice) -> Self {
        use songbird_session::NoticeKind as K;
        Self {
            chat: n.chat.to_vec(),
            kind: match n.kind {
                K::Message => NoticeKind::Message,
                K::Reaction => NoticeKind::Reaction,
                K::Call => NoticeKind::Call,
            },
            title: n.title,
            body: n.body,
            silent: n.silent,
            tone: n.tone,
            from: n.from.map(|a| a.to_vec()),
            from_name: n.from_name,
            group: n.group,
        }
    }
}

impl From<songbird_session::CoreEvent> for CoreEvent {
    fn from(e: songbird_session::CoreEvent) -> Self {
        use songbird_session::CoreEvent as E;
        let chat = |c: [u8; 16]| Self::ChatChanged { chat: c.to_vec() };
        match e {
            E::Published => Self::Published,
            E::ProfileRefreshed(account) => Self::ProfileRefreshed {
                account: account.to_vec(),
            },
            E::Notice(n) => Self::Notice { notice: n.into() },
            E::Security(a) => Self::Security { alert: a.into() },
            E::SaveToPhotos {
                author,
                id,
                idx,
                video,
            } => Self::SaveToPhotos {
                author: author.to_vec(),
                id: id.to_vec(),
                idx,
                video,
            },
            E::Received(r) => match r {
                Received::Message(m) => Self::Message { message: m.into() },
                Received::Status { id, status } => Self::Status {
                    id: id.to_vec(),
                    status: status.into(),
                },
                Received::Typing { account, started } => Self::Typing {
                    chat: account.to_vec(),
                    account: account.to_vec(),
                    started,
                },
                Received::GroupTyping {
                    account,
                    started,
                    group,
                } => Self::Typing {
                    chat: group.to_vec(),
                    account: account.to_vec(),
                    started,
                },
                Received::Reaction { author, .. }
                | Received::Edited { author, .. }
                | Received::Deleted { author, .. } => chat(author),
                Received::Joined { group }
                | Received::RemovedFromGroup { group }
                | Received::GroupUpdated { group, .. }
                | Received::GroupRulesBroken { group } => chat(group),
                Received::TimerChanged { chat: c, .. }
                | Received::SceneChanged { chat: c, .. }
                | Received::LiveLocation { chat: c, .. }
                | Received::Pinned { chat: c, .. }
                | Received::RsvpChanged { chat: c, .. }
                | Received::LocationDeclined { chat: c, .. } => chat(c),
                Received::Nudge { account } => Self::Nudged {
                    account: account.to_vec(),
                },
                Received::RequestAnswered { account, .. } => chat(account),
                Received::StoriesChanged => Self::StoriesChanged,
                _ => Self::Changed,
            },
        }
    }
}

// ---------------------------------------------------------------------- the platform

/// What the core asks of the app. Swift and Kotlin implement it once each.
#[export]
pub trait PlatformHost: Send + Sync {
    /// The 32-byte vault key from the Keychain (iOS) or the Keystore (Android): the one kept,
    /// or a new one made and kept now. An empty answer means the key store can't give one now
    /// (before the phone's first unlock, for example); `reason` then says why.
    fn vault_key(&self) -> KeyAnswer;
}

/// The platform's answer to [`PlatformHost::vault_key`].
#[data]
#[derive(Clone, PartialEq, Eq)]
pub struct KeyAnswer {
    /// The key, or empty.
    pub key: Vec<u8>,
    /// Why there is no key; empty with a key.
    pub reason: String,
}

/// Never the key itself, even in a log.
impl std::fmt::Debug for KeyAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyAnswer")
            .field("key", &format_args!("<{} bytes>", self.key.len()))
            .field("reason", &self.reason)
            .finish()
    }
}

/// The app's [`PlatformHost`] as the core's [`Platform`].
struct Host(Arc<dyn PlatformHost>);

impl Platform for Host {
    fn vault_key(&self) -> Result<VaultKey, PlatformError> {
        let answer = self.0.vault_key();
        // Wiped when it goes, whatever this returns: the key's only copy outside `VaultKey`.
        let bytes = zeroize::Zeroizing::new(answer.key);
        if bytes.is_empty() {
            return Err(PlatformError::Unavailable(answer.reason));
        }
        let key: [u8; 32] = bytes.as_slice().try_into().map_err(|_| {
            PlatformError::Refused(format!("a vault key of {} bytes, not 32", bytes.len()))
        })?;
        Ok(VaultKey::new(key))
    }
}

// ---------------------------------------------------------------------- the core

/// Set while a core runs: there is one per process.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// How many items a stream holds for a slow reader. A state stream's feeder waits rather than
/// drop one (BoltFFI's buffer refuses when full); the newest state is what a screen wants.
const STREAM_BUFFER: usize = 64;
/// The call media stream's buffer: a few frames (each up to 3.7 MB), never a backlog.
const MEDIA_BUFFER: usize = 6;

/// Feeds `changes` into `sink` as `map` turns them, on `core`'s runtime. A full buffer waits
/// for the reader (BoltFFI's single-consumer stream refuses rather than queue).
fn feed<T, U>(
    core: &Core,
    mut changes: Changes<T>,
    sink: &Arc<EventSubscription<U>>,
    map: impl Fn(T) -> U + Send + 'static,
) where
    T: Clone + Send + Sync + 'static,
    U: Clone + Send + 'static,
{
    let sink = Arc::clone(sink);
    core.spawn(async move {
        while let Some(value) = changes.next().await {
            if !push(&sink, map(value)).await {
                return;
            }
        }
    });
}

/// [`feed`] for a view the store fills: from the moment the core has opened its store,
/// never the blank it starts with. A core starting again (the iPhone's, each time it
/// comes back to the front) would otherwise tell the screens there are no chats and
/// every setting is the default, and the app would act on that: an open chat "not found", the
/// app icon switched to the main one and back.
fn feed_opened<T, U>(
    core: &Core,
    mut changes: Changes<T>,
    sink: &Arc<EventSubscription<U>>,
    map: impl Fn(T) -> U + Send + 'static,
) where
    T: Clone + Send + Sync + 'static,
    U: Clone + Send + 'static,
{
    let mut life = core.lifecycle().changes();
    let sink = Arc::clone(sink);
    core.spawn(async move {
        loop {
            match life.next().await {
                Some(Lifecycle::Starting) => {}
                Some(Lifecycle::Ready) => break,
                Some(Lifecycle::Failed(_) | Lifecycle::Stopped) | None => return,
            }
        }
        // The first value now is the store's (the views were filled before the core was ready).
        while let Some(value) = changes.next().await {
            if !push(&sink, map(value)).await {
                return;
            }
        }
    });
}

/// Pushes `item`, waiting while the buffer is full; `false` once nobody reads.
async fn push<U: Clone + Send + 'static>(sink: &EventSubscription<U>, item: U) -> bool {
    while !sink.push_event(item.clone()) {
        if !sink.is_active() {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    true
}

// Composer destinations are ordinary chat IDs or a tagged pair of author and
// story IDs. Only the send APIs accept this form. Never persist it as a chat ID.
fn send_target(bytes: &[u8]) -> Result<songbird_session::SendTarget, CoreFailure> {
    if let Some(pair) = bytes.strip_prefix(b"story:").filter(|p| p.len() == 32) {
        let (author, id) = pair.split_at(16);
        return Ok(songbird_session::SendTarget::Story {
            author: id16(author, "the author")?,
            id: id16(id, "the story")?,
        });
    }
    id16(bytes, "the chat").map(songbird_session::SendTarget::Chat)
}

fn id16(bytes: &[u8], what: &str) -> Result<[u8; 16], CoreFailure> {
    bytes.try_into().map_err(|_| CoreFailure::InvalidArgument {
        reason: format!("{what} must be 16 bytes"),
    })
}

/// The core of this process.
#[export]
pub struct SongbirdCore {
    core: Mutex<Option<Arc<Core>>>,
    states: Arc<EventSubscription<CoreState>>,
    accounts: Arc<EventSubscription<AccountUpdate>>,
    links: Arc<EventSubscription<LinkState>>,
    calls: Arc<EventSubscription<CallUpdate>>,
    elsewhere: Arc<EventSubscription<ElsewhereUpdate>>,
    events: Arc<EventSubscription<CoreEvent>>,
    /// The call's media, when this core makes calls.
    media: Option<Arc<LiveKitMedia>>,
    call_media: Arc<EventSubscription<CallMediaEvent>>,
    /// The services' state streams.
    views: services::Streams,
    /// Backups and the transfer.
    backups: backup::Streams,
    /// The plan.
    plans: plans::Streams,
    stickers: stickers::Streams,
}

impl std::fmt::Debug for SongbirdCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SongbirdCore")
            .field("state", &self.state())
            .finish_non_exhaustive()
    }
}

impl SongbirdCore {
    fn call_media_handle(&self) -> Result<Arc<LiveKitMedia>, CoreFailure> {
        self.media.clone().ok_or(CoreFailure::NoMedia)
    }

    /// Runs media `work` on the core's runtime (LiveKit's tasks need it).
    async fn on_media<T: Send + 'static>(
        &self,
        work: impl Future<Output = Result<T, songbird_session::MediaError>> + Send + 'static,
    ) -> Result<T, CoreFailure> {
        self.core()?
            .handle()
            .spawn(work)
            .await
            .map_err(|_| CoreFailure::NotReady)?
            .map_err(|e| {
                if e.0 == "no call" {
                    CoreFailure::NoCall
                } else {
                    CoreFailure::Failed { reason: e.0 }
                }
            })
    }

    fn core(&self) -> Result<Arc<Core>, CoreFailure> {
        self.core
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or(CoreFailure::NotReady)
    }

    /// Runs `work` on the core's runtime and answers its result.
    async fn on_core<T, F>(&self, work: impl FnOnce(Arc<Core>) -> F) -> Result<T, CoreFailure>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, CoreError>> + Send + 'static,
    {
        let core = self.core()?;
        let handle = core.handle();
        handle
            .spawn(work(core))
            .await
            .map_err(|_| CoreFailure::NotReady)?
            .map_err(CoreFailure::from)
    }
}

#[export]
impl SongbirdCore {
    /// The proxy address (`host:port`) in a proxy link (`songbird://proxy#host[:port]`, or
    /// the web form on songbird.chat; PROTOCOL §1.1), or `None` when it isn't one. Set it as
    /// `CoreConfig.proxy` to send every connection through that proxy.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "BoltFFI hands strings over owned"
    )]
    pub fn proxy_address(link: String) -> Option<String> {
        songbird_session::proxy_address(&link)
    }

    /// The development backend this core was built for (`scripts/build-core.sh` with
    /// `SONGBIRD_DEV_BACKEND`): the Mac's LAN api and delivery, and the CA pinned to
    /// them, with `data_dir` and `media`. `None` in every build without `dev-tls`, and in one
    /// built without a backend.
    #[must_use]
    pub fn dev_config(data_dir: String, media: bool) -> Option<CoreConfig> {
        let e = dev_endpoint()?;
        Some(CoreConfig {
            data_dir,
            api: e.api,
            api_name: e.api_name,
            ws_addr: e.ws_addr,
            ws_name: e.ws_name,
            billing: e.billing,
            proxy: e.proxy,
            content_relay: e.content_relay,
            push_key: e.push_key.map(|k| k.to_vec()),
            media,
            connect: true,
            dev_ca: e.dev_ca,
        })
    }

    /// Starts the core over the app's `platform` with `config`. It returns at once, in
    /// `Starting`; the vault key is asked for, and the vault and the account opened, on the
    /// core's threads.
    ///
    /// # Errors
    /// [`StartFailure`].
    #[allow(
        clippy::too_many_lines,
        reason = "one start sequence, read top to bottom; its steps share the config"
    )]
    pub fn start(
        platform: Arc<dyn PlatformHost>,
        config: CoreConfig,
    ) -> Result<SongbirdCore, StartFailure> {
        if RUNNING.swap(true, Ordering::SeqCst) {
            return Err(StartFailure::AlreadyRunning);
        }
        // The in-memory log a support request may attach, scrubbed and with consent.
        songbird_session::install_app_log();
        log::info!(
            "core {} starting on {} {}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let livekit = config
            .media
            .then(|| Arc::new(LiveKitMedia::new(AudioInput::Microphone)));
        let media = livekit.clone().map(|m| {
            let m: Arc<dyn songbird_session::CallMedia> = m;
            m
        });
        let started = Core::start(
            Arc::new(Host(platform)),
            Config {
                data_dir: config.data_dir.into(),
                endpoint: Endpoint {
                    api: config.api,
                    api_name: config.api_name,
                    ws_addr: config.ws_addr,
                    ws_name: config.ws_name,
                    billing: config.billing,
                    proxy: config.proxy,
                    content_relay: config.content_relay,
                    push_key: push_key(config.push_key),
                    dev_ca: config.dev_ca,
                },
                media,
                runs: songbird_session::Runs::Phone,
                connect: config.connect,
            },
        );
        let core = match started {
            Ok(core) => core,
            Err(e) => {
                RUNNING.store(false, Ordering::SeqCst);
                return Err(match e {
                    songbird_session::StartError::Runtime(e) => StartFailure::Runtime {
                        reason: e.to_string(),
                    },
                    songbird_session::StartError::Endpoint(e) => StartFailure::Config {
                        reason: e.to_string(),
                    },
                });
            }
        };
        let this = SongbirdCore {
            states: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            accounts: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            links: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            calls: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            elsewhere: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            events: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            call_media: Arc::new(EventSubscription::new(MEDIA_BUFFER)),
            media: livekit,
            views: services::Streams::new(),
            backups: backup::Streams::new(),
            plans: plans::Streams::new(),
            stickers: stickers::Streams::new(),
            core: Mutex::new(None),
        };
        this.views.feed(&core);
        this.backups.feed(&core);
        this.plans.feed(&core);
        this.stickers.feed(&core);
        feed(
            &core,
            core.lifecycle().changes(),
            &this.states,
            CoreState::from,
        );
        feed_opened(&core, core.account().changes(), &this.accounts, |a| {
            AccountUpdate {
                account: a.map(AccountInfo::from),
            }
        });
        feed_opened(&core, core.link().changes(), &this.links, LinkState::from);
        feed(&core, core.call().changes(), &this.calls, |c| CallUpdate {
            call: c.map(CallInfo::from),
        });
        feed(
            &core,
            core.live_elsewhere().changes(),
            &this.elsewhere,
            |c| ElsewhereUpdate {
                call: c.map(CallElsewhere::from),
            },
        );
        if let Some(mut rx) = this.media.as_ref().and_then(|m| m.media_events()) {
            let sink = Arc::clone(&this.call_media);
            core.spawn(async move {
                while let Some(e) = rx.recv().await {
                    let e = CallMediaEvent::from(e);
                    if matches!(e, CallMediaEvent::Frame { .. }) {
                        // A full buffer drops the frame: the next one is newer.
                        let _ = sink.push_event(e);
                    } else if !push(&sink, e).await {
                        return;
                    }
                }
            });
        }
        let mut events = core.events();
        let sink = Arc::clone(&this.events);
        core.spawn(async move {
            loop {
                let item = match events.recv().await {
                    Ok(e) => CoreEvent::from(e),
                    Err(broadcast::error::RecvError::Lagged(_)) => CoreEvent::Lagged,
                    Err(broadcast::error::RecvError::Closed) => return,
                };
                if !push(&sink, item).await {
                    return;
                }
            }
        });
        *this.core.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(core));
        Ok(this)
    }

    /// Where the core is now.
    pub fn state(&self) -> CoreState {
        self.core()
            .map_or(CoreState::Stopped, |core| core.lifecycle().get().into())
    }

    /// Every state from now on, starting with the current one. One reader per stream:
    /// BoltFFI's streams have a single consumer.
    #[ffi_stream(item = CoreState)]
    pub fn states(&self) -> Arc<EventSubscription<CoreState>> {
        Arc::clone(&self.states)
    }

    /// This device's account now, if it has one.
    pub fn account(&self) -> Option<AccountInfo> {
        self.core().ok()?.account().get().map(AccountInfo::from)
    }

    /// The account from now on, starting with the current one.
    #[ffi_stream(item = AccountUpdate)]
    pub fn accounts(&self) -> Arc<EventSubscription<AccountUpdate>> {
        Arc::clone(&self.accounts)
    }

    /// The delivery connection now.
    pub fn link(&self) -> LinkState {
        self.core()
            .map_or(LinkState::Off, |core| core.link().get().into())
    }

    /// The delivery connection from now on, starting with the current state.
    #[ffi_stream(item = LinkState)]
    pub fn links(&self) -> Arc<EventSubscription<LinkState>> {
        Arc::clone(&self.links)
    }

    /// The call now, if any.
    pub fn call(&self) -> Option<CallInfo> {
        self.core().ok()?.call().get().map(CallInfo::from)
    }

    /// The call from now on, starting with the current one.
    #[ffi_stream(item = CallUpdate)]
    pub fn calls(&self) -> Arc<EventSubscription<CallUpdate>> {
        Arc::clone(&self.calls)
    }

    /// What happens from now on.
    #[ffi_stream(item = CoreEvent)]
    pub fn events(&self) -> Arc<EventSubscription<CoreEvent>> {
        Arc::clone(&self.events)
    }

    /// Creates an account on the configured server (with `invite` on an invite-only one) and
    /// publishes this device's keys. The keys stay on this device.
    pub async fn register(&self, invite: Option<String>) -> Result<AccountInfo, CoreFailure> {
        self.on_core(|core| async move { core.register(invite).await })
            .await
            .map(AccountInfo::from)
    }

    /// Calls an account: the call's id (16 bytes).
    pub async fn start_call(&self, peer: Vec<u8>, video: bool) -> Result<Vec<u8>, CoreFailure> {
        let peer = id16(&peer, "the account")?;
        self.on_core(move |core| async move { core.start_call(peer, video).await })
            .await
            .map(|id| id.to_vec())
    }

    /// Starts (or joins) a group's call and rings the group: the call's id (16 bytes).
    pub async fn start_group_call(
        &self,
        group: Vec<u8>,
        video: bool,
    ) -> Result<Vec<u8>, CoreFailure> {
        let group = id16(&group, "the group")?;
        self.on_core(move |core| async move { core.start_group_call(group, video).await })
            .await
            .map(|id| id.to_vec())
    }

    /// Joins a call link's call: into the room, or into its lobby to wait for the admin. The
    /// call's id (16 bytes; a placeholder while waiting, which the room's replaces).
    pub async fn join_call_link(&self, url: String) -> Result<Vec<u8>, CoreFailure> {
        self.on_core(move |core| async move { core.join_call_link(url).await })
            .await
            .map(|id| id.to_vec())
    }

    /// Lets someone waiting in the lobby of this device's link in, or turns them away.
    pub async fn admit(&self, handle: Vec<u8>, let_in: bool) -> Result<(), CoreFailure> {
        let handle = id16(&handle, "the lobby place")?;
        self.on_core(move |core| async move { core.admit(handle, let_in).await })
            .await
    }

    /// Raises or lowers this device's hand in the call.
    pub fn set_hand(&self, raised: bool) -> Result<(), CoreFailure> {
        Ok(self.core()?.set_hand(raised)?)
    }

    /// Answers the call ringing here.
    pub async fn answer_call(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.answer_call().await })
            .await
    }

    /// The call going on on another of this account's devices, now.
    pub fn live_elsewhere(&self) -> Option<CallElsewhere> {
        self.core()
            .ok()?
            .live_elsewhere()
            .get()
            .map(CallElsewhere::from)
    }

    /// The call going on elsewhere from now on, starting with the current one.
    #[ffi_stream(item = ElsewhereUpdate)]
    pub fn elsewhere_calls(&self) -> Arc<EventSubscription<ElsewhereUpdate>> {
        Arc::clone(&self.elsewhere)
    }

    /// Carries on here the call going on on another of this account's devices; that device
    /// leaves by itself once this one is in. The call's id (16 bytes).
    pub async fn switch_here(&self) -> Result<Vec<u8>, CoreFailure> {
        self.on_core(|core| async move { core.switch_here().await })
            .await
            .map(|id| id.to_vec())
    }

    /// "Move to…": asks another of this account's devices (16 bytes) to pick up the call going
    /// on here; it rings there softly.
    pub async fn move_call_to(&self, device: Vec<u8>) -> Result<(), CoreFailure> {
        let device = id16(&device, "the device")?;
        self.on_core(move |core| async move { core.move_call_to(device).await })
            .await
    }

    /// Stops the soft ring of a "Move to…" here; the call stays offered.
    pub fn dismiss_move(&self) -> Result<(), CoreFailure> {
        Ok(self.core()?.dismiss_move()?)
    }

    /// What this device calls itself, as this account's other devices show it ("Moved to …",
    /// "Answered on …"): the phone's name, said at every start.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "BoltFFI hands strings over owned"
    )]
    pub fn set_device_name(&self, name: String) -> Result<(), CoreFailure> {
        self.core()?.set_device_name(&name);
        Ok(())
    }

    /// Declines the call ringing here.
    pub fn decline_call(&self) -> Result<(), CoreFailure> {
        Ok(self.core()?.decline_call()?)
    }

    /// Hangs up the call going on.
    pub fn hang_up(&self) -> Result<(), CoreFailure> {
        Ok(self.core()?.hang_up()?)
    }

    /// Mutes or unmutes this device's microphone in the call.
    pub fn set_muted(&self, muted: bool) -> Result<(), CoreFailure> {
        Ok(self.core()?.set_muted(muted)?)
    }

    /// Others' video and who speaks, from now on.
    #[ffi_stream(item = CallMediaEvent)]
    pub fn call_media(&self) -> Arc<EventSubscription<CallMediaEvent>> {
        Arc::clone(&self.call_media)
    }

    /// Turns this device's camera on or off in the call; the app sends its frames
    /// ([`Self::send_camera_frame`]).
    pub async fn set_camera(&self, on: bool) -> Result<(), CoreFailure> {
        let media = self.call_media_handle()?;
        self.on_media(async move { media.set_camera(on).await })
            .await
    }

    /// Sends one NV12 camera frame into the call: `luma` rows of `luma_stride` bytes, then the
    /// interleaved `CbCr` rows of `chroma_stride` bytes, to be turned `rotation` degrees
    /// clockwise for display. `false` when the camera is off or the frame was dropped.
    #[allow(clippy::too_many_arguments, reason = "one frame's planes and geometry")]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "BoltFFI hands bytes over owned"
    )]
    pub fn send_camera_frame(
        &self,
        width: u32,
        height: u32,
        luma: Vec<u8>,
        luma_stride: u32,
        chroma: Vec<u8>,
        chroma_stride: u32,
        rotation: u16,
        timestamp_us: i64,
    ) -> bool {
        self.media.as_ref().is_some_and(|m| {
            m.send_camera(
                (width, height),
                (&luma, luma_stride),
                (&chroma, chroma_stride),
                rotation,
                timestamp_us,
            )
        })
    }

    /// Starts sharing this device's screen: the system's capture connects to `socket` (a path
    /// in the app group's container) once the person starts it. Returns once it listens;
    /// [`CallMediaEvent::Sharing`] says when the screen is shared, and when no longer.
    pub async fn share_screen(&self, socket: String) -> Result<(), CoreFailure> {
        // The core deletes what is at `socket` before it listens, so it takes only the one
        // name both apps use, at an absolute path: never a file of the app's own.
        let path = std::path::Path::new(&socket);
        if !path.is_absolute() || path.file_name() != Some(std::ffi::OsStr::new("screen.sock")) {
            return Err(CoreFailure::InvalidArgument {
                reason: "not the screen share's socket".into(),
            });
        }
        let media = self.call_media_handle()?;
        #[cfg(unix)]
        {
            self.on_media(async move { media.share_screen(socket.into()).await })
                .await
        }
        #[cfg(not(unix))]
        {
            let _ = (media, socket);
            Err(CoreFailure::NoMedia)
        }
    }

    /// Stops sharing the screen (or waiting for the system's capture).
    pub fn stop_sharing(&self) {
        if let Some(m) = &self.media {
            m.stop_sharing();
        }
    }

    /// Makes the delivery connection again (the network came back, or the user asked).
    pub fn reconnect(&self) -> Result<(), CoreFailure> {
        Ok(self.core()?.reconnect()?)
    }

    /// A push came while the core runs: reads what waits, in chats and in private groups. A call
    /// going on isn't disturbed.
    pub fn woken(&self) -> Result<(), CoreFailure> {
        Ok(self.core()?.woken()?)
    }

    /// The system gives the app a moment in the background, and nothing woke it: reads the
    /// private groups, and leaves this phone's address again where that was lost. It connects
    /// only for the keys of a change that it lacks. What deserves a notice comes as an event.
    /// Answers whether the groups were read, or there was nothing to do.
    pub async fn look(&self, budget_ms: u32) -> bool {
        let budget = Duration::from_millis(u64::from(budget_ms));
        let never = tokio::sync::watch::Sender::new(false);
        self.on_core(|core| async move { Ok(core.look(budget, never.subscribe()).await.is_ok()) })
            .await
            .unwrap_or(false)
    }

    /// How long until the app should ask the system for its next look, at random.
    #[must_use]
    pub fn next_look_ms() -> u64 {
        u64::try_from(songbird_session::next_look().as_millis()).unwrap_or(u64::MAX)
    }

    /// Closes the delivery connection until `reconnect` (the app was put away): the server
    /// then wakes this device with a push rather than writing to a frozen connection.
    pub fn go_offline(&self) -> Result<(), CoreFailure> {
        Ok(self.core()?.go_offline()?)
    }

    /// Stops the core. A new one can be started afterwards.
    pub fn stop(&self) {
        let core = self
            .core
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(core) = core {
            // Stopped whatever other handles remain (commands still running find it stopped):
            // the store is closed and its lock let go before this returns, so the app
            // can be suspended, or the notification extension take its turn.
            core.stop();
            // The streams' feeders ended with the runtime; the last state is said here.
            let _ = self.states.push_event(CoreState::Stopped);
            RUNNING.store(false, Ordering::SeqCst);
        }
    }
}

impl Drop for SongbirdCore {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The endpoint baked in when built (`SONGBIRD_DEV_ENDPOINT`, the JSON
/// `scripts/dev-app-backend.sh --lan` writes), with its CA.
#[cfg(feature = "dev-tls")]
fn dev_endpoint() -> Option<Endpoint> {
    let e = Endpoint::from_json(option_env!("SONGBIRD_DEV_ENDPOINT")?.as_bytes())?;
    e.dev_ca.is_some().then_some(e)
}

/// No development backend outside a `dev-tls` build.
#[cfg(not(feature = "dev-tls"))]
fn dev_endpoint() -> Option<Endpoint> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_links_give_their_address() {
        let addr = |l: &str| SongbirdCore::proxy_address(l.into());
        assert_eq!(
            addr("songbird://proxy#proxy.example"),
            Some("proxy.example:443".into())
        );
        assert_eq!(
            addr(" https://songbird.chat/proxy#p.example:8443 "),
            Some("p.example:8443".into())
        );
        // Another site's web form, a bare host, and junk are not proxy links.
        assert_eq!(addr("https://evil.example/proxy#p.example"), None);
        assert_eq!(addr("p.example"), None);
        assert_eq!(addr("songbird://proxy#"), None);
    }

    #[test]
    fn a_story_change_is_announced_as_one() {
        let event = CoreEvent::from(songbird_session::CoreEvent::Received(
            Received::StoriesChanged,
        ));
        assert!(matches!(event, CoreEvent::StoriesChanged));
    }

    struct Answer(KeyAnswer);

    impl PlatformHost for Answer {
        fn vault_key(&self) -> KeyAnswer {
            self.0.clone()
        }
    }

    fn answer(key: Vec<u8>, reason: &str) -> Arc<dyn PlatformHost> {
        Arc::new(Answer(KeyAnswer {
            key,
            reason: reason.to_owned(),
        }))
    }

    fn config(dir: &std::path::Path) -> CoreConfig {
        CoreConfig {
            data_dir: dir.to_string_lossy().into_owned(),
            api: "https://api.songbird.chat".into(),
            api_name: "api.songbird.chat".into(),
            ws_addr: "ws.songbird.chat:443".into(),
            ws_name: "ws.songbird.chat".into(),
            billing: "https://billing.songbird.chat".into(),
            proxy: None,
            content_relay: None,
            push_key: None,
            media: false,
            connect: true,
            dev_ca: None,
        }
    }

    #[test]
    fn the_platforms_answer_becomes_the_cores() {
        let host = Host(answer(vec![9; 32], ""));
        assert_eq!(host.vault_key().map(|k| *k), Ok([9; 32]));
        let host = Host(answer(Vec::new(), "before first unlock"));
        assert_eq!(
            host.vault_key().map(|k| *k),
            Err(PlatformError::Unavailable("before first unlock".into()))
        );
        let host = Host(answer(vec![1; 16], ""));
        assert_eq!(
            host.vault_key().map(|k| *k),
            Err(PlatformError::Refused(
                "a vault key of 16 bytes, not 32".into()
            ))
        );
    }

    #[test]
    fn states_and_failures_cross_with_their_reason() {
        assert_eq!(CoreState::from(Lifecycle::Ready), CoreState::Ready);
        assert_eq!(
            CoreState::from(Lifecycle::Failed(songbird_session::Failure::Platform(
                PlatformError::Refused("no".into())
            ))),
            CoreState::Failed {
                reason: "the platform refused: no".into()
            }
        );
        assert_eq!(
            CoreFailure::from(CoreError::Call(CallError::Busy)),
            CoreFailure::Busy
        );
        assert_eq!(
            id16(&[1; 3], "the chat"),
            Err(CoreFailure::InvalidArgument {
                reason: "the chat must be 16 bytes".into()
            })
        );
    }

    /// One test drives the process-wide core, so no other test races it for `RUNNING`.
    #[test]
    fn one_core_per_process_and_its_states_reach_the_streams() {
        let dir = tempfile::tempdir().unwrap();
        let core = SongbirdCore::start(answer(vec![3; 32], ""), config(dir.path())).unwrap();
        assert_eq!(
            SongbirdCore::start(answer(vec![3; 32], ""), config(dir.path())).err(),
            Some(StartFailure::AlreadyRunning)
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while core.state() != CoreState::Ready {
            assert!(std::time::Instant::now() < deadline, "never ready");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(core.account(), None);
        assert_eq!(core.link(), LinkState::Off);
        assert_eq!(core.call(), None);
        // The stream carries the latest state (a watch underneath), so a busy machine may skip
        // `Starting`; `Ready` reaches it, and `Stopped` is the last thing said.
        let mut seen = Vec::new();
        while !seen.contains(&CoreState::Ready) {
            assert!(
                std::time::Instant::now() < deadline,
                "the stream never said ready: {seen:?}"
            );
            match core.states.pop_event() {
                Some(state) => seen.push(state),
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        // The account feeder is a separate task gated on Ready. Stopping
        // the runtime before it runs can cancel the first account update.
        let account = loop {
            if let Some(update) = core.accounts.pop_event() {
                break update;
            }
            assert!(std::time::Instant::now() < deadline, "no account update");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(account, AccountUpdate { account: None });
        core.stop();
        assert_eq!(core.state(), CoreState::Stopped);
        while let Some(state) = core.states.pop_event() {
            seen.push(state);
        }
        assert_eq!(seen.last(), Some(&CoreState::Stopped));
        // Stopped, the process can start a core again.
        let again = SongbirdCore::start(answer(vec![3; 32], ""), config(dir.path())).unwrap();
        again.stop();
    }
}
