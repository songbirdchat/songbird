//! The pack sheet (D-0333): a pack opened from its link, a card, the tray or an older
//! sticker that still names its pack. It is fetched with no account and nothing is kept
//! until **Add** (which then reads Added, with a check). Copy link and Send to chat share it;
//! an added pack can be removed. A sticker pressed in the grid shows large.
//!
//! Also the sheet of one sticker of no pack, pressed in a chat: shown large, with Add to
//! Favorites and Add to my pack….

use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FontWeight, Role, SharedString,
    Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{ChatKind, MessageItem, PackPreview};

use super::art::{Voice, sticker};
use super::hear::{self, Heard};
use super::shelf::shelf;
use super::{act, copy_link, said, spoken};
use crate::core::model::{core, model, run, send};
use crate::design::{
    Icon, Look, button, c, empty_state, hint, icon, look, overlay, search_field, tag, text, toast,
};
use crate::rich::bubbles::{pressable, progress_ring, reduced};
use crate::rich::store::Progress;
use crate::shell::nav;

/// The sheet's width.
const WIDTH: f32 = 520.;
/// A sticker's cell in the grid, and its artwork.
const CELL: f32 = 88.;
const ART: f32 = 72.;
/// A sticker shown large.
const BIG: f32 = 220.;
/// The cover's square.
const COVER: f32 = 72.;
/// How often the fetch's progress is read.
const TICK: Duration = Duration::from_millis(150);
/// The most chats Send to chat lists.
const MOST_CHATS: usize = 40;

/// What a sheet opens.
#[derive(Debug, Clone)]
pub enum Source {
    /// A pack link.
    Link(String),
    /// The pack an older sticker message names.
    Message { author: [u8; 16], id: [u8; 16] },
    /// An added pack.
    Installed([u8; 16]),
}

enum State {
    Loading,
    Ready(Box<PackPreview>),
    Failed(SharedString),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Adding {
    Idle,
    Working,
    Added,
}

struct PackSheet {
    source: Source,
    state: State,
    /// Objects fetched and in all, while it loads.
    progress: (u32, u32),
    adding: Adding,
    problem: Option<SharedString>,
    /// The sticker shown large.
    big: Option<u32>,
    /// Send to chat is choosing a chat.
    choosing: bool,
    find: Entity<InputState>,
}

/// Opens the sheet of the pack `source` names.
pub fn open(source: Source, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search chats"));
        cx.subscribe(&find, |_: &mut PackSheet, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        })
        .detach();
        let s = shelf(cx);
        cx.observe(&s, |_, _, cx| cx.notify()).detach();
        let mut this = PackSheet {
            source,
            state: State::Loading,
            progress: (0, 0),
            adding: Adding::Idle,
            problem: None,
            big: None,
            choosing: false,
            find,
        };
        this.load(cx);
        this
    });
    overlay::sheet_wide("Sticker pack", view.into(), WIDTH, window, cx);
}

