//! A linked sender's primary must still have a download after each peer device fetches.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::too_many_lines,
    reason = "tests"
)]

mod common;

use common::{phone::Phone, random_key, servers, until};
use songbird_session::{HistoryState, LinkStep, MessageBody, OutgoingFile};
use std::time::Duration;

type Id = [u8; 16];

async fn link(primary: &Phone, companion: &Phone) {
    let code = companion.core.link_code().await.unwrap();
    let (accepted, linked) =
        tokio::join!(companion.core.accept_link(), primary.core.link_device(code));
    linked.unwrap();
    assert!(matches!(accepted.unwrap(), LinkStep::Linked(_)));
}

async fn wait_for_history(companion: &Phone) {
    until(&mut companion.core.history().changes(), 120, |h| match h {
        HistoryState::Done { .. } => Some(()),
        HistoryState::Failed => panic!("the history didn't come over"),
        _ => None,
    })
    .await;
}

async fn verify(phone: &Phone, author: Id, id: Id, caption: &str, bytes: &[u8]) {
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Some(item) = phone.core.message(author, id).await.unwrap() {
                assert!(
                    matches!(item.body, MessageBody::Video { caption: text, .. } if text == caption)
                );
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{} did not receive the caption", phone.name));
    let file = phone.core.file(author, id, 0).await.unwrap_or_else(|e| {
        panic!(
            "{} received a caption but could not fetch the video: {e:?}",
            phone.name
        )
    });
    assert!(file == bytes, "video bytes changed");
}

async fn send(desk: &Phone, primary: &Phone, ben: &Phone, peer: Option<&Phone>, caption: &str) {
    let a = primary.core.account().get().unwrap().id;
    let b = ben.core.account().get().unwrap().id;
    // Distinct payloads large enough to cross several encrypted chunks.
    let bytes = vec![if peer.is_some() { 21 } else { 19 }; 2_129_017];
    let file = OutgoingFile {
        bytes: bytes.clone(),
        mime: "video/mp4".into(),
        name: "test.mp4".into(),
        width: 270,
        height: 270,
        duration_ms: 3_800,
        ..OutgoingFile::default()
    };
    let id = desk
        .core
        .send_files(b, vec![file], caption.into())
        .await
        .unwrap()
        .first()
        .copied()
        .unwrap();
    verify(ben, a, id, caption, &bytes).await;
    if let Some(peer) = peer {
        verify(peer, a, id, caption, &bytes).await;
    }
    verify(primary, a, id, caption, &bytes).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn linked_sender_reserves_downloads_for_primary_and_each_peer_device() {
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
        u32::from_le_bytes(random_key().first_chunk::<4>().copied().unwrap())
    );
    let a = ana.register(&format!("ana{suffix}")).await;
    let b = ben.register(&format!("ben{suffix}")).await;
    ana.core
        .send_text(b.id, "hello".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    ben.core.accept_request(a.id).await.unwrap();
    ben.core.send_text(a.id, "hi".into(), None).await.unwrap();
    ana.receives(b.id).await;

    let key = random_key();
    let dir = data.path().join("desk");
    let desk = Phone::start_keyed("desk", dir.clone(), ep, key).await;
    link(&ana, &desk).await;
    desk.stop().await;
    // Send before the first history transfer can warm the linked device's
    // own account list. Its outgoing transcript can still reach the primary.
    let desk = Phone::start_keyed("desk", dir, ep, key).await;
    // Keep auto-download off so each receiver explicitly downloads once, in order.
    ben.core.set_metered(true);
    send(&desk, &ana, &ben, None, "Cold start").await;

    // Ben now links another device after the sender has cached his old device list.
    let tablet = Phone::start("tablet", data.path().join("tablet"), ep).await;
    link(&ben, &tablet).await;
    wait_for_history(&tablet).await;
    tablet.core.set_metered(true);
    send(&desk, &ana, &ben, Some(&tablet), "New device").await;
    tablet.stop().await;
    desk.stop().await;
    ana.stop().await;
    ben.stop().await;
}
