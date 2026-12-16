//! Plans: the subscription, Family seats, invites, standing, and the one-time notes.

use gpui_kit::{AnyElement, App, Window};

/// Opens Subscription.
pub fn open(window: &mut Window, cx: &mut App) {
    subscription::open(window, cx);
}

/// Opens Invite a friend.
pub fn invite(window: &mut Window, cx: &mut App) {
    invites::open_friend(window, cx);
}

/// Opens Invites: this account's codes, and whether each was used.
pub fn invites(window: &mut Window, cx: &mut App) {
    invites::open(window, cx);
}

/// Opens Family: the seats this account manages, or joining someone's family.
pub fn family(window: &mut Window, cx: &mut App) {
    family::open(window, cx);
}

/// Offers Plus over the page that needs it: `feature` is what the person reached for, in
/// the plural ("Chat themes"). Does nothing for an account that has Plus.
pub fn paywall(feature: &str, window: &mut Window, cx: &mut App) {
    subscription::paywall(feature, window, cx);
}

/// Opens Account status: the standing, what it means, and the appeal.
pub fn standing(window: &mut Window, cx: &mut App) {
    standing::open(window, cx);
}

/// The banner for the top of Chats while the account is limited or suspended.
pub fn standing_banner(window: &Window, cx: &mut App) -> Option<AnyElement> {
    standing::standing_banner(window, cx)
}

/// The notice over Chats in the last week of free Plus for testers (D-0330), until dismissed.
pub fn testing_notice(l: crate::design::Look, cx: &App) -> Option<AnyElement> {
    testing::notice(l, cx)
}

/// The plan the account is on, by name ("Free", "Plus", "Family"): the value of You's
/// Subscription row.
pub fn plan_name(cx: &mut App) -> &'static str {
    facts::current(cx).name()
}

mod catalog;
mod facts;
mod family;
mod invites;
mod manage;
pub(crate) mod parts;
mod standing;
mod subscription;
mod testing;
