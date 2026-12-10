//! Call signalling, live-call notes (D-0319) and link cards (Prompt 7, M1, D-0086): the call
//! message and live-call note decoders and validators and the card opener never panic; a card
//! that decodes and validates seals and opens back to itself, and nothing opens under the wrong
//! key.
#![no_main]
use libfuzzer_sys::fuzz_target;
use prost::Message as _;
use songbird_content::call::{open_card, seal_card, validate, validate_card};
use songbird_content::schema::{
    CallLinkCard, CallLive, CallMessage, Content, SyncMessage, content::Body, sync_message,
};

const KEY: [u8; 32] = [7; 32];

fuzz_target!(|data: &[u8]| {
    if let Ok(m) = CallMessage::decode(data) {
        let _ = validate(&m);
    }
    // A live call's note (D-0319), as a sync message's body.
    if let Ok(l) = CallLive::decode(data) {
        let c = Content {
            version: 1,
            message_id: vec![1; 16],
            body: Some(Body::Sync(SyncMessage {
                kind: Some(sync_message::Kind::CallLive(l)),
            })),
            ..Content::default()
        };
        let _ = songbird_content::validate::content(&c);
    }
    let _ = open_card(&KEY, data);
    if let Ok(c) = CallLinkCard::decode(data)
        && validate_card(&c).is_ok()
        && let Ok(sealed) = seal_card(&KEY, &c)
    {
        assert_eq!(open_card(&KEY, &sealed).unwrap(), c);
        assert!(open_card(&[8; 32], &sealed).is_err());
    }
});
