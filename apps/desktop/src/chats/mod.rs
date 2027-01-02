//! The Chats destination: the list with its search, lists capsule, pinned grid, "Needs a
//! reply", requests and archive; New chat, New group, contacts and chat lists.

use gpui_kit::{AnyView, App, Window};

/// The Chats destination's content in the list pane (header included).
pub fn list(window: &mut Window, cx: &mut App) -> AnyView {
    list::build(window, cx)
}

/// Opens the New chat page.
pub fn new_chat(window: &mut Window, cx: &mut App) {
    compose::new_chat(window, cx);
}

/// Opens the New group flow.
pub fn new_group(window: &mut Window, cx: &mut App) {
    compose::new_group(window, cx);
}

/// Opens the New group flow for a group that joins `space` once it is made.
pub fn new_group_in(space: [u8; 16], window: &mut Window, cx: &mut App) {
    compose::new_group_in(space, window, cx);
}

/// Opens New channel.
pub fn new_channel(window: &mut Window, cx: &mut App) {
    compose::new_channel(window, cx);
}

/// Shows Chats with the person's list `name` chosen, closing the pages over it (a row of
/// Chat lists opens its list, as NSH's does).
pub fn show_list(name: String, cx: &mut App) {
    list::show(model::Filter::List(name), cx);
    crate::shell::nav::set_tab(crate::shell::nav::Tab::Chats, cx);
}

/// Marks every inbox chat read (the menu's and the palette's "Mark all as read").
pub fn mark_all_read(cx: &mut App) {
    list::mark_all_read(cx);
}

/// The inbox in the order the list shows it, for Next chat and Previous chat.
pub fn inbox(cx: &mut App) -> Vec<[u8; 16]> {
    list::inbox(cx)
}

pub use compose::{Candidate, candidates};
pub use model::counted;
pub use row::{confirm_delete, key, sentence, shown_title};

mod compose;
mod list;
mod model;
pub use model::{first_name, typing_words};
mod pages;
mod report;
pub use report::report;
mod row;
