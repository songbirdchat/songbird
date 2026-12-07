//! Broadcast lists (SET-18, MSG-81): one message sent to each person on a list, separately, as
//! if written to them alone. The lists are a synced setting (members kept by the account id
//! NSH named chats by); sending is the core's (`send_broadcast`), which reaches only the
//! people who saved this account as a contact and says how many it skipped.

use std::collections::HashSet;

use gpui_kit::component::input::{InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, SharedString, Subscription, Window, div, prelude::*,
    px,
};
use songbird_design_tokens as dt;
use songbird_session::{Broadcast, ChatKind, CoreError};

use super::parts::{account_id, change, column, matches, settings};
use crate::core::model::{model, run};
use crate::design::{
    INSET_AVATAR, INSET_TILE, Icon, Look, Tone, avatar, banner, button, c, empty_state, field,
    footnote, group, icon_btn, look, overlay, row, search_field, section_title, toast,
};
use crate::shell::nav;
use crate::shell::page::page as frame;

/// The longest list name.
const MAX_NAME_CHARS: usize = 30;

/// The id NSH named a chat by (`ui_id`), which broadcast lists keep: the account's first
/// eight bytes, big-endian, with the top bit set.
fn ui_id(account: &[u8; 16]) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&account[..8]);
    u64::from_be_bytes(b) | (1 << 63)
}

/// The direct chats a list's members are, in the list's order.
fn members(list: &Broadcast, cx: &App) -> Vec<([u8; 16], String)> {
    let model = model(cx);
    let chats = &model.read(cx).chats;
    list.members
        .iter()
        .filter_map(|m| {
            chats
                .iter()
                .find(|c| c.kind == ChatKind::Direct && ui_id(&c.id) == *m)
                .map(|c| (c.id, c.title.clone()))
        })
        .collect()
}

/// The members' names, as a row's subtitle.
fn names(list: &Broadcast, cx: &App) -> String {
    let mut parts: Vec<String> = members(list, cx)
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    let missing = list.members.len().saturating_sub(parts.len());
    if missing > 0 {
        parts.push(if missing == 1 {
            "1 other".to_owned()
        } else {
            format!("{missing} others")
        });
    }
    parts.join(", ")
}

pub(super) fn page(cx: &mut App) -> AnyView {
    cx.new(|cx| BroadcastLists {
        _model: cx.observe(&model(cx), |_, _, cx| cx.notify()),
    })
    .into()
}

struct BroadcastLists {
    _model: Subscription,
}

fn delete(list: Broadcast, window: &mut Window, cx: &mut App) {
    overlay::confirm(
        &format!("Delete the broadcast list \u{201C}{}\u{201D}?", list.name),
        "Your chats with the people on it stay.",
        "Delete list",
        window,
        cx,
        move |_, cx| {
            let id = list.id;
            change(cx, move |s| s.broadcasts.retain(|b| b.id != id));
            toast::show("Broadcast list deleted", cx);
        },
    );
}