impl PackSheet {
    fn load(&mut self, cx: &mut Context<Self>) {
        self.state = State::Loading;
        self.progress = (0, 0);
        cx.notify();
        // The core counts the pack's objects as they arrive and are checked.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let going = this.update(cx, |this, cx| {
                    if let Some(progress) = core(cx).pack_install_progress() {
                        this.progress = progress;
                        cx.notify();
                    }
                    matches!(this.state, State::Loading)
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        let source = self.source.clone();
        run(
            cx,
            move |core| async move {
                match source {
                    Source::Link(link) => core.preview_pack(link).await,
                    Source::Message { author, id } => {
                        core.preview_pack_of_message(author, id).await
                    }
                    Source::Installed(pack) => {
                        let link = core.pack_link(pack).await?;
                        core.preview_pack(link).await
                    }
                }
            },
            |this: &mut Self, preview, cx| {
                this.state = match preview {
                    Ok(preview) => State::Ready(Box::new(preview)),
                    Err(e) => State::Failed(said(&e)),
                };
                cx.notify();
            },
        );
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let State::Ready(preview) = &self.state else {
            return;
        };
        let pack = preview.pack.id;
        self.adding = Adding::Working;
        self.problem = None;
        cx.notify();
        run(
            cx,
            move |core| async move { core.add_previewed_pack(pack).await },
            |this: &mut Self, added, cx| {
                match added {
                    Ok(_) => {
                        this.adding = Adding::Added;
                        if let State::Ready(p) = &mut this.state {
                            p.added = true;
                        }
                    }
                    Err(e) => {
                        this.adding = Adding::Idle;
                        this.problem = Some(said(&e));
                    }
                }
                cx.notify();
            },
        );
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let State::Ready(preview) = &self.state else {
            return;
        };
        let (pack, title) = (preview.pack.id, preview.pack.title.clone());
        let this = cx.entity().downgrade();
        overlay::confirm(
            &format!("Remove “{title}”?"),
            "It leaves your stickers on all your devices. Stickers already sent stay in their chats.",
            "Remove",
            window,
            cx,
            move |_, cx| {
                let _gone = this.update(cx, |_, cx| {
                    run(
                        cx,
                        move |core| async move { core.remove_pack(pack).await },
                        |this: &mut Self, removed, cx| {
                            match removed {
                                Ok(()) => {
                                    this.adding = Adding::Idle;
                                    if let State::Ready(p) = &mut this.state {
                                        p.added = false;
                                    }
                                    // Its fetch is gone with it: Add fetches it again.
                                    this.load(cx);
                                }
                                Err(e) => this.problem = Some(said(&e)),
                            }
                            cx.notify();
                        },
                    );
                });
            },
        );
    }

    /// Sends the pack's link to `chat`, which draws it as a card.
    fn send_to(
        &mut self,
        chat: [u8; 16],
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let State::Ready(preview) = &self.state else {
            return;
        };
        let link = preview.link.clone();
        overlay::close_sheet(window, cx);
        send(
            cx,
            move |core| async move { core.send_text(chat, link, None).await },
            move |sent, cx| match sent {
                Ok(_) => toast::show(format!("Sent to {name}"), cx),
                Err(e) => toast::show(said(&e), cx),
            },
        );
    }
}

impl PackSheet {
    /// A sticker of the pack, its artwork once fetched, else its emoji.
    fn art(
        pack: [u8; 16],
        object: u32,
        emoji: &str,
        side: f32,
        voice: Voice,
        l: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let art = shelf(cx).update(cx, |s, cx| s.preview_art(pack, object, cx));
        div()
            .size(px(side))
            .child(sticker(art.into(), emoji, side, voice, l.p.foreground, cx))
            .into_any_element()
    }

