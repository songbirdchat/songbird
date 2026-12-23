//! The call controller: who rings whom, with which keys, and the call's state.
//!
//! app-core decides the protocol (tickets, encrypted signalling, the key schedule); this
//! keeps one call at a time and its policy:
//! - an offer rings only from a chat this account accepted (never a stranger's, PROTOCOL §8.5),
//!   or from one of its groups; never from itself, never after its ring ran out;
//! - a second call while one goes on is answered busy;
//! - an unanswered ring ends by itself ([`RING_MS`] calling out, the offer's own time coming in);
//! - in the room, every participant says who they are with a hello signed by their device
//!   identity key, checked against their account's signed device list. In a 1:1 call a hello
//!   from anyone but the person called is ignored;
//! - a private group call ends when the group changes epoch;
//! - a call link's call (PROTOCOL §8.7) has no hello and no shared secret: everyone
//!   draws their own random sender key and sends it, in a Signal session, to each participant's
//!   device that their sealed card names, new on every join and leave. The link's lobby holds
//!   newcomers until its admin lets them in. Its data channel is not LiveKit-encrypted:
//!   everything sent there is sealed by app-core (cards, the link's name and raised hands under
//!   the link key, sender keys in Signal sessions).
//!
//! Media sits behind [`CallMedia`]: the app's LiveKit (`apps/calls-media`, through
//! `songbird-ffi`), or nothing in a process without a screen (the notification extension), where
//! calls ring but can't be joined.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use songbird_app_core::call_links::{
    CARD_TOPIC, Card, HAND_TOPIC, KEY_TOPIC, LINK_NAME_TOPIC, LinkJoin, open_link_card,
    open_link_data, seal_link_data,
};
use songbird_app_core::calls::{CallNote, HELLO_TOPIC, NoteCall, RING_MS, Signal, Ticket};
use songbird_app_core::messenger::Received;
use songbird_content::call::EpochSecret;
use tokio::runtime::Handle;
use tokio::sync::mpsc::UnboundedReceiver;
use zeroize::Zeroizing;

use crate::actor::{Actor, Stopped};
use crate::observable::Observable;
use crate::wire::now_ms;

/// Every participant's sender key by participant identity: (LiveKit key index, key). The same
/// shape as `songbird_calls_media::KeySource`.
pub type KeySource = Arc<dyn Fn(&str) -> Option<(u32, Zeroizing<[u8; 32]>)> + Send + Sync>;

/// Why the media layer failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("call media: {0}")]
pub struct MediaError(pub String);

/// What happens in a call's room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoomEvent {
    /// A participant entered.
    Joined(String),
    /// A participant left.
    Left(String),
    /// A participant's media decrypts (or stopped decrypting).
    Decryption {
        /// Who.
        identity: String,
        /// Decrypting.
        ok: bool,
    },
    /// A participant muted or unmuted their microphone.
    Muted {
        /// Who.
        identity: String,
        /// Muted.
        muted: bool,
    },
    /// A message on the room's encrypted data channel.
    Data {
        /// From.
        identity: String,
        /// Its topic.
        topic: String,
        /// Its bytes.
        payload: Vec<u8>,
    },
    /// The connection to the room is being made again.
    Reconnecting,
    /// It is back.
    Reconnected,
    /// The room is gone: left, or (`removed`) this device was removed.
    Ended {
        /// Removed by the server.
        removed: bool,
    },
}

/// A joined room.
pub trait Room: Send + Sync {
    /// This device's participant identity.
    fn identity(&self) -> String;
    /// Sends on the room's encrypted data channel, to one participant or everyone.
    fn send_data(
        &self,
        topic: &str,
        payload: Vec<u8>,
        to: Option<String>,
    ) -> BoxFuture<'static, Result<(), MediaError>>;
    /// Mutes or unmutes what this device sends.
    fn set_muted(&self, muted: bool);
    /// Installs every participant's key from `keys` (a new epoch): this device's key index.
    ///
    /// # Errors
    /// [`MediaError`].
    fn install_keys(&self, keys: &KeySource) -> Result<u32, MediaError>;
    /// Starts sending with the key at `index` (after the others had time to install it).
    fn send_with(&self, index: u32);
    /// Installs one participant's key at `index` (a link call's, as it arrived).
    ///
    /// # Errors
    /// [`MediaError`].
    fn set_key(&self, identity: &str, index: u32, key: &[u8; 32]) -> Result<(), MediaError>;
    /// "Use less data for calls": what's sent from now on is smaller, and others' video comes at
    /// its lowest layer.
    fn set_low_data(&self, on: bool);
    /// Leaves the room; answers the bytes the call sent and received over its transports
    /// (network usage), `(0, 0)` when they can't be read.
    fn close(&self) -> BoxFuture<'static, (u64, u64)>;
}

/// Local media policy for this admission.
#[derive(Debug, Clone, Copy)]
pub struct MediaOptions {
    /// Encrypt the data channel alongside media.
    pub encrypt_data: bool,
    /// Use smaller tracks from the start.
    pub low_data: bool,
    /// The verified role allows receiving only. Never publish a track.
    pub listen_only: bool,
}

/// The media layer: joins rooms.
pub trait CallMedia: Send + Sync + 'static {
    /// Joins `url`'s room with `token` as `identity`, every participant's media encrypted with
    /// the keys from `keys`, sending this device's audio. `encrypt_data`: the data channel is
    /// encrypted with the media too (a call link's is not: what it carries is sealed already).
    /// `low_data`: "Use less data for calls" (see [`Room::set_low_data`]), from the start.
    #[allow(clippy::type_complexity, reason = "a future of a room and its events")]
    #[allow(
        clippy::too_many_arguments,
        reason = "the room, its keys and how to send"
    )]
    fn join(
        &self,
        url: String,
        token: String,
        identity: String,
        keys: KeySource,
        options: MediaOptions,
    ) -> BoxFuture<'static, Result<(Arc<dyn Room>, UnboundedReceiver<RoomEvent>), MediaError>>;
}

/// Where a call is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallPhase {
    /// Calling out: setting the call up and reaching the other side.
    Calling,
    /// Calling out: the offer is sent, and the other side's devices ring.
    Ringing,
    /// Ringing here.
    Incoming,
    /// Waiting in a call link's lobby for its admin.
    Lobby,
    /// Answered; joining the room.
    Connecting,
    /// In the room with someone.
    Connected,
    /// Over.
    Ended(EndReason),
}

/// Why a call ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    /// Someone hung up.
    Hangup,
    /// This device declined (or another of this account's devices did).
    Declined,
    /// They declined.
    TheyDeclined,
    /// They were in another call.
    Busy,
    /// It rang here and stopped before anyone answered.
    Missed,
    /// Nobody answered in time.
    NoAnswer,
    /// Another of this account's devices answered.
    AnsweredElsewhere,
    /// This device was removed from the room.
    Removed,
    /// The call couldn't go on (no media, the room failed, the keys never came).
    Failed,
    /// A call link's admin didn't let this device in from the lobby (or the link went).
    NotAdmitted,
    /// Another of this account's devices took the call over: this one left by itself,
    /// and the call goes on there ([`CallState::elsewhere`] names it).
    Moved,
}

/// A participant of the call going on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Participant {
    /// Their participant identity in the room.
    pub identity: String,
    /// The account behind it, once their hello checked out (in a call link's call: once their
    /// key came from the device their card names, over a Signal session).
    pub account: Option<[u8; 16]>,
    /// The name their card gives, in a call link's call: anyone holding the link can write any
    /// name, so it is shown as unverified unless `account` is a contact.
    pub name: Option<String>,
    /// Their media decrypts.
    pub decrypting: bool,
    /// Their microphone is muted.
    pub muted: bool,
    /// Their hand is raised.
    pub hand: bool,
}

/// What a call link's call adds to its state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkCall {
    /// This device made the link: it may let people in from the lobby.
    pub admin: bool,
    /// The link has a lobby.
    pub lobby: bool,
    /// The link's name, as its admin sent it (empty until then).
    pub title: String,
    /// Who waits in the lobby (shown to the admin).
    pub waiting: Vec<LobbyGuest>,
}

/// Someone waiting in a call link's lobby, as their card says (unverified).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LobbyGuest {
    /// Their place in the lobby ([`Calls::admit`] takes it).
    pub handle: [u8; 16],
    /// The account their card names.
    pub account: [u8; 16],
    /// The name their card gives (may be empty).
    pub name: String,
}

/// The call this core has, as the app shows it.
#[allow(
    clippy::struct_excessive_bools,
    reason = "video, muted, reconnecting and a raised hand are independent flags"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallState {
    /// The call.
    pub id: [u8; 16],
    /// The other person of a 1:1 call.
    pub peer: Option<[u8; 16]>,
    /// The group of a group call.
    pub group: Option<[u8; 16]>,
    /// Video was offered.
    pub video: bool,
    /// Where it is.
    pub phase: CallPhase,
    /// The verification code both sides see (four symbols of 6 bits), once keys are known.
    pub code: Option<[u8; 4]>,
    /// This device's microphone is muted.
    pub muted: bool,
    /// The room's connection is being made again.
    pub reconnecting: bool,
    /// This device's hand is raised.
    pub hand: bool,
    /// Who is in the room besides this device.
    pub participants: Vec<Participant>,
    /// A call link's call: its link.
    pub link: Option<LinkCall>,
    /// "Use less data for calls" is on: what's sent is smaller and others' video comes at its
    /// lowest layer (the call screen says so).
    pub low_data: bool,
    /// This account placed (or joined) the call; else it rang here.
    pub outgoing: bool,
    /// When the call connected (ms since the epoch); on a device that took it over, when it
    /// connected on the first.
    pub since_ms: Option<u64>,
    /// The device of this account the call went to: the one that answered
    /// ([`EndReason::AnsweredElsewhere`]) or took it over ([`EndReason::Moved`]), as this
    /// device names it; empty when it gave no name.
    pub elsewhere: Option<String>,
    /// "Move to…": the device asked to pick the call up, while it may.
    pub moving_to: Option<String>,
    /// The device this one took the call over from.
    pub carried_from: Option<String>,
}

/// A call going on on another of this account's devices, which this device may carry
/// on: "On a call with Mara on your iPhone · Switch here". Known only from that device's sealed
/// note; kept in memory for the call's life.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveElsewhere {
    /// The call.
    pub call: [u8; 16],
    /// The device it goes on on.
    pub device: [u8; 16],
    /// That device, as this one names it (its own label here, else the name it gave itself);
    /// empty when neither says.
    pub device_name: String,
    /// The other person of a 1:1 call.
    pub peer: Option<[u8; 16]>,
    /// The group of a group call.
    pub group: Option<[u8; 16]>,
    /// The link's name, in a call link's call.
    pub link_name: Option<String>,
    /// Video.
    pub video: bool,
    /// When it connected (that device's clock).
    pub since_ms: u64,
    /// That device asked this one to pick it up ("Move to…"): ring softly, "Continue the call
    /// from {device}".
    pub asked: bool,
}

/// The data-channel topic on which a device carrying a call on tells the device it takes the
/// call over from: the payload is its own name (in a call link's call, sealed under the
/// link key). Only a participant whose hello (or key) proves it is this account's device counts.
pub(crate) const TAKEOVER_TOPIC: &str = "songbird.v1/call-takeover";
/// How often the device in a call tells the others again that it goes on.
const NOTE_EVERY: Duration = Duration::from_secs(120);
/// How soon a note that didn't go is sent again: a device linked moments ago can make the first
/// sends meet a device list the server has newer than this one's, and the next regular note is
/// two minutes off.
const NOTE_RETRY: Duration = Duration::from_secs(3);
/// How long another device trusts a note without hearing it again (a device that died mid-call
/// sends no end).
const NOTE_LASTS: Duration = Duration::from_secs(300);
/// How long "Move to…" rings the device asked.
const ASK_LASTS: Duration = Duration::from_secs(30);
/// How long a newcomer stays out of sight waiting for its hello: long enough for a
/// device carrying the call on to be recognised and swapped in place, short enough that no one
/// unverified is ever in a call unseen. Then it shows as it is, unverified.
const HELLO_WAIT: Duration = Duration::from_secs(3);

