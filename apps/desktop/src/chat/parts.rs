//! Small things the conversation's files share: the words for a status, a timer or a
//! presence, the receipt circle, the centred column, the shake of a nudge, and a sheet that
//! offers a few choices.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, AnyView, App, AppContext as _, Context, Div, Role,
    SharedString, Window, div, prelude::*, px, svg,
};
use songbird_design_tokens as dt;
use songbird_session::{Seen, Status};

use crate::design::time::{clock, day_of, when_label};
use crate::design::{CONTENT_MAX_W, Look, assets, button, c, look, muted, overlay, row};

/// The 48 emoji of the emoji sheet and of a reaction's "more" (NSH's `sheets.rs`).
pub(super) const EMOJI: [&str; 48] = [
    "😀", "😂", "🥲", "😊", "😍", "🥰", "😘", "😉", "😎", "🤔", "😴", "😅", "😭", "😡", "😮", "🙄",
    "👍", "👎", "👏", "🙏", "🙌", "👋", "💪", "🤝", "❤️", "🧡", "💛", "💚", "💙", "💜", "🔥", "✨",
    "🎉", "🎂", "☕", "🍷", "🍕", "🌻", "🏡", "🚴", "⚽", "📚", "📞", "📷", "✅", "❌", "⏰", "🐦",
];

/// The first word of a name ("Block Mara").
pub(super) fn first_name(name: &str) -> &str {
    name.split_whitespace().next().unwrap_or(name)
}

/// The words for a message's status.
pub(super) fn status_words(status: Status) -> &'static str {
    match status {
        Status::Failed => "Not sent",
        Status::Sending => "Sending…",
        Status::Sent => "Sent",
        Status::Delivered => "Delivered",
        Status::Read => "Read",
        Status::Played => "Played",
    }
}

/// The timer's choices (MSG-31), as on the phone: off, 1 hour, 8 hours, 24 hours, 7 days,
/// 4 weeks, 90 days.
pub(super) const TIMER_CHOICES: [u32; 7] =
    [0, 3_600, 28_800, 86_400, 604_800, 2_419_200, 7_776_000];

/// How long messages last, in the timer sheet's own words: "24 hours", "7 days", "4 weeks".
/// A length set elsewhere that isn't one of the choices is said as it is, never rounded to one.
pub(super) fn timer_words(secs: u32) -> String {
    const HOUR: u32 = 3_600;
    const DAY: u32 = 86_400;
    let plural = |n: u32, one: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {one}s")
        }
    };
    match secs {
        0 => "Off".to_owned(),
        s if s % (7 * DAY) == 0 && (2..=4).contains(&(s / (7 * DAY))) => {
            plural(s / (7 * DAY), "week")
        }
        s if s % DAY == 0 && s > DAY => plural(s / DAY, "day"),
        DAY => "24 hours".to_owned(),
        s if s % HOUR == 0 => plural(s / HOUR, "hour"),
        s if s % 60 == 0 => plural(s / 60, "minute"),
        s => plural(s, "second"),
    }
}

/// The line under a contact's name: "online", "busy", "last seen today at 14:02".
pub(super) fn presence_line(seen: &Seen) -> String {
    match seen {
        Seen::Online => "online".to_owned(),
        Seen::Away => "away".to_owned(),
        Seen::Busy => "busy".to_owned(),
        Seen::Recently => "last seen recently".to_owned(),
        Seen::LastSeen(ms) => match day_of(*ms) {
            0 => format!("last seen today at {}", clock(*ms)),
            -1 => format!("last seen yesterday at {}", clock(*ms)),
            _ => format!("last seen {}", when_label(*ms)),
        },
    }
}

/// A row of the list, kept to the conversation's column: centred, at most 760 points wide,
/// with the pane's gutter either side.
pub(super) fn column(gutter: f32) -> (Div, Div) {
    (
        div().w_full().flex().justify_center(),
        div().w_full().max_w(px(CONTENT_MAX_W)).px(px(gutter)),
    )
}

/// The receipt circle of a message of this account's (NSH's, D-0248): a faint ring while
/// sending, a ring with a check sent, two rings delivered, a filled disc read or played.
pub(super) fn receipt_mark(status: Status, quiet: dt::Rgba, l: Look) -> AnyElement {
    let mark = |path: &'static str, color: dt::Rgba| {
        svg()
            .path(path)
            .size(px(14.))
            .flex_none()
            .text_color(c(color))
    };
    let filled = |disc: &'static str, marks: &'static str| {
        div()
            .relative()
            .size(px(14.))
            .flex_none()
            .child(mark(disc, l.p.primary).absolute())
            .child(mark(marks, l.p.primary_foreground).absolute())
            .into_any_element()
    };
    match status {
        Status::Failed => mark(assets::TICK_FAILED, l.p.destructive).into_any_element(),
        Status::Sending => mark(assets::TICK_SENDING, quiet).into_any_element(),
        Status::Sent => mark(assets::TICK_SENT, quiet).into_any_element(),
        Status::Delivered => mark(assets::TICK_DELIVERED, quiet).into_any_element(),
        Status::Read => filled(assets::TICK_READ_DISC, assets::TICK_READ_MARKS),
        Status::Played => filled(assets::TICK_PLAYED_DISC, assets::TICK_PLAYED_MARKS),
    }
}

