//! The notification extension's pass: a put-away iPhone's app has stopped its
//! core, a message comes, and the extension's headless core opens the store the app left,
//! takes the message, sends the Delivered receipt and says the notice, then stops, letting the
//! store go. Here through `NotificationPass`, as the extension calls it, on a store the app's
//! own core made, against the real `songbird-api` and `songbird-delivery` on the compose stack:
//!
//! - the notice names the sender and says the text; the sender sees Delivered;
//! - with "Hide notification content" on, it says only "Songbird" and names no one;
//! - while the app's core has the store, the pass yields and changes nothing;
//! - the app, started again, has each message once (nothing delivered twice);
//! - after a delayed reopen, the first events carry the saved icon, privacy setting,
//!   chats, live wallpaper and framing, account and connection state.
//!
//! Needs the stack and its settings in the environment (see `common`); skipped without them
//! unless `SONGBIRD_REQUIRE_STACK` is set.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    reason = "tests"
)]

mod common;

use std::path::Path;
use std::sync::Arc;

use common::phone::Phone;
use common::{random_key, servers};
use songbird_ffi::pass::{NotificationPass, PassOutcome, PassResult};
use songbird_ffi::{CoreConfig, CoreState, KeyAnswer, LinkState, PlatformHost, SongbirdCore};
use songbird_session::{
    CoreEvent, Endpoint, MessageBody, Received, SceneFrame, SceneImage, Status,
};

/// The Keychain as the extension reads it: the app's key, never a new one.
struct AppKey([u8; 32]);

impl PlatformHost for AppKey {
    fn vault_key(&self) -> KeyAnswer {
        KeyAnswer {
            key: self.0.to_vec(),
            reason: String::new(),
        }
    }
}

/// The extension's configuration: the app's data directory and server.
fn config(dir: &Path, ep: &Endpoint) -> CoreConfig {
    CoreConfig {
        data_dir: dir.to_string_lossy().into_owned(),
        api: ep.api.clone(),
        api_name: ep.api_name.clone(),
        ws_addr: ep.ws_addr.clone(),
        ws_name: ep.ws_name.clone(),
        billing: ep.billing.clone(),
        proxy: ep.proxy.clone(),
        content_relay: ep.content_relay.clone(),
        push_key: ep.push_key.map(|k| k.to_vec()),
        media: false,
        connect: true,
        dev_ca: ep.dev_ca.clone(),
    }
}

/// One pass, as the extension runs it (a 20 s budget).
async fn pass(dir: &Path, ep: &Endpoint, key: [u8; 32]) -> PassResult {
    NotificationPass::new()
        .run(Arc::new(AppKey(key)), config(dir, ep), 20_000)
        .await
}

