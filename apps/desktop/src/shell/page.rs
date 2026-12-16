//! The frame of a page (NSH's `ui/controls.rs` headers): a pushed page's header with Back and
//! its title, a destination's header in the list pane, and the scrolling body.

use gpui_kit::{
    AnyElement, App, Div, FontWeight, Role, SharedString, Stateful, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;

use super::nav;
use crate::design::{
    CAPSULE_INSET, CONTENT_MAX_W, Icon, Look, c, capsule, hairline, icon_btn, look,
};

/// The header of a pushed page: Back (or, for the page in the info pane, Close), the title as
/// a level-1 heading, then the page's actions.
pub fn header(
    key: impl Into<SharedString>,
    title: impl Into<SharedString>,
    actions: Vec<AnyElement>,
    window: &Window,
    cx: &mut App,
) -> Div {
    let l = look(window, cx);
    let key: SharedString = key.into();
    let title: SharedString = title.into();
    let in_info = nav::state(cx)
        .read(cx)
        .info
        .as_ref()
        .is_some_and(|p| p.key == key)
        && crate::design::info_fits(f32::from(window.viewport_size().width));
    let leave = if in_info {
        icon_btn("page-close", Icon::Close, "Close info").on_click(|_, _, cx| nav::close_info(cx))
    } else {
        icon_btn(
            "page-back",
            if l.m.back_arrow {
                Icon::ArrowLeft
            } else {
                Icon::Back
            },
            "Back",
        )
        .on_click(move |_, _, cx| leave_page(&key, cx))
    };
    let centred = l.m.centred_titles;
    let bar = div()
        .h(px(l.m.header_h))
        .flex()
        .flex_none()
        .items_center()
        .px_2()
        .gap_2()
        .child(leave)
        .child(
            div()
                .id("page-title")
                .role(Role::Heading)
                .aria_level(1)
                .aria_label(title.clone())
                .flex_1()
                .min_w_0()
                .truncate()
                .when(centred, gpui_kit::Styled::text_center)
                .text_size(px(l.m.page_title.0))
                .font_weight(FontWeight(l.m.page_title.1))
                .text_color(c(l.p.foreground))
                .child(title),
        )
        .children(actions);
    if l.skin == dt::Skin::Fluent {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(bar)
            .child(hairline(l))
    } else {
        bar
    }
}

/// Leaves the page `key`: closes the info page when that is what it is, else goes back.
fn leave_page(key: &SharedString, cx: &mut App) {
    let is_info = nav::state(cx)
        .read(cx)
        .info
        .as_ref()
        .is_some_and(|p| &p.key == key);
    let on_stack = nav::state(cx).read(cx).has(key);
    if is_info && !on_stack {
        nav::close_info(cx);
    } else {
        nav::pop(cx);
    }
}

/// A whole pushed page: its header over a scrolling body, the body's content at most 760
/// points wide and centred.
pub fn page(
    key: impl Into<SharedString>,
    title: impl Into<SharedString>,
    actions: Vec<AnyElement>,
    body: impl IntoElement,
    window: &Window,
    cx: &mut App,
) -> Div {
    let key: SharedString = key.into();
    let l = look(window, cx);
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(c(l.p.pane))
        .child(header(key.clone(), title, actions, window, cx))
        .child(scroll(key, body))
}

/// The scrolling body of a page: its content at most 760 points wide, centred, with room
/// under the last group.
pub fn scroll(key: impl Into<SharedString>, body: impl IntoElement) -> Stateful<Div> {
    let key: SharedString = key.into();
    div()
        .id(SharedString::from(format!("{key}-scroll")))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .child(
            div()
                .w_full()
                .max_w(px(CONTENT_MAX_W))
                .mx_auto()
                .pb_6()
                .flex()
                .flex_col()
                .child(body),
        )
}

/// The header of a destination in the list pane: its title at 20 semibold and its actions on
/// a capsule.
#[must_use]
pub fn list_header(title: impl Into<SharedString>, actions: Vec<AnyElement>, l: Look) -> Div {
    let title: SharedString = title.into();
    let mut bar = div()
        .pt(px(CAPSULE_INSET))
        .h(px(CAPSULE_INSET + l.m.capsule_h))
        .flex()
        .flex_none()
        .items_center()
        .pl_4()
        .pr_2()
        .gap_2()
        .child(
            div()
                .id("list-title")
                .role(Role::Heading)
                .aria_level(1)
                .aria_label(title.clone())
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(dt::font::HEADING))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(l.p.foreground))
                .child(title),
        );
    if !actions.is_empty() {
        bar = bar.child(
            capsule(l)
                .flex()
                .items_center()
                .px(px(6.))
                .gap_1()
                .children(actions),
        );
    }
    bar
}
