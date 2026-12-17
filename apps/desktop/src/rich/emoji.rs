//! The emoji picker (D-0347, D-0349), on every system, over the core's one list of emoji
//! (names and search words in the system's language and English, accents ignored):
//!
//! - For the **composer**, a sheet: search, group tabs, the grid, then a preview of the emoji
//!   under the pointer, the skin tones and, on macOS, a link to the Character Viewer.
//! - For a **reaction** (a message's **+**), a popover as on the phones: search with a skin-tone
//!   button at the top, then the grid.
//!
//! Both show **Frequently used** first (the core counts reactions and sent texts), then the
//! nine groups, each with a header that stays at the top while its emoji scroll; nothing is
//! hidden. The device's **skin tone** (the core's) applies to every emoji that takes one, and
//! **right-clicking** such an emoji offers its six tones for that one pick.
//! **Keyboard first:** Tab goes search → grid → tones → groups (Shift+Tab back); arrows move in
//! each; Enter picks; Esc closes. A ring shows where the keyboard is.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, FontWeight,
    KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, Role, ScrollStrategy, SharedString,
    UniformListScrollHandle, Window, canvas, div, point, prelude::*, px, uniform_list,
};
use songbird_design_tokens as dt;
use songbird_session::emoji::catalogue::{Entry, Group, MOST_FOUND, Tone, with_tone};
use songbird_session::{PackKind, ReactionItem};

use super::emoji_prefs::{self, TONES, entries, entry_of, state, swatch, tone_name};
use super::store::store;
use crate::core::model::send;
use crate::design::{
    Icon, Look, button, c, empty_state, icon, look, overlay, ring, search_field, text, wash,
};

/// The sheet's width, the height of what scrolls in it, and its emoji in a row.
const SHEET_W: f32 = 424.;
const SHEET_BODY_H: f32 = 320.;
const SHEET_COLUMNS: usize = 9;
/// The popover's width, the height of what scrolls in it, and its emoji in a row.
const POPOVER_W: f32 = 352.;
const POPOVER_BODY_H: f32 = 288.;
const POPOVER_COLUMNS: usize = 8;
/// An emoji's cell, and a header's row (the list's rows are all this tall).
const CELL: f32 = 40.;
/// The strip of one emoji's six tones.
const TONE_CELL: f32 = 36.;

/// Whether the system has an emoji panel the app can open.
#[must_use]
pub const fn system_panel() -> bool {
    cfg!(target_os = "macos")
}

/// What picking an emoji does.
#[derive(Debug, Clone)]
pub enum Purpose {
    /// Puts it where the composer's caret is.
    Insert { chat: [u8; 16] },
    /// Reacts to a message with it; picking this account's reaction again takes it back.
    React {
        chat: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
        mine: Option<ReactionItem>,
    },
}

impl Purpose {
    /// How the picker shows for it.
    const fn shape(&self) -> Shape {
        match self {
            Self::Insert { .. } => Shape::Sheet,
            Self::React { .. } => Shape::Popover,
        }
    }
}

/// How the picker shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// A sheet with a footer (the composer's).
    Sheet,
    /// A popover by the pointer, its tones behind a button (a reaction's).
    Popover,
}

impl Shape {
    const fn columns(self) -> usize {
        match self {
            Self::Sheet => SHEET_COLUMNS,
            Self::Popover => POPOVER_COLUMNS,
        }
    }

    const fn width(self) -> f32 {
        match self {
            Self::Sheet => SHEET_W,
            Self::Popover => POPOVER_W,
        }
    }

    const fn body_h(self) -> f32 {
        match self {
            Self::Sheet => SHEET_BODY_H,
            Self::Popover => POPOVER_BODY_H,
        }
    }
}

/// An installed emoticon (D-0347), offered as a reaction (D-0350).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Emoticon {
    pub pack: [u8; 16],
    pub object: u32,
    /// Its shortcodes, as `:name:`.
    pub shortcodes: Vec<String>,
}

impl Emoticon {
    /// Every installed Emoticons pack's items, in the tray's order.
    fn installed(cx: &mut App) -> Vec<Self> {
        super::stickers::shelf::shelf(cx)
            .read(cx)
            .now()
            .packs
            .iter()
            .filter(|p| p.kind == PackKind::Emoticons)
            .flat_map(|p| {
                p.items.iter().map(|i| Self {
                    pack: p.id,
                    object: i.object,
                    shortcodes: i.shortcodes.clone(),
                })
            })
            .collect()
    }

    /// How well it matches `query` (folded, without colons): 0 when a shortcode starts with
    /// it, 1 when one holds it, `None` otherwise.
    fn rank(&self, query: &str) -> Option<u8> {
        let codes = self
            .shortcodes
            .iter()
            .map(|c| c.trim_matches(':').to_lowercase());
        let mut best = None;
        for code in codes {
            if code.starts_with(query) {
                return Some(0);
            }
            if code.contains(query) {
                best = Some(1);
            }
        }
        best
    }

