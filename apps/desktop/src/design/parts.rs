//! The pieces every screen is built from: glyphs, text, the floating panes and capsules,
//! separators, banners, empty states. Measures are NSH's (its `src/ui/parts.rs` and
//! `floating.rs`, in git history at `a8fd6c6`); colours and radii come from [`Look`].

use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, BoxShadow, Div, FontWeight, Hsla, Rgba, Role,
    SharedString, Stateful, Svg, div, point, prelude::*, px, svg,
};
use songbird_design_tokens as dt;

use super::icon::Icon;
use super::look::{Look, c, h};

/// The window's margin around the panes.
pub const MARGIN: f32 = 12.;
/// The gap between panes.
pub const GAP: f32 = 10.;
/// The list pane's width.
pub const LIST_W: f32 = 340.;
/// The info pane's width.
pub const INFO_W: f32 = 320.;
/// The least width the conversation keeps beside an info pane.
pub const CONVERSATION_MIN_W: f32 = 400.;
/// A capsule's inset from its pane's edges.
pub const CAPSULE_INSET: f32 = 8.;
/// The width from which the window shows panes side by side.
pub const WIDE: f32 = 760.;
/// The widest a page's content grows in the conversation pane.
pub const CONTENT_MAX_W: f32 = 760.;

/// Whether the info pane fits beside the conversation in a window `width` wide.
#[must_use]
pub fn info_fits(width: f32) -> bool {
    width >= 2. * MARGIN + LIST_W + 2. * GAP + INFO_W + CONVERSATION_MIN_W
}

/// A glyph, drawn in `color` at `size` points. Decorative: the control that holds it carries
/// the name a screen reader says.
#[must_use]
pub fn icon(glyph: Icon, size: f32, color: dt::Rgba) -> Svg {
    svg()
        .path(glyph.path())
        .size(px(size))
        .flex_none()
        .text_color(c(color))
}

/// Text at `size` points on a line `line` points high.
#[must_use]
pub fn text(content: impl Into<SharedString>, size: f32, line: f32, color: dt::Rgba) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(line))
        .text_color(c(color))
        .child(content.into())
}

/// Text a screen reader reads by itself: a label node saying `content`. Use it for text that
/// stands alone on a page; text inside a named control (a row, a button) is drawn with
/// [`text`], or it would be said twice.
#[must_use]
pub fn said(
    content: impl Into<SharedString>,
    size: f32,
    line: f32,
    color: dt::Rgba,
) -> Stateful<Div> {
    let content: SharedString = content.into();
    div()
        .id(content.clone())
        .spoken(content.clone())
        .text_size(px(size))
        .line_height(px(line))
        .text_color(c(color))
        .child(content)
}

/// Marks an element as text a screen reader reads by itself, saying `words`. AccessKit's
/// Linux adapter names a label by its value and macOS by its label, so both are set.
pub trait Spoken: StatefulInteractiveElement {
    /// A label node saying `words`, on every system.
    #[must_use]
    fn spoken(self, words: impl Into<SharedString>) -> Self {
        let words = words.into();
        self.role(Role::Label)
            .aria_label(words.clone())
            .aria_value(words)
    }
}

impl<T: StatefulInteractiveElement> Spoken for T {}

/// Body text: 14 on a 20pt line.
#[must_use]
pub fn body(content: impl Into<SharedString>, l: Look) -> Stateful<Div> {
    said(content, dt::font::BODY_DESKTOP, 20., l.p.foreground)
}

/// Secondary text: 14 on a 20pt line, muted.
#[must_use]
pub fn muted(content: impl Into<SharedString>, l: Look) -> Stateful<Div> {
    said(content, dt::font::BODY_DESKTOP, 20., l.p.muted_foreground)
}

/// Small secondary text: 13 on an 18pt line, muted (subtitles, footnotes).
#[must_use]
pub fn small(content: impl Into<SharedString>, l: Look) -> Stateful<Div> {
    said(content, dt::font::SMALL, 18., l.p.muted_foreground)
}

