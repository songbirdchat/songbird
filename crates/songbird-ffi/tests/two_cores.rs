//! Two cores and no UI (PHX-plan.md, M1's gate): each a real `songbird_session::Core` with its
//! vault, store, delivery connection, `Messenger` actor and call controller, and LiveKit media
//! fed PCM instead of a microphone. They register, exchange messages with receipts, and call
//! each other with real encrypted audio, against the real `songbird-api` and
//! `songbird-delivery` binaries on the compose stack.
//!
//! Needs the stack (`cargo xtask compose up`) and its settings in the environment, as CI's
//! compose job sets them: `SONGBIRD_TEST_SURREALDB(_USER, _PASS)`, `SONGBIRD_TEST_VALKEY`,
//! `SONGBIRD_TEST_VALKEY_JOBS`, `SONGBIRD_TEST_RUSTFS(_ACCESS_KEY, _SECRET_KEY)` and
//! `SONGBIRD_TEST_LIVEKIT(_KEY, _SECRET)`; and the servers built from the main workspace
//! (`cargo build -p songbird-api -p songbird-delivery`), found in `target/debug` or at
//! `SONGBIRD_TEST_API_BIN` and `SONGBIRD_TEST_DELIVERY_BIN`. Skipped without them unless
//! `SONGBIRD_REQUIRE_STACK` is set.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    reason = "tests"
)]

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt as _;
use songbird_ffi::media::{AudioInput, LiveKitMedia};
use songbird_session::{
    Account, CallDirection, CallError, CallPhase, CallState, Changes, Config, Core, CoreError, CoreEvent,
    EndReason, Endpoint, Lifecycle, Link, MessengerError, Platform, PlatformError, Received,
    Status, VaultKey,
};
use tokio::sync::broadcast;
use tokio::time::timeout;

mod common;

use common::{Keychain, random_key, servers, until};

// ---------------------------------------------------------------------- a core

/// A device: its core, its media and where it keeps its data.
struct Device {
    name: &'static str,
    core: Option<Core>,
    media: Arc<LiveKitMedia>,
    events: broadcast::Receiver<CoreEvent>,
    key: [u8; 32],
    dir: PathBuf,
    endpoint: Endpoint,
}

const RATE: u32 = 48_000;

impl Device {
    fn start(name: &'static str, dir: PathBuf, endpoint: &Endpoint, key: [u8; 32]) -> Self {
        let media = Arc::new(LiveKitMedia::new(AudioInput::Pcm {
            sample_rate: RATE,
            channels: 1,
        }));
        let core = Core::start(
            Arc::new(Keychain(key)),
            Config {
                data_dir: dir.clone(),
                endpoint: endpoint.clone(),
                media: Some(media.clone()),
            },
        )
        .unwrap();
        let events = core.events();
        Self {
            name,
            core: Some(core),
            media,
            events,
            key,
            dir,
            endpoint: endpoint.clone(),
        }
    }

    fn core(&self) -> &Core {
        self.core.as_ref().unwrap()
    }

    async fn ready(&self) {
        let state = until(&mut self.core().lifecycle().changes(), 20, |s| {
            (*s != Lifecycle::Starting).then(|| s.clone())
        })
        .await;
        assert_eq!(state, Lifecycle::Ready, "{} didn't start", self.name);
    }

    /// Registers, then waits for its keys to be published and its connection to be up.
    async fn register(&mut self) -> Account {
        let account = self.core().register(None).await.unwrap();
        self.event(30, |e| (*e == CoreEvent::Published).then_some(()))
            .await;
        until(&mut self.core().link().changes(), 30, |l| {
            (*l == Link::Connected).then_some(())
        })
        .await;
        account
    }

