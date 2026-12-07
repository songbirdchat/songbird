//! The chat list and a conversation, accessible.
//!
//! What a screen reader gets (GPUI → AccessKit → NSAccessibility, UI Automation, AT-SPI):
//! - the chat list is a single-choice `ListBox` named "Chats" (the chosen chat is the open
//!   one); each chat is a `ListBoxOption` whose name reads the title, the unread count, the
//!   last message and its time, with its place in the list, its selected state, and Focus and
//!   Click actions (Click opens it). Not `List`/`ListItem`: AccessKit exposes a list item to
//!   macOS as a group, and VoiceOver announces no selection on a group, so the open chat went
//!   unsaid (D-0192). An option is announced "selected" on every platform;
//! - the open chat's title is a level-1 `Heading`;
//! - the messages are a `List` named "Messages"; each reads its author, time and text, so the
//!   author is never told by the bubble's side or colour alone (CO-10);
//! - the composer is a text field named "Message" with a "Send" button; Return sends.
//!
//! Tab and Shift-Tab move through every control in reading order.

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
};
use gpui_kit::{
    App, Context, Entity, FocusHandle, KeyBinding, Role, SharedString, Window, actions, div,
    prelude::*, px,
};

use crate::theme::{c, palette};
use crate::design::parts::Spoken as _;

actions!(songbird_chats, [FocusNext, FocusPrev]);

/// Binds the keys the views use. Call once at start-up.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrev, None),
    ]);
}

/// A chat as the list shows it.
#[derive(Debug, Clone)]
pub struct ChatRow {
    pub id: u64,
    pub title: SharedString,
    pub preview: SharedString,
    pub unread: u32,
    pub time: SharedString,
}

impl ChatRow {
    /// What a screen reader says for the row.
    #[must_use]
    pub fn spoken(&self) -> String {
        let unread = match self.unread {
            0 => String::new(),
            1 => ", 1 unread message".to_owned(),
            n => format!(", {n} unread messages"),
        };
        format!("{}{unread}, {}, {}", self.title, self.preview, self.time)
    }
}

/// One message in a conversation.
#[derive(Debug, Clone)]
pub struct Message {
    pub mine: bool,
    pub author: SharedString,
    pub text: SharedString,
    pub time: SharedString,
}

impl Message {
    /// What a screen reader says for the message: the author first, so it never depends on
    /// which side the bubble sits.
    #[must_use]
    pub fn spoken(&self) -> String {
        let who = if self.mine {
            "You"
        } else {
            self.author.as_ref()
        };
        format!("{who}, {}: {}", self.time, self.text)
    }
}

/// The chat list beside the open conversation.
pub struct ChatsView {
    chats: Vec<ChatRow>,
    conversations: Vec<Vec<Message>>,
    selected: Option<usize>,
    composer: Entity<InputState>,
    focus: FocusHandle,
    /// The time new messages are stamped with; the core gives real times (M1).
    now: Box<dyn Fn() -> SharedString>,
}

