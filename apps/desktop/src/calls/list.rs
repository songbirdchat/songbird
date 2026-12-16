//! The Calls destination (NSH's `features/calls/tab.rs`): the call history, all of it or the
//! missed calls only (CL-16), a call's page (CL-17), New call (CL-18), and call links: making
//! one, copying it, joining it, revoking it (CL-15).

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, ClipboardItem, Context, Entity, FontWeight, Global,
    MouseButton, MouseDownEvent, Role, SharedString, Subscription, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{
    CallDirection, CallLinkInfo, CallRecord, ChatKind, CoreError, Found, MAX_LINK_NAME,
};

use super::parts::length;
use super::state::{self, center};
use crate::core::model::{AppModel, attempt, follow, model, run, send};
use crate::design::overlay::{self, item};
use crate::design::time::{clock, day_label, day_of, when_label};
use crate::design::{
    INSET_AVATAR, INSET_PLAIN, Icon, Look, Tone, avatar, banner, body, button, c, empty_state,
    footnote, group, icon, icon_btn, labelled_field, look, muted, row, search_field, section_title,
    segmented, small, tag, text, toast, wash,
};
use crate::shell::nav::{self, Nav};
use crate::shell::page::{list_header, page};

/// A call link starts so.
const CALL_LINK: &str = "https://songbird.chat/call#";

/// The call links this device made, as the server still keeps them.
#[derive(Default)]
struct Links {
    all: Vec<CallLinkInfo>,
}

struct SharedLinks(Entity<Links>);

impl Global for SharedLinks {}

fn links(cx: &mut App) -> Entity<Links> {
    if let Some(shared) = cx.try_global::<SharedLinks>() {
        return shared.0.clone();
    }
    let links = cx.new(|_| Links::default());
    cx.set_global(SharedLinks(links.clone()));
    reload_links(cx);
    links
}

/// Asks the core for the call links again: after one was made or revoked.
fn reload_links(cx: &mut App) {
    send(
        cx,
        |core| async move { core.call_links().await },
        |answer, cx| {
            if let Ok(all) = answer {
                links(cx).update(cx, |links, cx| {
                    links.all = all;
                    cx.notify();
                });
            }
        },
    );
}

/// The name of the chat a call was with.
fn title_of(record: &CallRecord, cx: &mut App) -> String {
    let chat = record.chat;
    center(cx)
        .update(cx, |c, cx| c.name(chat, cx))
        .unwrap_or_else(|| {
            if record.group {
                "Group call"
            } else {
                "Call link"
            }
            .to_owned()
        })
}

/// What kind of call a record was, in a word, with its glyph and whether it is a problem.
/// A call that went on on another of this account's devices names it (D-0319): "Answered on
/// Radu's MacBook" while only that device knows how it went, "Incoming on Radu's MacBook" once
/// the history across the devices says.
fn direction(record: &CallRecord) -> (Icon, String, bool) {
    let device = || match record.elsewhere.as_deref() {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => "another device".to_owned(),
    };
    let (glyph, word, problem) = match record.direction {
        CallDirection::Missed => (Icon::PhoneMissed, "Missed", true),
        CallDirection::Failed => (Icon::PhoneOff, "Couldn't connect", true),
        CallDirection::Incoming if record.elsewhere.is_some() && record.secs == 0 => {
            return (
                Icon::PhoneIncoming,
                format!("Answered on {}", device()),
                false,
            );
        }
        CallDirection::Incoming if record.elsewhere.is_some() => {
            return (
                Icon::PhoneIncoming,
                format!("Incoming on {}", device()),
                false,
            );
        }
        CallDirection::Outgoing if record.elsewhere.is_some() => {
            return (
                Icon::PhoneOutgoing,
                format!("Outgoing on {}", device()),
                false,
            );
        }
        // Never connected: as the phones say it (CL-16).
        CallDirection::Incoming if record.secs == 0 => (Icon::PhoneIncoming, "Declined", false),
        CallDirection::Incoming => (Icon::PhoneIncoming, "Incoming", false),
        CallDirection::Outgoing if record.secs == 0 => (Icon::PhoneOutgoing, "No answer", false),
        CallDirection::Outgoing => (Icon::PhoneOutgoing, "Outgoing", false),
    };
    (glyph, word.to_owned(), problem)
}

