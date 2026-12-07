//! Calls: the Calls destination, the call screen with its video, the incoming-call card and
//! the mini player.

use gpui_kit::{AnyElement, AnyView, App, Window};

/// Starts following calls: call once, after the core is installed.
pub fn install(cx: &mut App) {
    screen::install(cx);
}

/// The Calls destination's content in the list pane (header included).
pub fn list(window: &mut Window, cx: &mut App) -> AnyView {
    list::build(window, cx)
}

/// The call over the window's content: the incoming card, the call screen or the mini
/// player; `None` when there is no call.
pub fn layer(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    screen::layer(window, cx)
}

/// Calls `peer` (a person or a group), with video or without.
pub fn start(peer: [u8; 16], video: bool, window: &mut Window, cx: &mut App) {
    screen::start(peer, video, window, cx);
}

/// Opens a call link (`https://songbird.chat/call#…`): joins its call after asking.
pub fn open_link(url: &str, window: &mut Window, cx: &mut App) {
    screen::open_link(url, window, cx);
}

mod list;
mod screen;
