//! The You destination: the profile and every settings page.

use gpui_kit::{AnyView, App, Window};

/// A settings page, by name: what the palette, the menus and the shortcuts open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Setting {
    Profile,
    Account,
    Privacy,
    Notifications,
    Appearance,
    ChatSettings,
    Storage,
    LinkedDevices,
    Contacts,
    BroadcastLists,
    Starred,
    WhatsApp,
    Server,
    Parental,
    WhatSongbirdSees,
    About,
}

impl Setting {
    /// Every page, in the You list's order.
    pub const ALL: [Setting; 16] = [
        Setting::Profile,
        Setting::Account,
        Setting::Privacy,
        Setting::Notifications,
        Setting::Appearance,
        Setting::ChatSettings,
        Setting::Storage,
        Setting::LinkedDevices,
        Setting::Contacts,
        Setting::BroadcastLists,
        Setting::Starred,
        Setting::WhatsApp,
        Setting::Server,
        Setting::Parental,
        Setting::WhatSongbirdSees,
        Setting::About,
    ];
}

/// The You destination's content in the list pane (header included).
pub fn list(window: &mut Window, cx: &mut App) -> AnyView {
    list::build(window, cx)
}

/// Opens a settings page beside the list, its row chosen.
pub fn open(setting: Setting, window: &mut Window, cx: &mut App) {
    list::open(setting, window, cx);
}

/// A page's title and the words the palette finds it by.
#[must_use]
pub fn describe(setting: Setting) -> (&'static str, &'static str) {
    list::describe(setting)
}

mod about;
mod account;
mod centre;
mod devices;
mod list;
mod parental;
mod parts;
mod profile;
mod server;
pub(crate) mod stories;
