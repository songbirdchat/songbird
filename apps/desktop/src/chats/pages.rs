//! The pages the chat list opens beside it: Archived, Message requests,
//! Locked chats and Chat lists.

use std::collections::{HashMap, HashSet};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, FontWeight, KeyDownEvent, Role, SharedString,
    Subscription, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{ChatItem, CoreError, GroupKeyReview, Known, MAX_LIST_CHARS};

use super::list::{change_settings, show};
use super::model::{self, Filter};
use super::row::{self, Place, chat_row, key, sentence, shown_title};
use crate::core::model::{AppModel, core, model as app_model, run, send};
use crate::design::overlay::{self, item};
use crate::design::time::when_label;
use crate::design::{
    Icon, Look, Tone, avatar, banner, button, c, card, empty_state, field, footnote, icon_btn,
    look, ring, said, section_title, small, text, toast,
};
use crate::shell::nav::{self, Nav};
use crate::shell::page::page;

/// The arrow keys move through a page's chats.
fn arrows(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    match event.keystroke.key.as_str() {
        "down" => window.focus_next(cx),
        "up" => window.focus_prev(cx),
        _ => return,
    }
    cx.stop_propagation();
}

/// A page's chats as a list box.
fn chat_rows(
    label: &'static str,
    chats: &[ChatItem],
    open: Option<[u8; 16]>,
    wide: bool,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let count = chats.len();
    let rows: Vec<AnyElement> = chats
        .iter()
        .enumerate()
        .map(|(index, chat)| {
            let place = Place {
                open: open == Some(chat.id),
                typing: false,
                typists: Vec::new(),
                index,
                count,
                query: None,
            };
            chat_row(chat, &place, wide, l, cx).into_any_element()
        })
        .collect();
    div()
        .id(label)
        .role(Role::ListBox)
        .aria_label(label)
        .flex()
        .flex_col()
        .gap(px(2.))
        .py_2()
        .on_key_down(arrows)
        .children(rows)
        .into_any_element()
}

/// An empty page's state, with room around it.
fn empty(
    glyph: Icon,
    heading: &'static str,
    sentence: &'static str,
    action: Option<AnyElement>,
    l: Look,
) -> AnyElement {
    div()
        .min_h(px(360.))
        .flex()
        .child(empty_state(glyph, heading, sentence, action, l))
        .into_any_element()
}

// ---------------------------------------------------------------- archived

/// The archived chats.
struct Archived {
    model: Entity<AppModel>,
    nav: Entity<Nav>,
    _subscriptions: Vec<Subscription>,
}

/// Opens Archived.
pub fn archived(_window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = app_model(cx);
        let nav = nav::state(cx);
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&nav, |_, _, cx| cx.notify()),
        ];
        Archived {
            model,
            nav,
            _subscriptions: subscriptions,
        }
    });
    nav::set_tab(nav::Tab::Chats, cx);
    nav::show("archived", view, cx);
}

impl Render for Archived {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let wide = crate::shell::root::is_wide(window);
        let open = self.nav.read(cx).chat;
        let (chats, keep) = {
            let app = self.model.read(cx);
            let chats: Vec<ChatItem> = app
                .chats
                .iter()
                .filter(|c| model::in_archive(c))
                .cloned()
                .collect();
            (chats, app.settings.keep_archived)
        };
        let actions = vec![
            icon_btn("archive-settings", Icon::Settings, "Archive settings")
                .on_click(move |event: &ClickEvent, window, cx| {
                    let items = vec![
                        item("Keep chats archived", move |_, cx| {
                            change_settings(cx, "Couldn't change the setting", move |s| {
                                s.keep_archived = !keep;
                            });
                        })
                        .checked(keep),
                    ];
                    overlay::menu_at_click(event, items, window, cx);
                })
                .into_any_element(),
        ];
        let note = if keep {
            "These chats stay archived when new messages arrive."
        } else {
            "These chats move back to Chats when a new message arrives."
        };
        let mut body = div().flex().flex_col().child(footnote(note, l));
        if chats.is_empty() {
            body = body.child(empty(
                Icon::Archive,
                "No archived chats",
                "Archive a chat from its menu to move it out of your chat list. You can bring it back any time.",
                None,
                l,
            ));
        } else {
            body = body.child(chat_rows("Archived chats", &chats, open, wide, l, cx));
        }
        page("archived", "Archived", actions, body, window, cx)
    }
}

