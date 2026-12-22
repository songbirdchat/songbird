//! The Chats destination: the header with New chat and the list's
//! menu, the banners, the search with the Unread toggle, the lists capsule, then the inbox:
//! the message requests' notice, the pinned people, "Needs a reply" in a wide window, the
//! rest, and the quiet rows to the locked and the archived chats. Typing a search replaces
//! the inbox with what it finds: chats, messages and contacts.
//!
//! To a screen reader each run of chats is a list box and each chat an option; the
//! arrow keys move through them and Return opens the one the keyboard is on.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyView, App, ClickEvent, Context, Entity, FocusHandle, FontWeight, Global,
    KeyDownEvent, Role, SharedString, Subscription, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{
    ChatItem, CoreError, CoreEvent, Found, HistoryState, Link, Received, SavedContact, SearchHit,
    Standing,
};

use super::model::{self, Filter, Inbox};
use super::row::{self, Place, chat_row, marked, pinned_tile, sentence};
use crate::core::model::{AppModel, attempt, core, follow, model as app_model, run, send};
use crate::design::overlay::{self, item};
use crate::design::time::when_label;
use crate::design::{
    Icon, Look, Tone, avatar, banner, button, c, caption, empty_state, icon, icon_btn, look, ring,
    search_field, shadow, spinner, text, toast,
};
use crate::shell::nav::{self, Nav};
use crate::shell::page::list_header;

/// How long "typing…" stays after the last time someone started (PROTOCOL §5.7).
const TYPING_FOR: Duration = Duration::from_secs(15);
/// How long the search waits for the next key before it asks the core.
const SEARCH_AFTER: Duration = Duration::from_millis(180);

/// What the list shows: the view, the Unread toggle, and whether "Needs a reply" is cut.
#[derive(Default)]
pub struct Shown {
    /// The view chosen in the capsule or the menu.
    pub filter: Filter,
    /// Only unread chats.
    pub unread: bool,
    /// "Needs a reply" shows every chat, not its first five.
    pub show_all: bool,
    /// The chats in the order the list last drew them.
    order: Vec<[u8; 16]>,
}

struct SharedShown(Entity<Shown>);

impl Global for SharedShown {}

/// What the list shows, for the list and the pages that change it.
pub fn shown(cx: &mut App) -> Entity<Shown> {
    if let Some(shared) = cx.try_global::<SharedShown>() {
        return shared.0.clone();
    }
    let shown = cx.new(|_| Shown::default());
    cx.set_global(SharedShown(shown.clone()));
    shown
}

/// Shows the view `filter` in the Chats destination.
pub fn show(filter: Filter, cx: &mut App) {
    shown(cx).update(cx, |shown, cx| {
        shown.filter = filter;
        shown.show_all = false;
        cx.notify();
    });
}

/// The inbox in the order the list shows it.
pub fn inbox(cx: &mut App) -> Vec<[u8; 16]> {
    let drawn = shown(cx).read(cx).order.clone();
    if !drawn.is_empty() {
        return drawn;
    }
    let app = app_model(cx).read(cx);
    model::inbox(&app.chats, &Filter::All, false, true, false).order()
}

/// Marks every chat read and says so.
pub fn mark_all_read(cx: &mut App) {
    send(
        cx,
        |core| async move { core.mark_all_read().await },
        |answer: Result<(), CoreError>, cx| match answer {
            Ok(()) => toast::show("All chats marked as read", cx),
            Err(_) => toast::show("Couldn't mark the chats as read", cx),
        },
    );
}

