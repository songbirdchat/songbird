//! The lock screen (LK-2; NSH's `features/lock.rs`): the passcode's six digits, the device's
//! own check when the person chose it, and the waits wrong tries earn.

use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, AnyWindowHandle, Context, Entity, Subscription, Window, div,
    prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::CoreError;

use super::entry::{Entry, Try};
use super::state::{authenticate, biometric, lock, plate};
use crate::core::model::{model, send};
use crate::design::{Icon, button, heading, hero_icon, look};

/// How long the lock screen shows before the device's prompt comes up over it.
const BEFORE_ASKING: Duration = Duration::from_millis(250);

/// One window's lock screen.
pub struct Screen {
    window: AnyWindowHandle,
    entry: Entity<Entry>,
    /// The device's prompt is up.
    asking: bool,
    /// The device's prompt was offered once the screen showed.
    greeted: bool,
    _subscriptions: Vec<Subscription>,
}

impl Screen {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // What had the keyboard before the lock fell gets it back when Songbird opens.
        let before = window.focused(cx);
        let entry = cx.new(|cx| {
            Entry::new(
                Try::Check,
                "Enter your passcode to open Songbird.",
                window,
                cx,
                move |window, cx| {
                    if let Some(before) = &before {
                        window.focus(before, cx);
                    }
                    lock(cx).update(cx, |lock, cx| lock.open(cx));
                },
            )
        });
        Entry::focus(&entry, window, cx);
        let subscriptions = vec![cx.observe(&entry, |this: &mut Self, entry, cx| {
            if !this.greeted && entry.read(cx).is_ready() {
                this.greeted = true;
                this.in_front(cx);
            }
            cx.notify();
        })];
        Self {
            window: window.window_handle(),
            entry,
            asking: false,
            greeted: false,
            _subscriptions: subscriptions,
        }
    }

    /// Whether the device's check may be offered: the person chose it, the device still has
    /// it, and no wait is owed (after too many tries only the passcode opens Songbird).
    fn can_ask(&self, cx: &Context<Self>) -> bool {
        let chosen = model(cx).read(cx).settings.app_lock_biometrics;
        let entry = self.entry.read(cx);
        chosen && biometric(cx).is_some() && entry.is_ready() && entry.wait_left().is_none()
    }

    /// The lock screen is in front: the device's prompt comes up by itself, a moment later.
    pub fn in_front(&mut self, cx: &mut Context<Self>) {
        if !self.can_ask(cx) || !lock(cx).read(cx).is_active() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BEFORE_ASKING).await;
            let _gone = this.update(cx, |this, cx| this.ask(cx));
        })
        .detach();
    }

    /// Shows the device's prompt; a match opens Songbird.
    fn ask(&mut self, cx: &mut Context<Self>) {
        if self.asking || !self.can_ask(cx) {
            return;
        }
        self.asking = true;
        cx.notify();
        let this = cx.weak_entity();
        authenticate("open Songbird", self.window, cx, move |result, _, cx| {
            let _gone = this.update(cx, |this, cx| {
                this.asking = false;
                cx.notify();
            });
            if result.is_ok() {
                // The tries start over, as after a right passcode.
                send(
                    cx,
                    |core| async move { core.app_lock_opened().await },
                    |answer: Result<(), CoreError>, _| {
                        if let Err(e) = answer {
                            log::warn!("the app lock's tries couldn't be cleared: {e}");
                        }
                    },
                );
                lock(cx).update(cx, |lock, cx| lock.open(cx));
            }
        });
    }
}

impl Render for Screen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let reduced = !model(cx).read(cx).settings.animations;
        let device = biometric(cx).filter(|_| self.can_ask(cx)).map(|kind| {
            button("lock-device", format!("Use {}", kind.label()))
                .ghost()
                .disabled(self.asking)
                .on_click(cx.listener(|this, _, _, cx| this.ask(cx)))
        });
        let column = div()
            .w_full()
            .max_w(px(360.))
            .px_6()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .child(hero_icon(Icon::Lock, l))
            .child(heading("Songbird is locked", l).text_center())
            .child(self.entry.clone())
            .children(device);
        let screen = plate(l, window);
        if reduced {
            screen.child(column)
        } else {
            screen.child(column.with_animation(
                "lock-arrives",
                Animation::new(Duration::from_secs_f32(dt::motion::FAST / 1000.)),
                |column, t| column.opacity(t),
            ))
        }
    }
}
