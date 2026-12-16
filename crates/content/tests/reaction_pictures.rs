//! A reaction with an emoticon of the reactor's (D-0339): its picture is checked as strictly as
//! any file, and a plain reaction carries none.

use songbird_content::schema::{
    AttachmentPointer, Content, DataMessage, MessageRef, Reaction, content::Body,
    data_message::Kind,
};
use songbird_content::validate;

/// A way to spoil a reaction, and why it should be refused.
type Spoil = (&'static str, Box<dyn Fn(&mut Reaction)>);

fn with(r: Reaction) -> Content {
    Content {
        version: 1,
        message_id: vec![1; 16],
        sent_at_ms: 1_800_000_000_000,
        body: Some(Body::Data(DataMessage {
            kind: Some(Kind::Reaction(r)),
            ..Default::default()
        })),
        ..Content::default()
    }
}

fn picture() -> AttachmentPointer {
    AttachmentPointer {
        object_id: vec![2; 32],
        key: vec![3; 64],
        digest: vec![4; 32],
        size: 4_000,
        content_type: "image/webp".into(),
        width: 128,
        height: 128,
        ..Default::default()
    }
}

fn emoticon() -> Reaction {
    Reaction {
        target: Some(MessageRef {
            author: vec![5; 16],
            message_id: vec![6; 16],
        }),
        emoji: ":party_parrot:".into(),
        counter: 3,
        picture: Some(picture()),
        picture_sha256: vec![7; 32],
        ..Default::default()
    }
}

#[test]
fn an_emoticon_reaction_is_taken() {
    assert!(validate::content(&with(emoticon())).is_ok());
}

#[test]
fn a_bad_emoticon_reaction_is_refused() {
    let bad: Vec<Spoil> = vec![
        ("no hash", Box::new(|r| r.picture_sha256.clear())),
        ("short hash", Box::new(|r| r.picture_sha256 = vec![1; 31])),
        ("not a name", Box::new(|r| r.emoji = "🎉".into())),
        ("capitals", Box::new(|r| r.emoji = ":Party:".into())),
        ("one letter", Box::new(|r| r.emoji = ":p:".into())),
        ("removing", Box::new(|r| r.remove = true)),
        (
            "too large",
            Box::new(|r| {
                if let Some(p) = &mut r.picture {
                    p.size = 64 * 1024 + 1;
                }
            }),
        ),
        (
            "empty",
            Box::new(|r| {
                if let Some(p) = &mut r.picture {
                    p.size = 0;
                }
            }),
        ),
        (
            "a video",
            Box::new(|r| {
                if let Some(p) = &mut r.picture {
                    p.content_type = "video/mp4".into();
                }
            }),
        ),
        (
            "too wide",
            Box::new(|r| {
                if let Some(p) = &mut r.picture {
                    p.width = 513;
                }
            }),
        ),
        (
            "a broken pointer",
            Box::new(|r| {
                if let Some(p) = &mut r.picture {
                    p.key.clear();
                }
            }),
        ),
    ];
    for (why, change) in bad {
        let mut r = emoticon();
        change(&mut r);
        assert!(validate::content(&with(r)).is_err(), "{why}");
    }
}

#[test]
fn a_plain_reaction_carries_no_hash() {
    let mut r = emoticon();
    r.picture = None;
    r.emoji = "👍".into();
    assert!(validate::content(&with(r.clone())).is_err());
    r.picture_sha256.clear();
    assert!(validate::content(&with(r)).is_ok());
}
