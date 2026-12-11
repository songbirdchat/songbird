//! The sticker, GIF and emoji picker (MSG-57, GAP-26), a sheet over the conversation:
//!
//! - **Stickers**: the built-in "Songbird friends", then the installed sticker packs with their
//!   artwork and the sound-sticker packs; a press sends.
//! - **GIFs**: trending until something is typed, then a search after a 350 ms pause, through
//!   Songbird's privacy proxy; a press fetches the GIF and sends it as an encrypted photo.
//! - **Emoji**: every emoji, by group or searched by name, put into the composer where the
//!   conversation gave [`super::on_insert`]. Without it the tab isn't there.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Image, ImageSource, ObjectFit, Pixels, Point, Role,
    SharedString, Window, div, img, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{
    BUILTIN_PACK_NAME, BUILTIN_STICKERS, Gif, MAX_GIF_QUERY, PackInfo, PackKind,
};

use super::bubbles::{pressable, reduced};
use super::store::store;
use crate::core::model::{attempt, core, image_of, run};
use crate::design::{
    Icon, Look, button, c, empty_state, look, overlay, search_field, section_title, segmented,
    spinner, text, toast,
};

/// The sheet's width.
const SHEET_W: f32 = 480.;
/// The height of what scrolls under the tabs.
const BODY_H: f32 = 420.;
/// A sticker's cell.
const STICKER: f32 = 96.;
/// An emoji's cell.
const EMOJI: f32 = 40.;
/// A GIF tile's width: two to a row.
const GIF_W: f32 = 214.;
/// The pause after typing before a search.
const PAUSE: Duration = Duration::from_millis(350);
/// The most emoji a search shows.
const MAX_FOUND: usize = 240;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Stickers,
    Gifs,
    Emoji,
}

/// GIF results as they stand.
enum Gifs {
    Loading,
    Failed,
    Shown { gifs: Vec<Gif>, next: Option<u32> },
}

struct Picker {
    chat: [u8; 16],
    tab: Tab,
    /// The installed packs, once the core answered.
    packs: Option<Vec<PackInfo>>,
    query: Entity<InputState>,
    /// Counts searches, so only the latest one's answer is shown.
    asked: u64,
    gifs: Gifs,
    /// A next page is being fetched.
    more: bool,
    /// Still frames by path: `None` while one is fetched or when it couldn't be.
    stills: HashMap<String, Option<Arc<Image>>>,
    find: Entity<InputState>,
    group: emojis::Group,
}

/// Opens the picker for `chat` on `first` (Emoji only where the conversation takes it). It
/// is a sheet, so it doesn't hang from the button at `_at`.
pub(super) fn open(
    chat: [u8; 16],
    first: Tab,
    _at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let first = if tabs(cx).contains(&first) {
        first
    } else {
        Tab::Stickers
    };
    let view = cx.new(|cx| {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search GIFs"));
        cx.subscribe_in(
            &query,
            window,
            |this: &mut Picker, _, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    this.typed(cx);
                }
            },
        )
        .detach();
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search emoji"));
        cx.subscribe_in(
            &find,
            window,
            |_: &mut Picker, _, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            },
        )
        .detach();
        let mut this = Picker {
            chat,
            tab: first,
            packs: None,
            query,
            asked: 0,
            gifs: Gifs::Loading,
            more: false,
            stills: HashMap::new(),
            find,
            group: emojis::Group::SmileysAndEmotion,
        };
        this.load_packs(cx);
        // A search's stills are many and seen once: they go with the picker.
        cx.on_release(|this: &mut Picker, cx| {
            for (_, still) in this.stills.drain() {
                if let Some(still) = still {
                    crate::core::model::release_image(still, cx);
                }
            }
        })
        .detach();
        this
    });
    overlay::sheet_wide(tab_label(first), view.into(), SHEET_W, window, cx);
}

/// The tabs there are: Emoji only where the conversation takes them.
fn tabs(cx: &mut App) -> Vec<Tab> {
    let mut tabs = vec![Tab::Stickers, Tab::Gifs];
    if store(cx).read(cx).insert.is_some() {
        tabs.push(Tab::Emoji);
    }
    tabs
}

