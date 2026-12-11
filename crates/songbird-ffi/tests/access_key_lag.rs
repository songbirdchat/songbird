//! A contact's new access key the server doesn't know yet (D-0321): delivery checks it against
//! its copy of the directory, which follows the registry every second or so. A message sent in
//! that window was refused (`AccessRequired`) and marked failed for good, without a word in the
//! log; `chats_settings` lost a photo so on busy CI runners. It now waits in the outbox, is tried
//! again shortly, and arrives.
//!
//! The servers here follow the registry only every 10 s (the slowest allowed), so the window is
//! wide open: Ben rotates his profile key, tells Ana with a message, and Ana answers at once.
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

use common::phone::Phone;
use common::{random_key, servers_polling, until};
use songbird_session::{Account, Audience, CoreEvent, Link, Received};

/// [`Phone::register`] with longer waits: delivery takes a new device only once its copy of the
/// directory shows it, here up to 10 s, and the client's reconnects back off meanwhile.
async fn register(phone: &mut Phone, username: &str) -> Account {
    let account = phone
        .core
        .register_with_username(None, username.into())
        .await
        .unwrap();
    phone
        .event(60, |e| (*e == CoreEvent::Published).then_some(()))
        .await;
    until(&mut phone.core.link().changes(), 60, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
    account
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_sent_with_a_key_the_server_has_not_loaded_yet_still_arrives() {
    let Some(stack) = servers_polling(false, 10_000).await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = register(&mut ana, &format!("ana{suffix}")).await;
    let b = register(&mut ben, &format!("ben{suffix}")).await;

    // Ana writes first (a request); Ben accepts and answers: each now holds the other's key.
    ana.core
        .send_text(b.id, "hello ben".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    ben.core.accept_request(a.id).await.unwrap();

    // Ben narrows his About to Nobody: his profile key rotates and the new access key goes to
    // the registry, which delivery's copy of the directory shows only at its next poll.
    let mut s = ben.core.settings().get();
    s.about = Audience::Nobody;
    ben.core.set_settings(s).await.unwrap();
    // His next message carries the new key to Ana.
    ben.core
        .send_text(a.id, "hi ana".into(), None)
        .await
        .unwrap();
    ana.receives(b.id).await;

    // Ana answers at once, with the new key the server doesn't know yet.
    let id = ana
        .core
        .send_text(b.id, "the answer".into(), None)
        .await
        .unwrap();
    ben.event(30, |e| match e {
        CoreEvent::Received(Received::Message(m)) if m.author == a.id && m.id == id => Some(()),
        _ => None,
    })
    .await;
    ana.stop().await;
    ben.stop().await;
}