// ---------------------------------------------------------------- requests

/// Why someone is reported (the protocol's `report::Reason`).
const REASONS: [(u8, &str); 5] = [
    (1, "Spam or scam"),
    (2, "Harassment or threats"),
    (3, "Content that may be illegal"),
    (4, "Pretending to be someone else"),
    (5, "Something else"),
];

/// How many of a request's last messages a report sends.
const REPORTED: u32 = 10;

/// A key lookup cannot release a held message.
#[derive(Clone, Copy)]
enum Decision {
    CheckKeys,
    Send,
    Stop,
}

/// Message requests and local group reviews.
struct Requests {
    model: Entity<AppModel>,
    /// The usernames of the people asking, as far as this device knows them.
    usernames: HashMap<[u8; 16], String>,
    asked: HashSet<[u8; 16]>,
    groups: Vec<GroupKeyReview>,
    fetching: bool,
    deciding: bool,
    failed: bool,
    _subscriptions: Vec<Subscription>,
}

/// Opens Message requests.
pub fn requests(_window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = app_model(cx);
        let subscriptions = vec![cx.observe(&model, |this: &mut Requests, _, cx| {
            this.learn(cx);
            cx.notify();
        })];
        let mut page = Requests {
            model,
            usernames: HashMap::new(),
            asked: HashSet::new(),
            groups: Vec::new(),
            fetching: false,
            deciding: false,
            failed: false,
            _subscriptions: subscriptions,
        };
        page.learn(cx);
        page.reload(cx);
        page
    });
    nav::set_tab(nav::Tab::Chats, cx);
    nav::show("requests", view, cx);
}

impl Requests {
    /// Local inspection only. The directory is contacted exclusively on consent.
    fn reload(&mut self, cx: &mut Context<Self>) {
        if self.fetching || self.deciding {
            return;
        }
        self.fetching = true;
        self.failed = false;
        cx.notify();
        run(
            cx,
            |core| async move { core.group_key_reviews().await },
            |this, result, cx| {
                this.fetching = false;
                match result {
                    Ok(groups) => this.groups = groups,
                    Err(_) => {
                        this.groups.clear();
                        this.failed = true;
                    }
                }
                cx.notify();
            },
        );
    }

    fn decide(&mut self, token: String, decision: Decision, cx: &mut Context<Self>) {
        if self.deciding || self.fetching {
            return;
        }
        self.deciding = true;
        cx.notify();
        run(
            cx,
            move |core| async move {
                match decision {
                    Decision::Send => core.decide_group_send(token, true).await,
                    Decision::Stop => core.decide_group_send(token, false).await,
                    Decision::CheckKeys => core.request_group_keys(token).await,
                }
            },
            move |this, result, cx| {
                this.deciding = false;
                match result {
                    Ok(()) => toast::show(
                        match decision {
                            Decision::Send => "Message queued.",
                            Decision::Stop => "Retry stopped.",
                            Decision::CheckKeys => "Device keys checked.",
                        },
                        cx,
                    ),
                    Err(e) => toast::show(sentence(&e.to_string()), cx),
                }
                this.reload(cx);
                cx.notify();
            },
        );
    }