/// A row's word for a call that connected on another device: the device alone ("Ana's iPhone",
/// beside the arrow that says which way), so the time and length still fit; the call's page
/// and the spoken label say "Incoming on Ana's iPhone" (D-0319).
fn short_device(record: &CallRecord) -> Option<String> {
    let device = record.elsewhere.as_deref().filter(|d| !d.is_empty())?;
    (record.secs > 0
        && matches!(
            record.direction,
            CallDirection::Incoming | CallDirection::Outgoing
        ))
    .then(|| device.to_owned())
}

fn row_word(short: Option<&String>, word: &str) -> String {
    short.cloned().unwrap_or_else(|| word.to_owned())
}

fn copy_link(url: &str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(url.to_owned()));
    toast::show("Link copied", cx);
}

/// The Calls destination's content.
pub struct List {
    model: Entity<AppModel>,
    nav: Entity<Nav>,
    links: Entity<Links>,
    history: Vec<CallRecord>,
    missed_only: bool,
    _subscriptions: Vec<Subscription>,
}

/// The list, new.
pub fn build(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let (model, nav, links) = (model(cx), nav::state(cx), links(cx));
        let core = crate::core::model::core(cx);
        let history = core.call_history();
        let now = history.get();
        follow(cx, history.changes(), |this: &mut List, v, _| {
            this.history = v
        });
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&nav, |_, _, cx| cx.notify()),
            cx.observe(&links, |_, _, cx| cx.notify()),
            cx.observe(&center(cx), |_, _, cx| cx.notify()),
        ];
        reload_links(cx);
        List {
            model,
            nav,
            links,
            history: now,
            missed_only: false,
            _subscriptions: subscriptions,
        }
    })
    .into()
}

/// Asks, then forgets the whole call history.
fn clear_history(window: &mut Window, cx: &mut App) {
    overlay::confirm(
        "Clear your call history?",
        "Every call is removed from the list on all your devices. This can't be undone.",
        "Clear",
        window,
        cx,
        |_, cx| {
            attempt(cx, "Couldn't clear the call history", |core| async move {
                core.clear_call_history(None).await
            });
        },
    );
}

/// Asks, then revokes a call link.
fn revoke(link: &CallLinkInfo, window: &mut Window, cx: &mut App) {
    let url = link.url.clone();
    overlay::confirm(
        &format!("Revoke “{}”?", link.name),
        "Nobody can join with this link any more, and its call ends for everyone in it.",
        "Revoke",
        window,
        cx,
        move |_, cx| {
            send(
                cx,
                move |core| async move { core.revoke_call_link(url).await },
                |answer, cx| {
                    if let Err(e) = answer {
                        log::warn!("a call link couldn't be revoked: {e}");
                        toast::show("The link couldn't be revoked. Try again.", cx);
                    }
                    reload_links(cx);
                },
            );
        },
    );
}

/// What a row's menu offers (a right click, as the platform has it).
fn record_menu(record: &CallRecord, title: &str) -> Vec<overlay::MenuItem> {
    let (chat, id) = (record.chat, record.id);
    let known = title != "Call link";
    let mut items = Vec::new();
    if known {
        items.push(
            item("Voice call", move |window, cx| {
                super::start(chat, false, window, cx)
            })
            .icon(Icon::Phone),
        );
        items.push(
            item("Video call", move |window, cx| {
                super::start(chat, true, window, cx)
            })
            .icon(Icon::Video),
        );
        items.push(item("Message", move |_, cx| nav::open_chat(chat, cx)).icon(Icon::Chats));
    }
    items.push(
        item("Remove from history", move |_, cx| {
            attempt(cx, "Couldn't remove the call", move |core| async move {
                core.clear_call_history(Some(vec![id])).await
            });
        })
        .icon(Icon::Trash)
        .danger()
        .rule(),
    );
    items
}

