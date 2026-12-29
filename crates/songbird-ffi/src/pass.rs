//! The notification extension's pass for iOS: [`NotificationPass`] starts a
//! headless core on the store the extension shares with the app, takes what waits, and stops
//! the core again (closing the store and letting its lock go) before it answers. The extension
//! never holds a core: one call, and the store is closed when it returns. The app does the same,
//! while it is put away, to look at its private groups ([`NotificationPass::look`]).
#![allow(
    clippy::needless_pass_by_value,
    reason = "BoltFFI's exports take their arguments as owned values from the other side"
)]

use std::sync::Arc;
use std::time::Duration;

use boltffi::{data, export};
use songbird_session::{Config, Core, Endpoint, PassError, Runs};
use tokio::sync::{oneshot, watch};

use crate::{CoreConfig, Host, Notification, PlatformHost};

/// A notice of the pass, with the photos it is drawn with.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassedNotice {
    pub notice: Notification,
    /// The sender's photo (an image file's bytes), when the notice names its sender.
    pub photo: Option<Vec<u8>>,
    /// The group's photo, for a group's notice that shows its content.
    pub group_photo: Option<Vec<u8>>,
}

/// How a pass ended.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PassOutcome {
    /// It ran: `notices` is what deserves showing (possibly nothing: a muted chat, messages
    /// turned off, or the app took them first).
    Done,
    /// The app has the store: it is running and shows its own notices.
    Busy,
    /// No account on this device.
    NoAccount,
    /// The store or the server couldn't be reached in time; `reason` is for the log (it names
    /// no content).
    Failed { reason: String },
}

/// What a pass found.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassResult {
    pub outcome: PassOutcome,
    /// Oldest first, one per chat (the newest).
    pub notices: Vec<PassedNotice>,
    /// This account's id (16 bytes), when known: a group's notice names it among the
    /// recipients.
    pub me: Option<Vec<u8>>,
    /// The app icon's badge after the pass, when it ran.
    pub badge: Option<u32>,
    /// Frames that came in, for the extension's log.
    pub frames: u64,
    /// Whether the store was closed and its lock let go when this answered (`false` only if
    /// the messenger's last job didn't end in time).
    pub released: bool,
}

/// One pass at a time per extension process; [`NotificationPass::cut`] ends it early.
#[export]
pub struct NotificationPass {
    cut: watch::Sender<bool>,
}

impl std::fmt::Debug for NotificationPass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationPass").finish_non_exhaustive()
    }
}

/// Passes in one process take turns (two pushes at once): the second finds what the first left.
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[export]
impl NotificationPass {
    #[must_use]
    pub fn new() -> Self {
        Self {
            cut: watch::channel(false).0,
        }
    }

    /// Runs the pass with `config` (the app's, with the app group's data directory), within
    /// `budget_ms`. Answers once the core has stopped.
    pub async fn run(
        &self,
        platform: Arc<dyn PlatformHost>,
        config: CoreConfig,
        budget_ms: u32,
    ) -> PassResult {
        self.go(platform, config, budget_ms, Kind::Woken).await
    }

    /// Nothing woke this phone, and the system gives it a moment: reads its private groups,
    /// answers what deserves showing (without photos), and leaves its address again where that
    /// was lost. It connects only for the keys of a change that it lacks. Otherwise as
    /// [`Self::run`].
    pub async fn look(
        &self,
        platform: Arc<dyn PlatformHost>,
        config: CoreConfig,
        budget_ms: u32,
    ) -> PassResult {
        self.go(platform, config, budget_ms, Kind::Look).await
    }

    /// Ends the pass now, keeping what it took: the app wants the store, or the extension's
    /// time is running out.
    pub fn cut(&self) {
        self.cut.send_replace(true);
    }
}

/// Why a pass runs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A push came.
    Woken,
    /// None did.
    Look,
}

impl NotificationPass {
    async fn go(
        &self,
        platform: Arc<dyn PlatformHost>,
        config: CoreConfig,
        budget_ms: u32,
        kind: Kind,
    ) -> PassResult {
        let _turn = ONE.lock().await;
        let budget = Duration::from_millis(u64::from(budget_ms));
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
                    push_key: crate::push_key(config.push_key),
                    dev_ca: config.dev_ca,
                },
                media: None,
                runs: Runs::Pass,
                connect: kind == Kind::Woken,
            },
        );
        let core = match started {
            Ok(core) => Arc::new(core),
            Err(e) => return failed(e.to_string(), true),
        };
        let cut = self.cut.subscribe();
        let worker = Arc::clone(&core);
        let ran = core
            .handle()
            .spawn(async move {
                match kind {
                    Kind::Woken => worker.pass(budget, cut).await,
                    Kind::Look => worker.look(budget, cut).await,
                }
            })
            .await;
        // Stopping blocks for up to a few seconds: off the caller's executor.
        let (done, stopped) = oneshot::channel();
        std::thread::spawn(move || {
            let _ = done.send(core.stop());
        });
        let released = stopped.await.unwrap_or(false);
        match ran {
            Ok(Ok(pass)) => PassResult {
                outcome: PassOutcome::Done,
                notices: pass
                    .notices
                    .into_iter()
                    .map(|n| PassedNotice {
                        notice: Notification::from(n.notice),
                        photo: n.photo,
                        group_photo: n.group_photo,
                    })
                    .collect(),
                me: Some(pass.me.to_vec()),
                badge: Some(pass.badge),
                frames: pass.frames,
                released,
            },
            Ok(Err(PassError::Busy)) => outcome(PassOutcome::Busy, released),
            Ok(Err(PassError::NoAccount)) => outcome(PassOutcome::NoAccount, released),
            Ok(Err(PassError::Failed(reason))) => failed(reason, released),
            Err(_) => failed("the core stopped".into(), released),
        }
    }
}

impl Default for NotificationPass {
    fn default() -> Self {
        Self::new()
    }
}

fn outcome(outcome: PassOutcome, released: bool) -> PassResult {
    PassResult {
        outcome,
        notices: Vec::new(),
        me: None,
        badge: None,
        frames: 0,
        released,
    }
}

fn failed(reason: String, released: bool) -> PassResult {
    outcome(PassOutcome::Failed { reason }, released)
}