    fn review(
        &self,
        index: usize,
        review: &GroupKeyReview,
        l: Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let heading = if review.outgoing {
            "Review queued message"
        } else if review.applicant {
            "Link applicant"
        } else if review.invitation {
            "Group invitation"
        } else {
            "Group membership update"
        };
        let mut plate = card(l)
            .id(("review", index))
            .flex()
            .flex_col()
            .gap_2()
            .child(said(heading, dt::font::SMALL, 18., l.p.muted_foreground))
            .child(
                said(
                    review.title.clone(),
                    dt::font::BODY_DESKTOP,
                    20.,
                    l.p.foreground,
                )
                .line_clamp(2),
            );
        let busy = self.deciding || self.fetching;
        // The core binds each decision to exactly the displayed set of devices.
        let token = review.token.clone();
        if review.outgoing {
            let preview = if review.preview.is_empty() {
                "Message without a text preview"
            } else {
                &review.preview
            };
            plate = plate.child(small(preview.to_owned(), l))
                .child(small("The group gained a member or device. Send this message to the accounts and devices below?", l));
            for recipient in &review.recipients {
                plate = plate.child(small(recipient.clone(), l));
            }
            let stop = token.clone();
            plate = plate.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        button(("send-group", index), "Send to these devices")
                            .small()
                            .primary()
                            .disabled(busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.decide(token.clone(), Decision::Send, cx)
                            })),
                    )
                    .child(
                        button(("stop-group", index), "Stop retrying")
                            .small()
                            .disabled(busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.decide(stop.clone(), Decision::Stop, cx)
                            })),
                    ),
            );
        } else {
            if review.applicant {
                plate = plate.child(small("Looking up this applicant’s keys tells Songbird which account you checked. Delivery requires contact access. Any required admin approval is separate.", l));
            } else {
                plate = plate.child(small(format!("From {}", review.sender), l))
                    .child(small("Requesting keys tells Songbird which accounts you looked up and may reveal who shares a group. If verification succeeds, the invitation or update applies automatically.", l));
            }
            for account in &review.accounts {
                plate = plate.child(small(nav::hex(account), l));
            }
            plate = plate.child(
                div().flex().child(
                    button(("lookup-group", index), "Request these keys")
                        .small()
                        .primary()
                        .disabled(busy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.decide(token.clone(), Decision::CheckKeys, cx)
                        })),
                ),
            );
        }
        div().px_4().pb_3().child(plate).into_any_element()
    }

    /// Asks the core for the username of each person asking, once.
    fn learn(&mut self, cx: &mut Context<Self>) {
        let new: Vec<[u8; 16]> = self
            .model
            .read(cx)
            .chats
            .iter()
            .filter(|c| c.request && !self.asked.contains(&c.id))
            .map(|c| c.id)
            .collect();
        for id in new {
            self.asked.insert(id);
            run(
                cx,
                move |core| async move { core.known(id).await },
                move |this: &mut Requests, known: Result<Known, CoreError>, cx| {
                    if let Ok(known) = known
                        && !known.username.is_empty()
                    {
                        this.usernames.insert(id, known.username);
                        cx.notify();
                    }
                },
            );
        }
    }

    /// One request: who, their first words, and the three answers.
    fn request(&self, chat: &ChatItem, l: Look, cx: &mut App) -> AnyElement {
        let id = chat.id;
        let who = shown_title(chat);
        let handle = match self.usernames.get(&id) {
            Some(username) => format!("@{username} · Not in your contacts"),
            None => "Not in your contacts".to_owned(),
        };
        let when = if chat.last_ms == 0 {
            String::new()
        } else {
            when_label(chat.last_ms)
        };
        let k = key(&id);
        let (block_who, report_who) = (who.clone(), who.clone());
        let head = div()
            .id(("request-open", k))
            .role(Role::Button)
            .aria_label(SharedString::from(format!(
                "{who}, {handle}, {when}. Opens the chat"
            )))
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(l.r.control))
            .focus_visible(move |s| s.shadow(ring(l)))
            .hover(|s| s.opacity(0.85))
            .on_click(move |_, _, cx| nav::open_chat(id, cx))
            .child(avatar(id, &who, 48., l, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        text(who.clone(), dt::font::BODY_DESKTOP, 20., l.p.foreground)
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(text(handle, dt::font::SMALL, 18., l.p.muted_foreground).truncate()),
            )
            .child(
                text(when, dt::font::CAPTION, 16., l.p.muted_foreground)
                    .flex_none()
                    .whitespace_nowrap(),
            );
        let mut plate = card(l).flex().flex_col().gap_3().child(head);
        if !chat.preview.is_empty() {
            plate = plate.child(
                div()
                    .p(px(10.))
                    .rounded(px(l.r.control))
                    .bg(c(l.p.muted))
                    .child(
                        said(chat.preview.clone(), dt::font::SMALL, 18., l.p.foreground)
                            .line_clamp(3),
                    ),
            );
        }
        plate = plate.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    button(("request-block", k), "Block")
                        .small()
                        .spoken(format!("Block {who}"))
                        .on_click(move |_, window, cx| {
                            row::confirm_block(id, &block_who, window, cx);
                        }),
                )
                .child(
                    button(("request-report", k), "Report")
                        .small()
                        .spoken(format!("Report {who}"))
                        .on_click(move |event: &ClickEvent, window, cx| {
                            let items = REASONS
                                .iter()
                                .map(|&(reason, label)| {
                                    let who = report_who.clone();
                                    item(label, move |window, cx| {
                                        confirm_report(id, &who, reason, window, cx);
                                    })
                                })
                                .collect();
                            overlay::menu_at_click(event, items, window, cx);
                        }),
                )
                .child(
                    button(("request-accept", k), "Accept")
                        .small()
                        .primary()
                        .spoken(format!("Accept {who}"))
                        .on_click(move |_, _, cx| {
                            send(
                                cx,
                                move |core| async move { core.accept_request(id).await },
                                |answer: Result<(), CoreError>, cx| match answer {
                                    Ok(()) => toast::show(
                                        "Request accepted. They can now see that you read their messages.",
                                        cx,
                                    ),
                                    Err(e) => toast::show(sentence(&e.to_string()), cx),
                                },
                            );
                        }),
                ),
        );
        div().px_4().pb_3().child(plate).into_any_element()
    }
}

