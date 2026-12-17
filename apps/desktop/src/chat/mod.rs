//! A conversation: its header, the messages and their bubbles, the composer.

use gpui_kit::{AnyView, App, Window};

/// The conversation with `chat`, for the conversation pane or a window of its own.
pub fn conversation(chat: [u8; 16], window: &mut Window, cx: &mut App) -> AnyView {
    view::build(chat, false, window, cx)
}

/// The conversation with `chat` as the whole of a window of its own (a popped-out chat): it
/// has no Back, and Escape only closes what is open in it (a bar, the search, a menu), never
/// the main window's chat.
pub fn standalone_conversation(chat: [u8; 16], window: &mut Window, cx: &mut App) -> AnyView {
    view::build(chat, true, window, cx)
}

/// Gives the media viewer its Reply and the emoji picker its Emoji tab: both act on the
/// conversation they belong to.
pub fn install(cx: &mut App) {
    crate::rich::on_reply(
        |m, window, cx| view::reply_to(m.chat, m.author, m.id, window, cx),
        cx,
    );
    crate::rich::on_insert(view::insert_text, cx);
    crate::rich::on_insert_emoticon(view::insert_emoticon, cx);
}

/// `text` as it reads, without its emphasis markers (a chat list's preview).
#[must_use]
pub fn plain(text: &str) -> String {
    words::plain(text)
}

/// `chat` became the open chat: the core's conversation follows it.
pub fn opened(chat: [u8; 16], cx: &mut App) {
    view::opened(chat, cx);
}

/// Opens `chat` at the message `id` by `author` and marks it for a moment (a search hit, a
/// starred or pinned message, a reply's quote).
pub fn reveal(chat: [u8; 16], author: [u8; 16], id: [u8; 16], window: &mut Window, cx: &mut App) {
    view::reveal(chat, author, id, window, cx);
}

/// Opens `chat` with a reply to the message `id` by `author` already set (the media viewer's
/// Reply).
pub fn reply_to(chat: [u8; 16], author: [u8; 16], id: [u8; 16], window: &mut Window, cx: &mut App) {
    view::reply_to(chat, author, id, window, cx);
}

/// Opens `chat` with its search already started (contact or group info's Search).
pub fn search_in(chat: [u8; 16], window: &mut Window, cx: &mut App) {
    view::search_in(chat, window, cx);
}

/// Puts `text` into the composer of `chat` where the caret is (the emoji picker).
pub fn insert_text(chat: [u8; 16], text: &str, window: &mut Window, cx: &mut App) {
    view::insert_text(chat, text, window, cx);
}

mod bubble;
mod composer;
mod header;
mod ink;
mod links;
pub mod live;
mod menu;
mod parts;
mod react;
mod reactions;
mod rows;
pub mod scene;
mod sheets;
mod smileys;
mod suggest;
mod view;
mod words;
