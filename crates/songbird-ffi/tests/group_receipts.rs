//! Receipts in a group: they go into the group, sealed to the author's devices, so the
//! server never sees them converge on whoever wrote. "Delivered" waits for every member,
//! including one whose app was closed when the message came, and "Read" for every reader;
//! Message info has each member's times.
//! Real cores against the real `songbird-api` and `songbird-delivery` on the compose stack.
//!
//! Needs the stack and its settings in the environment (see `common`); skipped without them
//! unless `SONGBIRD_REQUIRE_STACK` is set.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "tests"
)]

mod common;

use std::future::Future;
use std::time::Duration;

use common::phone::Phone;
use common::{listed, random_key, servers};
use songbird_session::{CoreEvent, Received, Status};
use tokio::time::timeout;

/// What `f` answers once it answers something, within `secs`.
async fn eventually<T, Fut: Future<Output = Option<T>>>(
    what: &str,
    secs: u64,
    mut f: impl FnMut() -> Fut,
) -> T {
    timeout(Duration::from_secs(secs), async {
        loop {
            if let Some(v) = f().await {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        let log = songbird_session::support_log();
        let tail: Vec<&str> = log.lines().rev().take(80).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        panic!(
            "waited {secs} s for {what}; the cores' last log lines:\n{}",
            tail.join("\n")
        )
    })
}

fn joined(gid: [u8; 16]) -> impl FnMut(&CoreEvent) -> Option<()> {
    move |e| {
        matches!(e, CoreEvent::Received(Received::GroupUpdated { group, .. }) if *group == gid)
            .then_some(())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn group_ticks_wait_for_every_member_even_one_whose_app_was_closed() {
    let Some(stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), ep).await;
    let mut cy = Phone::start("cy", data.path().join("cy"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("ana{suffix}")).await;
    let b = ben.register(&format!("ben{suffix}")).await;
    let c = cy.register(&format!("cy{suffix}")).await;

    common::phone::group_contacts(&mut ana, &mut ben, &mut cy).await;
    let gid = listed(|| ana.core.create_group("Trip".into(), vec![b.id, c.id])).await;
    ben.event(30, joined(gid)).await;
    cy.event(30, joined(gid)).await;

    // Cy puts the app away: the connection closes until it comes back.
    cy.core.go_offline().unwrap();
    let sent = ben
        .core
        .send_text(gid, "who's driving?".into(), None)
        .await
        .unwrap();
    assert_eq!(ana.receives(b.id).await, sent);

    // Ana's receipt reaches Ben, inside the group; the ticks still wait for Cy.
    eventually("ana's delivered receipt", 30, || async {
        let r = ben.core.receipts(b.id, sent).await.ok()?;
        r.iter()
            .any(|r| r.account == a.id && r.delivered_ms.is_some())
            .then_some(())
    })
    .await;
    let mine = ben.core.message(b.id, sent).await.unwrap().unwrap();
    assert_eq!(
        mine.status,
        Status::Sent,
        "one member of two isn't delivered"
    );

    // Cy opens the app: the message arrives, and so do Ben's two ticks.
    cy.core.reconnect().unwrap();
    assert_eq!(cy.receives(b.id).await, sent);
    // (Ana's receipt said `Sent` earlier: the first `Delivered` is Cy's.)
    ben.event(30, |e| match e {
        CoreEvent::Received(Received::Status { id, status })
            if *id == sent && *status == Status::Delivered =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // Read: Ana reads, then Cy. Blue only once both have.
    ana.core.mark_read(gid).await.unwrap();
    eventually("ana's read receipt", 30, || async {
        let r = ben.core.receipts(b.id, sent).await.ok()?;
        r.iter()
            .any(|r| r.account == a.id && r.read_ms.is_some())
            .then_some(())
    })
    .await;
    let mine = ben.core.message(b.id, sent).await.unwrap().unwrap();
    assert_eq!(mine.status, Status::Delivered, "cy hasn't read it");
    cy.core.mark_read(gid).await.unwrap();
    eventually("blue ticks", 30, || async {
        let m = ben.core.message(b.id, sent).await.ok()??;
        (m.status == Status::Read).then_some(())
    })
    .await;
    let r = ben.core.receipts(b.id, sent).await.unwrap();
    assert_eq!(r.len(), 2, "message info lists each member once");
    assert!(
        r.iter()
            .all(|r| r.read_ms.is_some() && r.delivered_ms.is_some())
    );

    // Ana's own messages are untouched by receipts meant for Ben: hers still wait.
    let hers = ana.core.send_text(gid, "me".into(), None).await.unwrap();
    assert_eq!(ben.receives(a.id).await, hers);
    assert_eq!(cy.receives(a.id).await, hers);
    eventually("ana's ticks", 30, || async {
        let m = ana.core.message(a.id, hers).await.ok()??;
        (m.status == Status::Delivered).then_some(())
    })
    .await;
    assert!(
        ana.core.receipts(b.id, sent).await.unwrap().is_empty(),
        "receipts for Ben's message open only on Ben's devices"
    );

    ana.stop().await;
    ben.stop().await;
    cy.stop().await;
}