/// A push can only be issued after delivery accepted the message. In particular,
/// a send during reconnect may return an ID while it is still in the local outbox.
async fn wait_for_send(phone: &Phone, author: [u8; 16], id: [u8; 16]) {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let message = phone.core.message(author, id).await.unwrap().unwrap();
            if message.status != Status::Sending {
                assert_eq!(message.status, Status::Sent);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("sender stayed offline");
}

/// The texts of the chat with `with`, as the app shows them.
async fn texts(phone: &Phone, with: [u8; 16]) -> Vec<String> {
    phone
        .core
        .messages(with, None, 100)
        .await
        .unwrap()
        .into_iter()
        .filter_map(|m| match m.body {
            MessageBody::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

async fn first<T: Send + 'static>(stream: Arc<boltffi::EventSubscription<T>>) -> T {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            if let Some(value) = stream.pop_event() {
                return value;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("missing initial view")
}

#[allow(
    clippy::manual_assert_eq,
    reason = "do not dump an entire movie on a mismatch"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pass_shows_who_wrote_and_what_and_the_sender_sees_delivered() {
    let Some(mut stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let ben_dir = data.path().join("ben");
    let ben_key = random_key();
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
    let mut ben = Phone::start_keyed("ben", ben_dir.clone(), ep, ben_key).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("ana{suffix}")).await;
    let b = ben.register(&format!("ben{suffix}")).await;

    // They talk, so Ben's chat with Ana is accepted (not a message request).
    ana.core
        .send_text(b.id, "hello ben".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    ben.core.accept_request(a.id).await.unwrap();
    ben.core
        .send_text(a.id, "hi ana".into(), None)
        .await
        .unwrap();
    ana.receives(b.id).await;

    // A real video pack on the recipient. The first list delivered to a
    // notification tap must point to this item, even after a headless pass.
    let video = include_bytes!("../../../apps/desktop/src/chat/fixtures/live-20s.mp4");
    let frame = SceneFrame {
        x: 820,
        y: 120,
        zoom: 175,
        strength: 35,
    };
    let scene = ben
        .core
        .scene_from_photo(
            a.id,
            SceneImage {
                bytes: video.to_vec(),
                width: 320,
                height: 180,
            },
            frame,
            false,
        )
        .await
        .unwrap();
    let item = scene.items.first().unwrap().object;

    assert!(ben.core.set_chat_tone(a.id, "unknown".into()).is_err());
    let imported = ben
        .core
        .import_sound(
            false,
            "Local".into(),
            include_bytes!("../../../design/sounds/chirp.wav").to_vec(),
        )
        .await
        .unwrap();
    assert!(ben.core.set_chat_ringtone(a.id, imported.clone()).is_err());
    ben.core.set_chat_ringtone(a.id, "Robin".into()).unwrap();
    ben.core.set_chat_tone(a.id, imported.clone()).unwrap();
    // While Ben's app has the store, a pass yields to it and takes nothing.
    let busy = pass(&ben_dir, ep, ben_key).await;
    assert_eq!(busy.outcome, PassOutcome::Busy);
    assert_eq!(busy.notices, []);
    assert!(busy.released);

    // Ben puts the phone away: the app stops its core, closing the store.
    ben.stop().await;
    let start = std::time::Instant::now();
    let sent = ana
        .core
        .send_text(b.id, "are you there".into(), None)
        .await
        .unwrap();

    // The push wakes the extension: its pass takes the message and says who wrote and what.
    wait_for_send(&ana, a.id, sent).await;
    let wake = std::time::Instant::now();
    let result = pass(&ben_dir, ep, ben_key).await;
    let pass_time = wake.elapsed();
    let to_notice = start.elapsed();
    assert_eq!(result.outcome, PassOutcome::Done, "{result:?}");
    assert!(
        result.released,
        "the store was let go before the pass answered"
    );
    assert_eq!(result.me.as_deref(), Some(b.id.as_slice()));
    let [shown] = result.notices.as_slice() else {
        panic!("one notice: {:?}", result.notices);
    };
    assert_eq!(shown.notice.body, "are you there");
    assert_eq!(shown.notice.tone, imported);
    assert_ne!(shown.notice.title, songbird_session::PRIVATE_TITLE);
    assert_eq!(shown.notice.from.as_deref(), Some(a.id.as_slice()));
    assert!(!shown.notice.group);

    // Ana sees Delivered without Ben's app running.
    let status = ana
        .event(30, |e| match e {
            CoreEvent::Received(Received::Status { id, status }) if *id == sent => Some(*status),
            _ => None,
        })
        .await;
    assert_eq!(status, Status::Delivered);
    // Aggregate timings for the local fixture only. No APNs transit here.
    #[allow(clippy::print_stderr, reason = "opt-in local measurement")]
    if std::env::var_os("SONGBIRD_NOTIFICATION_TIMINGS").is_some() {
        eprintln!(
            "pass_us={} send_to_notice_us={} sender_observed_delivered_us={}",
            pass_time.as_micros(),
            to_notice.as_micros(),
            start.elapsed().as_micros()
        );
    }

    // Reopen with the services gone, as on a notification tap with no signal.
    stack.stop_lab();
    let ep = &stack.endpoint;
    let ben = Phone::start_keyed("ben", ben_dir.clone(), ep, ben_key).await;
    assert_eq!(
        texts(&ben, a.id)
            .await
            .iter()
            .filter(|t| *t == "are you there")
            .count(),
        1,
        "the app has the message the pass took, once"
    );
    // The local bytes remain available without another download.
    assert!(ben.core.pack_item(scene.id, item).await.unwrap() == video.as_slice());
    stack.launch_all().await;
    let ep = &stack.endpoint;
    ben.core.reconnect().unwrap();
    ana.core.reconnect().unwrap();
    // Ben hides notification content, then puts the phone away again.
    let mut hidden = ben.core.settings().get();
    hidden.hide_notification_content = true;
    hidden.app_icon = 1;
    ben.core.set_settings(hidden).await.unwrap();
    ben.stop().await;
    let secret = ana
        .core
        .send_text(b.id, "the secret".into(), None)
        .await
        .unwrap();
    wait_for_send(&ana, a.id, secret).await;
    let result = pass(&ben_dir, ep, ben_key).await;
    assert_eq!(result.outcome, PassOutcome::Done, "{result:?}");
    let [shown] = result.notices.as_slice() else {
        panic!("one notice: {:?}", result.notices);
    };
    assert_eq!(shown.notice.title, songbird_session::PRIVATE_TITLE);
    assert_eq!(shown.notice.tone, "Chirp");
    assert!(!shown.notice.body.contains("secret"));
    assert_eq!(shown.notice.from, None, "a hidden notice names no one");
    assert_eq!(shown.notice.from_name, "");
    assert!(!shown.notice.group);
    assert_eq!(shown.photo, None, "and carries no photo");
    let status = ana
        .event(30, |e| match e {
            CoreEvent::Received(Received::Status { id, status }) if *id == secret => Some(*status),
            _ => None,
        })
        .await;
    assert_eq!(status, Status::Delivered);

    // The app, back, has it once, and nothing comes again.
    let mut ben = Phone::start_keyed("ben", ben_dir.clone(), ep, ben_key).await;
    let saved = ben
        .chats_until(|chats| chats.iter().find(|c| c.id == a.id).map(|c| c.state.clone()))
        .await;
    assert_eq!(saved.scene, Some(scene.id));
    assert_eq!(saved.scene_object, item);
    assert_eq!(saved.scene_frame, frame);
    assert!(ben.core.pack_item(scene.id, item).await.unwrap() == video.as_slice());
    let texts_now = texts(&ben, a.id).await;
    assert_eq!(
        texts_now.iter().filter(|t| *t == "the secret").count(),
        1,
        "{texts_now:?}"
    );
    let again = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            if let Ok(CoreEvent::Received(Received::Message(_))) = ben.events.recv().await {
                return;
            }
        }
    })
    .await;
    assert!(again.is_err(), "nothing the pass took was delivered again");

    ana.stop().await;

    // Keep the store locked until the foreground core starts, like an extension
    // still finishing its pass. Swift acts on the first events, even if a later
    // one corrects a default icon or an empty chat list.
    let restored = SongbirdCore::start(Arc::new(AppKey(ben_key)), config(&ben_dir, ep)).unwrap();
    assert_eq!(first(restored.states()).await, CoreState::Starting);
    ben.stop().await;
    let first_settings = first(restored.settings_changes()).await;
    let first_chats = first(restored.chat_lists()).await;
    let account = first(restored.accounts()).await;
    let link = first(restored.links()).await;
    tokio::task::spawn_blocking(move || restored.stop())
        .await
        .unwrap();
    assert_eq!(first_settings.app_icon, 1);
    assert!(first_settings.hide_notification_content);
    let first_chat = first_chats
        .chats
        .iter()
        .find(|chat| chat.id == a.id)
        .unwrap();
    assert_eq!(first_chat.scene.as_deref(), Some(scene.id.as_slice()));
    assert_eq!(first_chat.scene_object, item);
    assert_eq!(first_chat.scene_frame.x, frame.x);
    assert_eq!(first_chat.scene_frame.y, frame.y);
    assert_eq!(first_chat.scene_frame.zoom, frame.zoom);
    assert_eq!(first_chat.scene_frame.strength, u16::from(frame.strength));
    assert!(account.account.is_some_and(|me| me.id == b.id));
    assert_ne!(link, LinkState::Off);
}
