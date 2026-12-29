//! Story publication and deletion on an independently linked device.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    reason = "tests"
)]

mod common;

use common::phone::Phone;
use common::{random_key, servers, until};
use songbird_session::{CoreEvent, HistoryState, LinkStep, Received, SendTarget};

fn feed_changed(event: &CoreEvent) -> Option<()> {
    matches!(event, CoreEvent::Received(Received::StoriesChanged)).then_some(())
}

/// Ben's photo: the core seals whatever bytes it is given.
const PHOTO: &[u8] = b"\xff\xd8\xff\xe0 ben's photo \xff\xd9";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn own_stories_follow_the_account_across_devices() {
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
    ben.core
        .set_profile("Ben Builder".into(), String::new())
        .await
        .unwrap();
    ben.core.set_avatar(PHOTO.to_vec()).await.unwrap();

    // Ana and Ben talk; Ana's phone learns Ben's name and photo from his key.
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
    ana.chats_until(|c| {
        c.iter()
            .any(|c| c.id == b.id && c.title == "Ben Builder")
            .then_some(())
    })
    .await;
    assert_eq!(ana.core.avatar(b.id).await.unwrap().as_deref(), Some(PHOTO));

    ana.core.set_close_friends(vec![b.id]).await.unwrap();
    ana.core.set_story_policy(2).await.unwrap();
    ben.core.set_story_delivery(a.id, 1).await.unwrap();
    let posted = ana
        .core
        .post_story(
            vec![b.id],
            "Early light".into(),
            0,
            0,
            String::new(),
            Vec::new(),
        )
        .await
        .unwrap();
    assert_eq!(posted, 1);
    ben.event(12, feed_changed).await;
    assert_eq!(ben.core.take_story_alerts().await.unwrap(), vec![a.id]);
    assert_eq!(
        ben.core.take_story_alerts().await.unwrap(),
        Vec::<[u8; 16]>::new()
    );
    let first = ana.core.stories().await.unwrap().pop().unwrap();
    // Link after publication. Only the active frame and its delivery snapshot travel.
    let key = random_key();
    let tab = Phone::start_keyed("tablet", data.path().join("tab"), ep, key).await;
    let code = tab.core.link_code().await.unwrap();
    let (accepted, linked) = tokio::join!(tab.core.accept_link(), ana.core.link_device(code));
    linked.unwrap();
    assert!(matches!(accepted.unwrap(), LinkStep::Linked(_)));
    until(&mut tab.core.history().changes(), 120, |h| match h {
        HistoryState::Done { .. } => Some(()),
        HistoryState::Failed => panic!("the history didn't come over"),
        _ => None,
    })
    .await;

    tokio::time::timeout(std::time::Duration::from_secs(15), async {
        while !tab.core.stories().await.unwrap().iter().any(|f| {
            f.id == first.id && f.expires_ms == first.expires_ms && f.post.text == "Early light"
        }) {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("active frame missing after pairing");
    assert_eq!(
        tab.core.close_friends().await.unwrap(),
        Vec::<[u8; 16]>::new()
    );
    assert_eq!(
        tab.core.story_media(a.id, first.id).await.unwrap(),
        Vec::<u8>::new()
    );
    // A linked author enforces the post's delivery grants without copying Close friends.
    ben.core.like_story(a.id, first.id, true).await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(15), async {
        while tab
            .core
            .story_activity(first.id)
            .await
            .unwrap()
            .iter()
            .all(|p| !p.liked)
        {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("like missing on linked author");
    // The answer in the chat shows its story while that is up, on both sides.
    let story = SendTarget::Story {
        author: a.id,
        id: first.id,
    };
    ben.core
        .send_text(story, "Such light".into(), None)
        .await
        .unwrap();
    for (phone, chat) in [(&ben, a.id), (&ana, b.id)] {
        phone.core.open_chat(chat, 50).await.unwrap();
        phone
            .conversation_until(|rows| {
                let quote = rows.iter().find_map(|r| r.reply_to.as_ref())?;
                (quote.live && (quote.author, quote.id) == (a.id, first.id)).then_some(())
            })
            .await;
    }
    ana.core.delete_story(first.id).await.unwrap();
    for phone in [&ben, &ana] {
        phone
            .conversation_until(|rows| {
                let quote = rows.iter().find_map(|r| r.reply_to.as_ref())?;
                (quote.story && !quote.live).then_some(())
            })
            .await;
    }
    tab.stop().await;
    ana.core.set_close_friends(vec![]).await.unwrap();
    let post = "A shared sunset";
    let count = ana
        .core
        .post_story(
            vec![b.id],
            post.into(),
            1,
            0,
            "image/jpeg".into(),
            PHOTO.to_vec(),
        )
        .await
        .unwrap();
    assert_eq!(count, 1);
    let id = ana
        .core
        .stories()
        .await
        .unwrap()
        .into_iter()
        .find(|f| f.author == a.id && f.post.text == post)
        .unwrap()
        .id;
    ben.event(12, feed_changed).await;
    // The line above an answer shows the post from what is on the device: words always, the
    // photo once it was opened here, and on its author's phone from the start.
    let seen = async |p: &Phone| p.core.story_preview(a.id, id).await.unwrap();
    let theirs = seen(&ben).await.unwrap();
    assert_eq!(theirs.frame.post.text, post);
    assert!(theirs.picture.is_empty() && theirs.media.is_empty());
    assert_eq!(seen(&ana).await.unwrap().media, PHOTO);
    let keep = async |jpeg: Vec<u8>| ben.core.keep_story_picture(a.id, id, jpeg).await;
    assert!(keep(b"not a jpeg".to_vec()).await.is_err());
    assert!(
        keep([PHOTO.to_vec(), vec![0; 1 << 16]].concat())
            .await
            .is_err()
    );
    keep(PHOTO.to_vec()).await.unwrap();
    assert_eq!(seen(&ben).await.unwrap().picture, PHOTO);
    assert!(
        ben.core
            .send_text(
                SendTarget::Story { author: a.id, id },
                "no grant".into(),
                None
            )
            .await
            .is_err()
    );
    let mut tab = Phone::start_keyed("tablet", data.path().join("tab"), ep, key).await;
    tab.event(12, feed_changed).await;
    let wait = tokio::time::timeout(std::time::Duration::from_secs(12), async {
        loop {
            if tab
                .core
                .stories()
                .await
                .unwrap()
                .iter()
                .any(|f| f.author == a.id && f.id == id && f.post.text == post)
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await;
    assert!(wait.is_ok(), "linked device never received its own story");
    assert_eq!(tab.core.story_media(a.id, id).await.unwrap(), PHOTO);
    assert_eq!(tab.core.story_media(a.id, id).await.unwrap(), PHOTO);
    assert_eq!(tab.core.delete_story(id).await.unwrap(), 0);
    assert!(tab.core.story_media(a.id, id).await.is_err());
    ana.event(12, feed_changed).await;
    ben.event(12, feed_changed).await;
    tokio::time::timeout(std::time::Duration::from_secs(12), async {
        while ana.core.stories().await.unwrap().iter().any(|f| f.id == id)
            || ben.core.stories().await.unwrap().iter().any(|f| f.id == id)
        {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("deletion should reach the phone and original audience");
    for p in [&ana, &ben] {
        assert!(p.core.story_preview(a.id, id).await.unwrap().is_none());
    }
    tab.stop().await;
    ana.stop().await;
    ben.stop().await;
}
