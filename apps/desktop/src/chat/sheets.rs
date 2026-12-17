//! The conversation's sheets: Forward to… (up to five chats), Message info (who it reached,
//! read or played, and when) and the chat's pinned messages.

use crate::design::parts::Spoken as _;
use std::collections::HashMap;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Div, Entity, FontWeight, Role,
    SharedString, Subscription, WeakEntity, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{
    ChatKind, CoreError, Member, MessageBody, MessageItem, ReceiptTimes, SentAs, Status, preview,
};

use super::rows::name;
use super::view::Conversation;
use crate::core::model::{model, run, send};
use crate::design::time::{clock, day_label, full};
use crate::design::{
    Icon, avatar, button, c, footnote, group, icon, look, muted, overlay, ring, row, search_field,
    section_title, text, toast,
};
use crate::shell::nav;

/// The most chats one forward reaches.
const FORWARD_LIMIT: usize = 5;

/// The words that stand for a message in a list.
fn words_of(m: &MessageItem) -> String {
    match &m.body {
        MessageBody::Text { text, .. } => super::words::plain(text),
        other => preview(other),
    }
}

/// "Today, 09:24".
fn sent_at(ms: u64) -> String {
    format!("{}, {}", day_label(ms), clock(ms))
}

/// A line of facts in a group: a title and its value, read as one.
fn fact(id: &'static str, title: &str, value: String, l: crate::design::Look) -> AnyElement {
    div()
        .id(id)
        .spoken(SharedString::from(format!("{title}, {value}")))
        .min_h(px(l.m.row_h))
        .px_4()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(text(
            title.to_owned(),
            dt::font::BODY_DESKTOP,
            20.,
            l.p.foreground,
        ))
        .child(text(value, dt::font::BODY_DESKTOP, 20., l.p.muted_foreground).whitespace_nowrap())
        .into_any_element()
}

// ---------------------------------------------------------------- forward

/// Forward to…: the chats this account can write in, up to five chosen.
struct Forward {
    messages: Vec<MessageItem>,
    chosen: Vec<[u8; 16]>,
    query: Entity<InputState>,
    conversation: WeakEntity<Conversation>,
    _subscription: Subscription,
}

/// Opens Forward to… for `messages`.
pub(super) fn forward(
    messages: Vec<MessageItem>,
    conversation: WeakEntity<Conversation>,
    window: &mut Window,
    cx: &mut App,
) {
    let view: AnyView = cx
        .new(|cx| {
            let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search chats"));
            let subscription = cx.subscribe(&query, |_, _, _: &InputEvent, cx| cx.notify());
            Forward {
                messages,
                chosen: Vec::new(),
                query,
                conversation,
                _subscription: subscription,
            }
        })
        .into();
    overlay::sheet("Forward to…", view, window, cx);
}

impl Forward {
    fn toggle(&mut self, chat: [u8; 16], cx: &mut Context<Self>) {
        if let Some(at) = self.chosen.iter().position(|c| *c == chat) {
            self.chosen.remove(at);
        } else if self.chosen.len() < FORWARD_LIMIT {
            self.chosen.push(chat);
        } else {
            toast::show("You can forward to up to 5 chats at a time.", cx);
        }
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.chosen.is_empty() {
            return;
        }
        let to = self.chosen.clone();
        let messages: Vec<([u8; 16], [u8; 16])> = self.messages.iter().map(name).collect();
        let count = to.len();
        overlay::close_sheet(window, cx);
        let _gone = self
            .conversation
            .update(cx, |this, cx| this.stop_selecting(cx));
        send(
            cx,
            move |core| async move {
                for (author, id) in messages {
                    core.forward(author, id, to.clone()).await?;
                }
                Ok::<(), CoreError>(())
            },
            move |sent, cx| match sent {
                Ok(()) => toast::show(
                    if count == 1 {
                        "Forwarded".to_owned()
                    } else {
                        format!("Forwarded to {count} chats")
                    },
                    cx,
                ),
                Err(CoreError::Refused(why)) => toast::show(why, cx),
                Err(e) => {
                    log::warn!("forwarding failed: {e}");
                    toast::show("Couldn't forward the message", cx);
                }
            },
        );
    }
}

