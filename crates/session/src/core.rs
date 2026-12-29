//! The core: one per process, owning the runtime its work runs on, the vault, and (once there
//! is an account) the session: the `Messenger` actor, the delivery connection and the call
//! controller.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use futures_util::future::BoxFuture;
use songbird_app_core::messenger::{Net as _, Received};
use songbird_app_core::session::Local;
use songbird_app_core::store::Store;
use tokio::runtime::{Handle, Runtime};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

use crate::account::{self, RegisterError};
use crate::actor::{Actor, ActorThread, SpawnError, Stopped};
use crate::calls::{CallError, CallMedia, CallState, Calls};
use crate::delivery::{Delivery, Inbox, Link, proxy_route};
use crate::endpoint::{Endpoint, EndpointError};
use crate::http::{Http, http_tls};
use crate::net::{Api, CoreNet, Signer};
use crate::observable::Observable;
use crate::platform::{Platform, PlatformError, VaultKey};
use crate::records::Records;
use crate::vault::{Vault, VaultError};
use crate::views::Views;
use crate::wire;

/// Where the core is in its life.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lifecycle {
    /// Started; opening the vault and the session.
    Starting,
    /// Running (with or without an account: see [`Core::account`]).
    Ready,
    /// The core can't run; the app shows why and can start it again.
    Failed(Failure),
    /// Stopped by the app.
    Stopped,
}