    fn item(&self) -> Item {
        let code = self.shortcodes.first().cloned().unwrap_or_default();
        Item {
            glyph: code.clone(),
            base: code.clone(),
            name: code,
            shortcode: None,
            tones: false,
            emoticon: Some((self.pack, self.object)),
        }
    }
}

/// One emoji in the grid.
#[derive(Debug, Clone)]
struct Item {
    /// As shown: in the device's tone where it takes one.
    glyph: String,
    /// In the default tone, as the list has it.
    base: String,
    name: String,
    shortcode: Option<String>,
    /// It takes a skin tone.
    tones: bool,
    /// An installed emoticon (pack, object): drawn as its picture; `glyph` is its shortcode.
    emoticon: Option<([u8; 16], u32)>,
}

impl Item {
    fn of(e: &Entry, tone: Tone) -> Self {
        Self {
            glyph: if e.tones {
                with_tone(e.emoji, tone)
            } else {
                e.emoji.to_owned()
            },
            base: e.emoji.to_owned(),
            name: capitalised(&e.name),
            shortcode: shortcode(e.emoji),
            tones: e.tones,
            emoticon: None,
        }
    }

    /// A frequently used emoji, in the tone it was used in.
    fn used(glyph: &str) -> Option<Self> {
        let e = entry_of(glyph)?;
        Some(Self {
            glyph: glyph.to_owned(),
            base: e.emoji.to_owned(),
            name: capitalised(&e.name),
            shortcode: shortcode(e.emoji),
            tones: e.tones,
            emoticon: None,
        })
    }
}

/// The emoji's first shortcode (`:joy:`), shown under its name.
fn shortcode(emoji: &str) -> Option<String> {
    emojis::get(emoji)
        .and_then(emojis::Emoji::shortcode)
        .map(|s| format!(":{s}:"))
}

fn capitalised(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// A part of the grid: Frequently used, a group, or what a search found.
struct Section {
    title: &'static str,
    /// The tab it belongs to (`None` for a search).
    tab: Option<Tab>,
    items: Vec<Item>,
}

/// A row of the list.
#[derive(Debug, Clone, Copy)]
enum Row {
    Header(usize),
    /// Items `start..end` of the flat list, of section `section`.
    Cells {
        section: usize,
        start: usize,
        end: usize,
    },
}

/// A tab over the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Frequent,
    Emoticons,
    Group(Group),
}

/// The keyboard's places, in Tab order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zone {
    Search,
    Grid,
    Tones,
    Tabs,
}

const ZONES: [Zone; 4] = [Zone::Search, Zone::Grid, Zone::Tones, Zone::Tabs];

/// What the grid shows, laid out once for a query, a tone and the emoji used most.
struct Layout {
    sections: Vec<Section>,
    rows: Vec<Row>,
    /// Every item, in order (`Row::Cells` index into it).
    flat: Vec<(usize, usize)>,
}

impl Layout {
    fn new(
        query: &str,
        tone: Tone,
        frequent: &[String],
        emoticons: &[Emoticon],
        columns: usize,
    ) -> Self {
        let mut sections = Vec::new();
        if query.trim().is_empty() {
            let items: Vec<Item> = frequent.iter().filter_map(|g| Item::used(g)).collect();
            if !items.is_empty() {
                sections.push(Section {
                    title: "Frequently used",
                    tab: Some(Tab::Frequent),
                    items,
                });
            }
            if !emoticons.is_empty() {
                sections.push(Section {
                    title: "Your emoticons",
                    tab: Some(Tab::Emoticons),
                    items: emoticons.iter().map(Emoticon::item).collect(),
                });
            }
            for group in Group::ALL {
                sections.push(Section {
                    title: group_name(group),
                    tab: Some(Tab::Group(group)),
                    items: entries()
                        .iter()
                        .filter(|e| e.group == group)
                        .map(|e| Item::of(e, tone))
                        .collect(),
                });
            }
        } else {
            // Emoticons whose shortcode matches come first, then the emoji.
            let folded = query.trim().trim_matches(':').to_lowercase();
            let mut mine: Vec<(u8, &Emoticon)> = emoticons
                .iter()
                .filter_map(|e| e.rank(&folded).map(|r| (r, e)))
                .collect();
            mine.sort_by_key(|(r, _)| *r);
            let mut items: Vec<Item> = mine.into_iter().map(|(_, e)| e.item()).collect();
            items.extend(
                emoji_prefs::search(query, MOST_FOUND)
                    .iter()
                    .map(|e| Item::of(e, tone)),
            );
            sections.push(Section {
                title: "Search results",
                tab: None,
                items,
            });
        }
        let mut rows = Vec::new();
        let mut flat = Vec::new();
        for (s, section) in sections.iter().enumerate() {
            if section.items.is_empty() {
                continue;
            }
            rows.push(Row::Header(s));
            let base = flat.len();
            flat.extend((0..section.items.len()).map(|i| (s, i)));
            let mut start = 0;
            while start < section.items.len() {
                let end = (start + columns).min(section.items.len());
                rows.push(Row::Cells {
                    section: s,
                    start: base + start,
                    end: base + end,
                });
                start = end;
            }
        }
        Self {
            sections,
            rows,
            flat,
        }
    }

