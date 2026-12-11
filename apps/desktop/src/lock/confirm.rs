//! Proving it is them before something private (`lock::confirm`): the device's own check
//! where the person uses it, else the app's passcode in a sheet.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{App, AppContext as _, Context, Entity, Window, div, prelude::*};
use songbird_session::{CoreError, LockStatus};

use super::entry::{Entry, Try};
use super::state::{authenticate, biometric};
use crate::core::model::{model, send};
use crate::design::{button, overlay};

/// Who hears the answer, once.
type Then = Box<dyn FnOnce(bool, &mut Window, &mut App)>;

pub fn confirm(
    reason: &str,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    let then: Then = Box::new(then);
    let (locks, device_unlocks) = {
        let m = model(cx);
        let settings = &m.read(cx).settings;
        (settings.app_lock, settings.app_lock_biometrics)
    };
    // The device checks when it can, unless the person keeps an app lock and left the
    // device's check out of it: then only the passcode proves it is them.
    if biometric(cx).is_some() && (!locks || device_unlocks) {
        let asked = reason.to_owned();
        authenticate(
            reason,
            window.window_handle(),
            cx,
            move |result, window, cx| {
                if result.is_ok() {
                    then(true, window, cx);
                } else {
                    by_passcode(asked, true, then, window, cx);
                }
            },
        );
        return;
    }
    by_passcode(reason.to_owned(), false, then, window, cx);
}

/// Asks for the app's passcode when one is set. Without one, the answer is yes when the
/// device had nothing to check by, and no when its check was turned down.
fn by_passcode(reason: String, turned_down: bool, then: Then, window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    send(
        cx,
        |core| async move { core.app_lock_status().await },
        move |status: Result<LockStatus, CoreError>, cx| {
            let _closed = handle.update(cx, |_, window, cx| match status {
                Ok(LockStatus { on: true, .. }) => ask(&reason, then, window, cx),
                Ok(_) => then(!turned_down, window, cx),
                Err(e) => {
                    // A lock that couldn't be read is never taken as off.
                    log::warn!("the app lock couldn't be read: {e}");
                    then(false, window, cx);
                }
            });
        },
    );
}

/// The sheet asking for the passcode.
struct Proof {
    entry: Entity<Entry>,
}

fn ask(reason: &str, then: Then, window: &mut Window, cx: &mut App) {
    let then = Rc::new(RefCell::new(Some(then)));
    let handle = window.window_handle();
    let view = cx.new(|cx: &mut Context<Proof>| {
        let entry = cx.new(|cx| {
            let then = Rc::clone(&then);
            let idle = format!("Enter your passcode to {reason}.");
            Entry::new(Try::Check, idle, window, cx, move |window, cx| {
                // Taken before the sheet closes, so its closing doesn't answer no.
                let then = then.borrow_mut().take();
                overlay::close_sheet(window, cx);
                if let Some(then) = then {
                    then(true, window, cx);
                }
            })
        });
        // Closed any other way (Escape, Cancel, a click outside), the answer is no.
        cx.on_release(move |_, cx| {
            if let Some(then) = then.borrow_mut().take() {
                cx.defer(move |cx| {
                    let _closed = handle.update(cx, |_, window, cx| then(false, window, cx));
                });
            }
        })
        .detach();
        Proof { entry }
    });
    let entry = view.read(cx).entry.clone();
    overlay::sheet("Confirm it's you", view.into(), window, cx);
    Entry::focus(&entry, window, cx);
}

impl Render for Proof {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .p_4()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .child(self.entry.clone())
            .child(
                button("confirm-cancel", "Cancel")
                    .ghost()
                    .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
            )
    }
}
