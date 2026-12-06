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
//!   with it.
//!
//! Media sits behind [`CallMedia`]: the app's LiveKit (`apps/calls-media`, through
//! `songbird-ffi`), or nothing in a process without a screen (the notification extension), where
//! calls ring but can't be joined.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use songbird_app_core::calls::{HELLO_TOPIC, RING_MS, Signal, Ticket};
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
    /// Leaves the room.
    fn close(&self) -> BoxFuture<'static, ()>;
}

/// The media layer: joins rooms.
pub trait CallMedia: Send + Sync + 'static {
    /// Joins `url`'s room with `token` as `identity`, every participant's media encrypted with
    /// the keys from `keys`, sending this device's audio.
    #[allow(clippy::type_complexity, reason = "a future of a room and its events")]
    fn join(
        &self,
        url: String,
        token: String,
        identity: String,
        keys: KeySource,
    ) -> BoxFuture<'static, Result<(Arc<dyn Room>, UnboundedReceiver<RoomEvent>), MediaError>>;
}

/// Where a call is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallPhase {
    /// Calling out: the other side's devices ring.
    Ringing,
    /// Ringing here.
    Incoming,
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
}

/// A participant of the call going on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Participant {
    /// Their participant identity in the room.
    pub identity: String,
    /// The account behind it, once their hello checked out.
    pub account: Option<[u8; 16]>,
    /// Their media decrypts.
    pub decrypting: bool,
    /// Their microphone is muted.
    pub muted: bool,
}

/// The call this core has, as the app shows it.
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
    /// Who is in the room besides this device.
    pub participants: Vec<Participant>,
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
}

impl Keys {
    fn epoch(&self) -> Option<EpochSecret> {
        match self {
            Self::OneToOne { call, secret } => EpochSecret::one_to_one(call, secret).ok(),
            Self::Group { secret, epoch } => Some(EpochSecret::group(**secret, *epoch)),
        }
    }

    fn code(&self) -> Option<[u8; 4]> {
        self.epoch().map(|e| e.verification_code())
    }

    fn key_of(&self, identity: &str) -> Option<(u32, Zeroizing<[u8; 32]>)> {
        let e = self.epoch()?;
        Some((e.key_index(), e.sender_key(identity.as_bytes()).ok()?))
    }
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
}

struct Inner {
    actor: Actor,
    media: Option<Arc<dyn CallMedia>>,
    handle: Handle,
    me: [u8; 16],
    state: Arc<Observable<Option<CallState>>>,
    live: Mutex<Option<Live>>,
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

impl Calls {
    /// The controller for account `me`, over `actor`, joining rooms through `media` (`None`
    /// without a screen), with its timers on `handle`, showing the call in `state`.
    #[must_use]
    pub fn new(
        actor: Actor,
        media: Option<Arc<dyn CallMedia>>,
        handle: Handle,
        me: [u8; 16],
        state: Arc<Observable<Option<CallState>>>,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                actor,
                media,
                handle,
                me,
                state,
                live: Mutex::new(None),
            }),
        }
    }

    /// The call, now and from now on (`None` before the first; an ended call stays until the
    /// next one).
    #[must_use]
    pub fn state(&self) -> &Observable<Option<CallState>> {
        &self.inner.state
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
                    CallPhase::Ringing
                } else {
                    CallPhase::Connecting
                },
                code: None,
                muted: false,
                reconnecting: false,
                participants: Vec::new(),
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
                true
            }
            _ => false,
        });
        if peer.is_some() {
            self.ring_out(call);
        }
        self.join(call, ticket, &keys, hello, group.is_some()).await;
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
            participants: Vec::new(),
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
        self.join(call, ticket, &keys, hello, group.is_some()).await;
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
            CallPhase::Ringing => EndReason::NoAnswer,
            CallPhase::Connecting | CallPhase::Connected => EndReason::Hangup,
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

    /// Joins `ticket`'s room with the call's keys, says hello and follows the room.
    /// `open`: the call counts as connected once in the room (groups).
    async fn join(
        &self,
        call: [u8; 16],
        ticket: Ticket,
        keys: &Arc<Mutex<Keys>>,
        hello: Vec<u8>,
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
        let joined = media.join(url, token, identity, key_source(keys)).await;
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
        let r = Arc::clone(&room);
        self.inner.handle.spawn(async move {
            let _ = r.send_data(HELLO_TOPIC, hello, None).await;
        });
        if open {
            self.update(&call, |s| s.phase = CallPhase::Connected);
        }
        let this = self.clone();
        self.inner.handle.spawn(async move {
            this.follow(call, events).await;
        });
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
                            decrypting: true,
                            muted: true,
                        });
                    }
                    s.phase = CallPhase::Connected;
                });
                self.with_live(|l| l.others = true);
                self.greet(call, identity, false).await;
            }
            RoomEvent::Left(identity) => {
                self.update(&call, |s| s.participants.retain(|p| p.identity != identity));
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
                if topic == HELLO_TOPIC {
                    self.check_hello(call, identity, payload).await;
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
                room.close().await;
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