/// Asks, then reports the person's messages in the request and blocks them.
fn confirm_report(id: [u8; 16], who: &str, reason: u8, window: &mut Window, cx: &mut App) {
    overlay::confirm(
        &format!("Report {who}?"),
        "Their messages in this request are sent to Songbird for review, and they're blocked. They won't be told.",
        "Report and block",
        window,
        cx,
        move |_, cx| {
            send(
                cx,
                move |core| async move {
                    core.report(id, reason, REPORTED).await?;
                    core.block(id).await
                },
                |answer: Result<(), CoreError>, cx| match answer {
                    Ok(()) => toast::show("Reported and blocked", cx),
                    Err(e) => toast::show(sentence(&e.to_string()), cx),
                },
            );
        },
    );
}

impl Render for Requests {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let chats: Vec<ChatItem> = self
            .model
            .read(cx)
            .chats
            .iter()
            .filter(|c| c.request)
            .cloned()
            .collect();
        let mut body = div().flex().flex_col();
        if self.failed {
            body = body.child(
                div().px_4().pb_3().child(
                    button("retry-requests", "Retry loading group requests")
                        .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
                ),
            );
        } else if self.fetching && self.groups.is_empty() {
            body = body.child(footnote("Checking group requests…", l));
        }
        for (index, group) in self.groups.iter().enumerate() {
            body = body.child(self.review(index, group, l, cx));
        }
        if chats.is_empty() && self.groups.is_empty() && !self.fetching && !self.failed {
            body = body.child(empty(
                Icon::Inbox,
                "No requests",
                "Message requests and group updates that need your approval appear here.",
                None,
                l,
            ));
        } else if !chats.is_empty() {
            body = body.child(div().px_4().pt_2().pb_3().child(banner(
                Tone::Info,
                Icon::Shield,
                "They're not in your contacts. They won't know you've seen this until you accept.",
                l,
            )));
            for chat in &chats {
                body = body.child(self.request(chat, l, cx));
            }
        }
        let refresh = icon_btn("requests-refresh", Icon::Refresh, "Refresh group requests")
            .disabled(self.fetching || self.deciding)
            .on_click(cx.listener(|this, _, _, cx| this.reload(cx)))
            .into_any_element();
        page("requests", "Requests", vec![refresh], body, window, cx)
    }
}

// ---------------------------------------------------------------- locked

/// The locked chats, once the person has shown it is them.
struct Locked {
    model: Entity<AppModel>,
    nav: Entity<Nav>,
    /// The app has a passcode, and the person was asked for it (or for the device's own
    /// check) before this page opened. Without a passcode the chats don't show.
    open: bool,
    _subscriptions: Vec<Subscription>,
}