impl Render for BroadcastLists {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let lists = settings(cx).broadcasts;
        let mut body = column().child(div().px_4().pt_3().child(banner(
            Tone::Info,
            Icon::Megaphone,
            "One message, sent to each person separately, as if you wrote to them. Replies come to your chat with them. Only people who saved you as a contact get it.",
            l,
        )));
        if lists.is_empty() {
            body = body.child(empty_state(
                Icon::Megaphone,
                "No broadcast lists yet",
                "Make one with two or more people to send them the same message.",
                Some(
                    button("new-broadcast-first", "New broadcast list")
                        .primary()
                        .on_click(|_, window, cx| open_new(window, cx))
                        .into_any_element(),
                ),
                l,
            ));
        } else {
            let rows: Vec<AnyElement> = lists
                .into_iter()
                .map(|list| {
                    let id = SharedString::from(format!("broadcast-{}", list.id));
                    let sub = names(&list, cx);
                    let (send, gone) = (list.clone(), list.clone());
                    row(id.clone(), list.name.clone())
                        .subtitle(sub)
                        .tile(Icon::Megaphone)
                        .trailing(
                            icon_btn(
                                SharedString::from(format!("{id}-delete")),
                                Icon::Trash,
                                format!("Delete {}", list.name),
                            )
                            .ink(l.p.destructive)
                            .on_click(move |_, window, cx| delete(gone.clone(), window, cx)),
                        )
                        .on_click(move |_, window, cx| send_sheet(send.clone(), window, cx))
                        .into_any_element()
                })
                .collect();
            body = body
                .child(section_title("Your broadcast lists", l))
                .child(group(rows, INSET_TILE, l))
                .child(
                    div().px_4().pt_4().flex().child(
                        button("new-broadcast", "New broadcast list")
                            .outline()
                            .icon(Icon::Plus)
                            .on_click(|_, window, cx| open_new(window, cx)),
                    ),
                )
                .child(footnote(
                    "Choose a list to send to it. Only you see your lists; the people on them don't see who else got your message.",
                    l,
                ));
        }
        frame(
            "broadcasts",
            "Broadcast lists",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

// ---------------------------------------------------------------------------------------
// Sending

/// Writes one message and sends it to each person on a list.
struct Send {
    list: Broadcast,
    draft: Entity<TextareaState>,
    busy: bool,
    _subscriptions: Vec<Subscription>,
}

fn send_sheet(list: Broadcast, window: &mut Window, cx: &mut App) {
    let title = list.name.clone();
    let view = cx.new(|cx| {
        let draft = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Message")
                .auto_grow(3, 10)
        });
        let subscriptions =
            vec![
                cx.subscribe(&draft, |_: &mut Send, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                }),
            ];
        Send {
            list,
            draft,
            busy: false,
            _subscriptions: subscriptions,
        }
    });
    overlay::sheet(title, view.clone().into(), window, cx);
    // The sheet takes the keyboard as it opens; the message field takes it from there.
    let draft = view.read(cx).draft.clone();
    draft.update(cx, |input, cx| input.focus(window, cx));
}

impl Send {
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.draft.read(cx).value().trim().to_owned();
        if words.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let list = self.list.id;
        let handle = window.window_handle();
        run(
            cx,
            move |core| async move { core.send_broadcast(list, words).await },
            move |this, answer: Result<(u32, u32), CoreError>, cx| {
                this.busy = false;
                match answer {
                    Ok((sent, skipped)) => {
                        let said = match (sent, skipped) {
                            (0, _) => {
                                "No one got it: no one on the list has saved you as a contact yet"
                                    .to_owned()
                            }
                            (1, 0) => "Sent to 1 person".to_owned(),
                            (n, 0) => format!("Sent to {n} people"),
                            (n, k) => format!("Sent to {n}; {k} haven't saved you as a contact"),
                        };
                        toast::show(said, cx);
                        let _closed =
                            handle.update(cx, |_, window, cx| overlay::close_sheet(window, cx));
                    }
                    Err(e) => toast::show(e.to_string(), cx),
                }
                cx.notify();
            },
        );
    }
}

impl Render for Send {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let empty = self.draft.read(cx).value().trim().is_empty();
        let n = self.list.members.len();
        div()
            .pb_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(format!("To {n} people"), l))
            .child(footnote(names(&self.list, cx), l))
            .child(
                div()
                    .mx_4()
                    .py_1()
                    .rounded(px(l.r.control))
                    .bg(c(l.p.card))
                    .border_1()
                    .border_color(c(l.p.input))
                    .text_size(px(dt::font::BODY_DESKTOP))
                    .child(
                        Textarea::new(&self.draft)
                            .appearance(false)
                            .aria_label("Message"),
                    ),
            )
            .child(
                div().px_4().flex().child(
                    button(
                        "send-broadcast",
                        if self.busy {
                            "Sending…"
                        } else {
                            "Send to each person"
                        },
                    )
                    .primary()
                    .full()
                    .disabled(empty || self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                ),
            )
            .child(footnote(
                "Each person gets it in your chat with them, as if you wrote to them alone.",
                l,
            ))
    }
}

// ---------------------------------------------------------------------------------------
// A new list

/// Opens the page that makes a broadcast list.
pub(super) fn open_new(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| NewList::new(window, cx));
    nav::push("new-broadcast", view, cx);
}

/// Names a list and chooses at least two people for it.
struct NewList {
    name: Entity<InputState>,
    query: Entity<InputState>,
    picked: Vec<[u8; 16]>,
    _subscriptions: Vec<Subscription>,
}