/// A caption: 12 on a 16pt line, muted.
#[must_use]
pub fn caption(content: impl Into<SharedString>, l: Look) -> Stateful<Div> {
    said(content, dt::font::CAPTION, 16., l.p.muted_foreground)
}

/// A flow's title: 28 bold on a 34pt line. A level-1 heading for screen readers.
#[must_use]
pub fn heading(content: impl Into<SharedString>, l: Look) -> Stateful<Div> {
    let content: SharedString = content.into();
    div()
        .id(SharedString::from(format!("heading-{content}")))
        .role(Role::Heading)
        .aria_level(1)
        .aria_label(content.clone())
        .text_size(px(dt::font::DISPLAY))
        .line_height(px(34.))
        .font_weight(FontWeight::BOLD)
        .text_color(c(l.p.foreground))
        .child(content)
}

/// A title: 17 semibold on a 22pt line.
#[must_use]
pub fn title(content: impl Into<SharedString>, l: Look) -> Stateful<Div> {
    said(content, dt::font::TITLE, 22., l.p.foreground).font_weight(FontWeight::SEMIBOLD)
}

/// A soft shadow under a floating surface, in `ink` at `opacity`.
#[must_use]
pub fn shadow(ink: dt::Rgba, opacity: f32, y: f32, blur: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: h(ink.opacity(opacity)),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }]
}

/// The ring a control shows when the keyboard reaches it: 2pt, in the ring colour.
#[must_use]
pub fn ring(l: Look) -> Vec<BoxShadow> {
    ring_in(l.p.ring)
}

/// A 2pt focus ring in `color` (the call screen's is the call's ink).
#[must_use]
pub fn ring_in(color: dt::Rgba) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: h(color),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
        inset: false,
    }]
}

/// A hairline in the border colour, across its parent.
#[must_use]
pub fn hairline(l: Look) -> Div {
    div().h(px(1.)).w_full().flex_none().bg(c(l.p.border))
}

/// A floating pane: the surface a list, a conversation or the info page sits on (SH-6).
#[must_use]
pub fn pane(l: Look) -> Div {
    let pane = div()
        .bg(c(l.p.pane))
        .rounded(px(l.r.pane))
        .border_1()
        .border_color(c(l.p.pane_border))
        .overflow_hidden();
    if l.m.soft_shadow {
        pane.shadow(shadow(l.p.foreground, 0.05, 1., 3.))
    } else {
        pane
    }
}

/// A floating capsule: a header's actions, the composer (NSH's `floating.rs`).
#[must_use]
pub fn capsule(l: Look) -> Div {
    let capsule = div()
        .h(px(l.m.capsule_h))
        .rounded_full()
        .border_1()
        .border_color(c(l.p.capsule_border))
        .bg(c(l.p.capsule));
    if l.m.soft_shadow {
        capsule.shadow(shadow(l.p.foreground, 0.06, 1., 3.))
    } else {
        capsule
    }
}

/// The surface of a menu, a popover or a centred sheet.
#[must_use]
pub fn popup(l: Look, radius: f32) -> Div {
    div()
        .bg(c(l.p.popover))
        .rounded(px(radius))
        .border_1()
        .border_color(c(l.p.border))
        .shadow(shadow(l.p.foreground, 0.16, 8., 24.))
}

/// What a banner is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Something to know.
    Info,
    /// Something about encryption or safety.
    Secure,
    /// Something to mind.
    Warning,
    /// Something wrong.
    Danger,
}