impl Render for Forward {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let query = self.query.read(cx).value().trim().to_lowercase();
        let chats: Vec<([u8; 16], String)> = model(cx)
            .read(cx)
            .chats
            .iter()
            .filter(|c| !c.blocked && !c.request && c.kind != ChatKind::Channel)
            .filter(|c| query.is_empty() || c.title.to_lowercase().contains(&query))
            .map(|c| (c.id, c.title.clone()))
            .collect();
        let count = chats.len();
        let full = self.chosen.len() >= FORWARD_LIMIT;
        let rows: Vec<AnyElement> = chats
            .into_iter()
            .enumerate()
            .map(|(i, (id, title))| {
                let on = self.chosen.contains(&id);
                let off = full && !on;
                let mark = div()
                    .size(px(22.))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_2()
                    .border_color(c(if on {
                        l.p.primary
                    } else {
                        l.p.muted_foreground
                    }))
                    .when(on, |el| {
                        el.bg(c(l.p.primary))
                            .child(icon(Icon::Check, 14., l.p.primary_foreground))
                    });
                div()
                    .id(SharedString::from(format!("forward-{}", nav::hex(&id))))
                    .role(Role::ListBoxOption)
                    .aria_label(SharedString::from(title.clone()))
                    .aria_selected(on)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .when(!off, |el| {
                        el.cursor_pointer().hover(move |s| s.bg(c(l.p.accent)))
                    })
                    .when(off, |el| el.opacity(0.45))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(id, cx)))
                    .min_h(px(48.))
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(avatar(id, &title, 36., l, cx))
                    .child(
                        text(title, dt::font::BODY_DESKTOP, 20., l.p.foreground)
                            .flex_1()
                            .truncate(),
                    )
                    .child(mark)
                    .into_any_element()
            })
            .collect();
        let chosen = self.chosen.len();
        let label = if chosen == 0 {
            "Forward".to_owned()
        } else {
            format!("Forward to {chosen}")
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pb_2()
            .child(footnote("You can forward to up to 5 chats at a time.", l).mt_0())
            .child(
                div()
                    .px_4()
                    .flex()
                    .child(search_field(&self.query, "Search chats", l)),
            )
            .child(
                div()
                    .id("forward-chats")
                    .role(Role::ListBox)
                    .aria_label("Chats")
                    .max_h(px(380.))
                    .overflow_y_scroll()
                    .children(rows)
                    .when(count == 0, |el| {
                        el.child(div().px_4().py_3().child(muted("No chats found.", l)))
                    }),
            )
            .child(
                div().px_4().pt_1().child(
                    button("forward-send", label)
                        .primary()
                        .large()
                        .full()
                        .disabled(chosen == 0)
                        .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                ),
            )
    }
}

// ---------------------------------------------------------------- message info

/// Message info: when this account's message was sent, who it reached, read or played, and
/// whether the server was told who sent it (D-0332). A group too large for receipts says so
/// (D-0341).
struct Info {
    message: MessageItem,
    group: bool,
    /// The group's members send each other receipts.
    group_receipts: bool,
    members: Vec<Member>,
    names: HashMap<[u8; 16], String>,
    receipts: Option<Vec<ReceiptTimes>>,
    sent_as: SentAs,
}

/// Why a large group's or a channel's Message info lists nobody.
const NO_GROUP_RECEIPTS: &str = "Groups of more than 32 people and channels don't send receipts.";

/// Why a sent message went as it did, in words; `None` when there's nothing to say.
fn sent_as_words(how: SentAs) -> Option<&'static str> {
    Some(match how {
        SentAs::Sealed => "Songbird's servers weren't told it came from you.",
        SentAs::Request => {
            "Message requests show the server who sent them, so they can be blocked and reported."
        }
        SentAs::Channel => "Channel posts show the server who posts them.",
        SentAs::ServerOff => "This server doesn't take sealed messages.",
        SentAs::Refused => "The server refused to take it sealed, so it went with your name.",
        SentAs::GroupChanging => "It went while the group was changing.",
        SentAs::Unknown | SentAs::Own | SentAs::Nudge => return None,
    })
}