/// A note heard from another of this account's devices.
struct Heard {
    note: CallNote,
    name: String,
    at: tokio::time::Instant,
    asked_until: Option<tokio::time::Instant>,
}

/// A note's place: the call, and the device it goes on on.
type NoteKey = ([u8; 16], [u8; 16]);

/// What a device carrying a call on remembers of the device it takes it over from.
#[derive(Debug, Clone)]
struct Switch {
    from: [u8; 16],
    since_ms: u64,
}

/// Why a call command failed.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CallError {
    /// Another call goes on.
    #[error("another call is going on")]
    Busy,
    /// No call to act on (or not in the state the command needs).
    #[error("there's no such call")]
    NoCall,
    /// This process has no media (it runs without a screen).
    #[error("calls can't be joined in this process")]
    NoMedia,
    /// The chat can't be called.
    #[error("this chat can't be called")]
    NotCallable,
    /// The call link doesn't work any more (revoked or expired).
    #[error("this link doesn't work any more")]
    LinkGone,
    /// The call link's lobby is full.
    #[error("the lobby is full")]
    LobbyFull,
    /// app-core refused or the network failed.
    #[error("{0}")]
    Core(#[from] songbird_app_core::Error),
    /// The core is stopping.
    #[error("{0}")]
    Stopped(#[from] Stopped),
}

/// The key schedule of the call going on.
enum Keys {
    OneToOne {
        call: [u8; 16],
        secret: Zeroizing<[u8; 32]>,
    },
    Group {
        secret: Zeroizing<[u8; 32]>,
        epoch: u64,
    },
    /// A call link's: each participant's own random key, as it arrived (this device's too).
    Link {
        keys: HashMap<String, (u32, Zeroizing<[u8; 32]>)>,
    },
}

impl Keys {
    fn epoch(&self) -> Option<EpochSecret> {
        match self {
            Self::OneToOne { call, secret } => EpochSecret::one_to_one(call, secret).ok(),
            Self::Group { secret, epoch } => Some(EpochSecret::group(**secret, *epoch)),
            Self::Link { .. } => None,
        }
    }

    fn code(&self) -> Option<[u8; 4]> {
        self.epoch().map(|e| e.verification_code())
    }

    fn key_of(&self, identity: &str) -> Option<(u32, Zeroizing<[u8; 32]>)> {
        if let Self::Link { keys } = self {
            return keys.get(identity).map(|(i, k)| (*i, k.clone()));
        }
        let e = self.epoch()?;
        Some((e.key_index(), e.sender_key(identity.as_bytes()).ok()?))
    }

    /// A call link's key map: `identity`'s key, now at `index`.
    fn set_link_key(&mut self, identity: &str, index: u32, key: &Zeroizing<[u8; 32]>) {
        if let Self::Link { keys } = self {
            keys.insert(identity.to_owned(), (index, key.clone()));
        }
    }
}

/// A key that came before its sender's card: (account, device, index, key).
type EarlyKey = ([u8; 16], [u8; 16], u32, Zeroizing<[u8; 32]>);

/// What a call link's call keeps.
struct LinkState {
    root: Zeroizing<[u8; 32]>,
    /// This device made the link.
    admin: bool,
    /// The link has a lobby.
    lobby: bool,
    /// The name this device's card gives.
    name: String,
    /// The link's name (its admin's own link), sent to each person who joins.
    title: Option<String>,
    /// This device's sender key and its index.
    own: (u32, Zeroizing<[u8; 32]>),
    /// Participants' opened cards, by participant identity (each sent by that identity).
    cards: HashMap<String, Card>,
    /// Keys that came before their sender's card.
    pending: HashMap<String, EarlyKey>,
    /// Identities whose key came from the device their card names.
    keyed: HashSet<String>,
}

fn key_source(keys: &Arc<Mutex<Keys>>) -> KeySource {
    let keys = Arc::clone(keys);
    Arc::new(move |identity: &str| keys.lock().ok()?.key_of(identity))
}

/// The call going on (or ringing) here.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts about one call, each set at its own moment"
)]
struct Live {
    call: [u8; 16],
    peer: Option<[u8; 16]>,
    group: Option<[u8; 16]>,
    /// An offer's secret, until answered (1:1).
    offered: Option<Zeroizing<Vec<u8>>>,
    keys: Option<Arc<Mutex<Keys>>>,
    room: Option<Arc<dyn Room>>,
    muted: bool,
    listen_only: bool,
    /// Participant identities whose hello checked out.
    known: HashMap<String, [u8; 16]>,
    /// Participants this device sent its hello to, each once.
    greeted: HashSet<String>,
    /// The account whose ring this group call is, while it rings here.
    ringer: Option<[u8; 16]>,
    /// This device rang the group.
    rang: bool,
    /// Someone else joined the room while this device was in it.
    others: bool,
    /// A call link's call.
    link: Option<LinkState>,
    /// This device told its other devices the call goes on here.
    announced: bool,
    /// Carrying on a call from another of this account's devices: which one.
    switch: Option<Switch>,
    /// Told that device it took over.
    took_over: bool,
    /// Participants not shown: this account's other device (leaving, or arriving to take the
    /// call over), and a second device of someone already shown (swapped in place when the
    /// first leaves, so no one appears twice or comes and goes).
    hidden: HashMap<String, Participant>,
    /// A takeover that came before its sender's hello checked out, by identity.
    early_takeover: HashMap<String, Vec<u8>>,
}

// Two callers can start the same room. The peer's offer may arrive
// after we already left it. Retire that ring under the same lock as
// releasing the call slot, so a delayed offer cannot take it back.
#[derive(Default)]
struct CallSlot {
    active: Option<Live>,
    ended: std::collections::VecDeque<EndedRoom>,
}

struct EndedRoom {
    group: [u8; 16],
    call: [u8; 16],
    until: std::time::Instant,
}

impl CallSlot {
    fn claim(&mut self, live: Live, now: std::time::Instant) -> Result<(), CallError> {
        if self.active.is_some() {
            return Err(CallError::Busy);
        }
        self.ended.retain(|room| room.until > now);
        if live.ringer.is_some()
            && self
                .ended
                .iter()
                .any(|room| Some(room.group) == live.group && room.call == live.call)
        {
            return Err(CallError::NoCall);
        }
        self.active = Some(live);
        Ok(())
    }

    fn finish(&mut self, call: &[u8; 16], now: std::time::Instant) -> Option<Live> {
        let live = self.active.take_if(|l| l.call == *call)?;
        if let Some(group) = live.group {
            if self.ended.len() >= 64 {
                self.ended.pop_front();
            }
            self.ended.push_back(EndedRoom {
                group,
                call: *call,
                until: now + Duration::from_millis(RING_MS),
            });
        }
        Some(live)
    }
}

struct Inner {
    actor: Actor,
    media: Option<Arc<dyn CallMedia>>,
    handle: Handle,
    me: [u8; 16],
    state: Arc<Observable<Option<CallState>>>,
    live: Mutex<CallSlot>,
    /// Where each call's bytes are counted as it ends (network usage).
    traffic: Arc<crate::usage::Traffic>,
    /// "Use less data for calls", as the settings say now.
    low_data: std::sync::atomic::AtomicBool,
    /// This device.
    device: [u8; 16],
    /// What this device calls itself (the app says).
    device_name: Arc<Mutex<String>>,
    /// The call going on on another of this account's devices, shown.
    elsewhere: Arc<Observable<Option<LiveElsewhere>>>,
    /// Every note heard, by call and device.
    heard: Mutex<HashMap<NoteKey, Heard>>,
    /// The name each of this account's devices last gave itself in a note (memory only).
    names: Mutex<HashMap<[u8; 16], String>>,
}

/// A [`Calls`] handle that doesn't keep it alive.
pub(crate) struct WeakCalls(std::sync::Weak<Inner>);

impl WeakCalls {
    /// The controller, while it's alive.
    pub(crate) fn upgrade(&self) -> Option<Calls> {
        self.0.upgrade().map(|inner| Calls { inner })
    }
}

/// The call controller. Cheap to clone.
#[derive(Clone)]
pub struct Calls {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Calls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Calls")
            .field("media", &self.inner.media.is_some())
            .finish_non_exhaustive()
    }
}

/// How long a group's new key waits before this device sends with it: time for the others to
/// install it.
const EPOCH_SWITCH: Duration = Duration::from_secs(1);
/// How often a lobby is asked again (a waiting device's place, an admin's list).
const LOBBY_POLL: Duration = Duration::from_secs(3);
/// How many key indexes LiveKit's key ring holds (`songbird_calls_media::KEY_RING`): a call
/// link's sender keys go round them.
const KEY_RING: u32 = 16;
/// The longest card or link name shown.
const MAX_LINK_NAME: usize = 64;

