#![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]

use proptest::prelude::*;

use super::*;
use crate::schema::{
    DataMessage, Message, MessageRef, PollVote, SceneChange, Span, Text, content::Body,
    data_message::Kind, span,
};

fn text_content(body: &str) -> Content {
    Content {
        version: VERSION,
        message_id: vec![1; ID_LEN],
        sent_at_ms: 1_800_000_000_000,
        body: Some(Body::Data(DataMessage {
            kind: Some(Kind::Message(Message {
                text: Some(Text {
                    body: body.into(),
                    spans: vec![],
                }),
                ..Message::default()
            })),
            ..DataMessage::default()
        })),
        ..Content::default()
    }
}

#[test]
fn franking_commitment_known_answer() {
    // Recomputed independently: Python's hmac over the same context and bytes.
    assert_eq!(
        hex::encode(commitment(&[0x42; 32], b"hello")),
        "13997e62c03ebcbe38fec3dc88e8b002d8f90378f5e174db2563cbef853680f5"
    );
}

#[test]
fn padding_is_canonical() {
    for n in [0usize, 1, 158, 159, 160, 161, 319, 320] {
        let bytes = vec![7u8; n];
        let p = pad(&bytes);
        assert!(p.len().is_multiple_of(PAD_BLOCK) && p.len() > n && p.len() - n <= PAD_BLOCK);
        assert_eq!(unpad(&p).unwrap(), bytes.as_slice());
    }
    // Missing marker, all zeros, a length off the block, a second block of padding, too large.
    assert_eq!(unpad(&[0u8; 160]), Err(Error::Padding));
    assert_eq!(unpad(&[1u8; 160]), Err(Error::Padding));
    assert_eq!(unpad(&[0x80u8; 161]), Err(Error::Padding));
    let mut two = vec![1u8, 0x80];
    two.resize(320, 0);
    assert_eq!(unpad(&two), Err(Error::Padding));
    assert_eq!(unpad(&[]), Err(Error::Padding));
    assert_eq!(
        unpad(&vec![0x80; MAX_PADDED + PAD_BLOCK]),
        Err(Error::TooLarge)
    );
}

#[test]
fn sealed_plaintexts_open_and_franking_verifies() {
    let c = text_content("hi");
    let (padded, commit) = seal(&c, Some([9; 32])).unwrap();
    assert!(padded.len().is_multiple_of(PAD_BLOCK));
    let o = open(&padded).unwrap();
    assert_eq!(o.content, c);
    assert_eq!(o.franking_key, Some([9; 32]));
    assert!(o.franking_matches(&commit.unwrap()));
    assert!(!o.franking_matches(&[0; 32]));
    assert!(!o.needs_update());

    let (padded, commit) = seal(&c, None).unwrap();
    assert!(commit.is_none());
    let o = open(&padded).unwrap();
    assert_eq!(o.franking_key, None);
    assert!(!o.franking_matches(&commitment(&[9; 32], &o.content_bytes)));
}

#[test]
fn a_newer_writer_asks_for_an_update() {
    let mut c = text_content("hi");
    c.required_version = VERSION + 1;
    let (padded, _) = seal(&c, None).unwrap();
    assert!(open(&padded).unwrap().needs_update());
}

#[test]
fn bounds_are_refused_with_their_field() {
    let mut c = text_content("hi");
    c.message_id = vec![1; 15];
    assert_eq!(
        seal(&c, None).unwrap_err(),
        Error::Invalid("content.message_id")
    );

    let mut c = text_content("é");
    if let Some(Body::Data(d)) = &mut c.body
        && let Some(Kind::Message(m)) = &mut d.kind
    {
        // A span ending inside the two-byte character.
        m.text.as_mut().unwrap().spans.push(Span {
            start: 0,
            length: 1,
            kind: Some(span::Kind::Style(span::Style::Bold.into())),
        });
    }
    assert_eq!(seal(&c, None).unwrap_err(), Error::Invalid("span.range"));

    let big = "x".repeat(validate::MAX_TEXT + 1);
    assert_eq!(
        seal(&text_content(&big), None).unwrap_err(),
        Error::Invalid("text.body")
    );

    let vote = |options: Vec<u32>| Content {
        body: Some(Body::Data(DataMessage {
            kind: Some(Kind::PollVote(PollVote {
                poll: Some(MessageRef {
                    author: vec![2; 16],
                    message_id: vec![3; 16],
                }),
                options,
                counter: 1,
            })),
            ..DataMessage::default()
        })),
        ..text_content("")
    };
    assert!(seal(&vote(vec![0, 11]), None).is_ok());
    assert_eq!(
        seal(&vote(vec![1, 1]), None).unwrap_err(),
        Error::Invalid("vote.options")
    );
    assert_eq!(
        seal(&vote(vec![12]), None).unwrap_err(),
        Error::Invalid("vote.options")
    );
    assert_eq!(
        seal(&vote(vec![40]), None).unwrap_err(),
        Error::Invalid("vote.options")
    );
}

