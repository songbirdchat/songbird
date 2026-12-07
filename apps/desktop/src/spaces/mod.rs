//! The Spaces destination: spaces (communities) and channels.

use gpui_kit::{AnyView, App, Window};

/// The Spaces destination's content in the list pane (header included).
pub fn list(window: &mut Window, cx: &mut App) -> AnyView {
    list::build(window, cx)
}

/// Opens the New space flow.
pub fn new_space(window: &mut Window, cx: &mut App) {
    compose::new_space(window, cx);
}

/// Opens the home of `space`.
pub fn open(space: [u8; 16], window: &mut Window, cx: &mut App) {
    home::open(space, window, cx);
}

/// Opens Find channels.
pub fn find_channels(window: &mut Window, cx: &mut App) {
    compose::find_channels(window, cx);
}

mod compose;
mod home;
mod list;
