//! Before there is an account: Welcome and "Link this device" (ON-1, ON-14), and the screen
//! that says the core couldn't start. A desktop never registers; a phone links it (D-0208).

use gpui_kit::{AnyElement, AnyView, App, Window};
use songbird_session::Failure;

/// The flow shown while this device has no account.
pub fn flow(window: &mut Window, cx: &mut App) -> AnyView {
    flow::build(window, cx)
}

/// What the window shows when the core can't run, and how to start it again.
pub fn failed(failure: &Failure, window: &mut Window, cx: &mut App) -> AnyElement {
    flow::failed(failure, window, cx)
}

mod flow;
