//! What the You pages share: a read-only fact, a choice pill, the copy to the clipboard, a
//! page still loading and one that couldn't load.

use gpui_kit::{
    AnyElement, App, ClickEvent, ClipboardItem, Div, ElementId, FontWeight, Role, SharedString,
    Stateful, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;

use crate::design::{Icon, Look, button, c, icon, muted, ring, spinner, text, toast};

/// Puts `words` on the clipboard and says `told`.
pub fn copy(words: impl Into<String>, told: &'static str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(words.into()));
    toast::show(told, cx);
}

/// The first eight hex digits of an id, in two groups: enough to tell two apart by eye.
#[must_use]
pub fn short_id(id: &[u8; 16]) -> String {
    let hex: String = id.iter().take(4).map(|b| format!("{b:02X}")).collect();
    format!("{} {}", &hex[..4], &hex[4..])
}

/// A row that only tells: its title, and what it is at the end. A label to a screen reader.
#[must_use]
pub fn fact(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    value: impl Into<SharedString>,
    l: Look,
) -> AnyElement {
    let (title, value): (SharedString, SharedString) = (title.into(), value.into());
    div()
        .id(id)
        .role(Role::Label)
        .aria_label(SharedString::from(format!("{title}, {value}")))
        .min_h(px(l.m.row_h))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x_3()
        .px_4()
        .py_2()
        .child(text(title, dt::font::BODY_DESKTOP, 20., l.p.foreground))
        .child(text(value, dt::font::BODY_DESKTOP, 20., l.p.muted_foreground).min_w_0())
        .into_any_element()
}

/// One of a few choices, with a mark before its name: a radio button to a screen reader.
pub fn pill(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    mark: Option<AnyElement>,
    on: bool,
    l: Look,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let (plate, ink) = if on {
        (l.p.accent, l.p.accent_foreground)
    } else {
        (l.p.secondary, l.p.muted_foreground)
    };
    div()
        .id(id)
        .role(Role::RadioButton)
        .aria_label(label.clone())
        .aria_toggled(crate::design::toggled(on))
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .h(px(30.))
        .px(px(10.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .rounded(px(l.r.chip))
        .bg(c(plate))
        .border_1()
        .border_color(c(if on { l.p.primary } else { plate }))
        .text_size(px(dt::font::SMALL))
        .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
        .text_color(c(ink))
        .whitespace_nowrap()
        .hover(|s| s.opacity(0.85))
        .focus_visible(move |s| s.shadow(ring(l)))
        .on_click(on_click)
        .children(mark)
        .child(label)
}

/// A dot in `color`, filled, or a ring when `hollow`: the mark of a presence.
#[must_use]
pub fn dot(color: dt::Rgba, hollow: bool) -> AnyElement {
    let dot = div().size(px(9.)).flex_none().rounded_full();
    if hollow {
        dot.border_2().border_color(c(color)).into_any_element()
    } else {
        dot.bg(c(color)).into_any_element()
    }
}

/// A page whose facts are on their way.
#[must_use]
pub fn loading(l: Look, reduced: bool) -> Div {
    div()
        .py_10()
        .flex()
        .justify_center()
        .child(spinner(22., l, reduced))
}

/// A page whose facts couldn't be fetched: why, and a way to ask again.
pub fn failed(
    id: impl Into<ElementId>,
    heading: impl Into<SharedString>,
    why: impl Into<SharedString>,
    l: Look,
    retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .py_10()
        .px_6()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .child(icon(Icon::WifiOff, 28., l.p.muted_foreground))
        .child(crate::design::title(heading, l))
        .child(muted(why, l).text_center())
        .child(div().mt_2().child(button(id, "Try again").outline().on_click(retry)))
}

/// A line with a glyph before it: one thing among a list of things said.
#[must_use]
pub fn point(glyph: Icon, ink: dt::Rgba, words: impl Into<SharedString>, l: Look) -> AnyElement {
    let words: SharedString = words.into();
    div()
        .id(words.clone())
        .role(Role::Label)
        .aria_label(words.clone())
        .flex()
        .items_start()
        .gap_3()
        .px_4()
        .py(px(10.))
        .child(div().pt(px(2.)).child(icon(glyph, 16., ink)))
        .child(text(words, dt::font::BODY_DESKTOP, 20., l.p.foreground).flex_1().min_w_0())
        .into_any_element()
}
