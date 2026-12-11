//! AppKit, for what GPUI has no call for: a window taken off the screen without closing it,
//! the standard About panel, and the Dock icon's badge.

use gpui_kit::Window;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSView, NSWindow};
use objc2_foundation::NSString;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// The AppKit window behind `window`.
#[allow(
    unsafe_code,
    reason = "the raw window handle is a pointer to the window's NSView; reading it is an unsafe cast"
)]
fn ns_window(window: &Window) -> Option<Retained<NSWindow>> {
    MainThreadMarker::new()?;
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // SAFETY: GPUI hands out the content view of a window that is alive while `window` is
    // borrowed, and this runs on the main thread (checked above).
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let view: &NSView = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    view.window()
}

/// Takes `window` off the screen; it stays open, and `Window::activate_window` shows it
/// again. Answers whether it did.
pub fn order_out(window: &Window) -> bool {
    match ns_window(window) {
        Some(ns_window) => {
            ns_window.orderOut(None);
            true
        }
        None => false,
    }
}

/// Shows the system's About panel: the app's icon, name, version and copyright, from the
/// bundle.
pub fn about_panel() {
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        app.activate();
        app.orderFrontStandardAboutPanel(None);
    }
}

/// Shows `count` on the Dock icon; nothing at 0.
pub fn set_badge(count: u32) {
    if let Some(mtm) = MainThreadMarker::new() {
        let label = match count {
            0 => None,
            1..=999 => Some(NSString::from_str(&count.to_string())),
            _ => Some(NSString::from_str("999+")),
        };
        NSApplication::sharedApplication(mtm)
            .dockTile()
            .setBadgeLabel(label.as_deref());
    }
}
