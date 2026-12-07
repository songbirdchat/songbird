//! The chat list: one quiet row per chat (D-0248: NSH's row, with the receipt circle on the
//! avatar's side of the preview), most recent first under the pinned ones. A single-choice
//! list box to screen readers, each chat an option: VoiceOver announces no selection on a
//! list item (D-0192).

use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, FontWeight, Role, SharedString, Subscription,
    Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{ChatItem, ChatKind};

use crate::core::model::{AppModel, attempt, model};
use crate::design::time::when_label;
use crate::design::{
    Icon, Look, avatar, c, empty_state, icon, icon_btn, look, text, toast, unread_badge, wash,
};
use crate::shell::nav::{self, Nav};
use crate::shell::page::list_header;

/// The Chats destination's content.
pub struct List {
    model: Entity<AppModel>,
    nav: Entity<Nav>,
    _subscriptions: Vec<Subscription>,
}

/// The list, new.
pub fn build(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let model = model(cx);
        let nav = nav::state(cx);
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&nav, |_, _, cx| cx.notify()),
        ];
        List {
            model,
            nav,
            _subscriptions: subscriptions,
        }
    })
    .into()
}

/// Whether `chat` belongs in the inbox: not archived, not a request.
fn in_inbox(chat: &ChatItem) -> bool {
    !chat.state.archived && !chat.request
}

/// The inbox in the order the list shows it.
pub fn inbox(cx: &mut App) -> Vec<[u8; 16]> {
    model(cx)
        .read(cx)
        .chats
        .iter()
        .filter(|c| in_inbox(c))
        .map(|c| c.id)
        .collect()
}

/// Marks every chat read and says so.
pub fn mark_all_read(cx: &mut App) {
    attempt(cx, "Couldn't mark the chats as read", |core| async move {
        core.mark_all_read().await
    });
    toast::show("All chats marked as read", cx);
}

/// What a screen reader says for a chat's row.
fn spoken(chat: &ChatItem, when: &str) -> String {
    let mut out = chat.title.clone();
    if chat.unread > 0 {
        out.push_str(&format!(", {} unread", chat.unread));
    }
    if !chat.draft.is_empty() {
        out.push_str(&format!(", draft: {}", chat.draft));
    } else if !chat.preview.is_empty() {
        if chat.last_mine {
            out.push_str(", you: ");
        } else if chat.last_author.is_empty() {
            out.push_str(", ");
        } else {
            out.push_str(&format!(", {}: ", chat.last_author));
        }
        out.push_str(&chat.preview);
    }
    if !when.is_empty() {
        out.push_str(&format!(", {when}"));
    }
    if chat.muted {
        out.push_str(", muted");
    }
    if chat.state.pinned {
        out.push_str(", pinned");
    }
    out
}

/// One chat's row.
fn chat_row(chat: &ChatItem, open: bool, index: usize, count: usize, l: Look, cx: &mut App) -> AnyElement {
    let id = chat.id;
    let when = if chat.last_ms == 0 {
        String::new()
    } else {
        when_label(chat.last_ms)
    };
    let preview: SharedString = if !chat.draft.is_empty() {
        format!("Draft: {}", chat.draft).into()
    } else if chat.kind != ChatKind::Direct && !chat.last_author.is_empty() && !chat.last_mine {
        format!("{}: {}", chat.last_author, chat.preview).into()
    } else {
        chat.preview.clone().into()
    };
    let unread = chat.unread > 0 || chat.state.marked_unread;
    div()
        .id(("chat", index))
        .role(Role::ListBoxOption)
        .aria_label(SharedString::from(spoken(chat, &when)))
        .aria_selected(open)
        .aria_position_in_set(index + 1)
        .aria_size_of_set(count)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .mx_2()
        .px_2()
        .h(px(64.))
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .rounded(px(l.r.control))
        .when(open, |el| el.bg(c(l.p.sidebar_accent)))
        .hover(move |s| if open { s } else { s.bg(wash(l.p.foreground, 0.04)) })
        .focus_visible(move |s| s.bg(c(l.p.accent)))
        .on_click(move |_, _, cx| nav::open_chat(id, cx))
        .child(avatar(id, &chat.title, 44., l, cx))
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
                            text(chat.title.clone(), dt::font::BODY_DESKTOP, 20., l.p.foreground)
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(if unread {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                }),
                        )
                        .child(
                            text(when, dt::font::CAPTION, 16., l.p.muted_foreground)
                                .flex_none()
                                .whitespace_nowrap(),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            text(preview, dt::font::SMALL, 18., l.p.muted_foreground)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .when(chat.muted, |el| {
                            el.child(icon(Icon::BellOff, 14., l.p.muted_foreground))
                        })
                        .when(chat.state.pinned, |el| {
                            el.child(icon(Icon::Pin, 14., l.p.muted_foreground))
                        })
                        .when(chat.unread > 0, |el| {
                            el.child(unread_badge(chat.unread, chat.muted, l))
                        }),
                ),
        )
        .into_any_element()
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let open = self.nav.read(cx).chat;
        let chats: Vec<ChatItem> = self
            .model
            .read(cx)
            .chats
            .iter()
            .filter(|c| in_inbox(c))
            .cloned()
            .collect();
        let count = chats.len();
        let actions = vec![
            icon_btn("new-chat", Icon::Compose, "New chat")
                .on_click(|_, window, cx| super::new_chat(window, cx))
                .into_any_element(),
        ];
        let body: AnyElement = if chats.is_empty() {
            empty_state(
                Icon::Chats,
                "No chats yet",
                "Start a chat with someone's username.",
                None,
                l,
            )
            .into_any_element()
        } else {
            let rows: Vec<AnyElement> = chats
                .iter()
                .enumerate()
                .map(|(i, chat)| chat_row(chat, open == Some(chat.id), i, count, l, cx))
                .collect();
            div()
                .id("chat-list")
                .role(Role::ListBox)
                .aria_label("Chats")
                .size_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(2.))
                .py_2()
                .children(rows)
                .into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(list_header("Chats", actions, l))
            .child(div().flex_1().min_h_0().child(body))
    }
}
