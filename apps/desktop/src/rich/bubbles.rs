//! The bodies of messages that aren't plain text.

use gpui_kit::{AnyElement, App, Window};
use songbird_session::MessageItem;

pub fn body(_chat: [u8; 16], _message: &MessageItem, _window: &mut Window, _cx: &mut App) -> Option<AnyElement> {
    None
}
