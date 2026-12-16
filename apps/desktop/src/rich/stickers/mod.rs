//! Stickers as easy to keep, find, make and share as WhatsApp's (D-0333):
//!
//! - **the tray** (`tray.rs`): the picker's Stickers tab: search, Recent, Favorites and each
//!   added pack; a press sends, a right click offers favorites and the pack;
//! - **the pack sheet** (`sheet.rs`): a pack opened from a sticker, a link or a card, fetched
//!   with no account and kept only on **Add**;
//! - **the pack card** (`card.rs`): a message whose text is only a pack link;
//! - **My stickers** (`mine.rs`) and **a pack being made** (`draft.rs`): the added packs in
//!   order, and packs made from pictures, shared with a link;
//! - **the shelf** (`shelf.rs`): the core's [`songbird_session::StickerShelf`] followed on the
//!   main thread, with the artwork it draws;
//! - **animated and sound stickers** (D-0334): every sticker's file checked by the core before
//!   it is decoded and played (`motion.rs`), drawn by one element (`art.rs`); a sound plays on
//!   a click only (`hear.rs`); the maker imports animations, gives stills motion, and attaches
//!   sounds (`draft.rs`, `import.rs`).
//!
//! A pack's link holds its key: it is never logged, and only ever goes where the person sends it.

use gpui_kit::{App, ClipboardItem, SharedString, Window};
use songbird_session::{CoreError, StickerKey, StickerOrigin};

pub(super) mod art;
pub(super) mod card;
mod colour;
mod cut;
mod draft;
pub(super) mod emoji;
pub(super) mod hear;
mod import;
mod maker;
mod mine;
pub(super) mod motion;
mod scene;
pub(super) mod sheet;
pub(super) mod shelf;
mod text;
pub(super) mod tray;
#[cfg(target_os = "macos")]
mod vision;

pub use draft::add_message_menu;
pub use emoji::emoji_in;
pub use mine::privacy_note;
pub use scene::backdrop as scene_backdrop;

/// The web form of a pack link.
const WEB_LINK: &str = "https://songbird.chat/pack#";
/// The app's own form of a pack link.
const APP_LINK: &str = "songbird://pack#";

/// Whether `url` is a sticker pack's link (either form), which opens the pack sheet.
#[must_use]
pub fn is_pack_link(url: &str) -> bool {
    let url = url.trim();
    url.strip_prefix(WEB_LINK)
        .or_else(|| url.strip_prefix(APP_LINK))
        .is_some_and(|rest| rest.contains('.'))
}

/// Opens the pack sheet for a pack link.
pub fn open_link(link: &str, window: &mut Window, cx: &mut App) {
    sheet::open(sheet::Source::Link(link.trim().to_owned()), window, cx);
}

/// Opens "My stickers".
pub fn my_stickers(window: &mut Window, cx: &mut App) {
    mine::open(window, cx);
}

/// Where a sticker in a message comes from, by its pack.
#[must_use]
pub fn origin_of(pack: [u8; 16]) -> StickerOrigin {
    StickerKey::in_pack(pack, 0).origin().into()
}

/// The core's words as a sentence for the screen: a capital first and a full stop.
pub(super) fn said(e: &CoreError) -> SharedString {
    crate::chats::sentence(&e.to_string()).into()
}

/// Runs `work` on the core; when it fails, a toast says the core's own sentence.
pub(super) fn act<T, Fut>(
    cx: &mut App,
    work: impl FnOnce(std::sync::Arc<songbird_session::Core>) -> Fut + Send + 'static,
) where
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, CoreError>> + Send + 'static,
{
    crate::core::model::send(cx, work, |answer, cx| {
        if let Err(e) = answer {
            crate::design::toast::show(said(&e), cx);
        }
    });
}

/// Copies a pack's link and says so.
pub(super) fn copy_link(link: &str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(link.to_owned()));
    crate::design::toast::show("Link copied", cx);
}

/// What a sticker is called aloud: its description, else its emoji.
pub(super) fn spoken(emoji: &str, description: &str) -> String {
    if description.trim().is_empty() {
        format!("Sticker {emoji}")
    } else {
        format!("Sticker: {description}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_links_are_known_in_both_forms() {
        assert!(is_pack_link("https://songbird.chat/pack#00ff.abc"));
        assert!(is_pack_link("  songbird://pack#00ff.abc "));
        assert!(!is_pack_link("https://songbird.chat/pack#nodot"));
        assert!(!is_pack_link("https://songbird.chat/call#00ff.abc"));
        assert!(!is_pack_link("https://example.org/pack#00ff.abc"));
    }
}
