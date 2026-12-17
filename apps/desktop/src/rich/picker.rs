//! The sticker and GIF picker (MSG-57, D-0344), a sheet over the conversation, as WhatsApp's:
//! emoji come from the system (`emoji.rs`).
//!
//! - **Stickers**: the tray (`stickers/tray.rs`): search, Recent, Favorites and the added
//!   packs; a press sends.
//! - **GIFs**: trending until something is typed, then a search after a 350 ms pause, through
//!   Songbird's privacy proxy; a press fetches the GIF and sends it as an encrypted photo.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Image, ImageSource, ObjectFit, Pixels, Point, Role,
    SharedString, Window, div, img, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{Gif, MAX_GIF_QUERY};

use super::bubbles::{pressable, reduced};
use super::stickers::tray::{self, Tray};
use crate::core::model::{core, image_of, run};
use crate::design::{
    Icon, Look, button, c, empty_state, look, overlay, search_field, segmented, spinner, toast,
};

/// The sheet's width.
const SHEET_W: f32 = 480.;
/// The height of what scrolls under the tabs.
const BODY_H: f32 = tray::HEIGHT;
/// A GIF tile's width: two to a row.
const GIF_W: f32 = 214.;
/// The pause after typing before a search.
const PAUSE: Duration = Duration::from_millis(350);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Stickers,
    Gifs,
}

/// The tabs, in order.
const TABS: [Tab; 2] = [Tab::Stickers, Tab::Gifs];

/// GIF results as they stand.
enum Gifs {
    Loading,
    Failed,
    Shown { gifs: Vec<Gif>, next: Option<u32> },
}

struct Picker {
    chat: [u8; 16],
    tab: Tab,
    tray: Entity<Tray>,
    query: Entity<InputState>,
    /// Counts searches, so only the latest one's answer is shown.
    asked: u64,
    gifs: Gifs,
    /// A next page is being fetched.
    more: bool,
    /// Still frames by path: `None` while one is fetched or when it couldn't be.
    stills: HashMap<String, Option<Arc<Image>>>,
}

/// Opens the picker for `chat` on `first`. It is a sheet, so it doesn't hang from the button
/// at `_at`.
pub(super) fn open(
    chat: [u8; 16],
    first: Tab,
    _at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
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
        let tray = tray::new(chat, window, cx);
        let mut this = Picker {
            chat,
            tab: first,
            tray,
            query,
            asked: 0,
            gifs: Gifs::Loading,
            more: false,
            stills: HashMap::new(),
        };
        if first == Tab::Gifs {
            this.search(cx);
        }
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

fn tab_label(tab: Tab) -> SharedString {
    match tab {
        Tab::Stickers => "Stickers".into(),
        Tab::Gifs => "GIFs".into(),
    }
}

impl Picker {
    fn choose(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        match tab {
            Tab::Gifs => {
                if matches!(self.gifs, Gifs::Loading) && self.asked == 0 {
                    self.search(cx);
                }
                self.query.update(cx, |s, cx| s.focus(window, cx));
            }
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
}

impl Picker {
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
            .child(div().px_4().pb_2().child(super::stickers::privacy_note(
                "Searches go through Songbird's privacy proxy: the GIF provider never sees who you are. A GIF you send is encrypted like any photo.",
                l,
            )))
            .into_any_element()
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let chosen = TABS.iter().position(|t| *t == self.tab).unwrap_or_default();
        let labels: Vec<SharedString> = TABS.iter().map(|t| tab_label(*t)).collect();
        let this = cx.entity().downgrade();
        let choose = move |i: usize, window: &mut Window, cx: &mut App| {
            let tab = TABS.get(i).copied().unwrap_or(Tab::Stickers);
            let _gone = this.update(cx, |this, cx| this.choose(tab, window, cx));
        };
        let body = match self.tab {
            // The tray scrolls its own grid under its search and tabs.
            Tab::Stickers => self.tray.clone().into_any_element(),
            Tab::Gifs => div()
                .id("picker-body")
                .h(px(BODY_H))
                .overflow_y_scroll()
                .child(self.gifs_tab(l, cx))
                .into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(dt::font::BODY_DESKTOP))
            .child(div().px_4().child(segmented(
                "picker-tabs",
                "Stickers and GIFs",
                &labels,
                chosen,
                l,
                choose,
            )))
            .child(body)
    }
}
