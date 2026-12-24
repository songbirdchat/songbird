//! The sticker and GIF picker, a sheet over the conversation, as WhatsApp's:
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
const CATEGORIES: &[(&str, &str)] = &[
    ("🔥  Trending", ""),
    ("😂  Funny", "funny"),
    ("❤️  Love", "love"),
    ("👋  Hello", "hello"),
    ("🥳  Celebrate", "celebrate"),
    ("👏  Bravo", "applause"),
    ("🤗  Hugs", "hug"),
    ("🥹  Thanks", "thank you"),
    ("😮  Wow", "surprised"),
    ("😢  Sad", "sad"),
    ("🙄  Seriously?", "eye roll"),
    ("😤  Angry", "angry"),
    ("🐾  Cute", "cute animals"),
    ("🎂  Birthday", "happy birthday"),
    ("🌙  Good night", "good night"),
];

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
    chat: songbird_session::SendTarget,
    tab: Tab,
    tray: Entity<Tray>,
    query: Entity<InputState>,
    /// Counts searches, so only the latest one's answer is shown.
    asked: u64,
    gifs: Gifs,
    preview: Option<Gif>,
    file: Option<Vec<u8>>,
    failed_preview: bool,
    /// A next page is being fetched.
    more: bool,
    /// Still frames by path: `None` while one is fetched or when it couldn't be.
    stills: HashMap<String, Option<Arc<Image>>>,
}

/// Opens the picker for `chat` on `first`. It is a sheet, so it doesn't hang from the button
/// at `_at`.
pub(super) fn open(
    chat: songbird_session::SendTarget,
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
            preview: None,
            file: None,
            failed_preview: false,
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
        self.preview = None;
        self.file = None;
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
        self.gifs = Gifs::Loading;
        self.more = false;
        cx.notify();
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
        self.stills.clear();
        cx.notify();
        run(
            cx,
            move |core| async move { core.gifs(query, 0).await },
            move |this: &mut Self, page, cx| {
                if this.asked != asked {
                    return;
                }
                this.gifs = match page {
                    Ok(mut page) => {
                        let mut seen = std::collections::HashSet::new();
                        page.gifs.retain(|g| seen.insert(g.id.clone()));
                        Gifs::Shown {
                            gifs: page.gifs,
                            next: page.next,
                        }
                    }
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
                if this.asked != asked {
                    return;
                }
                this.more = false;
                if let Ok(page) = page
                    && let Gifs::Shown { gifs, next } = &mut this.gifs
                {
                    let mut seen: std::collections::HashSet<String> =
                        gifs.iter().map(|g| g.id.clone()).collect();
                    gifs.extend(page.gifs.into_iter().filter(|g| seen.insert(g.id.clone())));
                    *next = page.next.filter(|n| *n > offset && *n < 5000);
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
                if this.stills.contains_key(&key) {
                    this.stills.insert(key, bytes.ok().and_then(image_of));
                }
                cx.notify();
            },
        );
        None
    }

    fn preview_gif(&mut self, gif: Gif, cx: &mut Context<Self>) {
        self.failed_preview = false;
        self.file = None;
        self.preview = Some(gif.clone());
        let path = gif.gif.clone();
        cx.notify();
        run(
            cx,
            move |core| async move { core.gif_file(path).await },
            move |this, result, cx| {
                if this
                    .preview
                    .as_ref()
                    .is_none_or(|current| current.gif != gif.gif)
                {
                    return;
                }
                if let Ok(bytes) = result
                    && bytes.starts_with(b"GIF8")
                {
                    this.stills.insert(gif.gif, image_of(bytes.clone()));
                    this.file = Some(bytes);
                } else {
                    this.failed_preview = true;
                }
                cx.notify();
            },
        );
    }

    fn send_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bytes) = self.file.take() else {
            return;
        };
        let chat = self.chat;
        overlay::close_sheet(window, cx);
        toast::show("Sending GIF…", cx);
        let core = core(cx);
        let work = Arc::clone(&core);
        let task = core.spawn(async move {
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
        if let Some(gif) = self.preview.clone() {
            let path = if reduced(cx) { &gif.still } else { &gif.gif };
            let picture = self.stills.get(path).cloned().flatten();
            return div()
                .px_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .h(px(BODY_H - 66.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when_some(picture, |el, data| {
                            el.child(
                                img(ImageSource::Image(data))
                                    .id("gif-preview")
                                    .size_full()
                                    .object_fit(ObjectFit::Contain),
                            )
                        })
                        .when(self.file.is_none() && !self.failed_preview, |el| {
                            el.child(spinner(24., l, reduced(cx)))
                        })
                        .when(self.failed_preview, |el| {
                            el.child(button("gif-retry", "Retry preview").on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.preview_gif(gif.clone(), cx)
                                }),
                            ))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(button("gif-back", "Back").on_click(cx.listener(
                            |this, _, _, cx| {
                                if let Some(gif) = this.preview.take() {
                                    this.stills.remove(&gif.gif);
                                }
                                this.file = None;
                                cx.notify();
                            },
                        )))
                        .child(
                            button("gif-send", "Send GIF")
                                .primary()
                                .disabled(self.file.is_none())
                                .on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.send_preview(window, cx)
                                    }),
                                ),
                        ),
                )
                .into_any_element();
        }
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
                        "Preview GIF",
                        l,
                    )
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .w(px(GIF_W))
                    .h(px(GIF_W / ratio))
                    .rounded(px(l.r.small))
                    .overflow_hidden()
                    .bg(c(l.p.secondary))
                    .on_click(cx.listener(move |this, _, _, cx| this.preview_gif(gif.clone(), cx)))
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
            .child(
                div()
                    .px_4()
                    .child(search_field(&self.query, "Search GIFs", l)),
            )
            .child(
                div()
                    .id("gif-categories")
                    .px_4()
                    .flex()
                    .overflow_x_scroll()
                    .gap_1()
                    .children(CATEGORIES.iter().enumerate().map(|(i, &(label, term))| {
                        let chosen = self
                            .query
                            .read(cx)
                            .value()
                            .trim()
                            .eq_ignore_ascii_case(term);
                        let chip =
                            button(("gif-category", i), label)
                                .small()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.query.update(cx, |s, cx| s.set_value(term, window, cx));
                                    cx.notify();
                                }));
                        div().flex_none().child(if chosen {
                            chip.primary()
                        } else {
                            chip.outline()
                        })
                    })),
            )
            .child(
                div()
                    .id((
                        "gif-results",
                        usize::try_from(self.asked).unwrap_or_default(),
                    ))
                    .h(px(BODY_H - 138.))
                    .overflow_y_scroll()
                    .child(results),
            )
            .child(div().px_4().pb_2().child(super::stickers::privacy_note(
                "Powered by GIPHY  ·  Private search via Songbird",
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