/// One call of the history.
fn record_row(
    record: &CallRecord,
    index: usize,
    count: usize,
    open: bool,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let title = title_of(record, cx);
    let (glyph, word, problem) = direction(record);
    let record_word = short_device(record);
    let when = when_label(record.at_ms);
    let mut rest = format!("· {when}");
    if record.secs > 0 {
        rest.push_str(&format!(" · {}", length(record.secs)));
    }
    let media = if record.video { "video" } else { "voice" };
    // "Incoming voice call", or with a device: "Voice call, Incoming on Ana's iPhone" (D-0319).
    let mut spoken = if record.elsewhere.is_some()
        && matches!(
            record.direction,
            CallDirection::Incoming | CallDirection::Outgoing
        ) {
        let media = if record.video { "Video" } else { "Voice" };
        format!("{title}, {media} call, {word}, {when}")
    } else {
        format!("{title}, {word} {media} call, {when}")
    };
    if record.secs > 0 {
        spoken.push_str(&format!(", {}", length(record.secs)));
    }
    if record.group {
        spoken.push_str(", group call");
    }
    let ink = if problem {
        l.p.destructive
    } else {
        l.p.muted_foreground
    };
    let (chat, video, group_call, record) =
        (record.chat, record.video, record.group, record.clone());
    let menu = record_menu(&record, &title);
    let known = title != "Call link";
    let main = div()
        .id(("call-record", index))
        .role(Role::ListBoxOption)
        .aria_label(SharedString::from(spoken))
        .aria_selected(open)
        .aria_position_in_set(index + 1)
        .aria_size_of_set(count)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .flex_1()
        .min_w_0()
        .min_h(px(60.))
        .pl_2()
        .py_2()
        .flex()
        .items_center()
        .gap_3()
        .rounded(px(l.r.control))
        .focus_visible(move |s| s.bg(c(l.p.accent)))
        .on_click(move |_, window, cx| open_info(&record, window, cx))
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
                            text(title.clone(), dt::font::BODY_DESKTOP, 20., l.p.foreground)
                                .font_weight(FontWeight::MEDIUM)
                                .min_w_0()
                                .truncate(),
                        )
                        .children(group_call.then(|| tag("Group", l))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(icon(glyph, 14., ink))
                        .child(
                            text(
                                row_word(record_word.as_ref(), &word),
                                dt::font::BODY_DESKTOP,
                                18.,
                                ink,
                            )
                            .when(problem, |t| t.font_weight(FontWeight::MEDIUM))
                            .whitespace_nowrap(),
                        )
                        .child(
                            text(rest, dt::font::BODY_DESKTOP, 18., l.p.muted_foreground)
                                .min_w_0()
                                .truncate(),
                        ),
                ),
        );
    let name = title.clone();
    div()
        .mx_2()
        .pr_2()
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .rounded(px(l.r.control))
        .when(open, |el| el.bg(c(l.p.sidebar_accent)))
        .hover(move |s| {
            if open {
                s
            } else {
                s.bg(wash(l.p.foreground, 0.04))
            }
        })
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                overlay::menu(event.position, menu.clone(), window, cx);
            },
        )
        .child(main)
        .children(known.then(|| {
            icon_btn(
                ("call-back", index),
                if video { Icon::Video } else { Icon::Phone },
                format!("{} {name}", if video { "Video call" } else { "Voice call" }),
            )
            .on_click(move |_, window, cx| super::start(chat, video, window, cx))
        }))
        .into_any_element()
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let _ = &self.model;
        let open = self.nav.read(cx).top().cloned();
        let shown: Vec<CallRecord> = self
            .history
            .iter()
            .filter(|r| !self.missed_only || r.direction == CallDirection::Missed)
            .cloned()
            .collect();
        let made = self.links.read(cx).all.clone();
        let mut actions = vec![
            icon_btn("new-call", Icon::Plus, "New call")
                .on_click(|_, window, cx| new_call(window, cx))
                .into_any_element(),
        ];
        if !self.history.is_empty() {
            actions.push(
                icon_btn("calls-more", Icon::MoreHorizontal, "More")
                    .on_click(|event, window, cx| {
                        overlay::menu_at_click(
                            event,
                            vec![
                                item("Clear call history", clear_history)
                                    .icon(Icon::Trash)
                                    .danger(),
                            ],
                            window,
                            cx,
                        );
                    })
                    .into_any_element(),
            );
        }
        let this = cx.entity();
        let labels: [SharedString; 2] = ["All".into(), "Missed".into()];
        let filter = segmented(
            "calls-filter",
            "Call history",
            &labels,
            usize::from(self.missed_only),
            l,
            move |i, _, cx| {
                this.update(cx, |this, cx| {
                    this.missed_only = i == 1;
                    cx.notify();
                });
            },
        );
        let create = row("create-call-link", "Create call link")
            .subtitle("Anyone with the link can join")
            .lead(
                div()
                    .size(px(40.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(c(l.p.accent))
                    .child(icon(Icon::Link, 20., l.p.primary)),
            )
            .on_click(|_, window, cx| create_link(window, cx));
        let mut content = div()
            .flex()
            .flex_col()
            .child(div().px_4().pt_3().pb_1().flex().child(filter.flex_1()))
            .child(
                div()
                    .mt_2()
                    .child(group([create.into_any_element()], INSET_AVATAR, l)),
            );
        if !made.is_empty() && !self.missed_only {
            let rows: Vec<AnyElement> = made
                .iter()
                .enumerate()
                .map(|(i, link)| {
                    let (url, copy, gone) = (link.url.clone(), link.url.clone(), link.clone());
                    // The link's row opens it; Copy and Revoke sit beside it, not inside it,
                    // so each is a control of its own to a screen reader.
                    div()
                        .flex()
                        .items_center()
                        .pr_2()
                        .child(
                            div().flex_1().min_w_0().child(
                                row(("call-link", i), link.name.clone())
                                    .subtitle(if link.lobby {
                                        "Admins admit people"
                                    } else {
                                        "Anyone with the link joins"
                                    })
                                    .tile(Icon::Link)
                                    .on_click(move |_, window, cx| {
                                        super::open_link(&url, window, cx)
                                    }),
                            ),
                        )
                        .child(
                            icon_btn(
                                ("copy-link", i),
                                Icon::Copy,
                                format!("Copy link to {}", link.name),
                            )
                            .on_click(move |_, _, cx| copy_link(&copy, cx)),
                        )
                        .child(
                            icon_btn(
                                ("revoke-link", i),
                                Icon::Trash,
                                format!("Revoke {}", link.name),
                            )
                            .on_click(move |_, window, cx| revoke(&gone, window, cx)),
                        )
                        .into_any_element()
                })
                .collect();
            content =
                content
                    .child(section_title("Call links", l))
                    .child(group(rows, INSET_PLAIN, l));
        }
        if shown.is_empty() {
            let (heading, sentence) = if self.missed_only {
                ("No missed calls", "Calls you didn't answer show here.")
            } else {
                (
                    "No calls yet",
                    "Start a call from a chat, or with New call.",
                )
            };
            content = content.child(div().h(px(280.)).child(empty_state(
                Icon::Calls,
                heading,
                sentence,
                None,
                l,
            )));
        } else {
            let count = shown.len();
            let rows: Vec<AnyElement> = shown
                .iter()
                .enumerate()
                .map(|(i, record)| {
                    let key = info_key(record);
                    record_row(record, i, count, open.as_ref() == Some(&key), l, cx)
                })
                .collect();
            let label = if self.missed_only { "Missed" } else { "Recent" };
            content = content.child(section_title(label, l)).child(
                div()
                    .id("call-history")
                    .role(Role::ListBox)
                    .aria_label(label)
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(rows),
            );
        }
        content = content.child(
            footnote(
                "Your call history is end-to-end encrypted and synced across your devices.",
                l,
            )
            .mt_4()
            .mb_4(),
        );
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(list_header("Calls", actions, l))
            .child(
                div()
                    .id("calls-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(content),
            )
    }
}

fn info_key(record: &CallRecord) -> SharedString {
    format!("call-info:{}", nav::hex(&record.id)).into()
}

/// A call's page: who, the ways to reach them, and that day's calls with them.
struct Info {
    id: [u8; 16],
    history: Vec<CallRecord>,
    _subscriptions: Vec<Subscription>,
}

fn open_info(record: &CallRecord, _window: &mut Window, cx: &mut App) {
    let id = record.id;
    let view = cx.new(|cx| {
        let core = crate::core::model::core(cx);
        let history = core.call_history();
        let now = history.get();
        follow(cx, history.changes(), |this: &mut Info, v, _| {
            this.history = v
        });
        let subscriptions = vec![
            cx.observe(&model(cx), |_, _, cx| cx.notify()),
            cx.observe(&center(cx), |_, _, cx| cx.notify()),
        ];
        Info {
            id,
            history: now,
            _subscriptions: subscriptions,
        }
    });
    nav::show(info_key(record), view, cx);
}

impl Render for Info {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let key: SharedString = format!("call-info:{}", nav::hex(&self.id)).into();
        let Some(record) = self.history.iter().find(|r| r.id == self.id).cloned() else {
            return page(
                key,
                "Call info",
                Vec::new(),
                div().h(px(320.)).child(empty_state(
                    Icon::Calls,
                    "Call removed",
                    "This call is no longer in your history.",
                    None,
                    l,
                )),
                window,
                cx,
            );
        };
        let title = title_of(&record, cx);
        let known = title != "Call link";
        let chat = record.chat;
        let day = day_of(record.at_ms);
        let that_day: Vec<CallRecord> = self
            .history
            .iter()
            .filter(|r| r.chat == chat && day_of(r.at_ms) == day)
            .cloned()
            .collect();
        let ids: Vec<[u8; 16]> = that_day.iter().map(|r| r.id).collect();
        let actions = vec![
            icon_btn("call-info-remove", Icon::Trash, "Remove from history")
                .on_click(move |_, _, cx| {
                    let ids = ids.clone();
                    attempt(cx, "Couldn't remove the call", move |core| async move {
                        core.clear_call_history(Some(ids)).await
                    });
                    nav::pop(cx);
                })
                .into_any_element(),
        ];
        let rows: Vec<AnyElement> = that_day
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let (_, word, _) = direction(r);
                let kind = format!(
                    "{} call · {}",
                    if r.video { "Video" } else { "Voice" },
                    clock(r.at_ms)
                );
                let mut line = row(("call-info-row", i), word).subtitle(kind).lead(
                    div().w(px(30.)).flex().justify_center().child(icon(
                        direction(r).0,
                        18.,
                        if direction(r).2 {
                            l.p.destructive
                        } else {
                            l.p.muted_foreground
                        },
                    )),
                );
                if r.secs > 0 {
                    line = line.value(length(r.secs));
                }
                line.into_any_element()
            })
            .collect();
        let note = if record.group {
            "Group calls are end-to-end encrypted. Only the people in the call can hear or see them."
        } else {
            "Calls are end-to-end encrypted. Only you and the people in the call can hear or see them."
        };
        let content = div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .pt_6()
                    .pb_2()
                    .child(avatar(chat, &title, 80., l, cx))
                    .child(
                        div()
                            .id("call-info-name")
                            .role(Role::Heading)
                            .aria_level(2)
                            .aria_label(SharedString::from(title.clone()))
                            .text_size(px(dt::font::HEADING))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(l.p.foreground))
                            .child(title.clone()),
                    )
                    .children(record.group.then(|| tag("Group", l)))
                    .children(known.then(|| {
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_center()
                            .gap_2()
                            .pt_1()
                            .child(
                                button("call-info-voice", "Voice call")
                                    .icon(Icon::Phone)
                                    .on_click(move |_, window, cx| {
                                        super::start(chat, false, window, cx)
                                    }),
                            )
                            .child(
                                button("call-info-video", "Video call")
                                    .icon(Icon::Video)
                                    .on_click(move |_, window, cx| {
                                        super::start(chat, true, window, cx)
                                    }),
                            )
                            .child(
                                button("call-info-message", "Message")
                                    .icon(Icon::Chats)
                                    .on_click(move |_, _, cx| nav::open_chat(chat, cx)),
                            )
                    })),
            )
            .child(section_title(day_label(record.at_ms), l))
            .child(
                group(rows, 58., l)
                    .id("call-info-day")
                    .role(Role::List)
                    .aria_label("That day's calls"),
            )
            .child(footnote(note, l));
        page(key, "Call info", actions, content, window, cx)
    }
}

