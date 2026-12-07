//! Plans: the subscription, Family seats, invites, standing, and the one-time notes.

use gpui_kit::{App, Window};

/// Opens Subscription.
pub fn open(window: &mut Window, cx: &mut App) {
    pages::open(window, cx);
}

/// Opens Invite a friend.
pub fn invite(window: &mut Window, cx: &mut App) {
    pages::invite(window, cx);
}

mod pages;