    fn loading(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let (done, total) = self.progress;
        #[expect(
            clippy::cast_precision_loss,
            reason = "a share of a pack's objects, for a ring"
        )]
        let fraction = if total == 0 {
            0.
        } else {
            done as f32 / total as f32
        };
        let ring_or_spin = if total == 0 {
            crate::design::spinner(28., l, reduced(cx))
        } else {
            progress_ring(
                Progress {
                    fraction,
                    paused: false,
                },
                28.,
                l.p.primary,
            )
        };
        let words = if total == 0 {
            "Opening the pack…".to_owned()
        } else {
            format!("Opening the pack… {done} of {total}")
        };
        div()
            .id("pack-loading")
            .role(Role::ProgressIndicator)
            .aria_label(SharedString::from(words.clone()))
            .h(px(240.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(ring_or_spin)
            .child(text(words, dt::font::SMALL, 18., l.p.muted_foreground))
            .into_any_element()
    }

    /// Send to chat's list of chats.
    fn chooser(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let query = self.find.read(cx).value().trim().to_lowercase();
        let open = nav::current_chat(cx);
        let mut chats: Vec<([u8; 16], String)> = model(cx)
            .read(cx)
            .chats
            .iter()
            .filter(|c| !c.blocked && !c.request && c.kind != ChatKind::Channel)
            .map(|c| (c.id, crate::chats::shown_title(c)))
            .filter(|(_, name)| query.is_empty() || name.to_lowercase().contains(&query))
            .collect();
        // The chat open behind the sheet comes first.
        if let Some(at) = open.and_then(|o| chats.iter().position(|(id, _)| *id == o)) {
            let first = chats.remove(at);
            chats.insert(0, first);
        }
        chats.truncate(MOST_CHATS);
        let count = chats.len();
        let rows: Vec<AnyElement> = chats
            .into_iter()
            .enumerate()
            .map(|(i, (id, name))| {
                let label = name.clone();
                crate::design::row(("pack-send-chat", i), name.clone())
                    .lead(crate::design::avatar(id, &name, 32., l, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.send_to(id, label.clone(), window, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(search_field(&self.find, "Search chats", l))
                    .child(
                        button("pack-send-cancel", "Cancel")
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.choosing = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(if count == 0 {
                empty_state(Icon::Search, "No chats found", "Try another name.", None, l)
                    .into_any_element()
            } else {
                crate::design::group(rows, crate::design::INSET_AVATAR, l).into_any_element()
            })
            .into_any_element()
    }

    fn ready(&self, p: &PackPreview, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let pack = &p.pack;
        let count = pack.items.len();
        let cover = pack
            .items
            .iter()
            .find(|i| i.object == pack.cover)
            .or_else(|| pack.items.first());
        let cover_art = cover.map_or_else(
            || icon(Icon::Sticker, 28., l.p.muted_foreground).into_any_element(),
            |i| {
                Self::art(
                    pack.id,
                    i.object,
                    &i.emoji,
                    COVER - 8.,
                    Voice::Silent,
                    l,
                    cx,
                )
            },
        );
        let count_words = if count == 1 {
            "1 sticker".to_owned()
        } else {
            format!("{count} stickers")
        };
        let head = div()
            .px_4()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .size(px(COVER))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(l.r.card))
                    .bg(c(l.p.secondary))
                    .child(cover_art),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .id("pack-title")
                            .role(Role::Heading)
                            .aria_level(2)
                            .aria_label(SharedString::from(pack.title.clone()))
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                text(
                                    pack.title.clone(),
                                    dt::font::BODY_DESKTOP + 2.,
                                    22.,
                                    l.p.foreground,
                                )
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_ellipsis(),
                            )
                            .when(pack.own, |el| el.child(tag("Yours", l))),
                    )
                    .when(!pack.author.trim().is_empty(), |el| {
                        el.child(text(
                            format!("By {}", pack.author),
                            dt::font::SMALL,
                            18.,
                            l.p.muted_foreground,
                        ))
                    })
                    .child(text(
                        count_words,
                        dt::font::SMALL,
                        18.,
                        l.p.muted_foreground,
                    )),
            );

        let added = p.added || self.adding == Adding::Added;
        let primary: AnyElement = if added {
            div()
                .id("pack-added")
                .role(Role::Status)
                .aria_label("Added")
                .h(px(32.))
                .px_3()
                .flex()
                .items_center()
                .gap_1()
                .rounded(px(l.r.control))
                .bg(c(l.p.secondary))
                .child(icon(Icon::Check, 16., l.p.primary))
                .child(text("Added", dt::font::BODY_DESKTOP, 20., l.p.foreground))
                .into_any_element()
        } else {
            let working = self.adding == Adding::Working;
            button(
                "pack-add",
                if working {
                    "Adding…".to_owned()
                } else if count == 1 {
                    "Add 1 sticker".to_owned()
                } else {
                    format!("Add {count} stickers")
                },
            )
            .primary()
            .disabled(working)
            .on_click(cx.listener(|this, _, _, cx| this.add(cx)))
            .into_any_element()
        };
        let link = p.link.clone();
        let actions = div()
            .px_4()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(primary)
            .child(
                button("pack-copy", "Copy link")
                    .icon(Icon::Link)
                    .on_click(move |_, _, cx| copy_link(&link, cx)),
            )
            .child(
                button("pack-send", "Send to chat")
                    .icon(Icon::Send)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.choosing = true;
                        this.find.update(cx, |s, cx| s.focus(window, cx));
                        cx.notify();
                    })),
            )
            .when(added, |el| {
                el.child(
                    button("pack-remove", "Remove")
                        .outline()
                        .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx))),
                )
            });
        let problem = self.problem.clone().map(|problem| {
            div()
                .id("pack-problem")
                .role(Role::Alert)
                .aria_label(problem.clone())
                .px_4()
                .child(text(problem, dt::font::SMALL, 18., l.p.destructive))
        });

        let big = self
            .big
            .and_then(|object| pack.items.iter().find(|i| i.object == object));
        let body: AnyElement = match big {
            Some(item) => {
                let words = if item.description.trim().is_empty() {
                    item.all_emoji.join(" ")
                } else {
                    format!("{} · {}", item.all_emoji.join(" "), item.description)
                };
                div()
                    .px_4()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("pack-big")
                            .role(Role::Image)
                            .aria_label(SharedString::from(spoken(&item.emoji, &item.description)))
                            .size(px(BIG))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Self::art(
                                pack.id,
                                item.object,
                                &item.emoji,
                                BIG,
                                Voice::of_item(item),
                                l,
                                cx,
                            )),
                    )
                    .child(text(words, dt::font::SMALL, 18., l.p.muted_foreground).text_center())
                    .when(item.sound != 0, |el| {
                        let (pack, sound) = (pack.id, item.sound);
                        el.child(
                            button("pack-big-sound", "Play sound")
                                .small()
                                .icon(Icon::Volume)
                                .on_click(move |_, _, cx| {
                                    hear::play(Heard::Pack { pack, sound }, cx);
                                }),
                        )
                    })
                    .child(
                        button("pack-big-back", "All stickers")
                            .ghost()
                            .small()
                            .icon(Icon::Back)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.big = None;
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            }
            None => {
                let cells: Vec<AnyElement> = pack
                    .items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        let object = item.object;
                        let tip: SharedString = if item.description.trim().is_empty() {
                            item.emoji.clone().into()
                        } else {
                            item.description.clone().into()
                        };
                        pressable(
                            SharedString::from(format!("pack-item-{i}")),
                            Role::Button,
                            spoken(&item.emoji, &item.description),
                            l,
                        )
                        .aria_position_in_set(i + 1)
                        .aria_size_of_set(count)
                        .size(px(CELL))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(l.r.small))
                        .hover(move |s| s.bg(c(l.p.accent)))
                        .tooltip(move |_, cx| hint(tip.clone(), cx))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.big = Some(object);
                            cx.notify();
                        }))
                        .child(Self::art(
                            pack.id,
                            object,
                            &item.emoji,
                            ART,
                            Voice::of_item(item),
                            l,
                            cx,
                        ))
                        .into_any_element()
                    })
                    .collect();
                div()
                    .id("pack-grid")
                    .role(Role::Grid)
                    .aria_label("Stickers in the pack")
                    .px_4()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(cells)
                    .into_any_element()
            }
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(head)
            .child(actions)
            .children(problem)
            .child(div().h(px(1.)).mx_4().bg(c(l.p.border)))
            .child(body)
            .into_any_element()
    }
}