/// Why "Only send sealed" kept it from going; `None` when that isn't why.
fn not_sealed_words(how: SentAs) -> Option<&'static str> {
    Some(match how {
        SentAs::Request => "Only send sealed is on, and message requests can't be sealed.",
        SentAs::Channel => "Only send sealed is on, and channel posts can't be sealed.",
        SentAs::ServerOff => {
            "Only send sealed is on, and this server doesn't take sealed messages."
        }
        SentAs::Refused => "Only send sealed is on, and the server refused to take it sealed.",
        SentAs::GroupChanging => "Only send sealed is on, and the group was changing.",
        SentAs::Unknown | SentAs::Sealed | SentAs::Own | SentAs::Nudge => return None,
    })
}

/// Opens Message info for `message`.
pub(super) fn info(
    message: MessageItem,
    group: bool,
    members: Vec<Member>,
    names: HashMap<[u8; 16], String>,
    window: &mut Window,
    cx: &mut App,
) {
    let (author, id) = name(&message);
    let view = cx.new(|cx| {
        run(
            cx,
            move |core| async move { core.receipts(author, id).await },
            |this: &mut Info, read: Result<Vec<ReceiptTimes>, CoreError>, cx| {
                this.receipts = Some(read.unwrap_or_else(|e| {
                    log::warn!("reading the receipts failed: {e}");
                    Vec::new()
                }));
                cx.notify();
            },
        );
        run(
            cx,
            move |core| async move { core.sent_as(author, id).await },
            |this: &mut Info, read: Result<SentAs, CoreError>, cx| {
                this.sent_as = read.unwrap_or(SentAs::Unknown);
                cx.notify();
            },
        );
        if group {
            let gid = message.chat;
            run(
                cx,
                move |core| async move { core.group_info(gid).await },
                |this: &mut Info, read: Result<songbird_session::GroupInfo, CoreError>, cx| {
                    if let Ok(info) = read {
                        this.group_receipts = info.receipts;
                        cx.notify();
                    }
                },
            );
        }
        Info {
            message,
            group,
            group_receipts: true,
            members,
            names,
            receipts: None,
            sent_as: SentAs::Unknown,
        }
    });
    overlay::sheet("Message info", view.into(), window, cx);
}

impl Info {
    fn who(&self, account: [u8; 16]) -> String {
        self.members
            .iter()
            .find(|m| m.account == account && !m.name.is_empty())
            .map(|m| m.name.clone())
            .or_else(|| self.names.get(&account).filter(|n| !n.is_empty()).cloned())
            .unwrap_or_else(|| "Someone".to_owned())
    }
}

