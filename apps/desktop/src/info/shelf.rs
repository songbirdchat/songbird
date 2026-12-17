//! What a chat keeps: its media, documents and links (MSG-62), its starred messages
//! (MSG-63; a row opens the message in the chat, GAP-25), and the search inside it.

use std::collections::HashMap;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, Context, Entity, MouseButton, Role, SharedString, Subscription, Window, div,
    prelude::*, px,
};
use songbird_session::{MessageBody, MessageItem, SearchHit};

use super::parts::{
    Shelf, el, is_doc, is_media, line_of, link_of, link_tile, messages_of, site, size_label,
};
use crate::core::model::{core, run};
use crate::design::overlay::{self, item};
use crate::design::time::when_label;
use crate::design::{
    INSET_PLAIN, INSET_TILE, Icon, c, empty_state, footnote, group, icon, icon_btn, look, ring,
    row, search_field, segmented, spinner, toast,
};
use crate::shell::nav;
use crate::shell::page::{header, page, scroll};

/// Opens `link`: a sticker pack's in its sheet (D-0344), a web address in the system's
/// browser.
fn open_link(link: &str, window: &mut Window, cx: &mut App) {
    if crate::rich::is_pack_link(link) {
        crate::rich::open_pack_link(link, window, cx);
    } else if link.starts_with("https://") || link.starts_with("http://") {
        cx.open_url(link);
    }
}

/// Shows a message in its chat. In a window with no room for the info pane the info page
/// lies over the conversation, so it closes first.
pub fn reveal(m: ([u8; 16], [u8; 16], [u8; 16]), window: &mut Window, cx: &mut App) {
    if !crate::design::info_fits(f32::from(window.viewport_size().width)) {
        nav::close_info(cx);
    }
    crate::chat::reveal(m.0, m.1, m.2, window, cx);
}

/// A photo, video or document as a pressable tile `side` points across.
fn media_tile(
    name: &'static str,
    chat: [u8; 16],
    m: &MessageItem,
    side: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let l = look(window, cx);
    let spoken: SharedString = format!("{}, {}", line_of(m), when_label(m.sent_ms)).into();
    let message = m.clone();
    div()
        .id(el(name, &m.id))
        .role(Role::Button)
        .aria_label(spoken)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .size(px(side))
        .flex_none()
        .rounded(px(l.r.small))
        .focus_visible(move |s| s.shadow(ring(l)))
        .on_click(move |_, window, cx| crate::rich::open_media(chat, &message, window, cx))
        .child(crate::rich::tile(chat, m, side, window, cx))
        .into_any_element()
}

/// The info page's rows for what a chat keeps: "Media, links and docs" with its count over
/// a strip of the newest eight, and "Starred messages" with this chat's count.
pub fn card(chat: [u8; 16], shelf: &Shelf, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let mut first = div().flex().flex_col().child(
        row("info-media", "Media, links and docs")
            .tile(Icon::Image)
            .value(shelf.count.to_string())
            .on_click(move |_, window, cx| open_media(chat, window, cx)),
    );
    if !shelf.strip.is_empty() {
        let l = look(window, cx);
        let tiles: Vec<AnyElement> = shelf
            .strip
            .iter()
            .map(|m| match link_of(m) {
                Some((link, title)) if !is_media(m) && !is_doc(m) => {
                    let shown = if title.is_empty() {
                        site(&link).to_owned()
                    } else {
                        title
                    };
                    link_tile(
                        el("shelf-link", &m.id),
                        &shown,
                        72.,
                        l,
                        move |_, window, cx| {
                            open_link(&link, window, cx);
                        },
                    )
                    .into_any_element()
                }
                _ => media_tile("shelf-tile", chat, m, 72., window, cx),
            })
            .collect();
        first = first.child(
            div()
                .id("info-media-strip")
                .flex()
                .gap_2()
                .px_4()
                .pb_3()
                .overflow_x_scroll()
                .children(tiles),
        );
    }
    vec![
        first.into_any_element(),
        row("info-starred", "Starred messages")
            .tile(Icon::Star)
            .value(if shelf.starred == 0 {
                "None".to_owned()
            } else {
                shelf.starred.to_string()
            })
            .on_click(move |_, window, cx| open_starred(chat, window, cx))
            .into_any_element(),
    ]
}

/// The page of a chat's media, documents and links.
struct Media {
    chat: [u8; 16],
    key: SharedString,
    all: Option<Vec<MessageItem>>,
    tab: usize,
}