#[test]
fn a_franking_key_of_the_wrong_length_is_refused() {
    let p = Plaintext {
        content: text_content("hi").encode_to_vec(),
        franking_key: vec![1; 31],
        profile_key: Vec::new(),
    };
    assert_eq!(
        open(&pad(&p.encode_to_vec())).unwrap_err(),
        Error::Invalid("plaintext.franking_key")
    );
}

#[test]
fn the_profile_key_travels_beside_the_committed_content() {
    let c = text_content("accepting your request");
    let (padded, commit) = seal_with_profile_key(&c, Some([5; 32]), Some([0x77; 32])).unwrap();
    let o = open(&padded).unwrap();
    assert_eq!(o.profile_key, Some([0x77; 32]));
    assert!(o.franking_matches(&commit.unwrap()));
    // What a report would reveal (the committed bytes) does not hold it.
    assert!(!o.content_bytes.windows(32).any(|w| w == [0x77; 32]));
}

#[test]
fn debug_prints_no_content() {
    let c = text_content("secret words");
    let d = format!(
        "{c:?} {:?}",
        open(&seal(&c, Some([5; 32])).unwrap().0).unwrap()
    );
    assert!(!d.contains("secret"), "{d}");
    assert!(!d.contains("5, 5"), "{d}");
}

proptest! {
    #[test]
    fn open_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let _ = open(&bytes);
        let _ = open(&pad(&bytes));
    }

    #[test]
    fn any_text_round_trips(body in "\\PC{0,200}") {
        let c = text_content(&body);
        if body.is_empty() {
            prop_assert!(seal(&c, None).is_err());
        } else {
            let (p, _) = seal(&c, None).unwrap();
            prop_assert_eq!(open(&p).unwrap().content, c);
        }
    }
}

#[test]
fn a_storage_sync_carries_no_key_or_a_whole_one() {
    use crate::schema::{StorageSync, SyncMessage, sync_message};
    let with = |key: Vec<u8>| Content {
        body: Some(Body::Sync(SyncMessage {
            kind: Some(sync_message::Kind::Storage(StorageSync {
                key,
                changed: true,
            })),
        })),
        ..text_content("")
    };
    assert!(validate::content(&with(Vec::new())).is_ok());
    assert!(validate::content(&with(vec![7; KEY_LEN])).is_ok());
    assert!(validate::content(&with(vec![7; 31])).is_err());
}

#[test]
fn albums_are_checked() {
    use crate::schema::{Album, AttachmentPointer};
    let photo = || AttachmentPointer {
        object_id: vec![1; 32],
        key: vec![2; 64],
        digest: vec![3; 32],
        size: 10,
        content_type: "image/jpeg".into(),
        ..Default::default()
    };
    let album = |id: usize, index: u32, count: u32| Album {
        id: vec![9; id],
        index,
        count,
    };
    let check = |m: Message| validate::message_for_tests(&m);
    let with = |a: Album, attachments: Vec<AttachmentPointer>, view_once: bool| Message {
        attachments,
        view_once,
        album: Some(a),
        ..Default::default()
    };
    assert!(check(with(album(16, 0, 2), vec![photo()], false)).is_ok());
    assert!(check(with(album(16, 99, 100), vec![photo()], false)).is_ok());
    // A short id, an index past the end, one item or too many, no photo, view once.
    assert!(check(with(album(15, 0, 2), vec![photo()], false)).is_err());
    assert!(check(with(album(16, 2, 2), vec![photo()], false)).is_err());
    assert!(check(with(album(16, 0, 1), vec![photo()], false)).is_err());
    assert!(check(with(album(16, 0, 101), vec![photo()], false)).is_err());
    assert!(check(with(album(16, 0, 2), Vec::new(), false)).is_err());
    assert!(check(with(album(16, 0, 2), vec![photo()], true)).is_err());
}

