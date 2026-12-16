//! What the call screen is built from (NSH's `ui/calls_controls.rs`): the round call button,
//! the pill and the icon button on the call's dark surface, the parts of a call sheet, and the
//! words a call is described with.

use gpui_kit::{
    AnyElement, Div, ElementId, FontWeight, Role, SharedString, Stateful, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{CallPhase, CallState, EndReason};

use crate::design::parts::Spoken as _;
use crate::design::{Icon, Look, c, hint, icon, ring_in, text, wash};

/// What a round call button is filled with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    /// Answering: green.
    Accept,
    /// Declining or ending: red.
    Decline,
    /// A toggle that is off: a veil of the call's ink.
    Off,
    /// A toggle that is on: the call's ink, with the glyph in the call's background.
    On,
}

/// A round call button `size` points across, named `label`.
pub fn call_btn(
    id: impl Into<ElementId>,
    glyph: Icon,
    label: impl Into<SharedString>,
    size: f32,
    fill: Fill,
    l: Look,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let (plate, ink) = match fill {
        Fill::Accept => (c(l.p.call_accept), l.p.call_foreground),
        Fill::Decline => (c(l.p.call_decline), l.p.call_foreground),
        Fill::Off => (wash(l.p.call_foreground, 0.16), l.p.call_foreground),
        Fill::On => (c(l.p.call_foreground), l.p.call_bg),
    };
    let tip = label.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .size(px(size))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(plate)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .hover(|s| s.opacity(0.88))
        .active(|s| s.opacity(0.8))
        .focus_visible(move |s| s.shadow(ring_in(l.p.call_foreground)))
        .tooltip(move |_, cx| hint(tip.clone(), cx))
        .child(icon(glyph, (size * 0.42).round(), ink))
}

/// A call button with its caption under it (the narrow call screen, the incoming card).
pub fn captioned(button: Stateful<Div>, caption: &'static str, l: Look) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .child(button)
        .child(
            text(
                caption,
                dt::font::CAPTION,
                16.,
                l.p.call_foreground.opacity(0.86),
            )
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap(),
        )
}

/// A pill on the call's surface: a glyph and a few words.
pub fn call_pill(
    id: impl Into<ElementId>,
    glyph: Option<Icon>,
    label: impl Into<SharedString>,
    l: Look,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .h(px(36.))
        .px_3()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .rounded_full()
        .bg(wash(l.p.call_foreground, 0.12))
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .hover(move |s| s.bg(wash(l.p.call_foreground, 0.2)))
        .active(move |s| s.bg(wash(l.p.call_foreground, 0.24)))
        .focus_visible(move |s| s.shadow(ring_in(l.p.call_foreground)))
        .children(glyph.map(|g| icon(g, 16., l.p.call_foreground)))
        .child(
            text(label, dt::font::SMALL, 18., l.p.call_foreground)
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap(),
        )
}

/// A glyph alone on the call's surface, `size` points across, named `label`.
pub fn call_icon_btn(
    id: impl Into<ElementId>,
    glyph: Icon,
    label: impl Into<SharedString>,
    size: f32,
    l: Look,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let tip = label.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .size(px(size))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .hover(move |s| s.bg(wash(l.p.call_foreground, 0.1)))
        .active(move |s| s.bg(wash(l.p.call_foreground, 0.16)))
        .focus_visible(move |s| s.shadow(ring_in(l.p.call_foreground)))
        .tooltip(move |_, cx| hint(tip.clone(), cx))
        .child(icon(
            glyph,
            if size >= 44. { 20. } else { 18. },
            l.p.call_foreground,
        ))
}

/// Text on the call's surface that a screen reader reads by itself.
pub fn on_call(
    id: impl Into<ElementId>,
    content: impl Into<SharedString>,
    size: f32,
    line: f32,
    opacity: f32,
    l: Look,
) -> Stateful<Div> {
    let content: SharedString = content.into();
    div()
        .id(id)
        .spoken(content.clone())
        .text_size(px(size))
        .line_height(px(line))
        .text_color(c(l.p.call_foreground.opacity(opacity)))
        .child(content)
}

