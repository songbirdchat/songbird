//! Delivered receipts go through the store (D-0340): kept with the message as it arrives, then
//! sent off the delivery path, one per sender, and kept for the next connect or tick when they
//! don't go. Here the sender also linked a device since the recipient last fetched his list.
//! (The loss this fixes, a receipt whose one send failed, needs a failed request at the right
//! moment, which the stack can't stage; `messenger::receipts` tests the queue itself.)
//! Real cores against the real `songbird-api` and `songbird-delivery` on the compose stack.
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
use common::{random_key, servers};
use songbird_session::{CoreEvent, LinkStep, Received, Status};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_receipt_reaches_a_sender_whose_devices_changed() {
    let Some(stack) = servers().await else {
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
    let a = ana.register(&format!("ana{suffix}")).await;
    let b = ben.register(&format!("ben{suffix}")).await;

    // They talk: Ana's phone keeps Ben's device list (his phone alone).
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

    // Ben links a desktop. Ana's copy of his devices is now one short.
    let mut desk = Phone::start("ben's desktop", data.path().join("desk"), ep).await;
    let code = desk.core.link_code().await.unwrap();
    let (accepted, linked) = tokio::join!(desk.core.accept_link(), ben.core.link_device(code));
    linked.unwrap();
    assert!(matches!(accepted.unwrap(), LinkStep::Linked(_)));
    // Linked answers before the desktop has published its keys. Until it has, nothing can be
    // sealed to it: Ana's receipt would fail with no session and wait for her next tick (60 s),
    // a different case from the one this test is about (a changed list, a 409).
    desk.event(30, |e| (*e == CoreEvent::Published).then_some(()))
        .await;

    // Ben writes from his phone; Ana's receipt meets the changed list and still arrives.
    let sent = ben
        .core
        .send_text(a.id, "new desk".into(), None)
        .await
        .unwrap();
    ana.receives(b.id).await;
    let status = ben
        .event(30, |e| match e {
            CoreEvent::Received(Received::Status { id, status }) if *id == sent => Some(*status),
            _ => None,
        })
        .await;
    assert_eq!(status, Status::Delivered);

    desk.stop().await;
    ana.stop().await;
    ben.stop().await;
}
