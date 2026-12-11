//! Buttons (NSH's `ui/button.rs`): the labelled button in five variants and three sizes, and
//! the icon button. Each is a real button to the keyboard and to a screen reader: focusable,
//! named, pressed with Space or Return.

use gpui_kit::{
    AnyView, App, ClickEvent, ElementId, FontWeight, RenderOnce, Role, SharedString, Window, div,
    prelude::*, px,
};
use songbird_design_tokens as dt;

use super::icon::Icon;
use super::look::{Look, Press, c, look};
use super::parts::{icon, ring, wash};

/// What a button is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Variant {
    /// The one main action of a screen.
    Primary,
    /// Any other action.
    #[default]
    Secondary,
    /// An action in running text or a header: no plate.
    Ghost,
    /// A quiet action with an outline.
    Outline,
    /// Deleting or leaving.
    Danger,
}

/// A button's size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Size {
    /// In a row or a header.
    Small,
    /// The usual.
    #[default]
    Medium,
    /// A flow's main action.
    Large,
}

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A labelled button.
pub struct Button {
    id: ElementId,
    label: SharedString,
    variant: Variant,
    size: Size,
    glyph: Option<Icon>,
    disabled: bool,
    full: bool,
    spoken: Option<SharedString>,
    on_click: Option<Click>,
}

/// A button `label`led, Secondary and Medium until said otherwise.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button {
        id: id.into(),
        label: label.into(),
        variant: Variant::default(),
        size: Size::default(),
        glyph: None,
        disabled: false,
        full: false,
        spoken: None,
        on_click: None,
    }
}

impl Button {
    /// The screen's main action.
    #[must_use]
    pub fn primary(mut self) -> Self {
        self.variant = Variant::Primary;
        self
    }

    /// No plate.
    #[must_use]
    pub fn ghost(mut self) -> Self {
        self.variant = Variant::Ghost;
        self
    }

    /// An outline.
    #[must_use]
    pub fn outline(mut self) -> Self {
        self.variant = Variant::Outline;
        self
    }

    /// Deleting or leaving.
    #[must_use]
    pub fn danger(mut self) -> Self {
        self.variant = Variant::Danger;
        self
    }

    /// The variant, when it is chosen at run time.
    #[must_use]
    pub fn variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }

    /// Small.
    #[must_use]
    pub fn small(mut self) -> Self {
        self.size = Size::Small;
        self
    }

    /// Large.
    #[must_use]
    pub fn large(mut self) -> Self {
        self.size = Size::Large;
        self
    }

    /// A glyph before the label.
    #[must_use]
    pub fn icon(mut self, glyph: Icon) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// Can't be pressed now.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// As wide as its parent.
    #[must_use]
    pub fn full(mut self) -> Self {
        self.full = true;
        self
    }

    /// What a screen reader says, when the label alone isn't enough.
    #[must_use]
    pub fn spoken(mut self, spoken: impl Into<SharedString>) -> Self {
        self.spoken = Some(spoken.into());
        self
    }

    /// What a press does.
    #[must_use]
    pub fn on_click(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(listener));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(window, cx);
        let (height, text_size, pad) = match self.size {
            Size::Small => (l.m.button_h.0, dt::font::SMALL, 12.),
            Size::Medium => (l.m.button_h.1, dt::font::BODY_DESKTOP, 16.),
            Size::Large => (l.m.button_h.2, dt::font::TITLE, 22.),
        };
        let radius = if self.variant == Variant::Primary && l.m.pill_primary {
            dt::RADIUS_FULL
        } else {
            l.r.button
        };
        let (fill, ink, border) = match self.variant {
            Variant::Primary => (Some(l.p.primary), l.p.primary_foreground, None),
            Variant::Secondary => (
                Some(l.p.control),
                l.p.secondary_foreground,
                (l.skin != dt::Skin::Adwaita).then(|| l.p.input.opacity(0.4)),
            ),
            Variant::Ghost => (None, l.p.primary, None),
            Variant::Outline => (None, l.p.primary, Some(l.p.border)),
            Variant::Danger => (Some(l.p.destructive), l.p.destructive_foreground, None),
        };
        let plain = matches!(self.variant, Variant::Ghost | Variant::Outline);
        let (fill, ink, border) = if self.disabled {
            (Some(l.p.muted), l.p.muted_foreground, Some(l.p.border))
        } else {
            (fill, ink, border)
        };
        let spoken = self.spoken.unwrap_or_else(|| self.label.clone());
        let mut el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(spoken)
            .h(px(height))
            .px(px(pad))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_2()
            .rounded(px(radius))
            .border_1()
            .border_color(border.map_or_else(|| wash(l.p.foreground, 0.), c))
            .text_size(px(text_size))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(ink))
            .whitespace_nowrap();
        if let Some(fill) = fill {
            el = el.bg(c(fill));
        }
        if self.full {
            el = el.w_full();
        }
        if let Some(glyph) = self.glyph {
            el = el.child(icon(glyph, text_size + 2., ink));
        }
        el = el.child(self.label);
        if self.disabled {
            return el.cursor_default();
        }
        let press = l.m.press;
        el = el
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .focus_visible(move |s| s.shadow(ring(l)))
            .hover(move |s| {
                if plain {
                    s.bg(c(l.p.accent))
                } else {
                    s.opacity(if press == Press::Fill { 0.9 } else { 0.92 })
                }
            })
            .active(move |s| match (press, plain) {
                (Press::Highlight, _) => s.opacity(0.7),
                (Press::Fill, true) => s.bg(c(l.p.muted)),
                (Press::Fill, false) => s.opacity(0.8),
            });
        if let Some(on_click) = self.on_click {
            el = el.on_click(on_click);
        }
        el
    }
}

