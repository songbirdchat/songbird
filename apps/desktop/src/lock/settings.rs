//! App lock settings (SET-10), Set a passcode and Turn off app lock (LK-3).

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Role, SharedString, Subscription, Window, div,
    prelude::*,
};
use songbird_device::biometrics::{Failure, Kind};
use songbird_session::{CoreError, LockAfter, LockStatus, Settings};

use super::entry::{Entry, Try};
use super::parts::{cells, clear, passcode_field, run_in, status_line, whole};
use super::state::{authenticate, biometric, find_biometric, lock};
use crate::core::model::{AppModel, attempt, model, run};
use crate::design::{
    INSET_PLAIN, Icon, footnote, group, hero_icon, look, row, section_title, toast,
};
use crate::shell::nav;
use crate::shell::page::page;

/// Changes one setting through the core.
fn set(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let mut next = model(cx).read(cx).settings.clone();
    change(&mut next);
    attempt(cx, "Couldn't change that setting.", |core| async move {
        core.set_settings(next).await
    });
}

/// App lock.
struct AppLock {
    model: Entity<AppModel>,
    /// Whether a passcode is set and the lock on, as the core says.
    on: Option<bool>,
    /// What the settings said when the core was last asked.
    asked_for: Option<bool>,
    /// The device's prompt is up.
    asking: bool,
    _subscriptions: Vec<Subscription>,
}

pub fn open(_window: &mut Window, cx: &mut App) {
    // The person may have set up Touch ID or Windows Hello since Songbird started.
    find_biometric(cx);
    let view = cx.new(|cx| {
        let model = model(cx);
        let lock = lock(cx);
        let mut page = AppLock {
            model: model.clone(),
            on: None,
            asked_for: None,
            asking: false,
            _subscriptions: vec![
                cx.observe(&model, |this: &mut AppLock, _, cx| {
                    this.refresh(cx);
                    cx.notify();
                }),
                cx.observe(&lock, |_, _, cx| cx.notify()),
            ],
        };
        page.refresh(cx);
        page
    });
    nav::push("app-lock", view, cx);
}

impl AppLock {
    /// Asks the core whether the lock is on, when the settings changed their mind about it.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let says = self.model.read(cx).settings.app_lock;
        if self.asked_for == Some(says) {
            return;
        }
        self.asked_for = Some(says);
        run(
            cx,
            |core| async move { core.app_lock_status().await },
            |this, status: Result<LockStatus, CoreError>, cx| {
                match status {
                    Ok(status) => this.on = Some(status.on),
                    Err(e) => log::warn!("the app lock couldn't be read: {e}"),
                }
                cx.notify();
            },
        );
    }

    /// Turns the device's check on only after a match, and off at once.
    fn device_unlock(&mut self, on: bool, kind: Kind, window: &Window, cx: &mut Context<Self>) {
        if !on {
            set(cx, |s| s.app_lock_biometrics = false);
            return;
        }
        if self.asking {
            return;
        }
        self.asking = true;
        let this = cx.weak_entity();
        let name = kind.label();
        let reason = format!("turn on {name} unlock");
        authenticate(&reason, window.window_handle(), cx, move |result, _, cx| {
            let _gone = this.update(cx, |this, cx| {
                this.asking = false;
                cx.notify();
            });
            match result {
                Ok(()) => set(cx, |s| s.app_lock_biometrics = true),
                Err(Failure::Cancelled) => {}
                Err(Failure::NotRecognised) => {
                    toast::show(format!("{name} didn't recognise you."), cx);
                }
                Err(Failure::Unavailable) => {
                    toast::show(format!("{name} isn't available right now."), cx);
                }
            }
        });
    }
}

