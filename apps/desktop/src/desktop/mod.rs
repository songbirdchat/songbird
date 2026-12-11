//! What only a desktop has: the keyboard shortcuts and their cheat sheet, the menus, the tray
//! icon, the ⌘K palette, notifications, a chat in a window of its own, the login item and
//! the Desktop settings page (DT-1 to DT-10), and the screen reader's announcements (SH-12).

use gpui_kit::{AnyElement, AnyWindowHandle, App, SharedString, Window};

/// Binds the shortcuts, builds the menus and the tray icon, and starts the notifications.
/// Call once, after the core is installed and before the window opens.
pub fn install(cx: &mut App) {
    shell::install(cx);
    // This computer's name, for "Moved to …" on this account's other devices; read off the
    // main thread, as the host's name can take a moment.
    let core = crate::core::model::core(cx);
    std::thread::spawn(move || {
        if let Some(name) = name::this_computer() {
            core.set_device_name(&name);
        }
    });
    watch_for_wake(crate::core::model::core(cx));
}

/// Reconnects as soon as the Mac wakes from sleep. The socket to the server looks open after
/// a sleep though the server dropped it long ago, so without this new messages would wait for
/// the next ping to fail (up to a minute and a half). A sleep shows as the wall clock jumping
/// well past a short tick: the tick's own clock stops while the Mac sleeps, the wall clock
/// doesn't.
fn watch_for_wake(core: std::sync::Arc<songbird_session::Core>) {
    use std::time::{Duration, SystemTime};
    const TICK: Duration = Duration::from_secs(10);
    const SLEPT: Duration = Duration::from_secs(30);
    let spawned = std::thread::Builder::new()
        .name("wake-watch".into())
        .spawn(move || {
            let mut last = SystemTime::now();
            loop {
                std::thread::sleep(TICK);
                let now = SystemTime::now();
                let gap = now.duration_since(last).unwrap_or_default();
                last = now;
                if gap > TICK + SLEPT {
                    log::info!("woke after {}s asleep; reconnecting", gap.as_secs());
                    // Before sign-in there is nothing to reconnect.
                    let _ = core.reconnect();
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("couldn't watch for wake from sleep: {e}");
    }
}

/// Opens the main window where it was left (1200 by 832 the first time). Call once, after
/// [`install`].
pub fn open_main_window(cx: &mut App) -> Option<AnyWindowHandle> {
    shell::open_main_window(cx)
}

/// Shows the main window and brings the app to the front, opening it again when it was
/// closed: the Dock icon, the menu bar icon and a pressed notification call this.
pub fn show_main_window(cx: &mut App) {
    shell::show_main_window(cx);
}

/// The main window opened: its close button, its focus and its place on screen are followed.
pub fn window_opened(window: &mut Window, cx: &mut App) {
    shell::window_opened(window, cx);
}

/// The ⌘K palette over the window's content; `None` while it is closed.
pub fn layer(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    palette::layer(window, cx)
}

/// Says `message` to a screen reader as it happens, without moving the keyboard (SH-12).
pub fn announce(message: impl Into<SharedString>, cx: &mut App) {
    announce::say(message, cx);
}

/// The window's unseen live region, which carries what [`announce`] says; every window's
/// root puts it over its content.
pub fn announcements(window: &Window, cx: &mut App) -> Option<AnyElement> {
    announce::region(window, cx)
}

/// Opens the Desktop settings page.
pub fn open_settings(window: &mut Window, cx: &mut App) {
    settings::open(window, cx);
}

/// Opens the keyboard shortcuts' cheat sheet, or closes it when it is on top.
pub fn shortcuts(window: &mut Window, cx: &mut App) {
    settings::shortcuts(window, cx);
}

/// Whether `window` is a chat's own window rather than the main one.
pub fn is_chat_window(window: &Window, cx: &mut App) -> bool {
    shell::is_chat_window(window, cx)
}

/// Covers a chat's own window with `view`, or uncovers it with `None`.
pub fn cover(window: &mut Window, view: Option<gpui_kit::AnyView>, cx: &mut App) {
    shell::cover(window, view, cx);
}

/// Closes every locked chat that is open: Songbird left the front.
pub fn close_locked_chats(cx: &mut App) {
    shell::close_locked_chats(cx);
}

/// Opens `chat` in a window of its own (DT-6).
pub fn pop_out(chat: [u8; 16], cx: &mut App) {
    shell::pop_out(chat, cx);
}

/// The development driver's `desk` commands: the menus, the tray, notifications and the
/// windows, which the main window's accessibility tree doesn't reach.
#[cfg(feature = "dev-tls")]
pub fn drive(command: &str, rest: &str, cx: &mut App) -> String {
    dev::run(command, rest, cx)
}

/// The window the development driver draws, shoots and types into: a chat's own window
/// after `desk window chat`, else the main window.
#[cfg(feature = "dev-tls")]
pub fn driven_window(cx: &App) -> Option<AnyWindowHandle> {
    dev::driven_window(cx)
}

mod announce;
#[cfg(feature = "dev-tls")]
mod dev;
mod keys;
mod login;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
mod mac_notify;
mod name;
mod notify;
mod palette;
mod settings;
mod shell;
mod tray;
