//! The core for SwiftUI and Compose (D-0190): `songbird-session` through BoltFFI, chosen by
//! benchmark on the iPhone (D-0191). Desktop uses `songbird-session` directly.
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
//! path (PHX-M0). Each export calls the core and converts types; [`media`] is the call media.
#![allow(
    unsafe_code,
    reason = "BoltFFI's #[export] and #[data] expand to the extern \"C\" ABI; no hand-written unsafe code is here"
)]

pub mod media;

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

use crate::media::{AudioInput, LiveKitMedia};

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
    /// Calls can be joined in this process (the app); `false` without a screen (the
    /// notification extension), where calls ring but aren't joined.
    pub media: bool,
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
    /// An argument isn't valid (an id that isn't 16 bytes).
    InvalidArgument { reason: String },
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
            Self::InvalidArgument { reason } => write!(f, "invalid argument: {reason}"),
            Self::Failed { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for CoreFailure {}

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
                CallError::Core(songbird_session::MessengerError::Network) => Self::Network,
                CallError::Stopped(_) => Self::NotReady,
                other @ CallError::Core(_) => Self::Failed {
                    reason: other.to_string(),
                },
            },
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

/// A chat in the list.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSummary {
    /// The chat: the other account for 1:1, the group for groups (16 bytes).
    pub id: Vec<u8>,
    /// A group.
    pub group: bool,
    /// The last message's time (ms).
    pub last_ms: u64,
    /// The last message's preview.
    pub preview: String,
    /// Unread messages.
    pub unread: u32,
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
        }
    }
}

/// Where a call is.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallStage {
    /// Calling out.
    Ringing,
    /// Ringing here.
    Incoming,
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
            CallPhase::Ringing => Self::Ringing,
            CallPhase::Incoming => Self::Incoming,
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
    /// Their account (16 bytes), once their hello checked out.
    pub account: Option<Vec<u8>>,
    /// Their media decrypts.
    pub decrypting: bool,
    /// Their microphone is muted.
    pub muted: bool,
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
    /// Who else is in the room.
    pub participants: Vec<CallParticipant>,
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
            participants: c
                .participants
                .into_iter()
                .map(|p| CallParticipant {
                    identity: p.identity,
                    account: p.account.map(|a| a.to_vec()),
                    decrypting: p.decrypting,
                    muted: p.muted,
                })
                .collect(),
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
    /// Someone started or stopped typing.
    Typing { account: Vec<u8>, started: bool },
    /// A chat changed otherwise (a reaction, an edit, a group's title): read it again.
    ChatChanged { chat: Vec<u8> },
    /// Something else changed: read the chats again.
    Changed,
    /// This device's keys are on the server: others can write to it.
    Published,
    /// The reader fell behind and missed events: read the chats again.
    Lagged,
}

