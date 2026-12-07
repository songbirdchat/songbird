//! Chat backup: where it goes, how often, the recovery key, and restoring (BK-1..6, BK-8 in
//! the core; BK-7 is phone to phone).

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
