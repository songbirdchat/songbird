//! The lock's state.

use gpui_kit::{AnyElement, App, Window};

pub fn install(_cx: &mut App) {}

pub fn window_active(_active: bool, _window: &mut Window, _cx: &mut App) {}

pub fn is_locked(_cx: &mut App) -> bool {
    false
}

pub fn confirm(
    _reason: &str,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    then(true, window, cx);
}

pub fn open_settings(_window: &mut Window, _cx: &mut App) {}

pub fn layer(_window: &mut Window, _cx: &mut App) -> Option<AnyElement> {
    None
}
