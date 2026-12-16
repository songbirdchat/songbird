//! Calls: the Calls destination, the call screen with its video, the incoming-call card and
//! the mini player.

use gpui_kit::{AnyElement, AnyView, App, Window};

/// Starts following calls: call once, after the core is installed.
pub fn install(cx: &mut App) {
    screen::install(cx);
}

/// The Calls destination's content in the list pane (header included).
pub fn list(window: &mut Window, cx: &mut App) -> AnyView {
    list::build(window, cx)
}

/// The call over the window's content: the incoming card, the call screen or the mini
/// player; `None` when there is no call.
pub fn layer(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    screen::layer(window, cx)
}

/// Calls `peer` (a person or a group), with video or without.
pub fn start(peer: [u8; 16], video: bool, _window: &mut Window, cx: &mut App) {
    state::start(peer, video, cx);
}

/// "Switch here": carries on, on this device, the call going on on another of this account's
/// devices (D-0319). Nothing when there is none.
pub fn switch_here(cx: &mut App) {
    state::switch_here(cx);
}

/// Opens the call screen's "Move to…": this account's other devices to carry the call on.
pub fn move_menu(cx: &mut App) {
    state::restore(cx);
    state::show_sheet(Some(state::Sheet::MoveTo), cx);
}

/// Opens a call link (`https://songbird.chat/call#…`): joins its call after asking.
pub fn open_link(url: &str, window: &mut Window, cx: &mut App) {
    list::open_link(url, window, cx);
}

/// Opens New call: someone to call, a call link to join, or a new link (CL-18).
pub fn new_call(window: &mut Window, cx: &mut App) {
    list::new_call(window, cx);
}

/// A call's length as the history says it: "45 sec", "12 min", "1 hr 3 min".
#[must_use]
pub fn length(secs: u32) -> String {
    parts::length(secs)
}

/// What the development driver's `call` says: the call's phase and line, and the call going on
/// on another of this account's devices.
#[cfg(feature = "dev-tls")]
pub fn describe(cx: &mut App) -> String {
    let center = state::center(cx);
    let (call, secs, surface, sheet) = {
        let c = center.read(cx);
        (c.call.clone(), c.secs(), c.surface(), c.sheet)
    };
    let here = call.map_or_else(
        || "call=none".to_owned(),
        |call| {
            format!(
                "call={:?} line={:?} elsewhere={:?} moving_to={:?} carried_from={:?} people={}",
                call.phase,
                parts::status_line(&call, secs),
                call.elsewhere,
                call.moving_to,
                call.carried_from,
                call.participants.len(),
            )
        },
    );
    let away = crate::core::model::model(cx)
        .read(cx)
        .elsewhere
        .as_ref()
        .map_or_else(
            || "away=none".to_owned(),
            |live| format!("away={:?} asked={}", live.device_name, live.asked),
        );
    format!("{here} surface={surface:?} sheet={sheet:?} {away}")
}

mod list;
mod parts;
mod screen;
mod sheets;
mod stage;
mod state;
mod system;
mod tones;