/// Opens Locked chats: only after the person proves it is them. With no app passcode set,
/// the page says to set one.
pub fn locked(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    send(
        cx,
        |core| async move { core.app_lock_status().await },
        move |status, cx| {
            let on = match status {
                Ok(status) => status.on,
                Err(e) => {
                    toast::show(sentence(&e.to_string()), cx);
                    return;
                }
            };
            let _closed = handle.update(cx, |_, window, cx| {
                if on {
                    crate::lock::confirm("See your locked chats", window, cx, |ok, _, cx| {
                        if ok {
                            show_locked(true, cx);
                        }
                    });
                } else {
                    show_locked(false, cx);
                }
            });
        },
    );
}

fn show_locked(open: bool, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = app_model(cx);
        let nav = nav::state(cx);
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&nav, |_, _, cx| cx.notify()),
        ];
        Locked {
            model,
            nav,
            open,
            _subscriptions: subscriptions,
        }
    });
    nav::set_tab(nav::Tab::Chats, cx);
    nav::show("locked", view, cx);
}

impl Render for Locked {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let wide = crate::shell::root::is_wide(window);
        let open = self.nav.read(cx).chat;
        let chats: Vec<ChatItem> = self
            .model
            .read(cx)
            .chats
            .iter()
            .filter(|c| c.locked)
            .cloned()
            .collect();
        let body = if !self.open {
            div().child(empty(
                Icon::Lock,
                "Your locked chats",
                "Locked chats open with your app passcode. Set one in Privacy → App lock.",
                Some(
                    button("set-passcode", "Set a passcode")
                        .primary()
                        .on_click(|_, window, cx| crate::lock::open_settings(window, cx))
                        .into_any_element(),
                ),
                l,
            ))
        } else {
            let mut body = div().flex().flex_col().child(footnote(
                "Locked chats don't show in your chat list or in search. To lock or unlock a chat, use its menu.",
                l,
            ));
            if chats.is_empty() {
                body = body.child(empty(
                    Icon::Unlock,
                    "No locked chats",
                    "Chats you lock show here.",
                    None,
                    l,
                ));
            } else {
                body = body.child(chat_rows("Locked chats", &chats, open, wide, l, cx));
            }
            body
        };
        page("locked", "Locked chats", Vec::new(), body, window, cx)
    }
}

// ---------------------------------------------------------------- lists

/// The person's chat lists: made, renamed, moved and deleted here; a press shows a list's
/// chats in Chats.
struct Lists {
    model: Entity<AppModel>,
    input: Entity<InputState>,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// Opens Chat lists.
pub fn lists(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = app_model(cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("New list name"));
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &input,
                window,
                |this: &mut Lists, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.create(window, cx),
                    InputEvent::Change => {
                        this.problem = None;
                        cx.notify();
                    }
                    _ => {}
                },
            ),
        ];
        Lists {
            model,
            input,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    nav::set_tab(nav::Tab::Chats, cx);
    nav::show("chat-lists", view, cx);
}

/// Why `name` can't be a list's name, if it can't: empty, too long, or taken (whatever the
/// case) by a list other than `except`.
fn name_problem(name: &str, lists: &[String], except: Option<&str>) -> Option<&'static str> {
    if name.is_empty() {
        return Some("Give the list a name.");
    }
    if name.chars().count() > MAX_LIST_CHARS {
        return Some("A list's name has at most 24 characters.");
    }
    let taken = lists
        .iter()
        .any(|l| Some(l.as_str()) != except && l.to_lowercase() == name.to_lowercase());
    taken.then_some("That list already exists.")
}

/// Each chat in the list `from` is in `to` instead (or in neither).
fn relabel(from: &str, to: Option<&str>, cx: &mut App) {
    let chats: Vec<([u8; 16], Vec<String>)> = app_model(cx)
        .read(cx)
        .chats
        .iter()
        .filter(|c| c.state.lists.iter().any(|l| l == from))
        .map(|c| (c.id, c.state.lists.clone()))
        .collect();
    let core = core(cx);
    for (id, lists) in chats {
        let mut next: Vec<String> = lists.into_iter().filter(|l| l != from).collect();
        if let Some(to) = to
            && !next.iter().any(|l| l == to)
        {
            next.push(to.to_owned());
        }
        if let Err(e) = core.set_chat_lists(id, next) {
            log::warn!("moving a chat between lists: {e}");
        }
    }
}

