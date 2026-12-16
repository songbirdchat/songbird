//! The info pane (SH-4): a person's page or a group's, in the third column where the window
//! has room for it and over the conversation where it doesn't. Asking for the page that is
//! showing closes it, so the conversation's title works as a switch.

use gpui_kit::{App, SharedString, Window};
use songbird_session::ChatKind;

use crate::core::model::model;
use crate::shell::nav;

/// The info page's key for `chat`.
fn key_of(chat: &[u8; 16]) -> SharedString {
    format!("chat-info:{}", nav::hex(chat)).into()
}

pub fn open(chat: [u8; 16], window: &mut Window, cx: &mut App) {
    let key = key_of(&chat);
    let showing = nav::state(cx)
        .read(cx)
        .info
        .as_ref()
        .is_some_and(|page| page.key == key);
    if showing {
        nav::close_info(cx);
        return;
    }
    let group = model(cx)
        .read(cx)
        .chat(chat)
        .is_some_and(|c| c.kind != ChatKind::Direct);
    let view = if group {
        super::group::build(chat, key.clone(), window, cx)
    } else {
        super::person::build(chat, key.clone(), cx)
    };
    nav::show_info(key, view, cx);
}