    fn item(&self, at: usize) -> Option<&Item> {
        let (s, i) = *self.flat.get(at)?;
        self.sections.get(s)?.items.get(i)
    }

    /// The row holding flat item `at`.
    fn row_of(&self, at: usize) -> Option<usize> {
        self.rows.iter().position(
            |r| matches!(r, Row::Cells { start, end, .. } if (*start..*end).contains(&at)),
        )
    }

    /// Item `at` moved one row up (`up`) or down, keeping its column where it can.
    fn vertical(&self, at: usize, step: Step) -> usize {
        let Some(row) = self.row_of(at) else {
            return at;
        };
        let Row::Cells { start, .. } = self.rows[row] else {
            return at;
        };
        let column = at - start;
        let mut rows: Box<dyn Iterator<Item = &Row>> = match step {
            Step::Back => Box::new(self.rows[..row].iter().rev()),
            Step::On => Box::new(self.rows[row + 1..].iter()),
        };
        rows.find_map(|r| match r {
            Row::Cells { start, end, .. } => Some((*start + column).min(*end - 1)),
            Row::Header(_) => None,
        })
        .unwrap_or(at)
    }

    /// The first row of the section of tab `tab`.
    fn row_of_tab(&self, tab: Tab) -> Option<usize> {
        self.rows.iter().position(
            |r| matches!(r, Row::Header(s) if self.sections.get(*s).and_then(|x| x.tab) == Some(tab)),
        )
    }

    /// The section the list shows at its top, from row `top`.
    fn section_at(&self, top: usize) -> Option<usize> {
        self.rows.get(top).map(|r| match r {
            Row::Header(s) | Row::Cells { section: s, .. } => *s,
        })
    }
}

/// A direction along an axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Back,
    On,
}

/// What a layout was made for: the query, the tone and the emoji used most.
type LaidFor = (String, Tone, Vec<String>, Vec<Emoticon>);

/// One emoji's six tones, offered on a right-click.
struct Toning {
    base: String,
    /// Where the strip sits in the picker.
    at: Point<Pixels>,
}

struct EmojiSheet {
    purpose: Purpose,
    shape: Shape,
    find: Entity<InputState>,
    layout: Rc<Layout>,
    laid_for: LaidFor,
    /// The picker's place in the window, for the tones strip.
    origin: Rc<Cell<Point<Pixels>>>,
    toning: Option<Toning>,
    /// The popover's row of tones shows.
    tone_row: bool,
    list: UniformListScrollHandle,
    /// The list's first row drawn, for the header that stays.
    top: usize,
    /// The emoji the keyboard is on.
    lit: usize,
    /// The emoji under the pointer.
    hovered: Option<usize>,
    tab: usize,
    grid: FocusHandle,
    tones: FocusHandle,
    tabs: FocusHandle,
}

/// Opens the picker for `purpose`: a sheet for the composer, a popover by the pointer for a
/// reaction.
pub fn open(purpose: Purpose, window: &mut Window, cx: &mut App) {
    emoji_prefs::refresh(cx);
    let tone = state(cx).tone;
    let frequent = state(cx).frequent.clone();
    let shape = purpose.shape();
    let emoticons = offered_emoticons(shape, cx);
    let view = cx.new(|cx| {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search emoji"));
        cx.subscribe(&find, |this: &mut EmojiSheet, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                this.lit = 0;
                this.list.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
        })
        .detach();
        EmojiSheet {
            purpose,
            shape,
            find,
            layout: Rc::new(Layout::new(
                "",
                tone,
                &frequent,
                &emoticons,
                shape.columns(),
            )),
            laid_for: (String::new(), tone, frequent, emoticons),
            origin: Rc::new(Cell::new(Point::default())),
            toning: None,
            tone_row: false,
            list: UniformListScrollHandle::new(),
            top: 0,
            lit: 0,
            hovered: None,
            tab: 0,
            grid: cx.focus_handle(),
            tones: cx.focus_handle(),
            tabs: cx.focus_handle(),
        }
    });
    let find = view.read(cx).find.clone();
    match shape {
        Shape::Sheet => overlay::sheet_wide("Emoji", view.into(), SHEET_W, window, cx),
        Shape::Popover => {
            let at = window.mouse_position() + point(px(0.), px(8.));
            overlay::popover(at, "React", view.into(), window, cx);
        }
    }
    find.update(cx, |s, cx| s.focus(window, cx));
}

/// A group's name, as its tab and header read it.
const fn group_name(group: Group) -> &'static str {
    match group {
        Group::Smileys => "Smileys and emotion",
        Group::People => "People and body",
        Group::Animals => "Animals and nature",
        Group::Food => "Food and drink",
        Group::Travel => "Travel and places",
        Group::Activities => "Activities",
        Group::Objects => "Objects",
        Group::Symbols => "Symbols",
        Group::Flags => "Flags",
    }
}

/// The emoji a group's tab shows.
fn group_glyph(group: Group) -> &'static str {
    entries()
        .iter()
        .find(|e| e.group == group)
        .map_or("", |e| e.emoji)
}

