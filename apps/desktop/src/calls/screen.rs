//! The call over the window's content.

use gpui_kit::{AnyElement, App, Window};

pub fn install(_cx: &mut App) {}

pub fn layer(_window: &mut Window, _cx: &mut App) -> Option<AnyElement> {
    None
}

pub fn open_link(_url: &str, _window: &mut Window, _cx: &mut App) {}

pub fn start(_peer: [u8; 16], _video: bool, _window: &mut Window, _cx: &mut App) {}