/// A banner: a glyph and a sentence on a tinted plate. The glyph and the words carry the
/// meaning; the tint only supports them (CO-10).
#[must_use]
pub fn banner(tone: Tone, glyph: Icon, message: impl Into<SharedString>, l: Look) -> Stateful<Div> {
    let message: SharedString = message.into();
    let (plate, ink) = match tone {
        Tone::Info => (l.p.info_bg, l.p.link),
        Tone::Secure => (l.p.info_bg, l.p.primary),
        Tone::Warning => (l.p.warning_bg, l.p.warning),
        Tone::Danger => (l.p.danger_bg, l.p.destructive),
    };
    div()
        .id(message.clone())
        .spoken(message.clone())
        .flex()
        .items_start()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(l.r.control))
        .bg(c(plate))
        .child(div().pt(px(1.)).child(icon(glyph, 16., ink)))
        .child(
            text(message, dt::font::SMALL, 18., l.p.foreground)
                .flex_1()
                .min_w_0(),
        )
}

/// The state of a pane with nothing chosen, or a list with nothing in it (SH-7): a glyph in
/// a tinted circle, a title, a sentence, and an action when there is one.
#[must_use]
pub fn empty_state(
    glyph: Icon,
    heading: impl Into<SharedString>,
    sentence: impl Into<SharedString>,
    action: Option<AnyElement>,
    l: Look,
) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px_8()
        .py_10()
        .child(
            div()
                .size(px(64.))
                .rounded_full()
                .bg(c(l.p.accent))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(glyph, 28., l.p.primary)),
        )
        .child(title(heading, l).mt_4().text_center())
        .child(muted(sentence, l).mt(px(6.)).max_w(px(320.)).text_center())
        .children(action.map(|a| div().mt_6().child(a)))
}

/// The glyph a flow opens with: 32 in a 72pt tinted circle.
#[must_use]
pub fn hero_icon(glyph: Icon, l: Look) -> Div {
    div()
        .size(px(72.))
        .flex_none()
        .rounded_full()
        .bg(c(l.p.accent))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(glyph, 32., l.p.primary))
}

/// Work going on: an arc turning once every 900 ms. Still when the person asked for less
/// motion; the label says "Loading" either way.
#[must_use]
pub fn spinner(size: f32, l: Look, reduced_motion: bool) -> AnyElement {
    let arc = svg()
        .path(super::assets::SPINNER)
        .size(px(size))
        .flex_none()
        .text_color(c(l.p.muted_foreground));
    let spinner = div()
        .id("spinner")
        .role(Role::ProgressIndicator)
        .aria_label("Loading")
        .size(px(size))
        .flex_none();
    if reduced_motion {
        spinner.child(arc).into_any_element()
    } else {
        spinner
            .child(arc.with_animation(
                "turn",
                Animation::new(Duration::from_millis(900)).repeat(),
                |svg, t| {
                    svg.with_transformation(gpui_kit::Transformation::rotate(gpui_kit::percentage(
                        t,
                    )))
                },
            ))
            .into_any_element()
    }
}

/// A plate for one thing among others (a card): the group's surface with padding.
#[must_use]
pub fn card(l: Look) -> Div {
    let card = div().rounded(px(l.r.card)).bg(c(l.p.card)).p_4();
    if l.m.card_stroke {
        card.border_1().border_color(c(l.p.border))
    } else {
        card
    }
}

/// A small label on a plate (a role, a kind): 11 semibold.
#[must_use]
pub fn tag(label: impl Into<SharedString>, l: Look) -> Div {
    div()
        .px(px(6.))
        .py(px(2.))
        .rounded(px(l.r.small))
        .bg(c(l.p.secondary))
        .text_size(px(11.))
        .line_height(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(l.p.secondary_foreground))
        .child(label.into())
}