/// New call: someone to call, a call link to join, or a new link.
struct NewCall {
    model: Entity<AppModel>,
    query: Entity<InputState>,
    /// Someone found by their username, who has no chat here yet.
    found: Option<([u8; 16], String)>,
    searching: bool,
    nobody: bool,
    _subscriptions: Vec<Subscription>,
}

/// Opens New call.
pub fn new_call(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = model(cx);
        let query = cx
            .new(|cx| InputState::new(window, cx).placeholder("Search name or paste a call link"));
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe(&query, |this: &mut NewCall, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.found = None;
                    this.nobody = false;
                    cx.notify();
                }
            }),
        ];
        query.update(cx, |input, cx| input.focus(window, cx));
        NewCall {
            model,
            query,
            found: None,
            searching: false,
            nobody: false,
            _subscriptions: subscriptions,
        }
    });
    nav::set_tab(nav::Tab::Calls, cx);
    nav::show("new-call", view, cx);
}

impl NewCall {
    /// Looks a username up on the server: someone this account has no chat with yet.
    fn find(&mut self, username: String, cx: &mut Context<Self>) {
        if self.searching {
            return;
        }
        self.searching = true;
        cx.notify();
        run(
            cx,
            move |core| async move { core.find(username).await },
            |this, found: Result<Found, CoreError>, cx| {
                this.searching = false;
                match found {
                    Ok(Found::Account { account, username }) => {
                        this.found = Some((account, format!("@{username}")));
                    }
                    _ => this.nobody = true,
                }
                cx.notify();
            },
        );
    }
}