/// The heading of a section in a call sheet.
pub fn sheet_section(title: impl Into<SharedString>, l: Look) -> Stateful<Div> {
    let title: SharedString = title.into();
    div()
        .id(SharedString::from(format!("call-section-{title}")))
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(title.clone())
        .px_4()
        .pt_4()
        .pb_2()
        .text_size(px(dt::font::SMALL))
        .line_height(px(18.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(l.p.call_foreground.opacity(0.62)))
        .child(title)
}

/// A note in a call sheet.
pub fn sheet_note(note: impl Into<SharedString>, l: Look) -> Stateful<Div> {
    let note: SharedString = note.into();
    on_call(note.clone(), note, dt::font::SMALL, 18., 0.62, l)
        .px_4()
        .pt_3()
}

/// A group of rows in a call sheet: one plate, a rule between each two.
pub fn sheet_group(rows: Vec<AnyElement>, l: Look) -> Div {
    let mut plate = div()
        .mx_4()
        .flex()
        .flex_col()
        .rounded(px(l.r.card))
        .bg(wash(l.p.call_foreground, 0.07))
        .overflow_hidden();
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 {
            plate = plate.child(
                div()
                    .h(px(1.))
                    .ml(px(52.))
                    .bg(wash(l.p.call_foreground, 0.12)),
            );
        }
        plate = plate.child(row);
    }
    plate
}