impl Lists {
    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.input.read(cx).value().trim().to_owned();
        let lists = self.model.read(cx).settings.lists.clone();
        if let Some(problem) = name_problem(&name, &lists, None) {
            self.problem = Some(problem.into());
            cx.notify();
            return;
        }
        let made = name.clone();
        change_settings(cx, "Couldn't make the list", move |s| s.lists.push(made));
        toast::show(
            format!("List {name} created. Add chats to it from a chat's menu."),
            cx,
        );
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    /// One list: its name and how many chats it holds, then its tools.
    fn list_row(name: &str, index: usize, count: usize, chats: usize, l: Look) -> AnyElement {
        let label = model::counted(chats, "chat", "chats");
        let (show_name, up, down, rename_from, delete_name) = (
            name.to_owned(),
            name.to_owned(),
            name.to_owned(),
            name.to_owned(),
            name.to_owned(),
        );
        let step = |name: String, by: isize| {
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let name = name.clone();
                change_settings(cx, "Couldn't move the list", move |s| {
                    if let Some(i) = s.lists.iter().position(|l| *l == name)
                        && let Some(j) = i.checked_add_signed(by)
                        && j < s.lists.len()
                    {
                        s.lists.swap(i, j);
                    }
                });
            }
        };
        div()
            .min_h(px(l.m.row_h.max(52.)))
            .flex()
            .items_center()
            .gap_1()
            .pr_2()
            .child(
                div()
                    .id(("list-open", index))
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!(
                        "{name}, {label}. Shows the chats in this list"
                    )))
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex_1()
                    .min_w_0()
                    .px_4()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .hover(move |s| s.bg(c(l.p.muted)))
                    .focus_visible(move |s| s.bg(c(l.p.accent)))
                    .on_click(move |_, _, cx| {
                        show(Filter::List(show_name.clone()), cx);
                        nav::pop_to_root(cx);
                    })
                    .child(
                        text(name.to_owned(), dt::font::BODY_DESKTOP, 20., l.p.foreground)
                            .truncate(),
                    )
                    .child(text(label, dt::font::SMALL, 18., l.p.muted_foreground)),
            )
            .child(
                icon_btn(
                    ("list-up", index),
                    Icon::ChevronUp,
                    format!("Move {name} up"),
                )
                .disabled(index == 0)
                .on_click(step(up, -1)),
            )
            .child(
                icon_btn(
                    ("list-down", index),
                    Icon::ChevronDown,
                    format!("Move {name} down"),
                )
                .disabled(index + 1 == count)
                .on_click(step(down, 1)),
            )
            .child(
                icon_btn(("list-rename", index), Icon::Edit, format!("Rename {name}"))
                    .on_click(move |_, window, cx| rename(&rename_from, window, cx)),
            )
            .child(
                icon_btn(
                    ("list-delete", index),
                    Icon::Trash,
                    format!("Delete {name}"),
                )
                .ink(l.p.destructive)
                .on_click(move |_, window, cx| {
                    let gone = delete_name.clone();
                    overlay::confirm(
                        &format!("Delete the list \u{201C}{delete_name}\u{201D}?"),
                        "The chats stay in Chats. Only the list goes.",
                        "Delete list",
                        window,
                        cx,
                        move |_, cx| {
                            let name = gone.clone();
                            change_settings(cx, "Couldn't delete the list", move |s| {
                                s.lists.retain(|l| *l != name);
                            });
                            relabel(&gone, None, cx);
                            // The list's view has nothing to show any more.
                            show(Filter::All, cx);
                        },
                    );
                }),
            )
            .into_any_element()
    }
}

