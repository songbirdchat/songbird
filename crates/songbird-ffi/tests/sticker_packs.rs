//! Sticker packs made on a phone (D-0344), between real cores on the compose stack:
//!
//! - making a pack: pictures made into 512 × 512 stickers, what can't go refused, the order and
//!   the cover kept, publishing;
//! - sharing it: a text that is only the pack's link is a pack card; the pack's sheet opens it
//!   with no account and keeps nothing until **Add**;
//! - favorites and recents: from a message, from an added pack, built-in and no-pack stickers;
//!   sending them back;
//! - the account's desktop gets the added packs and the favorites through the synced records;
//! - chat scenes and emoticon packs made on a phone (D-0347): an emoticon goes inside a text
//!   as a picture of its own;
//! - an edited pack is a new version (the old link still opens for what was sent); deleting it
//!   from the server stops new people adding it.
//!
//! Needs the stack and its settings in the environment (see `common`); skipped without them
//! unless `SONGBIRD_REQUIRE_STACK` is set.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::indexing_slicing,
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "tests"
)]

mod common;

use common::phone::Phone;
use common::{random_key, servers, until};
use songbird_session::{
    CoreError, CoreEvent, Link, LinkStep, MessageBody, MessageItem, OutgoingPicture, PackKind,
    StickerFrame, StickerOrigin, StickerPlayback, StickerShelf, sticker_animation,
};

/// A real recording: 1.5 s of AAC in MP4, with the metadata a phone writes.
const TONE: &[u8] = include_bytes!("../../app-core/src/testdata/tone.m4a");

/// A clip as the maker extracts it: a disc crossing a transparent frame, 10 frames a second.
fn clip() -> Vec<StickerFrame> {
    (0..12u32)
        .map(|k| {
            let (w, h) = (96u32, 64u32);
            let mut rgba = vec![0u8; usize::try_from(w * h * 4).unwrap()];
            for y in 0..h {
                for x in 0..w {
                    let (dx, dy) = (x.abs_diff(20 + k * 5), y.abs_diff(32));
                    if dx * dx + dy * dy <= 196 {
                        let i = usize::try_from((y * w + x) * 4).unwrap();
                        rgba[i..i + 4].copy_from_slice(&[230, 80, 40, 255]);
                    }
                }
            }
            StickerFrame {
                rgba,
                width: w,
                height: h,
                delay_ms: 100,
            }
        })
        .collect()
}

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

/// A WebP's width and height: a still one's lossless (VP8L) header, or an animated one's
/// canvas (VP8X).
fn webp_size(b: &[u8]) -> (u32, u32) {
    assert_eq!(&b[..4], b"RIFF");
    assert_eq!(&b[8..12], b"WEBP");
    if &b[12..16] == b"VP8X" {
        let side = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], 0]) + 1;
        return (side(24), side(27));
    }
    assert_eq!(&b[12..16], b"VP8L", "a still sticker is made lossless");
    let bits = u32::from_le_bytes(b[21..25].try_into().unwrap());
    ((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1)
}

fn emoji(e: &str) -> Vec<String> {
    vec![e.to_owned()]
}

async fn shelf_until(p: &Phone, pick: impl FnMut(&StickerShelf) -> bool) -> StickerShelf {
    let mut pick = pick;
    until(&mut p.core.sticker_shelf().changes(), 60, |s| {
        pick(s).then(|| s.clone())
    })
    .await
}

/// The shelf once `pick` takes it, asking the core to sync every two seconds meanwhile (a
/// device pulls the account's records every 30 s by itself; the other device's push may land
/// after a single ask).
async fn synced_until(p: &Phone, mut pick: impl FnMut(&StickerShelf) -> bool) -> StickerShelf {
    let mut changes = p.core.sticker_shelf().changes();
    let mut last = None;
    let found = tokio::time::timeout(std::time::Duration::from_secs(90), async {
        loop {
            p.core.sync_now();
            tokio::select! {
                v = changes.next() => {
                    let v = v.expect("the core stopped");
                    if pick(&v) {
                        return v;
                    }
                    last = Some(v);
                }
                () = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
            }
        }
    })
    .await;
    found.unwrap_or_else(|_| panic!("waited 90 s for the synced shelf; the last was {last:#?}"))
}

