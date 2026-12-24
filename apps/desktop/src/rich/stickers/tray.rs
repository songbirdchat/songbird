//! The sticker tray: the picker's Stickers tab.
//!
//! A search over emoji and words, then a row of tabs: Recent and Favorites (each once it has
//! something) and every added pack by its cover; **+** opens My stickers. The grid has five
//! columns: a press sends (the sticker pops, then the sheet closes), a right click offers
//! Send, Add to or Remove from Favorites, View pack and Remove from Recent; hovering one
//! grows it a little and names it. Arrows move between stickers, Enter sends, Escape closes.

use std::f32::consts::PI;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, AppContext as _, Context, Entity, FocusHandle,
    KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, Role, SharedString, Window, div,
    prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{PackKind, SavedSticker, StickerKey, StickerOrigin, StickerShelf};

use super::art::{Voice, sticker};
use super::sheet::{self, Source};
use super::shelf::shelf;
use super::{act, emoji, spoken};
use crate::design::overlay::{self, item};
use crate::design::{
    Icon, Look, button, c, empty_state, footnote, hint, icon, look, ring, search_field, text,
};
use crate::rich::bubbles::{pressable, reduced};
use crate::shell::nav::hex;

/// Stickers to a row.
const COLS: usize = 5;
/// A sticker's cell.
const CELL: f32 = 84.;
/// Its artwork in the cell, and when the pointer is over it.
const ART: f32 = 68.;
const ART_HOVER: f32 = 76.;
/// How much a sticker grows as it is sent, and for how long.
const POP_GROW: f32 = 14.;
const POP: Duration = Duration::from_millis(180);
/// A tab's square.
const TAB: f32 = 36.;
/// The height of the tray under the picker's own tabs.
pub const HEIGHT: f32 = 420.;

/// A tab of the tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Recent,
    Favorites,
    Pack([u8; 16]),
}

/// Which sticker a cell sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    /// A favorite or recent one.
    Saved(StickerKey),
    /// An added pack's.
    Pack { pack: [u8; 16], object: u32 },
}

/// One sticker in the grid.
#[derive(Debug, Clone)]
struct Pick {
    what: What,
    emoji: String,
    description: String,
    /// Its artwork's media type (empty for a built-in sticker, which is its emoji).
    content_type: String,
    /// The saved sticker it is, for its artwork.
    saved: Option<SavedSticker>,
    /// A sound sticker wears the speaker.
    voice: Voice,
    /// An emoticon's shortcode: it goes into the composer instead of being sent.
    shortcode: Option<String>,
}

impl Pick {
    fn saved(s: &SavedSticker) -> Self {
        Self {
            what: What::Saved(s.key),
            emoji: s.emoji.clone(),
            description: s.description.clone(),
            content_type: s.content_type.clone(),
            saved: Some(s.clone()),
            voice: Voice::of_saved(s),
            shortcode: None,
        }
    }

    fn key(&self) -> StickerKey {
        match self.what {
            What::Saved(key) => key,
            What::Pack { pack, object } => StickerKey::in_pack(pack, object),
        }
    }
}

/// The tray.
pub struct Tray {
    chat: songbird_session::SendTarget,
    tab: Option<Tab>,
    query: Entity<InputState>,
    /// One per cell, so the arrows can move between them.
    cells: Vec<FocusHandle>,
    /// The cell that was pressed: it pops while the sheet closes.
    popped: Option<usize>,
}

/// The tray for `chat`.
pub fn new(chat: songbird_session::SendTarget, window: &mut Window, cx: &mut App) -> Entity<Tray> {
    cx.new(|cx| {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search stickers"));
        cx.subscribe(&query, |_: &mut Tray, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        })
        .detach();
        let s = shelf(cx);
        cx.observe(&s, |_, _, cx| cx.notify()).detach();
        Tray {
            chat,
            tab: None,
            query,
            cells: Vec::new(),
            popped: None,
        }
    })
}

/// The tabs there are: Recent and Favorites when they hold something, then each added pack
/// of stickers or sounds that has any.
fn tabs(now: &StickerShelf) -> Vec<Tab> {
    let mut out = Vec::new();
    if !now.recent.is_empty() {
        out.push(Tab::Recent);
    }
    if !now.favorites.is_empty() {
        out.push(Tab::Favorites);
    }
    out.extend(
        now.packs
            .iter()
            .filter(|p| {
                matches!(
                    p.kind,
                    PackKind::Stickers | PackKind::Sounds | PackKind::Emoticons
                ) && !p.items.is_empty()
            })
            .map(|p| Tab::Pack(p.id)),
    );
    out
}

