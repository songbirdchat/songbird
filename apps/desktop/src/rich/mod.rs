//! What a message carries besides text: photos, videos, files, voice messages, stickers and
//! GIFs, places, polls, events, contacts and link cards; the attach menu, the recorder, the
//! pickers and the media viewer.

use std::path::PathBuf;

use gpui_kit::{AnyElement, App, Window};
use songbird_session::MessageItem;

/// The body of a message that isn't plain text, as its bubble shows it; `None` for a text
/// message (the conversation draws those itself). `around` is the conversation's messages, where
/// an album's other items are found (the window's own: a pop-out's, or an older page).
pub fn body(
    chat: [u8; 16],
    message: &MessageItem,
    around: &[MessageItem],
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    bubbles::body(chat, message, around, window, cx)
}

/// The messages `message` stands for: an album's every item (in album order) when it is an
/// album's first, else itself. Menus and selections act on all of them, as the phones do.
pub fn members(message: &MessageItem, around: &[MessageItem]) -> Vec<MessageItem> {
    bubbles::members(message, around)
}

/// Opens the attach menu for `chat` at the composer's attach button.
pub fn attach_menu(
    chat: [u8; 16],
    at: gpui_kit::Point<gpui_kit::Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    attach::menu(chat, at, window, cx);
}

/// Sends files dropped on or pasted into `chat` (DT-7): only images go as photos.
pub fn send_files(chat: [u8; 16], paths: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    attach::send_files(chat, paths, window, cx);
}

/// Writes images pasted into the composer to files the send sheet reads.
pub fn write_pasted(images: &[(&'static str, &[u8])]) -> Vec<std::path::PathBuf> {
    files::write_pasted(images)
}

/// Opens the sticker, GIF and emoji picker for `chat` at the composer's Emoji button, on
/// its Emoji tab.
pub fn picker(
    chat: [u8; 16],
    at: gpui_kit::Point<gpui_kit::Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    picker::open(chat, picker::Tab::Emoji, at, window, cx);
}

/// The voice recorder's bar, which takes the composer's place while it records; `None` when
/// nothing is being recorded for `chat`.
pub fn recorder(chat: [u8; 16], window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    voice::bar(chat, window, cx)
}

/// Starts recording a voice message for `chat`.
pub fn record(chat: [u8; 16], window: &mut Window, cx: &mut App) {
    voice::start_recording(chat, window, cx);
}

/// A message's picture, video or file as a square tile `side` points wide, for grids of
/// shared media. It is drawn only: whoever holds it makes it pressable (with [`open_media`]).
pub fn tile(
    chat: [u8; 16],
    message: &MessageItem,
    side: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    bubbles::tile(chat, message, side, window, cx)
}

/// Opens a message's picture or video in the media viewer, or its file with the system.
pub fn open_media(chat: [u8; 16], message: &MessageItem, window: &mut Window, cx: &mut App) {
    bubbles::open_media(chat, message, window, cx);
}

/// Whether `message` is drawn inside another message's bubble (an album of four or more is one
/// grid at its first item), so the conversation leaves its row out. (Added for the albums.)
pub fn hidden(message: &MessageItem) -> bool {
    bubbles::hidden(message)
}

/// What Reply in the media viewer does: the conversation puts `message` in its reply bar.
/// The viewer offers Reply only once the conversation has given this. (Added for MSG-92.)
pub fn on_reply(reply: impl Fn(&MessageItem, &mut Window, &mut App) + 'static, cx: &mut App) {
    store::store(cx).update(cx, |s, _| s.reply = Some(std::rc::Rc::new(reply)));
}

/// What picking an emoji in the picker does: the conversation with the picker's chat puts
/// `emoji` in its composer. The picker offers its Emoji tab only once the conversation has given
/// this. (Added for GAP-26.)
pub fn on_insert(insert: impl Fn([u8; 16], &str, &mut Window, &mut App) + 'static, cx: &mut App) {
    store::store(cx).update(cx, |s, _| s.insert = Some(std::rc::Rc::new(insert)));
}

/// How often a live location on screen is drawn again (D-0318).
pub use live::REFRESH as LIVE_REFRESH;

mod attach;
mod bubbles;
mod cards;
mod compose;
mod files;
mod here;
mod live;
mod locate;
mod map;
mod packs;
mod picker;
mod request;
mod sound;
mod store;
mod text;
mod viewer;
mod voice;