impl NewList {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("List name")
                .validate(|s, _| s.chars().count() <= MAX_NAME_CHARS)
        });
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let changed = |_: &mut NewList, _, event: &InputEvent, cx: &mut Context<NewList>| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        };
        let subscriptions = vec![
            cx.subscribe(&name, changed),
            cx.subscribe(&query, changed),
            cx.observe(&model(cx), |_, _, cx| cx.notify()),
        ];
        name.update(cx, |input, cx| input.focus(window, cx));
        Self {
            name,
            query,
            picked: Vec::new(),
            _subscriptions: subscriptions,
        }
    }

    fn ready(&self, cx: &App) -> bool {
        self.picked.len() >= 2 && !self.name.read(cx).value().trim().is_empty()
    }

    fn flip(&mut self, account: [u8; 16], cx: &mut Context<Self>) {
        if let Some(i) = self.picked.iter().position(|a| *a == account) {
            self.picked.remove(i);
        } else {
            self.picked.push(account);
        }
        cx.notify();
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let mut id = [0u8; 8];
        if aws_lc_rs::rand::SecureRandom::fill(&aws_lc_rs::rand::SystemRandom::new(), &mut id)
            .is_err()
        {
            toast::show("Couldn't make the list. Try again.", cx);
            return;
        }
        let list = Broadcast {
            id: u64::from_be_bytes(id).max(1),
            name: self.name.read(cx).value().trim().to_owned(),
            members: self.picked.iter().map(ui_id).collect(),
        };
        let n = self.picked.len();
        change(cx, move |s| s.broadcasts.push(list));
        nav::pop(cx);
        toast::show(format!("Broadcast list created with {n} people"), cx);
    }
}

impl Render for NewList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l: Look = look(window, cx);
        let me = model(cx).read(cx).me();
        let people: Vec<([u8; 16], String)> = model(cx)
            .read(cx)
            .chats
            .iter()
            .filter(|c| c.kind == ChatKind::Direct && !c.blocked && !c.request && Some(c.id) != me)
            .map(|c| (c.id, c.title.clone()))
            .collect();
        let query = self.query.read(cx).value().trim().to_owned();
        let picked: HashSet<[u8; 16]> = self.picked.iter().copied().collect();
        let n = self.picked.len();
        let mut body = column()
            .child(section_title("Name", l))
            .child(div().px_4().child(field(&self.name, "List name", l)))
            .child(footnote(
                "Only you see the name. Your message goes to each person as a separate chat; they don't see who else got it.",
                l,
            ))
            .child(section_title(if n == 0 { "People".to_owned() } else { format!("People · {n} chosen") }, l));
        if people.is_empty() {
            body = body.child(empty_state(
                Icon::Users,
                "No one to add yet",
                "Start a chat with someone first; then you can add them to a broadcast list.",
                None,
                l,
            ));
        } else {
            let rows: Vec<AnyElement> = people
                .iter()
                .filter(|(_, name)| matches(name, &query))
                .map(|(id, name)| {
                    let id = *id;
                    row(account_id("broadcast-person", &id), name.clone())
                        .lead(avatar(id, name, 36., l, cx))
                        .check(picked.contains(&id))
                        .on_click(cx.listener(move |this, _, _, cx| this.flip(id, cx)))
                        .into_any_element()
                })
                .collect();
            body =
                body.child(div().px_4().pb_2().flex().child(search_field(
                    &self.query,
                    "Search",
                    l,
                )))
                .child(if rows.is_empty() {
                    empty_state(Icon::Users, "No one found", "Try another name.", None, l)
                } else {
                    group(rows, INSET_AVATAR, l)
                })
                .child(
                    div().px_4().pt_6().flex().child(
                        button(
                            "create-broadcast",
                            if n < 2 {
                                "Choose at least 2 people".to_owned()
                            } else {
                                format!("Create with {n} people")
                            },
                        )
                        .primary()
                        .full()
                        .disabled(!self.ready(cx))
                        .on_click(cx.listener(|this, _, _, cx| this.create(cx))),
                    ),
                );
        }
        frame(
            "new-broadcast",
            "New broadcast list",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::ui_id;

    #[test]
    fn a_member_is_kept_by_nsh_s_id() {
        let mut account = [0u8; 16];
        account[7] = 5;
        assert_eq!(ui_id(&account), 5 | (1 << 63));
    }
}