/// Someone to call: their picture and name, and the two ways to call.
fn person_row(id: [u8; 16], name: &str, index: usize, l: Look, cx: &mut App) -> AnyElement {
    row(("new-call-person", index), name.to_owned())
        .lead(avatar(id, name, 40., l, cx))
        .trailing(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    icon_btn(
                        ("new-call-voice", index),
                        Icon::Phone,
                        format!("Voice call {name}"),
                    )
                    .on_click(move |_, window, cx| {
                        // New call has done its work once the call starts.
                        nav::pop(cx);
                        super::start(id, false, window, cx);
                    }),
                )
                .child(
                    icon_btn(
                        ("new-call-video", index),
                        Icon::Video,
                        format!("Video call {name}"),
                    )
                    .on_click(move |_, window, cx| {
                        // New call has done its work once the call starts.
                        nav::pop(cx);
                        super::start(id, true, window, cx);
                    }),
                ),
        )
        .into_any_element()
}

impl Render for NewCall {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let query = self.query.read(cx).value().trim().to_owned();
        let is_link = query.starts_with(CALL_LINK);
        let needle = query.trim_start_matches('@').to_lowercase();
        let people: Vec<([u8; 16], String)> = self
            .model
            .read(cx)
            .chats
            .iter()
            .filter(|chat| chat.kind == ChatKind::Direct && !chat.request && !chat.blocked)
            .filter(|chat| needle.is_empty() || chat.title.to_lowercase().contains(&needle))
            .map(|chat| (chat.id, chat.title.clone()))
            .collect();
        let mut content = div()
            .flex()
            .flex_col()
            .child(div().px_4().pt_2().flex().child(search_field(
                &self.query,
                "Search name or paste a call link",
                l,
            )));
        let mut ways = Vec::new();
        if is_link {
            let url = query.clone();
            ways.push(
                row("join-call-link", "Join this call link")
                    .tile(Icon::Link)
                    .chevron()
                    .on_click(move |_, window, cx| {
                        nav::pop(cx);
                        super::open_link(&url, window, cx);
                    })
                    .into_any_element(),
            );
        }
        ways.push(
            row("new-call-link", "New call link")
                .subtitle("Anyone with the link can join")
                .tile(Icon::Plus)
                .chevron()
                .on_click(|_, window, cx| create_link(window, cx))
                .into_any_element(),
        );
        content = content.child(div().mt_3().child(group(ways, 58., l)));
        if !is_link {
            let mut rows: Vec<AnyElement> = people
                .iter()
                .enumerate()
                .map(|(i, (id, name))| person_row(*id, name, i, l, cx))
                .collect();
            if let Some((id, name)) = &self.found {
                rows.push(person_row(*id, name, rows.len(), l, cx));
            }
            if !rows.is_empty() {
                content = content.child(section_title("People", l)).child(
                    group(rows, INSET_AVATAR, l)
                        .id("new-call-people")
                        .role(Role::List)
                        .aria_label("People"),
                );
            }
            if people.is_empty() && self.found.is_none() && !needle.is_empty() {
                if self.nobody {
                    content = content.child(div().h(px(260.)).child(empty_state(
                        Icon::Search,
                        "No one found",
                        "Check the spelling, or search by username.",
                        None,
                        l,
                    )));
                } else {
                    let this = cx.entity();
                    let username = needle.clone();
                    content = content.child(
                        div()
                            .px_4()
                            .pt_4()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap_2()
                            .child(muted("Nobody you chat with has that name.", l))
                            .child(
                                button("new-call-find", format!("Search for @{needle}"))
                                    .icon(Icon::Search)
                                    .disabled(self.searching)
                                    .on_click(move |_, _, cx| {
                                        let username = username.clone();
                                        this.update(cx, |this, cx| this.find(username, cx));
                                    }),
                            ),
                    );
                }
            }
        }
        page("new-call", "New call", Vec::new(), content, window, cx)
    }
}

