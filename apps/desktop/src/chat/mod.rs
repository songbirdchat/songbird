//! A conversation: its header, the messages and their bubbles, the composer.

use gpui_kit::{AnyView, App, Window};

/// The conversation with `chat`, for the conversation pane or a window of its own.
pub fn conversation(chat: [u8; 16], window: &mut Window, cx: &mut App) -> AnyView {
    view::build(chat, window, cx)
}

/// `chat` became the open chat: the core's conversation follows it.
pub fn opened(chat: [u8; 16], cx: &mut App) {
    view::opened(chat, cx);
}

mod view;