/// Why the core can't run.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// The platform couldn't give the vault key.
    #[error("{0}")]
    Platform(#[from] PlatformError),
    /// The vault couldn't be opened: a different key (`Locked`), damaged, or unreadable.
    #[error("{0}")]
    Vault(#[from] VaultError),
    /// The account's messages couldn't be opened (no detail: it could carry content).
    #[error("the messages on this device couldn't be opened")]
    Store,
    /// The store's lock across processes: another process has it, for longer than a
    /// headless core waits, or it couldn't be taken.
    #[error("{0}")]
    Lock(#[from] crate::storelock::LockError),
}

/// Why the core couldn't start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The operating system refused the core's threads.
    #[error("the core's runtime: {0}")]
    Runtime(#[from] std::io::Error),
    /// The endpoint isn't one this core may use.
    #[error("{0}")]
    Endpoint(#[from] EndpointError),
}

/// Why a command failed.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    /// The core is still starting, or failed.
    #[error("the core isn't ready")]
    NotReady,
    /// There is no account on this device yet.
    #[error("there's no account on this device")]
    NoAccount,
    /// This device already has an account.
    #[error("this device already has an account")]
    Registered,
    /// Creating the account failed.
    #[error("{0}")]
    Register(#[from] RegisterError),
    /// The vault couldn't keep what it must.
    #[error("{0}")]
    Vault(#[from] VaultError),
    /// app-core refused, or the network failed.
    #[error("{0}")]
    Messenger(#[from] songbird_app_core::Error),
    /// A call command failed.
    #[error("{0}")]
    Call(#[from] CallError),
    /// The endpoint isn't one this core may use.
    #[error("{0}")]
    Endpoint(#[from] EndpointError),
    /// The core is stopping.
    #[error("{0}")]
    Stopped(#[from] Stopped),
    /// What was asked isn't allowed (the screens' checks), in words.
    #[error("{0}")]
    Invalid(&'static str),
    /// The server refused, in words the screens show.
    #[error("{0}")]
    Refused(String),
}

/// What a core runs for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    /// The app on a phone. Away from the screen a push wakes it.
    Phone,
    /// The app on a computer. No push ever comes, so while it runs in the background it looks
    /// at its private groups by itself.
    Computer,
    /// One short pass with no screen (iOS's notification extension, or a look at the groups):
    /// it takes what waits, sends its receipts and says the notices, and does nothing else. No
    /// presence, no records sync, no publishing, no scheduled jobs, no downloads, no profile
    /// fetches; it waits only briefly for the store's lock.
    Pass,
}

/// What the app hands the core at start.
#[derive(Clone)]
pub struct Config {
    /// Where the core keeps the vault and the store (the app's private data directory; on iOS
    /// the app group's container, which the notification extension shares).
    pub data_dir: PathBuf,
    /// The backend a new account registers on. An account keeps its own from then on.
    pub endpoint: Endpoint,
    /// Joins call rooms; `None` in a process without a screen.
    pub media: Option<Arc<dyn CallMedia>>,
    /// What this core runs for.
    pub runs: Runs,
    /// Whether it connects as soon as it is open. Without, it does nothing on the network by
    /// itself until [`Core::reconnect`] or [`Core::woken`]: a process the system started only
    /// for [`Core::look`].
    pub connect: bool,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("endpoint", &self.endpoint.api)
            .field("media", &self.media.is_some())
            .field("runs", &self.runs)
            .field("connect", &self.connect)
            .finish_non_exhaustive()
    }
}

/// This device's account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Account {
    /// The account.
    pub id: [u8; 16],
    /// This device.
    pub device: [u8; 16],
}

/// What happened, for screens to follow (state that persists is in the store: read it again
/// when the receiver reports `RecvError::Lagged`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreEvent {
    /// A contact's newly opened profile is now available from `Core::known`.
    ProfileRefreshed([u8; 16]),
    /// app-core received something (never a call signal: those are the call's state).
    Received(Received),
    /// This device's keys and device list are on the server: others can write to it.
    Published,
    /// Something to show as a notification, decided by the notification rules.
    Notice(crate::notify::Notice),
    /// Something about this account's security to show at once (security notices).
    Security(crate::security::SecurityAlert),
    /// A received photo or video downloaded by itself and "Save to photos" is on: the
    /// app adds file `idx` of message (`author`, `id`) to the phone's photo library. Never for a
    /// locked chat or one with disappearing messages.
    SaveToPhotos {
        author: [u8; 16],
        id: [u8; 16],
        idx: u32,
        video: bool,
    },
}

/// The core's vault items.
pub(crate) mod item {
    pub(crate) const ENDPOINT: &str = "endpoint";
    pub(crate) const ACCOUNT: &str = "account";
    pub(crate) const DEVICE: &str = "device";
    /// The account identity key's seed: only on the main phone, which signs the device list.
    pub(crate) const IDENTITY_SEED: &str = "identity_seed";
    /// This device's authentication key's seed.
    pub(crate) const DEVICE_SEED: &str = "device_seed";
    /// A linked device's X25519 identity seed: the key its link request proved, so the key the
    /// device list names is the one its sessions use. The main phone draws one at creation.
    pub(crate) const DEVICE_IDENTITY: &str = "device_identity";
    /// The store's `SQLCipher` key.
    pub(crate) const STORE_KEY: &str = "store_key";
    /// Set once keys, key packages, the device list and the profile were published.
    pub(crate) const PUBLISHED: &str = "published";
    /// Set when the account was recovered here from a backup or a transfer (PROTOCOL §4.11):
    /// it has a profile already, so publishing leaves it alone.
    pub(crate) const RECOVERED: &str = "recovered";
}

/// The store's file in the data directory.
const STORE_FILE: &str = "songbird.db";

/// The account's running parts.
pub(crate) struct Session {
    /// Device-local display hint for first paint. Posting and delivery still check the store.
    pub(crate) stories_enabled: Arc<std::sync::atomic::AtomicBool>,
    pub(crate) actor: Actor,
    thread: Mutex<Option<ActorThread>>,
    pub(crate) delivery: Delivery,
    /// The connection of [`Core::look`], for keys that it lacks. Opening the app closes it
    /// first ([`Shared::ask`]): the server keeps the newer one of a device, for good.
    pub(crate) errand: Delivery,
    pub(crate) calls: Calls,
    /// Signed api calls, off the actor.
    pub(crate) net: CoreNet,
    pub(crate) push_writes: crate::push::PushWrites,
    /// The synced records (settings, chat state, contacts, stars, groups).
    pub(crate) records: Arc<Records>,
}

pub(crate) struct Shared {
    pub(crate) handle: Handle,
    data_dir: PathBuf,
    /// A one-pass core with no screen ([`Runs::Pass`]).
    pub(crate) headless: bool,
    /// The app on a computer ([`Runs::Computer`]).
    pub(crate) computer: bool,
    /// Whether anyone asked for the connection yet ([`Config::connect`]).
    asked: watch::Sender<bool>,
    /// How often it was asked for.
    asks: Mutex<u64>,
    /// The store's lock across processes, from before the vault is read until the core stops;
    /// the actor's thread holds it too, until the store is closed.
    store_lock: Mutex<Option<Arc<crate::storelock::StoreLock>>>,
    /// What a headless core's pass shows, kept from its start (`pass.rs`).
    pub(crate) collected: Option<Arc<crate::pass::Collected>>,
    endpoint: Endpoint,
    media: Option<Arc<dyn CallMedia>>,
    lifecycle: Arc<Observable<Lifecycle>>,
    account: Observable<Option<Account>>,
    pub(crate) link: Arc<Observable<Link>>,
    pub(crate) call: Arc<Observable<Option<CallState>>>,
    /// A call going on on another of this account's devices.
    pub(crate) elsewhere: Arc<Observable<Option<crate::calls::LiveElsewhere>>>,
    /// What this device calls itself, as the app says.
    pub(crate) device_name: Arc<Mutex<String>>,
    pub(crate) events: broadcast::Sender<CoreEvent>,
    vault: Mutex<Option<Arc<Vault>>>,
    session: Mutex<Option<Arc<Session>>>,
    /// One registration (or link) at a time.
    pub(crate) registering: tokio::sync::Mutex<()>,
    /// A link this (new) device is in the middle of.
    pub(crate) linking: tokio::sync::Mutex<Option<crate::link::Linking>>,
    /// What the screens show.
    pub(crate) views: Arc<Views>,
    /// Link previews fetched.
    pub(crate) previews: crate::preview::Cache,
    /// The transfer to a new phone going on (`backup.rs`).
    pub(crate) transfer: Mutex<crate::backup::Transfer>,
    /// The sticker pack being installed, if any: its progress and its Cancel.
    pub(crate) pack_install: Mutex<Option<Arc<songbird_app_core::packs::InstallProgress>>>,
    /// Packs fetched for their sheets.
    pub(crate) pack_previews: crate::sticker_shelf::Previews,
    /// The backup going on, to stop when the platform takes its time away (`backup.rs`).
    pub(crate) backup_run: Mutex<Option<tokio::task::AbortHandle>>,
    /// Bytes this device moved and hasn't kept in the store yet (`usage.rs`).
    pub(crate) traffic: Arc<crate::usage::Traffic>,
    /// Drains the sealed sends' idle connections: when the delivery connection
    /// comes back (the network changed or dropped) and when the app goes away.
    pub(crate) bursts: Arc<crate::http::BurstLifecycle>,
}

/// The core. The app starts one at launch (with PushKit and CallKit on iOS, from the
/// `Application` and the services on Android, at `main` on desktop) and keeps it for the life
/// of the process; a window is never needed.
pub struct Core {
    /// Taken by [`Core::stop`] (any handle may stop the core).
    runtime: Mutex<Option<Runtime>>,
    shared: Arc<Shared>,
    platform: Arc<dyn Platform>,
}

impl fmt::Debug for Core {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Core")
            .field("lifecycle", &self.shared.lifecycle.get())
            .finish_non_exhaustive()
    }
}

/// The core's worker threads: its work is I/O and crypto in bursts, not a server's load.
const WORKERS: usize = 2;
/// How long [`Core::stop`] lets running work finish.
const STOP_GRACE: Duration = Duration::from_secs(2);
/// How long [`Core::stop`] waits for the store to close, after the runtime stopped (the job
/// running then ends at once: its network work went with the runtime).
const CLOSE_WAIT: Duration = Duration::from_secs(3);
/// What [`Core::stop`] lets the connection's clean close take.
const STOP_CLOSE: Duration = Duration::from_secs(1);
/// How long a headless core waits for the store's lock: the app lets go as it's put away, and
/// a pass that finds the app running yields to it.
const HEADLESS_PATIENCE: Duration = Duration::from_secs(3);
/// Events a slow reader may fall behind by before it is told it lagged.
const EVENTS: usize = 256;

impl Core {
    /// Starts the core over `platform` with `config`. It returns at once, in
    /// [`Lifecycle::Starting`]: asking the platform for the vault key (which can wait on the
    /// Keychain before the phone's first unlock), opening the vault and the account's session
    /// run on the core's threads, never the caller's, and end in [`Lifecycle::Ready`] or
    /// [`Lifecycle::Failed`].
    ///
    /// # Errors
    /// [`StartError`]: no threads, or an endpoint this core may not use.
    pub fn start(platform: Arc<dyn Platform>, config: Config) -> Result<Self, StartError> {
        config.endpoint.validate()?;
        crate::crash::install(&config.data_dir);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(WORKERS)
            .thread_name("songbird-core")
            .enable_all()
            .build()?;
        let shared = Arc::new(Shared {
            handle: runtime.handle().clone(),
            data_dir: config.data_dir,
            headless: config.runs == Runs::Pass,
            computer: config.runs == Runs::Computer,
            asked: watch::Sender::new(config.connect),
            asks: Mutex::new(0),
            store_lock: Mutex::new(None),
            collected: (config.runs == Runs::Pass)
                .then(|| Arc::new(crate::pass::Collected::default())),
            endpoint: config.endpoint,
            media: config.media,
            lifecycle: Arc::new(Observable::new(Lifecycle::Starting)),
            account: Observable::new(None),
            link: Arc::new(Observable::new(Link::Off)),
            call: Arc::new(Observable::new(None)),
            elsewhere: Arc::new(Observable::new(None)),
            device_name: Arc::new(Mutex::new(String::new())),
            events: broadcast::channel(EVENTS).0,
            vault: Mutex::new(None),
            session: Mutex::new(None),
            registering: tokio::sync::Mutex::new(()),
            linking: tokio::sync::Mutex::new(None),
            previews: crate::preview::Cache::default(),
            transfer: Mutex::new(crate::backup::Transfer::default()),
            pack_install: Mutex::new(None),
            pack_previews: crate::sticker_shelf::Previews::default(),
            backup_run: Mutex::new(None),
            traffic: Arc::default(),
            bursts: Arc::default(),
            views: Views::new(),
        });
        {
            let shared = Arc::clone(&shared);
            let platform = Arc::clone(&platform);
            runtime.spawn(async move {
                let outcome = open(&shared, platform).await;
                shared.lifecycle.update(|state| {
                    if *state != Lifecycle::Starting {
                        return false; // stopped meanwhile
                    }
                    *state = match outcome {
                        Ok(()) => Lifecycle::Ready,
                        Err(f) => Lifecycle::Failed(f),
                    };
                    true
                });
                // Asked for while the session was being opened.
                if shared.is_asked()
                    && shared.link.get() == Link::Off
                    && let Some(session) = shared.current_session()
                {
                    session.delivery.reconnect();
                }
            });
        }
        Ok(Self {
            runtime: Mutex::new(Some(runtime)),
            shared,
            platform,
        })
    }

    /// Where the core is in its life, now and from now on.
    #[must_use]
    pub fn lifecycle(&self) -> &Observable<Lifecycle> {
        &self.shared.lifecycle
    }

    /// This device's account, now and from now on (`None` until one is registered).
    #[must_use]
    pub fn account(&self) -> &Observable<Option<Account>> {
        &self.shared.account
    }

    /// The delivery connection's state, now and from now on.
    #[must_use]
    pub fn link(&self) -> &Observable<Link> {
        &self.shared.link
    }

    /// The call, now and from now on.
    #[must_use]
    pub fn call(&self) -> &Observable<Option<CallState>> {
        &self.shared.call
    }

    /// What happens from now on.
    #[must_use]
    pub fn events(&self) -> broadcast::Receiver<CoreEvent> {
        self.shared.events.subscribe()
    }

    /// The platform the core was started over.
    #[must_use]
    pub fn platform(&self) -> &Arc<dyn Platform> {
        &self.platform
    }

    /// A handle to the core's runtime, for work started from outside it (after
    /// [`Self::stop`], work spawned on it never runs).
    #[must_use]
    pub fn handle(&self) -> Handle {
        self.shared.handle.clone()
    }

    /// Runs `work` on the core's threads.
    pub fn spawn<F>(&self, work: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.handle().spawn(work)
    }

    /// What the core shares with its tasks.
    pub(crate) fn shared_arc(&self) -> Arc<Shared> {
        Arc::clone(&self.shared)
    }

    pub(crate) fn shared(&self) -> &Shared {
        &self.shared
    }

    /// The account's session, when the core is ready and has one.
    pub(crate) fn session(&self) -> Result<Arc<Session>, CoreError> {
        if self.shared.lifecycle.get() != Lifecycle::Ready {
            return Err(CoreError::NotReady);
        }
        self.shared
            .session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or(CoreError::NoAccount)
    }

    // ------------------------------------------------------------------ the account

    /// Creates an account on the configured endpoint (with `invite` on an invite-only server),
    /// opens its session and publishes its keys, device list and profile. The keys stay on
    /// this device, in the vault.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn register(&self, invite: Option<String>) -> Result<Account, CoreError> {
        let shared = Arc::clone(&self.shared);
        self.handle()
            .spawn(async move { register(&shared, invite).await })
            .await
            .map_err(|_| CoreError::Stopped(Stopped))?
    }

    // ------------------------------------------------------------------ the connection

    /// Makes the delivery connection again (the app's Reconnect, or the network came back). A
    /// core that is still opening connects once it is open.
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn reconnect(&self) -> Result<(), CoreError> {
        self.shared.ask();
        self.session()?.delivery.reconnect();
        Ok(())
    }

    /// A push came while this core runs. It says nothing, so everything is read: the connection
    /// is made again, which also reads the private groups. In front, or during a call that the
    /// connection carries, it is alive and stays: only the groups are read.
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn woken(&self) -> Result<(), CoreError> {
        self.shared.ask();
        let session = self.session()?;
        let alive = self.shared().views.focus.get() || self.shared().call.get().is_some();
        if !alive || session.delivery.link().get() != Link::Connected {
            session.delivery.reconnect();
            return Ok(());
        }
        let views = Arc::clone(&self.shared().views);
        self.handle()
            .spawn(async move { crate::group_wakes::read(&session.actor, &views).await });
        Ok(())
    }

    /// Closes the delivery connection until [`Self::reconnect`]: the app was put away, and the
    /// server should wake this device with a push for what comes meanwhile.
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn go_offline(&self) -> Result<(), CoreError> {
        self.session()?.delivery.go_offline();
        Ok(())
    }

    // ------------------------------------------------------------------ calls

    /// Calls `peer` (1:1); the answer is the call's id.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn start_call(&self, peer: [u8; 16], video: bool) -> Result<[u8; 16], CoreError> {
        let calls = self.session()?.calls.clone();
        self.handle()
            .spawn(async move { calls.start(peer, video).await })
            .await
            .map_err(|_| CoreError::Stopped(Stopped))?
            .map_err(CoreError::from)
    }

    /// Starts (or joins) a group's call.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn start_group_call(
        &self,
        group: [u8; 16],
        video: bool,
    ) -> Result<[u8; 16], CoreError> {
        let calls = self.session()?.calls.clone();
        self.handle()
            .spawn(async move { calls.start_group(group, video).await })
            .await
            .map_err(|_| CoreError::Stopped(Stopped))?
            .map_err(CoreError::from)
    }

    /// Answers the call ringing here.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn answer_call(&self) -> Result<(), CoreError> {
        let calls = self.session()?.calls.clone();
        self.handle()
            .spawn(async move { calls.answer().await })
            .await
            .map_err(|_| CoreError::Stopped(Stopped))?
            .map_err(CoreError::from)
    }

    /// A call going on on another of this account's devices, now and from now on:
    /// the "Switch here" bar, and (`asked`) the soft ring of "Move to…".
    #[must_use]
    pub fn live_elsewhere(&self) -> &Observable<Option<crate::calls::LiveElsewhere>> {
        &self.shared().elsewhere
    }

    /// What this device calls itself, as this account's other devices will show it: "Moved to
    /// …", "Answered on …", "On a call … on …". The app says it at every start, from
    /// the system: the computer's name, or the phone's. At most 64 bytes are kept.
    pub fn set_device_name(&self, name: &str) {
        *self
            .shared()
            .device_name
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = songbird_app_core::calls::bounded_name(name);
        // Told to this account's other devices when it changed (a session that opens later
        // tells them as it starts).
        if let Ok(s) = self.session() {
            let calls = s.calls.clone();
            self.handle()
                .spawn(async move { calls.share_name(false).await });
        }
    }

    /// Carries on here the call going on on another of this account's devices: joins it with
    /// this device's own keys, and that device leaves by itself once this one is in.
    ///
    /// # Errors
    /// [`CoreError`]: no call to carry on (it ended), no media here, the network's.
    pub async fn switch_here(&self) -> Result<[u8; 16], CoreError> {
        let calls = self.session()?.calls.clone();
        let name = self.shared().views.profile.get().name;
        self.handle()
            .spawn(async move { calls.switch_here(name).await })
            .await
            .map_err(|_| CoreError::Stopped(Stopped))?
            .map_err(CoreError::from)
    }

    /// "Move to…": asks another of this account's devices (one of [`Core::devices`]) to pick up
    /// the call going on here; it rings there softly.
    ///
    /// # Errors
    /// [`CoreError`]: no connected call here, the network's.
    pub async fn move_call_to(&self, device: [u8; 16]) -> Result<(), CoreError> {
        let calls = self.session()?.calls.clone();
        self.handle()
            .spawn(async move { calls.move_to(device).await })
            .await
            .map_err(|_| CoreError::Stopped(Stopped))?
            .map_err(CoreError::from)
    }

    /// Stops the soft ring of a "Move to…" here; the call stays offered.
    ///
    /// # Errors
    /// [`CoreError::NoAccount`] before an account.
    pub fn dismiss_move(&self) -> Result<(), CoreError> {
        self.session()?.calls.dismiss_ask();
        Ok(())
    }

    /// Declines the call ringing here.
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn decline_call(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        let _rt = self.handle().enter();
        Ok(s.calls.decline()?)
    }

    /// Hangs up the call going on.
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn hang_up(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        let _rt = self.handle().enter();
        Ok(s.calls.hang_up()?)
    }

    /// Mutes or unmutes this device's microphone in the call.
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn set_muted(&self, muted: bool) -> Result<(), CoreError> {
        let s = self.session()?;
        let _rt = self.handle().enter();
        s.calls.set_muted(muted);
        Ok(())
    }

    /// Raises or lowers this device's hand in the call.
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn set_hand(&self, raised: bool) -> Result<(), CoreError> {
        let s = self.session()?;
        let _rt = self.handle().enter();
        s.calls.set_hand(raised);
        Ok(())
    }

    /// Joins a call link's call (`url`, `https://songbird.chat/call#…`): into the room, or into
    /// its lobby to wait for the link's admin. This device's card gives its profile name. The
    /// answer is the call's id (a placeholder while waiting, which the room's replaces).
    ///
    /// # Errors
    /// Not a call link; [`CallError::LinkGone`], [`CallError::LobbyFull`] and the others.
    pub async fn join_call_link(&self, url: String) -> Result<[u8; 16], CoreError> {
        let root = songbird_proto::call_link::CallLink::parse(url.trim())
            .ok_or(CoreError::Invalid("that isn't a call link"))?
            .root;
        let name = self.shared().views.profile.get().name;
        let calls = self.session()?.calls.clone();
        self.handle()
            .spawn(async move { calls.join_link(root, name).await })
            .await
            .map_err(|_| CoreError::Stopped(Stopped))?
            .map_err(CoreError::from)
    }

    /// Lets someone waiting in the lobby of this device's link in, or turns them away.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn admit(&self, handle: [u8; 16], let_in: bool) -> Result<(), CoreError> {
        let calls = self.session()?.calls.clone();
        self.handle()
            .spawn(async move { calls.admit(handle, let_in).await })
            .await
            .map_err(|_| CoreError::Stopped(Stopped))?
            .map_err(CoreError::from)
    }

    // ------------------------------------------------------------------ stopping

    /// Stops the core: the call ends, the connection closes, the runtime's work gets
    /// two seconds to finish, the messenger ends after the job it is running, closing the
    /// store, and the store's lock is released; readers see [`Lifecycle::Stopped`].
    /// Blocks until then (at most a few seconds): call it from a thread that may wait, never
    /// from the core's own. Other handles to the core find it stopped.
    ///
    /// Answers whether the store was closed and its lock released; `false` when the messenger's
    /// job didn't end in time (it releases them when it does).
    pub fn stop(&self) -> bool {
        // The connection closes cleanly first, its last ACK sent, while the runtime still runs
        // its client: nothing stored here comes again. Not from inside a runtime, where it
        // can't be waited for (the connection then just closes).
        if Handle::try_current().is_err()
            && let Some(s) = self.shared.current_session()
            && self
                .runtime
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_some()
        {
            let delivery = s.delivery.clone();
            self.shared
                .handle
                .block_on(async move { delivery.close_cleanly(STOP_CLOSE).await });
        }
        let thread = self.shut_down();
        let runtime = self
            .runtime
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(runtime) = runtime {
            runtime.shutdown_timeout(STOP_GRACE);
        }
        let closed = thread.is_none_or(|t| t.close(CLOSE_WAIT));
        if !closed {
            log::warn!("the store didn't close in time; it closes when its last job ends");
        }
        self.shared
            .store_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        closed
    }

    /// Erases the account from this device (it was deleted, or this linked device logs itself
    /// out): the session closes, the vault is emptied (the store's key with it) and the store's
    /// files are removed. The core stays up, with no account, so the device can register or be
    /// linked again.
    pub(crate) fn erase_here(&self) -> Result<(), CoreError> {
        let session = self
            .shared
            .session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(s) = session {
            s.actor.retire();
            {
                let _rt = self.shared.handle.enter();
                s.calls.stop();
                s.errand.stop();
                s.delivery.stop();
            }
            let thread = s
                .thread
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            drop(s);
            if let Some(mut thread) = thread {
                thread.request_close();
            }
        }
        self.shared.link.set(Link::Off);
        self.shared.account.set(None);
        self.shared.views.reset();
        if let Some(v) = self.shared.vault() {
            v.clear()?;
        }
        self.shared.forget_store();
        Ok(())
    }

    /// Marks the core stopped and ends the session's call and connection; answers the
    /// messenger's thread, for the caller to close once the runtime's work is gone.
    fn shut_down(&self) -> Option<ActorThread> {
        self.shared.lifecycle.set(Lifecycle::Stopped);
        let session = self
            .shared
            .session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let thread = session.and_then(|s| {
            if self
                .runtime
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_some()
            {
                let _rt = self.shared.handle.enter();
                s.calls.stop();
                s.errand.stop();
                s.delivery.stop();
            }
            s.thread
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
        });
        self.shared.link.set(Link::Off);
        thread
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        let runtime = self
            .runtime
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(runtime) = runtime {
            // The thread ends once every handle to the actor is gone; work still holding one
            // (the runtime's tasks) goes with the runtime. Dropping a runtime may happen on one
            // of its own threads or in async code: shutting down in the background is safe
            // from anywhere. Only `stop` waits for the store to close.
            drop(self.shut_down());
            runtime.shutdown_background();
        }
        self.shared
            .store_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

// ---------------------------------------------------------------------- opening

/// Asks the platform for the vault key, opens the vault and, with an account, its session.
async fn open(shared: &Arc<Shared>, platform: Arc<dyn Platform>) -> Result<(), Failure> {
    // A headless pass never makes anything: with no vault here yet, there is no
    // account to take messages for, and the app makes the folder, the lock's file and the vault.
    if shared.headless && !shared.data_dir.join(crate::vault::FILE).is_file() {
        return Ok(());
    }
    // The store's lock first, before the vault is read: the app waits for an
    // extension's pass to end; a headless core yields to the app.
    let patience = shared.headless.then_some(HEADLESS_PATIENCE);
    let lock = crate::storelock::StoreLock::take(&shared.data_dir, patience).await?;
    if shared.lifecycle.get() != Lifecycle::Starting {
        return Ok(()); // stopped while waiting: the lock goes with this task
    }
    *shared
        .store_lock
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(lock));
    let key: VaultKey = tokio::task::spawn_blocking(move || platform.vault_key())
        .await
        .map_err(|join| PlatformError::Unavailable(join.to_string()))??;
    let dir = shared.data_dir.clone();
    let vault = tokio::task::spawn_blocking(move || Vault::open(&dir, &key))
        .await
        .map_err(|join| VaultError::Io(join.to_string()))??;
    let vault = Arc::new(vault);
    *shared.vault.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&vault));
    let (Some(account), Some(device)) = (
        vault.get_array::<16>(item::ACCOUNT),
        vault.get_array::<16>(item::DEVICE),
    ) else {
        return Ok(()); // no account yet: registration opens the session
    };
    let account = Account {
        id: *account,
        device: *device,
    };
    open_session(shared, &vault, account, false, None)
        .await
        .map_err(|e| {
            log::warn!("the session couldn't be opened: {e}");
            match e {
                CoreError::Vault(v) => Failure::Vault(v),
                _ => Failure::Store,
            }
        })
}