impl Render for PackSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let body = match &self.state {
            State::Loading => self.loading(l, cx),
            State::Failed(why) => empty_state(
                Icon::Sticker,
                "This pack can't be opened",
                why.clone(),
                Some(
                    button("pack-retry", "Try again")
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| this.load(cx)))
                        .into_any_element(),
                ),
                l,
            )
            .into_any_element(),
            State::Ready(_) if self.choosing => self.chooser(l, cx),
            State::Ready(p) => {
                let p = p.clone();
                self.ready(&p, l, cx)
            }
        };
        div()
            .text_size(px(dt::font::BODY_DESKTOP))
            .pb_2()
            .child(body)
    }
}

/// The sheet of one sticker of no pack, pressed in a chat.
struct Single {
    message: MessageItem,
    favorite: Option<bool>,
    /// It has a sound (read with whether it is a favorite).
    voice: Voice,
}

/// Opens the sheet of `message`'s sticker, which is in no pack the app can open.
pub fn open_single(message: MessageItem, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let s = shelf(cx);
        cx.observe(&s, |this: &mut Single, _, cx| this.read(cx))
            .detach();
        let mut this = Single {
            message,
            favorite: None,
            voice: Voice::Silent,
        };
        this.read(cx);
        this
    });
    overlay::sheet("Sticker", view.into(), window, cx);
}