/// `text` without emoji variation selectors, so "❤" finds "❤️".
fn bare(text: &str) -> String {
    text.chars().filter(|c| *c != '\u{FE0F}').collect()
}

/// Whether a sticker standing for `emoji`, with `words` about it, is what `query` asks for:
/// by any emoji in the query, else by every word of it.
fn matches(query: &str, emoji: &[&str], words: &[&str]) -> bool {
    let query = query.trim();
    if query.is_empty() {
        return false;
    }
    let wanted = emoji::emoji_in(query);
    if !wanted.is_empty() {
        return wanted
            .iter()
            .any(|w| emoji.iter().any(|e| bare(e) == bare(w)));
    }
    let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .all(|q| words.iter().any(|w| w.contains(&q)))
}

/// The stickers of `tab`.
fn of_tab(tab: Tab, now: &StickerShelf) -> Vec<Pick> {
    match tab {
        Tab::Recent => now.recent.iter().map(Pick::saved).collect(),
        Tab::Favorites => now.favorites.iter().map(Pick::saved).collect(),
        Tab::Pack(id) => now
            .packs
            .iter()
            .find(|p| p.id == id)
            .map(|p| {
                p.items
                    .iter()
                    .map(|i| Pick {
                        what: What::Pack {
                            pack: p.id,
                            object: i.object,
                        },
                        emoji: i.emoji.clone(),
                        description: i.description.clone(),
                        content_type: i.content_type.clone(),
                        saved: None,
                        voice: Voice::of_item(i),
                        shortcode: (p.kind == PackKind::Emoticons)
                            .then(|| i.shortcodes.first().cloned())
                            .flatten(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// Every sticker `query` finds: favorites, recents, then the added packs', each once.
fn found(query: &str, now: &StickerShelf) -> Vec<Pick> {
    let mut out: Vec<Pick> = Vec::new();
    let mut push = |pick: Pick| {
        if !out.iter().any(|p| p.key() == pick.key()) {
            out.push(pick);
        }
    };
    for s in now.favorites.iter().chain(&now.recent) {
        if matches(query, &[s.emoji.as_str()], &[s.description.as_str()]) {
            push(Pick::saved(s));
        }
    }
    for p in now
        .packs
        .iter()
        .filter(|p| matches!(p.kind, PackKind::Stickers | PackKind::Sounds))
    {
        for i in &p.items {
            let emoji: Vec<&str> = i.all_emoji.iter().map(String::as_str).collect();
            if matches(query, &emoji, &[i.description.as_str(), p.title.as_str()]) {
                push(Pick {
                    what: What::Pack {
                        pack: p.id,
                        object: i.object,
                    },
                    emoji: i.emoji.clone(),
                    description: i.description.clone(),
                    content_type: i.content_type.clone(),
                    saved: None,
                    voice: Voice::of_item(i),
                    shortcode: None,
                });
            }
        }
    }
    out
}

impl Tray {
    /// The tab showing: the one chosen while it is there, else the first.
    fn current(&self, now: &StickerShelf) -> Option<Tab> {
        let tabs = tabs(now);
        self.tab
            .filter(|t| tabs.contains(t))
            .or_else(|| tabs.first().copied())
    }

    fn searching(&self, cx: &App) -> Option<String> {
        let q = self.query.read(cx).value().trim().to_owned();
        (!q.is_empty()).then_some(q)
    }

    /// The stickers the grid shows.
    fn picks(&self, now: &StickerShelf, cx: &App) -> Vec<Pick> {
        match (self.searching(cx), self.current(now)) {
            (Some(q), _) => found(&q, now),
            (None, Some(tab)) => of_tab(tab, now),
            (None, None) => Vec::new(),
        }
    }

    fn choose(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = Some(tab);
        self.query.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    /// Sends the sticker of cell `at`; it pops, then the sheet closes.
    fn send(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let now = shelf(cx).read(cx).now().clone();
        let Some(pick) = self.picks(&now, cx).into_iter().nth(at) else {
            return;
        };
        let chat = self.chat;
        if let songbird_session::SendTarget::Chat(chat) = chat
            && let (Some(shortcode), What::Pack { pack, object }) =
                (pick.shortcode.clone(), pick.what)
        {
            // An emoticon goes where the caret is, as a picture inside the words.
            overlay::close_sheet(window, cx);
            if let Some(insert) = crate::rich::store::store(cx)
                .read(cx)
                .insert_emoticon
                .clone()
            {
                let description = if pick.description.is_empty() {
                    shortcode.trim_matches(':').to_owned()
                } else {
                    pick.description.clone()
                };
                insert(
                    chat,
                    songbird_session::Emoticon {
                        pack,
                        object,
                        shortcode,
                        description,
                    },
                    window,
                    cx,
                );
            }
            return;
        }
        act(cx, move |core| async move {
            match pick.what {
                What::Saved(key) => core.send_saved_sticker(chat, key).await,
                What::Pack { pack, object } => core.send_sticker(chat, Some(pack), object).await,
            }
        });
        if reduced(cx) {
            overlay::close_sheet(window, cx);
            return;
        }
        self.popped = Some(at);
        cx.notify();
        let handle = window.window_handle();
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(POP).await;
            let _closed = handle.update(cx, |_, window, cx| overlay::close_sheet(window, cx));
        })
        .detach();
    }

    /// The menu of cell `at`, at `pos`.
    fn menu(&mut self, at: usize, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let now = shelf(cx).read(cx).now().clone();
        let Some(pick) = self.picks(&now, cx).into_iter().nth(at) else {
            return;
        };
        let key = pick.key();
        let origin: StickerOrigin = key.origin().into();
        let installed = (origin == StickerOrigin::Pack
            && now.packs.iter().any(|p| p.id == key.pack))
        .then_some(key.pack);
        let this = cx.entity().downgrade();
        let mut items = vec![
            item("Send", move |window, cx| {
                let _gone = this.update(cx, |this, cx| this.send(at, window, cx));
            })
            .icon(Icon::Send),
        ];
        if now.favorites.iter().any(|s| s.key == key) {
            items.push(
                item("Remove from Favorites", move |_, cx| {
                    act(
                        cx,
                        move |core| async move { core.unfavorite_sticker(key).await },
                    );
                })
                .icon(Icon::Star),
            );
        } else if matches!(pick.what, What::Saved(_)) {
            // A recent sticker, of any origin, keeps its own artwork and sound.
            items.push(
                item("Add to Favorites", move |_, cx| {
                    act(cx, move |core| async move {
                        core.favorite_saved_sticker(key).await
                    });
                })
                .icon(Icon::Star),
            );
        } else if origin == StickerOrigin::Builtin || installed.is_some() {
            let pack = installed;
            items.push(
                item("Add to Favorites", move |_, cx| {
                    act(cx, move |core| async move {
                        core.favorite_pack_sticker(pack, key.object).await
                    });
                })
                .icon(Icon::Star),
            );
        }
        if pick.voice == Voice::Sound {
            items.push(
                item("Play sound", move |_, cx| {
                    super::hear::play(super::hear::Heard::Saved(key), cx);
                })
                .icon(Icon::Volume),
            );
        }
        if let Some(pack) = installed {
            items.push(
                item("View pack", move |window, cx| {
                    sheet::open(Source::Installed(pack), window, cx);
                })
                .icon(Icon::Layers),
            );
        }
        if self.searching(cx).is_none() && self.current(&now) == Some(Tab::Recent) {
            items.push(
                item("Remove from Recent", move |_, cx| {
                    act(cx, move |core| async move {
                        core.remove_recent_sticker(key).await
                    });
                })
                .icon(Icon::Clock)
                .rule(),
            );
        }
        overlay::menu(pos, items, window, cx);
    }

    /// The arrows move between the stickers; Shift+F10 opens one's menu.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.cells.len();
        if count == 0 {
            return;
        }
        let at = self.cells.iter().position(|h| h.is_focused(window));
        let key = event.keystroke.key.as_str();
        let next = match (key, at) {
            ("right", Some(i)) => (i + 1).min(count - 1),
            ("left", Some(i)) => i.saturating_sub(1),
            ("down", Some(i)) => (i + COLS).min(count - 1),
            ("up", Some(i)) if i >= COLS => i - COLS,
            ("up", Some(_)) => {
                self.query.update(cx, |s, cx| s.focus(window, cx));
                cx.stop_propagation();
                return;
            }
            ("down", None) => 0,
            ("f10", Some(i)) if event.keystroke.modifiers.shift => {
                self.menu(i, window.mouse_position(), window, cx);
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        if let Some(handle) = self.cells.get(next) {
            window.focus(handle, cx);
        }
        cx.stop_propagation();
    }
}

impl Tray {
    /// A tab's button.
    fn tab_button(
        &self,
        i: usize,
        tab: Tab,
        on: bool,
        now: &StickerShelf,
        l: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (label, glyph): (SharedString, AnyElement) = match tab {
            Tab::Recent => (
                "Recent".into(),
                icon(Icon::Clock, 18., l.p.foreground).into_any_element(),
            ),
            Tab::Favorites => (
                "Favorites".into(),
                icon(Icon::Star, 18., l.p.foreground).into_any_element(),
            ),
            Tab::Pack(id) => {
                let pack = now.packs.iter().find(|p| p.id == id);
                let title = pack.map(|p| p.title.clone()).unwrap_or_default();
                let cover = pack.and_then(|p| {
                    p.items
                        .iter()
                        .find(|i| i.object == p.cover)
                        .or_else(|| p.items.first())
                        .map(|i| {
                            (
                                i.object,
                                i.emoji.clone(),
                                i.content_type.starts_with("image/"),
                            )
                        })
                });
                let glyph = match cover {
                    Some((object, emoji, picture)) => {
                        let art = picture
                            .then(|| shelf(cx).update(cx, |s, cx| s.pack_art(id, object, cx)))
                            .flatten();
                        div()
                            .size(px(TAB - 8.))
                            .child(sticker(
                                art.into(),
                                &emoji,
                                TAB - 8.,
                                Voice::Silent,
                                l.p.foreground,
                                cx,
                            ))
                            .into_any_element()
                    }
                    None => icon(Icon::Sticker, 18., l.p.foreground).into_any_element(),
                };
                (title.into(), glyph)
            }
        };
        let tip = label.clone();
        pressable(
            SharedString::from(format!("tray-tab-{i}")),
            Role::Tab,
            label,
            l,
        )
        .aria_selected(on)
        .size(px(TAB))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(l.r.small))
        .when(on, |el| el.bg(c(l.p.accent)))
        .hover(move |s| s.bg(c(l.p.accent)))
        .tooltip(move |_, cx| hint(tip.clone(), cx))
        .on_click(cx.listener(move |this, _, window, cx| this.choose(tab, window, cx)))
        .child(glyph)
        .into_any_element()
    }

    /// A sticker's cell.
    fn cell(
        &self,
        at: usize,
        pick: &Pick,
        count: usize,
        l: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let group = SharedString::from(format!("tray-cell-{at}"));
        let picture = pick.content_type.starts_with("image/");
        let art = if !picture {
            None
        } else if let Some(saved) = &pick.saved {
            shelf(cx).update(cx, |s, cx| s.saved_art(saved, cx))
        } else if let What::Pack { pack, object } = pick.what {
            shelf(cx).update(cx, |s, cx| s.pack_art(pack, object, cx))
        } else {
            None
        };
        let sound = pick.voice == Voice::Sound;
        let glyph = sticker(art.into(), &pick.emoji, ART, pick.voice, l.p.foreground, cx);
        let inner = div()
            .size(px(ART))
            .flex()
            .items_center()
            .justify_center()
            .group_hover(group.clone(), |s| s.size(px(ART_HOVER)))
            .child(glyph);
        let inner: AnyElement = if self.popped == Some(at) && !reduced(cx) {
            inner
                .with_animation(("tray-pop", at), Animation::new(POP), |el, t| {
                    el.size(px(ART + POP_GROW * (PI * t).sin()))
                })
                .into_any_element()
        } else {
            inner.into_any_element()
        };
        let label = if sound {
            format!("{}, plays a sound", spoken(&pick.emoji, &pick.description))
        } else {
            spoken(&pick.emoji, &pick.description)
        };
        let tip: SharedString = if pick.description.trim().is_empty() {
            pick.emoji.clone().into()
        } else {
            pick.description.clone().into()
        };
        let handle = self
            .cells
            .get(at)
            .cloned()
            .unwrap_or_else(|| cx.focus_handle());
        let key = pick.key();
        div()
            .id(SharedString::from(format!(
                "tray-{}-{}-{}",
                hex(&key.pack),
                key.object,
                hex(&key.art)
            )))
            .group(group)
            .role(Role::Button)
            .aria_label(SharedString::from(label))
            .aria_position_in_set(at + 1)
            .aria_size_of_set(count)
            .track_focus(&handle)
            .cursor_pointer()
            .size(px(CELL))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .relative()
            .rounded(px(l.r.small))
            .hover(move |s| s.bg(c(l.p.accent)))
            .focus_visible(move |s| s.shadow(ring(l)))
            .tooltip(move |_, cx| hint(tip.clone(), cx))
            .on_click(cx.listener(move |this, _, window, cx| this.send(at, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.menu(at, event.position, window, cx);
                }),
            )
            .child(inner)
            .into_any_element()
    }
}

impl Render for Tray {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let now = shelf(cx).read(cx).now().clone();
        let tabs = tabs(&now);
        let current = self.current(&now);
        let searching = self.searching(cx);
        let picks = self.picks(&now, cx);
        // One focus handle per cell, each a stop for Tab.
        self.cells.truncate(picks.len());
        while self.cells.len() < picks.len() {
            self.cells.push(cx.focus_handle().tab_stop(true));
        }
        if self.popped.is_some_and(|p| p >= picks.len()) {
            self.popped = None;
        }

        let count = tabs.len();
        let mut row: Vec<AnyElement> = tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let on = searching.is_none() && Some(*t) == current;
                self.tab_button(i, *t, on, &now, l, cx)
            })
            .collect();
        row.push(
            pressable("tray-mine", Role::Button, "My stickers", l)
                .size(px(TAB))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(l.r.small))
                .hover(move |s| s.bg(c(l.p.accent)))
                .tooltip(|_, cx| hint("My stickers", cx))
                .on_click(|_, window, cx| {
                    overlay::close_sheet(window, cx);
                    super::my_stickers(window, cx);
                })
                .child(icon(Icon::Plus, 18., l.p.foreground))
                .into_any_element(),
        );
        let tab_row = div()
            .id("tray-tabs")
            .role(Role::TabList)
            .aria_label("Sticker tabs")
            .aria_size_of_set(count)
            .px_4()
            .flex()
            .flex_none()
            .gap_1()
            .overflow_x_scroll()
            .children(row);

        let heading: Option<AnyElement> = match (&searching, current) {
            (Some(_), _) => None,
            (None, Some(Tab::Pack(id))) => now.packs.iter().find(|p| p.id == id).map(|p| {
                div()
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        text(p.title.clone(), dt::font::SMALL, 18., l.p.muted_foreground)
                            .flex_1()
                            .min_w_0()
                            .text_ellipsis(),
                    )
                    .child(
                        button("tray-view-pack", "View pack")
                            .ghost()
                            .small()
                            .on_click(move |_, window, cx| {
                                sheet::open(Source::Installed(id), window, cx);
                            }),
                    )
                    .into_any_element()
            }),
            (None, Some(Tab::Recent)) if now.favorites.is_empty() => Some(
                footnote("Right-click a sticker to add it to Favorites.", l).into_any_element(),
            ),
            _ => None,
        };

        let total = picks.len();
        let grid: AnyElement = if tabs.is_empty() && searching.is_none() {
            empty_state(
                Icon::Sticker,
                "No stickers yet",
                "Open a sticker someone sent you, or a pack link, and add its pack. You can also make your own pack from pictures.",
                Some(
                    button("tray-empty-mine", "My stickers")
                        .small()
                        .on_click(|_, window, cx| {
                            overlay::close_sheet(window, cx);
                            super::my_stickers(window, cx);
                        })
                        .into_any_element(),
                ),
                l,
            )
            .into_any_element()
        } else if picks.is_empty() {
            empty_state(
                Icon::Search,
                "No stickers found",
                "Try another emoji or word.",
                None,
                l,
            )
            .into_any_element()
        } else {
            let cells: Vec<AnyElement> = picks
                .iter()
                .enumerate()
                .map(|(i, p)| self.cell(i, p, total, l, cx))
                .collect();
            div()
                .id("tray-grid")
                .role(Role::Grid)
                .aria_label(if searching.is_some() {
                    "Stickers found"
                } else {
                    "Stickers"
                })
                .px_4()
                .pb_2()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(cells)
                .into_any_element()
        };

        div()
            .id("tray")
            .h(px(HEIGHT))
            .flex()
            .flex_col()
            .gap_2()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.key(event, window, cx);
            }))
            .child(
                div()
                    .px_4()
                    .flex_none()
                    .child(search_field(&self.query, "Search stickers", l)),
            )
            .child(tab_row)
            .children(heading)
            .child(
                div()
                    .id("tray-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(grid),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_finds_by_emoji_or_by_every_word() {
        assert!(matches("❤", &["❤️"], &[]));
        assert!(matches("🎉 party", &["🎉"], &[]));
        assert!(!matches("🎉", &["🙂"], &["party"]));
        assert!(matches("happy owl", &["🦉"], &["A happy owl", "Birds"]));
        assert!(matches("OWL birds", &["🦉"], &["A happy owl", "Birds"]));
        assert!(!matches("sad owl", &["🦉"], &["A happy owl"]));
        assert!(!matches("   ", &["🦉"], &["owl"]));
    }
}