impl Render for Lists {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (lists, counts) = {
            let app = self.model.read(cx);
            let lists = app.settings.lists.clone();
            let counts: Vec<usize> = lists
                .iter()
                .map(|name| {
                    app.chats
                        .iter()
                        .filter(|c| c.state.lists.iter().any(|l| l == name))
                        .count()
                })
                .collect();
            (lists, counts)
        };
        let empty_name = self.input.read(cx).value().trim().is_empty();
        let mut body = div()
            .flex()
            .flex_col()
            .child(section_title("Your lists", l));
        if lists.is_empty() {
            body = body.child(empty(
                Icon::Filter,
                "No lists yet",
                "Make one for Family, Work or anything you like.",
                None,
                l,
            ));
        } else {
            let count = lists.len();
            let rows: Vec<AnyElement> = lists
                .iter()
                .zip(&counts)
                .enumerate()
                .map(|(i, (name, chats))| Lists::list_row(name, i, count, *chats, l))
                .collect();
            body = body.child(crate::design::group(rows, crate::design::INSET_PLAIN, l));
        }
        body = body
            .child(section_title("New list", l))
            .child(
                div()
                    .px_4()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(field(&self.input, "New list name", l)))
                    .child(
                        button("list-create", "Create")
                            .primary()
                            .disabled(empty_name)
                            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                    ),
            )
            .children(self.problem.clone().map(|problem| {
                div()
                    .px_4()
                    .pt_1()
                    .child(small(problem, l).text_color(c(l.p.destructive)))
            }))
            .child(footnote(
                "Your lists sit beside All at the top of Chats. Choose one to see its chats; add a chat to a list from its menu. Only you see them.",
                l,
            ));
        page("chat-lists", "Chat lists", Vec::new(), body, window, cx)
    }
}

/// The sheet that renames a list.
struct Rename {
    from: String,
    input: Entity<InputState>,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// Opens the sheet that renames the list `from`.
fn rename(from: &str, window: &mut Window, cx: &mut App) {
    let from = from.to_owned();
    let view = cx.new(|cx| {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("List name")
                .default_value(from.clone())
        });
        let subscriptions = vec![cx.subscribe_in(
            &input,
            window,
            |this: &mut Rename, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.save(window, cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            },
        )];
        input.update(cx, |input, cx| input.focus(window, cx));
        Rename {
            from,
            input,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    overlay::sheet("Rename list", view.into(), window, cx);
}

impl Rename {
    /// Renames the list and moves its chats with it.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let to = self.input.read(cx).value().trim().to_owned();
        let from = self.from.clone();
        if to == from {
            overlay::close_sheet(window, cx);
            return;
        }
        let lists = app_model(cx).read(cx).settings.lists.clone();
        if let Some(problem) = name_problem(&to, &lists, Some(&from)) {
            self.problem = Some(problem.into());
            cx.notify();
            return;
        }
        let (old, new) = (from.clone(), to.clone());
        change_settings(cx, "Couldn't rename the list", move |s| {
            if let Some(slot) = s.lists.iter_mut().find(|l| **l == old) {
                *slot = new;
            }
        });
        relabel(&from, Some(&to), cx);
        let showing = super::list::shown(cx).read(cx).filter == Filter::List(from);
        if showing {
            show(Filter::List(to), cx);
        }
        overlay::close_sheet(window, cx);
    }
}

impl Render for Rename {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let mut body =
            div()
                .px_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(field(&self.input, "List name", l));
        if let Some(problem) = &self.problem {
            body = body.child(small(problem.clone(), l).text_color(c(l.p.destructive)));
        }
        body.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    button("rename-cancel", "Cancel")
                        .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
                )
                .child(
                    button("rename-save", "Save")
                        .primary()
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lists_name_is_short_and_one_of_a_kind() {
        let lists = vec!["Family".to_owned(), "Work".to_owned()];
        assert_eq!(
            name_problem("", &lists, None),
            Some("Give the list a name.")
        );
        assert_eq!(
            name_problem("family", &lists, None),
            Some("That list already exists.")
        );
        assert_eq!(name_problem("Family", &lists, Some("Family")), None);
        assert_eq!(name_problem("Club", &lists, None), None);
        assert!(name_problem(&"x".repeat(25), &lists, None).is_some());
    }
}
