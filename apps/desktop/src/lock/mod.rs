//! The app lock, the privacy cover and screen-capture protection (SET-12 to SET-15).

use gpui_kit::{AnyElement, App, Subscription, Window};

/// Starts following the lock: call once, after the core is installed.
pub fn install(cx: &mut App) {
    state::install(cx);
}

/// The window came to the front or went away: the lock's clock and the privacy cover follow.
pub fn window_active(active: bool, window: &mut Window, cx: &mut App) {
    state::window_active(active, window, cx);
}

/// A window of the app's own was just opened: with "Block screenshots" on, it is kept out of
/// capture now, not at the next check (PHX-M6).
pub fn window_opened(cx: &mut App) {
    state::window_opened(cx);
}

/// Calls `then` whenever the app is locked or unlocked. Call after [`install`].
pub fn observe(cx: &mut App, then: impl Fn(&mut App) + 'static) -> Subscription {
    state::observe(cx, then)
}

/// Whether the app is locked now (its content is hidden from screen readers too).
pub fn is_locked(cx: &mut App) -> bool {
    state::is_locked(cx)
}

/// The lock screen or the privacy cover over the window's content; `None` when neither shows.
pub fn layer(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    state::layer(window, cx)
}

/// Asks the person to prove it is them (Touch ID, Windows Hello, or the app's passcode)
/// before something private: opening a locked chat, showing the recovery key. `then` hears
/// whether they did. With no app lock set and nothing the device can check, it says yes.
pub fn confirm(
    reason: &str,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    state::confirm(reason, window, cx, then);
}

/// Opens the App lock settings page (You, Privacy).
pub fn open_settings(window: &mut Window, cx: &mut App) {
    state::open_settings(window, cx);
}

mod confirm;
mod entry;
mod parts;
mod screen;
mod settings;
mod state;
