//! Edits replace only the displayed text. The original content, its
//! media pointers and the stored files are never rewritten.

use super::{
    Body, Content, DataMessage, MessageRow, Received, Result, Status, Store, Text, data_message,
    now_ms, schema,
};
use prost::Message as _;

pub(super) fn in_content(content: &Content) -> Option<&schema::Edit> {
    match &content.body {
        Some(Body::Data(DataMessage {
            kind: Some(data_message::Kind::Edit(edit)),
            ..
        })) => Some(edit),
        _ => None,
    }
}

/// Native menus expose caption editing for the first 15 minutes. A peer's
/// validated event uses the protocol window and the times in the two messages.
pub(super) fn allows_edit(
    row: &MessageRow,
    chat: &[u8; 16],
    text: &str,
    at: u64,
    local: bool,
) -> bool {
    use songbird_content::validate::{MAX_CAPTION, MAX_TEXT};
    if row.chat != *chat
        || !songbird_content::state::edits::in_window(row.sent_ms, at)
        || text.len() > MAX_TEXT
        || (!text.is_empty() && text.trim().is_empty())
    {
        return false;
    }
    let Ok(Content {
        body:
            Some(Body::Data(DataMessage {
                kind: Some(data_message::Kind::Message(m)),
                ..
            })),
        ..
    }) = Content::decode(row.content.as_slice())
    else {
        return false;
    };
    if m.view_once
        || m.album.is_some()
        || m.sticker.is_some()
        || m.event.is_some()
        || m.location.is_some()
        || m.location_request.is_some()
        || m.poll.is_some()
        || !m.contacts.is_empty()
    {
        return false;
    }
    match m.attachments.as_slice() {
        [] => m.text.is_some() && !text.is_empty(),
        [file] => {
            m.inline_images.is_empty()
                && m.inline_files.is_empty()
                && matches!(file.flags, 0 | 4)
                && (file.content_type.starts_with("image/")
                    || file.content_type.starts_with("video/"))
                && text.len() <= MAX_CAPTION
                && (!local
                    || (at - row.sent_ms < 15 * 60_000
                        && matches!(row.status, Status::Sent | Status::Delivered | Status::Read)))
        }
        _ => false,
    }
}