/// The sheet that makes a call link: a name and the lobby, then the link to copy or join.
struct LinkSheet {
    name: Entity<InputState>,
    lobby: bool,
    busy: bool,
    problem: Option<SharedString>,
    made: Option<CallLinkInfo>,
    _subscriptions: Vec<Subscription>,
}

/// Opens "Create call link".
pub fn create_link(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Call name"));
        let subscriptions =
            vec![
                cx.subscribe(&name, |this: &mut LinkSheet, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.problem = None;
                        cx.notify();
                    }
                }),
            ];
        LinkSheet {
            name,
            lobby: true,
            busy: false,
            problem: None,
            made: None,
            _subscriptions: subscriptions,
        }
    });
    let name = view.read(cx).name.clone();
    overlay::sheet("Create call link", view.into(), window, cx);
    name.update(cx, |input, cx| input.focus(window, cx));
}

impl LinkSheet {
    fn create(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let typed = self.name.read(cx).value().trim().to_owned();
        let name = if typed.is_empty() {
            "Songbird call".to_owned()
        } else {
            typed
        };
        if name.len() > MAX_LINK_NAME {
            self.problem = Some("That name is too long.".into());
            cx.notify();
            return;
        }
        let lobby = self.lobby;
        self.busy = true;
        cx.notify();
        run(
            cx,
            move |core| async move { core.create_call_link(name, true, lobby).await },
            |this, made: Result<CallLinkInfo, CoreError>, cx| {
                this.busy = false;
                match made {
                    Ok(link) => {
                        this.made = Some(link);
                        reload_links(cx);
                    }
                    Err(e) => {
                        log::warn!("a call link couldn't be made: {e}");
                        this.problem = Some("The link couldn't be made. Try again.".into());
                    }
                }
                cx.notify();
            },
        );
    }
}

