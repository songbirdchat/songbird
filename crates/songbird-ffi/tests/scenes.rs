//! Chat scenes (D-0340): a photo made a scene, set for both people of a chat. The other person's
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
