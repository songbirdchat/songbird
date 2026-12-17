//! A sound sticker's sound, played as the owner decided (D-0345): only when someone clicks it,
//! once, one at a time (a new one stops the one before), and never during a call. Nothing
//! plays by itself.
//!
//! Every sound comes through the core, which checks it (one AAC track, at most ten seconds),
//! and Symphonia decodes it in Rust: a sound from someone else never reaches a platform
//! decoder.

use songbird_session::{CoreError, StickerKey};

use crate::core::model::{model, send};
use crate::design::toast;
use crate::rich::sound::{Player, decode};
use crate::rich::store::store;

/// Whose sound to play.
#[derive(Debug, Clone)]
pub enum Heard {
    /// A sticker in a chat (its message's second file).
    Message { author: [u8; 16], id: [u8; 16] },
    /// An older app's sound sticker in a chat: the message's first file is the sound.
    OlderMessage { author: [u8; 16], id: [u8; 16] },
    /// A favorite or recent sticker.
    Saved(StickerKey),
    /// A pack's sticker, added or on its sheet: `sound` is the pack's object holding it.
    Pack { pack: [u8; 16], sound: u32 },
    /// A sticker of a pack being made.
    Draft { draft: [u8; 16], sticker: [u8; 16] },
}

const FAILED: &str = "Couldn't play the sound.";

/// Plays `heard` once, in place of any sticker sound playing; during a call it says why not.
pub fn play(heard: Heard, cx: &mut gpui_kit::App) {
    if model(cx).read(cx).call.is_some() {
        toast::show("Sticker sounds don't play during a call.", cx);
        return;
    }
    send(
        cx,
        move |core| async move {
            let bytes: Result<Vec<u8>, CoreError> = match heard {
                Heard::Message { author, id } => core.message_sticker_sound(author, id).await,
                Heard::OlderMessage { author, id } => core.file(author, id, 0).await,
                Heard::Saved(key) => core.saved_sticker_sound(key).await,
                Heard::Pack { pack, sound } => match core.preview_item(pack, sound).await {
                    Ok(b) => core.check_sticker_sound(b).await.map(|s| s.m4a),
                    Err(e) => Err(e),
                },
                Heard::Draft { draft, sticker } => core.draft_sticker_sound(draft, sticker).await,
            };
            let bytes = bytes.ok()?;
            tokio::task::spawn_blocking(move || decode(bytes))
                .await
                .ok()
                .flatten()
        },
        |clip, cx| {
            // A call may have started while the sound came.
            if model(cx).read(cx).call.is_some() {
                return;
            }
            match clip.and_then(|clip| Player::start(clip, 0.)) {
                Some(player) => store(cx).update(cx, |s, _| s.sticker_sound = Some(player)),
                None => toast::show(FAILED, cx),
            }
        },
    );
}

/// Stops the sticker sound playing, if one is.
pub fn stop(cx: &mut gpui_kit::App) {
    store(cx).update(cx, |s, _| s.sticker_sound = None);
}

/// Songbird's own sounds a sticker can take (its birdsong tones, as AAC); the core checks and
/// keeps them as it does a file.
pub const BUILT_IN_SOUNDS: [(&str, &[u8]); 10] = [
    (
        "Chirp",
        include_bytes!("../../../assets/sticker-sounds/chirp.m4a"),
    ),
    (
        "Tweet",
        include_bytes!("../../../assets/sticker-sounds/tweet.m4a"),
    ),
    (
        "Flutter",
        include_bytes!("../../../assets/sticker-sounds/flutter.m4a"),
    ),
    (
        "Pip",
        include_bytes!("../../../assets/sticker-sounds/pip.m4a"),
    ),
    (
        "Robin",
        include_bytes!("../../../assets/sticker-sounds/robin.m4a"),
    ),
    (
        "Wren",
        include_bytes!("../../../assets/sticker-sounds/wren.m4a"),
    ),
    (
        "Skylark",
        include_bytes!("../../../assets/sticker-sounds/skylark.m4a"),
    ),
    (
        "Nightingale",
        include_bytes!("../../../assets/sticker-sounds/nightingale.m4a"),
    ),
    (
        "Dawn chorus",
        include_bytes!("../../../assets/sticker-sounds/dawn_chorus.m4a"),
    ),
    (
        "Songbird",
        include_bytes!("../../../assets/sticker-sounds/songbird.m4a"),
    ),
];
