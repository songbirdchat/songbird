//! A phone (or desktop) with no screen, for the stack tests.
#![allow(
    dead_code,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "each test uses some of it; the tone's samples are computed in floats"
)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt as _;
use songbird_ffi::media::{AudioInput, LiveKitMedia};
use songbird_session::{
    Account, CallMedia, CallState, ChatItem, Config, Core, CoreEvent, Endpoint, HistoryState,
    Lifecycle, Link, MessageBody, MessageItem, Pass, PassError, Received, Runs,
};
use tokio::sync::broadcast;
use tokio::time::timeout;

use super::{Keychain, random_key, until};

/// A phone with no screen: a core, its events, and where it keeps its data.
pub struct Phone {
    pub name: &'static str,
    pub core: Core,
    pub events: broadcast::Receiver<CoreEvent>,
    dir: PathBuf,
    key: [u8; 32],
}

/// The sample rate the test media sends and reads.
pub const RATE: u32 = 48_000;

/// Closed profiles need contact access. Establish all three bindings before
/// the group scenario, leaving unfamiliar-member consent to `private_groups`.
pub async fn group_contacts(a: &mut Phone, b: &mut Phone, c: &mut Phone) {
    async fn exchange(from: &Phone, to: &mut Phone) {
        let sender = from.core.account().get().unwrap().id;
        let recipient = to.core.account().get().unwrap().id;
        let id = from
            .core
            .send_text(recipient, "contact".into(), None)
            .await
            .unwrap();
        to.event(30, |e| matches!(e, CoreEvent::Received(Received::Message(m)) if m.id == id && m.author == sender).then_some(())).await;
        to.core.accept_request(sender).await.unwrap();
    }
    for p in [&*a, &*b, &*c] {
        p.core.set_app_focused(true);
        p.core
            .set_profile(p.name.to_owned(), String::new())
            .await
            .unwrap();
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    exchange(b, a).await;
    exchange(c, a).await;
    exchange(c, b).await;
}

/// A phone whose app is closed, with its data.
pub struct Closed {
    name: &'static str,
    dir: PathBuf,
    key: [u8; 32],
}

impl Closed {
    /// The app is opened again.
    pub async fn open(self, endpoint: &Endpoint) -> Phone {
        let phone = Phone::start_keyed(self.name, self.dir, endpoint, self.key).await;
        phone.core.set_app_focused(true);
        phone
    }

    /// Android starts the app for a moment in the background: it runs, and isn't connected.
    pub async fn start_unconnected(self, endpoint: &Endpoint) -> Phone {
        let (runs, connect) = (Runs::Phone, false);
        Phone::start_inner(self.name, self.dir, endpoint, None, self.key, runs, connect).await
    }

    /// A push came: what iOS's notification extension does with it, on the same data.
    pub async fn pass(&self, endpoint: &Endpoint) -> Result<Pass, PassError> {
        self.runs(endpoint, true).await
    }

    /// No push came, and the system gives the app a moment in the background.
    pub async fn look(&self, endpoint: &Endpoint) -> Result<Pass, PassError> {
        self.runs(endpoint, false).await
    }

    async fn runs(&self, endpoint: &Endpoint, woken: bool) -> Result<Pass, PassError> {
        let core = Arc::new(
            Core::start(
                Arc::new(Keychain(self.key)),
                Config {
                    data_dir: self.dir.clone(),
                    endpoint: endpoint.clone(),
                    media: None,
                    runs: Runs::Pass,
                    connect: woken,
                },
            )
            .unwrap(),
        );
        let (_cut, never) = tokio::sync::watch::channel(false);
        let worker = Arc::clone(&core);
        let pass = core
            .handle()
            .spawn(async move {
                let budget = Duration::from_secs(20);
                if woken {
                    return worker.pass(budget, never).await;
                }
                let looked = worker.look(budget, never).await;
                assert_eq!(
                    worker.link().get(),
                    Link::Off,
                    "the app's own connection stays closed"
                );
                looked
            })
            .await
            .unwrap();
        tokio::task::spawn_blocking(move || core.stop())
            .await
            .unwrap();
        pass
    }
}

impl Phone {
    /// Wait until the initial archive can no longer race live message delivery.
    pub async fn wait_for_history(&self) {
        until(&mut self.core.history().changes(), 120, |h| match h {
            HistoryState::Done { .. } => Some(()),
            HistoryState::Failed => panic!("the history didn't come over"),
            _ => None,
        })
        .await;
    }

    /// Stops the core and waits for it, as the app does at the end of the process. A core only
    /// dropped stops in the background, and its threads (libwebrtc's among them) can still run
    /// while the test process exits, which then crashes.
    pub async fn stop(self) {
        let Self { core, .. } = self;
        tokio::task::spawn_blocking(move || core.stop())
            .await
            .unwrap();
    }

    /// The app is closed and opened again: the same data, a new process.
    pub async fn restart(self, endpoint: &Endpoint) -> Self {
        self.close().await.open(endpoint).await
    }

    /// The app is closed: nothing of it runs until [`Closed::open`].
    pub async fn close(self) -> Closed {
        let closed = Closed {
            name: self.name,
            dir: self.dir.clone(),
            key: self.key,
        };
        self.stop().await;
        closed
    }

    pub async fn start(name: &'static str, dir: PathBuf, endpoint: &Endpoint) -> Self {
        Self::start_with(name, dir, endpoint, None).await
    }

    /// A phone whose vault key is `key`: started again later with the same key, it opens the
    /// same account (as an app does after being closed).
    pub async fn start_keyed(
        name: &'static str,
        dir: PathBuf,
        endpoint: &Endpoint,
        key: [u8; 32],
    ) -> Self {
        Self::start_inner(name, dir, endpoint, None, key, Runs::Phone, true).await
    }

    /// The same on a computer, which no push ever wakes.
    pub async fn start_computer(name: &'static str, dir: PathBuf, endpoint: &Endpoint) -> Self {
        Self::start_inner(
            name,
            dir,
            endpoint,
            None,
            random_key(),
            Runs::Computer,
            true,
        )
        .await
    }

    /// A phone that joins calls: LiveKit media fed PCM instead of a microphone.
    pub async fn with_media(
        name: &'static str,
        dir: PathBuf,
        endpoint: &Endpoint,
    ) -> (Self, Arc<LiveKitMedia>) {
        let media = Arc::new(LiveKitMedia::new(AudioInput::Pcm {
            sample_rate: RATE,
            channels: 1,
        }));
        let m: Arc<dyn CallMedia> = media.clone();
        (Self::start_with(name, dir, endpoint, Some(m)).await, media)
    }

    async fn start_with(
        name: &'static str,
        dir: PathBuf,
        endpoint: &Endpoint,
        media: Option<Arc<dyn CallMedia>>,
    ) -> Self {
        Self::start_inner(name, dir, endpoint, media, random_key(), Runs::Phone, true).await
    }

    async fn start_inner(
        name: &'static str,
        dir: PathBuf,
        endpoint: &Endpoint,
        media: Option<Arc<dyn CallMedia>>,
        key: [u8; 32],
        runs: Runs,
        connect: bool,
    ) -> Self {
        let core = Core::start(
            Arc::new(Keychain(key)),
            Config {
                data_dir: dir.clone(),
                endpoint: endpoint.clone(),
                media,
                runs,
                connect,
            },
        )
        .unwrap();
        // The app's in-memory log, so a wait that times out can say what the cores logged.
        songbird_session::install_app_log();
        let events = core.events();
        let state = until(&mut core.lifecycle().changes(), 20, |s| {
            (*s != Lifecycle::Starting).then(|| s.clone())
        })
        .await;
        assert_eq!(state, Lifecycle::Ready, "{name} didn't start");
        Self {
            name,
            core,
            events,
            dir,
            key,
        }
    }

    /// Registers with `username`, then waits for its keys and its connection.
    pub async fn register(&mut self, username: &str) -> Account {
        self.register_invited(username, None).await
    }

    /// The local development backend can require a single-use invite.
    pub async fn register_invited(&mut self, username: &str, invite: Option<String>) -> Account {
        let account = self
            .core
            .register_with_username(invite, username.into())
            .await
            .unwrap();
        self.event(30, |e| (*e == CoreEvent::Published).then_some(()))
            .await;
        until(&mut self.core.link().changes(), 30, |l| {
            (*l == Link::Connected).then_some(())
        })
        .await;
        account
    }

    /// The next event `pick` takes, within `secs`.
    pub async fn event<T>(
        &mut self,
        secs: u64,
        mut pick: impl FnMut(&CoreEvent) -> Option<T>,
    ) -> T {
        let name = self.name;
        // Events a lagging receiver missed: one of them may have been the one waited for.
        let mut missed = 0u64;
        timeout(Duration::from_secs(secs), async {
            loop {
                match self.events.recv().await {
                    Ok(e) => {
                        if let Some(t) = pick(&e) {
                            return t;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(n)) => missed += n,
                    Err(broadcast::error::RecvError::Closed) => panic!("{name}'s core stopped"),
                }
            }
        })
        .await
        .unwrap_or_else(|_| {
            let log = songbird_session::support_log();
            let tail: Vec<&str> = log.lines().rev().take(80).collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            panic!(
                "{name} waited {secs} s for an event ({missed} missed by lagging); the cores' \
                 last log lines:\n{}",
                tail.join("\n")
            )
        })
    }

    /// Waits for a message from `from` and answers its id.
    pub async fn receives(&mut self, from: [u8; 16]) -> [u8; 16] {
        self.event(30, |e| match e {
            CoreEvent::Received(Received::Message(m)) if m.author == from => Some(m.id),
            _ => None,
        })
        .await
    }

    /// The call once it reaches a state `pick` takes, within `secs`.
    pub async fn call_until(
        &self,
        secs: u64,
        mut pick: impl FnMut(&CallState) -> bool,
    ) -> CallState {
        until(&mut self.core.call().changes(), secs, |c| {
            c.as_ref().filter(|c| pick(c)).cloned()
        })
        .await
    }

    /// The chat list once `pick` takes it.
    pub async fn chats_until<R>(&self, pick: impl FnMut(&Vec<ChatItem>) -> Option<R>) -> R {
        until(&mut self.core.chats().changes(), 30, pick).await
    }

    /// The open conversation once `pick` takes its messages.
    pub async fn conversation_until<R>(
        &self,
        mut pick: impl FnMut(&[MessageItem]) -> Option<R>,
    ) -> R {
        until(&mut self.core.conversation().changes(), 30, |c| {
            pick(&c.messages)
        })
        .await
    }
}

pub fn text(m: &MessageItem) -> &str {
    match &m.body {
        MessageBody::Text { text, .. } => text,
        _ => "",
    }
}

/// Sends a 440 Hz tone into whatever call `media` is in, until the task is aborted.
pub fn tone(media: &Arc<LiveKitMedia>) -> tokio::task::JoinHandle<()> {
    let media = Arc::clone(media);
    tokio::spawn(async move {
        let mut n: u64 = 0;
        let mut tick = tokio::time::interval(Duration::from_millis(10));
        loop {
            tick.tick().await;
            let pcm: Vec<i16> = (0..u64::from(RATE / 100))
                .map(|i| {
                    let t = (n + i) as f64 / f64::from(RATE);
                    (8000.0 * (2.0 * std::f64::consts::PI * 440.0 * t).sin()) as i16
                })
                .collect();
            n += u64::from(RATE / 100);
            media.send_pcm(&pcm).await;
        }
    })
}

/// Whether the other side's audio carries the tone within `secs`: a frame louder than silence
/// or concealment, after the first second (the decoder conceals lost frames by repeating the
/// last good audio for a moment).
pub async fn hears_tone(media: &LiveKitMedia, secs: u64) -> bool {
    hears_participant(media, secs, None).await
}

/// A previous room may still have tracks in the receiver.
pub async fn hears_participant(media: &LiveKitMedia, secs: u64, expected: Option<&str>) -> bool {
    let mut tracks = media.remote_audio().expect("remote audio is read once");
    timeout(Duration::from_secs(secs), async {
        let audio = loop {
            let (identity, audio) = tracks.recv().await?;
            if expected.is_none_or(|id| id == identity) {
                break audio;
            }
        };
        let mut frames = Box::pin(audio.frames(RATE, 1));
        let mut skip = 100;
        while let Some(f) = frames.next().await {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            if f.samples.iter().any(|s| s.unsigned_abs() > 4000) {
                return Some(());
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
    .is_some()
}