impl Render for LinkSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let this = cx.entity();
        let frame = div().px_4().flex().flex_col().gap_4();
        if let Some(link) = &self.made {
            let (copy, join) = (link.url.clone(), link.url.clone());
            return frame
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(body(link.name.clone(), l).font_weight(FontWeight::SEMIBOLD))
                        .child(small(link.url.clone(), l)),
                )
                .child(banner(
                    Tone::Secure,
                    Icon::Lock,
                    "Anyone with this link can ask to join. Calls are end-to-end encrypted.",
                    l,
                ))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            button("link-copy", "Copy link")
                                .icon(Icon::Copy)
                                .on_click(move |_, _, cx| copy_link(&copy, cx)),
                        )
                        .child(button("link-join", "Join call").primary().on_click(
                            move |_, window, cx| {
                                overlay::close_sheet(window, cx);
                                state::join(join.clone(), cx);
                            },
                        )),
                );
        }
        let lobby = self.lobby;
        let toggle = this.clone();
        frame
            .child(labelled_field(
                &self.name,
                "Name",
                Some("People see this name when they join.".into()),
                self.problem.clone(),
                l,
            ))
            .child(
                div().mx(px(-16.)).child(group(
                    [row("link-lobby", "Admins admit people")
                        .subtitle("New people wait in a lobby until an admin lets them in.")
                        .switch(lobby)
                        .on_click(move |_, _, cx| {
                            toggle.update(cx, |this, cx| {
                                this.lobby = !this.lobby;
                                cx.notify();
                            });
                        })
                        .into_any_element()],
                    INSET_PLAIN,
                    l,
                )),
            )
            .child(
                div().flex().justify_end().child(
                    button("link-create", "Create link")
                        .primary()
                        .disabled(self.busy)
                        .on_click(move |_, _, cx| this.update(cx, |this, cx| this.create(cx))),
                ),
            )
    }
}

