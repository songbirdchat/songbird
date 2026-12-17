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

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use songbird_ffi::media::{AudioInput, LiveKitMedia};
use songbird_session::{
    Account, Broadcast, CallDirection, CallError, CallPhase, CallState, Config, Core, CoreError,
    CoreEvent, EndReason, Endpoint, Lifecycle, Link, MessengerError, Received, Status,
};
use tokio::sync::broadcast;
use tokio::time::timeout;

mod common;

use common::phone::{RATE, hears_tone};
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
                headless: false,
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
        common::phone::tone(&self.media)
    }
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
    // A stranger's first message is a request until it is accepted. Reading it tells the
    // stranger nothing ("They won't know you've seen their message until you accept").
    assert!(bob.core().is_request(a.id).await.unwrap());
    bob.core().mark_read(a.id).await.unwrap();
    let early = timeout(
        Duration::from_secs(3),
        alice.event(30, |e| match e {
            CoreEvent::Received(Received::Status { id, status })
                if *id == first && *status == Status::Read =>
            {
                Some(())
            }
            _ => None,
        }),
    )
    .await;
    assert!(
        early.is_err(),
        "a request's read receipt went before it was accepted"
    );
    // Accepted: the receipt held back goes.
    bob.core().accept_request(a.id).await.unwrap();
    assert!(!bob.core().is_request(a.id).await.unwrap());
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
    bob.core()
        .send_text(a.id, "hi alice".into(), None)
        .await
        .unwrap();
    alice.receives(b.id, "hi alice").await;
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
    bob.core()
        .send_text(c.id, "hi carol".into(), None)
        .await
        .unwrap();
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
    assert_eq!(
        (history.chat, history.direction),
        (a.id, CallDirection::Incoming)
    );
    assert!(!history.group && !history.video);
    let history = until(&mut alice.core().call_history().changes(), 10, |h| {
        h.iter().find(|r| r.id == call).cloned()
    })
    .await;
    assert_eq!(
        (history.chat, history.direction),
        (b.id, CallDirection::Outgoing)
    );
    // --- Network usage counts the call's bytes, as WebRTC counted them, once it's left (SET-15).
    let usage = timeout(Duration::from_secs(15), async {
        loop {
            let u = bob.core().network_usage().await.unwrap();
            if u.calls_sent > 0 && u.calls_received > 0 {
                return u;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the call's bytes were never counted");
    assert!(
        usage.messages_sent > 0 && usage.messages_received > 0,
        "{usage:?}"
    );
    // Carol's call to a busy bob is in her history as an outgoing call that never connected.
    let busy_call = until(&mut carol.core().call_history().changes(), 10, |h| {
        h.first().cloned()
    })
    .await;
    assert_eq!(
        (busy_call.direction, busy_call.secs),
        (CallDirection::Outgoing, 0)
    );

    // --- A broadcast list reaches only the members who saved the sender (SET-18).
    let ui_id = |id: [u8; 16]| {
        let mut b = [0u8; 8];
        b.copy_from_slice(&id[..8]);
        u64::from_be_bytes(b) | (1 << 63)
    };
    let mut settings = carol.core().settings().get();
    settings.broadcasts.push(Broadcast {
        id: 7,
        name: "Everyone".into(),
        members: vec![ui_id(a.id), ui_id(b.id)],
    });
    carol.core().set_settings(settings).await.unwrap();
    // Bob accepted carol, which shared his key; carol has no chat with alice, so no key.
    assert_eq!(
        carol
            .core()
            .send_broadcast(7, "carol's news".into())
            .await
            .unwrap(),
        (1, 1)
    );
    bob.receives(c.id, "carol's news").await;
    let mut settings = bob.core().settings().get();
    settings.broadcasts.push(Broadcast {
        id: 8,
        name: "Friends".into(),
        members: vec![ui_id(a.id), ui_id(c.id)],
    });
    bob.core().set_settings(settings).await.unwrap();
    // Alice and carol both wrote to bob, which shares their keys.
    assert_eq!(
        bob.core()
            .send_broadcast(8, "bob's news".into())
            .await
            .unwrap(),
        (2, 0)
    );
    alice.receives(b.id, "bob's news").await;
    carol.receives(b.id, "bob's news").await;
    assert!(
        bob.core()
            .send_broadcast(99, "nobody".into())
            .await
            .is_err(),
        "a list that isn't there was sent to"
    );

    // --- Nudges: bob turned them off for carol, so hers never show; alice's do (SET-20).
    bob.core().set_chat_nudges(c.id, false).unwrap();
    assert_eq!(bob.core().nudges_off().await.unwrap(), vec![c.id]);
    carol.core().nudge(b.id).await.unwrap();
    alice.core().nudge(b.id).await.unwrap();
    let from = bob
        .event(30, |e| match e {
            CoreEvent::Received(Received::Nudge { account }) => Some(*account),
            _ => None,
        })
        .await;
    assert_eq!(
        from, a.id,
        "carol's nudge got through with nudges off for her"
    );
    let late = timeout(
        Duration::from_secs(3),
        bob.event(10, |e| match e {
            CoreEvent::Received(Received::Nudge { account }) if *account == c.id => Some(()),
            _ => None,
        }),
    )
    .await;
    assert!(
        late.is_err(),
        "carol's nudge got through with nudges off for her"
    );
    // And bob can't nudge someone he turned them off for.
    assert!(bob.core().nudge(c.id).await.is_err());
    bob.core().set_chat_nudges(c.id, true).unwrap();
    assert_eq!(
        bob.core().nudges_off().await.unwrap(),
        Vec::<[u8; 16]>::new()
    );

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
    // The broadcast arrived in alice's chat with bob like any message.
    assert_eq!(texts, ["hello bob", "hi alice", "bob's news"]);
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
    // Contacts write sealed (D-0330): the core sent these unsigned, on connections of their
    // own, and the server took them on the sealed path; requests (carol's) never are.
    assert!(
        stack.api_counter("api_sealed_sends").await >= 2,
        "the contacts' messages went sealed"
    );
    assert_eq!(stack.api_counter("api_sealed_refused").await, 0);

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