/// A row of a call sheet: a leading glyph or picture, a title, a subtitle, and what it ends
/// with. `role` says what it is to a screen reader; the caller makes it pressable.
pub fn sheet_row(
    id: impl Into<ElementId>,
    role: Role,
    lead: Option<AnyElement>,
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    trailing: Option<AnyElement>,
    l: Look,
) -> Stateful<Div> {
    let title: SharedString = title.into();
    let spoken: SharedString = match &subtitle {
        Some(subtitle) => format!("{title}, {subtitle}").into(),
        None => title.clone(),
    };
    div()
        .id(id)
        .role(role)
        .aria_label(spoken)
        .min_h(px(48.))
        .px_4()
        .py_2()
        .flex()
        .items_center()
        .gap_3()
        .children(lead.map(|lead| {
            div()
                .min_w(px(24.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .child(lead)
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(text(
                    title,
                    dt::font::BODY_DESKTOP,
                    20.,
                    l.p.call_foreground,
                ))
                .children(
                    subtitle
                        .map(|s| text(s, dt::font::SMALL, 18., l.p.call_foreground.opacity(0.62))),
                ),
        )
        .children(trailing)
}

/// Makes a sheet row something to press.
pub fn pressable(row: Stateful<Div>, l: Look) -> Stateful<Div> {
    row.focusable()
        .tab_stop(true)
        .cursor_pointer()
        .hover(move |s| s.bg(wash(l.p.call_foreground, 0.06)))
        .active(move |s| s.bg(wash(l.p.call_foreground, 0.1)))
        .focus_visible(move |s| s.bg(wash(l.p.call_foreground, 0.1)))
}

/// A call's length as its clock shows it: "0:42", "1:02:03".
#[must_use]
pub fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// A call's length as the history says it: "45 sec", "12 min", "1 hr 3 min".
#[must_use]
pub fn length(secs: u32) -> String {
    let (h, m) = (secs / 3600, secs / 60 % 60);
    if h > 0 && m > 0 {
        format!("{h} hr {m} min")
    } else if h > 0 {
        format!("{h} hr")
    } else if m > 0 {
        format!("{m} min")
    } else {
        format!("{secs} sec")
    }
}

/// What an ended call says, with how long it lasted when it was connected. `elsewhere` names
/// the device of this account that answered it, or that it moved to (D-0319).
#[must_use]
pub fn ended_line(reason: EndReason, secs: u64, elsewhere: Option<&str>) -> String {
    match reason {
        EndReason::Hangup if secs > 0 => format!("Call ended · {}", clock(secs)),
        EndReason::Hangup => "Call ended".to_owned(),
        EndReason::Declined | EndReason::TheyDeclined => "Call declined".to_owned(),
        EndReason::Busy => "On another call".to_owned(),
        EndReason::Missed => "Missed call".to_owned(),
        EndReason::NoAnswer => "No answer".to_owned(),
        EndReason::AnsweredElsewhere => match elsewhere {
            Some(name) => format!("Answered on {name}"),
            None => "Answered on another device".to_owned(),
        },
        EndReason::Moved => match elsewhere {
            Some(name) => format!("Moved to {name}"),
            None => "Moved to another device".to_owned(),
        },
        EndReason::Removed => "You were removed from the call".to_owned(),
        EndReason::Failed if secs > 0 => format!("Call lost · {}", clock(secs)),
        EndReason::Failed => "Call couldn't connect".to_owned(),
        EndReason::NotAdmitted => "You weren't let in".to_owned(),
    }
}

/// The line under a call's name: where the call is, or its clock once connected.
#[must_use]
pub fn status_line(call: &CallState, secs: u64) -> String {
    match call.phase {
        CallPhase::Calling => "Calling…".to_owned(),
        CallPhase::Ringing => "Ringing…".to_owned(),
        CallPhase::Connecting => "Connecting…".to_owned(),
        CallPhase::Incoming if call.video => "Songbird video call".to_owned(),
        CallPhase::Incoming => "Songbird audio call".to_owned(),
        CallPhase::Lobby => "Waiting for an admin to let you in".to_owned(),
        CallPhase::Connected if call.reconnecting => "Reconnecting…".to_owned(),
        CallPhase::Connected => match call.moving_to.as_deref() {
            // "Move to…" asked another device: it rings there until it's picked up.
            Some("") => format!("{} · Ringing your other device", clock(secs)),
            Some(name) => format!("{} · Ringing {name}", clock(secs)),
            None => clock(secs),
        },
        CallPhase::Ended(reason) => ended_line(
            reason,
            secs,
            call.elsewhere.as_deref().filter(|n| !n.is_empty()),
        ),
    }
}

/// The 64 symbols a call's code is shown with, as the phones show them: a code byte's low six
/// bits pick one.
const SYMBOLS: [(&str, &str); 64] = [
    ("🐶", "Dog"),
    ("🐱", "Cat"),
    ("🦁", "Lion"),
    ("🐴", "Horse"),
    ("🦄", "Unicorn"),
    ("🐷", "Pig"),
    ("🐘", "Elephant"),
    ("🐰", "Rabbit"),
    ("🐼", "Panda"),
    ("🐓", "Rooster"),
    ("🐧", "Penguin"),
    ("🐢", "Turtle"),
    ("🐟", "Fish"),
    ("🐙", "Octopus"),
    ("🦋", "Butterfly"),
    ("🌷", "Tulip"),
    ("🌳", "Tree"),
    ("🌵", "Cactus"),
    ("🍄", "Mushroom"),
    ("🌏", "Globe"),
    ("🌙", "Moon"),
    ("☁️", "Cloud"),
    ("🔥", "Fire"),
    ("🍌", "Banana"),
    ("🍎", "Apple"),
    ("🍓", "Strawberry"),
    ("🌽", "Corn"),
    ("🍕", "Pizza"),
    ("🎂", "Cake"),
    ("❤️", "Heart"),
    ("😀", "Smiley"),
    ("🤖", "Robot"),
    ("🎩", "Hat"),
    ("👓", "Glasses"),
    ("🔧", "Spanner"),
    ("🎅", "Santa"),
    ("👍", "Thumbs up"),
    ("☂️", "Umbrella"),
    ("⌛", "Hourglass"),
    ("⏰", "Clock"),
    ("🎁", "Gift"),
    ("💡", "Light bulb"),
    ("📕", "Book"),
    ("✏️", "Pencil"),
    ("📎", "Paperclip"),
    ("✂️", "Scissors"),
    ("🔒", "Lock"),
    ("🔑", "Key"),
    ("🔨", "Hammer"),
    ("☎️", "Telephone"),
    ("🏁", "Flag"),
    ("🚂", "Train"),
    ("🚲", "Bicycle"),
    ("✈️", "Aeroplane"),
    ("🚀", "Rocket"),
    ("🏆", "Trophy"),
    ("⚽", "Football"),
    ("🎸", "Guitar"),
    ("🎺", "Trumpet"),
    ("🔔", "Bell"),
    ("⚓", "Anchor"),
    ("🎧", "Headphones"),
    ("📁", "Folder"),
    ("📌", "Pin"),
];

/// The symbol and its name for one byte of a call's code.
#[must_use]
pub fn symbol(byte: u8) -> (&'static str, &'static str) {
    SYMBOLS[usize::from(byte & 63)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_read_as_the_history_writes_them() {
        assert_eq!(length(45), "45 sec");
        assert_eq!(length(12 * 60 + 5), "12 min");
        assert_eq!(length(3600 + 3 * 60), "1 hr 3 min");
        assert_eq!(clock(42), "0:42");
        assert_eq!(clock(3723), "1:02:03");
    }

    #[test]
    fn an_ended_call_says_why() {
        assert_eq!(
            ended_line(EndReason::Hangup, 151, None),
            "Call ended · 2:31"
        );
        assert_eq!(ended_line(EndReason::Hangup, 0, None), "Call ended");
        assert_eq!(
            ended_line(EndReason::Failed, 0, None),
            "Call couldn't connect"
        );
        assert_eq!(ended_line(EndReason::Failed, 151, None), "Call lost · 2:31");
        assert_eq!(
            ended_line(EndReason::AnsweredElsewhere, 0, Some("Radu's MacBook")),
            "Answered on Radu's MacBook"
        );
        assert_eq!(
            ended_line(EndReason::AnsweredElsewhere, 0, None),
            "Answered on another device"
        );
        assert_eq!(
            ended_line(EndReason::Moved, 90, Some("your iPhone")),
            "Moved to your iPhone"
        );
    }

    #[test]
    fn a_code_byte_picks_one_of_64_symbols() {
        assert_eq!(symbol(0).1, "Dog");
        assert_eq!(symbol(64).1, "Dog");
        assert_eq!(symbol(63).1, "Pin");
    }
}
