//! Rows and the groups they sit in (NSH's `ui/parts.rs`): the settings lists, the pickers, the
//! info pages. A row that does something is a button to the keyboard and to a screen reader,
//! named by its title and its subtitle or value.

use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, FontWeight, RenderOnce, Role, SharedString,
    Stateful, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;

use super::controls::toggle_mark;
use super::icon::Icon;
use super::look::{Look, Press, c, look};
use super::parts::{icon, said, text, wash};

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// The inset of a separator under a plain row.
pub const INSET_PLAIN: f32 = 16.;
/// The inset under a row that starts with an icon tile.
pub const INSET_TILE: f32 = 58.;
/// The inset under a row that starts with a 36pt avatar.
pub const INSET_AVATAR: f32 = 64.;

/// What a row ends with.
enum Trailing {
    Nothing,
    Chevron,
    Value(SharedString),
    Switch(bool),
    Radio(bool),
    Check(bool),
    Custom(AnyElement),
}

/// A row: a title, and around it what the screen needs.
pub struct Row {
    id: ElementId,
    title: SharedString,
    subtitle: Option<SharedString>,
    lead: Option<AnyElement>,
    trailing: Trailing,
    danger: bool,
    disabled: bool,
    selected: bool,
    on_click: Option<Click>,
}

/// A row titled `title`.
pub fn row(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Row {
    Row {
        id: id.into(),
        title: title.into(),
        subtitle: None,
        lead: None,
        trailing: Trailing::Nothing,
        danger: false,
        disabled: false,
        selected: false,
        on_click: None,
    }
}

impl Row {
    /// A line under the title.
    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        let subtitle: SharedString = subtitle.into();
        self.subtitle = (!subtitle.is_empty()).then_some(subtitle);
        self
    }

    /// An icon tile before the title.
    #[must_use]
    pub fn tile(mut self, glyph: Icon) -> Self {
        self.lead = Some(Lead::Tile(glyph).into_any_element());
        self
    }

    /// Anything before the title (an avatar, a swatch).
    #[must_use]
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }

    /// A chevron at the end: the row opens a page.
    #[must_use]
    pub fn chevron(mut self) -> Self {
        self.trailing = Trailing::Chevron;
        self
    }

    /// The row's current value at the end, with a chevron when the row can be pressed.
    #[must_use]
    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.trailing = Trailing::Value(value.into());
        self
    }

    /// A switch at the end showing `on`; the row's press turns it.
    #[must_use]
    pub fn switch(mut self, on: bool) -> Self {
        self.trailing = Trailing::Switch(on);
        self
    }

    /// A radio mark at the end: one of several.
    #[must_use]
    pub fn radio(mut self, chosen: bool) -> Self {
        self.trailing = Trailing::Radio(chosen);
        self
    }

    /// A check at the end while `checked`: one of many.
    #[must_use]
    pub fn check(mut self, checked: bool) -> Self {
        self.trailing = Trailing::Check(checked);
        self
    }

    /// Anything at the end.
    #[must_use]
    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing = Trailing::Custom(trailing.into_any_element());
        self
    }

    /// Deleting or leaving: the title in the destructive colour.
    #[must_use]
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// Can't be pressed now.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The row whose page is open beside the list.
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

/// What a row starts with.
enum Lead {
    Tile(Icon),
}

impl RenderOnce for Lead {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(window, cx);
        let Lead::Tile(glyph) = self;
        icon_tile(glyph, l)
    }
}

super::component!(Lead);

