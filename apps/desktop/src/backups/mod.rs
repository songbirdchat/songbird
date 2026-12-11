//! Desktop backup scheduling, recovery keys, and restore.

use gpui_kit::{App, Window};

pub use parts::copy_key;

/// Opens Chat backup.
pub fn open(window: &mut Window, cx: &mut App) {
    page::open(window, cx);
}

mod key;
mod page;
mod parts;
mod places;
mod restore;
mod wizard;