/// The endpoint an account keeps (the one it registered on).
fn endpoint_of(vault: &Vault) -> Result<Endpoint, VaultError> {
    vault
        .get(item::ENDPOINT)
        .and_then(|b| Endpoint::from_json(&b))
        .ok_or(VaultError::Damaged)
}

pub(crate) fn http_for(shared: &Shared, endpoint: &Endpoint) -> Result<Http, EndpointError> {
    let tls = http_tls(&*crate::tls::client_tls(endpoint)?);
    let proxy = proxy_route(endpoint)?.map(|route| {
        (
            songbird_client::https::Tunnel {
                proxy: route,
                inner: Arc::clone(&tls),
                timeout: crate::net::api_deadline(0),
            },
            endpoint.own_hosts(),
        )
    });
    Ok(Http::new(shared.handle.clone(), tls, proxy)
        .counting(Arc::clone(&shared.traffic))
        .bursts_end_with(Arc::clone(&shared.bursts)))
}

/// Opens the account's session: the store on the actor's thread (created on `first`), the
/// delivery connection and the call controller. Publishes keys if that never finished.
#[allow(
    clippy::too_many_lines,
    reason = "the session's parts, opened in their order"
)]
pub(crate) async fn open_session(
    shared: &Arc<Shared>,
    vault: &Arc<Vault>,
    account: Account,
    first: bool,
    storage_key: Option<[u8; 32]>,
) -> Result<(), CoreError> {
    let endpoint = Arc::new(endpoint_of(vault)?);
    endpoint.validate()?;
    let device_seed = vault
        .get_array::<32>(item::DEVICE_SEED)
        .ok_or(VaultError::Damaged)?;
    let store_key = vault
        .get_array::<32>(item::STORE_KEY)
        .ok_or(VaultError::Damaged)?;
    let signer = Arc::new(Signer::new(account.device, &device_seed).ok_or(VaultError::Damaged)?);
    let api = Api::new(http_for(shared, &endpoint)?, Arc::clone(&endpoint));
    let connection = |link| {
        Delivery::new(shared.handle.clone(), Arc::clone(&endpoint), link)
            .counting(Arc::clone(&shared.traffic))
    };
    let delivery = connection(Arc::clone(&shared.link));
    let errand = connection(Arc::new(Observable::new(Link::Off)));
    let net = CoreNet::new(api, signer, delivery.clone());
    let (wake, proof_work) = tokio::sync::mpsc::channel(1);
    let (sync_wake, mut sync_work) = tokio::sync::mpsc::channel(1);
    let actor_net = net.clone().with_workers(wake, sync_wake);
    let path = shared.data_dir.join(STORE_FILE);
    // A linked device's identity is the one its link proved; the main phone draws its own.
    let identity_seed = vault.get_array::<32>(item::DEVICE_IDENTITY);
    let primary = vault.get(item::IDENTITY_SEED).is_some();
    // A send that leaves a message waiting says so here; the outbox is then tried again while
    // connected.
    let (waiting, told) = tokio::sync::mpsc::unbounded_channel::<u32>();
    // The actor's thread holds the store's lock until the store is closed.
    let lock = shared
        .store_lock
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let (actor, thread) = tokio::task::spawn_blocking(move || {
        Actor::spawn_holding(lock, move || {
            let store = Store::open(&path, &store_key)?;
            let mut messenger = match store.local()? {
                // A store another account left (never this one's): refused, not overwritten.
                Some(l) if l.account != account.id || l.device != account.device => {
                    Err(songbird_app_core::Error::Locked)
                }
                Some(_) => songbird_app_core::messenger::Messenger::open(store, actor_net, None),
                None if first => {
                    let secret = identity_seed.unwrap_or_else(|| Zeroizing::new(wire::random()));
                    let identity = songbird_app_core::crypto::X25519Pair::from_secret(&secret)?;
                    songbird_app_core::messenger::Messenger::create(
                        store,
                        actor_net,
                        Local {
                            account: account.id,
                            device: account.device,
                            identity,
                        },
                        None,
                    )
                }
                // The vault has an account but its store is gone: nothing to open.
                None => Err(songbird_app_core::Error::NoSession),
            }?;
            messenger.linked_device = !primary;
            messenger.on_outbox_waiting(move |ms| {
                let _ = waiting.send(ms);
            });
            Ok(messenger)
        })
    })
    .await
    .map_err(|_| CoreError::Stopped(Stopped))?
    .map_err(|e| match e {
        SpawnError::Thread(_) => CoreError::Stopped(Stopped),
        SpawnError::Open(e) => CoreError::Messenger(e),
    })?;
    if !shared.headless {
        shared.handle.spawn(directory_checks(
            actor.downgrade(),
            Arc::clone(&shared.link),
            proof_work,
        ));
        let weak = actor.downgrade();
        let link = Arc::clone(&shared.link);
        shared.handle.spawn(async move {
            while sync_work.recv().await.is_some() {
                let [draw] = wire::random();
                tokio::time::sleep(receipt_delay(draw)).await;
                if link.get() != Link::Connected {
                    continue; // the next connect schedules the remaining transcripts
                }
                let Some(actor) = weak.upgrade() else { return };
                let _ = actor.run(|m| Box::pin(m.flush_transcripts())).await;
            }
        });
    }
    crate::outbox::start(
        &shared.handle,
        actor.downgrade(),
        Arc::clone(&shared.link),
        told,
    );
    // The app lock's state first, before any job that waits on the network.
    crate::applock::load(&actor, &shared.views.app_lock).await;
    let calls = Calls::new(
        actor.clone(),
        shared.media.clone(),
        shared.handle.clone(),
        (account.id, account.device),
        Arc::clone(&shared.call),
        Arc::clone(&shared.traffic),
        Arc::clone(&shared.device_name),
        Arc::clone(&shared.elsewhere),
    );
    // "Use less data for calls", followed as the settings change (here or by sync), for as
    // long as this session's call controller lives.
    {
        let weak = calls.downgrade();
        let mut settings = shared.views.settings.changes();
        shared.handle.spawn(async move {
            while let Some(s) = settings.next().await {
                let Some(calls) = weak.upgrade() else {
                    return;
                };
                calls.set_low_data(s.low_data_calls);
            }
        });
    }
    // "Only send sealed", followed as the settings change, here or by sync.
    {
        let actor = actor.clone();
        let mut settings = shared.views.settings.changes();
        shared.handle.spawn(async move {
            let mut last = None;
            while let Some(s) = settings.next().await {
                if last == Some(s.sealed_only) {
                    continue;
                }
                last = Some(s.sealed_only);
                if actor
                    .with(move |m| m.sealed_only = s.sealed_only)
                    .await
                    .is_err()
                {
                    return;
                }
            }
        });
    }
    let records = Records::load(shared.handle.clone(), actor.clone(), net.clone()).await;
    if let Some(key) = storage_key {
        records.adopt_key(key);
    }
    // A recovered account (opened under the backup's storage key) has its profile and profile
    // key in its records already: they come with the sync, never replaced by blank ones here.
    crate::services::start(
        shared,
        &actor,
        &net,
        &records,
        primary && storage_key.is_none() && !shared.headless,
    )
    .await;
    crate::backup::load(&actor, &shared.views.backup).await;
    crate::plans::load(&actor, &shared.views.plan).await;
    let stories_enabled = actor
        .with(|m| m.store.stories_enabled().unwrap_or(false))
        .await
        .unwrap_or(false);
    let session = Arc::new(Session {
        stories_enabled: Arc::new(std::sync::atomic::AtomicBool::new(stories_enabled)),
        actor: actor.clone(),
        thread: Mutex::new(Some(thread)),
        delivery: delivery.clone(),
        errand: errand.clone(),
        calls: calls.clone(),
        net: net.clone(),
        push_writes: crate::push::PushWrites::default(),
        records: Arc::clone(&records),
    });
    // Publishing goes first in the actor's queue, before anything the connection starts.
    // A headless pass publishes nothing: the app does, at its next start.
    if vault.get(item::PUBLISHED).is_none() && !shared.headless {
        let identity_seed = vault.get_array::<32>(item::IDENTITY_SEED);
        let recovered = vault.get(item::RECOVERED).is_some();
        let shared2 = Arc::clone(shared);
        let vault2 = Arc::clone(vault);
        let actor2 = actor.clone();
        shared.handle.spawn(async move {
            shared2.asked().await;
            publish(&shared2, &vault2, &actor2, identity_seed, recovered).await;
        });
    }
    // The names this account's devices gave themselves, and this one's, told to them if it
    // changed.
    if !shared.headless {
        let calls = calls.clone();
        let shared2 = Arc::clone(shared);
        shared.handle.spawn(async move {
            calls.load_names().await;
            shared2.asked().await;
            calls.share_name(false).await;
        });
    }
    let inbox = Arc::new(CoreInbox {
        actor: actor.clone(),
        calls,
        events: shared.events.clone(),
        bursts: Arc::clone(&shared.bursts),
        receipts: Arc::default(),
        headless: shared.headless,
        link: Arc::clone(&shared.link),
        hooks: crate::services::Hooks {
            headless: shared.headless,
            collected: shared.collected.clone(),
            history_dir: shared.data_dir().to_path_buf(),
            views: Arc::clone(&shared.views),
            records,
            net,
            actor: actor.clone(),
            events: shared.events.clone(),
        },
    });
    // A catch-up can run while sending, opening a chat or reconnecting.
    // Share one post-commit observer for all of them. A weak handle avoids
    // keeping the session actor alive through its own messenger.
    let observer = Arc::downgrade(&inbox);
    actor
        .with(move |m| {
            m.on_private_event(move |event| {
                if let Some(inbox) = observer.upgrade() {
                    if matches!(event, Received::Message(_)) {
                        inbox.send_receipts_soon();
                    }
                    if matches!(
                        event,
                        Received::Call { .. }
                            | Received::GroupUpdated { .. }
                            | Received::RemovedFromGroup { .. }
                    ) {
                        // Calling back into the single writer here would deadlock.
                        tokio::spawn(async move {
                            CoreInbox::dispatch(&inbox.calls, &inbox.events, &inbox.hooks, event)
                                .await;
                        });
                    } else {
                        inbox.hooks.received(&event);
                        let _ = inbox.events.send(CoreEvent::Received(event));
                    }
                }
            });
        })
        .await?;
    errand.prepare(account.device, &device_seed, Arc::new(Errand::new(&inbox)))?;
    delivery.prepare(account.device, &device_seed, inbox)?;
    if first {
        shared.ask(); // someone is making this account now
    }
    if shared.is_asked() {
        delivery.reconnect();
    }
    *shared
        .session
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(session);
    shared.account.set(Some(account));
    if !shared.headless {
        crate::backup::schedule(shared);
        crate::plans::schedule(shared);
        crate::supervision::schedule(shared);
        crate::crash::schedule(shared);
    }
    Ok(())
}