async fn message(p: &Phone, id: [u8; 16]) -> MessageItem {
    p.conversation_until(|m| m.iter().find(|m| m.id == id).cloned())
        .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn packs_are_made_shared_added_favorited_and_synced() {
    let Some(stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), ep).await;
    let mut desk = Phone::start("ben's desktop", data.path().join("desk"), ep).await;
    let mut carl = Phone::start("carl", data.path().join("carl"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("ana{suffix}")).await;
    let b = ben.register(&format!("ben{suffix}")).await;
    carl.register(&format!("carl{suffix}")).await;

    ana.core
        .send_text(b.id, "hello ben".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    ben.core.accept_request(a.id).await.unwrap();
    ben.core.open_chat(a.id, 50).await.unwrap();
    ana.core.open_chat(b.id, 50).await.unwrap();

    // Ben's desktop: it should follow his packs and favorites.
    let code = desk.core.link_code().await.unwrap();
    let (accepted, linked) = tokio::join!(desk.core.accept_link(), ben.core.link_device(code));
    linked.unwrap();
    assert!(matches!(accepted.unwrap(), LinkStep::Linked(_)));
    desk.event(30, |e| (*e == CoreEvent::Published).then_some(()))
        .await;
    until(&mut desk.core.link().changes(), 60, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;

    // --- Making a pack: what can't go is refused.
    assert_eq!(ana.core.sticker_shelf().get().drafts.len(), 0);
    let draft = ana
        .core
        .create_draft("  Birds\nof a feather ".into(), "Ana".into())
        .await
        .unwrap();
    let refused = ana
        .core
        .add_picture_to_draft(draft, b"GIF89a....".to_vec(), emoji("🐦"), String::new())
        .await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");
    let refused = ana
        .core
        .add_picture_to_draft(draft, png(0), Vec::new(), String::new())
        .await;
    assert!(
        matches!(refused, Err(CoreError::Invalid(_))),
        "no emoji: {refused:?}"
    );
    let four = vec!["1️⃣".into(), "2️⃣".into(), "3️⃣".into(), "4️⃣".into()];
    let refused = ana
        .core
        .add_picture_to_draft(draft, png(0), four, String::new())
        .await;
    assert!(
        matches!(refused, Err(CoreError::Invalid(_))),
        "four emoji: {refused:?}"
    );
    let refused = ana.core.publish_draft(draft).await;
    assert!(
        matches!(refused, Err(CoreError::Invalid(_))),
        "empty: {refused:?}"
    );

    // The editor's preview is exactly what goes into the pack.
    let made = ana.core.make_sticker(png(0)).await.unwrap();
    assert_eq!(webp_size(&made), (512, 512));

    let first = ana
        .core
        .add_picture_to_draft(draft, png(0), emoji("🐦"), "a red bird".into())
        .await
        .unwrap();
    let second = ana
        .core
        .add_picture_to_draft(
            draft,
            png(1),
            vec![" 🎉 ".into(), "🥳".into()],
            "a party".into(),
        )
        .await
        .unwrap();
    let d = ana.core.draft(draft).await.unwrap();
    assert_eq!(d.title, "Birds of a feather", "kept on one line, trimmed");
    assert_eq!(
        d.stickers.iter().map(|s| s.id).collect::<Vec<_>>(),
        [first, second]
    );
    assert_eq!(d.stickers[1].emoji, ["🎉", "🥳"]);
    assert_eq!(
        d.cover,
        Some(first),
        "the first sticker until one is picked"
    );
    assert!(d.published.is_none() && d.unpublished_changes);
    assert_eq!(
        webp_size(&ana.core.draft_sticker_art(draft, second).await.unwrap()),
        (512, 512)
    );

    // Reordered, the cover picked; an order that doesn't match is refused.
    ana.core
        .order_draft_stickers(draft, vec![second, first])
        .await
        .unwrap();
    let refused = ana.core.order_draft_stickers(draft, vec![second]).await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");
    ana.core
        .describe_draft(draft, "Birds".into(), "Ana".into(), Some(second))
        .await
        .unwrap();
    let refused = ana
        .core
        .describe_draft(draft, "Birds".into(), "Ana".into(), Some([9; 16]))
        .await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");
    shelf_until(&ana, |s| s.drafts.iter().any(|d| d.title == "Birds")).await;

    // --- Publishing: a link; the pack is added here, made by this account.
    let link = ana.core.publish_draft(draft).await.unwrap();
    assert!(link.starts_with("https://songbird.chat/pack#"), "{link}");
    let shelf = shelf_until(&ana, |s| s.packs.iter().any(|p| p.own)).await;
    let pack = shelf.packs.iter().find(|p| p.own).unwrap().clone();
    assert_eq!(pack.title, "Birds");
    assert_eq!(pack.author, "Ana");
    assert_eq!(pack.items.len(), 2);
    assert_eq!(pack.items[0].emoji, "🎉", "in the order chosen");
    assert_eq!(pack.items[0].all_emoji, ["🎉", "🥳"]);
    assert_eq!(pack.items[0].description, "a party");
    assert_eq!(pack.items[1].description, "a red bird");
    assert_eq!(pack.cover, pack.items[0].object, "the cover picked");
    let d = ana.core.draft(draft).await.unwrap();
    assert_eq!(
        d.published.as_ref().map(|p| p.1.clone()),
        Some(link.clone())
    );
    assert!(!d.unpublished_changes);
    assert_eq!(ana.core.pack_link(pack.id).await.unwrap(), link);

    // --- Shared in a chat: the text is only the link, so it's a pack card.
    let sent = ana
        .core
        .send_text(b.id, format!("  {link}\n"), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    let card = message(&ben, sent).await;
    let MessageBody::Text {
        pack: Some(got), ..
    } = &card.body
    else {
        panic!("not a pack card: {:?}", card.body);
    };
    assert_eq!(*got, link);
    // A link with words around it is a text with a link, not a card.
    let words = ana
        .core
        .send_text(b.id, format!("look {link}"), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    assert!(matches!(
        message(&ben, words).await.body,
        MessageBody::Text { pack: None, .. }
    ));

    // --- The card: title, count and cover, without fetching the pack's stickers.
    let card = ben.core.pack_card(got.clone()).await.unwrap();
    assert!(!card.added);
    assert_eq!(
        (card.pack.title.as_str(), card.pack.items.len()),
        ("Birds", 2)
    );
    assert_eq!(webp_size(&card.cover.unwrap()), (512, 512));
    assert!(
        ben.core.packs().await.unwrap().is_empty(),
        "a card keeps nothing"
    );

    // --- The sheet: the pack, nothing kept until Add.
    let refused = ben
        .core
        .preview_pack("https://songbird.chat/pack#zz".into())
        .await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");
    let preview = ben.core.preview_pack(got.clone()).await.unwrap();
    assert!(!preview.added);
    assert_eq!(preview.pack.title, "Birds");
    assert!(!preview.pack.own, "Ben didn't make it");
    let art = ben
        .core
        .preview_item(pack.id, preview.pack.items[0].object)
        .await
        .unwrap();
    assert_eq!(webp_size(&art), (512, 512));
    assert!(
        ben.core.packs().await.unwrap().is_empty(),
        "nothing kept yet"
    );
    // The app's own scheme opens the same pack.
    let app_link = link.replace("https://songbird.chat/", "songbird://");
    assert_eq!(
        ben.core.preview_pack(app_link).await.unwrap().pack.id,
        pack.id
    );

    let added = ben.core.add_previewed_pack(pack.id).await.unwrap();
    assert_eq!(added.id, pack.id);
    assert!(!added.own);
    shelf_until(&ben, |s| s.packs.iter().any(|p| p.id == pack.id)).await;
    assert!(ben.core.preview_pack(link.clone()).await.unwrap().added);
    let card = ben.core.pack_card(link.clone()).await.unwrap();
    assert!(
        card.added && card.cover.is_some(),
        "read from the added pack"
    );

    // --- Ana sends a sticker of her pack: it goes alone (D-0344). Ben sees it and can keep it,
    // but the message names no pack, so it can't open the pack it came from.
    let sticker = ana
        .core
        .send_sticker(b.id, Some(pack.id), pack.items[1].object)
        .await
        .unwrap();
    ben.receives(a.id).await;
    let got = message(&ben, sticker).await;
    let MessageBody::Sticker {
        emoji: e,
        pack: p,
        description,
        art,
    } = &got.body
    else {
        panic!("not a sticker: {:?}", got.body);
    };
    assert_eq!(
        (e.as_str(), *p, description.as_str(), art.as_str()),
        ("🐦", [0; 16], "a red bird", "image/webp"),
        "no pack id travels"
    );
    // Its picture comes with it, on both sides (a pack sticker once arrived without one).
    let sent_art = ana.core.file(a.id, sticker, 0).await.unwrap();
    assert_eq!(webp_size(&sent_art), (512, 512));
    assert_eq!(ben.core.file(a.id, sticker, 0).await.unwrap(), sent_art);
    let info = ben.core.message_sticker(a.id, sticker).await.unwrap();
    assert_eq!(info.origin, StickerOrigin::NoPack);
    assert!(!info.favorite);
    let refused = ben.core.preview_pack_of_message(a.id, sticker).await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");
    ben.core
        .favorite_message_sticker(a.id, sticker)
        .await
        .unwrap();
    // Twice is still one favorite.
    ben.core
        .favorite_message_sticker(a.id, sticker)
        .await
        .unwrap();
    let shelf = shelf_until(&ben, |s| s.favorites.len() == 1).await;
    assert_eq!(shelf.favorites[0].origin, StickerOrigin::NoPack);
    assert_eq!(shelf.favorites[0].emoji, "🐦");
    assert!(
        ben.core
            .message_sticker(a.id, sticker)
            .await
            .unwrap()
            .favorite
    );
    // Ana's own recents still know it by its pack.
    let recent = shelf_until(&ana, |s| s.recent.first().is_some_and(|r| r.emoji == "🐦")).await;
    assert_eq!(recent.recent[0].origin, StickerOrigin::Pack);

    // --- A sticker of a pack Ben added, a built-in one, and a sticker made on a phone.
    ben.core
        .favorite_pack_sticker(Some(pack.id), pack.items[0].object)
        .await
        .unwrap();
    ben.core.favorite_pack_sticker(None, 0).await.unwrap();
    let refused = ben.core.favorite_pack_sticker(None, 9999).await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");
    let own_art = ana.core.make_sticker(png(1)).await.unwrap();
    let own = ana
        .core
        .send_own_sticker(b.id, own_art.clone(), "made on a phone".into())
        .await
        .unwrap();
    ben.receives(a.id).await;
    message(&ben, own).await;
    assert_eq!(
        ben.core.message_sticker(a.id, own).await.unwrap().origin,
        StickerOrigin::NoPack
    );
    ben.core.favorite_message_sticker(a.id, own).await.unwrap();
    let shelf = shelf_until(&ben, |s| s.favorites.len() == 4).await;
    let fav = shelf
        .favorites
        .iter()
        .find(|f| f.origin == StickerOrigin::Pack)
        .unwrap()
        .clone();
    assert_eq!((fav.emoji.as_str(), fav.has_art), ("🎉", true));
    let made_here = shelf
        .favorites
        .iter()
        .find(|f| f.description == "made on a phone")
        .unwrap()
        .clone();
    assert_eq!(
        ben.core.saved_sticker_art(made_here.key).await.unwrap(),
        own_art
    );

    // --- Sent back from favorites: each kind arrives as a sticker, none naming a pack.
    for f in &shelf.favorites {
        let id = ben.core.send_saved_sticker(a.id, f.key).await.unwrap();
        ana.receives(b.id).await;
        let m = message(&ana, id).await;
        let MessageBody::Sticker { pack: p, .. } = m.body else {
            panic!("not a sticker: {:?}", m.body);
        };
        if f.origin != StickerOrigin::Builtin {
            assert_eq!(p, [0; 16], "{:?} went with its pack", f.origin);
            assert_eq!(
                webp_size(&ana.core.file(b.id, id, 0).await.unwrap()),
                (512, 512),
                "{:?} came without its picture",
                f.origin
            );
        }
    }
    let shelf = shelf_until(&ben, |s| s.recent.len() == 4).await;
    ben.core
        .remove_recent_sticker(shelf.recent[0].key)
        .await
        .unwrap();
    shelf_until(&ben, |s| s.recent.len() == 3).await;

    // --- Ben's desktop gets the pack and the pack and built-in favorites, not the no-pack ones
    // (their pictures stay on the phone that saved them).
    let on_desk = synced_until(&desk, |s| {
        s.packs.iter().any(|p| p.id == pack.id) && s.favorites.len() == 2
    })
    .await;
    assert!(
        on_desk
            .favorites
            .iter()
            .all(|f| f.origin != StickerOrigin::NoPack)
    );
    let synced = on_desk
        .favorites
        .iter()
        .find(|f| f.origin == StickerOrigin::Pack)
        .unwrap();
    assert_eq!(
        webp_size(&desk.core.saved_sticker_art(synced.key).await.unwrap()),
        (512, 512)
    );
    // Unfavorited on the phone, it goes from the desktop too.
    ben.core.unfavorite_sticker(fav.key).await.unwrap();
    shelf_until(&ben, |s| s.favorites.len() == 3).await;
    synced_until(&desk, |s| s.favorites.len() == 1).await;

    // --- Edited, the pack is a new version; the old one stays for what was sent.
    ana.core
        .add_picture_to_draft(draft, png(1), emoji("✨"), String::new())
        .await
        .unwrap();
    assert!(ana.core.draft(draft).await.unwrap().unpublished_changes);
    let link2 = ana.core.publish_draft(draft).await.unwrap();
    assert_ne!(link2, link);
    let shelf = shelf_until(&ana, |s| {
        s.packs.iter().any(|p| p.own && p.items.len() == 3)
    })
    .await;
    assert_eq!(
        shelf.packs.iter().filter(|p| p.own).count(),
        1,
        "the old one replaced"
    );
    let v2 = shelf.packs.iter().find(|p| p.own).unwrap().clone();
    // Someone new still opens the version already shared.
    let old = carl.core.preview_pack(link.clone()).await.unwrap();
    assert_eq!(
        (old.pack.id, old.pack.items.len(), old.added),
        (pack.id, 2, false)
    );

    // --- Deleted from the server: nobody can open it from then on.
    let refused = ben.core.delete_pack_from_server(pack.id).await;
    assert!(
        matches!(refused, Err(CoreError::Invalid(_))),
        "not Ben's: {refused:?}"
    );
    ana.core.delete_pack_from_server(v2.id).await.unwrap();
    let gone = ben.core.preview_pack(link2).await;
    assert!(matches!(gone, Err(CoreError::Invalid(_))), "{gone:?}");
    // Ben's removing the old pack goes from his desktop too.
    ben.core.remove_pack(pack.id).await.unwrap();
    synced_until(&desk, |s| s.packs.is_empty()).await;
    // The sticker already sent still shows: its picture travelled with it.
    assert!(matches!(
        message(&ben, sticker).await.body,
        MessageBody::Sticker { .. }
    ));

    // --- Drafts are forgotten; the shared version stays added.
    ana.core.delete_draft(draft).await.unwrap();
    let shelf = shelf_until(&ana, |s| s.drafts.is_empty()).await;
    assert!(shelf.packs.iter().any(|p| p.id == v2.id));
}

/// Animated and sound stickers (D-0345): made from a clip, a sound checked and blanked, sent on
/// its own and through a pack; the receiver gets the animation and the sound, and keeps both.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn animated_and_sound_stickers_travel_whole() {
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
    ana.core.open_chat(b.id, 50).await.unwrap();

    // --- Made from a clip, at the playback asked for.
    let playback = StickerPlayback {
        speed_percent: 100,
        boomerang: true,
    };
    let made = ana
        .core
        .make_animated_sticker(clip(), playback)
        .await
        .unwrap();
    assert_eq!(webp_size(&made.webp), (512, 512));
    assert!(made.duration_ms >= 1_000, "{}", made.duration_ms);
    let shown = sticker_animation(&made.webp).unwrap().unwrap();
    assert_eq!(shown.duration_ms, made.duration_ms);
    let refused = ana.core.make_animated_sticker(Vec::new(), playback).await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");

    // --- A sound is checked and its metadata blanked; anything else is refused.
    let sound = ana.core.check_sticker_sound(TONE.to_vec()).await.unwrap();
    assert!((1_400..=1_600).contains(&sound.duration_ms));
    assert_ne!(sound.m4a, TONE, "its metadata was blanked");
    let refused = ana.core.check_sticker_sound(png(0)).await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");

    // --- Sent alone, with its emoji and sound.
    let id = ana
        .core
        .send_made_sticker(
            b.id,
            made.webp.clone(),
            "a red ball rolling".into(),
            "⚽".into(),
            Some(sound.m4a.clone()),
        )
        .await
        .unwrap();
    ben.receives(a.id).await;
    let got = message(&ben, id).await;
    let MessageBody::Sticker { emoji: e, pack, .. } = &got.body else {
        panic!("not a sticker: {:?}", got.body);
    };
    assert_eq!((e.as_str(), *pack), ("⚽", [0; 16]));
    assert_eq!(ben.core.file(a.id, id, 0).await.unwrap(), made.webp);
    let info = ben.core.message_sticker(a.id, id).await.unwrap();
    assert!(info.has_sound);
    assert_eq!(
        ben.core.message_sticker_sound(a.id, id).await.unwrap(),
        sound.m4a
    );
    // Kept as a favorite, both stay.
    ben.core.favorite_message_sticker(a.id, id).await.unwrap();
    let shelf = shelf_until(&ben, |s| s.favorites.len() == 1).await;
    let fav = &shelf.favorites[0];
    assert!(fav.has_sound);
    assert_eq!(
        ben.core.saved_sticker_art(fav.key).await.unwrap(),
        made.webp
    );
    assert_eq!(
        ben.core.saved_sticker_sound(fav.key).await.unwrap(),
        sound.m4a
    );

    // --- In a pack: the sound is its own object, never listed as a sticker.
    let draft = ana
        .core
        .create_draft("Balls".into(), String::new())
        .await
        .unwrap();
    let still = ana.core.make_sticker(png(2)).await.unwrap();
    let refused = ana
        .core
        .add_made_to_draft(
            draft,
            b"RIFF....WEBP".to_vec(),
            None,
            emoji("⚽"),
            String::new(),
        )
        .await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");
    ana.core
        .add_made_to_draft(
            draft,
            made.webp.clone(),
            Some(TONE.to_vec()),
            emoji("⚽"),
            "a red ball rolling".into(),
        )
        .await
        .unwrap();
    ana.core
        .add_made_to_draft(draft, still, None, emoji("🔴"), String::new())
        .await
        .unwrap();
    let d = ana.core.draft(draft).await.unwrap();
    assert_eq!(
        d.stickers
            .iter()
            .map(|x| (x.duration_ms > 0, x.has_sound))
            .collect::<Vec<_>>(),
        vec![(true, true), (false, false)]
    );
    assert_eq!(
        ana.core
            .draft_sticker_sound(draft, d.stickers[0].id)
            .await
            .unwrap(),
        sound.m4a
    );
    let link = ana.core.publish_draft(draft).await.unwrap();
    let preview = ben.core.preview_pack(link).await.unwrap();
    let items = &preview.pack.items;
    assert_eq!(items.len(), 2, "the sound isn't a sticker");
    assert_eq!(items[0].duration_ms, made.duration_ms);
    assert_ne!(items[0].sound, 0);
    assert_eq!((items[1].duration_ms, items[1].sound), (0, 0));
    let pack = ben.core.add_previewed_pack(preview.pack.id).await.unwrap();
    assert_eq!(
        ben.core
            .pack_sticker_sound(pack.id, items[0].object)
            .await
            .unwrap(),
        sound.m4a
    );

    // --- Sent from the pack, it still goes alone, art and sound whole.
    let id = ben
        .core
        .send_sticker(a.id, Some(pack.id), items[0].object)
        .await
        .unwrap();
    ana.receives(b.id).await;
    let got = message(&ana, id).await;
    let MessageBody::Sticker { emoji: e, pack, .. } = &got.body else {
        panic!("not a sticker: {:?}", got.body);
    };
    assert_eq!((e.as_str(), *pack), ("⚽", [0; 16]));
    let art = ana.core.file(b.id, id, 0).await.unwrap();
    assert_eq!(
        sticker_animation(&art).unwrap().unwrap().duration_ms,
        made.duration_ms
    );
    assert_eq!(ana.core.file(b.id, id, 1).await.unwrap(), sound.m4a);
    assert!(ana.core.message_sticker(b.id, id).await.unwrap().has_sound);
}

/// A picture of `w` × `h`, a gradient (so a scene has something to keep).
fn photo(w: u32, h: u32) -> Vec<u8> {
    let mut image = image::RgbaImage::new(w, h);
    for (x, y, p) in image.enumerate_pixels_mut() {
        *p = image::Rgba([
            (x % 256).to_le_bytes()[0],
            (y % 256).to_le_bytes()[0],
            120,
            255,
        ]);
    }
    let mut out = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut out),
        image.as_raw(),
        w,
        h,
        image::ExtendedColorType::Rgba8,
    )
    .unwrap();
    out
}

/// Chat scenes and emoticons made on a phone (D-0347): each kind takes only its own art and
/// words; a scene is shared and chosen for a chat; an emoticon is found by its shortcode and
/// goes inside a text as a picture the other person sees without the pack.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scenes_and_emoticons_are_made_shared_and_used() {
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
    ana.core.open_chat(b.id, 50).await.unwrap();

    let refused = ana
        .core
        .create_draft_of(PackKind::Sounds, "Sounds".into(), String::new())
        .await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");

    // --- A scene: photos only, fitted, its kind kept.
    let scene = ana
        .core
        .create_draft_of(PackKind::Scene, "Beach".into(), "Ana".into())
        .await
        .unwrap();
    let refused = ana
        .core
        .add_scene_to_draft(scene, photo(200, 900), String::new())
        .await;
    assert!(
        matches!(refused, Err(CoreError::Invalid(_))),
        "too small: {refused:?}"
    );
    let refused = ana
        .core
        .add_picture_to_draft(scene, png(0), emoji("🌊"), String::new())
        .await;
    assert!(
        matches!(refused, Err(CoreError::Invalid(_))),
        "not a sticker pack: {refused:?}"
    );
    ana.core
        .add_scene_to_draft(scene, photo(1600, 3200), "waves at dusk".into())
        .await
        .unwrap();
    let d = ana.core.draft(scene).await.unwrap();
    assert_eq!(d.kind, PackKind::Scene);
    assert_eq!((d.stickers[0].width, d.stickers[0].height), (1280, 2560));
    let refused = ana
        .core
        .send_draft_sticker(b.id, scene, d.stickers[0].id)
        .await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");
    let link = ana.core.publish_draft(scene).await.unwrap();
    let preview = ben.core.preview_pack(link).await.unwrap();
    assert_eq!(preview.pack.kind, PackKind::Scene);
    let added = ben.core.add_previewed_pack(preview.pack.id).await.unwrap();
    ben.core
        .set_chat_scene(
            a.id,
            Some(added.id),
            0,
            songbird_session::SceneFrame::default(),
            false,
        )
        .await
        .unwrap();
    let art = ben
        .core
        .pack_item(added.id, added.items[0].object)
        .await
        .unwrap();
    assert_eq!(&art[..4], b"RIFF");

    // --- Emoticons: named by shortcodes, unique in the pack.
    let faces = ana
        .core
        .create_draft_of(PackKind::Emoticons, "Faces".into(), String::new())
        .await
        .unwrap();
    let refused = ana
        .core
        .add_emoticon_to_draft(faces, png(1), Vec::new(), String::new())
        .await;
    assert!(
        matches!(refused, Err(CoreError::Invalid(_))),
        "no name: {refused:?}"
    );
    let refused = ana
        .core
        .add_emoticon_to_draft(faces, png(1), vec!["two words".into()], String::new())
        .await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");
    let wave = ana
        .core
        .add_emoticon_to_draft(
            faces,
            png(1),
            vec!["Wave".into(), "hi".into()],
            String::new(),
        )
        .await
        .unwrap();
    let refused = ana
        .core
        .add_emoticon_to_draft(faces, png(2), vec![":wave:".into()], String::new())
        .await;
    assert!(
        matches!(refused, Err(CoreError::Invalid(_))),
        "taken: {refused:?}"
    );
    ana.core
        .add_emoticon_to_draft(
            faces,
            png(2),
            vec!["party_parrot".into()],
            "a dancing parrot".into(),
        )
        .await
        .unwrap();
    ana.core
        .update_draft_emoticon(
            faces,
            wave,
            vec!["wave".into(), "hello".into()],
            String::new(),
        )
        .await
        .unwrap();
    let d = ana.core.draft(faces).await.unwrap();
    assert_eq!(d.stickers[0].shortcodes, vec![":wave:", ":hello:"]);
    ana.core.publish_draft(faces).await.unwrap();

    // Found by what follows a typed colon: names starting with it first.
    let found = ana.core.emoticons(":par".into()).await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].shortcode.as_str(), found[0].description.as_str()),
        (":party_parrot:", "a dancing parrot")
    );
    let found = ana.core.emoticons("he".into()).await.unwrap();
    assert_eq!(found[0].shortcode, ":hello:");
    assert_eq!(found[0].description, "hello", "named by its shortcode");
    assert_eq!(ana.core.emoticons(String::new()).await.unwrap().len(), 2);
    assert_eq!(ana.core.emoticons("zzz".into()).await.unwrap(), Vec::new());

    // Sent inside a text: Ben sees it with no pack of his own.
    let e = &found[0];
    let art = ana.core.pack_item(e.pack, e.object).await.unwrap();
    let id = ana
        .core
        .send_text_with_pictures(
            b.id,
            "hey \u{FFFC}".into(),
            vec![OutgoingPicture {
                bytes: art.clone(),
                description: e.shortcode.clone(),
            }],
            None,
        )
        .await
        .unwrap();
    ben.receives(a.id).await;
    let got = message(&ben, id).await;
    let MessageBody::Text { text, pictures, .. } = &got.body else {
        panic!("not a text: {:?}", got.body);
    };
    assert_eq!(text, "hey :hello:");
    assert_eq!(pictures.len(), 1);
    assert_eq!(ben.core.emoticons(String::new()).await.unwrap(), Vec::new());
    assert_eq!(
        ben.core.file(a.id, id, pictures[0].file).await.unwrap(),
        ana.core.file(a.id, id, pictures[0].file).await.unwrap()
    );
    // An emoticon as a reaction (D-0350): its picture goes with it, so Ben sees it without the
    // pack, and can't react with one he hasn't got.
    let refused = ben
        .core
        .react_with_emoticon(a.id, a.id, id, e.pack, e.object)
        .await;
    assert!(matches!(refused, Err(CoreError::Invalid(_))), "{refused:?}");
    ana.core
        .react_with_emoticon(b.id, a.id, id, e.pack, e.object)
        .await
        .unwrap();
    let reacted = ben
        .conversation_until(|m| {
            m.iter()
                .find(|x| x.id == id)
                .and_then(|x| x.reactions.iter().find(|r| r.picture.is_some()).cloned())
        })
        .await;
    assert_eq!(
        (reacted.emoji.as_str(), reacted.by.as_slice()),
        (":wave:", &[a.id][..])
    );
    let sha = reacted.picture.unwrap();
    assert_eq!(ben.core.reaction_picture(sha).await.unwrap(), art);
    assert_eq!(ben.core.reaction_picture(sha).await.unwrap(), art, "kept");
    assert_eq!(
        ana.core.reaction_picture(sha).await.unwrap(),
        art,
        "the sender's own"
    );
    assert!(ben.core.reaction_picture([0; 32]).await.is_err());
    // "All" lists the newest first, across emoji: Ben's 😮 came after Ana's emoticon.
    ben.core.react(a.id, a.id, id, "😮".into()).await.unwrap();
    let all = ben
        .conversation_until(|m| {
            m.iter()
                .find(|x| x.id == id && x.reacted.len() == 2)
                .map(|x| x.reacted.clone())
        })
        .await;
    assert_eq!(all, vec![b.id, a.id]);
    ben.core.forget_emoji_used().await.unwrap();
    // An emoji replaces it, as any reaction does.
    ana.core.react(b.id, a.id, id, "👍".into()).await.unwrap();
    ben.conversation_until(|m| {
        m.iter()
            .find(|x| x.id == id)
            .filter(|x| {
                x.reactions
                    .iter()
                    .any(|r| r.emoji == "👍" && r.picture.is_none())
            })
            .filter(|x| !x.reactions.iter().any(|r| r.picture.is_some()))
            .map(|_| ())
    })
    .await;

    // The picker's own state (D-0349): what was sent and reacted with counts by itself.
    assert_eq!(
        ben.core.frequent_emoji(8).await.unwrap(),
        Vec::<String>::new()
    );
    ben.core
        .send_text(a.id, "ok 🔥".into(), None)
        .await
        .unwrap();
    ben.core.react(a.id, a.id, id, "😂".into()).await.unwrap();
    ben.core.react(a.id, a.id, id, "🔥".into()).await.unwrap();
    assert_eq!(ben.core.frequent_emoji(8).await.unwrap()[0], "🔥");
    assert!(
        ben.core
            .frequent_emoji(8)
            .await
            .unwrap()
            .contains(&"😂".to_owned())
    );
    assert!(matches!(
        ben.core.note_emoji_used("not one".into()).await,
        Err(CoreError::Invalid(_))
    ));
    ben.core
        .set_emoji_tone(songbird_session::emoji::catalogue::Tone::Medium)
        .await
        .unwrap();
    assert_eq!(
        ben.core.emoji_tone().await.unwrap(),
        songbird_session::emoji::catalogue::Tone::Medium
    );
    ben.core.forget_emoji_used().await.unwrap();
    assert_eq!(
        ben.core.frequent_emoji(8).await.unwrap(),
        Vec::<String>::new()
    );
}
