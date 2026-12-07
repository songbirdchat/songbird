//! Recording a voice message.

use gpui_kit::{AnyElement, App, Window};

pub fn bar(_chat: [u8; 16], _window: &mut Window, _cx: &mut App) -> Option<AnyElement> {
    None
}

pub fn start(_chat: [u8; 16], _window: &mut Window, _cx: &mut App) {}
