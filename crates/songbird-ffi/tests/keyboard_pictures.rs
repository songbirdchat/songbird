//! Pictures from the keyboard between two real cores on the compose stack: a Genmoji
//! inside a text keeps its place and arrives as a picture over its description; a sticker made
//! on the device arrives as a sticker of no pack, with its artwork and description; both
//! forward with their pictures; and what can't go is refused before anything is stored.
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
use songbird_session::{CoreError, MessageBody, MessageItem, OutgoingPicture};

/// A 4×4 PNG of one colour, `n` choosing which.
fn png(n: u8) -> Vec<u8> {
    let hex = if n == 0 {
        "89504e470d0a1a0a0000000d4948445200000004000000040806000000a9f19e7e0000001249444154789c63f87f82e13f3266205d0000eb8f2c61b87980040000000049454e44ae426082"
    } else {
        "89504e470d0a1a0a0000000d4948445200000004000000040806000000a9f19e7e0000001149444154789c6360a8f8df8082491700001d281f71e23f4b570000000049454e44ae426082"
    };
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

fn picture(n: u8, description: &str) -> OutgoingPicture {
    OutgoingPicture {
        bytes: png(n),
        description: description.into(),
    }
}

/// The text and its pictures as (description, file) pairs.
fn pictures(m: &MessageItem) -> (String, Vec<(String, u32)>) {
    let MessageBody::Text { text, pictures, .. } = &m.body else {
        panic!("not a text: {:?}", m.body);
    };
    let places = pictures
        .iter()
        .map(|p| {
            let (start, len) = (
                usize::try_from(p.start).unwrap(),
                usize::try_from(p.len).unwrap(),
            );
            (text[start..start + len].to_owned(), p.file)
        })
        .collect();
    (text.clone(), places)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn keyboard_pictures_travel_in_text_and_as_stickers() {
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
        .send_text(b.id, "hello ben".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    ben.core.accept_request(a.id).await.unwrap();
    ben.core.open_chat(a.id, 50).await.unwrap();

    // --- What can't go is refused, and nothing is stored.
    let refused = ana
        .core
        .send_text_with_pictures(
            b.id,
            "two \u{FFFC}\u{FFFC}".into(),
            vec![picture(0, "x")],
            None,
        )
        .await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");
    let not_png = OutgoingPicture {
        bytes: b"GIF89a....".to_vec(),
        description: "x".into(),
    };
    let refused = ana
        .core
        .send_text_with_pictures(b.id, "\u{FFFC}".into(), vec![not_png], None)
        .await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");
    let refused = ana
        .core
        .send_own_sticker(b.id, b"GIF89a....".to_vec(), String::new())
        .await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");

    // --- A Genmoji inside a text keeps its place; the same one twice goes once.
    let id = ana
        .core
        .send_text_with_pictures(
            b.id,
            "look \u{FFFC} and \u{FFFC}\u{FFFC}!".into(),
            vec![
                picture(0, "cat in sunglasses"),
                picture(1, "taco"),
                picture(0, "cat"),
            ],
            None,
        )
        .await
        .unwrap();
    ben.receives(a.id).await;
    let got = ben
        .conversation_until(|m| m.iter().find(|m| m.id == id).cloned())
        .await;
    assert_eq!(
        pictures(&got),
        (
            "look cat in sunglasses and tacocat!".to_owned(),
            vec![
                ("cat in sunglasses".into(), 0),
                ("taco".into(), 1),
                ("cat".into(), 0)
            ]
        )
    );
    assert_eq!(got.files, 2);
    let sent0 = ana.core.file(a.id, id, 0).await.unwrap();
    let sent1 = ana.core.file(a.id, id, 1).await.unwrap();
    assert_eq!(ben.core.file(a.id, id, 0).await.unwrap(), sent0);
    assert_eq!(ben.core.file(a.id, id, 1).await.unwrap(), sent1);
    assert_ne!(sent0, sent1);
    // The chat list and notifications read the words.
    let preview = ben
        .chats_until(|l| l.iter().find(|c| c.id == a.id).map(|c| c.preview.clone()))
        .await;
    assert_eq!(preview, "look cat in sunglasses and tacocat!");

    // --- A sticker made on the phone arrives as a sticker of no pack, with its artwork.
    let sticker = ana
        .core
        .send_own_sticker(b.id, png(1), "my dog, surprised".into())
        .await
        .unwrap();
    ben.receives(a.id).await;
    let got = ben
        .conversation_until(|m| m.iter().find(|m| m.id == sticker).cloned())
        .await;
    let MessageBody::Sticker {
        emoji,
        pack,
        art,
        description,
    } = &got.body
    else {
        panic!("not a sticker: {:?}", got.body);
    };
    assert_eq!(
        (emoji.as_str(), *pack, art.as_str(), description.as_str()),
        ("", [0u8; 16], "image/png", "my dog, surprised")
    );
    assert_eq!(
        ben.core.file(a.id, sticker, 0).await.unwrap(),
        ana.core.file(a.id, sticker, 0).await.unwrap()
    );

    // --- Both forward with their pictures, uploaded again.
    ana.core.open_chat(b.id, 50).await.unwrap();
    let ids = ben.core.forward(a.id, id, vec![a.id]).await.unwrap();
    let ids2 = ben.core.forward(a.id, sticker, vec![a.id]).await.unwrap();
    let forwarded = ana
        .conversation_until(|m| m.iter().find(|m| m.id == ids[0]).cloned())
        .await;
    let (text, places) = pictures(&forwarded);
    assert_eq!(text, "look cat in sunglasses and tacocat!");
    assert_eq!(places.len(), 3);
    assert!(forwarded.forwarded);
    assert_eq!(ana.core.file(b.id, ids[0], 0).await.unwrap(), sent0);
    let again = ana
        .conversation_until(|m| m.iter().find(|m| m.id == ids2[0]).cloned())
        .await;
    assert!(
        matches!(&again.body, MessageBody::Sticker { description, .. } if description == "my dog, surprised")
    );

    // Inline files belong to text. A text edit still needs words, and only
    // the original words have positions for those pictures.
    assert!(ana.core.edit(b.id, id, String::new()).await.is_err());
    ana.core.edit(b.id, id, "new words".into()).await.unwrap();
    for phone in [&ana, &ben] {
        let changed = phone
            .conversation_until(|messages| {
                messages.iter().find(|m| m.id == id && m.edited).cloned()
            })
            .await;
        assert_eq!(pictures(&changed), ("new words".into(), Vec::new()));
        assert_eq!(changed.files, 2);
        assert_eq!(phone.core.file(a.id, id, 0).await.unwrap(), sent0);
        assert_eq!(phone.core.file(a.id, id, 1).await.unwrap(), sent1);
    }

    ana.stop().await;
    ben.stop().await;
}
