//! Chat scenes: a photo made a scene, set for both people of a chat. The other person's
//! app installs it through the pack service and shows the same picture with the same frame,
//! keeps their own to go back to, and takes nothing from someone they haven't accepted. Real
//! cores against the real `songbird-api` and `songbird-delivery` on the compose stack.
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
use songbird_session::{SceneFrame, SceneImage};

/// A PNG's signature and some bytes: the core seals what it is given.
fn picture(tag: &str) -> SceneImage {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(tag.as_bytes());
    SceneImage {
        bytes,
        width: 1200,
        height: 2400,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_scene_set_for_both_shows_on_the_other_phone_and_can_be_put_back() {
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
    let framed = SceneFrame {
        x: 300,
        y: 650,
        zoom: 180,
        strength: 40,
    };

    // Ana is a message request on Ben's phone: her scene sets nothing there.
    ana.core
        .send_text(b.id, "hello ben".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    let early = ana
        .core
        .scene_from_photo(b.id, picture("the sea"), framed, true)
        .await
        .unwrap();
    assert!(early.photo && !early.mine);
    ana.core
        .send_text(b.id, "after the scene".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    let st = ben
        .chats_until(|c| c.iter().find(|c| c.id == a.id).map(|c| c.state.clone()))
        .await;
    assert_eq!(st.scene, None, "a request's scene isn't shown");
    assert!(
        !ben.core
            .packs()
            .await
            .unwrap()
            .iter()
            .any(|p| p.id == early.id),
        "nor installed"
    );

    // Ben accepts, and picks his own scene first (just for him).
    ben.core.accept_request(a.id).await.unwrap();
    let own = ben
        .core
        .scene_from_photo(a.id, picture("ben's hills"), SceneFrame::default(), false)
        .await
        .unwrap();

    // Ana makes a pack of two pictures and sets its second for both.
    let pack = ana
        .core
        .create_scene_pack(
            "Holiday".into(),
            vec![picture("beach"), picture("mountain")],
        )
        .await
        .unwrap();
    assert!(pack.mine && !pack.photo);
    assert_eq!(pack.items.len(), 2);
    let second = pack.items[1].object;
    ana.core
        .set_chat_scene(b.id, Some(pack.id), second, framed, true)
        .await
        .unwrap();
    let st = ben
        .chats_until(|c| {
            c.iter()
                .find(|c| c.id == a.id && c.state.scene == Some(pack.id))
                .map(|c| c.state.clone())
        })
        .await;
    assert_eq!(st.scene_object, second);
    assert_eq!(st.scene_frame, framed);
    assert!(st.scene_by_them);
    assert_eq!(
        ben.core.pack_item(pack.id, second).await.unwrap(),
        picture("mountain").bytes,
        "the same picture opened on Ben's phone"
    );

    // "Use my own": Ben's scene is back, Ana's stays hers.
    ben.core.use_own_scene(a.id).await.unwrap();
    let st = ben
        .chats_until(|c| {
            c.iter()
                .find(|c| c.id == a.id && c.state.scene == Some(own.id))
                .map(|c| c.state.clone())
        })
        .await;
    assert!(!st.scene_by_them);
    let ana_st = ana
        .chats_until(|c| c.iter().find(|c| c.id == b.id).map(|c| c.state.clone()))
        .await;
    assert_eq!(ana_st.scene, Some(pack.id));

    // Ana adds a picture to her pack: a new version, her chat moved to the same picture in it.
    let grown = ana
        .core
        .edit_scene_pack(pack.id, None, Vec::new(), vec![picture("forest")])
        .await
        .unwrap();
    assert_eq!(grown.items.len(), 3);
    assert_ne!(grown.id, pack.id);
    let ana_st = ana
        .chats_until(|c| {
            c.iter()
                .find(|c| c.id == b.id && c.state.scene == Some(grown.id))
                .map(|c| c.state.clone())
        })
        .await;
    assert_eq!(
        ana.core
            .pack_item(grown.id, ana_st.scene_object)
            .await
            .unwrap(),
        picture("mountain").bytes
    );
    assert!(
        !ana.core
            .packs()
            .await
            .unwrap()
            .iter()
            .any(|p| p.id == pack.id),
        "the old version is gone"
    );
    // The first photo, which no chat shows any more, went too.
    assert!(
        !ana.core
            .packs()
            .await
            .unwrap()
            .iter()
            .any(|p| p.id == early.id),
        "an unused photo is dropped"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn linked_tablet_keeps_the_phones_scene_while_editing_other_chat_settings() {
    use common::until;
    use songbird_session::{Link, LinkStep};
    let Some(stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut phone = Phone::start("phone", data.path().join("phone"), ep).await;
    let tablet = Phone::start("tablet", data.path().join("tablet"), ep).await;
    let mut peer = Phone::start("peer", data.path().join("peer"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = phone.register(&format!("scenea{suffix}")).await;
    let b = peer.register(&format!("sceneb{suffix}")).await;
    let code = tablet.core.link_code().await.unwrap();
    let (accepted, linked) = tokio::join!(tablet.core.accept_link(), phone.core.link_device(code));
    linked.unwrap();
    assert!(matches!(accepted.unwrap(), LinkStep::Linked(_)));
    until(&mut tablet.core.link().changes(), 60, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
    peer.core
        .send_text(a.id, "hello".into(), None)
        .await
        .unwrap();
    phone.receives(b.id).await;
    tablet
        .chats_until(|c| c.iter().any(|c| c.id == b.id).then_some(()))
        .await;
    phone.core.accept_request(b.id).await.unwrap();
    tablet.core.go_offline().unwrap();
    until(&mut tablet.core.link().changes(), 30, |l| {
        (*l == Link::Off).then_some(())
    })
    .await;
    let frame = SceneFrame {
        x: 200,
        y: 450,
        zoom: 175,
        strength: 90,
    };
    let pack = phone
        .core
        .scene_from_photo(b.id, picture("sea"), frame, true)
        .await
        .unwrap();
    // The tablet edits the same chat before seeing the phone's scene.
    tablet.core.set_favourite(b.id, true).unwrap();
    tablet.core.reconnect().unwrap();
    until(&mut tablet.core.link().changes(), 30, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
    for _ in 0..30 {
        phone.core.sync_now();
        tablet.core.sync_now();
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        if [&phone, &tablet].iter().all(|p| {
            p.core
                .chats()
                .get()
                .iter()
                .any(|c| c.id == b.id && c.state.favourite && c.state.scene == Some(pack.id))
        }) {
            break;
        }
    }
    for p in [&tablet, &phone] {
        let st = p
            .core
            .chats()
            .get()
            .into_iter()
            .find(|c| c.id == b.id)
            .unwrap()
            .state;
        assert!(st.favourite, "lost the favourite");
        assert_eq!(st.scene, Some(pack.id), "lost the scene");
        assert!(st.scene_shared && !st.scene_by_them);
        assert_eq!(st.scene_frame, frame);
        assert_eq!(
            p.core.pack_item(pack.id, st.scene_object).await.unwrap(),
            picture("sea").bytes
        );
    }

    // A private choice on the tablet reaches the phone, never the other account.
    let own = tablet
        .core
        .scene_from_photo(b.id, picture("private"), frame, false)
        .await
        .unwrap();
    for _ in 0..30 {
        phone.core.sync_now();
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        if phone.core.chats().get().iter().any(|c| {
            c.id == b.id
                && c.state.scene == Some(own.id)
                && !c.state.scene_shared
                && c.state.favourite
        }) {
            break;
        }
    }
    assert_eq!(
        phone.core.pack_item(own.id, 1).await.unwrap(),
        picture("private").bytes
    );
    assert!(phone.core.chats().get().iter().any(|c| c.id == b.id
        && c.state.scene == Some(own.id)
        && !c.state.scene_shared
        && c.state.favourite));
    assert!(
        !peer
            .core
            .packs()
            .await
            .unwrap()
            .iter()
            .any(|p| p.id == own.id)
    );
    tablet.stop().await;
    peer.stop().await;
    phone.stop().await;
}
