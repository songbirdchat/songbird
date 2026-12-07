//! The call controller (PHX-plan.md): who rings whom, with which keys, and the call's state.
//! Carried over from the NSH app's `backend/calls.rs`, without its UI.
//!
//! app-core decides the protocol (tickets, encrypted signalling, the key schedule; D-0150); this
//! keeps one call at a time and its policy:
//! - an offer rings only from a chat this account accepted (never a stranger's, PROTOCOL §8.5),
//!   or from one of its groups; never from itself, never after its ring ran out;
//! - a second call while one goes on is answered busy;
//! - an unanswered ring ends by itself ([`RING_MS`] calling out, the offer's own time coming in);
//! - in the room, every participant says who they are with a hello signed by their device
//!   identity key, checked against their account's signed device list. In a 1:1 call a hello
//!   from anyone but the person called is ignored;
//! - a group call takes the group's new epoch at every commit, and its verification code moves
//!   with it;
//! - a call link's call (D-0153, PROTOCOL §8.7) has no hello and no shared secret: everyone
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
use songbird_app_core::calls::{HELLO_TOPIC, RING_MS, Signal, Ticket};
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
        encrypt_data: bool,
        low_data: bool,
    ) -> BoxFuture<'static, Result<(Arc<dyn Room>, UnboundedReceiver<RoomEvent>), MediaError>>;
}

/// Where a call is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallPhase {
    /// Calling out: setting the call up and reaching the other side (CL-1).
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

/// What a call link's call keeps (D-0153).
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
struct Live {
    call: [u8; 16],
    peer: Option<[u8; 16]>,
    group: Option<[u8; 16]>,
    /// An offer's secret, until answered (1:1).
    offered: Option<Zeroizing<Vec<u8>>>,
    keys: Option<Arc<Mutex<Keys>>>,
    room: Option<Arc<dyn Room>>,
    muted: bool,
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
}