#[test]
#[allow(clippy::too_many_lines, reason = "one case per rule")]
fn pictures_inside_text_are_checked() {
    use crate::schema::{AttachmentPointer, InlineImage, StickerRef, Text};
    let png = |size: u64, content_type: &str| AttachmentPointer {
        object_id: vec![1; 32],
        key: vec![2; 64],
        digest: vec![3; 32],
        size,
        content_type: content_type.into(),
        ..Default::default()
    };
    let at = |start: u32, length: u32, file: u32| InlineImage {
        start,
        length,
        file,
    };
    // "hi " then a 9-byte description, " and " then it again: "hi smiling… and smiling…".
    let body = "hi cat in 🕶 and cat in 🕶";
    let first = u32::try_from(body.find("cat").unwrap()).unwrap();
    let second = u32::try_from(body.rfind("cat").unwrap()).unwrap();
    let span = u32::try_from("cat in 🕶".len()).unwrap();
    let with = |images: Vec<InlineImage>, files: Vec<AttachmentPointer>| Message {
        text: Some(Text {
            body: body.into(),
            spans: Vec::new(),
        }),
        inline_images: images,
        inline_files: files,
        ..Default::default()
    };
    let check = |m: Message| validate::message_for_tests(&m);
    let ok = || {
        with(
            vec![at(first, span, 0), at(second, span, 0)],
            vec![png(900, "image/png")],
        )
    };
    assert!(check(ok()).is_ok());
    assert!(
        check(with(
            vec![at(first, span, 0), at(second, span, 1)],
            vec![png(900, "image/png"), png(900, "image/webp")]
        ))
        .is_ok()
    );
    // Out of order, overlapping, past the end, empty, off a character boundary.
    assert!(
        check(with(
            vec![at(second, span, 0), at(first, span, 0)],
            vec![png(9, "image/png")]
        ))
        .is_err()
    );
    assert!(
        check(with(
            vec![at(first, span, 0), at(first + 1, 2, 0)],
            vec![png(9, "image/png")]
        ))
        .is_err()
    );
    assert!(
        check(with(
            vec![at(second, span + 1, 0)],
            vec![png(9, "image/png")]
        ))
        .is_err()
    );
    assert!(check(with(vec![at(first, 0, 0)], vec![png(9, "image/png")])).is_err());
    assert!(
        check(with(
            vec![at(second, span - 1, 0)],
            vec![png(9, "image/png")]
        ))
        .is_err()
    );
    // A missing picture, an unused one, too large, empty, not a PNG or WebP, none at all.
    assert!(check(with(vec![at(first, span, 1)], vec![png(9, "image/png")])).is_err());
    assert!(
        check(with(
            vec![at(first, span, 0)],
            vec![png(9, "image/png"), png(9, "image/png")]
        ))
        .is_err()
    );
    assert!(
        check(with(
            vec![at(first, span, 0)],
            vec![png(validate::MAX_INLINE_FILE + 1, "image/png")]
        ))
        .is_err()
    );
    assert!(check(with(vec![at(first, span, 0)], vec![png(0, "image/png")])).is_err());
    assert!(
        check(with(
            vec![at(first, span, 0)],
            vec![png(9, "image/svg+xml")]
        ))
        .is_err()
    );
    assert!(check(with(vec![at(first, span, 0)], Vec::new())).is_err());
    assert!(check(with(Vec::new(), vec![png(9, "image/png")])).is_err());
    // Never beside attachments or a sticker, nor without text.
    let mut m = ok();
    m.attachments = vec![png(9, "image/png")];
    assert!(check(m).is_err());
    let mut m = ok();
    m.sticker = Some(StickerRef {
        pack_id: vec![0; 16],
        pack_key: vec![0; 32],
        ..Default::default()
    });
    assert!(check(m).is_err());
    let mut m = ok();
    m.text = None;
    m.contacts = vec![schema::ContactCard::default()];
    assert!(check(m).is_err());
    // Too many places.
    let many = (0..=u32::try_from(validate::MAX_INLINE_IMAGES).unwrap())
        .map(|i| at(i, 1, 0))
        .collect();
    let mut m = with(many, vec![png(9, "image/png")]);
    m.text = Some(Text {
        body: "x".repeat(100),
        spans: Vec::new(),
    });
    assert!(check(m).is_err());
}

