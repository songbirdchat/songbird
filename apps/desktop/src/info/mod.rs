//! The info pane (SH-4): contact info and group info, and every page that opens from them.

use gpui_kit::{App, SharedString, Window};

/// Opens the info page of `chat` (a person or a group); asked again for the page that is
/// showing, closes it.
pub fn open(chat: [u8; 16], window: &mut Window, cx: &mut App) {
    page::open(chat, window, cx);
}

/// Opens the safety number with `account`, shown as `name` (DEV-4): for a member's sheet, a
/// security notice, or a device's page.
pub fn safety_number(
    account: [u8; 16],
    name: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    safety::open(account, name.into(), window, cx);
}

mod admin;
mod group;
mod page;
mod parts;
mod person;
mod safety;
pub(crate) mod scene;
mod shelf;
mod theme;