impl Render for Info {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let m = &self.message;
        let quote = div()
            .mx_4()
            .p_3()
            .rounded(px(l.r.card))
            .bg(c(l.p.secondary))
            .child(
                div()
                    .id("info-message")
                    .spoken(SharedString::from(format!("Your message: {}", words_of(m))))
                    .text_size(px(dt::font::BODY_DESKTOP))
                    .line_height(px(20.))
                    .text_color(c(l.p.foreground))
                    .line_clamp(4)
                    .child(SharedString::from(words_of(m))),
            );
        let sent = if m.status == Status::Sending {
            "Not yet".to_owned()
        } else {
            sent_at(m.sent_ms)
        };
        let mut body = div().flex().flex_col().pb_2().child(quote);
        let Some(receipts) = &self.receipts else {
            return body.child(div().px_4().pt_4().child(muted("Loading…", l)));
        };
        if m.status == Status::Failed {
            let why = not_sealed_words(self.sent_as).map_or_else(
                || "Press Retry under the message to try again".to_owned(),
                |w| format!("{w} Press Retry under the message to try again."),
            );
            return body.child(
                div().pt_4().child(group(
                    [row("info-failed", "Not sent")
                        .subtitle(why)
                        .into_any_element()],
                    16.,
                    l,
                )),
            );
        }
        if !self.group {
            let r = receipts.first();
            let at = |ms: Option<u64>, reached: bool| match ms {
                Some(ms) => sent_at(ms),
                None if reached => "Earlier".to_owned(),
                None => "Not yet".to_owned(),
            };
            let level = m.status;
            let reached = |s: Status| level as u8 >= s as u8;
            let mut rows = Vec::new();
            if r.and_then(|r| r.played_ms).is_some() || level == Status::Played {
                rows.push(fact(
                    "info-played",
                    "Played",
                    at(r.and_then(|r| r.played_ms), true),
                    l,
                ));
            }
            rows.push(fact(
                "info-read",
                "Read",
                at(r.and_then(|r| r.read_ms), reached(Status::Read)),
                l,
            ));
            rows.push(fact(
                "info-delivered",
                "Delivered",
                at(r.and_then(|r| r.delivered_ms), reached(Status::Delivered)),
                l,
            ));
            rows.push(fact("info-sent", "Sent", sent, l));
            return self.sender(body.child(div().pt_4().child(group(rows, 16., l))), l);
        }
        body = body.child(div().pt_4().child(group(
            [fact("info-sent", "Sent", sent.clone(), l)],
            16.,
            l,
        )));
        // Large groups and channels send none: each would reach every member's devices (D-0341).
        if !self.group_receipts {
            return self.sender(body.child(footnote(NO_GROUP_RECEIPTS, l)), l);
        }
        let person = |id: &str,
                      account: [u8; 16],
                      name: String,
                      at: Option<String>,
                      cx: &mut Context<Self>| {
            let said = match &at {
                Some(at) => format!("{name}, {at}"),
                None => format!("{name}, their devices may be off"),
            };
            div()
                .id(SharedString::from(format!("{id}-{}", nav::hex(&account))))
                .spoken(SharedString::from(said))
                .min_h(px(l.m.row_h))
                .px_4()
                .py_1()
                .flex()
                .items_center()
                .gap_3()
                .child(avatar(account, &name, 32., l, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(text(name, dt::font::BODY_DESKTOP, 20., l.p.foreground).truncate())
                        .when(at.is_none(), |el| {
                            el.child(text(
                                "Their devices may be off",
                                dt::font::SMALL,
                                18.,
                                l.p.muted_foreground,
                            ))
                        }),
                )
                .children(at.map(|at| {
                    text(at, dt::font::BODY_DESKTOP, 20., l.p.muted_foreground).whitespace_nowrap()
                }))
                .into_any_element()
        };
        let when = |ms: Option<u64>| Some(ms.map_or_else(|| "Earlier".to_owned(), sent_at));
        let played: Vec<&ReceiptTimes> = receipts
            .iter()
            .filter(|r| r.level == Status::Played)
            .collect();
        let read: Vec<&ReceiptTimes> = receipts
            .iter()
            .filter(|r| r.level == Status::Read)
            .collect();
        let delivered: Vec<&ReceiptTimes> = receipts
            .iter()
            .filter(|r| r.level == Status::Delivered)
            .collect();
        let reached: Vec<[u8; 16]> = receipts.iter().map(|r| r.account).collect();
        let waiting: Vec<[u8; 16]> = self
            .members
            .iter()
            .filter(|p| !p.me && !reached.contains(&p.account))
            .map(|p| p.account)
            .collect();
        if !played.is_empty() {
            let rows: Vec<AnyElement> = played
                .iter()
                .map(|r| {
                    person(
                        "info-played",
                        r.account,
                        self.who(r.account),
                        when(r.played_ms),
                        cx,
                    )
                })
                .collect();
            body = body
                .child(section_title("Played by", l))
                .child(group(rows, 60., l));
        }
        body = body.child(section_title("Read by", l));
        if read.is_empty() {
            body = body.child(footnote("Nobody has read it yet.", l).mt_0());
        } else {
            let rows: Vec<AnyElement> = read
                .iter()
                .map(|r| {
                    person(
                        "info-read",
                        r.account,
                        self.who(r.account),
                        when(r.read_ms),
                        cx,
                    )
                })
                .collect();
            body = body.child(group(rows, 60., l));
        }
        body = body.child(section_title("Delivered to", l));
        if delivered.is_empty() {
            let note = if read.is_empty() && played.is_empty() {
                "It hasn't reached anyone yet."
            } else {
                "Everyone who received it has read it."
            };
            body = body.child(footnote(note, l).mt_0());
        } else {
            let rows: Vec<AnyElement> = delivered
                .iter()
                .map(|r| {
                    person(
                        "info-delivered",
                        r.account,
                        self.who(r.account),
                        when(r.delivered_ms),
                        cx,
                    )
                })
                .collect();
            body = body.child(group(rows, 60., l));
        }
        if !waiting.is_empty() {
            let rows: Vec<AnyElement> = waiting
                .iter()
                .map(|a| person("info-waiting", *a, self.who(*a), None, cx))
                .collect();
            body = body
                .child(section_title("Not delivered yet", l))
                .child(group(rows, 60., l));
        }
        self.sender(body, l)
    }
}