/// The Chats destination's content.
pub struct List {
    model: Entity<AppModel>,
    nav: Entity<Nav>,
    shown: Entity<Shown>,
    search: Entity<InputState>,
    /// The search's words, trimmed; empty while the inbox shows.
    query: SharedString,
    /// The messages the core found for `query`.
    hits: Vec<SearchHit>,
    /// The core is still looking.
    searching: bool,
    /// The core couldn't search.
    search_failed: bool,
    /// Counts the searches, so an old answer never replaces a newer one.
    search_round: u64,
    /// Who is typing in which chat, in the order they started, each with when they last said
    /// so. A group can have several at once; each ends on their own.
    typing: HashMap<[u8; 16], Vec<([u8; 16], Instant)>>,
    /// The names of people typing in groups, asked of the core once each.
    typist_names: HashMap<[u8; 16], String>,
    /// The records' last sync problem, in the core's words.
    sync_problem: Option<String>,
    /// The main phone's history coming to this device, just linked.
    history: HistoryState,
    /// The asks for the search field this list has answered (⌘F).
    search_asks: u64,
    /// The list under the search field: Down in the field moves to its first row.
    body: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// The list, new.
pub fn build(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let model = app_model(cx);
        let nav = nav::state(cx);
        let shown = shown(cx);
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search chats and messages")
                .clean_on_escape()
        });
        follow(
            cx,
            core(cx).sync_problem().changes(),
            |this: &mut List, problem, _| {
                this.sync_problem = problem;
            },
        );
        follow(
            cx,
            core(cx).history().changes(),
            |this: &mut List, history, _| {
                this.history = history;
            },
        );
        let search_asks = nav.read(cx).search_focus;
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&shown, |_, _, cx| cx.notify()),
            cx.observe_in(&nav, window, |this: &mut List, nav, window, cx| {
                let asks = nav.read(cx).search_focus;
                if asks != this.search_asks {
                    this.search_asks = asks;
                    this.search.update(cx, |input, cx| input.focus(window, cx));
                }
                cx.notify();
            }),
            cx.subscribe(&model, |this: &mut List, _, event: &CoreEvent, cx| {
                this.heard(event, cx);
            }),
            cx.subscribe_in(
                &search,
                window,
                |this: &mut List, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => this.query_changed(cx),
                    InputEvent::PressEnter { .. } => this.open_first(window, cx),
                    _ => {}
                },
            ),
        ];
        List {
            model,
            nav,
            shown,
            search,
            query: SharedString::default(),
            hits: Vec::new(),
            searching: false,
            search_failed: false,
            search_round: 0,
            typing: HashMap::new(),
            typist_names: HashMap::new(),
            sync_problem: None,
            history: HistoryState::Idle,
            search_asks,
            body: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    })
    .into()
}

/// A section's label in the list: a level-2 heading.
fn section_label(label: &'static str, l: Look) -> AnyElement {
    div()
        .id(label)
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(label)
        .mx_4()
        .mt_4()
        .mb_1()
        .flex_none()
        .text_size(px(dt::font::CAPTION))
        .line_height(px(16.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(l.p.muted_foreground))
        .child(label)
        .into_any_element()
}

/// A run of chats: a list box named `label`.
fn list_box(id: &'static str, label: &'static str, rows: Vec<AnyElement>) -> AnyElement {
    div()
        .id(id)
        .role(Role::ListBox)
        .aria_label(label)
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(2.))
        .children(rows)
        .into_any_element()
}

/// The initials of someone who has no account id here (a saved contact), on a disc in the
/// hue their name gives.
fn initials_disc(name: &str, size: f32, l: Look) -> AnyElement {
    let mut seed = [0u8; 16];
    for (i, byte) in name.bytes().enumerate() {
        if let Some(slot) = seed.get_mut(i % 16) {
            *slot ^= byte;
        }
    }
    div()
        .size(px(size))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(c(crate::design::avatar::hue(&seed, l)))
        .text_size(px(size * 0.38))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(l.p.avatar_foreground))
        .child(crate::design::avatar::initials(name))
        .into_any_element()
}

impl List {
    /// What an event changes in who is typing.
    fn heard(&mut self, event: &CoreEvent, cx: &mut Context<Self>) {
        let CoreEvent::Received(received) = event else {
            return;
        };
        match received {
            Received::Typing { account, started } => {
                self.set_typing(*account, *account, *started, cx);
            }
            Received::GroupTyping {
                account,
                started,
                group,
            } => {
                self.learn_typist(*account, cx);
                self.set_typing(*group, *account, *started, cx);
            }
            // Their message ends their typing.
            Received::Message(row) if self.stop_typing(row.chat, row.author) => cx.notify(),
            _ => {}
        }
    }

