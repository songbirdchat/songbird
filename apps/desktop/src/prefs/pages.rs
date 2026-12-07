//! Which page a setting opens.

use gpui_kit::{AnyView, App, Window};

use super::{appearance, chats, notifications, privacy};
use crate::you::Setting;

pub fn page(setting: Setting, _window: &mut Window, cx: &mut App) -> Option<AnyView> {
    match setting {
        Setting::Privacy => Some(privacy::page(cx)),
        Setting::Notifications => Some(notifications::page(cx)),
        Setting::Appearance => Some(appearance::page(cx)),
        Setting::ChatSettings => Some(chats::page(cx)),
        _ => None,
    }
}