impl Info {
    /// `body` and, when there's something to say, whether the server was told who sent it.
    fn sender(&self, body: Div, l: crate::design::Look) -> Div {
        let Some(why) = sent_as_words(self.sent_as) else {
            return body;
        };
        let sealed = self.sent_as == SentAs::Sealed;
        body.child(section_title("Privacy", l)).child(group(
            [row(
                "info-sender",
                if sealed {
                    "Sender hidden"
                } else {
                    "Sender shown to the server"
                },
            )
            .tile(if sealed { Icon::Shield } else { Icon::Eye })
            .subtitle(why)
            .into_any_element()],
            crate::design::rows::INSET_TILE,
            l,
        ))
    }
}

// ---------------------------------------------------------------- pinned

/// The chat's pinned messages: pressing one shows it in the chat.
struct Pinned {
    conversation: WeakEntity<Conversation>,
    items: Vec<(MessageItem, String)>,
}

impl Conversation {
    /// Opens the list of this chat's pinned messages (GAP-18).
    pub(super) fn open_pinned(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items: Vec<(MessageItem, String)> = self
            .pinned
            .iter()
            .rev()
            .map(|m| (m.clone(), self.author_name(m.author, cx)))
            .collect();
        let conversation = cx.entity().downgrade();
        let view: AnyView = cx
            .new(|_| Pinned {
                conversation,
                items,
            })
            .into();
        let count = self.pinned.len();
        let title = if count == 1 {
            "1 pinned message".to_owned()
        } else {
            format!("{count} pinned messages")
        };
        overlay::sheet(title, view, window, cx);
    }
}

impl Render for Pinned {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let count = self.items.len();
        let rows: Vec<AnyElement> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, (m, author))| {
                let target = name(m);
                let words = words_of(m);
                let said = SharedString::from(format!("{author}, {}: {words}", sent_at(m.sent_ms)));
                let conversation = self.conversation.clone();
                div()
                    .id(SharedString::from(format!("pinned-{}", nav::hex(&m.id))))
                    .role(Role::ListBoxOption)
                    .aria_label(said)
                    .aria_selected(false)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .cursor_pointer()
                    .hover(move |s| s.bg(c(l.p.accent)))
                    .on_click(move |_, window, cx| {
                        overlay::close_sheet(window, cx);
                        let _gone =
                            conversation.update(cx, |this, cx| this.reveal_message(target, cx));
                    })
                    .px_4()
                    .py_2()
                    .flex()
                    .items_start()
                    .gap_3()
                    .child(div().pt(px(2.)).child(icon(Icon::Pin, 16., l.p.primary)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                text(
                                    format!("{author} · {}", full(m.sent_ms)),
                                    dt::font::CAPTION,
                                    16.,
                                    l.p.muted_foreground,
                                )
                                .font_weight(FontWeight::MEDIUM)
                                .truncate(),
                            )
                            .child(
                                text(words, dt::font::BODY_DESKTOP, 20., l.p.foreground)
                                    .line_clamp(2),
                            ),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .id("pinned-list")
            .role(Role::ListBox)
            .aria_label("Pinned messages")
            .pb_2()
            .flex()
            .flex_col()
            .children(rows)
    }
}
