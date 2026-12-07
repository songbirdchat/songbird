//! The You destination's list.

use gpui_kit::{AnyView, App, Context, Window, div, prelude::*};

use super::Setting;
use crate::design::look;
use crate::shell::nav;
use crate::shell::page::list_header;

struct List;

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        div().size_full().flex().flex_col().child(list_header("You", Vec::new(), l))
    }
}

pub fn build(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| List).into()
}

pub fn open(setting: Setting, window: &mut Window, cx: &mut App) {
    if let Some(view) = crate::prefs::page(setting, window, cx) {
        nav::set_tab(nav::Tab::You, cx);
        nav::show(describe(setting).0, view, cx);
    }
}

pub fn describe(setting: Setting) -> (&'static str, &'static str) {
    match setting {
        Setting::Profile => ("Profile", "name photo about status username"),
        Setting::Account => ("Account", "username recovery key pin passkey delete"),
        Setting::Privacy => ("Privacy", "last seen read receipts blocked lock screenshots"),
        Setting::Notifications => ("Notifications", "sounds quiet hours mentions preview"),
        Setting::Appearance => ("Appearance", "theme dark light wallpaper icon text size"),
        Setting::ChatSettings => ("Chats", "enter sends media download backup archive"),
        Setting::Storage => ("Storage and data", "space usage network files"),
        Setting::LinkedDevices => ("Linked devices", "phone computer link remove"),
        Setting::Contacts => ("Contacts", "people buddy list groups"),
        Setting::BroadcastLists => ("Broadcast lists", "send to many"),
        Setting::Starred => ("Starred messages", "saved favourites"),
        Setting::WhatsApp => ("WhatsApp chats", "bridge import"),
        Setting::Server => ("Server connection", "proxy self-hosted"),
        Setting::Parental => ("Parental controls", "supervision child family"),
        Setting::WhatSongbirdSees => ("What Songbird can see", "privacy data metadata"),
        Setting::About => ("About", "version licences"),
    }
}
