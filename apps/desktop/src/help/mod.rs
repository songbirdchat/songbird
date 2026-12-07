//! Help and feedback: the articles, support tickets and the service's status.

use gpui_kit::{App, Window};

/// Opens Help and feedback.
pub fn open(window: &mut Window, cx: &mut App) {
    pages::open(window, cx);
}

mod pages;