/// `content`, shaken once for each nudge that arrives (420 ms, side to side); still when
/// animations are off.
pub(super) fn shaken(content: Div, shakes: u64, reduced: bool) -> AnyElement {
    if shakes == 0 || reduced {
        return content.into_any_element();
    }
    const STOPS: [f32; 8] = [0., -9., 9., -7., 7., -4., 4., 0.];
    content
        .with_animation(
            ("shake", usize::try_from(shakes).unwrap_or(1)),
            Animation::new(Duration::from_millis(420)),
            |content, t| {
                let at = t.clamp(0., 1.) * 7.;
                let (from, to) = (at.floor() as usize, at.ceil() as usize);
                let (a, b) = (
                    STOPS.get(from).copied().unwrap_or(0.),
                    STOPS.get(to).copied().unwrap_or(0.),
                );
                content.left(px(a + (b - a) * at.fract()))
            },
        )
        .into_any_element()
}

/// What a choice does when it is chosen.
type Run = Rc<dyn Fn(&mut Window, &mut App)>;

/// One choice of a [`Choices`] sheet.
#[derive(Clone)]
pub(super) struct Choice {
    label: SharedString,
    danger: bool,
    /// `Some` makes the sheet a pick-one list: this choice is the one in force or not.
    chosen: Option<bool>,
    run: Run,
}

/// A choice `label`led that does `run` and closes the sheet.
pub(super) fn choice(
    label: impl Into<SharedString>,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> Choice {
    Choice {
        label: label.into(),
        danger: false,
        chosen: None,
        run: Rc::new(run),
    }
}

impl Choice {
    /// Deleting or leaving.
    pub(super) fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// One of several of which one is in force.
    pub(super) fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = Some(chosen);
        self
    }
}

/// A sheet's content: a sentence and a few choices under it.
pub(super) struct Choices {
    detail: SharedString,
    choices: Vec<Choice>,
}

/// Opens a sheet titled `title` that says `detail` and offers `choices`. Choices that are
/// one-of-many show as a list with the one in force marked; the others as buttons, with
/// Cancel last.
pub(super) fn choose(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    choices: Vec<Choice>,
    window: &mut Window,
    cx: &mut App,
) {
    let detail = detail.into();
    let view: AnyView = cx.new(|_| Choices { detail, choices }).into();
    overlay::sheet(title, view, window, cx);
}

impl Render for Choices {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let pick_one = self.choices.iter().any(|c| c.chosen.is_some());
        let body = div().flex().flex_col().gap_3().px_4().pb_1();
        let body = if self.detail.is_empty() {
            body
        } else {
            body.child(muted(self.detail.clone(), l))
        };
        if pick_one {
            body.child(
                div()
                    .id("choices")
                    .role(Role::RadioGroup)
                    .flex()
                    .flex_col()
                    .mx(px(-16.))
                    .children(self.choices.iter().enumerate().map(|(i, choice)| {
                        let run = Rc::clone(&choice.run);
                        let chosen = choice.chosen == Some(true);
                        row(("choice", i), choice.label.clone())
                            .radio(chosen)
                            .on_click(move |_, window, cx| {
                                overlay::close_sheet(window, cx);
                                run(window, cx);
                            })
                    })),
            )
        } else {
            body.children(self.choices.iter().enumerate().map(|(i, choice)| {
                let run = Rc::clone(&choice.run);
                let base = button(("choice", i), choice.label.clone()).large().full();
                let base = if choice.danger {
                    base.danger()
                } else {
                    base.primary()
                };
                base.on_click(move |_, window, cx| {
                    overlay::close_sheet(window, cx);
                    run(window, cx);
                })
            }))
            .child(
                button("choice-cancel", "Cancel")
                    .large()
                    .full()
                    .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_timer_is_said_as_it_is() {
        let said: Vec<String> = TIMER_CHOICES.iter().map(|s| timer_words(*s)).collect();
        assert_eq!(
            said,
            [
                "Off", "1 hour", "8 hours", "24 hours", "7 days", "4 weeks", "90 days"
            ]
        );
        // Set on another device, not one of the choices: never rounded to one.
        assert_eq!(timer_words(300), "5 minutes");
        assert_eq!(timer_words(2 * 86_400), "2 days");
    }
}