impl Calls {
    /// The controller for account `me`, over `actor`, joining rooms through `media` (`None`
    /// without a screen), with its timers on `handle`, showing the call in `state`, counting
    /// each call's bytes into `traffic` as it ends.
    #[must_use]
    #[allow(
        clippy::too_many_arguments,
        reason = "the controller's account, device and the views it writes"
    )]
    pub fn new(
        actor: Actor,
        media: Option<Arc<dyn CallMedia>>,
        handle: Handle,
        (me, device): ([u8; 16], [u8; 16]),
        state: Arc<Observable<Option<CallState>>>,
        traffic: Arc<crate::usage::Traffic>,
        device_name: Arc<Mutex<String>>,
        elsewhere: Arc<Observable<Option<LiveElsewhere>>>,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                actor,
                media,
                handle,
                me,
                state,
                live: Mutex::new(CallSlot::default()),
                traffic,
                low_data: std::sync::atomic::AtomicBool::new(false),
                device,
                device_name,
                elsewhere,
                heard: Mutex::new(HashMap::new()),
                names: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// The call going on on another of this account's devices, now and from now on.
    #[must_use]
    pub fn elsewhere(&self) -> &Observable<Option<LiveElsewhere>> {
        &self.inner.elsewhere
    }

    fn own_name(&self) -> String {
        self.inner
            .device_name
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The call, now and from now on (`None` before the first; an ended call stays until the
    /// next one).
    #[must_use]
    pub fn state(&self) -> &Observable<Option<CallState>> {
        &self.inner.state
    }

    fn low_data(&self) -> bool {
        self.inner
            .low_data
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Follows "Use less data for calls" (the settings, as they change here or by sync): the
    /// call going on changes at once, and the next ones start that way.
    pub(crate) fn set_low_data(&self, on: bool) {
        self.inner
            .low_data
            .store(on, std::sync::atomic::Ordering::Relaxed);
        if let Some(Some(room)) = self.with_live(|l| l.room.clone()) {
            room.set_low_data(on);
        }
        self.inner.state.update(|s| match s {
            Some(s) if s.low_data != on && !matches!(s.phase, CallPhase::Ended(_)) => {
                s.low_data = on;
                true
            }
            _ => false,
        });
    }

    /// A handle that doesn't keep the controller (and its session) alive.
    pub(crate) fn downgrade(&self) -> WeakCalls {
        WeakCalls(Arc::downgrade(&self.inner))
    }

    fn with_live<T>(&self, f: impl FnOnce(&mut Live) -> T) -> Option<T> {
        self.inner
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .active
            .as_mut()
            .map(f)
    }

    fn is_live(&self, call: &[u8; 16]) -> bool {
        self.with_live(|l| l.call == *call).unwrap_or(false)
    }

    fn update(&self, call: &[u8; 16], f: impl FnOnce(&mut CallState)) {
        self.inner.state.update(|s| match s {
            Some(s) if s.id == *call && !matches!(s.phase, CallPhase::Ended(_)) => {
                f(s);
                true
            }
            _ => false,
        });
    }

    /// Changes a participant, shown or hidden.
    fn participant(&self, call: &[u8; 16], identity: &str, f: impl FnOnce(&mut Participant)) {
        let mut f = Some(f);
        self.update(call, |s| {
            if let Some(p) = s.participants.iter_mut().find(|p| p.identity == identity)
                && let Some(f) = f.take()
            {
                f(p);
            }
        });
        if let Some(f) = f {
            self.with_live(|l| {
                if l.call == *call
                    && let Some(p) = l.hidden.get_mut(identity)
                {
                    f(p);
                }
            });
        }
    }

    /// Takes the one call slot for `live`, or says another call goes on.
    fn claim(&self, live: Live, state: CallState) -> Result<(), CallError> {
        let mut slot = self
            .inner
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        slot.claim(live, std::time::Instant::now())?;
        drop(slot);
        self.inner.state.set(Some(state));
        self.refresh_elsewhere();
        Ok(())
    }

    fn new_live(call: [u8; 16], peer: Option<[u8; 16]>, group: Option<[u8; 16]>) -> Live {
        Live {
            call,
            peer,
            group,
            offered: None,
            keys: None,
            room: None,
            muted: false,
            listen_only: false,
            known: HashMap::new(),
            greeted: HashSet::new(),
            ringer: None,
            rang: false,
            others: false,
            link: None,
            announced: false,
            switch: None,
            took_over: false,
            hidden: HashMap::new(),
            early_takeover: HashMap::new(),
        }
    }

    // ------------------------------------------------------------------ calling out

    /// Calls `peer` (1:1): their devices ring until they answer, decline or [`RING_MS`] pass.
    /// Answers the call's id.
    ///
    /// # Errors
    /// [`CallError`].
    pub async fn start(&self, peer: [u8; 16], video: bool) -> Result<[u8; 16], CallError> {
        self.start_any(Some(peer), None, video).await
    }

    /// Starts (or joins) a group's call and rings the group.
    ///
    /// # Errors
    /// [`CallError`].
    pub async fn start_group(&self, group: [u8; 16], video: bool) -> Result<[u8; 16], CallError> {
        // The chat list retains history after removal. Publishing Connecting
        // for it starts native call services even though no ticket is possible.
        // This is a local preflight only. The ticket path still syncs the
        // latest membership and checks the current grant and call policy.
        if !self.inner.actor.with(move |m| m.in_group(&group)).await?? {
            return Err(CallError::NotCallable);
        }
        self.start_any(None, Some(group), video).await
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one call's set-up, in the order it happens"
    )]
    async fn start_any(
        &self,
        peer: Option<[u8; 16]>,
        group: Option<[u8; 16]>,
        video: bool,
    ) -> Result<[u8; 16], CallError> {
        if self.inner.media.is_none() {
            return Err(CallError::NoMedia);
        }
        if peer == Some(self.inner.me) {
            return Err(CallError::NotCallable);
        }
        // The slot is held from the start, under a placeholder id the ticket replaces: a call
        // ringing in meanwhile is answered busy rather than raced.
        let pending: [u8; 16] = crate::wire::random();
        let mut live = Self::new_live(pending, peer, group);
        live.rang = group.is_some();
        self.claim(
            live,
            CallState {
                id: pending,
                peer,
                group,
                video,
                phase: if peer.is_some() {
                    CallPhase::Calling
                } else {
                    CallPhase::Connecting
                },
                code: None,
                muted: false,
                reconnecting: false,
                hand: false,
                participants: Vec::new(),
                link: None,
                low_data: self.low_data(),
                outgoing: true,
                since_ms: None,
                elsewhere: None,
                moving_to: None,
                carried_from: None,
            },
        )?;
        let set_up = self
            .inner
            .actor
            .run(move |m| {
                Box::pin(async move {
                    let (ticket, keys) = if let Some(gid) = group {
                        if !m.is_group(&gid) {
                            return Err(CallError::NotCallable);
                        }
                        let t = m.start_group_call(&gid, video).await?;
                        let (secret, epoch) = m.group_call_secret(&gid, &t.call)?;
                        (t, Keys::Group { secret, epoch })
                    } else if let Some(peer) = peer {
                        let (t, secret) = m.start_call(&peer, video).await?;
                        let call = t.call;
                        (t, Keys::OneToOne { call, secret })
                    } else {
                        return Err(CallError::NotCallable);
                    };
                    let hello = m.call_hello(&ticket.call, &ticket.identity)?;
                    Ok((ticket, keys, hello))
                })
            })
            .await
            .map_err(CallError::from)
            .and_then(|r| r);
        let (ticket, keys, hello) = match set_up {
            Ok(x) => x,
            Err(e) => {
                log::info!("a call couldn't start: {e}");
                self.end(&pending, EndReason::Failed, false);
                return Err(e);
            }
        };
        let call = ticket.call;
        // Hung up while the ticket was on its way: the callee (or the group) stops ringing.
        let still = self
            .with_live(|l| {
                (l.call == pending).then(|| {
                    l.call = call;
                })
            })
            .flatten()
            .is_some();
        if !still {
            self.stop_ringing(peer, group, call);
            return Err(CallError::NoCall);
        }
        let code = keys.code();
        let keys = Arc::new(Mutex::new(keys));
        self.with_live(|l| l.keys = Some(Arc::clone(&keys)));
        self.inner.state.update(|s| match s {
            Some(s) if s.id == pending => {
                s.id = call;
                s.code = code;
                // The offer is out: the callee's devices ring.
                if s.phase == CallPhase::Calling {
                    s.phase = CallPhase::Ringing;
                }
                true
            }
            _ => false,
        });
        if peer.is_some() {
            self.ring_out(call);
        }
        self.join(call, ticket, &keys, Some(hello), group.is_some())
            .await;
        Ok(call)
    }

    /// After [`RING_MS`] a 1:1 call nobody answered ends, and the callee stops ringing.
    fn ring_out(&self, call: [u8; 16]) {
        let this = self.clone();
        self.inner.handle.spawn(async move {
            tokio::time::sleep(Duration::from_millis(RING_MS)).await;
            let ringing = this
                .inner
                .state
                .get()
                .is_some_and(|s| s.id == call && s.phase == CallPhase::Ringing);
            if ringing {
                this.end(&call, EndReason::NoAnswer, true);
            }
        });
    }

    fn stop_ringing(&self, peer: Option<[u8; 16]>, group: Option<[u8; 16]>, call: [u8; 16]) {
        let actor = self.inner.actor.clone();
        self.inner.handle.spawn(async move {
            let _ = actor
                .run(move |m| {
                    Box::pin(async move {
                        if let Some(peer) = peer {
                            let _ = m.hang_up(&peer, &call).await;
                        } else if let Some(gid) = group {
                            let _ = m.cancel_group_ring(&gid, &call).await;
                        }
                    })
                })
                .await;
        });
    }

    // ------------------------------------------------------------------ ringing here

    /// A call signal app-core received from `from` (in `group` for a group's).
    pub async fn on_signal(
        &self,
        from: [u8; 16],
        group: Option<[u8; 16]>,
        call: [u8; 16],
        signal: Signal,
    ) {
        let me = self.inner.me;
        match signal {
            Signal::Offer {
                video,
                secret,
                group: offered,
                ring_until_ms,
            } => {
                self.on_offer(from, offered.or(group), call, video, secret, ring_until_ms)
                    .await;
            }
            Signal::Answer { device_name } => {
                let Some(state) = self.inner.state.get().filter(|s| s.id == call) else {
                    return;
                };
                if from == me {
                    // Another of this account's devices answered: stop ringing here, naming it.
                    if state.phase == CallPhase::Incoming {
                        self.update(&call, |s| s.elsewhere = Some(device_name));
                        self.end(&call, EndReason::AnsweredElsewhere, false);
                    }
                } else if state.peer == Some(from) && state.phase == CallPhase::Ringing {
                    self.update(&call, |s| s.phase = CallPhase::Connecting);
                }
            }
            // A link call's keys travel on its room's data channel; one through the server is
            // not for any call here.
            Signal::SenderKey { .. } => {}
            Signal::Decline | Signal::Busy | Signal::Hangup => {
                let Some(state) = self.inner.state.get().filter(|s| s.id == call) else {
                    return;
                };
                if matches!(state.phase, CallPhase::Ended(_)) {
                    return;
                }
                let incoming = state.phase == CallPhase::Incoming;
                if group.is_some() || state.group.is_some() {
                    // A group's hang-up is its ringer giving up before anyone joined: it stops
                    // the ring it started, never a call this device is in.
                    let ringer = self.with_live(|l| l.ringer).flatten();
                    if incoming && ringer == Some(from) {
                        self.end(&call, EndReason::Missed, false);
                    }
                    return;
                }
                let reason = match signal {
                    Signal::Decline if from == me => EndReason::Declined,
                    Signal::Decline => EndReason::TheyDeclined,
                    Signal::Busy => EndReason::Busy,
                    _ if incoming => EndReason::Missed,
                    _ => EndReason::Hangup,
                };
                if from == me || state.peer == Some(from) {
                    self.end(&call, reason, false);
                }
            }
        }
    }

    /// An offer: rings here if its chat may ring and no other call goes on (else busy).
    async fn on_offer(
        &self,
        from: [u8; 16],
        group: Option<[u8; 16]>,
        call: [u8; 16],
        video: bool,
        secret: Vec<u8>,
        ring_until_ms: u64,
    ) {
        if from == self.inner.me || ring_until_ms <= now_ms() {
            return;
        }
        // Only a chat this account accepted rings; a stranger's offer never does
        // (§8.5), and a blocked account's never arrives this far.
        let callable = self
            .inner
            .actor
            .with(move |m| match group {
                Some(gid) => m.is_group(&gid),
                None => {
                    !m.store.is_blocked(&from).unwrap_or(true)
                        && !m.is_request(&from).unwrap_or(true)
                }
            })
            .await
            .unwrap_or(false);
        if !callable {
            log::info!("a call from a chat that can't ring was ignored");
            return;
        }
        // A supervised child's "calls only from contacts": answered busy.
        if group.is_none()
            && self
                .inner
                .actor
                .with(move |m| crate::supervision::blocks_call(&m.store, &from))
                .await
                .unwrap_or(false)
        {
            let _ = self
                .inner
                .actor
                .run(move |m| Box::pin(async move { m.busy_call(&from, &call).await }))
                .await;
            return;
        }
        let mut live = Self::new_live(call, group.is_none().then_some(from), group);
        live.offered = (!secret.is_empty()).then(|| Zeroizing::new(secret));
        live.ringer = group.is_some().then_some(from);
        let state = CallState {
            id: call,
            peer: live.peer,
            group,
            video,
            phase: CallPhase::Incoming,
            code: None,
            muted: false,
            reconnecting: false,
            hand: false,
            participants: Vec::new(),
            link: None,
            low_data: self.low_data(),
            outgoing: false,
            since_ms: None,
            elsewhere: None,
            moving_to: None,
            carried_from: None,
        };
        if self.claim(live, state).is_err() {
            if group.is_none() && !self.is_live(&call) {
                let _ = self
                    .inner
                    .actor
                    .run(move |m| Box::pin(async move { m.busy_call(&from, &call).await }))
                    .await;
            }
            return;
        }
        let this = self.clone();
        self.inner.handle.spawn(async move {
            let left = ring_until_ms.saturating_sub(now_ms());
            tokio::time::sleep(Duration::from_millis(left)).await;
            let ringing = this
                .inner
                .state
                .get()
                .is_some_and(|s| s.id == call && s.phase == CallPhase::Incoming);
            if ringing {
                this.end(&call, EndReason::Missed, false);
            }
        });
    }

    /// Answers the call ringing here.
    ///
    /// # Errors
    /// [`CallError`].
    pub async fn answer(&self) -> Result<(), CallError> {
        if self.inner.media.is_none() {
            return Err(CallError::NoMedia);
        }
        let incoming = self
            .inner
            .state
            .get()
            .is_some_and(|s| s.phase == CallPhase::Incoming);
        let taken = self
            .with_live(|l| incoming.then(|| (l.call, l.peer, l.group, l.offered.take())))
            .flatten();
        let Some((call, peer, group, offered)) = taken else {
            return Err(CallError::NoCall);
        };
        self.update(&call, |s| s.phase = CallPhase::Connecting);
        let own = self.own_name();
        let answered =
            self.inner
                .actor
                .run(move |m| {
                    Box::pin(async move {
                        let caller = peer.unwrap_or_default();
                        let ticket = m.answer_call(&caller, &call, group.as_ref(), &own).await?;
                        let keys = match (group, offered) {
                            (Some(gid), _) => {
                                let (secret, epoch) = m.group_call_secret(&gid, &call)?;
                                Some(Keys::Group { secret, epoch })
                            }
                            (None, Some(secret)) => <[u8; 32]>::try_from(secret.as_slice())
                                .ok()
                                .map(|s| Keys::OneToOne {
                                    call,
                                    secret: Zeroizing::new(s),
                                }),
                            (None, None) => None,
                        };
                        let hello = m.call_hello(&call, &ticket.identity)?;
                        Ok::<_, CallError>((ticket, keys, hello))
                    })
                })
                .await
                .map_err(CallError::from)
                .and_then(|r| r);
        let (ticket, keys, hello) = match answered {
            Ok((t, Some(k), h)) => (t, k, h),
            Ok((_, None, _)) => {
                // The offer carried no usable secret: the call can't be decrypted.
                self.end(&call, EndReason::Failed, false);
                return Err(CallError::NoCall);
            }
            Err(e) => {
                self.end(&call, EndReason::Failed, false);
                return Err(e);
            }
        };
        let code = keys.code();
        let keys = Arc::new(Mutex::new(keys));
        self.with_live(|l| l.keys = Some(Arc::clone(&keys)));
        self.update(&call, |s| s.code = code);
        self.join(call, ticket, &keys, Some(hello), group.is_some())
            .await;
        Ok(())
    }

    /// Declines the call ringing here (its caller is told; this account's other devices stop).
    ///
    /// # Errors
    /// [`CallError::NoCall`].
    pub fn decline(&self) -> Result<(), CallError> {
        let state = self.inner.state.get().ok_or(CallError::NoCall)?;
        if state.phase != CallPhase::Incoming {
            return Err(CallError::NoCall);
        }
        self.end(&state.id, EndReason::Declined, true);
        Ok(())
    }

    /// Hangs up the call going on (a ringing one too: it stops ringing everywhere).
    ///
    /// # Errors
    /// [`CallError::NoCall`].
    pub fn hang_up(&self) -> Result<(), CallError> {
        let state = self.inner.state.get().ok_or(CallError::NoCall)?;
        let reason = match state.phase {
            CallPhase::Ended(_) => return Err(CallError::NoCall),
            CallPhase::Incoming => EndReason::Declined,
            CallPhase::Calling | CallPhase::Ringing => EndReason::NoAnswer,
            CallPhase::Lobby | CallPhase::Connecting | CallPhase::Connected => EndReason::Hangup,
        };
        self.end(&state.id, reason, true);
        Ok(())
    }

    /// Mutes or unmutes this device's microphone (before joining too).
    pub fn set_muted(&self, muted: bool) {
        let Some((call, room, muted)) = self.with_live(|l| {
            l.muted = l.listen_only || muted;
            (l.call, l.room.clone(), l.muted)
        }) else {
            return;
        };
        if let Some(room) = room {
            room.set_muted(muted);
        }
        self.update(&call, |s| s.muted = muted);
    }

    // ------------------------------------------------------------------ in the room

    /// Joins `ticket`'s room with the call's keys, says hello (a call link's call: sends its
    /// card) and follows the room. `open`: the call counts as connected once in the room
    /// (groups, links).
    async fn join(
        &self,
        call: [u8; 16],
        ticket: Ticket,
        keys: &Arc<Mutex<Keys>>,
        hello: Option<Vec<u8>>,
        open: bool,
    ) {
        let Some(media) = self.inner.media.clone() else {
            self.end(&call, EndReason::Failed, false);
            return;
        };
        let Ticket {
            url,
            token,
            identity,
            listen_only,
            ..
        } = ticket;
        // A call link's data channel carries only what app-core sealed.
        let encrypt_data = self.with_live(|l| l.link.is_none()).unwrap_or(true);
        let low_data = self.low_data();
        self.update(&call, |s| s.low_data = low_data);
        let joined = media
            .join(
                url,
                token,
                identity,
                key_source(keys),
                MediaOptions {
                    encrypt_data,
                    low_data,
                    listen_only,
                },
            )
            .await;
        let (room, events) = match joined {
            Ok(x) => x,
            Err(e) => {
                log::info!("a call's room couldn't be joined: {e}");
                self.end(&call, EndReason::Failed, false);
                return;
            }
        };
        let muted = self.with_live(|l| {
            (l.call == call).then(|| {
                l.listen_only = listen_only;
                l.muted |= listen_only;
                l.room = Some(Arc::clone(&room));
                l.muted
            })
        });
        let Some(Some(muted)) = muted else {
            // Ended while joining.
            room.set_muted(true);
            self.inner.handle.spawn(room.close());
            return;
        };
        room.set_muted(muted);
        if listen_only {
            self.update(&call, |s| {
                s.muted = true;
                s.hand = false;
            });
        }
        // Everyone already there learns who this device is; newcomers get it as they join.
        if !listen_only && let Some(hello) = hello {
            let r = Arc::clone(&room);
            self.inner.handle.spawn(async move {
                let _ = r.send_data(HELLO_TOPIC, hello, None).await;
            });
        }
        if open {
            self.update(&call, |s| s.phase = CallPhase::Connected);
            self.connected(call);
        }
        if self
            .inner
            .state
            .get()
            .is_some_and(|s| s.id == call && s.hand)
        {
            self.send_hand(call, true, None);
        }
        let this = self.clone();
        self.inner.handle.spawn(async move {
            this.follow(call, events).await;
        });
        if !encrypt_data {
            self.link_in_room(call, &room);
        }
    }

    async fn follow(&self, call: [u8; 16], mut events: UnboundedReceiver<RoomEvent>) {
        while let Some(ev) = events.recv().await {
            if !self.is_live(&call) {
                break;
            }
            self.on_room(call, ev).await;
        }
    }

    async fn on_room(&self, call: [u8; 16], ev: RoomEvent) {
        match ev {
            RoomEvent::Joined(identity) => {
                self.arrived(call, &identity);
                self.connected(call);
                let link = self
                    .with_live(|l| {
                        l.others = true;
                        l.link.is_some()
                    })
                    .unwrap_or(false);
                if self
                    .inner
                    .state
                    .get()
                    .is_some_and(|s| s.id == call && s.hand)
                {
                    self.send_hand(call, true, Some(identity.clone()));
                }
                if link {
                    self.link_joined(call, &identity);
                } else {
                    self.greet(call, identity, false).await;
                }
            }
            RoomEvent::Left(identity) => {
                self.left(call, &identity);
                if self.with_live(|l| l.link.is_some()).unwrap_or(false) {
                    self.link_left(call, &identity);
                }
                let me = self.inner.me;
                let direct = self.with_live(|l| l.peer.is_some()).unwrap_or(false);
                // The other person left a 1:1 call: it ends, unless another of their devices
                // carries it on. This account's own devices don't keep it going.
                let others = self
                    .inner
                    .state
                    .get()
                    .is_some_and(|s| s.participants.iter().any(|p| p.account != Some(me)))
                    || self
                        .with_live(|l| l.hidden.values().any(|p| p.account != Some(me)))
                        .unwrap_or(false);
                if direct && !others {
                    self.end(&call, EndReason::Hangup, false);
                }
            }
            RoomEvent::Decryption { identity, ok } => {
                self.participant(&call, &identity, |p| p.decrypting = ok);
            }
            RoomEvent::Muted { identity, muted } => {
                self.participant(&call, &identity, |p| p.muted = muted);
            }
            RoomEvent::Data {
                identity,
                topic,
                payload,
            } => {
                if self.with_live(|l| l.link.is_some()).unwrap_or(false) {
                    self.link_data(call, identity, &topic, payload).await;
                } else if topic == HELLO_TOPIC {
                    self.check_hello(call, identity, payload).await;
                } else if topic == TAKEOVER_TOPIC {
                    self.taken_over(call, &identity, &payload);
                } else if topic == HAND_TOPIC {
                    let raised = payload.first() == Some(&1);
                    self.participant(&call, &identity, |p| p.hand = raised);
                }
            }
            RoomEvent::Reconnecting => self.update(&call, |s| s.reconnecting = true),
            RoomEvent::Reconnected => self.update(&call, |s| s.reconnecting = false),
            RoomEvent::Ended { removed } => self.end(
                &call,
                if removed {
                    EndReason::Removed
                } else {
                    EndReason::Failed
                },
                false,
            ),
        }
    }

    /// Someone entered the room: shown, or (another device of someone shown) held back.
    fn arrived(&self, call: [u8; 16], identity: &str) {
        let newcomer = Participant {
            identity: identity.to_owned(),
            account: None,
            name: None,
            decrypting: true,
            muted: true,
            hand: false,
        };
        // A newcomer may be another device of someone shown (or of this account) carrying
        // the call on: in a 1:1 call with the other person shown, and in any group or link
        // call, it stays out of sight until its hello says whose it is, so no one appears
        // twice or flickers. Never for long: see `HELLO_WAIT`.
        let mut shown_already = false;
        let mut stand_by = None;
        self.update(&call, |s| {
            shown_already = s.participants.iter().any(|p| p.identity == identity);
            let peer_shown = s
                .peer
                .is_some_and(|peer| s.participants.iter().any(|p| p.account == Some(peer)));
            let many = s.group.is_some() || s.link.is_some();
            if !shown_already {
                if peer_shown || many {
                    stand_by = Some(newcomer);
                } else {
                    s.participants.push(newcomer);
                }
            }
            s.phase = CallPhase::Connected;
        });
        if let Some(p) = stand_by {
            self.with_live(|l| {
                if l.call == call {
                    l.hidden.insert(identity.to_owned(), p);
                }
            });
            // No hello in time: shown as it is, unverified. A device held back because its
            // hello proved it a twin (it has an account) stays held back.
            let this = self.clone();
            let identity = identity.to_owned();
            self.inner.handle.spawn(async move {
                tokio::time::sleep(HELLO_WAIT).await;
                let unproven = this
                    .with_live(|l| {
                        if l.call == call
                            && l.hidden.get(&identity).is_some_and(|p| p.account.is_none())
                        {
                            l.hidden.remove(&identity)
                        } else {
                            None
                        }
                    })
                    .flatten();
                if let Some(p) = unproven {
                    this.update(&call, |s| {
                        if !s.participants.iter().any(|q| q.identity == p.identity) {
                            s.participants.push(p);
                        }
                    });
                }
            });
        }
    }

    /// Sends this device's hello to `identity`: once per participant, or (`again`) whether or
    /// not it went before.
    async fn greet(&self, call: [u8; 16], identity: String, again: bool) {
        let Some(room) = self
            .with_live(|l| {
                (!l.listen_only && l.call == call && (l.greeted.insert(identity.clone()) || again))
                    .then(|| l.room.clone())
                    .flatten()
            })
            .flatten()
        else {
            return;
        };
        let own = room.identity();
        let hello = self
            .inner
            .actor
            .with(move |m| m.call_hello(&call, &own).ok())
            .await
            .ok()
            .flatten();
        if let Some(hello) = hello {
            let _ = room.send_data(HELLO_TOPIC, hello, Some(identity)).await;
        }
    }

    /// Checks a participant's hello against their account's signed device list.
    async fn check_hello(&self, call: [u8; 16], identity: String, hello: Vec<u8>) {
        let Some((peer, group)) = self.with_live(|l| (l.peer, l.group)) else {
            return;
        };
        let who = identity.clone();
        let device: Option<[u8; 16]> = hello.get(16..32).and_then(|d| d.try_into().ok());
        let account = self
            .inner
            .actor
            .run(move |m| Box::pin(async move { m.verify_hello(group, &call, &who, &hello).await }))
            .await;
        let Ok(Ok(account)) = account else {
            // A hello that does not check out names nobody.
            log::info!("a participant's hello didn't check out");
            return;
        };
        // In a 1:1 call only the person called (or this account's other device) may be there.
        if peer.is_some_and(|p| p != account && account != self.inner.me) {
            return;
        }
        let first = self
            .with_live(|l| l.call == call && l.known.insert(identity.clone(), account).is_none())
            .unwrap_or(false);
        self.participant(&call, &identity, |p| p.account = Some(account));
        if let Some(device) = device {
            self.verified(call, &identity, account, device);
        }
        // The first hello verified from a participant is answered with this device's own, even
        // if one went before: a newcomer's first hello goes before the others hold its key and
        // is dropped undecrypted (found on two iPhones). Each side answers only its first.
        if first {
            self.greet(call, identity, true).await;
        }
    }

    /// A private room is scoped to one epoch. Never send new media
    /// in an old room after an authenticated membership change.
    pub async fn group_changed(&self, gid: [u8; 16]) {
        let Some((call, keys)) = self
            .with_live(|l| (l.group == Some(gid)).then(|| (l.call, l.keys.clone())))
            .flatten()
        else {
            return;
        };
        let Some(keys) = keys else { return };
        let current = self
            .inner
            .actor
            .with(move |m| m.group_call_secret(&gid, &call).map(|(_, epoch)| epoch))
            .await;
        let same = matches!(current,Ok(Ok(epoch)) if keys.lock().is_ok_and(|k|matches!(&*k,Keys::Group{epoch:old,..} if *old==epoch)));
        if !same {
            self.end(&call, EndReason::Hangup, false);
        }
    }

    /// Leave a room when this device loses membership.
    pub fn group_left(&self, gid: [u8; 16]) {
        if let Some(call) = self
            .with_live(|l| (l.group == Some(gid)).then_some(l.call))
            .flatten()
        {
            self.end(&call, EndReason::Hangup, false);
        }
    }

    // ------------------------------------------------------------------ raised hands

    /// Raises or lowers this device's hand (before joining too: it goes once in the room).
    pub fn set_hand(&self, raised: bool) {
        let Some(call) = self
            .with_live(|l| (!l.listen_only).then_some(l.call))
            .flatten()
        else {
            return;
        };
        self.update(&call, |s| s.hand = raised);
        self.send_hand(call, raised, None);
    }

    /// Sends this device's hand to `to` (or everyone): one byte, 1 raised, on the encrypted
    /// data channel; in a call link's call sealed under the link key.
    fn send_hand(&self, call: [u8; 16], raised: bool, to: Option<String>) {
        let Some((Some(room), link_root)) = self
            .with_live(|l| {
                (l.call == call).then(|| (l.room.clone(), l.link.as_ref().map(|k| k.root.clone())))
            })
            .flatten()
        else {
            return;
        };
        let byte = [u8::from(raised)];
        let payload = match link_root {
            Some(link_root) => match seal_link_data(&link_root, &byte) {
                Ok(p) => p,
                Err(_) => return,
            },
            None => byte.to_vec(),
        };
        self.inner.handle.spawn(async move {
            let _ = room.send_data(HAND_TOPIC, payload, to).await;
        });
    }

    // ------------------------------------------------------------------ call links

    /// Joins a call link's call (PROTOCOL §8.7): straight into the room when this device made
    /// the link or it has no lobby, else into its lobby to wait for the admin
    /// ([`CallPhase::Lobby`], then connecting once let in, or [`EndReason::NotAdmitted`]).
    /// `name` is what this device's card gives. Answers the call's id; while in the lobby it
    /// is a placeholder the room's id replaces.
    ///
    /// # Errors
    /// [`CallError::LinkGone`], [`CallError::LobbyFull`], or as [`Calls::start`].
    pub async fn join_link(&self, root: [u8; 32], name: String) -> Result<[u8; 16], CallError> {
        self.join_link_as(root, name, None).await
    }

    async fn join_link_as(
        &self,
        root: [u8; 32],
        name: String,
        switch: Option<(Switch, String)>,
    ) -> Result<[u8; 16], CallError> {
        if self.inner.media.is_none() {
            return Err(CallError::NoMedia);
        }
        let pending: [u8; 16] = crate::wire::random();
        let mut live = Self::new_live(pending, None, None);
        let (since_ms, carried_from) = switch
            .as_ref()
            .map_or((None, None), |(w, n)| (Some(w.since_ms), Some(n.clone())));
        live.switch = switch.map(|(w, _)| w);
        self.claim(
            live,
            CallState {
                id: pending,
                peer: None,
                group: None,
                video: true,
                phase: CallPhase::Connecting,
                code: None,
                muted: false,
                reconnecting: false,
                hand: false,
                participants: Vec::new(),
                link: Some(LinkCall::default()),
                low_data: self.low_data(),
                outgoing: true,
                since_ms,
                elsewhere: None,
                moving_to: None,
                carried_from,
            },
        )?;
        let root = Zeroizing::new(root);
        let (r, n) = (root.clone(), name.clone());
        let asked = self
            .inner
            .actor
            .run(move |m| {
                Box::pin(async move {
                    let joined = m.join_call_link(&r, &n).await?;
                    let own = m
                        .call_links()
                        .ok()
                        .into_iter()
                        .flatten()
                        .find(|l| *l.root == *r)
                        .map(|l| (l.name.clone(), l.lobby, l.video));
                    Ok((joined, m.is_link_admin(&r), own))
                })
            })
            .await
            .map_err(CallError::from)
            .and_then(|r| r.map_err(link_error));
        let (joined, admin, own) = match asked {
            Ok(x) => x,
            Err(e) => {
                log::info!("a call link couldn't be joined: {e}");
                self.end(&pending, EndReason::Failed, false);
                return Err(e);
            }
        };
        let waiting = matches!(joined, LinkJoin::Waiting(_));
        let (title, lobby, video) = own.map_or((None, waiting, true), |(n, l, v)| (Some(n), l, v));
        self.update(&pending, |s| {
            s.video = video;
            s.link = Some(LinkCall {
                admin,
                lobby,
                title: title.clone().unwrap_or_default(),
                waiting: Vec::new(),
            });
        });
        let link = LinkState {
            root,
            admin,
            lobby,
            name,
            title,
            own: (0, Zeroizing::new([0; 32])),
            cards: HashMap::new(),
            pending: HashMap::new(),
            keyed: HashSet::new(),
        };
        match joined {
            LinkJoin::Ticket(ticket) => self.enter_link(pending, link, ticket).await,
            LinkJoin::Waiting(place) => {
                self.update(&pending, |s| s.phase = CallPhase::Lobby);
                self.wait_in_lobby(pending, link, place);
                Ok(pending)
            }
        }
    }

    /// Asks the lobby again every few seconds until the admin lets this device in (then the
    /// room) or turns it away; stops when the call ends here.
    fn wait_in_lobby(&self, pending: [u8; 16], link: LinkState, place: [u8; 16]) {
        let this = self.clone();
        self.inner.handle.spawn(async move {
            loop {
                tokio::time::sleep(LOBBY_POLL).await;
                if !this.is_live(&pending) {
                    return;
                }
                let root = link.root.clone();
                let polled = this
                    .inner
                    .actor
                    .run(move |m| Box::pin(async move { m.poll_lobby(&root, &place).await }))
                    .await;
                match polled {
                    Ok(Ok(Some(ticket))) => {
                        this.update(&pending, |s| s.phase = CallPhase::Connecting);
                        let _ = this.enter_link(pending, link, ticket).await;
                        return;
                    }
                    Ok(Err(songbird_app_core::Error::Server(404))) => {
                        this.end(&pending, EndReason::NotAdmitted, false);
                        return;
                    }
                    Err(Stopped) => return,
                    // Still waiting, or a passing failure: ask again.
                    Ok(_) => {}
                }
            }
        });
    }

    /// In with a ticket: this device's own random sender key, then the room.
    async fn enter_link(
        &self,
        pending: [u8; 16],
        mut link: LinkState,
        ticket: Ticket,
    ) -> Result<[u8; 16], CallError> {
        let call = ticket.call;
        let own = Zeroizing::new(crate::wire::random::<32>());
        link.own = (0, own.clone());
        let keys = Arc::new(Mutex::new(Keys::Link {
            keys: HashMap::from([(ticket.identity.clone(), (0, own))]),
        }));
        let still = self
            .with_live(|l| {
                (l.call == pending).then(|| {
                    l.call = call;
                    l.keys = Some(Arc::clone(&keys));
                    l.link = Some(link);
                })
            })
            .flatten()
            .is_some();
        if !still {
            return Err(CallError::NoCall);
        }
        self.inner.state.update(|s| match s {
            Some(s) if s.id == pending => {
                s.id = call;
                true
            }
            _ => false,
        });
        self.join(call, ticket, &keys, None, true).await;
        Ok(call)
    }

    fn room_of(&self, call: &[u8; 16]) -> Option<Arc<dyn Room>> {
        self.with_live(|l| (l.call == *call).then(|| l.room.clone()).flatten())
            .flatten()
    }

    /// In the room: this device's card to everyone, and (the admin of a link with a lobby) the
    /// lobby watched.
    fn link_in_room(&self, call: [u8; 16], room: &Arc<dyn Room>) {
        self.send_card(call, Arc::clone(room), None);
        let watch = self
            .with_live(|l| l.link.as_ref().is_some_and(|k| k.admin && k.lobby))
            .unwrap_or(false);
        if watch {
            self.watch_lobby(call);
        }
    }

    /// Sends this device's sealed card to `to` (or everyone).
    fn send_card(&self, call: [u8; 16], room: Arc<dyn Room>, to: Option<String>) {
        let Some((link_root, name)) = self
            .with_live(|l| {
                (l.call == call)
                    .then(|| l.link.as_ref().map(|k| (k.root.clone(), k.name.clone())))
                    .flatten()
            })
            .flatten()
        else {
            return;
        };
        let actor = self.inner.actor.clone();
        self.inner.handle.spawn(async move {
            let own = room.identity();
            let card = actor
                .with(move |m| m.link_card(&link_root, &own, &name).ok())
                .await
                .ok()
                .flatten();
            if let Some(card) = card {
                let _ = room.send_data(CARD_TOPIC, card, to).await;
            }
        });
    }

    /// Someone entered: they get this device's card (and, from the admin, the link's name), and
    /// everyone present a new key from this device, so the newcomer can't decrypt what came
    /// before.
    fn link_joined(&self, call: [u8; 16], identity: &str) {
        let Some(room) = self.room_of(&call) else {
            return;
        };
        self.send_card(call, Arc::clone(&room), Some(identity.to_owned()));
        self.send_link_name(call, &room, identity);
        self.rotate(call);
    }

    /// The link's name, sealed, from its admin to `identity`.
    fn send_link_name(&self, call: [u8; 16], room: &Arc<dyn Room>, identity: &str) {
        let Some((link_root, title)) = self
            .with_live(|l| {
                let k = l.link.as_ref().filter(|k| k.admin && l.call == call)?;
                Some((k.root.clone(), k.title.clone()?))
            })
            .flatten()
        else {
            return;
        };
        let Ok(payload) = seal_link_data(&link_root, title.as_bytes()) else {
            return;
        };
        let (room, to) = (Arc::clone(room), identity.to_owned());
        self.inner.handle.spawn(async move {
            let _ = room.send_data(LINK_NAME_TOPIC, payload, Some(to)).await;
        });
    }

    /// Someone left: their card and key go, and those still present get a new key from this
    /// device, so the leaver can't decrypt what follows.
    fn link_left(&self, call: [u8; 16], identity: &str) {
        self.with_live(|l| {
            if let Some(k) = l.link.as_mut() {
                k.cards.remove(identity);
                k.pending.remove(identity);
                k.keyed.remove(identity);
            }
            if let Some(keys) = &l.keys
                && let Ok(mut keys) = keys.lock()
                && let Keys::Link { keys } = &mut *keys
            {
                keys.remove(identity);
            }
        });
        self.rotate(call);
    }

    /// A new sender key for this device at the next index: installed at once, sent to every
    /// participant whose card arrived, and sent with a second later (§8.4, as §8.2's epochs).
    fn rotate(&self, call: [u8; 16]) {
        let Some(room) = self.room_of(&call) else {
            return;
        };
        let key = Zeroizing::new(crate::wire::random::<32>());
        let own = room.identity();
        let Some((index, targets)) = self
            .with_live(|l| {
                let k = l.link.as_mut()?;
                let index = (k.own.0 + 1) % KEY_RING;
                k.own = (index, key.clone());
                if let Some(keys) = &l.keys
                    && let Ok(mut keys) = keys.lock()
                {
                    keys.set_link_key(&own, index, &key);
                }
                Some((index, k.cards.clone()))
            })
            .flatten()
        else {
            return;
        };
        if room.set_key(&own, index, &key).is_err() {
            return;
        }
        for (identity, card) in targets {
            self.send_key(call, identity, (card.account, card.device));
        }
        self.inner.handle.spawn(async move {
            tokio::time::sleep(EPOCH_SWITCH).await;
            room.send_with(index);
        });
    }

    /// Sends this device's current key to one participant's device (`account`, `device`, as
    /// their card names it), sealed in a Signal session, on the room's data channel.
    fn send_key(&self, call: [u8; 16], identity: String, (account, device): ([u8; 16], [u8; 16])) {
        let Some((room, own)) = self
            .with_live(|l| {
                (l.call == call)
                    .then(|| Some((l.room.clone()?, l.link.as_ref()?.own.clone())))
                    .flatten()
            })
            .flatten()
        else {
            return;
        };
        let actor = self.inner.actor.clone();
        self.inner.handle.spawn(async move {
            let me = room.identity();
            let envelope = actor
                .run(move |m| {
                    Box::pin(async move {
                        m.link_key_envelope(&account, &device, &call, &me, own.0, &own.1)
                            .await
                    })
                })
                .await;
            match envelope {
                Ok(Ok(env)) => {
                    let _ = room.send_data(KEY_TOPIC, env, Some(identity)).await;
                }
                _ => log::info!("a participant couldn't be sent this device's key"),
            }
        });
    }

    /// Data on a call link's channel: a card, a key (a Signal envelope), the link's name, a
    /// raised hand. Anything that doesn't open is dropped.
    async fn link_data(&self, call: [u8; 16], identity: String, topic: &str, payload: Vec<u8>) {
        let Some(root) = self
            .with_live(|l| l.link.as_ref().map(|k| k.root.clone()))
            .flatten()
        else {
            return;
        };
        match topic {
            CARD_TOPIC => {
                // A card counts only for the identity that sent it.
                let Ok(card) = open_link_card(&root, &payload) else {
                    return;
                };
                if card.identity != identity {
                    return;
                }
                let fresh = self
                    .with_live(|l| {
                        l.link
                            .as_mut()
                            .map(|k| k.cards.insert(identity.clone(), card.clone()).is_none())
                    })
                    .flatten()
                    .unwrap_or(false);
                self.name_participant(&call, &identity);
                if fresh {
                    self.send_key(call, identity.clone(), (card.account, card.device));
                    // Their first card answered with this device's own (and, from the admin,
                    // the link's name): what went to them as they joined may have gone before
                    // they could take it, and nothing else would send it again. Only
                    // a first card is answered, so two devices never echo each other.
                    if let Some(room) = self.room_of(&call) {
                        self.send_card(call, Arc::clone(&room), Some(identity.clone()));
                        self.send_link_name(call, &room, &identity);
                    }
                }
                let early = self
                    .with_live(|l| l.link.as_mut().and_then(|k| k.pending.remove(&identity)))
                    .flatten();
                if let Some((account, device, index, key)) = early {
                    self.use_key(&call, &identity, (account, device), index, &key);
                }
            }
            KEY_TOPIC => {
                let opened = self
                    .inner
                    .actor
                    .run(move |m| Box::pin(async move { m.receive(&payload).await }))
                    .await;
                if let Ok(Ok(Received::Call {
                    account,
                    call: c,
                    signal:
                        Signal::SenderKey {
                            device,
                            identity: kid,
                            index,
                            key,
                        },
                    ..
                })) = opened
                    && c == call
                    && kid == identity
                {
                    self.use_key(&call, &identity, (account, device), index, &key);
                }
            }
            LINK_NAME_TOPIC => {
                if let Ok(b) = open_link_data(&root, &payload)
                    && let Ok(name) = String::from_utf8(b)
                {
                    let name: String = name.trim().chars().take(MAX_LINK_NAME).collect();
                    if !name.is_empty() {
                        self.update(&call, |s| {
                            if let Some(l) = &mut s.link {
                                l.title = name;
                            }
                        });
                    }
                }
            }
            TAKEOVER_TOPIC => {
                if let Ok(b) = open_link_data(&root, &payload) {
                    self.taken_over(call, &identity, &b);
                }
            }
            HAND_TOPIC => {
                if let Ok(b) = open_link_data(&root, &payload) {
                    let raised = b.first() == Some(&1);
                    self.participant(&call, &identity, |p| p.hand = raised);
                }
            }
            _ => {}
        }
    }

    /// Installs a participant's key if it came from the device their card names; one that came
    /// before the card waits for it.
    fn use_key(
        &self,
        call: &[u8; 16],
        identity: &str,
        (account, device): ([u8; 16], [u8; 16]),
        index: u32,
        key: &Zeroizing<[u8; 32]>,
    ) {
        let matches = self
            .with_live(|l| {
                let k = l.link.as_mut()?;
                if let Some(card) = k.cards.get(identity) {
                    Some(card.account == account && card.device == device)
                } else {
                    k.pending
                        .insert(identity.to_owned(), (account, device, index, key.clone()));
                    None
                }
            })
            .flatten();
        if matches != Some(true) {
            return;
        }
        let Some(room) = self.room_of(call) else {
            return;
        };
        if room.set_key(identity, index, key).is_err() {
            return;
        }
        self.with_live(|l| {
            if let Some(keys) = &l.keys
                && let Ok(mut keys) = keys.lock()
            {
                keys.set_link_key(identity, index, key);
            }
            if let Some(k) = l.link.as_mut() {
                k.keyed.insert(identity.to_owned());
            }
        });
        self.name_participant(call, identity);
    }

    /// A link participant's card name, and their account once their key came from the device
    /// their card names (anyone holding the link can write any name in a card, §8.7).
    fn name_participant(&self, call: &[u8; 16], identity: &str) {
        let Some((card, keyed)) = self
            .with_live(|l| {
                let k = l.link.as_ref()?;
                Some((k.cards.get(identity)?.clone(), k.keyed.contains(identity)))
            })
            .flatten()
        else {
            return;
        };
        let name: String = card.name.trim().chars().take(MAX_LINK_NAME).collect();
        self.participant(call, identity, |p| {
            p.name = (!name.is_empty()).then_some(name);
            if keyed {
                p.account = Some(card.account);
            }
        });
        if keyed {
            self.verified(*call, identity, card.account, card.device);
        }
    }

    /// The admin's view of the lobby, asked again every few seconds while the call lasts.
    fn watch_lobby(&self, call: [u8; 16]) {
        let this = self.clone();
        self.inner.handle.spawn(async move {
            loop {
                let Some(root) = this
                    .with_live(|l| {
                        (l.call == call)
                            .then(|| l.link.as_ref().map(|k| k.root.clone()))
                            .flatten()
                    })
                    .flatten()
                else {
                    return;
                };
                let waiting = this
                    .inner
                    .actor
                    .run(move |m| Box::pin(async move { m.lobby_waiting(&root).await }))
                    .await;
                match waiting {
                    Ok(Ok(w)) => {
                        let w: Vec<LobbyGuest> = w
                            .into_iter()
                            .map(|w| LobbyGuest {
                                handle: w.handle,
                                account: w.account,
                                name: w.name.trim().chars().take(MAX_LINK_NAME).collect(),
                            })
                            .collect();
                        this.update(&call, |s| {
                            if let Some(l) = &mut s.link {
                                l.waiting = w;
                            }
                        });
                    }
                    Err(Stopped) => return,
                    Ok(Err(e)) => log::info!("the lobby couldn't be read: {e}"),
                }
                tokio::time::sleep(LOBBY_POLL).await;
            }
        });
    }

    /// Lets someone waiting in the lobby in, or turns them away (this device made the link).
    ///
    /// # Errors
    /// [`CallError::NoCall`] outside a link call this device administers; the server's.
    pub async fn admit(&self, handle: [u8; 16], let_in: bool) -> Result<(), CallError> {
        let (call, root) = self
            .with_live(|l| Some((l.call, l.link.as_ref().filter(|k| k.admin)?.root.clone())))
            .flatten()
            .ok_or(CallError::NoCall)?;
        self.update(&call, |s| {
            if let Some(l) = &mut s.link {
                l.waiting.retain(|w| w.handle != handle);
            }
        });
        self.inner
            .actor
            .run(move |m| Box::pin(async move { m.admit(&root, &handle, let_in).await }))
            .await?
            .map_err(CallError::from)
    }

    // ------------------------------------------------------------------ switching devices

    /// The call connected here: this account's other devices are told, now and every
    /// [`NOTE_EVERY`] while it lasts, so they can offer to carry it on.
    fn connected(&self, call: [u8; 16]) {
        let first = self
            .with_live(|l| {
                let first = l.call == call && !l.announced;
                l.announced |= first;
                first
            })
            .unwrap_or(false);
        if !first {
            return;
        }
        let now = now_ms();
        self.update(&call, |s| {
            if s.since_ms.is_none() {
                s.since_ms = Some(now);
            }
        });
        let this = self.clone();
        self.inner.handle.spawn(async move {
            let mut retry: Option<Duration> = None;
            while let Some(note) = this.note(call, None).await {
                let sent = this
                    .inner
                    .actor
                    .run(move |m| Box::pin(async move { m.send_call_live(&note).await }))
                    .await;
                // A note that didn't go goes again soon, then less often (3 s, 6 s, … 120 s).
                retry = if matches!(sent, Ok(Ok(()))) {
                    None
                } else {
                    log::info!("this account's other devices weren't told about the call");
                    Some(retry.map_or(NOTE_RETRY, |r| r.saturating_mul(2).min(NOTE_EVERY)))
                };
                tokio::time::sleep(retry.unwrap_or(NOTE_EVERY)).await;
                if !this.is_live(&call) {
                    return;
                }
            }
        });
    }

    /// The note telling this account's other devices that `call` goes on here, with what they
    /// need to carry it on; `move_to` asks one of them to pick it up.
    async fn note(&self, call: [u8; 16], move_to: Option<[u8; 16]>) -> Option<CallNote> {
        enum Part {
            One([u8; 16], Zeroizing<[u8; 32]>),
            Group([u8; 16]),
            Link(Zeroizing<[u8; 32]>, bool, Option<String>),
        }
        let part = self
            .with_live(|l| {
                if l.call != call {
                    return None;
                }
                if let Some(k) = &l.link {
                    return Some(Part::Link(k.root.clone(), k.lobby, k.title.clone()));
                }
                if let Some(g) = l.group {
                    return Some(Part::Group(g));
                }
                let peer = l.peer?;
                let keys = l.keys.as_ref()?.lock().ok()?;
                match &*keys {
                    Keys::OneToOne { secret, .. } => Some(Part::One(peer, secret.clone())),
                    _ => None,
                }
            })
            .flatten()?;
        let state = self.inner.state.get().filter(|s| s.id == call)?;
        if matches!(state.phase, CallPhase::Ended(_)) {
            return None;
        }
        let kind = match part {
            Part::One(peer, secret) => NoteCall::OneToOne { peer, secret },
            Part::Group(g) => NoteCall::Group(g),
            Part::Link(root, lobby, title) => {
                let r = root.clone();
                let stored = self
                    .inner
                    .actor
                    .with(move |m| {
                        m.call_links()
                            .ok()?
                            .into_iter()
                            .find(|l| *l.root == *r)
                            .map(|l| (l.admin, l.name, l.expires_ms))
                    })
                    .await
                    .ok()
                    .flatten();
                let (admin, name, expires_ms) = match stored {
                    Some((a, n, e)) => (Some(a), n, e),
                    None => (None, title.unwrap_or_default(), 0),
                };
                NoteCall::Link {
                    root,
                    admin,
                    name,
                    lobby,
                    expires_ms,
                }
            }
        };
        Some(CallNote {
            call,
            video: state.video,
            kind: Some(kind),
            device_name: self.own_name(),
            ended: false,
            move_to,
            since_ms: state.since_ms.unwrap_or_else(now_ms),
            outgoing: state.outgoing,
        })
    }

    /// A participant proved who they are (a hello, or a link call's key from their card's
    /// device). This account's other device is not shown, nor a second device of someone
    /// shown already; and a device carrying the call on tells the one it takes it from.
    fn verified(&self, call: [u8; 16], identity: &str, account: [u8; 16], device: [u8; 16]) {
        let me = self.inner.me;
        // Held back on arrival: now known, so `HELLO_WAIT` won't show it as unverified.
        self.with_live(|l| {
            if l.call == call
                && let Some(p) = l.hidden.get_mut(identity)
            {
                p.account = Some(account);
            }
        });
        let mut removed = None;
        self.inner.state.update(|s| {
            let Some(s) = s
                .as_mut()
                .filter(|s| s.id == call && !matches!(s.phase, CallPhase::Ended(_)))
            else {
                return false;
            };
            let Some(i) = s.participants.iter().position(|p| p.identity == identity) else {
                return false;
            };
            let twin = s
                .participants
                .iter()
                .any(|p| p.identity != identity && p.account == Some(account));
            if account == me || twin {
                removed = Some(s.participants.remove(i));
                true
            } else {
                false
            }
        });
        if let Some(p) = removed {
            self.with_live(|l| {
                if l.call == call {
                    l.hidden.insert(identity.to_owned(), p);
                }
            });
        } else if account != me {
            // Held back on arrival: shown now, unless that person is shown already.
            let shown = self.inner.state.get().is_some_and(|s| {
                s.participants
                    .iter()
                    .any(|p| p.identity != identity && p.account == Some(account))
            });
            let promote = if shown {
                None
            } else {
                self.with_live(|l| l.hidden.remove(identity)).flatten()
            };
            if let Some(mut p) = promote {
                p.account = Some(account);
                self.update(&call, |s| s.participants.push(p));
            }
        }
        let early = self
            .with_live(|l| {
                (l.call == call && account == me)
                    .then(|| l.early_takeover.remove(identity))
                    .flatten()
            })
            .flatten();
        if let Some(payload) = early {
            self.taken_over(call, identity, &payload);
        }
        let send = self
            .with_live(|l| {
                let take = l.call == call
                    && account == me
                    && !l.took_over
                    && l.switch.as_ref().is_some_and(|w| w.from == device);
                l.took_over |= take;
                take.then(|| (l.room.clone(), l.link.as_ref().map(|k| k.root.clone())))
            })
            .flatten();
        let Some((Some(room), sealed_under)) = send else {
            return;
        };
        let name = self.own_name();
        let payload = match sealed_under {
            Some(link_root) => match seal_link_data(&link_root, name.as_bytes()) {
                Ok(p) => p,
                Err(_) => return,
            },
            None => name.into_bytes(),
        };
        let to = identity.to_owned();
        self.inner.handle.spawn(async move {
            let _ = room.send_data(TAKEOVER_TOPIC, payload, Some(to)).await;
        });
    }

    /// A participant left: a hidden one goes quietly; a shown one's hidden twin (another of
    /// that person's devices, carrying the call on) takes its place.
    fn left(&self, call: [u8; 16], identity: &str) {
        // A device that comes back (its identity is the same in the same room) is greeted and
        // checked again.
        self.with_live(|l| {
            if l.call == call {
                l.greeted.remove(identity);
                l.known.remove(identity);
                l.early_takeover.remove(identity);
            }
        });
        if self
            .with_live(|l| l.hidden.remove(identity))
            .flatten()
            .is_some()
        {
            return;
        }
        let me = self.inner.me;
        let account = self
            .inner
            .state
            .get()
            .filter(|s| s.id == call)
            .and_then(|s| {
                s.participants
                    .iter()
                    .find(|p| p.identity == identity)
                    .and_then(|p| p.account)
            });
        let twin = account.filter(|a| *a != me).and_then(|a| {
            self.with_live(|l| {
                let k = l
                    .hidden
                    .iter()
                    .find(|(_, p)| p.account == Some(a))
                    .map(|(k, _)| k.clone())?;
                l.hidden.remove(&k)
            })
            .flatten()
        });
        self.update(&call, |s| {
            let at = s.participants.iter().position(|p| p.identity == identity);
            match (at, twin) {
                (Some(i), Some(p)) => {
                    if let Some(slot) = s.participants.get_mut(i) {
                        *slot = p;
                    }
                }
                (Some(i), None) => {
                    s.participants.remove(i);
                }
                (None, Some(p)) => s.participants.push(p),
                (None, None) => {}
            }
        });
    }

    /// Another of this account's devices says it carries the call on: this one leaves by
    /// itself, saying where it went. Only a participant proven to be this account's counts.
    fn taken_over(&self, call: [u8; 16], identity: &str, payload: &[u8]) {
        let me = self.inner.me;
        let own = self
            .with_live(|l| {
                l.call == call
                    && (l.known.get(identity) == Some(&me)
                        || l.hidden
                            .get(identity)
                            .is_some_and(|p| p.account == Some(me)))
            })
            .unwrap_or(false);
        if !own {
            // Perhaps before its hello checked out: kept until it does (one per identity).
            self.with_live(|l| {
                if l.call == call && l.early_takeover.len() < 8 {
                    l.early_takeover
                        .insert(identity.to_owned(), payload.to_vec());
                }
            });
            return;
        }
        let name = songbird_app_core::calls::bounded_name(&String::from_utf8_lossy(payload));
        self.update(&call, |s| s.elsewhere = Some(name));
        self.end(&call, EndReason::Moved, false);
    }

    /// The name one of this account's devices last gave itself in a call note, if one did
    /// while this device ran (kept in memory only).
    /// Keeps the name another of this account's devices gave itself, here and in the
    /// store, so "Move to…" and the history name it before it has been in a call.
    pub(crate) async fn remember_name(&self, device: [u8; 16], name: &str) {
        let name = songbird_app_core::calls::bounded_name(name);
        if name.is_empty() || device == self.inner.device {
            return;
        }
        let changed = self
            .inner
            .names
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(device, name.clone())
            .as_ref()
            != Some(&name);
        if changed {
            let key = crate::wire::hex(&device);
            let _ = self
                .inner
                .actor
                .with(move |m| {
                    let mut heard: HashMap<String, String> =
                        crate::kv::get_or_default(&m.store, crate::kv::key::HEARD_NAMES);
                    heard.insert(key, name);
                    crate::kv::put(&m.store, crate::kv::key::HEARD_NAMES, &heard)
                })
                .await;
        }
    }

    /// Loads the names this account's devices gave themselves (`remember_name`).
    pub(crate) async fn load_names(&self) {
        let heard: HashMap<String, String> = self
            .inner
            .actor
            .with(|m| crate::kv::get_or_default(&m.store, crate::kv::key::HEARD_NAMES))
            .await
            .unwrap_or_default();
        let mut names = self
            .inner
            .names
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for (k, v) in heard {
            if let Some(d) = crate::wire::unhex_array::<16>(&k) {
                names.entry(d).or_insert(v);
            }
        }
    }

    /// Tells this account's other devices what this one calls itself: when it
    /// changed since it was last told, or (`again`) because the device list changed. Tried
    /// again a few times when it doesn't go (a device just linked may not be listed yet).
    pub(crate) async fn share_name(&self, again: bool) {
        let name = self.own_name();
        if name.is_empty() {
            return;
        }
        for wait in [0u64, 10, 60, 300] {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            if self.own_name() != name {
                return;
            }
            let told = self
                .inner
                .actor
                .with(|m| crate::kv::get::<String>(&m.store, crate::kv::key::NAME_TOLD))
                .await
                .ok()
                .flatten();
            if !again && told.as_deref() == Some(name.as_str()) {
                return;
            }
            let n = name.clone();
            let sent = self
                .inner
                .actor
                .run(move |m| Box::pin(async move { m.send_device_name(&n).await }))
                .await;
            if matches!(sent, Ok(Ok(()))) {
                let n = name.clone();
                let _ = self
                    .inner
                    .actor
                    .with(move |m| crate::kv::put(&m.store, crate::kv::key::NAME_TOLD, &n))
                    .await;
                return;
            }
        }
    }

    pub(crate) fn heard_name(&self, device: [u8; 16]) -> Option<String> {
        self.inner
            .names
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&device)
            .cloned()
            .filter(|n| !n.is_empty())
    }

    /// How this device names one of the account's devices: its own label for it, else the
    /// name it gave itself.
    pub(crate) async fn device_label(&self, device: [u8; 16], given: &str) -> String {
        let key = crate::wire::hex(&device);
        let names: HashMap<String, String> = self
            .inner
            .actor
            .with(|m| crate::kv::get_or_default(&m.store, crate::kv::key::DEVICE_NAMES))
            .await
            .unwrap_or_default();
        let given = songbird_app_core::calls::bounded_name(given);
        if !given.is_empty() {
            self.remember_name(device, &given).await;
        }
        let heard = self
            .inner
            .names
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        names
            .get(&key)
            .cloned()
            .or_else(|| (!given.is_empty()).then_some(given))
            .or_else(|| heard.get(&device).cloned())
            .unwrap_or_default()
    }

    /// A note from another of this account's devices: a call goes on there (kept in memory
    /// while it's heard again), it ended there, or it asks this device to pick it up.
    pub async fn on_call_live(&self, device: [u8; 16], note: CallNote) {
        if device == self.inner.device {
            return;
        }
        let name = self.device_label(device, &note.device_name).await;
        let now = tokio::time::Instant::now();
        let ended = note.ended;
        {
            let mut heard = self
                .inner
                .heard
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if ended {
                heard.remove(&(note.call, device));
            } else {
                let asked = note.move_to == Some(self.inner.device);
                let key = (note.call, device);
                let h = heard.entry(key).or_insert_with(|| Heard {
                    note: note.clone(),
                    name: name.clone(),
                    at: now,
                    asked_until: None,
                });
                h.note = note;
                h.name = name;
                h.at = now;
                if asked {
                    h.asked_until = Some(now + ASK_LASTS);
                }
            }
            heard.retain(|_, h| now.duration_since(h.at) < NOTE_LASTS);
        }
        self.refresh_elsewhere();
        if !ended {
            // What it shows changes when the ask runs out and when the note gets old.
            let this = self.clone();
            self.inner.handle.spawn(async move {
                tokio::time::sleep(ASK_LASTS).await;
                this.refresh_elsewhere();
                tokio::time::sleep(NOTE_LASTS.saturating_sub(ASK_LASTS)).await;
                this.refresh_elsewhere();
            });
        }
    }

    /// Shows the newest call heard of, unless this device has a call of its own.
    fn refresh_elsewhere(&self) {
        let here = self.with_live(|l| l.call);
        let now = tokio::time::Instant::now();
        let shown = if here.is_some() {
            None
        } else {
            let heard = self
                .inner
                .heard
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            heard
                .iter()
                .filter(|(_, h)| now.duration_since(h.at) < NOTE_LASTS && h.note.kind.is_some())
                .max_by_key(|(_, h)| h.at)
                .map(|((call, device), h)| {
                    let (peer, group, link_name) = match &h.note.kind {
                        Some(NoteCall::OneToOne { peer, .. }) => (Some(*peer), None, None),
                        Some(NoteCall::Group(g)) => (None, Some(*g), None),
                        Some(NoteCall::Link { name, .. }) => (None, None, Some(name.clone())),
                        None => (None, None, None),
                    };
                    LiveElsewhere {
                        call: *call,
                        device: *device,
                        device_name: h.name.clone(),
                        peer,
                        group,
                        link_name,
                        video: h.note.video,
                        since_ms: h.note.since_ms,
                        asked: h.asked_until.is_some_and(|t| t > now),
                    }
                })
        };
        self.inner.elsewhere.update(|v| {
            if *v == shown {
                false
            } else {
                v.clone_from(&shown);
                true
            }
        });
    }

    /// Forgets every note about `call` (it's over).
    fn forget(&self, call: &[u8; 16]) {
        self.inner
            .heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(c, _), _| c != call);
        self.refresh_elsewhere();
    }

    /// Stops ringing for a "Move to…" here (the bar stays).
    pub fn dismiss_ask(&self) {
        self.inner
            .heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values_mut()
            .for_each(|h| h.asked_until = None);
        self.refresh_elsewhere();
    }

    /// Carries on here the call going on on another of this account's devices (the one shown):
    /// this device joins the same room with its own keys and proves itself with its own hello;
    /// once in, it tells that device, which leaves by itself. The other person hears no gap and
    /// sees no one new. `card_name` is the name a call link's card gives.
    ///
    /// # Errors
    /// [`CallError::NoCall`] when nothing is shown (or the call is over), else as
    /// [`Calls::start`].
    #[allow(
        clippy::too_many_lines,
        reason = "one switch's set-up, in the order it happens, for each kind of call"
    )]
    pub async fn switch_here(&self, card_name: String) -> Result<[u8; 16], CallError> {
        if self.inner.media.is_none() {
            return Err(CallError::NoMedia);
        }
        let shown = self.inner.elsewhere.get().ok_or(CallError::NoCall)?;
        let note = self
            .inner
            .heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(shown.call, shown.device))
            .map(|h| h.note.clone())
            .ok_or(CallError::NoCall)?;
        let kind = note.kind.clone().ok_or(CallError::NoCall)?;
        let call = note.call;
        let switch = Switch {
            from: shown.device,
            since_ms: note.since_ms,
        };
        let (peer, group) = match kind {
            NoteCall::Link {
                root,
                admin,
                name,
                lobby,
                expires_ms,
            } => {
                // The link this account made goes on being run from here: its lobby too.
                if let Some(admin) = admin {
                    let link = songbird_app_core::store::StoredCallLink {
                        root: root.clone(),
                        admin,
                        name,
                        video: note.video,
                        lobby,
                        expires_ms,
                    };
                    let _ = self
                        .inner
                        .actor
                        .with(move |m| m.store.put_call_link(&link))
                        .await;
                }
                return self
                    .join_link_as(*root, card_name, Some((switch, shown.device_name)))
                    .await;
            }
            NoteCall::OneToOne { peer, .. } => (Some(peer), None),
            NoteCall::Group(g) => (None, Some(g)),
        };
        let mut live = Self::new_live(call, peer, group);
        live.switch = Some(switch);
        self.claim(
            live,
            CallState {
                id: call,
                peer,
                group,
                video: note.video,
                phase: CallPhase::Connecting,
                code: None,
                muted: false,
                reconnecting: false,
                hand: false,
                participants: Vec::new(),
                link: None,
                low_data: self.low_data(),
                outgoing: note.outgoing,
                since_ms: (note.since_ms != 0).then_some(note.since_ms),
                elsewhere: None,
                moving_to: None,
                carried_from: Some(shown.device_name),
            },
        )?;
        let set_up = self
            .inner
            .actor
            .run(move |m| {
                Box::pin(async move {
                    let ticket = m.call_ticket(&call, group.as_ref()).await?;
                    let keys = match kind {
                        NoteCall::OneToOne { secret, .. } => Keys::OneToOne { call, secret },
                        NoteCall::Group(gid) => {
                            let (secret, epoch) = m.group_call_secret(&gid, &call)?;
                            Keys::Group { secret, epoch }
                        }
                        NoteCall::Link { .. } => return Err(CallError::NoCall),
                    };
                    let hello = m.call_hello(&call, &ticket.identity)?;
                    Ok::<_, CallError>((ticket, keys, hello))
                })
            })
            .await
            .map_err(CallError::from)
            .and_then(|r| r);
        let (ticket, keys, hello) = match set_up {
            Ok(x) => x,
            Err(e) => {
                log::info!("a call couldn't be carried on here: {e}");
                if matches!(e, CallError::Core(songbird_app_core::Error::Server(404))) {
                    // The server has no such call any more: it's over.
                    self.forget(&call);
                }
                self.end(&call, EndReason::Failed, false);
                return Err(e);
            }
        };
        let code = keys.code();
        let keys = Arc::new(Mutex::new(keys));
        self.with_live(|l| l.keys = Some(Arc::clone(&keys)));
        self.update(&call, |s| s.code = code);
        self.join(call, ticket, &keys, Some(hello), group.is_some())
            .await;
        Ok(call)
    }

    /// "Move to…": asks another of this account's devices to pick up the call going on here.
    /// It rings softly there ("Continue the call from …"); picking it up carries it on as
    /// [`Calls::switch_here`] does.
    ///
    /// # Errors
    /// [`CallError::NoCall`] without a connected call (or for this device), else app-core's.
    pub async fn move_to(&self, device: [u8; 16]) -> Result<(), CallError> {
        let state = self
            .inner
            .state
            .get()
            .filter(|s| s.phase == CallPhase::Connected)
            .ok_or(CallError::NoCall)?;
        if device == self.inner.device {
            return Err(CallError::NoCall);
        }
        let call = state.id;
        let note = self
            .note(call, Some(device))
            .await
            .ok_or(CallError::NoCall)?;
        self.inner
            .actor
            .run(move |m| Box::pin(async move { m.send_call_live(&note).await }))
            .await??;
        let label = self.device_label(device, "").await;
        self.update(&call, |s| s.moving_to = Some(label.clone()));
        let this = self.clone();
        self.inner.handle.spawn(async move {
            tokio::time::sleep(ASK_LASTS).await;
            this.update(&call, |s| {
                if s.moving_to.as_ref() == Some(&label) {
                    s.moving_to = None;
                }
            });
        });
        Ok(())
    }

    // ------------------------------------------------------------------ ending

    /// Ends `call` with `reason`. `by_user`: this device ended it, so a 1:1 call's other side
    /// is told (a hang-up, or a decline while ringing here), and a group ring nobody answered
    /// stops. The microphone goes quiet before the room is left. Idempotent.
    fn end(&self, call: &[u8; 16], reason: EndReason, by_user: bool) {
        let live = {
            let mut slot = self
                .inner
                .live
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            slot.finish(call, std::time::Instant::now())
        };
        let Some(live) = live else {
            return;
        };
        self.inner.state.update(|s| match s {
            Some(s) if s.id == *call => {
                s.phase = CallPhase::Ended(reason);
                s.reconnecting = false;
                true
            }
            _ => false,
        });
        if let Some(room) = &live.room {
            room.set_muted(true);
        }
        let (peer, group, call) = (live.peer, live.group, live.call);
        // A call this device was in is over everywhere, unless it went on elsewhere.
        if (live.announced && reason != EndReason::Moved) || reason == EndReason::Failed {
            self.inner
                .heard
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .retain(|(c, _), _| *c != call);
        }
        if live.announced {
            // This account's other devices stop offering it from here.
            let note = CallNote {
                call,
                video: false,
                kind: None,
                device_name: self.own_name(),
                ended: true,
                move_to: None,
                since_ms: 0,
                outgoing: false,
            };
            let actor = self.inner.actor.clone();
            self.inner.handle.spawn(async move {
                let _ = actor
                    .run(move |m| Box::pin(async move { m.send_call_live(&note).await }))
                    .await;
            });
        }
        self.refresh_elsewhere();
        let tell = by_user && peer.is_some();
        let cancel_ring = by_user && live.rang && !live.others;
        let actor = self.inner.actor.clone();
        let room = live.room;
        let traffic = Arc::clone(&self.inner.traffic);
        self.inner.handle.spawn(async move {
            if tell && let Some(peer) = peer {
                let _ = actor
                    .run(move |m| {
                        Box::pin(async move {
                            match reason {
                                EndReason::Declined => m.decline_call(&peer, &call).await,
                                _ => m.hang_up(&peer, &call).await,
                            }
                        })
                    })
                    .await;
            }
            if cancel_ring && let Some(gid) = group {
                let _ = actor
                    .run(move |m| Box::pin(async move { m.cancel_group_ring(&gid, &call).await }))
                    .await;
            }
            if let Some(room) = room {
                let (sent, received) = room.close().await;
                traffic.count(
                    crate::usage::Lane::Calls,
                    usize::try_from(sent).unwrap_or(usize::MAX),
                    usize::try_from(received).unwrap_or(usize::MAX),
                );
            }
        });
    }

    /// Ends whatever call goes on (the core is stopping).
    pub fn stop(&self) {
        if let Some(state) = self.inner.state.get() {
            self.end(&state.id, EndReason::Hangup, true);
        }
    }
}