/// Publishes this device's keys and key packages and, on the main phone (`identity_seed`), the
/// account's device list and a first profile (PROTOCOL §5.10); then marks it done in the vault.
/// A linked device publishes no list (the main phone signed one naming it) and no profile (the
/// account has one). A failure leaves it for the next start.
async fn publish(
    shared: &Shared,
    vault: &Vault,
    actor: &Actor,
    identity_seed: Option<Zeroizing<[u8; 32]>>,
    recovered: bool,
) {
    let done = actor
        .run(move |m| {
            Box::pin(async move {
                m.publish_keys(true).await?;
                m.publish_key_packages(songbird_app_core::mls::client::KEY_PACKAGES, true)
                    .await?;
                let Some(seed) = identity_seed else {
                    return Ok(());
                };
                let key = wire::ed25519(&seed).ok_or(songbird_app_core::Error::Malformed)?;
                m.publish_device_list(&key, |_, _| false).await?;
                if recovered {
                    return Ok(()); // the account's profile is the one it had
                }
                m.publish_profile(&songbird_content::profile::ProfilePlain::default(), false)
                    .await
            })
        })
        .await;
    match done {
        Ok(Ok(())) => {
            if let Err(e) = vault.put(item::PUBLISHED, &[1]) {
                log::warn!("publishing was done but couldn't be recorded: {e}");
            }
            let _ = shared.events.send(CoreEvent::Published);
        }
        Ok(Err(e)) => log::warn!("this device's keys couldn't be published: {e}"),
        Err(Stopped) => {}
    }
}

