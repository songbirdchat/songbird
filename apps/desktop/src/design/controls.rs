//! Switches, segmented controls, chips and text fields (NSH's `ui/controls.rs`).

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{
    App, ClickEvent, Div, ElementId, Entity, FontWeight, Role, SharedString, Stateful, Window, div,
    prelude::*, px,
};
use songbird_design_tokens as dt;

use super::icon::Icon;
use super::look::{Look, c};
use super::parts::{icon, ring, shadow};
use crate::design::parts::Spoken as _;

/// A switch as it looks, `on` or off. The control that holds it (a row, or [`toggle`]) is
/// what the keyboard and a screen reader reach.
#[must_use]
pub fn toggle_mark(on: bool, disabled: bool, l: Look) -> Div {
    let (w, h, thumb, inset) = l.m.switch;
    let fluent = l.skin == dt::Skin::Fluent;
    let (track, edge, knob) = if on {
        (l.p.switch_on, l.p.switch_on, l.p.switch_thumb)
    } else if fluent {
        (l.p.switch_track, l.p.input, l.p.muted_foreground)
    } else {
        (l.p.switch_track, l.p.input, l.p.switch_thumb)
    };
    let travel = w - thumb - 2. * inset - 2.;
    let mut knob_el = div()
        .absolute()
        .top(px(inset))
        .left(px(inset + if on { travel } else { 0. }))
        .size(px(thumb))
        .rounded_full()
        .bg(c(knob));
    if !fluent {
        knob_el = knob_el.shadow(shadow(l.p.foreground, 0.18, 1., 2.));
    }
    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .rounded_full()
        .bg(c(track))
        .border_1()
        .border_color(c(edge))
        .when(disabled, |el| el.opacity(0.45))
        .child(knob_el)
}

/// A switch by itself, named `label` for screen readers.
pub fn toggle(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    l: Look,
    on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Switch)
        .aria_label(label.into())
        .aria_toggled(super::toggled(on))
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .rounded_full()
        .focus_visible(move |s| s.shadow(ring(l)))
        .on_click(move |_, window, cx| on_change(!on, window, cx))
        .child(toggle_mark(on, false, l))
}

/// A segmented control: a few choices on one track, one chosen. A tab list for screen
/// readers.
pub fn segmented(
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    labels: &[SharedString],
    chosen: usize,
    l: Look,
    on_choose: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let round = l.skin == dt::Skin::Apple;
    let count = labels.len();
    div()
        .id(id.clone())
        .role(Role::TabList)
        .aria_label(name.into())
        .flex()
        .flex_none()
        .items_center()
        .p(px(3.))
        .gap(px(2.))
        .bg(c(l.p.secondary))
        .rounded(px(if round {
            dt::RADIUS_FULL
        } else {
            l.r.control + 2.
        }))
        .children(labels.iter().enumerate().map(|(i, label)| {
            let on = i == chosen;
            let on_choose = on_choose.clone();
            let mut segment = div()
                .id((id.clone(), i))
                .role(Role::Tab)
                .aria_label(label.clone())
                .aria_selected(on)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .h(px(28.))
                .px_3()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .rounded(px(if round { dt::RADIUS_FULL } else { l.r.control }))
                .text_size(px(dt::font::BODY_DESKTOP))
                .whitespace_nowrap()
                .focus_visible(move |s| s.shadow(ring(l)))
                .on_click(move |_, window, cx| on_choose(i, window, cx))
                .child(label.clone());
            if on {
                segment = segment
                    .bg(c(l.p.raised))
                    .border_1()
                    .border_color(c(l.p.border))
                    .shadow(shadow(l.p.foreground, 0.08, 1., 2.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(l.p.foreground));
            } else {
                segment = segment
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(l.p.muted_foreground));
            }
            segment
        }))
}

/// A filter chip: on or off.
pub fn chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    l: Look,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let fluent = l.skin == dt::Skin::Fluent;
    let (plate, ink) = match (on, fluent) {
        (true, true) => (l.p.primary, l.p.primary_foreground),
        (true, false) => (l.p.accent, l.p.accent_foreground),
        (false, true) => (l.p.control, l.p.muted_foreground),
        (false, false) => (l.p.secondary, l.p.muted_foreground),
    };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_toggled(super::toggled(on))
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .h(px(if fluent { 28. } else { 32. }))
        .px_3()
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(l.r.chip))
        .bg(c(plate))
        .when(fluent && !on, |el| {
            el.border_1().border_color(c(l.p.border))
        })
        .text_size(px(dt::font::BODY_DESKTOP))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(ink))
        .whitespace_nowrap()
        .hover(|s| s.opacity(0.85))
        .active(|s| s.opacity(0.7))
        .focus_visible(move |s| s.shadow(ring(l)))
        .on_click(on_click)
        .child(label)
}

/// A text field on the card surface: the component library's input in Songbird's field.
/// `label` is what a screen reader says for it.
#[must_use]
pub fn field(state: &Entity<InputState>, label: impl Into<SharedString>, l: Look) -> Div {
    div()
        .h(px(l.m.field_h))
        .flex()
        .items_center()
        .rounded(px(l.r.control))
        .bg(c(l.p.card))
        .border_1()
        .border_color(c(l.p.input))
        .text_size(px(dt::font::BODY_DESKTOP))
        .child(Input::new(state).appearance(false).aria_label(label.into()))
}

/// A field with its label over it and a help line under it; the help turns into the problem
/// when there is one.
#[must_use]
pub fn labelled_field(
    state: &Entity<InputState>,
    label: impl Into<SharedString>,
    help: Option<SharedString>,
    problem: Option<SharedString>,
    l: Look,
) -> Div {
    let label: SharedString = label.into();
    let (note, ink) = match (problem, help) {
        (Some(problem), _) => (Some(problem), l.p.destructive),
        (None, help) => (help, l.p.muted_foreground),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(dt::font::SMALL))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(l.p.muted_foreground))
                .child(label.clone()),
        )
        .child(field(state, label.clone(), l))
        .children(note.map(|note| {
            // Its own node, so a screen reader reads the hint and, above all, the problem.
            div()
                .id(SharedString::from(format!("{label} note")))
                .spoken(note.clone())
                .text_size(px(dt::font::SMALL))
                .line_height(px(18.))
                .text_color(c(ink))
                .child(note)
        }))
}

/// The search field: a magnifier and the input on a quiet capsule.
#[must_use]
pub fn search_field(state: &Entity<InputState>, label: impl Into<SharedString>, l: Look) -> Div {
    div()
        .h(px(l.m.field_h))
        .flex()
        .flex_1()
        .items_center()
        .pl_3()
        .gap_1()
        .rounded(px(l.r.search))
        .bg(c(l.p.secondary))
        .text_size(px(dt::font::BODY_DESKTOP))
        .child(icon(Icon::Search, 16., l.p.muted_foreground))
        .child(
            Input::new(state)
                .appearance(false)
                .cleanable(true)
                .aria_label(label.into()),
        )
}