super::component!(Button);

/// A button that is a glyph alone: 32 points square, named for screen readers and in a
/// tooltip.
pub struct IconButton {
    id: ElementId,
    glyph: Icon,
    label: SharedString,
    ink: Option<dt::Rgba>,
    size: f32,
    glyph_size: f32,
    disabled: bool,
    selected: bool,
    on_click: Option<Click>,
}

/// An icon button showing `glyph`, named `label`.
pub fn icon_btn(
    id: impl Into<ElementId>,
    glyph: Icon,
    label: impl Into<SharedString>,
) -> IconButton {
    IconButton {
        id: id.into(),
        glyph,
        label: label.into(),
        ink: None,
        size: 32.,
        glyph_size: 18.,
        disabled: false,
        selected: false,
        on_click: None,
    }
}

impl IconButton {
    /// The glyph's colour, when it isn't the text's.
    #[must_use]
    pub fn ink(mut self, ink: dt::Rgba) -> Self {
        self.ink = Some(ink);
        self
    }

    /// The button's side and its glyph's, when they aren't 32 and 18.
    #[must_use]
    pub fn sized(mut self, size: f32, glyph: f32) -> Self {
        self.size = size;
        self.glyph_size = glyph;
        self
    }

    /// Can't be pressed now.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// On (a toggle that is a glyph): tinted, and said as pressed.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// What a press does.
    #[must_use]
    pub fn on_click(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(listener));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(window, cx);
        let ink = self.ink.unwrap_or(if self.selected {
            l.p.primary
        } else {
            l.p.foreground
        });
        let label = self.label.clone();
        let mut el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.label)
            .size(px(self.size))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(l.r.icon_button))
            .child(icon(self.glyph, self.glyph_size, ink));
        if self.selected {
            el = el.bg(c(l.p.accent)).aria_toggled(super::toggled(true));
        }
        if self.disabled {
            return el.opacity(0.4);
        }
        let press = l.m.press;
        el = el
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .focus_visible(move |s| s.shadow(ring(l)))
            .hover(move |s| {
                s.bg(c(if press == Press::Fill {
                    l.p.muted
                } else {
                    l.p.accent
                }))
            })
            .active(move |s| match press {
                Press::Highlight => s.opacity(0.6),
                Press::Fill => s.bg(c(l.p.secondary)).opacity(0.85),
            })
            .tooltip(move |_, cx| hint(label.clone(), cx));
        if let Some(on_click) = self.on_click {
            el = el.on_click(on_click);
        }
        el
    }
}

super::component!(IconButton);

/// The tooltip of an icon-only control: its name, in the toast's inverted look.
struct Hint(SharedString);

impl Render for Hint {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        let l: Look = look(window, cx);
        div()
            .px_2()
            .py_1()
            .rounded(px(l.r.control))
            .bg(c(l.p.foreground))
            .text_color(c(l.p.background))
            .text_size(px(dt::font::CAPTION))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .child(self.0.clone())
    }
}

/// A tooltip saying `label`.
pub fn hint(label: impl Into<SharedString>, cx: &mut App) -> AnyView {
    let label = label.into();
    cx.new(|_| Hint(label)).into()
}