/// A link's join refusals, as the screens tell them.
fn link_error(e: songbird_app_core::Error) -> CallError {
    match e {
        songbird_app_core::Error::Server(404) => CallError::LinkGone,
        songbird_app_core::Error::Server(409) => CallError::LobbyFull,
        e => CallError::Core(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_group_offer_cannot_reclaim_a_finished_room() {
        let now = std::time::Instant::now();
        let group = [1; 16];
        let call = [2; 16];
        let mut slot = CallSlot::default();
        let live = |id| Calls::new_live(id, None, Some(group));
        slot.claim(live(call), now).unwrap();
        assert!(slot.finish(&[3; 16], now).is_none());
        assert!(slot.finish(&call, now).is_some());
        // Both starters signed an offer. The peer's copy can arrive
        // after the room closed, while its ring deadline is still valid.
        let mut offer = live(call);
        offer.ringer = Some([4; 16]);
        assert!(slot.claim(offer, now).is_err());
        slot.claim(live([3; 16]), now).unwrap();
        assert!(slot.finish(&[3; 16], now).is_some());
        let mut other = Calls::new_live(call, None, Some([5; 16]));
        other.ringer = Some([4; 16]);
        slot.claim(other, now).unwrap();
        slot.finish(&call, now).unwrap();
        let mut later = live(call);
        later.ringer = Some([4; 16]);
        slot.claim(later, now + Duration::from_millis(RING_MS))
            .unwrap();
    }

    #[test]
    fn both_sides_of_a_one_to_one_call_derive_the_same_keys_and_code() {
        let call = [3u8; 16];
        let secret = Zeroizing::new([9u8; 32]);
        let a = Keys::OneToOne {
            call,
            secret: secret.clone(),
        };
        let b = Keys::OneToOne { call, secret };
        assert_eq!(a.code(), b.code());
        assert!(a.code().is_some());
        let (ia, ka) = a.key_of("alice").unwrap();
        let (ib, kb) = b.key_of("alice").unwrap();
        assert_eq!((ia, *ka), (ib, *kb));
        assert_ne!(
            *a.key_of("bob").unwrap().1,
            *ka,
            "each sender has its own key"
        );
    }

    #[test]
    fn a_group_epoch_moves_the_key_index_and_its_secret_the_code() {
        let e1 = Keys::Group {
            secret: Zeroizing::new([5u8; 32]),
            epoch: 1,
        };
        // A commit exports a new secret at the next epoch.
        let e2 = Keys::Group {
            secret: Zeroizing::new([6u8; 32]),
            epoch: 2,
        };
        assert_ne!(e1.code(), e2.code());
        assert_ne!(e1.key_of("a").unwrap().0, e2.key_of("a").unwrap().0);
    }
}