/// The count of unread messages: the number itself on a capsule, never a dot alone. A muted
/// chat's is grey. It is drawn only: the control it sits on says the count in its own name, so
/// a screen reader hears it once.
#[must_use]
pub fn unread_badge(count: u32, quiet: bool, l: Look) -> Div {
    let shown: SharedString = if count > 999 {
        "999+".into()
    } else {
        count.to_string().into()
    };
    let (plate, ink) = if quiet {
        (l.p.muted_foreground, l.p.background)
    } else {
        (l.p.primary, l.p.primary_foreground)
    };
    div()
        .min_w(px(20.))
        .h(px(20.))
        .px(px(6.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(c(plate))
        .text_size(px(dt::font::CAPTION))
        .font_weight(FontWeight::BOLD)
        .text_color(c(ink))
        .child(shown)
}

/// A key as the keyboard prints it: one cap per key (DT-3).
#[must_use]
pub fn key_caps(keys: &str, l: Look) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .children(key_parts(keys).into_iter().map(|key| {
            div()
                .h(px(22.))
                .min_w(px(22.))
                .px(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(l.r.small))
                .bg(c(l.p.secondary))
                .border_1()
                .border_color(c(l.p.border))
                .text_size(px(if key.chars().count() == 1 && !key.is_ascii() {
                    16.
                } else {
                    dt::font::CAPTION
                }))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(l.p.foreground))
                .child(SharedString::from(key))
        }))
}

/// The caps of a key combination written NSH's way ("mod+shift+u"): symbols on macOS, words
/// elsewhere.
#[must_use]
pub fn key_parts(keys: &str) -> Vec<String> {
    let mac = cfg!(target_os = "macos");
    let mut parts: Vec<String> = keys
        .split('+')
        .map(|key| match (key, mac) {
            ("mod", true) => "⌘".to_owned(),
            ("mod" | "ctrl", false) => "Ctrl".to_owned(),
            ("ctrl", true) => "⌃".to_owned(),
            ("shift", true) => "⇧".to_owned(),
            ("shift", false) => "Shift".to_owned(),
            ("alt", true) => "⌥".to_owned(),
            ("alt", false) => "Alt".to_owned(),
            ("tab", true) => "⇥".to_owned(),
            ("tab", false) => "Tab".to_owned(),
            ("enter", true) => "↩".to_owned(),
            ("enter", false) => "Enter".to_owned(),
            ("escape", true) => "esc".to_owned(),
            ("escape", false) => "Esc".to_owned(),
            ("up", _) => "↑".to_owned(),
            ("down", _) => "↓".to_owned(),
            (other, _) => other.to_uppercase(),
        })
        .collect();
    // macOS writes the modifiers in its own order: ⌃ ⌥ ⇧ ⌘, then the key.
    if mac {
        let rank = |k: &String| match k.as_str() {
            "⌃" => 0,
            "⌥" => 1,
            "⇧" => 2,
            "⌘" => 3,
            _ => 4,
        };
        parts.sort_by_key(rank);
    }
    parts
}

/// A key combination as a screen reader says it and a menu prints it.
#[must_use]
pub fn key_label(keys: &str) -> String {
    let parts = key_parts(keys);
    if cfg!(target_os = "macos") {
        parts.concat()
    } else {
        parts.join("+")
    }
}

/// A colour with its opacity scaled, for washes over a surface.
#[must_use]
pub fn wash(color: dt::Rgba, opacity: f32) -> Rgba {
    c(color.opacity(opacity))
}

/// A colour as the component library takes it.
#[must_use]
pub fn hsla(color: dt::Rgba) -> Hsla {
    h(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_info_pane_fits_from_1104() {
        assert!(!info_fits(1103.));
        assert!(info_fits(1104.));
    }

    #[test]
    fn keys_read_as_the_platform_writes_them() {
        if cfg!(target_os = "macos") {
            assert_eq!(key_label("mod+shift+u"), "⇧⌘U");
            assert_eq!(key_label("ctrl+shift+tab"), "⌃⇧⇥");
        } else {
            assert_eq!(key_label("mod+shift+u"), "Ctrl+Shift+U");
            assert_eq!(key_label("ctrl+tab"), "Ctrl+Tab");
        }
    }
}
