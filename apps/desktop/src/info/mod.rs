//! Chat info: a person's or a group's page, members and admin tools, safety numbers,
//! disappearing messages, shared media, starred messages.

use gpui_kit::{App, Window};

/// Opens the info of `chat`: in the info pane where it fits, else over the conversation
/// (SH-4). The same call again closes it.
pub fn open(chat: [u8; 16], window: &mut Window, cx: &mut App) {
    page::open(chat, window, cx);
}

mod page;