#[test]
fn a_stickers_description_is_bounded() {
    use crate::schema::StickerRef;
    let with = |description: String| Message {
        sticker: Some(StickerRef {
            pack_id: vec![0; 16],
            pack_key: vec![0; 32],
            description,
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(validate::message_for_tests(&with("a cat in sunglasses".into())).is_ok());
    assert!(validate::message_for_tests(&with("x".repeat(257))).is_err());
}

#[test]
fn a_stickers_sound_is_audio_beside_its_artwork() {
    use crate::schema::{AttachmentPointer, StickerRef};
    let png = |n: u8, content_type: &str| AttachmentPointer {
        object_id: vec![n; 32],
        key: vec![2; 64],
        digest: vec![3; 32],
        size: 1_000,
        content_type: content_type.into(),
        ..Default::default()
    };
    let with = |data: Option<AttachmentPointer>, sound: AttachmentPointer| Message {
        sticker: Some(StickerRef {
            pack_id: vec![0; 16],
            pack_key: vec![0; 32],
            data,
            sound: Some(sound),
            ..Default::default()
        }),
        ..Default::default()
    };
    let art = png(1, "image/webp");
    let sound = png(2, "audio/mp4");
    assert!(validate::message_for_tests(&with(Some(art.clone()), sound.clone())).is_ok());
    assert!(validate::message_for_tests(&with(None, sound)).is_err());
    assert!(validate::message_for_tests(&with(Some(art), png(3, "image/png"))).is_err());
}

#[test]
fn a_location_request_is_the_whole_message_and_answers_name_it() {
    use crate::schema::{EventCreate, LocationDecline, LocationPin, LocationRequest};
    let check = |m: Message| validate::message_for_tests(&m);
    let request = || Message {
        location_request: Some(LocationRequest {}),
        ..Default::default()
    };
    assert!(check(request()).is_ok(), "a request alone is a message");
    // Nothing goes with it: no text, place, quote, or forward.
    assert!(
        check(Message {
            text: Some(Text {
                body: "where are you?".into(),
                spans: Vec::new(),
            }),
            ..request()
        })
        .is_err()
    );
    assert!(
        check(Message {
            location: Some(LocationPin::default()),
            ..request()
        })
        .is_err()
    );
    assert!(
        check(Message {
            forward_count: 1,
            ..request()
        })
        .is_err()
    );
    let reference = |n: usize| MessageRef {
        author: vec![1; 16],
        message_id: vec![2; n],
    };
    let answer = |r: MessageRef| Message {
        location: Some(LocationPin {
            latitude_e7: 444_268_000,
            longitude_e7: 261_025_000,
            answers: Some(r),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(check(answer(reference(16))).is_ok());
    assert!(check(answer(reference(15))).is_err(), "a whole message id");
    // An event's place answers nothing.
    assert!(
        check(Message {
            event: Some(EventCreate {
                title: "Lunch".into(),
                location: Some(LocationPin {
                    answers: Some(reference(16)),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        })
        .is_err()
    );
    // A decline names the request.
    let decline = |request: Option<MessageRef>| {
        let c = Content {
            version: 1,
            message_id: vec![3; 16],
            sent_at_ms: 1,
            body: Some(Body::Data(DataMessage {
                kind: Some(Kind::LocationDecline(LocationDecline { request })),
                ..Default::default()
            })),
            ..Default::default()
        };
        validate::content(&c)
    };
    assert!(decline(Some(reference(16))).is_ok());
    assert!(decline(None).is_err());
}

#[test]
fn a_scene_change_is_a_whole_scene_or_none() {
    let with = |c: SceneChange| {
        let mut content = text_content("");
        content.body = Some(Body::Data(DataMessage {
            kind: Some(Kind::SceneChange(c)),
            ..DataMessage::default()
        }));
        validate::content(&content)
    };
    let good = || SceneChange {
        pack_id: vec![1; ID_LEN],
        pack_key: vec![2; KEY_LEN],
        object: 2,
        focus_x: 300,
        focus_y: 1000,
        zoom: 180,
        strength: 0,
    };
    assert_eq!(with(good()), Ok(()));
    assert_eq!(with(SceneChange::default()), Ok(()), "taken away");
    let bad: [fn(&mut SceneChange); 8] = [
        |c| c.pack_id.clear(),
        |c| c.pack_key.pop().map(drop).unwrap_or_default(),
        |c| c.object = 0,
        |c| c.object = 201,
        |c| c.focus_x = 1001,
        |c| c.zoom = 99,
        |c| c.zoom = 501,
        |c| c.strength = 4,
    ];
    for (n, change) in bad.iter().enumerate() {
        let mut c = good();
        change(&mut c);
        assert!(with(c).is_err(), "case {n}");
    }
}

/// A group's receipts survive sealing and opening: the body's tag must be among the
/// oneof's decoded tags, or a reader would see no body at all.
#[test]
fn a_group_receipt_opens_as_one() {
    use crate::schema::{GroupReceipt, SealedReceipts};
    let content = Content {
        version: VERSION,
        message_id: vec![1; ID_LEN],
        sent_at_ms: 1,
        body: Some(Body::GroupReceipt(GroupReceipt {
            group_id: vec![2; ID_LEN],
            ephemeral: vec![3; 32],
            parts: vec![SealedReceipts {
                device: vec![4; ID_LEN],
                sealed: vec![5; 48],
            }],
        })),
        ..Content::default()
    };
    let (padded, _) = seal(&content, None).unwrap();
    assert_eq!(open(&padded).unwrap().content, content);
}

#[test]
fn stories_have_bounded_styles_redacted_debug_and_a_stable_encoding() {
    use prost::Message as _;
    let mut post = schema::Story {
        text: "sky".into(),
        palette: 11,
        font: 3,
        media: None,
        ..Default::default()
    };
    assert_eq!(hex::encode(post.encode_to_vec()), "0a03736b79100b1803");
    assert!(!format!("{post:?}").contains("sky"));
    let mut content = text_content("unused");
    content.body = Some(Body::Story(post.clone()));
    let (sealed, commitment) = seal(&content, Some([17; 32])).unwrap();
    let opened = open(&sealed).unwrap();
    assert_eq!(opened.content, content);
    assert!(opened.franking_matches(&commitment.unwrap()));
    post.palette = 12;
    assert!(validate::story(&post).is_err());
    post.palette = 0;
    post.font = 4;
    assert!(validate::story(&post).is_err());
    post.font = 0;
    post.text = " ".into();
    assert!(validate::story(&post).is_err());
    post.text = "🐦".repeat(256);
    assert!(validate::story(&post).is_ok());
    post.text.push('a');
    assert!(validate::story(&post).is_err());
}

#[test]
fn story_controls_only_carry_one_id() {
    for make in [Body::StoryView, Body::StoryDelete] {
        let mut c = text_content("unused");
        c.body = Some(make(vec![3; 16]));
        assert_eq!(open(&seal(&c, None).unwrap().0).unwrap().content, c);
        c.body = Some(make(vec![3; 17]));
        assert!(seal(&c, None).is_err());
    }
}

#[test]
fn own_story_sync_has_a_bounded_audience_and_unambiguous_deletion() {
    let mut update = schema::OwnStorySync {
        id: vec![7; 16],
        sent_at_ms: 123,
        post: Some(schema::Story {
            text: "sky".into(),
            ..Default::default()
        }),
        audience: vec![vec![2; 16]],
        deleted: false,
        repliers: vec![],
    };
    let valid = |u: &schema::OwnStorySync| {
        let mut c = text_content("unused");
        c.body = Some(Body::Sync(schema::SyncMessage {
            kind: Some(schema::sync_message::Kind::OwnStory(u.clone())),
        }));
        validate::content(&c).is_ok()
    };
    assert!(valid(&update));
    update.repliers.push(vec![9; 16]);
    assert!(!valid(&update));
    update.repliers.clear();
    assert!(!format!("{update:?}").contains("sky"));
    update.audience.push(vec![2; 16]);
    assert!(!valid(&update));
    update.audience = (1..=65).map(|i| vec![i; 16]).collect();
    assert!(!valid(&update));
    update.audience.clear();
    assert!(!valid(&update));
    update.deleted = true;
    assert!(!valid(&update));
    update.post = None;
    assert!(valid(&update));
    update.id.pop();
    assert!(!valid(&update));
}

#[test]
fn rich_replies_are_direct_and_never_forward_story_context() {
    for (size, group, forwards, valid) in [
        (16, false, 0, true),
        (17, false, 0, false),
        (16, true, 0, false),
        (16, false, 1, false),
    ] {
        let mut c = text_content("Lovely");
        if let Some(Body::Data(d)) = &mut c.body {
            if group {
                d.group_id = vec![2; 16];
            }
            if let Some(Kind::Message(m)) = &mut d.kind {
                m.story_id = vec![3; size];
                m.forward_count = forwards;
            }
        }
        assert_eq!(validate::content(&c).is_ok(), valid);
    }
}

#[test]
fn a_story_response_is_a_like_and_nothing_else() {
    use prost::Message as _;
    let valid = |r: &schema::StoryResponse| {
        let mut c = text_content("unused");
        c.body = Some(Body::StoryResponse(r.clone()));
        validate::content(&c).is_ok()
    };
    let mut r = schema::StoryResponse {
        id: vec![7; 16],
        like: Some(true),
    };
    assert_eq!(
        hex::encode(r.encode_to_vec()),
        "0a10070707070707070707070707070707071001"
    );
    assert!(valid(&r));
    r.like = Some(false);
    assert!(valid(&r));
    r.id.pop();
    assert!(!valid(&r));
    // Words sent the way they once were say nothing: an answer goes to the chat.
    let words = hex::decode("0a10070707070707070707070707070707071a026869").unwrap();
    let words = schema::StoryResponse::decode(words.as_slice()).unwrap();
    assert!(!valid(&words));
}