/// Registers, keeps the account in the vault, and opens its session.
async fn register(shared: &Arc<Shared>, invite: Option<String>) -> Result<Account, CoreError> {
    let _one = shared.registering.lock().await;
    if shared.lifecycle.get() != Lifecycle::Ready {
        return Err(CoreError::NotReady);
    }
    let vault = shared
        .vault
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .ok_or(CoreError::NotReady)?;
    if vault.get(item::ACCOUNT).is_some() {
        return Err(CoreError::Registered);
    }
    let endpoint = Arc::new(shared.endpoint.clone());
    let api = Api::new(http_for(shared, &endpoint)?, Arc::clone(&endpoint));
    let r = account::register(&api, invite.as_deref()).await?;
    let store_key = Zeroizing::new(wire::random::<32>());
    shared.forget_store();
    let endpoint_json = endpoint.to_json();
    vault.put_all(&[
        (item::ENDPOINT, &endpoint_json),
        (item::ACCOUNT, &r.account),
        (item::DEVICE, &r.device),
        (item::IDENTITY_SEED, r.identity_seed.as_ref()),
        (item::DEVICE_SEED, r.device_seed.as_ref()),
        (item::STORE_KEY, store_key.as_ref()),
    ])?;
    let account = Account {
        id: r.account,
        device: r.device,
    };
    open_session(shared, &vault, account, true, None).await?;
    Ok(account)
}