/// Opens the media, links and docs of `chat`.
pub fn open_media(chat: [u8; 16], _window: &mut Window, cx: &mut App) {
    let key: SharedString = format!("chat-media:{}", nav::hex(&chat)).into();
    let view = cx.new(|cx| {
        run(
            cx,
            move |core| async move { messages_of(&core, chat).await },
            |this: &mut Media, all, cx| {
                this.all = Some(all);
                cx.notify();
            },
        );
        Media {
            chat,
            key: key.clone(),
            all: None,
            tab: 0,
        }
    });
    nav::push(key, view, cx);
}

impl Render for Media {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let chat = self.chat;
        let reduced = !crate::core::model::model(cx).read(cx).settings.animations;
        let this = cx.weak_entity();
        let labels: [SharedString; 3] = ["Media".into(), "Docs".into(), "Links".into()];
        let tabs = div().px_4().pt_3().pb_3().flex().child(
            segmented(
                "media-tabs",
                "Shared",
                &labels,
                self.tab,
                l,
                move |i, _, cx| {
                    let _gone = this.update(cx, |this, cx| {
                        this.tab = i;
                        cx.notify();
                    });
                },
            )
            .flex_1(),
        );
        let content: AnyElement = match &self.all {
            None => div()
                .pt_10()
                .flex()
                .justify_center()
                .child(spinner(24., l, reduced))
                .into_any_element(),
            Some(all) => match self.tab {
                0 => {
                    let media: Vec<&MessageItem> = all.iter().filter(|m| is_media(m)).collect();
                    if media.is_empty() {
                        empty_state(
                            Icon::Image,
                            "No media",
                            "Photos and videos shared in this chat show here.",
                            None,
                            l,
                        )
                        .into_any_element()
                    } else {
                        let tiles: Vec<AnyElement> = media
                            .into_iter()
                            .map(|m| media_tile("media-tile", chat, m, 112., window, cx))
                            .collect();
                        div()
                            .px_4()
                            .flex()
                            .flex_wrap()
                            .gap(px(4.))
                            .children(tiles)
                            .into_any_element()
                    }
                }
                1 => {
                    let docs: Vec<AnyElement> = all
                        .iter()
                        .filter(|m| is_doc(m))
                        .map(|m| {
                            let MessageBody::File { size, .. } = &m.body else {
                                return div().into_any_element();
                            };
                            let message = m.clone();
                            row(el("media-doc", &m.id), line_of(m))
                                .tile(Icon::File)
                                .subtitle(format!(
                                    "{} · {}",
                                    size_label(*size),
                                    when_label(m.sent_ms)
                                ))
                                .on_click(move |_, window, cx| {
                                    crate::rich::open_media(chat, &message, window, cx);
                                })
                                .into_any_element()
                        })
                        .collect();
                    if docs.is_empty() {
                        empty_state(
                            Icon::File,
                            "No documents",
                            "Files shared in this chat show here.",
                            None,
                            l,
                        )
                        .into_any_element()
                    } else {
                        group(docs, INSET_TILE, l).into_any_element()
                    }
                }
                _ => {
                    let links: Vec<AnyElement> = all
                        .iter()
                        .filter(|m| !is_media(m) && !is_doc(m))
                        .filter_map(|m| Some((m, link_of(m)?)))
                        .map(|(m, (link, title))| {
                            let shown = if title.is_empty() {
                                site(&link).to_owned()
                            } else {
                                title
                            };
                            let subtitle = format!("{link} · {}", when_label(m.sent_ms));
                            row(el("media-link", &m.id), shown)
                                .tile(Icon::Link)
                                .subtitle(subtitle)
                                .on_click(move |_, window, cx| open_link(&link, window, cx))
                                .into_any_element()
                        })
                        .collect();
                    if links.is_empty() {
                        empty_state(
                            Icon::Link,
                            "No links",
                            "Links shared in this chat show here.",
                            None,
                            l,
                        )
                        .into_any_element()
                    } else {
                        group(links, INSET_TILE, l).into_any_element()
                    }
                }
            },
        };
        let body = div().flex().flex_col().child(tabs).child(content);
        page(
            self.key.clone(),
            "Media, links and docs",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

/// A chat's starred messages.
struct Starred {
    chat: [u8; 16],
    key: SharedString,
    stars: Option<Vec<MessageItem>>,
    /// Who wrote them, by account.
    names: HashMap<[u8; 16], String>,
}

/// Opens the starred messages of `chat`.
pub fn open_starred(chat: [u8; 16], _window: &mut Window, cx: &mut App) {
    let key: SharedString = format!("chat-starred:{}", nav::hex(&chat)).into();
    let view = cx.new(|cx| {
        let mut this = Starred {
            chat,
            key: key.clone(),
            stars: None,
            names: HashMap::new(),
        };
        this.load(cx);
        this
    });
    nav::push(key, view, cx);
}

impl Starred {
    fn load(&mut self, cx: &mut Context<Self>) {
        let chat = self.chat;
        run(
            cx,
            move |core| async move {
                let mut stars: Vec<MessageItem> = core
                    .starred()
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|m| m.chat == chat)
                    .collect();
                stars.sort_by_key(|m| std::cmp::Reverse(m.sent_ms));
                let mut names = HashMap::new();
                if let Ok(info) = core.group_info(chat).await {
                    names.extend(info.members.into_iter().map(|m| (m.account, m.name)));
                }
                for m in &stars {
                    if !m.mine
                        && !names.contains_key(&m.author)
                        && let Ok(known) = core.known(m.author).await
                    {
                        names.insert(m.author, known.name);
                    }
                }
                (stars, names)
            },
            |this: &mut Self, (stars, names), cx| {
                this.stars = Some(stars);
                this.names = names;
                cx.notify();
            },
        );
    }

    fn unstar(&mut self, author: [u8; 16], id: [u8; 16], cx: &mut Context<Self>) {
        match core(cx).set_starred(self.chat, author, id, false) {
            Ok(()) => {
                if let Some(stars) = &mut self.stars {
                    stars.retain(|m| !(m.id == id && m.author == author));
                }
                toast::show("Unstarred", cx);
                cx.notify();
            }
            Err(e) => toast::show(e.to_string(), cx),
        }
    }
}

impl Render for Starred {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let reduced = !crate::core::model::model(cx).read(cx).settings.animations;
        let chat = self.chat;
        let body: AnyElement = match &self.stars {
            None => div()
                .pt_10()
                .flex()
                .justify_center()
                .child(spinner(24., l, reduced))
                .into_any_element(),
            Some(stars) if stars.is_empty() => empty_state(
                Icon::Star,
                "No starred messages",
                "Right-click a message and choose Star to find it here.",
                None,
                l,
            )
            .into_any_element(),
            Some(stars) => {
                let rows: Vec<AnyElement> = stars
                    .iter()
                    .map(|m| {
                        let (author, id) = (m.author, m.id);
                        let who = if m.mine {
                            "You".to_owned()
                        } else {
                            self.names
                                .get(&author)
                                .filter(|name| !name.is_empty())
                                .cloned()
                                .unwrap_or_else(|| "Someone".to_owned())
                        };
                        let this = cx.weak_entity();
                        let for_menu = this.clone();
                        let the_row = row(el("starred", &id), line_of(m))
                            .lead(
                                div()
                                    .w(px(30.))
                                    .flex()
                                    .flex_none()
                                    .justify_center()
                                    .child(icon(Icon::Star, 16., l.p.primary)),
                            )
                            .subtitle(format!("{who} · {}", when_label(m.sent_ms)))
                            .trailing(
                                icon_btn(el("starred-unstar", &id), Icon::Close, "Unstar")
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        let _gone = this.update(cx, |this, cx| {
                                            this.unstar(author, id, cx);
                                        });
                                    }),
                            )
                            .on_click(move |_, window, cx| reveal((chat, author, id), window, cx));
                        // The platform's way too: a right click offers the same two things.
                        div()
                            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                                let for_menu = for_menu.clone();
                                overlay::menu(
                                    event.position,
                                    vec![
                                        item("Show in chat", move |window, cx| {
                                            reveal((chat, author, id), window, cx);
                                        })
                                        .icon(Icon::Chats),
                                        item("Unstar", move |_, cx| {
                                            let _gone = for_menu.update(cx, |this, cx| {
                                                this.unstar(author, id, cx);
                                            });
                                        })
                                        .icon(Icon::Star),
                                    ],
                                    window,
                                    cx,
                                );
                            })
                            .child(the_row)
                            .into_any_element()
                    })
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .pt_4()
                    .child(
                        div()
                            .id("starred-list")
                            .role(Role::List)
                            .aria_label("Starred messages")
                            .child(group(rows, INSET_TILE, l)),
                    )
                    .child(footnote(
                        "Stars are encrypted and sync to your devices. Select one to see it in the chat.",
                        l,
                    ))
                    .into_any_element()
            }
        };
        page(
            self.key.clone(),
            "Starred messages",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

/// The search inside one chat.
struct Search {
    chat: [u8; 16],
    key: SharedString,
    input: Entity<InputState>,
    hits: Vec<SearchHit>,
    names: HashMap<[u8; 16], String>,
    me: Option<[u8; 16]>,
    /// The words the hits answer.
    answered: String,
    /// Counts the asks, so a slow answer to old words is dropped.
    asked: u64,
    _subscription: Subscription,
}

/// Opens the search inside `chat`.
pub fn open_search(chat: [u8; 16], window: &mut Window, cx: &mut App) {
    let key: SharedString = format!("chat-search:{}", nav::hex(&chat)).into();
    let view = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search messages"));
        let subscription = cx.subscribe(&input, |this: &mut Search, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.ask(cx);
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        run(
            cx,
            move |core| async move {
                core.group_info(chat)
                    .await
                    .map(|info| {
                        info.members
                            .into_iter()
                            .map(|m| (m.account, m.name))
                            .collect::<HashMap<_, _>>()
                    })
                    .unwrap_or_default()
            },
            |this: &mut Search, names, cx| {
                this.names = names;
                cx.notify();
            },
        );
        Search {
            chat,
            key: key.clone(),
            input,
            hits: Vec::new(),
            names: HashMap::new(),
            me: crate::core::model::model(cx).read(cx).me(),
            answered: String::new(),
            asked: 0,
            _subscription: subscription,
        }
    });
    nav::push(key, view, cx);
}

