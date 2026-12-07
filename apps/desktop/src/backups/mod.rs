//! Chat backup: where it goes, how often, restore and transfer.

use gpui_kit::{App, Window};

/// Opens Chat backup.
pub fn open(window: &mut Window, cx: &mut App) {
    pages::open(window, cx);
}

mod pages;