    fn set_typing(&mut self, chat: [u8; 16], who: [u8; 16], started: bool, cx: &mut Context<Self>) {
        if started {
            let at = Instant::now();
            let list = self.typing.entry(chat).or_default();
            match list.iter_mut().find(|(account, _)| *account == who) {
                Some(entry) => entry.1 = at,
                None => list.push((who, at)),
            }
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TYPING_FOR).await;
                let _gone = this.update(cx, |this, cx| {
                    let stale = this
                        .typing
                        .get(&chat)
                        .is_some_and(|list| list.contains(&(who, at)));
                    if stale && this.stop_typing(chat, who) {
                        cx.notify();
                    }
                });
            })
            .detach();
        } else {
            self.stop_typing(chat, who);
        }
        cx.notify();
    }

    /// `who` stopped typing in `chat`; whether anything changed.
    fn stop_typing(&mut self, chat: [u8; 16], who: [u8; 16]) -> bool {
        let Some(list) = self.typing.get_mut(&chat) else {
            return false;
        };
        let before = list.len();
        list.retain(|(account, _)| *account != who);
        let changed = list.len() != before;
        if list.is_empty() {
            self.typing.remove(&chat);
        }
        changed
    }

    /// Asks the core, once, what someone typing in a group is called.
    fn learn_typist(&mut self, who: [u8; 16], cx: &mut Context<Self>) {
        if self.typist_names.contains_key(&who) {
            return;
        }
        self.typist_names.insert(who, String::new());
        run(
            cx,
            move |core| async move { core.known(who).await },
            move |this: &mut List, known: Result<songbird_session::Known, CoreError>, cx| {
                if let Ok(known) = known {
                    let name = if known.name.is_empty() {
                        known.username
                    } else {
                        known.name
                    };
                    this.typist_names.insert(who, name);
                    cx.notify();
                }
            },
        );
    }

    /// The names of who is typing in a group chat, in the order they started.
    fn typists(&self, chat: &ChatItem) -> Vec<String> {
        if chat.kind == songbird_session::ChatKind::Direct {
            return Vec::new();
        }
        self.typing
            .get(&chat.id)
            .map(|list| {
                list.iter()
                    .map(|(who, _)| {
                        self.typist_names
                            .get(who)
                            .filter(|n| !n.is_empty())
                            .cloned()
                            .unwrap_or_else(|| "Someone".to_owned())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The search's words changed: the chats and the contacts follow at once, the messages
    /// once the core has looked.
    fn query_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim().to_owned();
        if query == self.query.as_ref() {
            return;
        }
        self.query = query.clone().into();
        self.search_round += 1;
        let round = self.search_round;
        self.hits.clear();
        self.search_failed = false;
        self.searching = !query.is_empty();
        cx.notify();
        if query.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_AFTER).await;
            let _gone = this.update(cx, |this, cx| {
                if this.search_round != round {
                    return;
                }
                run(
                    cx,
                    move |core| async move { core.search(query, model::MAX_MESSAGE_HITS).await },
                    move |this: &mut List, answer: Result<Vec<SearchHit>, CoreError>, cx| {
                        if this.search_round != round {
                            return;
                        }
                        this.searching = false;
                        match answer {
                            Ok(hits) => this.hits = hits,
                            Err(_) => this.search_failed = true,
                        }
                        cx.notify();
                    },
                );
            });
        })
        .detach();
    }

    /// The message hits that may show: a locked chat's and a request's stay out.
    fn shown_hits(&self, cx: &App) -> Vec<SearchHit> {
        let app = self.model.read(cx);
        self.hits
            .iter()
            .filter(|hit| app.chat(hit.chat).is_none_or(|c| !c.locked && !c.request))
            .cloned()
            .collect()
    }

    /// Return in the search field opens the first thing found.
    fn open_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.query.is_empty() {
            return;
        }
        let chats = model::search_chats(&self.model.read(cx).chats, &self.query);
        if let Some(chat) = chats.first() {
            nav::open_chat(chat.id, cx);
        } else if let Some(hit) = self.shown_hits(cx).first() {
            crate::chat::reveal(hit.chat, hit.author, hit.id, window, cx);
        }
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.query_changed(cx);
    }

    /// The list's menu: New group, Chat lists, Mark all as read, and the three views.
    fn more_menu(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.shown.read(cx).filter.clone();
        let view = |label: &'static str, glyph: Icon, filter: Filter| {
            let on = current == filter;
            item(label, move |_, cx| {
                show(if on { Filter::All } else { filter.clone() }, cx);
            })
            .icon(glyph)
            .checked(on)
        };
        let items = vec![
            item("New group", super::new_group).icon(Icon::Users),
            item("Stories", crate::you::stories::open).icon(Icon::Layers),
            item("Message and group requests", super::pages::requests).icon(Icon::Inbox),
            item("Chat lists", super::pages::lists).icon(Icon::Layers),
            item("Mark all as read", |_, cx| mark_all_read(cx)).icon(Icon::Check),
            view("Favourites", Icon::Heart, Filter::Favourites).rule(),
            view("Groups", Icon::Users, Filter::Groups),
            view("Channels", Icon::Megaphone, Filter::Channels),
        ];
        overlay::menu_at_click(event, items, window, cx);
    }

    /// The banners over the search: offline, the account's standing, a sync problem.
    fn banners(&self, l: Look, cx: &App) -> Vec<AnyElement> {
        let app = self.model.read(cx);
        let mut out = Vec::new();
        if matches!(app.link, Link::Retrying | Link::Refused(_)) {
            out.push(
                banner(
                    Tone::Warning,
                    Icon::WifiOff,
                    "You're offline. Messages you send will go out when you're back online.",
                    l,
                )
                .into_any_element(),
            );
        }
        let standing = match app.plan.standing {
            Standing::Good => None,
            Standing::Limited => Some((
                Tone::Warning,
                Icon::Clock,
                "New conversations are slowed for a while. Your chats with contacts aren't affected.",
            )),
            Standing::Suspended => Some((
                Tone::Danger,
                Icon::Ban,
                "Your account can't send messages or start calls. You can still read, export and appeal.",
            )),
        };
        if let Some((tone, glyph, words)) = standing {
            out.push(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_1()
                    .child(banner(tone, glyph, words, l))
                    .child(
                        button("standing-more", "What this means")
                            .ghost()
                            .small()
                            .on_click(|_, window, cx| crate::plans::open(window, cx)),
                    )
                    .into_any_element(),
            );
        }
        out.extend(crate::plans::testing_notice(l, cx));
        // The main phone's chats on their way here, or why they didn't come.
        match self.history {
            HistoryState::Coming { messages } if messages > 0 => out.push(
                banner(
                    Tone::Info,
                    Icon::Phone,
                    format!(
                        "Bringing {} from your phone…",
                        if messages == 1 {
                            "1 message".to_owned()
                        } else {
                            format!("{messages} messages")
                        }
                    ),
                    l,
                )
                .into_any_element(),
            ),
            HistoryState::Failed => out.push(
                banner(
                    Tone::Warning,
                    Icon::Phone,
                    "Your earlier chats couldn't be brought over from your phone. New messages arrive as usual.",
                    l,
                )
                .into_any_element(),
            ),
            _ => {}
        }
        if let Some(problem) = &self.sync_problem {
            out.push(banner(Tone::Warning, Icon::Alert, sentence(problem), l).into_any_element());
        }
        out
    }

    /// The lists capsule: All, the person's lists, the menu's view while it is chosen, and
    /// the way to the lists' page.
    fn capsule(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let current = self.shown.read(cx).filter.clone();
        let names = {
            let app = self.model.read(cx);
            model::list_names(&app.settings.lists, &app.chats)
        };
        let mut views = vec![Filter::All];
        if current.is_from_menu() {
            views.push(current.clone());
        }
        views.extend(names.into_iter().map(Filter::List));
        let round = l.skin == dt::Skin::Apple;
        let count = views.len();
        let track = div()
            .id("chat-views")
            .role(Role::TabList)
            .aria_label("Chat lists")
            .flex()
            .flex_none()
            .items_center()
            .p(px(4.))
            .gap(px(2.))
            .children(views.into_iter().enumerate().map(|(i, view)| {
                let on = view == current;
                let label: SharedString = view.label().into();
                let mut segment = div()
                    .id(("chat-view", i))
                    .role(Role::Tab)
                    .aria_label(label.clone())
                    .aria_selected(on)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .h(px(28.))
                    .px_3()
                    .flex()
                    .flex_none()
                    .items_center()
                    .rounded(px(if round { dt::RADIUS_FULL } else { l.r.control }))
                    .text_size(px(dt::font::SMALL))
                    .font_weight(FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .on_click(move |_, _, cx| show(view.clone(), cx))
                    .child(label);
                if on {
                    segment = segment
                        .bg(c(l.p.raised))
                        .border_1()
                        .border_color(c(l.p.border))
                        .shadow(shadow(l.p.foreground, 0.08, 1., 2.))
                        .text_color(c(l.p.foreground));
                } else {
                    segment = segment.text_color(c(l.p.muted_foreground));
                }
                segment
            }));
        // The lists scroll sideways when they don't fit; the plus stays in reach.
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .pl_4()
            .pr_2()
            .pt_1()
            .pb_2()
            .child(
                div()
                    .id("chat-views-scroll")
                    .min_w_0()
                    .flex()
                    .overflow_x_scroll()
                    .bg(c(l.p.secondary))
                    .rounded(px(if round {
                        dt::RADIUS_FULL
                    } else {
                        l.r.control + 2.
                    }))
                    .child(track),
            )
            .child(
                icon_btn("manage-lists", Icon::Plus, "Manage chat lists")
                    .on_click(|_, window, cx| super::pages::lists(window, cx)),
            )
            .into_any_element()
    }

    /// A quiet row under or over the chats: a glyph in the avatars' column and a label.
    fn quiet_row(
        id: &'static str,
        glyph: Icon,
        label: String,
        spoken: String,
        dot: bool,
        l: Look,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(SharedString::from(spoken))
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .mx_2()
            .px_2()
            .h(px(40.))
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .rounded(px(l.r.control))
            .hover(move |s| s.bg(c(l.p.muted)))
            .focus_visible(move |s| s.bg(c(l.p.accent)).shadow(ring(l)))
            .on_click(on_click)
            .child(
                div()
                    .w(px(row::AVATAR))
                    .flex()
                    .flex_none()
                    .justify_center()
                    .child(icon(glyph, 16., l.p.muted_foreground)),
            )
            .child(
                text(label, dt::font::SMALL, 18., l.p.muted_foreground)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM),
            )
            .when(dot, |el| {
                el.child(
                    div()
                        .size(px(8.))
                        .flex_none()
                        .rounded_full()
                        .bg(c(l.p.primary)),
                )
            })
            .child(div().w(px(2.)))
            .into_any_element()
    }

    fn place(&self, chat: &ChatItem, index: usize, count: usize, open: Option<[u8; 16]>) -> Place {
        Place {
            open: open == Some(chat.id),
            typing: self.typing.contains_key(&chat.id),
            typists: self.typists(chat),
            index,
            count,
            query: None,
        }
    }

    /// The inbox: everything under the capsule while nothing is searched.
    fn inbox_body(&mut self, wide: bool, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let open = self.nav.read(cx).chat;
        let (filter, unread, show_all) = {
            let shown = self.shown.read(cx);
            (shown.filter.clone(), shown.unread, shown.show_all)
        };
        let chats = self.model.read(cx).chats.clone();
        let inbox: Inbox = model::inbox(&chats, &filter, unread, wide, show_all);
        let order = inbox.order();
        if self.shown.read(cx).order != order {
            // Kept for Next chat and Previous chat; nothing is drawn from it.
            self.shown.update(cx, |shown, _| shown.order = order);
        }
        let plain = filter == Filter::All && !unread;
        let requests = chats.iter().filter(|c| c.request).count();
        let locked = chats.iter().any(|c| c.locked);
        let (archived, archived_unread) = model::archived(&chats);

        let mut body: Vec<AnyElement> = Vec::new();
        if plain && requests > 0 {
            let label = model::counted(requests, "message request", "message requests");
            body.push(
                div()
                    .id("requests")
                    .role(Role::Button)
                    .aria_label(SharedString::from(label.clone()))
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .mx_4()
                    .mb_2()
                    .px_3()
                    .h(px(36.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .rounded(px(l.r.control))
                    .bg(c(l.p.secondary))
                    .hover(move |s| s.bg(c(l.p.muted)))
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .on_click(|_, window, cx| super::pages::requests(window, cx))
                    .child(icon(Icon::Inbox, 16., l.p.foreground))
                    .child(
                        text(label, dt::font::SMALL, 18., l.p.foreground)
                            .flex_1()
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(icon(Icon::ChevronRight, 16., l.p.muted_foreground))
                    .into_any_element(),
            );
        }
        if !inbox.pinned.is_empty() {
            let count = inbox.pinned.len();
            let tiles: Vec<AnyElement> = inbox
                .pinned
                .iter()
                .enumerate()
                .map(|(i, chat)| {
                    pinned_tile(chat, &self.place(chat, i, count, open), wide, l, cx)
                        .into_any_element()
                })
                .collect();
            body.push(
                div()
                    .id("pinned")
                    .role(Role::ListBox)
                    .aria_label("Pinned chats")
                    .flex_none()
                    .grid()
                    .grid_cols(4)
                    .gap(px(4.))
                    .px_4()
                    .pt_1()
                    .pb_2()
                    .children(tiles)
                    .into_any_element(),
            );
        }
        if !inbox.needs.is_empty() {
            let count = inbox.needs.len();
            let total = count + inbox.more_needs;
            let rows: Vec<AnyElement> = inbox
                .needs
                .iter()
                .enumerate()
                .map(|(i, chat)| {
                    chat_row(chat, &self.place(chat, i, count, open), wide, l, cx)
                        .into_any_element()
                })
                .collect();
            body.push(section_label("Needs a reply", l));
            body.push(list_box("needs-a-reply", "Needs a reply", rows));
            if total > model::MAX_NEEDS {
                let (label, spoken, glyph) = if show_all {
                    (
                        "Show less".to_owned(),
                        "Show less".to_owned(),
                        Icon::ChevronUp,
                    )
                } else {
                    (
                        format!("Show all · {total}"),
                        format!("Show all {total} chats that need a reply"),
                        Icon::ChevronDown,
                    )
                };
                let shown = self.shown.clone();
                body.push(Self::quiet_row(
                    "needs-more",
                    glyph,
                    label,
                    spoken,
                    false,
                    l,
                    move |_, _, cx| {
                        shown.update(cx, |shown, cx| {
                            shown.show_all = !shown.show_all;
                            cx.notify();
                        });
                    },
                ));
            }
        }
        if !inbox.recent.is_empty() {
            let count = inbox.recent.len();
            let rows: Vec<AnyElement> = inbox
                .recent
                .iter()
                .enumerate()
                .map(|(i, chat)| {
                    chat_row(chat, &self.place(chat, i, count, open), wide, l, cx)
                        .into_any_element()
                })
                .collect();
            if !inbox.needs.is_empty() {
                body.push(section_label("Recent", l));
            }
            body.push(list_box("chat-list", "Chats", rows));
        }
        if inbox.is_empty() {
            let (heading, sentence) = filter.empty_copy(unread);
            let action = if unread {
                let shown = self.shown.clone();
                Some(
                    button("show-all-chats", "Show all chats")
                        .ghost()
                        .on_click(move |_, _, cx| {
                            shown.update(cx, |shown, cx| {
                                shown.unread = false;
                                cx.notify();
                            });
                        })
                        .into_any_element(),
                )
            } else if filter == Filter::All {
                Some(
                    button("start-a-chat", "Start a chat")
                        .primary()
                        .on_click(|_, window, cx| super::new_chat(window, cx))
                        .into_any_element(),
                )
            } else {
                None
            };
            let glyph = match filter {
                Filter::Favourites => Icon::Heart,
                Filter::Groups => Icon::Users,
                Filter::Channels => Icon::Megaphone,
                Filter::List(_) => Icon::Layers,
                Filter::All => Icon::Chats,
            };
            body.push(
                div()
                    .flex_none()
                    .min_h(px(340.))
                    .flex()
                    .child(empty_state(glyph, heading, sentence, action, l))
                    .into_any_element(),
            );
        }
        if plain && (locked || archived > 0) {
            body.push(div().h(px(8.)).flex_none().into_any_element());
        }
        if plain && locked {
            body.push(Self::quiet_row(
                "locked-chats",
                Icon::Lock,
                "Locked chats".into(),
                "Locked chats".into(),
                false,
                l,
                |_, window, cx| super::pages::locked(window, cx),
            ));
        }
        if plain && archived > 0 {
            let spoken = if archived_unread {
                format!(
                    "Archived, {}, some unread",
                    model::counted(archived, "chat", "chats")
                )
            } else {
                format!("Archived, {}", model::counted(archived, "chat", "chats"))
            };
            body.push(Self::quiet_row(
                "archived-chats",
                Icon::Archive,
                format!("Archived · {archived}"),
                spoken,
                archived_unread,
                l,
                |_, window, cx| super::pages::archived(window, cx),
            ));
        }
        body.push(div().h(px(16.)).flex_none().into_any_element());
        div()
            .id("inbox")
            .track_focus(&self.body)
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .on_key_down(arrows)
            .children(body)
            .into_any_element()
    }

    /// What the search found: chats, messages, contacts.
    fn results(&mut self, wide: bool, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let open = self.nav.read(cx).chat;
        let query = self.query.clone();
        let (chats, contacts) = {
            let app = self.model.read(cx);
            let chats = model::search_chats(&app.chats, &query);
            // People whose chat isn't already above.
            let contacts: Vec<SavedContact> = model::contacts_az(&app.contacts, &query)
                .into_iter()
                .filter(|p| !chats.iter().any(|c| c.title == p.name))
                .collect();
            (chats, contacts)
        };
        let hits = self.shown_hits(cx);
        let (reduced, me) = {
            let app = self.model.read(cx);
            (!app.settings.animations, app.me())
        };

        let mut body: Vec<AnyElement> = Vec::new();
        if !chats.is_empty() {
            let count = chats.len();
            let rows: Vec<AnyElement> = chats
                .iter()
                .enumerate()
                .map(|(i, chat)| {
                    let mut place = self.place(chat, i, count, open);
                    place.query = Some(query.clone());
                    chat_row(chat, &place, wide, l, cx).into_any_element()
                })
                .collect();
            body.push(section_label("Chats", l));
            body.push(list_box("found-chats", "Chats", rows));
        }
        if !hits.is_empty() {
            let count = hits.len();
            let rows: Vec<AnyElement> = hits
                .iter()
                .enumerate()
                .map(|(i, hit)| Self::hit_row(hit, &query, me, i, count, l, cx))
                .collect();
            body.push(section_label("Messages", l));
            body.push(list_box("found-messages", "Messages", rows));
        } else if self.searching {
            body.push(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .child(spinner(16., l, reduced))
                    .child(caption("Searching messages…", l))
                    .into_any_element(),
            );
        }
        if self.search_failed {
            body.push(
                div()
                    .px_4()
                    .py_2()
                    .flex_none()
                    .child(caption("Messages couldn't be searched just now.", l))
                    .into_any_element(),
            );
        }
        if !contacts.is_empty() {
            let count = contacts.len();
            let rows: Vec<AnyElement> = contacts
                .iter()
                .enumerate()
                .map(|(i, person)| contact_row(person, i, count, l))
                .collect();
            body.push(section_label("Contacts", l));
            body.push(list_box("found-contacts", "Contacts", rows));
        }
        if body.is_empty() {
            body.push(
                div()
                    .flex_none()
                    .min_h(px(340.))
                    .flex()
                    .child(empty_state(
                        Icon::Search,
                        "No results",
                        "Try another spelling, or search for a name, a username or words from a message.",
                        None,
                        l,
                    ))
                    .into_any_element(),
            );
        }
        body.push(div().h(px(16.)).flex_none().into_any_element());
        div()
            .id("search-results")
            .track_focus(&self.body)
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .on_key_down(arrows)
            .children(body)
            .into_any_element()
    }

    /// A message the search found: whose chat, when, and the words around the match.
    fn hit_row(
        hit: &SearchHit,
        query: &str,
        me: Option<[u8; 16]>,
        index: usize,
        count: usize,
        l: Look,
        cx: &mut App,
    ) -> AnyElement {
        let (chat, author, id) = (hit.chat, hit.author, hit.id);
        let when = when_label(hit.sent_ms);
        let (mut cut, mut range) = model::snippet(&hit.text, query);
        // The person's own words say so: the row's name is the chat's, not the author's.
        let who = if me == Some(author) { "You: " } else { "" };
        if !who.is_empty() {
            cut.insert_str(0, who);
            range = range.map(|r| r.start + who.len()..r.end + who.len());
        }
        let title = if hit.chat_title.trim().is_empty() {
            "Someone new".to_owned()
        } else {
            hit.chat_title.clone()
        };
        div()
            .id(("hit", index))
            .role(Role::ListBoxOption)
            .aria_label(SharedString::from(format!(
                "{title}, {when}: {who}{}",
                hit.text
            )))
            .aria_selected(false)
            .aria_position_in_set(index + 1)
            .aria_size_of_set(count)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .mx_2()
            .px_2()
            .py_2()
            .min_h(px(64.))
            .flex()
            .flex_none()
            .items_start()
            .gap_3()
            .rounded(px(l.r.control))
            .hover(move |s| s.bg(c(l.p.muted)))
            .focus_visible(move |s| s.bg(c(l.p.accent)).shadow(ring(l)))
            .on_click(move |_, window, cx| crate::chat::reveal(chat, author, id, window, cx))
            .child(avatar(chat, &title, 40., l, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                text(title, dt::font::BODY_DESKTOP, 20., l.p.foreground)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                text(when, dt::font::CAPTION, 16., l.p.muted_foreground)
                                    .flex_none()
                                    .whitespace_nowrap(),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(dt::font::SMALL))
                            .line_height(px(18.))
                            .text_color(c(l.p.muted_foreground))
                            .line_clamp(2)
                            .child(marked(cut, range, l)),
                    ),
            )
            .into_any_element()
    }
}

/// The arrow keys move through a list's chats.
fn arrows(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    match event.keystroke.key.as_str() {
        "down" => window.focus_next(cx),
        "up" => window.focus_prev(cx),
        _ => return,
    }
    cx.stop_propagation();
}

/// Opens the chat with the saved contact's username.
pub fn message_username(username: String, cx: &mut App) {
    send(
        cx,
        move |core| async move { core.find(username).await },
        |found: Result<Found, CoreError>, cx| match found {
            Ok(Found::Account { account, .. }) => nav::open_chat(account, cx),
            Ok(Found::Group { group }) => nav::open_chat(group, cx),
            Ok(Found::WaitingForApproval) => {
                toast::show("You asked to join. An admin will let you in.", cx);
            }
            Err(e) => toast::show(sentence(&e.to_string()), cx),
        },
    );
}

/// A saved contact the search found, or New chat lists: pressing it opens their chat.
pub fn contact_row(person: &SavedContact, index: usize, count: usize, l: Look) -> AnyElement {
    let username = person.username.clone();
    let reachable = !username.is_empty();
    let handle = if reachable {
        format!("@{username}")
    } else {
        "No username saved".to_owned()
    };
    let mut el = div()
        .id(("contact", index))
        .role(Role::ListBoxOption)
        .aria_label(SharedString::from(format!("{}, {handle}", person.name)))
        .aria_selected(false)
        .aria_position_in_set(index + 1)
        .aria_size_of_set(count)
        .mx_2()
        .px_2()
        .min_h(px(56.))
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .rounded(px(l.r.control))
        .child(initials_disc(&person.name, 40., l))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    text(
                        person.name.clone(),
                        dt::font::BODY_DESKTOP,
                        20.,
                        l.p.foreground,
                    )
                    .truncate(),
                )
                .child(text(handle, dt::font::SMALL, 18., l.p.muted_foreground).truncate()),
        );
    if reachable {
        el = el
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .hover(move |s| s.bg(c(l.p.muted)))
            .focus_visible(move |s| s.bg(c(l.p.accent)).shadow(ring(l)))
            .on_click(move |_, _, cx| message_username(username.clone(), cx));
    } else {
        el = el.opacity(0.6);
    }
    el.into_any_element()
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let wide = crate::shell::root::is_wide(window);
        let unread = self.shown.read(cx).unread;
        let searching = !self.query.is_empty();
        let actions = vec![
            icon_btn("new-chat", Icon::Compose, "New chat")
                .on_click(|_, window, cx| super::new_chat(window, cx))
                .into_any_element(),
            icon_btn("chats-more", Icon::More, "More options")
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    this.more_menu(event, window, cx);
                }))
                .into_any_element(),
        ];
        let banners = self.banners(l, cx);
        let shown = self.shown.clone();
        let search_row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .px_4()
            .py_2()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    // Down leaves the field for the first row under it.
                    "down" => {
                        window.focus(&this.body, cx);
                        window.focus_next(cx);
                    }
                    "escape" if !this.query.is_empty() => this.clear_search(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(search_field(&self.search, "Search chats and messages", l))
            .child(
                icon_btn("unread-only", Icon::Filter, "Unread")
                    .selected(unread)
                    .on_click(move |_, _, cx| {
                        shown.update(cx, |shown, cx| {
                            shown.unread = !shown.unread;
                            cx.notify();
                        });
                    }),
            );
        let body = if searching {
            self.results(wide, l, cx)
        } else {
            self.inbox_body(wide, l, cx)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(list_header("Chats", actions, l))
            .when(!banners.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .gap_2()
                        .px_4()
                        .pt_2()
                        .children(banners),
                )
            })
            .child(search_row)
            .when(!searching, |el| el.child(self.capsule(l, cx)))
            .child(div().flex_1().min_h_0().child(body))
    }
}

/// Runs a change to the synced settings: what the core holds, changed by `edit`, is saved.
pub fn change_settings(
    cx: &mut App,
    failed: &'static str,
    edit: impl FnOnce(&mut songbird_session::Settings),
) {
    let mut next = app_model(cx).read(cx).settings.clone();
    edit(&mut next);
    attempt(cx, failed, move |core| async move {
        core.set_settings(next).await
    });
}