fn tab_label(tab: Tab) -> SharedString {
    match tab {
        Tab::Stickers => "Stickers".into(),
        Tab::Gifs => "GIFs".into(),
        Tab::Emoji => "Emoji".into(),
    }
}

/// A group's name, as the emoji tabs read it.
fn group_name(group: emojis::Group) -> &'static str {
    use emojis::Group as G;
    match group {
        G::SmileysAndEmotion => "Smileys and emotion",
        G::PeopleAndBody => "People and body",
        G::AnimalsAndNature => "Animals and nature",
        G::FoodAndDrink => "Food and drink",
        G::TravelAndPlaces => "Travel and places",
        G::Activities => "Activities",
        G::Objects => "Objects",
        G::Symbols => "Symbols",
        G::Flags => "Flags",
    }
}

/// The emoji whose name or shortcodes hold every word of `query`, at most [`MAX_FOUND`].
fn found(query: &str) -> Vec<&'static emojis::Emoji> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    emojis::iter()
        .filter(|e| {
            let name = e.name().to_lowercase();
            words.iter().all(|w| {
                name.contains(w.as_str()) || e.shortcodes().any(|s| s.contains(w.as_str()))
            })
        })
        .take(MAX_FOUND)
        .collect()
}

impl Picker {
    fn load_packs(&mut self, cx: &mut Context<Self>) {
        run(
            cx,
            |core| async move { core.packs().await },
            |this: &mut Self, packs, cx| {
                this.packs = Some(packs.unwrap_or_else(|e| {
                    log::warn!("packs: {e}");
                    Vec::new()
                }));
                cx.notify();
            },
        );
    }

    fn choose(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        match tab {
            Tab::Gifs => {
                if matches!(self.gifs, Gifs::Loading) && self.asked == 0 {
                    self.search(cx);
                }
                self.query.update(cx, |s, cx| s.focus(window, cx));
            }
            Tab::Emoji => self.find.update(cx, |s, cx| s.focus(window, cx)),
            Tab::Stickers => {}
        }
        cx.notify();
    }

