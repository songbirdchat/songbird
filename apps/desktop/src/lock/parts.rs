//! What the lock's screens share: the passcode's six cells and the line under them (NSH's
//! `ui/onboarding_kit.rs` `cells` and `status_line`).

use std::future::Future;
use std::sync::Arc;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, Focusable as _, FontWeight, SharedString, Window,
    div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{Core, PASSCODE_DIGITS};

use crate::core::model::core;
use crate::design::parts::Spoken as _;
use crate::design::{Icon, Look, c, icon, ring, ring_in};

/// The field a passcode is typed into: digits only, as many as a passcode has, never shown.
pub fn passcode_field(window: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .masked(true)
            .validate(|typed, _| {
                typed.len() <= PASSCODE_DIGITS && typed.bytes().all(|b| b.is_ascii_digit())
            })
    })
}

/// What is typed in `field` when it is a whole passcode.
pub fn whole(field: &Entity<InputState>, cx: &App) -> Option<String> {
    let typed = field.read(cx).value();
    (typed.len() == PASSCODE_DIGITS).then(|| typed.to_string())
}

/// Empties `field`.
pub fn clear(field: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    field.update(cx, |field, cx| field.set_value("", window, cx));
}

/// The passcode's cells: two blocks of three, a dot for each digit typed. The real field
/// lies over them unseen, so a click, the keyboard and a screen reader all meet one text
/// field named `label`.
pub fn cells(
    field: &Entity<InputState>,
    label: impl Into<SharedString>,
    wrong: bool,
    l: Look,
    window: &Window,
    cx: &App,
) -> Div {
    let typed = field.read(cx).value().len();
    let focused = field.read(cx).focus_handle(cx).is_focused(window);
    let half = PASSCODE_DIGITS / 2;
    let active = (typed / half).min(1);
    div()
        .relative()
        .flex()
        .flex_none()
        .gap_2()
        .children((0..2).map(|block| {
            let edge = if wrong { l.p.destructive } else { l.p.input };
            div()
                .h(px(48.))
                .px_4()
                .flex()
                .items_center()
                .gap_3()
                .rounded(px(l.r.control))
                .bg(c(l.p.card))
                .border_1()
                .border_color(c(edge))
                .when(focused && block == active, |el| {
                    el.shadow(if wrong {
                        ring_in(l.p.destructive)
                    } else {
                        ring(l)
                    })
                })
                .children((0..half).map(|cell| {
                    let filled = block * half + cell < typed;
                    div()
                        .w(px(14.))
                        .flex()
                        .justify_center()
                        .text_size(px(dt::font::TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(if filled {
                            l.p.foreground
                        } else {
                            l.p.muted_foreground
                        }))
                        .child(if filled { "●" } else { "·" })
                }))
        }))
        .child(
            div()
                .absolute()
                .inset_0()
                .opacity(0.)
                .child(Input::new(field).appearance(false).aria_label(label.into())),
        )
}

/// Runs a call to the core on the core's threads and hands its answer to the view on the
/// main thread, with the view's window (to empty a field, to move the focus).
pub fn run_in<V, R, Fut>(
    window: &Window,
    cx: &mut Context<V>,
    work: impl FnOnce(Arc<Core>) -> Fut + Send + 'static,
    done: impl FnOnce(&mut V, R, &mut Window, &mut Context<V>) + 'static,
) where
    V: 'static,
    R: Send + 'static,
    Fut: Future<Output = R> + Send + 'static,
{
    let core = core(cx);
    let task = core.spawn(work(Arc::clone(&core)));
    cx.spawn_in(window, async move |this, cx| {
        // The task ends early only when the core stops, and then nothing is left to show.
        if let Ok(answer) = task.await {
            let _gone = this.update_in(cx, |this, window, cx| done(this, answer, window, cx));
        }
    })
    .detach();
}

/// The line under the cells: what to do, or what went wrong, said aloud when it changes.
/// A line that counts down gives `once`, what to say for it one time: a screen reader
/// isn't told every second.
pub fn status_line(
    id: &'static str,
    message: impl Into<SharedString>,
    once: Option<SharedString>,
    problem: bool,
    l: Look,
) -> Div {
    let message: SharedString = message.into();
    let ink = if problem {
        l.p.destructive
    } else {
        l.p.muted_foreground
    };
    let glyph = problem.then(|| div().pt(px(2.)).child(icon(Icon::Alert, 16., ink)));
    let line = div()
        .flex()
        .items_start()
        .justify_center()
        .gap(px(6.))
        .children(glyph);
    let Some(once) = once else {
        let said = LiveRegion::new(id, message)
            .text_size(px(dt::font::BODY_DESKTOP))
            .line_height(px(20.))
            .text_color(c(ink))
            .text_center();
        return line.child(if problem { said.assertive() } else { said });
    };
    line.child(
        div()
            .id(id)
            .spoken(message.clone())
            .text_size(px(dt::font::BODY_DESKTOP))
            .line_height(px(20.))
            .text_color(c(ink))
            .text_center()
            .child(message),
    )
    .child(
        LiveRegion::new((id, 1_usize), once)
            .assertive()
            .absolute()
            .size_0()
            .overflow_hidden(),
    )
}

/// How long a wait is, in words: "30 seconds", "2 minutes", "1 hour".
pub fn wait_words(wait_ms: u64) -> String {
    let seconds = wait_ms.div_ceil(1000).max(1);
    let (count, unit) = if seconds < 60 {
        (seconds, "second")
    } else if seconds < 3600 {
        (seconds.div_ceil(60), "minute")
    } else {
        (seconds.div_ceil(3600), "hour")
    };
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::wait_words;

    #[test]
    fn a_wait_is_said_in_the_largest_unit_that_fits() {
        assert_eq!(wait_words(1), "1 second");
        assert_eq!(wait_words(30_000), "30 seconds");
        assert_eq!(wait_words(59_001), "1 minute");
        assert_eq!(wait_words(120_000), "2 minutes");
        assert_eq!(wait_words(3_600_000), "1 hour");
        assert_eq!(wait_words(7_200_000), "2 hours");
    }
}
