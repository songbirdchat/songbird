//! Toasts (NSH's `ui/controls.rs`): one short line at the bottom of the window that says what
//! just happened and leaves by itself after 2.6 seconds. A newer one replaces it. Screen
//! readers hear it as a status.

use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, App, AppContext as _, Context, Entity, FontWeight, Global, Role,
    SharedString, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;

use super::look::{c, look};
use super::parts::shadow;

/// How long a toast stays.
const LIFETIME: Duration = Duration::from_millis(2600);

/// The toast showing now.
#[derive(Default)]
pub struct Toasts {
    current: Option<SharedString>,
    generation: u64,
}

struct Shared(Entity<Toasts>);

impl Global for Shared {}

/// The toasts' state, for a window's root to observe.
pub fn state(cx: &mut App) -> Entity<Toasts> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let toasts = cx.new(|_| Toasts::default());
    cx.set_global(Shared(toasts.clone()));
    toasts
}

/// Shows `message` in every window, replacing the toast that is there.
pub fn show(message: impl Into<SharedString>, cx: &mut App) {
    let message = message.into();
    // A screen reader hears it as it appears (SH-12).
    crate::desktop::announce(message.clone(), cx);
    state(cx).update(cx, |toasts, cx: &mut Context<Toasts>| {
        toasts.generation += 1;
        toasts.current = Some(message);
        let generation = toasts.generation;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LIFETIME).await;
            let _gone = this.update(cx, |toasts, cx| {
                if toasts.generation == generation {
                    toasts.current = None;
                    cx.notify();
                }
            });
        })
        .detach();
    });
}

/// The toast layer of a window: nothing, or the toast `inset` points above the bottom
/// (24, or 84 over a conversation so it clears the composer).
pub fn layer(inset: f32, window: &Window, cx: &mut App) -> Option<impl IntoElement + use<>> {
    let toasts = state(cx);
    let (message, generation) = {
        let toasts = toasts.read(cx);
        (toasts.current.clone()?, toasts.generation)
    };
    let l = look(window, cx);
    let toast = div()
        .id("toast")
        .role(Role::Status)
        .aria_label(message.clone())
        .max_w(px(420.))
        .px_4()
        .py(px(10.))
        .rounded(px(if l.skin == dt::Skin::Fluent {
            8.
        } else {
            dt::RADIUS_FULL
        }))
        .bg(c(l.p.foreground))
        .shadow(shadow(l.p.foreground, 0.18, 4., 12.))
        .text_size(px(dt::font::BODY_DESKTOP))
        .line_height(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(l.p.background))
        .text_center()
        .child(message);
    Some(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(inset))
            .flex()
            .justify_center()
            .child(toast.with_animation(
                ("toast-in", generation),
                Animation::new(Duration::from_millis(240)).with_easing(gpui_kit::ease_out_quint()),
                |el, t| el.opacity(t).mt(px(8. * (1. - t))),
            )),
    )
}