    /// The search changed: search again after a pause, so each key doesn't.
    fn typed(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        let asked = self.asked;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _gone = this.update(cx, |this, cx| {
                if this.asked == asked {
                    this.search(cx);
                }
            });
        })
        .detach();
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        let asked = self.asked;
        let query: String = self
            .query
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(MAX_GIF_QUERY)
            .collect();
        self.gifs = Gifs::Loading;
        cx.notify();
        run(
            cx,
            move |core| async move { core.gifs(query, 0).await },
            move |this: &mut Self, page, cx| {
                if this.asked != asked {
                    return;
                }
                this.gifs = match page {
                    Ok(page) => Gifs::Shown {
                        gifs: page.gifs,
                        next: page.next,
                    },
                    Err(e) => {
                        log::warn!("gifs: {e}");
                        Gifs::Failed
                    }
                };
                cx.notify();
            },
        );
    }

    fn more(&mut self, cx: &mut Context<Self>) {
        let Gifs::Shown {
            next: Some(offset), ..
        } = self.gifs
        else {
            return;
        };
        if self.more {
            return;
        }
        self.more = true;
        let asked = self.asked;
        let query: String = self
            .query
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(MAX_GIF_QUERY)
            .collect();
        cx.notify();
        run(
            cx,
            move |core| async move { core.gifs(query, offset).await },
            move |this: &mut Self, page, cx| {
                this.more = false;
                if this.asked == asked
                    && let Ok(page) = page
                    && let Gifs::Shown { gifs, next } = &mut this.gifs
                {
                    let seen: std::collections::HashSet<String> =
                        gifs.iter().map(|g| g.id.clone()).collect();
                    gifs.extend(page.gifs.into_iter().filter(|g| !seen.contains(&g.id)));
                    *next = page.next;
                }
                cx.notify();
            },
        );
    }

    /// A GIF's still frame; the first ask fetches it.
    fn still(&mut self, path: &str, cx: &mut Context<Self>) -> Option<Arc<Image>> {
        if let Some(still) = self.stills.get(path) {
            return still.clone();
        }
        self.stills.insert(path.to_owned(), None);
        let key = path.to_owned();
        let asked = path.to_owned();
        run(
            cx,
            move |core| async move { core.gif_file(asked).await },
            move |this: &mut Self, bytes, cx| {
                this.stills.insert(key, bytes.ok().and_then(image_of));
                cx.notify();
            },
        );
        None
    }

    fn sticker(
        &self,
        pack: Option<[u8; 16]>,
        object: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chat = self.chat;
        overlay::close_sheet(window, cx);
        attempt(cx, "Couldn't send the sticker.", move |core| async move {
            core.send_sticker(chat, pack, object).await
        });
    }

    fn gif(&self, gif: &Gif, window: &mut Window, cx: &mut Context<Self>) {
        let chat = self.chat;
        let path = gif.gif.clone();
        overlay::close_sheet(window, cx);
        toast::show("Sending GIF…", cx);
        let core = core(cx);
        let work = Arc::clone(&core);
        let task = core.spawn(async move {
            let bytes = work
                .gif_file(path)
                .await
                .map_err(|_| "The GIF couldn't be fetched.")?;
            let file = super::files::photo(&bytes, "GIF.gif", true)
                .ok_or("The GIF couldn't be fetched.")?;
            work.send_files(chat, vec![file], String::new())
                .await
                .map_err(|e| {
                    log::warn!("send gif: {e}");
                    "Couldn't send the GIF."
                })
        });
        cx.spawn(async move |_, cx| {
            if let Ok(Err(problem)) = task.await {
                cx.update(|cx| toast::show(problem, cx));
            }
        })
        .detach();
    }

    fn insert(&self, emoji: &str, window: &mut Window, cx: &mut Context<Self>) {
        let insert = store(cx).read(cx).insert.clone();
        overlay::close_sheet(window, cx);
        if let Some(insert) = insert {
            insert(self.chat, emoji, window, cx);
        }
    }
}

/// A cell of a grid: pressable, its label read, the glyph or picture inside drawn only.
fn cell(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    side: f32,
    l: Look,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    pressable(id, Role::Button, label, l)
        .size(px(side))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(l.r.small))
        .hover(move |s| s.bg(c(l.p.accent)))
}