impl Shared {
    /// The connection is wanted from now on. One that a look made ends here.
    fn ask(&self) {
        let mut asks = self.asks.lock().unwrap_or_else(PoisonError::into_inner);
        *asks += 1;
        if let Some(session) = self.current_session() {
            session.errand.go_offline();
        }
        self.asked.send_replace(true);
    }

    /// How often the connection was asked for ([`Self::run_errand`]).
    pub(crate) fn asks(&self) -> u64 {
        *self.asks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Makes the connection of a look that began after `asks`, unless the app asked for its own
    /// since then.
    pub(crate) fn run_errand(&self, session: &Session, asks: u64) -> bool {
        let now = self.asks.lock().unwrap_or_else(PoisonError::into_inner);
        let free = *now == asks;
        if free {
            session.errand.reconnect();
        }
        free
    }

    fn is_asked(&self) -> bool {
        *self.asked.borrow()
    }

    /// Waits until the connection is wanted: what a core does on the network by itself starts
    /// then ([`Config::connect`]).
    pub(crate) async fn asked(&self) {
        // The sender lives as long as `self`.
        let _ = self.asked.subscribe().wait_for(|asked| *asked).await;
    }

    /// The vault, once open.
    pub(crate) fn vault(&self) -> Option<Arc<Vault>> {
        self.vault
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The endpoint this core was configured with (an account keeps its own in the vault).
    pub(crate) fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// The api, unsigned, on the configured endpoint (for a device with no account yet).
    pub(crate) fn unsigned_api(&self) -> Result<Api, CoreError> {
        let endpoint = Arc::new(self.endpoint.clone());
        Ok(Api::new(http_for(self, &endpoint)?, endpoint))
    }

    /// Whether the core is up (the vault open).
    pub(crate) fn ready(&self) -> bool {
        self.lifecycle.get() == Lifecycle::Ready
    }

    /// The app's data directory.
    pub(crate) fn data_dir(&self) -> &std::path::Path {
        &self.data_dir
    }

    /// The store's file.
    pub(crate) fn store_path(&self) -> PathBuf {
        self.data_dir.join(STORE_FILE)
    }

    /// The account on this device now.
    pub(crate) fn account_now(&self) -> Option<Account> {
        self.account.get()
    }

    /// The account's session now, if open.
    pub(crate) fn current_session(&self) -> Option<Arc<Session>> {
        self.session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Removes a store an earlier account left on this device: it can't be the new one's.
    fn forget_store(&self) {
        let path = self.data_dir.join(STORE_FILE);
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut p = path.clone().into_os_string();
            p.push(suffix);
            let _ = std::fs::remove_file(p);
        }
    }
}

/// On a device the main phone just linked: keeps the account in the vault (no account identity:
/// only the main phone signs the device list) and opens its session under the account's storage
/// key.
pub(crate) async fn keep_linked(
    shared: &Arc<Shared>,
    account: Account,
    auth_seed: &[u8; 32],
    identity_seed: &[u8; 32],
    storage_key: Option<[u8; 32]>,
) -> Result<(), CoreError> {
    let vault = shared.vault().ok_or(CoreError::NotReady)?;
    if vault.get(item::ACCOUNT).is_some() {
        return Err(CoreError::Registered);
    }
    let store_key = Zeroizing::new(wire::random::<32>());
    shared.forget_store();
    let endpoint_json = shared.endpoint.to_json();
    vault.put_all(&[
        (item::ENDPOINT, &endpoint_json),
        (item::ACCOUNT, &account.id),
        (item::DEVICE, &account.device),
        (item::DEVICE_SEED, auth_seed),
        (item::DEVICE_IDENTITY, identity_seed),
        (item::STORE_KEY, store_key.as_ref()),
    ])?;
    open_session(shared, &vault, account, true, storage_key).await
}

/// On a device that just recovered the account (PROTOCOL §4.11): keeps it in the vault as the
/// main phone (the account identity key with it, so this device signs the device list) and
/// opens its session under the backup's storage key.
pub(crate) async fn keep_recovered(
    shared: &Arc<Shared>,
    account: Account,
    account_seed: &[u8; 32],
    auth_seed: &[u8; 32],
    identity_seed: &[u8; 32],
    storage_key: Option<[u8; 32]>,
) -> Result<(), CoreError> {
    let vault = shared.vault().ok_or(CoreError::NotReady)?;
    if vault.get(item::ACCOUNT).is_some() {
        return Err(CoreError::Registered);
    }
    let store_key = Zeroizing::new(wire::random::<32>());
    shared.forget_store();
    let endpoint_json = shared.endpoint.to_json();
    vault.put_all(&[
        (item::ENDPOINT, &endpoint_json),
        (item::ACCOUNT, &account.id),
        (item::DEVICE, &account.device),
        (item::IDENTITY_SEED, account_seed),
        (item::DEVICE_SEED, auth_seed),
        (item::DEVICE_IDENTITY, identity_seed),
        (item::STORE_KEY, store_key.as_ref()),
        (item::RECOVERED, &[1]),
    ])?;
    open_session(shared, &vault, account, true, storage_key).await
}

// ---------------------------------------------------------------------- the inbox

/// What the delivery connection hands the messenger.
#[derive(Clone)]
struct CoreInbox {
    actor: Actor,
    /// A headless pass: nothing goes out on connecting; the app sends it.
    headless: bool,
    /// The app's connection, which receipts wait for.
    link: Arc<Observable<Link>>,
    calls: Calls,
    events: broadcast::Sender<CoreEvent>,
    hooks: crate::services::Hooks,
    /// [`Shared::bursts`].
    bursts: Arc<crate::http::BurstLifecycle>,
    /// Whether a send of the delivered receipts waiting is already on its way.
    receipts: Arc<std::sync::atomic::AtomicBool>,
}

use songbird_chat_state::receipts::delay as receipt_delay;

fn proof_delay(draw: u8) -> Duration {
    Duration::from_millis(5000 + 40 * u64::from(draw))
}

// Coalesce wakeups. Sleep outside the single-threaded messenger, holding no strong
// reference to the session. One lookup per turn gives other actor jobs a chance.
async fn directory_checks(
    actor: crate::actor::WeakActor,
    link: Arc<Observable<Link>>,
    mut work: tokio::sync::mpsc::Receiver<()>,
) {
    use songbird_app_core::kt::ProofProgress;
    while work.recv().await.is_some() {
        let mut backoff = Duration::ZERO;
        loop {
            let [draw] = wire::random();
            tokio::time::sleep(backoff + proof_delay(draw)).await;
            if link.get() != Link::Connected {
                break; // connected() wakes this worker again
            }
            let Some(actor) = actor.upgrade() else { return };
            match actor.run(|m| Box::pin(m.check_next_proof())).await {
                Err(_) => return,
                Ok(Ok(ProofProgress::Idle)) => break,
                Ok(Ok(ProofProgress::More)) => backoff = Duration::ZERO,
                Ok(Ok(ProofProgress::Pending) | Err(_)) => {
                    backoff = (backoff * 2).clamp(Duration::from_secs(60), Duration::from_mins(15));
                }
            }
        }
    }
}

impl CoreInbox {
    /// Sends the delivered receipts waiting shortly (a backlog's go together, one per author),
    /// off the delivery path, so the next envelope isn't held behind a receipt.
    fn send_receipts_soon(&self) {
        use std::sync::atomic::Ordering;
        if self.receipts.swap(true, Ordering::AcqRel) {
            return;
        }
        let (actor, flag) = (self.actor.clone(), Arc::clone(&self.receipts));
        let link = Arc::clone(&self.link);
        tokio::spawn(async move {
            let [draw] = wire::random();
            tokio::time::sleep(receipt_delay(draw)).await;
            flag.store(false, Ordering::Release);
            if link.get() != Link::Connected {
                return; // a look, or the connection was lost: they go at the next connect
            }
            let _ = actor
                .run(|m| {
                    Box::pin(async move {
                        if let Err(e) = m.flush_receipts().await {
                            log::info!("delivered receipts wait to go again: {e}");
                        }
                    })
                })
                .await;
        });
    }
}

impl CoreInbox {
    async fn dispatch(
        calls: &Calls,
        events: &broadcast::Sender<CoreEvent>,
        hooks: &crate::services::Hooks,
        r: Received,
    ) {
        match r {
            Received::Call {
                account,
                group,
                call,
                signal,
            } => calls.on_signal(account, group, call, signal).await,
            Received::CallLive { device, live } => calls.on_call_live(device, live).await,
            // One history and the devices' names across this account's devices.
            Received::DeviceName { device, name } => calls.remember_name(device, &name).await,
            // The history for this device, just linked.
            Received::History(archive) => crate::history::take(
                crate::history::Taker {
                    actor: hooks.actor.clone(),
                    net: hooks.net.clone(),
                    views: Arc::clone(&hooks.views),
                    events: hooks.events.clone(),
                    dir: hooks.history_dir.clone(),
                },
                archive,
            ),
            Received::OwnDevicesChanged => {
                let calls = calls.clone();
                tokio::spawn(async move { calls.share_name(true).await });
            }
            Received::CallHistory { device, sync } => {
                let label = calls.device_label(device, "").await;
                crate::calls_log::merge(&hooks.actor, &hooks.views.calls, label, sync).await;
            }
            // Nothing to show. It may have been the keys of a change in a private group.
            Received::Nothing => hooks.views.wakes.changed(),
            other => {
                match &other {
                    Received::GroupUpdated { group, .. } | Received::Joined { group } => {
                        calls.group_changed(*group).await;
                    }
                    Received::RemovedFromGroup { group } => calls.group_left(*group),
                    _ => {}
                }
                hooks.received(&other);
                // No reader is fine: the store has it.
                let _ = events.send(CoreEvent::Received(other));
            }
        }
    }
}

/// The inbox of a look's connection ([`Core::look`]): what waits is stored and confirmed as
/// always, and nothing else follows. No receipt goes, nor anything from the outbox, and no file
/// or profile is fetched: the app does those when it connects.
struct Errand(CoreInbox);

impl Errand {
    fn new(inbox: &CoreInbox) -> Self {
        let mut inbox = inbox.clone();
        inbox.headless = true;
        inbox.hooks.headless = true;
        Self(inbox)
    }
}

impl Inbox for Errand {
    fn connected(&self) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }

    fn deliver(&self, envelope: Bytes) -> BoxFuture<'static, bool> {
        self.0.deliver(envelope)
    }