/// The sheet a call link opens with: what the link is, and Join call.
struct JoinSheet {
    url: String,
    /// The link as the core reads it; `Some(None)` when it isn't a call link.
    link: Option<Option<CallLinkInfo>>,
}

/// Opens a call link: shows what it is, and joins its call when the person says so.
pub fn open_link(url: &str, window: &mut Window, cx: &mut App) {
    let url = url.trim().to_owned();
    let view = cx.new(|cx| {
        let asked = url.clone();
        run(
            cx,
            move |core| async move { core.describe_call_link(asked).await },
            |this: &mut JoinSheet, link: Result<Option<CallLinkInfo>, CoreError>, cx| {
                this.link = Some(link.ok().flatten());
                cx.notify();
            },
        );
        JoinSheet { url, link: None }
    });
    overlay::sheet("Call link", view.into(), window, cx);
}

impl Render for JoinSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let still = !model(cx).read(cx).settings.animations;
        let frame = div().px_4().flex().flex_col().gap_4();
        match &self.link {
            None => frame
                .items_center()
                .py_6()
                .child(crate::design::spinner(24., l, still)),
            Some(None) => frame.child(banner(
                Tone::Warning,
                Icon::Alert,
                "This isn't a call link, or it doesn't work any more.",
                l,
            )),
            Some(Some(link)) => {
                let url = self.url.clone();
                let name = if link.name.is_empty() {
                    "Songbird call".to_owned()
                } else {
                    link.name.clone()
                };
                frame
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(40.))
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .bg(c(l.p.accent))
                                    .child(icon(Icon::Link, 20., l.p.primary)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(body(name, l).font_weight(FontWeight::SEMIBOLD))
                                    .child(small("You'll join with your microphone on.", l)),
                            ),
                    )
                    .child(banner(
                        Tone::Secure,
                        Icon::Lock,
                        "Anyone with this link can ask to join. Calls are end-to-end encrypted.",
                        l,
                    ))
                    .child(div().flex().justify_end().child(
                        button("join-call", "Join call").primary().on_click(
                            move |_, window, cx| {
                                overlay::close_sheet(window, cx);
                                state::join(url.clone(), cx);
                            },
                        ),
                    ))
            }
        }
    }
}