impl Picker {
    fn stickers(&mut self, l: Look, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let mut body = div().flex().flex_col().gap_1();
        let builtin = BUILTIN_STICKERS.iter().enumerate().map(|(i, emoji)| {
            let object = u32::try_from(i).unwrap_or_default();
            cell(
                SharedString::from(format!("sticker-{i}")),
                format!("Sticker {emoji}"),
                STICKER,
                l,
            )
            .on_click(
                cx.listener(move |this, _, window, cx| this.sticker(None, object, window, cx)),
            )
            .child(text(*emoji, 56., 64., l.p.foreground))
            .into_any_element()
        });
        body = body
            .child(section_title(BUILTIN_PACK_NAME, l))
            .child(div().px_4().flex().flex_wrap().gap_1().children(builtin));
        match &self.packs {
            None => {
                body = body.child(div().py_4().flex().justify_center().child(spinner(
                    20.,
                    l,
                    reduced(cx),
                )))
            }
            Some(packs) => {
                let packs: Vec<PackInfo> = packs
                    .iter()
                    .filter(|p| {
                        matches!(p.kind, PackKind::Stickers | PackKind::Sounds)
                            && !p.items.is_empty()
                    })
                    .cloned()
                    .collect();
                for pack in packs {
                    let sounds = pack.kind == PackKind::Sounds;
                    let title = if sounds {
                        format!("{} · sound stickers", pack.title)
                    } else {
                        pack.title.clone()
                    };
                    let id = pack.id;
                    let items = pack.items.iter().map(|item| {
                        let object = item.object;
                        let label = if sounds {
                            format!("{}, plays a sound", item.emoji)
                        } else {
                            format!("Sticker {} from {}", item.emoji, pack.title)
                        };
                        let art = if sounds {
                            None
                        } else {
                            store(cx).update(cx, |s, cx| s.art(id, object, cx))
                        };
                        let inside = match art {
                            Some(art) => img(ImageSource::Image(art))
                                .size(px(STICKER - 16.))
                                .object_fit(ObjectFit::Contain)
                                .into_any_element(),
                            None => text(item.emoji.clone(), 44., 52., l.p.foreground)
                                .into_any_element(),
                        };
                        cell(
                            SharedString::from(format!(
                                "pack-{}-{object}",
                                crate::shell::nav::hex(&id)
                            )),
                            label,
                            STICKER,
                            l,
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.sticker(Some(id), object, window, cx)
                        }))
                        .child(inside)
                        .into_any_element()
                    });
                    body = body.child(section_title(title, l)).child(
                        div()
                            .px_4()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .children(items.collect::<Vec<_>>()),
                    );
                }
            }
        }
        body.child(
            div().px_4().py_3().child(
                button("picker-packs", "Stickers and packs")
                    .ghost()
                    .small()
                    .on_click(|_, window, cx| {
                        overlay::close_sheet(window, cx);
                        super::packs::open(window, cx);
                    }),
            ),
        )
        .into_any_element()
    }

    fn gifs_tab(&mut self, l: Look, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let results = match &self.gifs {
            Gifs::Loading => div()
                .h(px(BODY_H - 120.))
                .flex()
                .items_center()
                .justify_center()
                .child(spinner(24., l, reduced(cx)))
                .into_any_element(),
            Gifs::Failed => empty_state(
                Icon::WifiOff,
                "GIFs couldn't be loaded",
                "Try again in a moment.",
                Some(
                    button("gifs-retry", "Try again")
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| this.search(cx)))
                        .into_any_element(),
                ),
                l,
            )
            .into_any_element(),
            Gifs::Shown { gifs, .. } if gifs.is_empty() => {
                empty_state(Icon::Search, "No GIFs found", "Try another word.", None, l)
                    .into_any_element()
            }
            Gifs::Shown { gifs, next } => {
                let gifs = gifs.clone();
                let has_next = next.is_some();
                let count = gifs.len();
                let tiles = gifs.into_iter().enumerate().map(|(i, gif)| {
                    #[allow(clippy::cast_precision_loss, reason = "a tile's shape")]
                    let ratio =
                        (gif.width.max(1) as f32 / gif.height.max(1) as f32).clamp(0.6, 1.8);
                    let still = self.still(&gif.still, cx);
                    let picture = match still {
                        Some(still) => img(ImageSource::Image(still))
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                            .into_any_element(),
                        None => div().into_any_element(),
                    };
                    pressable(
                        SharedString::from(format!("gif-{}", gif.id)),
                        Role::Button,
                        "GIF",
                        l,
                    )
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .w(px(GIF_W))
                    .h(px(GIF_W / ratio))
                    .rounded(px(l.r.small))
                    .overflow_hidden()
                    .bg(c(l.p.secondary))
                    .on_click(cx.listener(move |this, _, window, cx| this.gif(&gif, window, cx)))
                    .child(picture)
                    .into_any_element()
                });
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .px_4()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .children(tiles.collect::<Vec<_>>()),
                    )
                    .when(has_next, |el| {
                        el.child(
                            div().flex().justify_center().child(
                                button(
                                    "gifs-more",
                                    if self.more { "Loading…" } else { "More GIFs" },
                                )
                                .small()
                                .disabled(self.more)
                                .on_click(cx.listener(|this, _, _, cx| this.more(cx))),
                            ),
                        )
                    })
                    .into_any_element()
            }
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().px_4().child(search_field(&self.query, "Search GIFs", l)))
            .child(results)
            .child(div().px_4().pb_2().child(super::packs::privacy_note(
                "Searches go through Songbird's privacy proxy: the GIF provider never sees who you are. A GIF you send is encrypted like any photo.",
                l,
            )))
            .into_any_element()
    }

    fn emoji_tab(&mut self, l: Look, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let query = self.find.read(cx).value().to_string();
        let searching = !query.trim().is_empty();
        let shown: Vec<&'static emojis::Emoji> = if searching {
            found(&query)
        } else {
            self.group.emojis().collect()
        };
        let count = shown.len();
        let cells = shown.into_iter().enumerate().map(|(i, e)| {
            let glyph = e.as_str();
            cell(SharedString::from(format!("emoji-{i}")), e.name(), EMOJI, l)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .on_click(cx.listener(move |this, _, window, cx| this.insert(glyph, window, cx)))
                .child(text(glyph, 26., 32., l.p.foreground))
                .into_any_element()
        });
        let groups: Vec<emojis::Group> = emojis::Group::iter().collect();
        let size = groups.len();
        let group_tabs = groups.into_iter().enumerate().map(|(i, group)| {
            let on = !searching && group == self.group;
            let first = group.emojis().next().map_or("", emojis::Emoji::as_str);
            pressable(
                SharedString::from(format!("emoji-group-{i}")),
                Role::Tab,
                group_name(group),
                l,
            )
            .aria_selected(on)
            .aria_position_in_set(i + 1)
            .aria_size_of_set(size)
            .size(px(36.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(l.r.small))
            .when(on, |el| el.bg(c(l.p.accent)))
            .hover(move |s| s.bg(c(l.p.accent)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.group = group;
                this.find.update(cx, |s, cx| s.set_value("", window, cx));
                cx.notify();
            }))
            .child(text(first, 20., 24., l.p.foreground))
            .into_any_element()
        });
        let grid = if count == 0 {
            empty_state(Icon::Search, "No emoji found", "Try another word.", None, l)
                .into_any_element()
        } else {
            div()
                .px_4()
                .flex()
                .flex_wrap()
                .children(cells.collect::<Vec<_>>())
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .px_4()
                    .child(search_field(&self.find, "Search emoji", l)),
            )
            .child(
                div()
                    .id("emoji-groups")
                    .role(Role::TabList)
                    .aria_label("Emoji groups")
                    .px_4()
                    .flex()
                    .gap_1()
                    .children(group_tabs.collect::<Vec<_>>()),
            )
            .child(section_title(
                if searching {
                    "Found"
                } else {
                    group_name(self.group)
                },
                l,
            ))
            .child(grid)
            .into_any_element()
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let tabs = tabs(cx);
        if !tabs.contains(&self.tab) {
            self.tab = Tab::Stickers;
        }
        let chosen = tabs.iter().position(|t| *t == self.tab).unwrap_or_default();
        let labels: Vec<SharedString> = tabs.iter().map(|t| tab_label(*t)).collect();
        let this = cx.entity().downgrade();
        let choose = move |i: usize, window: &mut Window, cx: &mut App| {
            let tab = tabs.get(i).copied().unwrap_or(Tab::Stickers);
            let _gone = this.update(cx, |this, cx| this.choose(tab, window, cx));
        };
        let body = match self.tab {
            Tab::Stickers => self.stickers(l, cx),
            Tab::Gifs => self.gifs_tab(l, cx),
            Tab::Emoji => self.emoji_tab(l, cx),
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(dt::font::BODY_DESKTOP))
            .child(div().px_4().child(segmented(
                "picker-tabs",
                "Stickers, GIFs and emoji",
                &labels,
                chosen,
                l,
                choose,
            )))
            .child(
                div()
                    .id("picker-body")
                    .h(px(BODY_H))
                    .overflow_y_scroll()
                    .child(body),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_are_found_by_every_word() {
        let hearts = found("red heart");
        assert!(
            hearts.iter().any(|e| e.as_str() == "❤️"),
            "{:?}",
            hearts.iter().map(|e| e.name()).collect::<Vec<_>>()
        );
        assert!(found("owl").iter().any(|e| e.as_str() == "🦉"));
        assert!(found("   ").is_empty());
        assert!(found("zzqqxx").is_empty());
    }
}