impl Search {
    fn ask(&mut self, cx: &mut Context<Self>) {
        let words = self.input.read(cx).value().trim().to_owned();
        self.asked += 1;
        let ask = self.asked;
        if words.chars().count() < 2 {
            self.hits.clear();
            self.answered.clear();
            cx.notify();
            return;
        }
        let chat = self.chat;
        let query = words.clone();
        run(
            cx,
            move |core| async move { core.search(query, 500).await },
            move |this: &mut Self, hits, cx| {
                if this.asked != ask {
                    return;
                }
                match hits {
                    Ok(hits) => {
                        let mut hits: Vec<SearchHit> =
                            hits.into_iter().filter(|h| h.chat == chat).collect();
                        hits.sort_by_key(|h| std::cmp::Reverse(h.sent_ms));
                        this.hits = hits;
                        this.answered = words;
                    }
                    Err(e) => toast::show(e.to_string(), cx),
                }
                cx.notify();
            },
        );
    }
}

impl Render for Search {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let chat = self.chat;
        let title = crate::core::model::model(cx)
            .read(cx)
            .chat(chat)
            .map(|c| c.title.clone())
            .unwrap_or_default();
        let typed = self.input.read(cx).value().trim().chars().count();
        let content: AnyElement = if typed < 2 {
            footnote("Type at least two letters to search this chat.", l).into_any_element()
        } else if self.hits.is_empty() && !self.answered.is_empty() {
            footnote("No messages match.", l).into_any_element()
        } else {
            let rows: Vec<AnyElement> = self
                .hits
                .iter()
                .map(|hit| {
                    let (author, id) = (hit.author, hit.id);
                    let who = if Some(author) == self.me {
                        "You".to_owned()
                    } else {
                        self.names
                            .get(&author)
                            .filter(|name| !name.is_empty())
                            .cloned()
                            .unwrap_or_else(|| title.clone())
                    };
                    let words: String = hit.text.split_whitespace().collect::<Vec<_>>().join(" ");
                    row(el("search-hit", &id), words)
                        .subtitle(format!("{who} · {}", when_label(hit.sent_ms)))
                        .chevron()
                        .on_click(move |_, window, cx| reveal((chat, author, id), window, cx))
                        .into_any_element()
                })
                .collect();
            div()
                .id("search-hits")
                .role(Role::List)
                .aria_label("Messages that match")
                .child(group(rows, INSET_PLAIN, l))
                .into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(c(l.p.pane))
            .child(header(
                self.key.clone(),
                "Search messages",
                Vec::new(),
                window,
                cx,
            ))
            .child(
                div()
                    .w_full()
                    .max_w(px(crate::design::CONTENT_MAX_W))
                    .mx_auto()
                    .px_4()
                    .pb_3()
                    .flex()
                    .child(search_field(&self.input, "Search messages", l)),
            )
            .child(scroll(self.key.clone(), content))
    }
}