impl From<songbird_session::CoreEvent> for CoreEvent {
    fn from(e: songbird_session::CoreEvent) -> Self {
        use songbird_session::CoreEvent as E;
        let chat = |c: [u8; 16]| Self::ChatChanged { chat: c.to_vec() };
        match e {
            E::Published => Self::Published,
            E::Received(r) => match r {
                Received::Message(m) => Self::Message { message: m.into() },
                Received::Status { id, status } => Self::Status {
                    id: id.to_vec(),
                    status: status.into(),
                },
                Received::Typing { account, started } => Self::Typing {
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
                Received::TimerChanged { chat: c, .. } | Received::Pinned { chat: c, .. } => {
                    chat(c)
                }
                Received::Nudge { account } | Received::RequestAnswered { account, .. } => {
                    chat(account)
                }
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyAnswer {
    /// The key, or empty.
    pub key: Vec<u8>,
    /// Why there is no key; empty with a key.
    pub reason: String,
}

/// The app's [`PlatformHost`] as the core's [`Platform`].
struct Host(Arc<dyn PlatformHost>);

impl Platform for Host {
    fn vault_key(&self) -> Result<VaultKey, PlatformError> {
        let answer = self.0.vault_key();
        if answer.key.is_empty() {
            return Err(PlatformError::Unavailable(answer.reason));
        }
        let len = answer.key.len();
        let key: [u8; 32] = answer
            .key
            .try_into()
            .map_err(|_| PlatformError::Refused(format!("a vault key of {len} bytes, not 32")))?;
        Ok(VaultKey::new(key))
    }
}

// ---------------------------------------------------------------------- the core

/// Set while a core runs: there is one per process.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// How many items a stream holds for a slow reader. A state stream's feeder waits rather than
/// drop one (BoltFFI's buffer refuses when full); the newest state is what a screen wants.
const STREAM_BUFFER: usize = 64;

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
    events: Arc<EventSubscription<CoreEvent>>,
}

impl std::fmt::Debug for SongbirdCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SongbirdCore")
            .field("state", &self.state())
            .finish_non_exhaustive()
    }
}

impl SongbirdCore {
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
    /// Starts the core over the app's `platform` with `config`. It returns at once, in
    /// `Starting`; the vault key is asked for, and the vault and the account opened, on the
    /// core's threads.
    ///
    /// # Errors
    /// [`StartFailure`].
    pub fn start(
        platform: Arc<dyn PlatformHost>,
        config: CoreConfig,
    ) -> Result<SongbirdCore, StartFailure> {
        if RUNNING.swap(true, Ordering::SeqCst) {
            return Err(StartFailure::AlreadyRunning);
        }
        let media = config.media.then(|| {
            let m: Arc<dyn songbird_session::CallMedia> =
                Arc::new(LiveKitMedia::new(AudioInput::Microphone));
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
                },
                media,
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
            events: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            core: Mutex::new(None),
        };
        feed(
            &core,
            core.lifecycle().changes(),
            &this.states,
            CoreState::from,
        );
        feed(&core, core.account().changes(), &this.accounts, |a| {
            AccountUpdate {
                account: a.map(AccountInfo::from),
            }
        });
        feed(&core, core.link().changes(), &this.links, LinkState::from);
        feed(&core, core.call().changes(), &this.calls, |c| CallUpdate {
            call: c.map(CallInfo::from),
        });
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

    /// Sends a text to an account: the message's id (16 bytes). Without a connection it waits
    /// in the outbox and goes once connected.
    pub async fn send_text(&self, to: Vec<u8>, text: String) -> Result<Vec<u8>, CoreFailure> {
        let to = id16(&to, "the recipient")?;
        self.on_core(move |core| async move { core.send_text(to, text).await })
            .await
            .map(|id| id.to_vec())
    }

    /// The chats, most recent first.
    pub async fn chats(&self) -> Result<Vec<ChatSummary>, CoreFailure> {
        let chats = self
            .on_core(|core| async move { core.chats().await })
            .await?;
        Ok(chats
            .into_iter()
            .map(|c| ChatSummary {
                id: c.id.to_vec(),
                group: c.group,
                last_ms: c.last_ms,
                preview: c.preview,
                unread: c.unread,
            })
            .collect())
    }

    /// A chat's messages sent before `before_ms` (all when none), newest first, at most
    /// `limit`.
    pub async fn messages(
        &self,
        chat: Vec<u8>,
        before_ms: Option<u64>,
        limit: u32,
    ) -> Result<Vec<Message>, CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        let rows = self
            .on_core(move |core| async move { core.messages(chat, before_ms, limit).await })
            .await?;
        Ok(rows.into_iter().map(Message::from).collect())
    }

    /// Marks a chat read; its senders get read receipts.
    pub async fn mark_read(&self, chat: Vec<u8>) -> Result<(), CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(move |core| async move { core.mark_read(chat).await })
            .await
    }

    /// Whether an account's chat is a message request.
    pub async fn is_request(&self, account: Vec<u8>) -> Result<bool, CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.is_request(account).await })
            .await
    }

    /// Accepts a message request: they write as a contact, and their calls ring.
    pub async fn accept_request(&self, account: Vec<u8>) -> Result<(), CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.accept_request(account).await })
            .await
    }

    /// Calls an account: the call's id (16 bytes).
    pub async fn start_call(&self, peer: Vec<u8>, video: bool) -> Result<Vec<u8>, CoreFailure> {
        let peer = id16(&peer, "the account")?;
        self.on_core(move |core| async move { core.start_call(peer, video).await })
            .await
            .map(|id| id.to_vec())
    }

    /// Answers the call ringing here.
    pub async fn answer_call(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.answer_call().await })
            .await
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

    /// Makes the delivery connection again (the network came back, or the user asked).
    pub fn reconnect(&self) -> Result<(), CoreFailure> {
        Ok(self.core()?.reconnect()?)
    }

    /// Stops the core. A new one can be started afterwards.
    pub fn stop(&self) {
        let core = self
            .core
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(core) = core {
            // Commands still running hold the core; the last of them drops it (which stops it
            // too, in the background).
            if let Ok(core) = Arc::try_unwrap(core) {
                core.stop();
            }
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

#[cfg(test)]
mod tests {
    use super::*;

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
            media: false,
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
        core.stop();
        assert_eq!(core.state(), CoreState::Stopped);
        let mut seen = Vec::new();
        while let Some(state) = core.states.pop_event() {
            seen.push(state);
        }
        assert_eq!(seen.first(), Some(&CoreState::Starting));
        assert!(seen.contains(&CoreState::Ready), "{seen:?}");
        assert_eq!(seen.last(), Some(&CoreState::Stopped));
        assert_eq!(
            core.accounts.pop_event(),
            Some(AccountUpdate { account: None })
        );
        // Stopped, the process can start a core again.
        let again = SongbirdCore::start(answer(vec![3; 32], ""), config(dir.path())).unwrap();
        again.stop();
    }
}