impl EmojiSheet {
    fn zone(&self, window: &Window, cx: &App) -> Zone {
        if self.find.read(cx).focus_handle(cx).is_focused(window) {
            Zone::Search
        } else if self.grid.is_focused(window) {
            Zone::Grid
        } else if self.tones.is_focused(window) {
            Zone::Tones
        } else if self.tabs.is_focused(window) {
            Zone::Tabs
        } else {
            Zone::Search
        }
    }

    fn focus(&mut self, zone: Zone, window: &mut Window, cx: &mut Context<Self>) {
        match zone {
            Zone::Search => self.find.update(cx, |s, cx| s.focus(window, cx)),
            Zone::Grid => window.focus(&self.grid, cx),
            Zone::Tones => window.focus(&self.tones, cx),
            Zone::Tabs => window.focus(&self.tabs, cx),
        }
        cx.notify();
    }

    fn pick(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.layout.item(at) else {
            return;
        };
        if let (
            Some(emoticon),
            Purpose::React {
                chat,
                author,
                id,
                mine,
            },
        ) = (item.emoticon, self.purpose.clone())
        {
            self.close(window, cx);
            react_with_emoticon(chat, (author, id), emoticon, mine.as_ref(), cx);
            return;
        }
        let glyph = item.glyph.clone();
        self.pick_glyph(&glyph, window, cx);
    }

    fn pick_glyph(&mut self, glyph: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        match self.purpose.clone() {
            // The core counts the emoji when the message is sent.
            Purpose::Insert { chat } => {
                if let Some(insert) = store(cx).read(cx).insert.clone() {
                    insert(chat, glyph, window, cx);
                }
            }
            Purpose::React {
                chat,
                author,
                id,
                mine,
            } => {
                // An emoticon reaction's text is its shortcode, never an emoji.
                let mine = mine.filter(|r| r.picture.is_none()).map(|r| r.emoji);
                react(chat, (author, id), glyph, mine.as_deref(), cx);
            }
        }
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        match self.shape {
            Shape::Sheet => overlay::close_sheet(window, cx),
            Shape::Popover => overlay::close_popover(window, cx),
        }
    }

    fn set_tone(&mut self, tone: Tone, cx: &mut Context<Self>) {
        emoji_prefs::set_tone(tone, cx);
        cx.notify();
    }

    /// Offers the six tones of item `at`, pressed at `pressed` (a point in the window).
    fn offer_tones(&mut self, at: usize, pressed: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(item) = self.layout.item(at).filter(|i| i.tones) else {
            return;
        };
        let strip_w = TONE_CELL * 6. + 8.;
        let local = pressed - self.origin.get();
        let width = self.shape.width();
        let x = (f32::from(local.x) - strip_w / 2.).clamp(4., (width - strip_w - 4.).max(4.));
        let y = (f32::from(local.y) - TONE_CELL - 20.).max(4.);
        self.toning = Some(Toning {
            base: item.base.clone(),
            at: point(px(x), px(y)),
        });
        cx.notify();
    }