/// A row's leading glyph: on a tinted square on macOS, bare elsewhere.
#[must_use]
pub fn icon_tile(glyph: Icon, l: Look) -> Div {
    let tile = div()
        .size(px(30.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center();
    if l.m.icon_tile {
        tile.rounded(px(l.r.small)).bg(c(l.p.accent)).child(icon(
            glyph,
            l.m.tile_glyph,
            l.p.primary,
        ))
    } else {
        tile.child(icon(glyph, l.m.tile_glyph, l.p.foreground))
    }
}

impl RenderOnce for Row {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(window, cx);
        let pressable = self.on_click.is_some() && !self.disabled;
        let title_ink = if self.danger {
            l.p.destructive
        } else {
            l.p.foreground
        };
        let mut spoken = self.title.to_string();
        if let Some(subtitle) = &self.subtitle {
            spoken.push_str(", ");
            spoken.push_str(subtitle);
        }
        let (role, state): (Role, Option<bool>) = match &self.trailing {
            Trailing::Switch(on) => (Role::Switch, Some(*on)),
            Trailing::Radio(on) => (Role::RadioButton, Some(*on)),
            Trailing::Check(on) => (Role::CheckBox, Some(*on)),
            Trailing::Value(value) => {
                spoken.push_str(", ");
                spoken.push_str(value);
                // A value that can't be changed here is read, not offered as a button.
                (if pressable { Role::Button } else { Role::Label }, None)
            }
            _ => (if pressable { Role::Button } else { Role::Label }, None),
        };
        let trailing = match self.trailing {
            Trailing::Nothing => None,
            Trailing::Chevron => Some(
                div()
                    .mr(px(-4.))
                    .child(icon(Icon::ChevronRight, 18., l.p.muted_foreground))
                    .into_any_element(),
            ),
            Trailing::Value(value) => Some(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        text(value, dt::font::BODY_DESKTOP, 20., l.p.muted_foreground)
                            .whitespace_nowrap(),
                    )
                    .when(pressable, |el| {
                        el.child(icon(Icon::ChevronRight, 16., l.p.muted_foreground))
                    })
                    .into_any_element(),
            ),
            Trailing::Switch(on) => Some(toggle_mark(on, self.disabled, l).into_any_element()),
            Trailing::Radio(on) => Some(radio_mark(on, l).into_any_element()),
            Trailing::Check(on) => {
                on.then(|| icon(Icon::Check, 18., l.p.primary).into_any_element())
            }
            Trailing::Custom(el) => Some(el),
        };
        let spoken = SharedString::from(spoken);
        let mut el = div()
            .id(self.id)
            .role(role)
            .aria_label(spoken.clone())
            .when(role == Role::Label, |el| el.aria_value(spoken))
            .relative()
            .min_h(px(l.m.row_h))
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_2();
        if let Some(on) = state {
            el = el.aria_toggled(super::toggled(on));
        }
        if self.selected {
            // The open page's row: a wash and a bar, so it reads without colour alone.
            el = el.bg(c(l.p.sidebar_accent)).child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(8.))
                    .bottom(px(8.))
                    .w(px(3.))
                    .rounded_full()
                    .bg(c(l.p.primary)),
            );
        }
        el = el.children(self.lead).child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    text(self.title, dt::font::BODY_DESKTOP, 20., title_ink)
                        .when(self.disabled, |t| t.opacity(0.45)),
                )
                .children(
                    self.subtitle
                        .map(|s| text(s, dt::font::SMALL, 18., l.p.muted_foreground)),
                ),
        );
        el = el.children(trailing);
        if !pressable {
            return el;
        }
        let press = l.m.press;
        el = el
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .focus_visible(move |s| s.bg(c(l.p.accent)))
            .hover(move |s| match press {
                Press::Highlight => s.bg(c(l.p.muted)),
                Press::Fill => s.bg(wash(l.p.foreground, 0.05)),
            })
            .active(move |s| match press {
                Press::Highlight => s.bg(wash(l.p.foreground, 0.10)),
                Press::Fill => s.bg(wash(l.p.foreground, 0.03)),
            });
        if let Some(on_click) = self.on_click {
            el = el.on_click(on_click);
        }
        el
    }
}

super::component!(Row);

/// A radio's mark: a ring, filled with a check when chosen.
#[must_use]
pub fn radio_mark(chosen: bool, l: Look) -> Div {
    let mark = div()
        .size(px(22.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full();
    if chosen {
        mark.bg(c(l.p.primary))
            .child(icon(Icon::Check, 14., l.p.primary_foreground))
    } else {
        mark.border_2().border_color(c(l.p.input))
    }
}

/// A group of rows on one plate, a hairline between each two, starting `inset` points in
/// (full width where the skin draws them so).
pub fn group(rows: impl IntoIterator<Item = AnyElement>, inset: f32, l: Look) -> Div {
    let inset = if l.m.full_separators { 0. } else { inset };
    let mut plate = div()
        .mx_4()
        .flex()
        .flex_col()
        .rounded(px(l.r.card))
        .bg(c(l.p.card))
        .overflow_hidden();
    if l.m.card_stroke {
        plate = plate.border_1().border_color(c(l.p.border));
    }
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 {
            plate = plate.child(div().h(px(1.)).ml(px(inset)).bg(c(l.p.border)));
        }
        plate = plate.child(row);
    }
    plate
}

/// The title over a group: a heading for screen readers.
#[must_use]
pub fn section_title(title: impl Into<SharedString>, l: Look) -> Stateful<Div> {
    let title: SharedString = title.into();
    let shown: SharedString = if l.m.section_upper {
        title.to_uppercase().into()
    } else {
        title.clone()
    };
    let (size, weight) = l.m.section_title;
    div()
        .id(SharedString::from(format!("section-{title}")))
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(title)
        .px_4()
        .pt_5()
        .pb_2()
        .text_size(px(size))
        .line_height(px(size + 5.))
        .font_weight(FontWeight(weight))
        .text_color(c(if l.m.section_upper {
            l.p.muted_foreground
        } else {
            l.p.foreground
        }))
        .child(shown)
}

/// The note under a group.
#[must_use]
pub fn footnote(note: impl Into<SharedString>, l: Look) -> Stateful<Div> {
    said(note, dt::font::SMALL, 18., l.p.muted_foreground)
        .mx_4()
        .mt_2()
}