impl ChatsView {
    /// A view over `chats`, with `conversations[i]` the messages of `chats[i]`.
    pub fn new(
        chats: Vec<ChatRow>,
        conversations: Vec<Vec<Message>>,
        now: impl Fn() -> SharedString + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let composer = cx.new(|cx| InputState::new(window, cx).placeholder("Message"));
        cx.subscribe_in(
            &composer,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.send(window, cx);
                }
            },
        )
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            chats,
            conversations,
            selected: None,
            composer,
            focus,
            now: Box::new(now),
        }
    }

    /// The chat open now.
    #[must_use]
    pub fn selected(&self) -> Option<&ChatRow> {
        self.selected.and_then(|i| self.chats.get(i))
    }

    /// Opens chat `index`.
    pub fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.chats.len() {
            self.selected = Some(index);
            if let Some(chat) = self.chats.get_mut(index) {
                chat.unread = 0;
            }
            cx.notify();
        }
    }

    /// Sends the composer's text to the open chat.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value().trim().to_owned();
        let Some(i) = self.selected else { return };
        if text.is_empty() {
            return;
        }
        let time = (self.now)();
        if let Some(conversation) = self.conversations.get_mut(i) {
            conversation.push(Message {
                mine: true,
                author: "You".into(),
                text: text.clone().into(),
                time: time.clone(),
            });
        }
        if let Some(chat) = self.chats.get_mut(i) {
            chat.preview = text.into();
            chat.time = time;
        }
        self.composer
            .update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    fn chat_list(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(window, false);
        let count = self.chats.len();
        div()
            .id("chat-list")
            .role(Role::ListBox)
            .aria_label("Chats")
            .flex()
            .flex_col()
            .w(px(340.))
            .h_full()
            .bg(c(p.sidebar))
            .border_r_1()
            .border_color(c(p.sidebar_border))
            .p_2()
            .gap_1()
            .children(self.chats.iter().enumerate().map(|(i, chat)| {
                let selected = self.selected == Some(i);
                div()
                    .id(("chat", chat.id))
                    .role(Role::ListBoxOption)
                    .aria_label(SharedString::from(chat.spoken()))
                    .aria_selected(selected)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .rounded(px(dt_radius()))
                    .px_3()
                    .py_2()
                    .when(selected, |el| el.bg(c(p.sidebar_accent)))
                    .on_click(cx.listener(move |this, _, _, cx| this.select(i, cx)))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_color(c(p.sidebar_foreground))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(chat.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(songbird_design_tokens::font::CAPTION))
                                    .text_color(c(p.muted_foreground))
                                    .child(chat.time.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(songbird_design_tokens::font::SMALL))
                                    .text_color(c(p.muted_foreground))
                                    .truncate()
                                    .child(chat.preview.clone()),
                            )
                            .when(chat.unread > 0, |el| {
                                // The count is in the row's spoken name; the badge is the
                                // number itself, not a colour alone.
                                el.child(
                                    div()
                                        .px_2()
                                        .rounded_full()
                                        .bg(c(p.primary))
                                        .text_color(c(p.primary_foreground))
                                        .text_size(px(songbird_design_tokens::font::CAPTION))
                                        .child(chat.unread.to_string()),
                                )
                            }),
                    )
            }))
    }

    fn conversation(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(window, false);
        let Some(i) = self.selected else {
            return div()
                .id("conversation-empty")
                .spoken("Choose a chat")
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .bg(c(p.chat_bg))
                .text_color(c(p.muted_foreground))
                .child("Choose a chat")
                .into_any_element();
        };
        let title = self
            .chats
            .get(i)
            .map(|chat| chat.title.clone())
            .unwrap_or_default();
        let messages = self.conversations.get(i).cloned().unwrap_or_default();
        let count = messages.len();
        div()
            .id("conversation")
            .flex_1()
            .flex()
            .flex_col()
            .h_full()
            .bg(c(p.chat_bg))
            .child(
                div()
                    .id("conversation-title")
                    .role(Role::Heading)
                    .aria_level(1)
                    .aria_label(title.clone())
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(c(p.border))
                    .bg(c(p.background))
                    .text_color(c(p.foreground))
                    .text_size(px(songbird_design_tokens::font::TITLE))
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .id("messages")
                    .role(Role::List)
                    .aria_label("Messages")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_4()
                    .overflow_y_scroll()
                    .children(messages.iter().enumerate().map(|(j, m)| {
                        let (fill, ink) = if m.mine {
                            (p.bubble_out, p.bubble_out_foreground)
                        } else {
                            (p.bubble_in, p.bubble_in_foreground)
                        };
                        div().flex().when(m.mine, |el| el.justify_end()).child(
                            div()
                                .id(("message", j))
                                .role(Role::ListItem)
                                .aria_label(SharedString::from(m.spoken()))
                                .aria_position_in_set(j + 1)
                                .aria_size_of_set(count)
                                .max_w(px(420.))
                                .px_3()
                                .py_2()
                                .rounded(px(
                                    songbird_design_tokens::radii(crate::theme::skin()).bubble
                                ))
                                .bg(c(fill))
                                .text_color(c(ink))
                                .child(m.text.clone())
                                .child(
                                    div()
                                        .text_size(px(songbird_design_tokens::font::CAPTION))
                                        .text_color(c(if m.mine { ink } else { p.bubble_meta }))
                                        .child(m.time.clone()),
                                ),
                        )
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .border_t_1()
                    .border_color(c(p.border))
                    .bg(c(p.background))
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.composer).aria_label("Message")),
                    )
                    .child(
                        Button::new("send")
                            .label("Send")
                            .primary()
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                    ),
            )
            .into_any_element()
    }
}

fn dt_radius() -> f32 {
    songbird_design_tokens::radii(crate::theme::skin()).control
}

impl Render for ChatsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(window, false);
        div()
            .id("songbird")
            .role(Role::Group)
            .aria_label("Songbird")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &FocusNext, window, cx| window.focus_next(cx)))
            .on_action(cx.listener(|_, _: &FocusPrev, window, cx| window.focus_prev(cx)))
            .size_full()
            .flex()
            .bg(c(p.background))
            .text_size(px(songbird_design_tokens::font::BODY_DESKTOP))
            .child(self.chat_list(window, cx))
            .child(self.conversation(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_and_messages_read_without_colour_or_side() {
        let row = ChatRow {
            id: 1,
            title: "Ana".into(),
            preview: "See you at 6".into(),
            unread: 2,
            time: "18:02".into(),
        };
        assert_eq!(row.spoken(), "Ana, 2 unread messages, See you at 6, 18:02");
        let mine = Message {
            mine: true,
            author: "Radu".into(),
            text: "On my way".into(),
            time: "18:03".into(),
        };
        assert_eq!(mine.spoken(), "You, 18:03: On my way");
        let theirs = Message {
            mine: false,
            ..mine
        };
        assert_eq!(theirs.spoken(), "Radu, 18:03: On my way");
    }
}