pub(super) fn receive(
    store: &Store,
    chat: &[u8; 16],
    author: &[u8; 16],
    edit: &schema::Edit,
    sent_ms: u64,
) -> Result<Received> {
    let (Ok(id), Some(text)) = (
        <[u8; 16]>::try_from(edit.target_message_id.as_slice()),
        &edit.text,
    ) else {
        return Ok(Received::Nothing);
    };
    let Some(row) = store.message(author, &id)? else {
        return Ok(Received::Nothing);
    };
    if edit.revision == 0
        || edit.revision < row.edit_revision
        || !allows_edit(&row, chat, &text.body, sent_ms, false)
        || store.message_expired(author, &id, now_ms())?
    {
        return Ok(Received::Nothing);
    }
    // Linked devices can pick the same revision. As in content::state::edits,
    // break ties on encoded text. The apps send plain bodies for edits.
    if edit.revision == row.edit_revision {
        let encoded = |body: &str| {
            Text {
                body: body.to_owned(),
                spans: Vec::new(),
            }
            .encode_to_vec()
        };
        if encoded(&row.text) >= encoded(&text.body) {
            return Ok(Received::Nothing);
        }
    }
    store.apply_edit(&row, &text.body, edit.revision)?;
    Ok(Received::Edited {
        author: *author,
        id,
        text: text.body.clone(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::indexing_slicing,
        reason = "test fixtures"
    )]
    use super::*;
    use songbird_content::{state::EDIT_WINDOW_MS, validate::MAX_CAPTION};

    const CHAT: [u8; 16] = [1; 16];
    const AUTHOR: [u8; 16] = [2; 16];
    const ID: [u8; 16] = [3; 16];

    fn photo() -> schema::Message {
        schema::Message {
            attachments: vec![schema::AttachmentPointer {
                content_type: "image/jpeg".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn row(post: schema::Message) -> MessageRow {
        let data = DataMessage {
            kind: Some(data_message::Kind::Message(post)),
            ..Default::default()
        };
        let content = Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: ID.to_vec(),
            sent_at_ms: 10,
            body: Some(Body::Data(data.clone())),
        };
        super::super::data_row(&content, &data, CHAT, AUTHOR, Status::Sent).unwrap()
    }

    #[test]
    fn caption_eligibility_limits_the_target_age_status_and_utf8_bytes() {
        let mut target = row(photo());
        assert!(allows_edit(&target, &CHAT, "", 10, true));
        assert!(allows_edit(
            &target,
            &CHAT,
            &"🐦".repeat(MAX_CAPTION / 4),
            900_009,
            true
        ));
        assert!(!allows_edit(
            &target,
            &CHAT,
            &"🐦".repeat(MAX_CAPTION / 4 + 1),
            10,
            true
        ));
        assert!(!allows_edit(&target, &CHAT, " ", 10, true));
        assert!(!allows_edit(&target, &CHAT, "no", 9, true));
        assert!(!allows_edit(&target, &CHAT, "no", 900_010, true));
        assert!(!allows_edit(&target, &AUTHOR, "no", 10, true));
        for status in [Status::Sending, Status::Failed, Status::Played] {
            target.status = status;
            assert!(!allows_edit(&target, &CHAT, "no", 10, true));
        }
        let mut special = photo();
        special.view_once = true;
        let mut album = photo();
        album.album = Some(schema::Album::default());
        let mut multi = photo();
        multi.attachments.push(multi.attachments[0].clone());
        let mut voice = photo();
        voice.attachments[0].flags = 1;
        let mut file = photo();
        file.attachments[0].content_type = "application/octet-stream".into();
        let mut sticker = photo();
        sticker.sticker = Some(schema::StickerRef::default());
        for post in [special, album, multi, voice, file, sticker] {
            for local in [true, false] {
                assert!(!allows_edit(&row(post.clone()), &CHAT, "no", 10, local));
            }
        }
        let plain = row(schema::Message {
            text: Some(Text {
                body: "original".into(),
                ..Default::default()
            }),
            ..Default::default()
        });
        assert!(!allows_edit(&plain, &CHAT, "", 10, true));
        assert!(allows_edit(&plain, &CHAT, "changed", 10, true));
    }

    #[test]
    fn an_expired_caption_cannot_be_edited_before_cleanup() {
        let mut store = Store::memory(&[9; 32]).unwrap();
        let original = row(photo());
        store.insert_message(&original, true).unwrap();
        store
            .db_ref()
            .execute("UPDATE messages SET expires_ms=1", [])
            .unwrap();
        let event = schema::Edit {
            target_message_id: ID.to_vec(),
            text: Some(Text {
                body: "later".into(),
                ..Default::default()
            }),
            revision: 1,
        };
        assert!(matches!(
            receive(&store, &CHAT, &AUTHOR, &event, 11).unwrap(),
            Received::Nothing
        ));
        assert_eq!(store.message(&AUTHOR, &ID).unwrap().unwrap(), original);
    }

    #[test]
    fn caption_revision_survives_upgrade_and_replay_without_rewriting_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store");
        let target = row(photo());
        {
            let mut store = Store::open(&path, &[7; 32]).unwrap();
            store.insert_message(&target, true).unwrap();
            store.put_file(&AUTHOR, &ID, 0, &[4; 64]).unwrap();
            // The previous released layout, with an existing uncaptioned photo.
            store
                .db_ref()
                .execute_batch("ALTER TABLE messages DROP COLUMN edit_revision")
                .unwrap();
        }
        let store = Store::open(&path, &[7; 32]).unwrap();
        assert_eq!(store.message(&AUTHOR, &ID).unwrap().unwrap(), target);
        let at = target.sent_ms + EDIT_WINDOW_MS;
        let mut event = schema::Edit {
            target_message_id: ID.to_vec(),
            text: Some(Text {
                body: "edited".into(),
                ..Default::default()
            }),
            revision: 2,
        };
        for (chat, author, when) in [
            (AUTHOR, AUTHOR, at),
            (CHAT, CHAT, at),
            (CHAT, AUTHOR, at + 1),
        ] {
            assert!(matches!(
                receive(&store, &chat, &author, &event, when).unwrap(),
                Received::Nothing
            ));
        }
        assert_eq!(store.message(&AUTHOR, &ID).unwrap().unwrap(), target);
        assert!(matches!(
            receive(&store, &CHAT, &AUTHOR, &event, at).unwrap(),
            Received::Edited { .. }
        ));
        drop(store);
        let store = Store::open(&path, &[7; 32]).unwrap();
        assert!(matches!(
            receive(&store, &CHAT, &AUTHOR, &event, at).unwrap(),
            Received::Nothing
        ));
        event.revision = 1;
        event.text = Some(Text::default());
        assert!(matches!(
            receive(&store, &CHAT, &AUTHOR, &event, at).unwrap(),
            Received::Nothing
        ));
        let current = store.message(&AUTHOR, &ID).unwrap().unwrap();
        assert_eq!(current.content, target.content);
        assert_eq!(current.edit_revision, 2);
        assert_eq!(current.text, "edited");
        assert_eq!(store.chats().unwrap()[0].preview, "edited");
        assert_eq!(store.search("edited", 3).unwrap(), [current]);
        assert_eq!(store.files_kept(&AUTHOR, &ID).unwrap(), 1);
        event.revision = 3;
        let tx = store.db_ref().unchecked_transaction().unwrap();
        assert!(matches!(
            receive(&store, &CHAT, &AUTHOR, &event, at).unwrap(),
            Received::Edited { .. }
        ));
        tx.commit().unwrap();
        assert_eq!(store.search("edited", 3).unwrap().len(), 0);
        store.mark_deleted(&AUTHOR, &ID).unwrap();
        event.revision = 4;
        assert!(matches!(
            receive(&store, &CHAT, &AUTHOR, &event, at).unwrap(),
            Received::Nothing
        ));
    }
}