    fn choose_tab(&mut self, i: usize, cx: &mut Context<Self>) {
        let tabs = tabs(&self.layout);
        let Some(tab) = tabs.get(i).copied() else {
            return;
        };
        self.tab = i;
        if let Some(row) = self.layout.row_of_tab(tab) {
            self.list.scroll_to_item(row, ScrollStrategy::Top);
            if let Some(Row::Cells { start, .. }) = self.layout.rows.get(row + 1) {
                self.lit = *start;
            }
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let plain = !(k.modifiers.control || k.modifiers.alt || k.modifiers.platform);
        if !plain {
            return;
        }
        if self.toning.is_some() && k.key == "escape" {
            self.toning = None;
            cx.notify();
            cx.stop_propagation();
            return;
        }
        let zone = self.zone(window, cx);
        let handled = match (k.key.as_str(), zone) {
            ("tab", _) => {
                let at = ZONES.iter().position(|z| *z == zone).unwrap_or(0);
                let next = if k.modifiers.shift {
                    (at + ZONES.len() - 1) % ZONES.len()
                } else {
                    (at + 1) % ZONES.len()
                };
                self.focus(ZONES[next], window, cx);
                true
            }
            ("down", Zone::Search) => {
                self.focus(Zone::Grid, window, cx);
                true
            }
            ("enter", Zone::Search | Zone::Grid) => {
                self.pick(self.lit, window, cx);
                true
            }
            ("left" | "right" | "up" | "down", Zone::Grid) => {
                let count = self.layout.flat.len();
                if count > 0 {
                    self.lit = match k.key.as_str() {
                        "left" => self.lit.saturating_sub(1),
                        "right" => (self.lit + 1).min(count - 1),
                        "up" => self.layout.vertical(self.lit, Step::Back),
                        _ => self.layout.vertical(self.lit, Step::On),
                    };
                    self.hovered = None;
                    if let Some(row) = self.layout.row_of(self.lit) {
                        // The header over a first row comes into view with it.
                        let row = if matches!(
                            self.layout.rows.get(row.wrapping_sub(1)),
                            Some(Row::Header(_))
                        ) {
                            row - 1
                        } else {
                            row
                        };
                        self.list.scroll_to_item(row, ScrollStrategy::Nearest);
                    }
                    cx.notify();
                }
                true
            }
            ("left" | "right", Zone::Tones) => {
                let tone = state(cx).tone;
                let at = TONES.iter().position(|t| *t == tone).unwrap_or(0);
                let next = if k.key == "left" {
                    at.saturating_sub(1)
                } else {
                    (at + 1).min(TONES.len() - 1)
                };
                self.tone_row = true;
                self.set_tone(TONES[next], cx);
                true
            }
            ("enter" | "space", Zone::Tones) if self.shape == Shape::Popover => {
                self.tone_row = !self.tone_row;
                cx.notify();
                true
            }
            ("left" | "right", Zone::Tabs) => {
                let count = tabs(&self.layout).len();
                if count > 0 {
                    let next = if k.key == "left" {
                        self.tab.saturating_sub(1)
                    } else {
                        (self.tab + 1).min(count - 1)
                    };
                    self.choose_tab(next, cx);
                }
                true
            }
            ("enter" | "space", Zone::Tabs) => {
                self.choose_tab(self.tab, cx);
                self.focus(Zone::Grid, window, cx);
                true
            }
            _ => false,
        };
        if handled {
            cx.stop_propagation();
        }
    }

    fn rows(&mut self, range: Range<usize>, l: Look, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if range.start != self.top {
            self.top = range.start;
            // The header that stays follows the list.
            cx.notify();
        }
        let layout = Rc::clone(&self.layout);
        let count = layout.flat.len();
        range
            .filter_map(|r| layout.rows.get(r).copied())
            .map(|row| match row {
                Row::Header(s) => div()
                    .h(px(CELL))
                    .px_4()
                    .flex()
                    .items_end()
                    .pb(px(6.))
                    .child(
                        text(
                            layout.sections[s].title,
                            dt::font::SMALL,
                            16.,
                            l.p.muted_foreground,
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .into_any_element(),
                Row::Cells { start, end, .. } => div()
                    .h(px(CELL))
                    .px_3()
                    .flex()
                    .children((start..end).map(|at| self.cell(&layout, at, count, l, cx)))
                    .into_any_element(),
            })
            .collect()
    }

    fn cell(
        &self,
        layout: &Layout,
        at: usize,
        count: usize,
        l: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(item) = layout.item(at) else {
            return div().into_any_element();
        };
        let lit = at == self.lit;
        let yours = self.is_yours(item);
        let spoken = if yours {
            your_reaction(&item.name)
        } else {
            item.name.clone()
        };
        let tip = spoken.clone();
        div()
            .id(("emoji", at))
            .role(Role::GridCell)
            .aria_label(SharedString::from(spoken))
            .aria_selected(lit)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(count)
            .size(px(CELL))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(l.r.small))
            .cursor_pointer()
            .when(yours && !lit, |el| {
                el.rounded_full()
                    .bg(wash(l.p.primary, YOURS_TINT))
                    .tooltip(move |_, cx| crate::design::hint(tip.clone(), cx))
            })
            .when(lit, |el| el.bg(c(l.p.accent)))
            .hover(move |s| s.bg(c(l.p.accent)))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hovered = Some(at);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(at, window, cx)))
            .when(item.tones, |el| {
                el.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.offer_tones(at, event.position, cx);
                        cx.stop_propagation();
                    }),
                )
            })
            .child(match item.emoticon {
                Some((pack, object)) => div()
                    .size(px(28.))
                    .child(super::emoticon_art(pack, object, cx))
                    .into_any_element(),
                None => text(item.glyph.clone(), 24., 30., l.p.foreground).into_any_element(),
            })
            .into_any_element()
    }

    /// Whether `item` is this account's reaction now (reaction mode): the same emoji, or an
    /// emoticon with the same shortcode (picking it again checks its picture).
    fn is_yours(&self, item: &Item) -> bool {
        let Purpose::React {
            mine: Some(mine), ..
        } = &self.purpose
        else {
            return false;
        };
        match item.emoticon {
            Some(_) => mine.picture.is_some() && mine.emoji == item.glyph,
            None => mine.picture.is_none() && mine.emoji == item.glyph,
        }
    }

    fn preview(&self, l: Look) -> AnyElement {
        let shown = self
            .hovered
            .or(Some(self.lit))
            .and_then(|at| self.layout.item(at));
        let Some(item) = shown else {
            return div().flex_1().into_any_element();
        };
        div()
            .id("emoji-preview")
            .role(Role::Status)
            .aria_label(SharedString::from(item.name.clone()))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .child(text(item.glyph.clone(), 28., 34., l.p.foreground))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(text(item.name.clone(), dt::font::SMALL, 16., l.p.foreground).truncate())
                    .children(
                        item.shortcode.clone().map(|s| {
                            text(s, dt::font::CAPTION, 14., l.p.muted_foreground).truncate()
                        }),
                    ),
            )
            .into_any_element()
    }
}

