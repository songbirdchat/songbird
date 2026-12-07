//! What only a desktop has: the keyboard shortcuts and their cheat sheet, the menus, the tray
//! icon, the ⌘K palette, notifications, a chat in a window of its own, the login item and
//! the Desktop settings page (DT-1 to DT-10).

use gpui_kit::{AnyElement, App, Window};

/// Binds the shortcuts, builds the menus and the tray icon, and starts the notifications.
/// Call once, after the core is installed and before the window opens.
pub fn install(cx: &mut App) {
    shell::install(cx);
}

/// The main window opened: its close button, its focus and its place on screen are followed.
pub fn window_opened(window: &mut Window, cx: &mut App) {
    shell::window_opened(window, cx);
}

/// The ⌘K palette over the window's content; `None` while it is closed.
pub fn layer(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    palette::layer(window, cx)
}

/// Opens the Desktop settings page.
pub fn open_settings(window: &mut Window, cx: &mut App) {
    settings::open(window, cx);
}

/// Opens the keyboard shortcuts' cheat sheet, or closes it when it is on top.
pub fn shortcuts(window: &mut Window, cx: &mut App) {
    settings::shortcuts(window, cx);
}

/// Opens `chat` in a window of its own (DT-6).
pub fn pop_out(chat: [u8; 16], cx: &mut App) {
    shell::pop_out(chat, cx);
}

mod palette;
mod settings;
mod shell;
