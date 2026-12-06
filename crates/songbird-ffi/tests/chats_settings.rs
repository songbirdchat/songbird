//! Settings → Chats (SET-12) with real cores on the compose stack: "Save to photos" asks the
//! app to keep a received photo (never from a locked chat), "Export chat" gives the chat's
//! words in the phone's time (never a locked chat's), "Archive all" leaves requests and locked
//! chats alone, and "Clear all" empties every chat and keeps it listed.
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
use songbird_session::{CoreError, CoreEvent, OutgoingFile};
use std::time::Duration;
use tokio::sync::broadcast::error::TryRecvError;
use tokio::time::timeout;

fn photo() -> Vec<OutgoingFile> {
    vec![OutgoingFile {
        bytes: vec![9u8; 4_000],
        mime: "image/jpeg".into(),
        name: "photo.jpg".into(),
        width: 40,
        height: 30,
        ..OutgoingFile::default()
    }]
}

/// Waits until `phone` holds file 0 of message (`author`, `id`).
async fn downloaded(phone: &Phone, author: [u8; 16], id: [u8; 16]) {
    timeout(Duration::from_secs(30), async {
        loop {
            if phone
                .core
                .message(author, id)
                .await
                .unwrap()
                .is_some_and(|m| m.downloaded)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the photo never downloaded by itself");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_chats_settings_act_on_the_real_chats() {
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
    ana.core
        .set_profile("Ana".into(), String::new())
        .await
        .unwrap();

    // --- Ben keeps received photos; a message request is a chat like any for this.
    let mut s = ben.core.settings().get();
    s.save_to_photos = true;
    ben.core.set_settings(s).await.unwrap();
    ana.core
        .send_text(b.id, "hello ben".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    ben.core.accept_request(a.id).await.unwrap();
    let first = ana
        .core
        .send_files(b.id, photo(), "the view".into())
        .await
        .unwrap()[0];
    let asked = ben
        .event(60, |e| match e {
            CoreEvent::SaveToPhotos {
                author,
                id,
                idx,
                video,
            } if *author == a.id && *id == first => Some((*idx, *video)),
            _ => None,
        })
        .await;
    assert_eq!(asked, (0, false));

    // --- Export: a heading, then each message in the phone's time, oldest first.
    let text = ben.core.export_chat(a.id, 120).await.unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.first(), Some(&"Songbird chat: Ana"), "{text}");
    assert!(
        lines.get(1).is_some_and(|l| l.starts_with("Exported 20")),
        "{text}"
    );
    let hello = lines.iter().position(|l| l.ends_with("] Ana: hello ben"));
    let view = lines
        .iter()
        .position(|l| l.contains("] Ana: ") && l.contains("the view"));
    assert!(hello.is_some() && view.is_some() && hello < view, "{text}");

    // --- A locked chat: no export, and nothing it receives goes to the photo library.
    ben.core.set_locked(a.id, true).await.unwrap();
    assert!(matches!(
        ben.core.export_chat(a.id, 0).await,
        Err(CoreError::Invalid(_))
    ));
    while !matches!(ben.events.try_recv(), Err(TryRecvError::Empty)) {}
    let second = ana
        .core
        .send_files(b.id, photo(), String::new())
        .await
        .unwrap()[0];
    downloaded(&ben, a.id, second).await;
    // The library's turn comes after the download: give it the time it would take.
    tokio::time::sleep(Duration::from_secs(2)).await;
    loop {
        match ben.events.try_recv() {
            Ok(CoreEvent::SaveToPhotos { id, .. }) => {
                assert_ne!(id, second, "a locked chat's photo went to the library");
            }
            Ok(_) | Err(TryRecvError::Lagged(_)) => {}
            Err(_) => break,
        }
    }

    // --- Archive all: locked chats stay where they are; the others are archived.
    ben.core.archive_all().await.unwrap();
    // The list settles after a change; read it once it has.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let archived = ben
        .chats_until(|cs| {
            cs.iter()
                .find(|c| c.id == a.id && c.locked)
                .map(|c| c.state.archived)
        })
        .await;
    assert!(!archived, "a locked chat was archived");
    ben.core.set_locked(a.id, false).await.unwrap();
    ben.core.archive_all().await.unwrap();
    ben.chats_until(|cs| {
        cs.iter()
            .find(|c| c.id == a.id)
            .and_then(|c| c.state.archived.then_some(()))
    })
    .await;

    // --- Clear all: no messages left, the chat still listed.
    ben.core.clear_all().await.unwrap();
    assert_eq!(ben.core.messages(a.id, None, 50).await.unwrap(), Vec::new());
    assert!(ben.core.chats().get().iter().any(|c| c.id == a.id));
    let empty = ben.core.export_chat(a.id, 0).await.unwrap();
    assert_eq!(empty.lines().count(), 3, "{empty}");
}