/// The tabs the layout has: Frequently used when there is any, then the groups.
fn tabs(layout: &Layout) -> Vec<Tab> {
    let mut out = Vec::new();
    for tab in [Tab::Frequent, Tab::Emoticons] {
        if layout.sections.iter().any(|s| s.tab == Some(tab)) {
            out.push(tab);
        }
    }
    out.extend(Group::ALL.into_iter().map(Tab::Group));
    out
}

/// How strongly this account's reaction is tinted with the accent (as on the bar).
const YOURS_TINT: f32 = 0.18;

/// "Your reaction, thumbs up. Click to remove."
fn your_reaction(called: &str) -> String {
    let lower = if called.starts_with(':') {
        called.to_owned()
    } else {
        called.to_lowercase()
    };
    format!("Your reaction, {lower}. Click to remove.")
}

/// The emoticons the picker offers: every installed one for a reaction, none in the composer
/// (its `:` suggestions and the tray put them in text).
fn offered_emoticons(shape: Shape, cx: &mut App) -> Vec<Emoticon> {
    match shape {
        Shape::Popover => Emoticon::installed(cx),
        Shape::Sheet => Vec::new(),
    }
}

/// Reacts to message `target` with installed emoticon (`pack`, `object`) (D-0350); when this
/// account's reaction is already that picture, takes it back instead.
pub fn react_with_emoticon(
    chat: [u8; 16],
    target: ([u8; 16], [u8; 16]),
    emoticon: ([u8; 16], u32),
    mine: Option<&ReactionItem>,
    cx: &mut App,
) {
    let (author, id) = target;
    let (pack, object) = emoticon;
    let mine = mine.and_then(|r| r.picture);
    send(
        cx,
        move |core| async move {
            if let Some(sha) = mine {
                let art = core.pack_item(pack, object).await?;
                if songbird_session::reaction_picture_id(&art) == sha {
                    return core.react(chat, author, id, String::new()).await;
                }
            }
            core.react_with_emoticon(chat, author, id, pack, object)
                .await
        },
        reacted,
    );
}

/// After a reaction: the core counted it, or it failed and says so.
fn reacted(answer: Result<(), songbird_session::CoreError>, cx: &mut App) {
    match answer {
        // The bar's most used may have changed.
        Ok(()) => emoji_prefs::refresh(cx),
        Err(e) => {
            log::warn!("Couldn't react to the message: {e}");
            crate::design::toast::show("Couldn't react to the message", cx);
        }
    }
}

/// Reacts to message `target` with `emoji`; this account's reaction again takes it back.
pub fn react(
    chat: [u8; 16],
    target: ([u8; 16], [u8; 16]),
    emoji: &str,
    mine: Option<&str>,
    cx: &mut App,
) {
    let given = if mine == Some(emoji) {
        String::new()
    } else {
        emoji.to_owned()
    };
    let (author, id) = target;
    send(
        cx,
        move |core| async move { core.react(chat, author, id, given).await },
        reacted,
    );
}

