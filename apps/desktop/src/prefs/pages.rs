//! Which page a setting opens.

use gpui_kit::{AnyView, App, Window};

use super::{
    appearance, broadcasts, chats, contacts, notifications, privacy, starred, storage, whatsapp,
};
use crate::you::Setting;

pub fn page(setting: Setting, window: &mut Window, cx: &mut App) -> Option<AnyView> {
    match setting {
        Setting::Privacy => Some(privacy::page(cx)),
        Setting::Notifications => Some(notifications::page(cx)),
        Setting::Appearance => Some(appearance::page(cx)),
        Setting::ChatSettings => Some(chats::page(cx)),
        Setting::Storage => Some(storage::page(cx)),
        Setting::Contacts => Some(contacts::page(window, cx)),
        Setting::BroadcastLists => Some(broadcasts::page(cx)),
        Setting::Starred => Some(starred::page(cx)),
        Setting::WhatsApp => Some(whatsapp::page(cx)),
        _ => None,
    }
}