impl Render for AppLock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let settings = self.model.read(cx).settings.clone();
        let on = self.on.unwrap_or(settings.app_lock);
        let mut first = vec![
            row("app-lock-passcode", "Lock with a passcode")
                .subtitle(
                    "Songbird asks for six digits when you open it. They stay on this device.",
                )
                .switch(on)
                .on_click(move |_, window, cx| {
                    if on {
                        turn_off(window, cx);
                    } else {
                        set_passcode(window, cx);
                    }
                })
                .into_any_element(),
        ];
        if let Some(kind) = biometric(cx).filter(|_| on) {
            let chosen = settings.app_lock_biometrics;
            first.push(
                row("app-lock-device", format!("Unlock with {}", kind.label()))
                    .subtitle(
                        "Your passcode still opens Songbird, and is needed after too many tries.",
                    )
                    .switch(chosen)
                    .disabled(self.asking)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.device_unlock(!chosen, kind, window, cx);
                    }))
                    .into_any_element(),
            );
        }
        let mut body = div()
            .flex()
            .flex_col()
            .pt_4()
            .child(group(first, INSET_PLAIN, l));
        if on {
            let after = [
                (LockAfter::Immediately, "Immediately"),
                (LockAfter::Minute, "After 1 minute"),
                (LockAfter::Hour, "After 1 hour"),
            ]
            .map(|(after, label)| {
                row(SharedString::from(format!("app-lock-after-{label}")), label)
                    .radio(settings.app_lock_after == after)
                    .on_click(move |_, _, cx| set(cx, |s| s.app_lock_after = after))
                    .into_any_element()
            });
            body = body
                .child(section_title("Lock automatically", l))
                .child(
                    div()
                        .id("app-lock-after")
                        .role(Role::RadioGroup)
                        .aria_label("Lock automatically")
                        .child(group(after, INSET_PLAIN, l)),
                )
                .child(footnote(
                    "Counted from when another app comes in front, or the computer goes to sleep.",
                    l,
                ))
                .child(div().h_5())
                .child(group(
                    [
                        row("app-lock-cover", "Hide Songbird when it isn't in front")
                            .subtitle("Covers the window while you use another app.")
                            .switch(settings.hide_in_switcher)
                            .on_click(move |_, _, cx| {
                                set(cx, |s| s.hide_in_switcher = !settings.hide_in_switcher);
                            })
                            .into_any_element(),
                    ],
                    INSET_PLAIN,
                    l,
                ));
        }
        body = body.child(footnote(
            "Calls can still be answered while Songbird is locked. To hide who's writing, turn off previews in Notifications.",
            l,
        ));
        page("app-lock", "App lock", Vec::new(), body, window, cx)
    }
}

/// Set a passcode: six digits, then the same six again.
struct SetPasscode {
    field: Entity<InputState>,
    /// The digits chosen, while they are typed again.
    first: Option<String>,
    /// The second six weren't the first six.
    mismatch: bool,
    saving: bool,
    _subscriptions: Vec<Subscription>,
}

fn set_passcode(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let field = passcode_field(window, cx);
        let subscriptions = vec![cx.subscribe_in(
            &field,
            window,
            |this: &mut SetPasscode, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.typed(window, cx);
                }
            },
        )];
        field.update(cx, |field, cx| field.focus(window, cx));
        SetPasscode {
            field,
            first: None,
            mismatch: false,
            saving: false,
            _subscriptions: subscriptions,
        }
    });
    nav::push("app-lock-set", view, cx);
}

impl SetPasscode {
    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if self.saving {
            return;
        }
        if !self.field.read(cx).value().is_empty() {
            self.mismatch = false;
        }
        let Some(code) = whole(&self.field, cx) else {
            return;
        };
        clear(&self.field, window, cx);
        let Some(first) = self.first.take() else {
            self.first = Some(code);
            return;
        };
        if first != code {
            self.mismatch = true;
            return;
        }
        self.saving = true;
        run_in(
            window,
            cx,
            |core| async move { core.set_app_passcode(code).await },
            |this, saved: Result<(), CoreError>, _, cx| {
                this.saving = false;
                cx.notify();
                match saved {
                    Ok(()) => {
                        toast::show("App lock is on.", cx);
                        nav::pop(cx);
                    }
                    Err(e) => {
                        log::warn!("the passcode couldn't be saved: {e}");
                        toast::show("The passcode couldn't be saved. Try again.", cx);
                    }
                }
            },
        );
    }
}

impl Render for SetPasscode {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (status, problem) = if self.mismatch {
            ("They don't match. Type the new passcode again.", true)
        } else if self.saving {
            ("Saving…", false)
        } else if self.first.is_some() {
            ("Type it again to confirm.", false)
        } else {
            (
                "Choose six digits. Songbird asks for them when you open it. They stay on this device.",
                false,
            )
        };
        let label = if self.first.is_some() {
            "Passcode, again"
        } else {
            "New passcode"
        };
        let body = div()
            .px_6()
            .py_8()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .child(hero_icon(Icon::Lock, l))
            .child(cells(&self.field, label, self.mismatch, l, window, cx))
            .child(div().max_w_80().child(status_line(
                "set-passcode-status",
                status,
                None,
                problem,
                l,
            )));
        page(
            "app-lock-set",
            "Set a passcode",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

/// Turn off app lock: the current passcode, once.
struct TurnOff {
    entry: Entity<Entry>,
}

fn turn_off(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx: &mut Context<TurnOff>| {
        let entry = cx.new(|cx| {
            Entry::new(
                Try::TurnOff,
                "Enter your passcode to turn off app lock.",
                window,
                cx,
                |_, cx| {
                    toast::show("App lock is off.", cx);
                    nav::pop(cx);
                },
            )
        });
        TurnOff { entry }
    });
    let entry = view.read(cx).entry.clone();
    nav::push("app-lock-off", view, cx);
    Entry::focus(&entry, window, cx);
}

impl Render for TurnOff {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let body = div()
            .px_6()
            .py_8()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .child(hero_icon(Icon::Unlock, l))
            .child(self.entry.clone());
        page(
            "app-lock-off",
            "Turn off app lock",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}