struct Inner {
    actor: Actor,
    media: Option<Arc<dyn CallMedia>>,
    handle: Handle,
    me: [u8; 16],
    state: Arc<Observable<Option<CallState>>>,
    live: Mutex<Option<Live>>,
    /// Where each call's bytes are counted as it ends (network usage).
    traffic: Arc<crate::usage::Traffic>,
    /// "Use less data for calls", as the settings say now.
    low_data: std::sync::atomic::AtomicBool,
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
    pub fn new(
        actor: Actor,
        media: Option<Arc<dyn CallMedia>>,
        handle: Handle,
        me: [u8; 16],
        state: Arc<Observable<Option<CallState>>>,
        traffic: Arc<crate::usage::Traffic>,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                actor,
                media,
                handle,
                me,
                state,
                live: Mutex::new(None),
                traffic,
                low_data: std::sync::atomic::AtomicBool::new(false),
            }),
        }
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

    fn participant(&self, call: &[u8; 16], identity: &str, f: impl FnOnce(&mut Participant)) {
        self.update(call, |s| {
            if let Some(p) = s.participants.iter_mut().find(|p| p.identity == identity) {
                f(p);
            }
        });
    }

    /// Takes the one call slot for `live`, or says another call goes on.
    fn claim(&self, live: Live, state: CallState) -> Result<(), CallError> {
        let mut slot = self
            .inner
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if slot.is_some() {
            return Err(CallError::Busy);
        }
        *slot = Some(live);
        drop(slot);
        self.inner.state.set(Some(state));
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
            known: HashMap::new(),
            greeted: HashSet::new(),
            ringer: None,
            rang: false,
            others: false,
            link: None,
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
        self.start_any(None, Some(group), video).await
    }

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
            Signal::Answer => {
                let Some(state) = self.inner.state.get().filter(|s| s.id == call) else {
                    return;
                };
                if from == me {
                    // Another of this account's devices answered: stop ringing here.
                    if state.phase == CallPhase::Incoming {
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
        // A supervised child's "calls only from contacts" (D-0166): answered busy.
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
        let answered =
            self.inner
                .actor
                .run(move |m| {
                    Box::pin(async move {
                        let caller = peer.unwrap_or_default();
                        let ticket = m.answer_call(&caller, &call, group.as_ref()).await?;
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
        let Some((call, room)) = self.with_live(|l| {
            l.muted = muted;
            (l.call, l.room.clone())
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
            ..
        } = ticket;
        // A call link's data channel carries only what app-core sealed (D-0153).
        let encrypt_data = self.with_live(|l| l.link.is_none()).unwrap_or(true);
        let low_data = self.low_data();
        self.update(&call, |s| s.low_data = low_data);
        let joined = media
            .join(
                url,
                token,
                identity,
                key_source(keys),
                encrypt_data,
                low_data,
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
        // Everyone already there learns who this device is; newcomers get it as they join.
        if let Some(hello) = hello {
            let r = Arc::clone(&room);
            self.inner.handle.spawn(async move {
                let _ = r.send_data(HELLO_TOPIC, hello, None).await;
            });
        }
        if open {
            self.update(&call, |s| s.phase = CallPhase::Connected);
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
                self.update(&call, |s| {
                    if !s.participants.iter().any(|p| p.identity == identity) {
                        s.participants.push(Participant {
                            identity: identity.clone(),
                            account: None,
                            name: None,
                            decrypting: true,
                            muted: true,
                            hand: false,
                        });
                    }
                    s.phase = CallPhase::Connected;
                });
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
                self.update(&call, |s| s.participants.retain(|p| p.identity != identity));
                if self.with_live(|l| l.link.is_some()).unwrap_or(false) {
                    self.link_left(call, &identity);
                }
                let direct = self.with_live(|l| l.peer.is_some()).unwrap_or(false);
                if direct {
                    // The other person left a 1:1 call.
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

    /// Sends this device's hello to `identity`: once per participant, or (`again`) whether or
    /// not it went before.
    async fn greet(&self, call: [u8; 16], identity: String, again: bool) {
        let Some(room) = self
            .with_live(|l| {
                (l.call == call && (l.greeted.insert(identity.clone()) || again))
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
        let Some(peer) = self.with_live(|l| l.peer) else {
            return;
        };
        let who = identity.clone();
        let account = self
            .inner
            .actor
            .run(move |m| Box::pin(async move { m.verify_hello(&call, &who, &hello).await }))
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
        // The first hello verified from a participant is answered with this device's own, even
        // if one went before: a newcomer's first hello goes before the others hold its key and
        // is dropped undecrypted (found on two iPhones). Each side answers only its first.
        if first {
            self.greet(call, identity, true).await;
        }
    }

    /// A group changed (a commit): a call in it takes the new epoch.
    pub async fn group_changed(&self, gid: [u8; 16]) {
        let Some((call, keys, room)) = self
            .with_live(|l| {
                (l.group == Some(gid))
                    .then(|| Some((l.call, l.keys.clone()?, l.room.clone()?)))
                    .flatten()
            })
            .flatten()
        else {
            return;
        };
        let Ok(Ok((secret, epoch))) = self
            .inner
            .actor
            .with(move |m| m.group_call_secret(&gid, &call))
            .await
        else {
            return;
        };
        let changed = keys.lock().is_ok_and(|mut k| match &mut *k {
            Keys::Group {
                secret: s,
                epoch: e,
            } if *e != epoch => {
                *s = secret;
                *e = epoch;
                true
            }
            _ => false,
        });
        if !changed {
            return;
        }
        let code = keys.lock().ok().and_then(|k| k.code());
        self.update(&call, |s| s.code = code);
        if let Ok(index) = room.install_keys(&key_source(&keys)) {
            self.inner.handle.spawn(async move {
                tokio::time::sleep(EPOCH_SWITCH).await;
                room.send_with(index);
            });
        }
    }

    /// This device left a group (or was removed): a call in it ends.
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
        let Some(call) = self.with_live(|l| l.call) else {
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
        if self.inner.media.is_none() {
            return Err(CallError::NoMedia);
        }
        let pending: [u8; 16] = crate::wire::random();
        self.claim(
            Self::new_live(pending, None, None),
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
            if slot.as_ref().is_some_and(|l| l.call == *call) {
                slot.take()
            } else {
                None
            }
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
