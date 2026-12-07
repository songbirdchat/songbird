//! The bodies of messages that aren't plain text.

use gpui_kit::{AnyElement, App, Window, div, prelude::*, px};
use songbird_session::MessageItem;

pub fn body(_chat: [u8; 16], _message: &MessageItem, _window: &mut Window, _cx: &mut App) -> Option<AnyElement> {
    None
}

pub fn tile(_chat: [u8; 16], _message: &MessageItem, side: f32, _window: &mut Window, _cx: &mut App) -> AnyElement {
    div().size(px(side)).into_any_element()
}

pub fn open_media(_chat: [u8; 16], _message: &MessageItem, _window: &mut Window, _cx: &mut App) {}
