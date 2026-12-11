//! Help: search, articles, Contact us (a sealed support ticket) and the support logs.

use gpui_kit::{App, Window};

/// Opens Help.
pub fn open(window: &mut Window, cx: &mut App) {
    home::open(window, cx);
}

/// Opens Contact us: a request to support, sealed to the support team's key.
pub fn contact(window: &mut Window, cx: &mut App) {
    contact::open(window, cx);
}

/// Opens the help article `id` (`can-see`, `backups`, `safety-numbers`, `from-whatsapp`,
/// `linking`, `disappearing`, `invites`, `plans`, `notifications`, `delete-account`).
pub fn article(id: &str, window: &mut Window, cx: &mut App) {
    article::open(id, window, cx);
}

mod article;
mod contact;
mod home;
mod ticket;