impl Render for EmojiSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let query = self.find.read(cx).value().to_string();
        let tone = state(cx).tone;
        let frequent = state(cx).frequent.clone();
        let emoticons = offered_emoticons(self.shape, cx);
        if self.laid_for.0 != query
            || self.laid_for.1 != tone
            || self.laid_for.2 != frequent
            || self.laid_for.3 != emoticons
        {
            self.layout = Rc::new(Layout::new(
                &query,
                tone,
                &frequent,
                &emoticons,
                self.shape.columns(),
            ));
            self.laid_for = (query.clone(), tone, frequent, emoticons);
            self.lit = self.lit.min(self.layout.flat.len().saturating_sub(1));
        }
        let layout = Rc::clone(&self.layout);
        let zone = self.zone(window, cx);
        let searching = !query.trim().is_empty();

        // The tab of what shows at the top follows the scrolling.
        let tab_list = tabs(&layout);
        let at_top = layout.section_at(self.top);
        if !searching
            && let Some(tab) = at_top
                .and_then(|s| layout.sections.get(s))
                .and_then(|s| s.tab)
            && let Some(i) = tab_list.iter().position(|t| *t == tab)
            && zone != Zone::Tabs
        {
            self.tab = i;
        }
        let tab_count = tab_list.len();
        let tab_side = match self.shape {
            Shape::Sheet => 34.,
            Shape::Popover => 30.,
        };
        let tab_row: Vec<AnyElement> = tab_list
            .iter()
            .enumerate()
            .map(|(i, tab)| {
                let on = !searching && i == self.tab;
                let (label, glyph): (&str, AnyElement) = match tab {
                    Tab::Frequent => (
                        "Frequently used",
                        icon(Icon::Clock, 18., l.p.muted_foreground).into_any_element(),
                    ),
                    Tab::Emoticons => (
                        "Your emoticons",
                        icon(Icon::Smile, 18., l.p.muted_foreground).into_any_element(),
                    ),
                    Tab::Group(g) => (
                        group_name(*g),
                        text(group_glyph(*g), 18., 22., l.p.foreground).into_any_element(),
                    ),
                };
                div()
                    .id(("emoji-tab", i))
                    .role(Role::Tab)
                    .aria_label(label)
                    .aria_selected(on)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(tab_count)
                    .size(px(tab_side))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(l.r.small))
                    .cursor_pointer()
                    .when(on, |el| el.bg(c(l.p.accent)))
                    .when(on && zone == Zone::Tabs, |el| el.shadow(ring(l)))
                    .hover(move |s| s.bg(c(l.p.accent)))
                    .tooltip(move |_, cx| crate::design::hint(label, cx))
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_tab(i, cx)))
                    .child(glyph)
                    .into_any_element()
            })
            .collect();

        let row_count = layout.rows.len();
        let sticky = at_top
            .filter(|_| self.top > 0)
            .and_then(|s| layout.sections.get(s))
            .map(|s| s.title);
        let body_h = self.shape.body_h();
        let grid: AnyElement = if layout.flat.is_empty() {
            div()
                .h(px(body_h))
                .flex()
                .items_center()
                .justify_center()
                .child(empty_state(
                    Icon::Search,
                    "No emoji found",
                    "Try another word.",
                    None,
                    l,
                ))
                .into_any_element()
        } else {
            div()
                .id("emoji-grid")
                .role(Role::Grid)
                .aria_label("Emoji")
                .track_focus(&self.grid)
                .relative()
                .h(px(body_h))
                .rounded(px(l.r.small))
                .when(zone == Zone::Grid, |el| el.shadow(ring(l)))
                .child(
                    uniform_list(
                        "emoji-rows",
                        row_count,
                        cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
                            this.rows(range, l, cx)
                        }),
                    )
                    .track_scroll(&self.list)
                    .size_full(),
                )
                .children(sticky.map(|title| {
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(30.))
                        .px_4()
                        .flex()
                        .items_center()
                        .bg(c(l.p.popover))
                        .child(
                            text(title, dt::font::SMALL, 16., l.p.muted_foreground)
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                }))
                .into_any_element()
        };

        let tone_count = TONES.len();
        let swatches = TONES.iter().enumerate().map(|(i, t)| {
            let t = *t;
            let on = t == tone;
            div()
                .id(("emoji-tone", i))
                .role(Role::RadioButton)
                .aria_label(tone_name(t))
                .aria_selected(on)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(tone_count)
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .when(on, |el| el.bg(c(l.p.accent)))
                .when(on && zone == Zone::Tones, |el| el.shadow(ring(l)))
                .hover(move |s| s.bg(c(l.p.accent)))
                .on_click(cx.listener(move |this, _, _, cx| this.set_tone(t, cx)))
                .child(text(swatch(t), 16., 20., l.p.foreground))
        });
        let tones = div()
            .id("emoji-tones")
            .role(Role::RadioGroup)
            .aria_label("Skin tone")
            .when(self.shape == Shape::Sheet, |el| el.track_focus(&self.tones))
            .flex()
            .flex_none()
            .gap(px(2.))
            .children(swatches);

        let groups = div()
            .id("emoji-groups")
            .role(Role::TabList)
            .aria_label("Emoji groups")
            .track_focus(&self.tabs)
            .px_3()
            .flex()
            .justify_between()
            .gap(px(2.))
            .children(tab_row);

        let strip = self.toning.as_ref().map(|toning| {
            let variants = TONES.iter().enumerate().map(|(i, t)| {
                let glyph = with_tone(&toning.base, *t);
                let picked = glyph.clone();
                div()
                    .id(("emoji-variant", i))
                    .role(Role::Button)
                    .aria_label(tone_name(*t))
                    .size(px(TONE_CELL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(l.r.small))
                    .cursor_pointer()
                    .hover(move |s| s.bg(c(l.p.accent)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.toning = None;
                        this.pick_glyph(&picked, window, cx);
                    }))
                    .child(text(glyph, 22., 28., l.p.foreground))
            });
            crate::design::popup(l, l.r.card)
                .id("emoji-variants")
                .role(Role::Toolbar)
                .aria_label("Skin tones")
                .absolute()
                .left(toning.at.x)
                .top(toning.at.y)
                .p_1()
                .flex()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.toning = None;
                    cx.notify();
                }))
                .children(variants)
        });

        let origin = Rc::clone(&self.origin);
        let here = canvas(
            move |bounds, _, _| origin.set(bounds.origin),
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_0();

        let picker = div()
            .id("emoji-picker")
            .relative()
            .w(px(self.shape.width()))
            .max_w_full()
            .on_key_down(cx.listener(Self::key))
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(dt::font::BODY_DESKTOP))
            .child(here);

        let picker = match self.shape {
            Shape::Sheet => {
                let character_viewer = system_panel().then(|| {
                    let chat = match self.purpose {
                        Purpose::Insert { chat } => Some(chat),
                        Purpose::React { .. } => None,
                    };
                    chat.map(|chat| {
                        button("emoji-character-viewer", "Character Viewer")
                            .ghost()
                            .small()
                            .on_click(move |_, window, cx| {
                                overlay::close_sheet(window, cx);
                                // The composer takes the keyboard, and the system's panel
                                // types there.
                                if let Some(insert) = store(cx).read(cx).insert.clone() {
                                    insert(chat, "", window, cx);
                                }
                                window.show_character_palette();
                            })
                    })
                });
                picker
                    .child(
                        div()
                            .px_4()
                            .child(search_field(&self.find, "Search emoji", l)),
                    )
                    .child(groups)
                    .child(div().px_1().child(grid))
                    .child(
                        div()
                            .px_4()
                            .pb_2()
                            .h(px(48.))
                            .flex()
                            .items_center()
                            .gap_2()
                            .border_t_1()
                            .border_color(c(l.p.border))
                            .child(self.preview(l))
                            .child(tones)
                            .children(character_viewer.flatten()),
                    )
            }
            Shape::Popover => {
                let tone_button = div()
                    .id("emoji-tone-button")
                    .role(Role::Button)
                    .aria_label(format!("Skin tone: {}", tone_name(tone)))
                    .aria_expanded(self.tone_row)
                    .track_focus(&self.tones)
                    .size(px(l.m.field_h))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(l.r.control))
                    .cursor_pointer()
                    .when(self.tone_row, |el| el.bg(c(l.p.accent)))
                    .when(zone == Zone::Tones, |el| el.shadow(ring(l)))
                    .hover(move |s| s.bg(c(l.p.accent)))
                    .tooltip(|_, cx| crate::design::hint("Skin tone", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.tone_row = !this.tone_row;
                        cx.notify();
                    }))
                    .child(text(swatch(tone), 18., 22., l.p.foreground));
                picker
                    .child(
                        div()
                            .px_3()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(search_field(
                                &self.find,
                                "Search emoji",
                                l,
                            )))
                            .child(tone_button),
                    )
                    .when(self.tone_row, |el| {
                        el.child(div().px_3().flex().justify_end().child(tones))
                    })
                    .child(groups)
                    .child(div().px_1().child(grid))
            }
        };
        picker.children(strip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searching_finds_by_name_and_tones_the_finds() {
        let layout = Layout::new("owl", Tone::Default, &[], &[], SHEET_COLUMNS);
        assert!(layout.sections[0].items.iter().any(|i| i.glyph == "🦉"));
        let none = Layout::new("zzqqxx", Tone::Default, &[], &[], SHEET_COLUMNS);
        assert!(none.flat.is_empty());
    }

    #[test]
    fn emoticons_follow_frequent_and_lead_a_search() {
        let cat = Emoticon {
            pack: [1; 16],
            object: 3,
            shortcodes: vec![":catjam:".to_owned()],
        };
        let used = ["🦉".to_owned()];
        let layout = Layout::new("", Tone::Default, &used, std::slice::from_ref(&cat), 8);
        assert_eq!(layout.sections[1].title, "Your emoticons");
        assert_eq!(layout.item(1).and_then(|i| i.emoticon), Some(([1; 16], 3)));
        let found = Layout::new(":cat", Tone::Default, &[], std::slice::from_ref(&cat), 8);
        assert_eq!(found.item(0).map(|i| i.glyph.as_str()), Some(":catjam:"));
        assert!(found.flat.len() > 1, "cat emoji follow");
        let none = Layout::new("", Tone::Default, &[], &[], 8);
        assert!(none.sections.iter().all(|s| s.tab != Some(Tab::Emoticons)));
    }

    #[test]
    fn nothing_is_hidden_and_frequent_comes_first() {
        let used = ["👋🏽".to_owned(), "🦉".to_owned()];
        let layout = Layout::new("", Tone::Default, &used, &[], POPOVER_COLUMNS);
        assert_eq!(layout.sections[0].title, "Frequently used");
        assert_eq!(layout.item(0).map(|i| i.glyph.as_str()), Some("👋🏽"));
        assert_eq!(layout.item(0).map(|i| i.base.as_str()), Some("👋"));
        let listed = layout.flat.len() - used.len();
        assert_eq!(listed, entries().len());
    }

    #[test]
    fn the_grid_moves_by_rows_keeping_the_column() {
        let layout = Layout::new("", Tone::Default, &["🦉".to_owned()], &[], SHEET_COLUMNS);
        // Frequently used holds one; the first group starts on the next rows.
        assert_eq!(layout.vertical(0, Step::On), 1);
        let first_group = 1;
        let below = layout.vertical(first_group + 2, Step::On);
        assert_eq!(below, first_group + SHEET_COLUMNS + 2);
        assert_eq!(layout.vertical(below, Step::Back), first_group + 2);
        assert_eq!(layout.vertical(0, Step::Back), 0);
    }

    #[test]
    fn tones_change_what_the_grid_shows() {
        let layout = Layout::new("waving hand", Tone::Dark, &[], &[], SHEET_COLUMNS);
        assert!(layout.flat.iter().any(|_| true));
        assert_eq!(layout.item(0).map(|i| i.glyph.as_str()), Some("👋🏿"));
    }
}