    fn ephemeral(&self, _: Bytes) -> BoxFuture<'static, ()> {
        Box::pin(async {}) // nobody is looking
    }

    fn attention(&self, payload: Bytes) -> BoxFuture<'static, ()> {
        self.0.attention(payload)
    }
}

impl Inbox for CoreInbox {
    fn connected(&self) -> BoxFuture<'static, ()> {
        let actor = self.actor.clone();
        let hooks = self.hooks.clone();
        // Connected again, maybe on another network: a burst connection from before isn't
        // reused.
        crate::http::end_bursts(&self.bursts);
        if self.headless {
            // A notification pass: only the delivered receipts an earlier run left
            // waiting go out. No keys refilled, no outbox, no uploads, no sync: the app does
            // those when it next runs.
            return Box::pin(async move {
                let _ = actor
                    .run(|m| {
                        Box::pin(async move {
                            if let Err(e) = m.flush_receipts().await {
                                log::info!("delivered receipts wait to go again: {e}");
                            }
                        })
                    })
                    .await;
            });
        }
        Box::pin(async move {
            hooks.connected();
            let _ = actor
                .run(|m| {
                    Box::pin(async move {
                        // Resume pending work after a restart or notification pass.
                        m.net().wake_proofs();
                        m.net().wake_transcripts();
                        if let Err(e) = m.refill_keys().await {
                            log::info!("keys weren't refilled: {e}");
                        }
                        // Delivered receipts that didn't go before.
                        if let Err(e) = m.flush_receipts().await {
                            log::info!("delivered receipts wait to go again: {e}");
                        }
                        // Texts and group messages waiting go now.
                        if let Err(e) = m.flush_queued().await {
                            log::info!("the outbox didn't empty: {e}");
                        }
                    })
                })
                .await;
            // File messages waiting go on, off the actor, from where they stopped.
            hooks.resume_uploads(&actor).await;
        })
    }

    fn deliver(&self, envelope: Bytes) -> BoxFuture<'static, bool> {
        let (actor, calls, events, hooks) = (
            self.actor.clone(),
            self.calls.clone(),
            self.events.clone(),
            self.hooks.clone(),
        );
        let this = self.clone();
        Box::pin(async move {
            let received = actor
                .run(move |m| {
                    Box::pin(async move { (m.receive(&envelope).await, m.take_new_profile_keys()) })
                })
                .await;
            let received = received.map(|(received, keys)| {
                hooks.new_profile_keys(keys);
                received
            });
            match received {
                Ok(Ok(r)) => {
                    if matches!(r, Received::Message(_)) {
                        this.send_receipts_soon();
                    }
                    // Stored: acknowledged by the caller, then shown.
                    Self::dispatch(&calls, &events, &hooks, r).await;
                    true
                }
                // A store failure: left on the server, it comes again.
                Ok(Err(e)) => {
                    log::warn!("an envelope wasn't stored: {e}");
                    false
                }
                Err(Stopped) => false,
            }
        })
    }

    fn ephemeral(&self, payload: Bytes) -> BoxFuture<'static, ()> {
        let (actor, calls, events, hooks) = (
            self.actor.clone(),
            self.calls.clone(),
            self.events.clone(),
            self.hooks.clone(),
        );
        Box::pin(async move {
            let received = actor
                .run(move |m| {
                    Box::pin(async move { (m.receive(&payload).await, m.take_new_profile_keys()) })
                })
                .await;
            let Ok((received, keys)) = received else {
                return;
            };
            hooks.new_profile_keys(keys);
            if let Ok(r) = received {
                Self::dispatch(&calls, &events, &hooks, r).await;
            }
        })
    }

    fn attention(&self, payload: Bytes) -> BoxFuture<'static, ()> {
        let (actor, events, hooks) = (self.actor.clone(), self.events.clone(), self.hooks.clone());
        Box::pin(async move {
            if let Ok(Ok(r)) = actor
                .run(move |m| Box::pin(async move { m.receive_attention(&payload).await }))
                .await
                && r != Received::Nothing
                // Nudges off, for everyone or for them: nothing shows.
                && !matches!(&r, Received::Nudge { account }
                    if !crate::conversation::nudges_on(&hooks.views, &hooks.records, account))
                // A supervised child's "nudges off": none shows either.
                && !(matches!(r, Received::Nudge { .. })
                    && actor
                        .with(|m| crate::supervision::nudges_off(&m.store))
                        .await
                        .unwrap_or(false))
            {
                hooks.received(&r);
                let _ = events.send(CoreEvent::Received(r));
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    mod name_tests;
    mod receipt_tests;

    struct Keychain {
        key: Result<[u8; 32], PlatformError>,
        asked: AtomicUsize,
    }

    impl Platform for Keychain {
        fn vault_key(&self) -> Result<VaultKey, PlatformError> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            self.key.clone().map(VaultKey::new)
        }
    }

    fn keychain(key: Result<[u8; 32], PlatformError>) -> Arc<Keychain> {
        Arc::new(Keychain {
            key,
            asked: AtomicUsize::new(0),
        })
    }

    fn config(dir: &std::path::Path) -> Config {
        Config {
            data_dir: dir.to_owned(),
            endpoint: Endpoint::public("songbird.chat"),
            media: None,
            runs: Runs::Phone,
            connect: true,
        }
    }

    /// The first lifecycle state after `Starting`, or `None` after 5 s.
    fn settled(core: &Core) -> Option<Lifecycle> {
        settled_within(core, Duration::from_secs(5))
    }

    fn settled_within(core: &Core, wait: Duration) -> Option<Lifecycle> {
        let mut changes = core.lifecycle().changes();
        core.handle().block_on(async {
            tokio::time::timeout(wait, async {
                loop {
                    match changes.next().await {
                        Some(Lifecycle::Starting) => {}
                        other => return other,
                    }
                }
            })
            .await
            .ok()
            .flatten()
        })
    }

    #[test]
    fn it_is_ready_once_the_vault_opens_and_has_no_account_yet() {
        let dir = tempfile::tempdir().unwrap();
        let platform = keychain(Ok([7; 32]));
        let core = Core::start(platform.clone(), config(dir.path())).unwrap();
        assert_eq!(settled(&core), Some(Lifecycle::Ready));
        assert_eq!(platform.asked.load(Ordering::SeqCst), 1);
        assert_eq!(core.account().get(), None);
        assert_eq!(core.link().get(), Link::Off);
        assert_eq!(core.chats().get(), Vec::new());
        assert_eq!(
            core.handle().block_on(core.search("hi".into(), 10)),
            Err(CoreError::NoAccount)
        );
        core.stop();
    }

    #[test]
    fn it_fails_with_the_platforms_reason() {
        let dir = tempfile::tempdir().unwrap();
        let reason = PlatformError::Unavailable("before first unlock".into());
        let core = Core::start(keychain(Err(reason.clone())), config(dir.path())).unwrap();
        assert_eq!(
            settled(&core),
            Some(Lifecycle::Failed(Failure::Platform(reason)))
        );
    }

    #[test]
    fn another_key_finds_the_vault_locked_and_leaves_it_alone() {
        let dir = tempfile::tempdir().unwrap();
        {
            let v = Vault::open(dir.path(), &VaultKey::new([1; 32])).unwrap();
            v.put(item::ACCOUNT, &[9; 16]).unwrap();
        }
        let before = std::fs::read(dir.path().join(crate::vault::FILE)).unwrap();
        let core = Core::start(keychain(Ok([2; 32])), config(dir.path())).unwrap();
        assert_eq!(
            settled(&core),
            Some(Lifecycle::Failed(Failure::Vault(VaultError::Locked)))
        );
        core.stop();
        assert_eq!(
            std::fs::read(dir.path().join(crate::vault::FILE)).unwrap(),
            before
        );
    }

    #[test]
    fn plain_connections_to_another_machine_are_refused_at_start() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = config(dir.path());
        c.endpoint.api = "http://10.0.0.1:8443".into();
        assert!(matches!(
            Core::start(keychain(Ok([1; 32])), c),
            Err(StartError::Endpoint(EndpointError::PlainRefused))
        ));
    }

    #[test]
    fn privacy_delays_are_bounded_and_independent_of_chat_identifiers() {
        assert_eq!(receipt_delay(0), Duration::from_millis(250));
        assert_eq!(receipt_delay(255), Duration::from_millis(1270));
        assert_eq!(proof_delay(0), Duration::from_secs(5));
        assert_eq!(proof_delay(255), Duration::from_millis(15200));
    }

    #[test]
    fn work_runs_on_the_cores_threads() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::start(keychain(Ok([1; 32])), config(dir.path())).unwrap();
        let name = core
            .handle()
            .block_on(core.spawn(async { std::thread::current().name().map(str::to_owned) }))
            .unwrap();
        assert_eq!(name.as_deref(), Some("songbird-core"));
    }

    /// A vault under `key` in `dir`, as the app leaves one (an empty vault is never written).
    fn vault_in(dir: &std::path::Path, key: [u8; 32]) {
        Vault::open(dir, &VaultKey::new(key))
            .unwrap()
            .put_all(&[("test", &[1])])
            .unwrap();
    }

    #[test]
    fn a_headless_core_makes_nothing_where_the_app_kept_no_vault() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("Songbird");
        let mut c = config(&store);
        c.runs = Runs::Pass;
        let keys = keychain(Ok([6; 32]));
        let platform: Arc<dyn Platform> = keys.clone();
        let pass = Core::start(platform, c).unwrap();
        assert_eq!(settled(&pass), Some(Lifecycle::Ready));
        assert_eq!(pass.session().err(), Some(CoreError::NoAccount));
        assert!(pass.stop());
        assert!(!store.exists(), "no folder, lock file or vault made");
        assert_eq!(
            keys.asked.load(Ordering::SeqCst),
            0,
            "the key isn't even asked for"
        );
    }

    #[test]
    fn a_headless_core_yields_while_the_app_has_the_store_and_gets_it_once_stopped() {
        let dir = tempfile::tempdir().unwrap();
        vault_in(dir.path(), [4; 32]);
        let app = Core::start(keychain(Ok([4; 32])), config(dir.path())).unwrap();
        assert_eq!(settled(&app), Some(Lifecycle::Ready));
        let mut c = config(dir.path());
        c.runs = Runs::Pass;
        let pass = Core::start(keychain(Ok([4; 32])), c.clone()).unwrap();
        assert_eq!(
            settled_within(&pass, Duration::from_secs(10)),
            Some(Lifecycle::Failed(Failure::Lock(
                crate::storelock::LockError::Busy
            )))
        );
        assert!(pass.stop());
        // Stopping releases the store at once: the next pass has it.
        assert!(app.stop());
        let pass = Core::start(keychain(Ok([4; 32])), c).unwrap();
        assert_eq!(settled(&pass), Some(Lifecycle::Ready));
        assert!(pass.stop());
    }

    #[test]
    fn the_app_waits_for_a_pass_to_let_go() {
        let dir = tempfile::tempdir().unwrap();
        vault_in(dir.path(), [5; 32]);
        let mut c = config(dir.path());
        c.runs = Runs::Pass;
        let pass = Core::start(keychain(Ok([5; 32])), c).unwrap();
        assert_eq!(settled(&pass), Some(Lifecycle::Ready));
        let app = Core::start(keychain(Ok([5; 32])), config(dir.path())).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(app.lifecycle().get(), Lifecycle::Starting);
        assert!(pass.stop());
        assert_eq!(settled(&app), Some(Lifecycle::Ready));
        assert!(app.stop());
    }

    #[test]
    fn readers_see_the_core_stop() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::start(keychain(Ok([1; 32])), config(dir.path())).unwrap();
        assert_eq!(settled(&core), Some(Lifecycle::Ready));
        let mut changes = core.lifecycle().changes();
        assert_eq!(changes.try_next(), Some(Lifecycle::Ready));
        core.stop();
        assert_eq!(changes.try_next(), Some(Lifecycle::Stopped));
    }
}
