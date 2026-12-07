//! Shortcuts, menus, the tray icon, notifications and windows.

use gpui_kit::{App, Window};

pub fn install(_cx: &mut App) {}

pub fn window_opened(_window: &mut Window, _cx: &mut App) {}

pub fn pop_out(_chat: [u8; 16], _cx: &mut App) {}
