//! The settings pages about how the app behaves: Privacy (with presence and nudges),
//! Notifications, Appearance, Chats, Storage and data, Contacts (with lists), Broadcast
//! lists, Starred messages and WhatsApp chats. The You destination shows them.

use gpui_kit::{AnyView, App, Window};

use crate::you::Setting;

/// The page for one of this area's settings; `None` for a setting that isn't this area's.
pub fn page(setting: Setting, window: &mut Window, cx: &mut App) -> Option<AnyView> {
    pages::page(setting, window, cx)
}

mod pages;
