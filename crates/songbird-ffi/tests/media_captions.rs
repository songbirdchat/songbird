//! Caption-only edits through the same two cores and real delivery stack the apps use.
//! See `common` for the required environment. CI sets `SONGBIRD_REQUIRE_STACK`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "tests"
)]

#[allow(clippy::too_many_lines, reason = "shared stack setup")]
mod common;

use common::{phone::Phone, random_key, servers};
use songbird_session::{CoreEvent, MessageBody, OutgoingFile, Received, Status};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ordinary_media_captions_edit_in_place_on_both_phones() {
    let Some(stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let mut ana = Phone::start("ana", data.path().join("ana"), &stack.endpoint).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), &stack.endpoint).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("ana{suffix}")).await;
    let b = ben.register(&format!("ben{suffix}")).await;
    ana.core
        .send_text(b.id, "hello".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    ben.core.accept_request(a.id).await.unwrap();

    for (mime, label, initial) in [
        ("image/jpeg", "Photo", ""),
        ("image/gif", "GIF", ""),
        ("video/mp4", "Video", "before"),
    ] {
        let bytes = vec![19u8; 4_000];
        let gif = mime == "image/gif";
        let file = OutgoingFile {
            bytes: bytes.clone(),
            mime: mime.into(),
            name: "test".into(),
            width: 40,
            height: 30,
            duration_ms: if mime == "video/mp4" { 3_000 } else { 0 },
            gif,
            ..OutgoingFile::default()
        };
        let id = ana
            .core
            .send_files(b.id, vec![file], initial.into())
            .await
            .unwrap()[0];
        assert_eq!(ben.receives(a.id).await, id);
        assert!(ben.core.edit(a.id, id, "forbidden".into()).await.is_err());
        assert!(ana.core.edit(a.id, id, "wrong chat".into()).await.is_err());
        assert!(ana.core.edit(b.id, id, "🐦".repeat(1025)).await.is_err());
        assert_eq!(ben.core.file(a.id, id, 0).await.unwrap(), bytes);
        let sent = ana.core.message(a.id, id).await.unwrap().unwrap();
        assert!(sent.status >= Status::Sent);
        assert!(!sent.edited);
        for caption in [label, "a new caption 🐦", ""] {
            ana.core.edit(b.id, id, caption.into()).await.unwrap();
            ben.event(30, |e| {
                matches!(e, CoreEvent::Received(Received::Edited { id: target, author, text })
                    if *author == a.id && *target == id && text == caption)
                .then_some(())
            })
            .await;
            for phone in [&ana, &ben] {
                let item = phone.core.message(a.id, id).await.unwrap().unwrap();
                assert!(item.edited);
                assert_eq!(item.sent_ms, sent.sent_ms);
                assert_eq!(item.files, 1);
                match item.body {
                    MessageBody::Image {
                        caption: actual,
                        gif: animated,
                        width: 40,
                        height: 30,
                        ..
                    } if mime.starts_with("image/") => {
                        assert_eq!(animated, gif);
                        assert_eq!(actual, caption);
                    }
                    MessageBody::Video {
                        caption: actual,
                        secs: 3,
                    } if mime == "video/mp4" => assert_eq!(actual, caption),
                    _ => panic!("a caption changed the presentation"),
                }
                assert_eq!(phone.core.file(a.id, id, 0).await.unwrap(), bytes);
            }
        }
    }
    ana.stop().await;
    ben.stop().await;
}

async fn sees_gif(phone: &Phone, author: [u8; 16], id: [u8; 16], expected: &str) {
    use std::time::Duration;
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Some(item) = phone.core.message(author, id).await.unwrap()
                && matches!(item.body, MessageBody::Image { gif: true, caption, .. } if caption == expected)
            {
                assert!(item.edited);
                assert_eq!(item.files, 1);
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("caption did not reach a device");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn group_and_direct_captions_reach_linked_and_offline_devices() {
    use songbird_session::{Link, LinkStep};
    let Some(stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
    let key = random_key();
    let dir = data.path().join("ben");
    let mut ben = Phone::start_keyed("ben", dir.clone(), ep, key).await;
    let mut desk = Phone::start("desk", data.path().join("desk"), ep).await;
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
    let code = desk.core.link_code().await.unwrap();
    let (accepted, linked) = tokio::join!(desk.core.accept_link(), ana.core.link_device(code));
    linked.unwrap();
    assert!(matches!(accepted.unwrap(), LinkStep::Linked(account) if account.id == a.id));
    desk.event(30, |e| (*e == CoreEvent::Published).then_some(()))
        .await;
    common::until(&mut desk.core.link().changes(), 60, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
    desk.core.sync_now();
    common::until(&mut desk.core.profile().changes(), 60, |p| {
        (p.name == "Ana").then_some(())
    })
    .await;
    ben.core
        .set_profile("Ben".into(), String::new())
        .await
        .unwrap();
    ben.core.find(format!("ana{suffix}")).await.unwrap();
    for phone in [&ana, &desk, &ben] {
        phone.core.set_app_focused(true);
    }
    ben.core
        .send_text(a.id, "hello".into(), None)
        .await
        .unwrap();
    for phone in [&mut ana, &mut desk] {
        phone.receives(b.id).await;
    }
    ana.core.accept_request(b.id).await.unwrap();
    let file = OutgoingFile {
        bytes: vec![9; 4000],
        mime: "image/gif".into(),
        name: "test.gif".into(),
        gif: true,
        width: 40,
        height: 30,
        ..OutgoingFile::default()
    };
    let direct = desk
        .core
        .send_files(b.id, vec![file.clone()], String::new())
        .await
        .unwrap()[0];
    assert_eq!(ben.receives(a.id).await, direct);
    desk.core.edit(b.id, direct, "direct".into()).await.unwrap();
    for phone in [&ana, &ben] {
        sees_gif(phone, a.id, direct, "direct").await;
    }
    ben.core.refresh_profile(a.id).await.unwrap();
    let group = common::listed(|| ben.core.create_group("Devices".into(), vec![a.id])).await;
    for phone in [&mut ana, &mut desk] {
        phone.event(30, |e| matches!(e, CoreEvent::Received(Received::GroupUpdated { group: g, .. }) if *g == group).then_some(())).await;
    }
    let id = desk
        .core
        .send_files(group, vec![file], "original".into())
        .await
        .unwrap()[0];
    for phone in [&mut ana, &mut ben] {
        phone.event(30, |e| matches!(e, CoreEvent::Received(Received::Message(m)) if m.id == id && m.chat == group).then_some(())).await;
    }
    desk.core.edit(group, id, "group".into()).await.unwrap();
    for phone in [&ana, &ben, &desk] {
        sees_gif(phone, a.id, id, "group").await;
    }
    // Recipient is fully stopped while the sender queues an edit for it.
    ben.stop().await;
    desk.core.edit(b.id, direct, "queued".into()).await.unwrap();
    sees_gif(&ana, a.id, direct, "queued").await;
    let ben = Phone::start_keyed("ben", dir, ep, key).await;
    for phone in [&ana, &ben, &desk] {
        sees_gif(phone, a.id, direct, "queued").await;
    }
    desk.stop().await;
    ana.stop().await;
    ben.stop().await;
}
