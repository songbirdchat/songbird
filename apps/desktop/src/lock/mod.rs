//! The app lock, the privacy cover and screen-capture protection (SET-12 to SET-15).

use gpui_kit::{AnyElement, App, Window};

/// Starts following the lock: call once, after the core is installed.
pub fn install(cx: &mut App) {
    state::install(cx);
}

/// The window came to the front or went away: the lock's clock and the privacy cover follow.
pub fn window_active(active: bool, window: &mut Window, cx: &mut App) {
    state::window_active(active, window, cx);
}

/// Whether the app is locked now (its content is hidden from screen readers too).
pub fn is_locked(cx: &mut App) -> bool {
    state::is_locked(cx)
}

/// The lock screen or the privacy cover over the window's content; `None` when neither shows.
pub fn layer(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    state::layer(window, cx)
}

mod state;