    /// The next event `pick` takes, within `secs`.
    async fn event<T>(&mut self, secs: u64, mut pick: impl FnMut(&CoreEvent) -> Option<T>) -> T {
        let name = self.name;
        timeout(Duration::from_secs(secs), async {
            loop {
                match self.events.recv().await {
                    Ok(e) => {
                        if let Some(t) = pick(&e) {
                            return t;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => panic!("{name}'s events ended"),
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{name} waited {secs} s for an event"))
    }

    /// A message from `from` with `text`.
    async fn receives(&mut self, from: [u8; 16], text: &str) {
        let got = self
            .event(30, |e| match e {
                CoreEvent::Received(Received::Message(m)) if m.author == from => {
                    Some(m.text.clone())
                }
                _ => None,
            })
            .await;
        assert_eq!(got, text);
    }

    /// The call reaching a state `pick` takes, within `secs`.
    async fn call_until(&self, secs: u64, mut pick: impl FnMut(&CallState) -> bool) -> CallState {
        until(&mut self.core().call().changes(), secs, |c| {
            c.as_ref().filter(|c| pick(c)).cloned()
        })
        .await
    }

    /// Stops the core, as the app does at the end of the process.
    async fn stop(&mut self) {
        if let Some(core) = self.core.take() {
            tokio::task::spawn_blocking(move || core.stop())
                .await
                .unwrap();
        }
    }

    /// Starts the core again over the same data and vault key.
    async fn restart(&mut self) {
        self.stop().await;
        *self = Self::start(self.name, self.dir.clone(), &self.endpoint, self.key);
        self.ready().await;
    }

    /// Sends a 440 Hz tone into whatever call this device is in, until the test ends.
    fn tone(&self) -> tokio::task::JoinHandle<()> {
        let media = Arc::clone(&self.media);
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
}


/// Whether the other side's audio carries the tone within `secs`: a frame louder than silence
/// or concealment, after the first second (the decoder conceals lost frames by repeating the
/// last good audio for a moment).
async fn hears_tone(media: &LiveKitMedia, secs: u64) -> bool {
    let mut tracks = media.remote_audio().expect("remote audio is read once");
    timeout(Duration::from_secs(secs), async {
        let (_, audio) = tracks.recv().await?;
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


// ---------------------------------------------------------------------- the gate

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_cores_exchange_messages_and_a_call_with_no_ui() {
    let Some(stack) = servers().await else {
        eprintln!("two_cores: no stack, skipped");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut alice = Device::start("alice", data.path().join("alice"), ep, random_key());
    let mut bob = Device::start("bob", data.path().join("bob"), ep, random_key());
    let mut carol = Device::start("carol", data.path().join("carol"), ep, random_key());
    alice.ready().await;
    bob.ready().await;
    carol.ready().await;
    let a = alice.register().await;
    let b = bob.register().await;
    let c = carol.register().await;
    assert_ne!(a.id, b.id);

    // --- Messages, with delivery and read receipts.
    let first = alice
        .core()
        .send_text(b.id, "hello bob".into(), None)
        .await
        .unwrap();
    bob.receives(a.id, "hello bob").await;
    let delivered = alice
        .event(30, |e| match e {
            CoreEvent::Received(Received::Status { id, status }) if *id == first => Some(*status),
            _ => None,
        })
        .await;
    assert_eq!(delivered, Status::Delivered);
    // A stranger's first message is a request until it is accepted.
    assert!(bob.core().is_request(a.id).await.unwrap());
    bob.core().accept_request(a.id).await.unwrap();
    assert!(!bob.core().is_request(a.id).await.unwrap());
    bob.core().send_text(a.id, "hi alice".into(), None).await.unwrap();
    alice.receives(b.id, "hi alice").await;
    bob.core().mark_read(a.id).await.unwrap();
    alice
        .event(30, |e| match e {
            CoreEvent::Received(Received::Status { id, status })
                if *id == first && *status == Status::Read =>
            {
                Some(())
            }
            _ => None,
        })
        .await;
    let chats = until(&mut bob.core().chats().changes(), 30, |c| {
        (c.len() == 1).then(|| c.clone())
    })
    .await;
    assert_eq!(chats[0].id, a.id);
    let texts: Vec<String> = bob
        .core()
        .messages(a.id, None, 10)
        .await
        .unwrap()
        .into_iter()
        .map(text_of)
        .collect();
    assert_eq!(texts, ["hello bob", "hi alice"]);

    // --- A stranger's call never rings.
    carol
        .core()
        .send_text(b.id, "hi, it's carol".into(), None)
        .await
        .unwrap();
    bob.receives(c.id, "hi, it's carol").await;
    // Without bob's access key carol has no contact proof: the server refuses the call
    // (§8.6), so nothing reaches bob.
    let refused = carol.core().start_call(b.id, false).await;
    assert!(
        matches!(
            refused,
            Err(CoreError::Call(CallError::Core(MessengerError::Server(
                404
            ))))
        ),
        "a stranger's call was placed: {refused:?}"
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(bob.core().call().get(), None, "a stranger's call rang");
    let _ = carol.core().hang_up();
    // Accepted, and answered: carol now holds bob's access key.
    bob.core().accept_request(c.id).await.unwrap();
    bob.core().send_text(c.id, "hi carol".into(), None).await.unwrap();
    carol.receives(b.id, "hi carol").await;

    // --- A call with encrypted audio both ways and verified hellos.
    let tones = [alice.tone(), bob.tone(), carol.tone()];
    let call = alice.core().start_call(b.id, false).await.unwrap();
    assert_eq!(
        alice.core().call().get().map(|s| s.phase),
        Some(CallPhase::Ringing)
    );
    let ringing = bob.call_until(30, |s| s.phase == CallPhase::Incoming).await;
    assert_eq!((ringing.id, ringing.peer), (call, Some(a.id)));
    bob.core().answer_call().await.unwrap();
    // Each side names the other once its hello checks out, and both see the same code.
    let at_bob = bob
        .call_until(30, |s| {
            s.phase == CallPhase::Connected
                && s.participants.iter().any(|p| p.account == Some(a.id))
        })
        .await;
    let at_alice = alice
        .call_until(30, |s| {
            s.phase == CallPhase::Connected
                && s.participants.iter().any(|p| p.account == Some(b.id))
        })
        .await;
    assert!(at_alice.code.is_some());
    assert_eq!(at_alice.code, at_bob.code, "both sides see one code");
    assert!(
        hears_tone(&bob.media, 30).await,
        "bob didn't hear alice's audio"
    );
    assert!(
        hears_tone(&alice.media, 30).await,
        "alice didn't hear bob's audio"
    );

    // --- Busy: carol calls bob while bob is in the call.
    carol.core().start_call(b.id, false).await.unwrap();
    let busy = carol
        .call_until(30, |s| matches!(s.phase, CallPhase::Ended(_)))
        .await;
    assert_eq!(busy.phase, CallPhase::Ended(EndReason::Busy));
    assert_eq!(bob.core().call().get().map(|s| s.id), Some(call));

    // --- Hanging up ends it on both sides.
    bob.core().hang_up().unwrap();
    assert_eq!(
        bob.call_until(10, |s| matches!(s.phase, CallPhase::Ended(_)))
            .await
            .phase,
        CallPhase::Ended(EndReason::Hangup)
    );
    assert_eq!(
        alice
            .call_until(30, |s| matches!(s.phase, CallPhase::Ended(_)))
            .await
            .phase,
        CallPhase::Ended(EndReason::Hangup)
    );
    for t in tones {
        t.abort();
    }

    // --- The history records each side's call as it ended (PHX-M2: the Calls tab).
    let history = until(&mut bob.core().call_history().changes(), 10, |h| {
        h.iter().find(|r| r.id == call).cloned()
    })
    .await;
    assert_eq!((history.chat, history.direction), (a.id, CallDirection::Incoming));
    assert!(!history.group && !history.video);
    let history = until(&mut alice.core().call_history().changes(), 10, |h| {
        h.iter().find(|r| r.id == call).cloned()
    })
    .await;
    assert_eq!((history.chat, history.direction), (b.id, CallDirection::Outgoing));
    // Carol's call to a busy bob is in her history as an outgoing call that never connected.
    let busy_call = until(&mut carol.core().call_history().changes(), 10, |h| {
        h.first().cloned()
    })
    .await;
    assert_eq!((busy_call.direction, busy_call.secs), (CallDirection::Outgoing, 0));

    // --- A restarted core keeps its account, its keys and its messages.
    alice.restart().await;
    assert_eq!(alice.core().account().get(), Some(a));
    let texts: Vec<String> = alice
        .core()
        .messages(b.id, None, 10)
        .await
        .unwrap()
        .into_iter()
        .map(text_of)
        .collect();
    assert_eq!(texts, ["hello bob", "hi alice"]);
    until(&mut alice.core().link().changes(), 30, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
    alice
        .core()
        .send_text(b.id, "back again".into(), None)
        .await
        .unwrap();
    bob.receives(a.id, "back again").await;
    bob.core()
        .send_text(a.id, "welcome back".into(), None)
        .await
        .unwrap();
    alice.receives(b.id, "welcome back").await;

    for d in [&mut alice, &mut bob, &mut carol] {
        d.stop().await;
    }
}

/// A message's text, as the conversation shows it.
fn text_of(m: songbird_session::MessageItem) -> String {
    match m.body {
        songbird_session::MessageBody::Text { text, .. } => text,
        other => songbird_session::preview(&other),
    }
}
