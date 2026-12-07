//! What a message carries besides text: photos, videos, files, voice messages, stickers and
//! GIFs, places, polls, events, contacts and link cards; the attach menu, the recorder, the
//! pickers and the media viewer.

use std::path::PathBuf;

use gpui_kit::{AnyElement, App, Window};
use songbird_session::MessageItem;

/// The body of a message that isn't plain text, as its bubble shows it; `None` for a text
/// message (the conversation draws those itself).
pub fn body(chat: [u8; 16], message: &MessageItem, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    bubbles::body(chat, message, window, cx)
}

/// Opens the attach menu for `chat` at the composer's attach button.
pub fn attach_menu(chat: [u8; 16], at: gpui_kit::Point<gpui_kit::Pixels>, window: &mut Window, cx: &mut App) {
    attach::menu(chat, at, window, cx);
}

/// Sends files dropped on or pasted into `chat` (DT-7): only images go as photos.
pub fn send_files(chat: [u8; 16], paths: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    attach::send_files(chat, paths, window, cx);
}

/// Opens the sticker, GIF and emoji picker for `chat` at the composer's button.
pub fn picker(chat: [u8; 16], at: gpui_kit::Point<gpui_kit::Pixels>, window: &mut Window, cx: &mut App) {
    picker::open(chat, at, window, cx);
}

/// The voice recorder's bar, which takes the composer's place while it records; `None` when
/// nothing is being recorded for `chat`.
pub fn recorder(chat: [u8; 16], window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    voice::bar(chat, window, cx)
}

/// Starts recording a voice message for `chat`.
pub fn record(chat: [u8; 16], window: &mut Window, cx: &mut App) {
    voice::start(chat, window, cx);
}

/// A message's picture, video or file as a square tile `side` points wide, for grids of
/// shared media; pressing it opens it.
pub fn tile(chat: [u8; 16], message: &MessageItem, side: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    bubbles::tile(chat, message, side, window, cx)
}

/// Opens a message's picture or video in the media viewer, or its file with the system.
pub fn open_media(chat: [u8; 16], message: &MessageItem, window: &mut Window, cx: &mut App) {
    bubbles::open_media(chat, message, window, cx);
}

mod attach;
mod bubbles;
mod picker;
mod voice;