impl Single {
    /// Whether it is a favorite (read again when favorites change).
    fn read(&mut self, cx: &mut Context<Self>) {
        let (author, id) = (self.message.author, self.message.id);
        run(
            cx,
            move |core| async move { core.message_sticker(author, id).await },
            |this: &mut Self, held, cx| {
                if let Ok(held) = &held
                    && held.has_sound
                {
                    this.voice = Voice::Sound;
                }
                this.favorite = held.ok().map(|h| h.favorite);
                cx.notify();
            },
        );
    }
}

impl Render for Single {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let m = self.message.clone();
        let (emoji, description) = match &m.body {
            songbird_session::MessageBody::Sticker {
                emoji, description, ..
            } => (emoji.clone(), description.clone()),
            _ => (String::new(), String::new()),
        };
        let (author, id) = (m.author, m.id);
        let art = shelf(cx).update(cx, |s, cx| s.message_art(author, id, cx));
        let voice = self.voice;
        let picture = sticker(art.into(), &emoji, BIG, voice, l.p.foreground, cx);
        let favorite = self.favorite;
        div()
            .px_4()
            .pb_2()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .child(
                div()
                    .id("single-sticker")
                    .role(Role::Image)
                    .aria_label(SharedString::from(spoken(&emoji, &description)))
                    .size(px(BIG))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(picture),
            )
            .when(!description.trim().is_empty(), |el| {
                el.child(text(
                    description.clone(),
                    dt::font::SMALL,
                    18.,
                    l.p.muted_foreground,
                ))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_2()
                    .when(voice == Voice::Sound, |el| {
                        el.child(
                            button("single-sound", "Play sound")
                                .icon(Icon::Volume)
                                .on_click(move |_, _, cx| {
                                    hear::play(Heard::Message { author, id }, cx);
                                }),
                        )
                    })
                    .child(
                        button(
                            "single-favorite",
                            if favorite == Some(true) {
                                "Remove from Favorites"
                            } else {
                                "Add to Favorites"
                            },
                        )
                        .icon(Icon::Star)
                        .disabled(favorite.is_none())
                        .on_click(move |_, _, cx| {
                            act(cx, move |core| async move {
                                if favorite == Some(true) {
                                    let held = core.message_sticker(author, id).await?;
                                    core.unfavorite_sticker(held.key).await
                                } else {
                                    core.favorite_message_sticker(author, id).await
                                }
                            });
                        }),
                    )
                    .child(
                        button("single-to-pack", "Add to my pack…")
                            .icon(Icon::Plus)
                            .on_click(move |event, window, cx| {
                                super::draft::add_message_menu(
                                    author,
                                    id,
                                    event.position(),
                                    window,
                                    cx,
                                );
                            }),
                    ),
            )
    }
}
