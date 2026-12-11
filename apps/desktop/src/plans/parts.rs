//! Pieces the plan and help pages share: a bulleted line, a row that states a value, a
//! card's heading, copying, and the states of a page that waits for the core.

use gpui_kit::{
    AnyElement, App, ClipboardItem, Div, FontWeight, Role, SharedString, Stateful, div, prelude::*,
    px,
};
use songbird_design_tokens as dt;

use crate::design::avatar::{hue, initials};
use crate::design::parts::Spoken as _;
use crate::design::{Icon, Look, button, c, field, icon, muted, said, spinner, text, title, toast};

/// A line with a small glyph before it, read as one sentence.
pub fn bullet(glyph: Icon, ink: dt::Rgba, line: &'static str, l: Look) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("bullet-{line}")))
        .spoken(line)
        .flex()
        .items_start()
        .gap_2()
        .child(div().pt(px(2.)).child(icon(glyph, 14., ink)))
        .child(
            text(line, dt::font::SMALL, 18., l.p.foreground)
                .flex_1()
                .min_w_0(),
        )
}

/// A row stating a value: not pressable, so no chevron. Read as "name, value".
pub fn info_row(
    id: &'static str,
    name: &'static str,
    value: impl Into<SharedString>,
    l: Look,
) -> AnyElement {
    let value: SharedString = value.into();
    div()
        .id(id)
        .spoken(SharedString::from(format!("{name}, {value}")))
        .min_h(px(l.m.row_h))
        .flex()
        .items_center()
        .gap_3()
        .px_4()
        .py_2()
        .child(
            text(name, dt::font::BODY_DESKTOP, 20., l.p.foreground)
                .flex_1()
                .min_w_0(),
        )
        .child(text(
            value,
            dt::font::BODY_DESKTOP,
            20.,
            l.p.muted_foreground,
        ))
        .into_any_element()
}

/// A card's or a section's own heading inside a page: `content` at `size`, a level-2
/// heading to screen readers.
pub fn card_heading(
    id: &'static str,
    content: impl Into<SharedString>,
    size: f32,
    weight: FontWeight,
    l: Look,
) -> Stateful<Div> {
    let content: SharedString = content.into();
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(content.clone())
        .text_size(px(size))
        .line_height(px(size + 6.))
        .font_weight(weight)
        .text_color(c(l.p.foreground))
        .child(content)
}

/// Puts `value` on the clipboard and says `done`.
pub fn copy(value: impl Into<String>, done: &'static str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(value.into()));
    toast::show(done, cx);
}

/// Shares `message` the way a desktop can: there is no share sheet to hand it to, so it goes
/// on the clipboard for the person to paste into any app (NSH's desktop fallback).
pub fn share(message: impl Into<String>, cx: &mut App) {
    copy(message, "Copied. Paste it into any app to share it.", cx);
}

/// The initials of someone who has no account here (a family seat's name), on a colour
/// from the name. Decorative: the row beside it says the name.
pub fn initials_circle(name: &str, size: f32, l: Look) -> Div {
    // The hue comes from the name alone: a seat has no id, and its link is a secret.
    let mut seed = [0u8; 16];
    for (i, byte) in name.bytes().enumerate() {
        if let Some(slot) = seed.get_mut(i % 8) {
            *slot = slot.wrapping_mul(31).wrapping_add(byte);
        }
    }
    div()
        .size(px(size))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(c(hue(&seed, l)))
        .text_size(px((size * 0.4).max(11.)))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(l.p.avatar_foreground))
        .child(SharedString::from(initials(name)))
}

/// A page (or a part of one) waiting for the core.
pub fn loading(l: Look, reduced: bool) -> Div {
    div()
        .w_full()
        .py_10()
        .flex()
        .items_center()
        .justify_center()
        .child(spinner(24., l, reduced))
}

/// Something the core couldn't read: what, why, and Try again.
pub fn failed(
    id: &'static str,
    heading: &'static str,
    retry: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut App) + 'static,
    l: Look,
) -> Div {
    div()
        .w_full()
        .px_8()
        .py_8()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .child(
            div()
                .size(px(48.))
                .rounded_full()
                .bg(c(l.p.accent))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::Alert, 22., l.p.primary)),
        )
        .child(title(heading, l).text_center())
        .child(muted("Check your connection and try again.", l).text_center())
        .child(div().pt_2().child(button(id, "Try again").on_click(retry)))
}

/// A field with its name over it and a line under it that a screen reader reads too: the
/// help, or the problem in its place. The field itself is named `label`.
pub fn noted_field(
    state: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
    label: &'static str,
    help: &'static str,
    problem: Option<SharedString>,
    l: Look,
) -> Div {
    let note = match problem {
        Some(problem) => said(problem, dt::font::SMALL, 18., l.p.destructive),
        None => said(help, dt::font::SMALL, 18., l.p.muted_foreground),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            text(label, dt::font::SMALL, 18., l.p.muted_foreground)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(field(state, label, l))
        .child(note)
}

/// A few lines of writing on the card surface, named `label` for screen readers.
pub fn text_area(
    state: &gpui_kit::Entity<gpui_kit::component::input::TextareaState>,
    label: &'static str,
    l: Look,
) -> Div {
    div()
        .min_h(px(96.))
        .py(px(6.))
        .rounded(px(l.r.control))
        .bg(c(l.p.card))
        .border_1()
        .border_color(c(l.p.input))
        .text_size(px(dt::font::BODY_DESKTOP))
        .child(
            gpui_kit::component::input::Textarea::new(state)
                .appearance(false)
                .aria_label(label),
        )
}

/// Why the core couldn't, in its own words: they are written for the person. Some start
/// small and end bare ("that isn't a Songbird family link"); here they read as a sentence.
pub fn words(e: &songbird_session::CoreError) -> SharedString {
    sentence(&e.to_string()).into()
}

/// Why something couldn't be sent: `offline` when the network failed, else the core's or the
/// server's own words (a server that doesn't offer it yet, a build with no support key).
pub fn unsent(e: &songbird_session::CoreError, offline: &'static str) -> SharedString {
    if matches!(
        e,
        songbird_session::CoreError::Messenger(songbird_session::MessengerError::Network)
    ) {
        offline.into()
    } else {
        words(e)
    }
}

fn sentence(words: &str) -> String {
    let words = words.trim();
    let mut letters = words.chars();
    let Some(first) = letters.next() else {
        return "Something went wrong. Try again.".to_owned();
    };
    let mut sentence: String = first.to_uppercase().chain(letters).collect();
    if !sentence.ends_with(['.', '!', '?', '…']) {
        sentence.push('.');
    }
    sentence
}

/// Whether the person asked for less motion.
pub fn reduced(cx: &App) -> bool {
    !crate::core::model::model(cx).read(cx).settings.animations
}

#[cfg(test)]
mod tests {
    use super::sentence;

    #[test]
    fn the_cores_words_read_as_a_sentence() {
        assert_eq!(
            sentence("that isn't a Songbird family link"),
            "That isn't a Songbird family link."
        );
        assert_eq!(
            sentence("Your plan already renews."),
            "Your plan already renews."
        );
        assert_eq!(sentence(" "), "Something went wrong. Try again.");
    }
}
