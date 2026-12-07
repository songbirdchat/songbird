//! The conversation pane: the header, the messages (NSH's bubbles, D-0248) and the floating
//! composer. To a screen reader the messages are a list named "Messages"; each reads its
//! author, time and text, so the author is never told by the bubble's side alone (CO-10).

use std::collections::HashMap;

use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, FocusHandle, FontWeight, KeyDownEvent,
    ListAlignment, ListState, Role, SharedString, Subscription, Window, div, list, prelude::*, px,
    svg,
};
use songbird_design_tokens as dt;
use songbird_session::{
    ChatKind, Conversation as Open, CoreError, Known, MessageBody, MessageItem, Status, preview,
};

use crate::core::model::{AppModel, attempt, core, follow, model, run};
use crate::design::assets;
use crate::design::time::{day_label, day_of, time_label};
use crate::design::{
    Icon, Look, avatar, c, capsule, icon_btn, look, shadow, text,
};
use crate::shell::nav;

/// How many of the latest messages the core keeps for the open chat.
const WINDOW: u32 = 120;

/// `chat` became the open chat: the core's conversation follows it, and it is read.
pub fn opened(chat: [u8; 16], cx: &mut App) {
    attempt(cx, "Couldn't open the chat", move |core| async move {
        core.open_chat(chat, WINDOW).await?;
        core.mark_read(chat).await
    });
}

/// Opens `chat`; the message is found by the conversation once it is written.
pub fn reveal(chat: [u8; 16], _author: [u8; 16], _id: [u8; 16], _window: &mut Window, cx: &mut App) {
    nav::open_chat(chat, cx);
}

/// A conversation's view.
pub struct Conversation {
    chat: [u8; 16],
    model: Entity<AppModel>,
    open: Open,
    names: HashMap<[u8; 16], String>,
    composer: Entity<TextareaState>,
    messages: ListState,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// The conversation with `chat`.
pub fn build(chat: [u8; 16], window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Conversation::new(chat, window, cx)).into()
}

impl Conversation {
    fn new(chat: [u8; 16], window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = model(cx);
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Message")
                .auto_grow(1, 6)
                .submit_on_enter(true)
        });
        let draft = model
            .read(cx)
            .chat(chat)
            .map(|c| c.draft.clone())
            .unwrap_or_default();
        if !draft.is_empty() {
            composer.update(cx, |state, cx| state.set_value(draft, window, cx));
        }
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &composer,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.send(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
        ];
        let core = core(cx);
        let open = core.conversation().get();
        follow(cx, core.conversation().changes(), |this, open: Open, cx| {
            this.took(open, cx);
        });
        let mut this = Self {
            chat,
            model,
            open: Open::default(),
            names: HashMap::new(),
            composer,
            messages: ListState::new(0, ListAlignment::Bottom, px(600.)),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        this.took(open, cx);
        this.composer.update(cx, |state, cx| state.focus(window, cx));
        this
    }

    /// The core's open conversation changed.
    fn took(&mut self, open: Open, cx: &mut Context<Self>) {
        if open.chat != Some(self.chat) {
            return;
        }
        let before = self.open.messages.len();
        let same_start = self.open.messages.first().map(|m| m.id) == open.messages.first().map(|m| m.id);
        let after = open.messages.len();
        // New messages while this chat is in front are read at once.
        let unread = open.messages.len() > before
            && open.messages.last().is_some_and(|m| !m.mine)
            && before > 0;
        self.open = open;
        if same_start && after >= before && before > 0 {
            self.messages.splice(before..before, after - before);
            self.messages.remeasure();
        } else {
            self.messages.reset(after);
        }
        let authors: Vec<[u8; 16]> = self.open.messages.iter().filter(|m| !m.mine).map(|m| m.author).collect();
        for author in authors {
            self.name_of(author, cx);
        }
        if unread {
            let chat = self.chat;
            attempt(cx, "Couldn't mark the chat as read", move |core| async move {
                core.mark_read(chat).await
            });
        }
        cx.notify();
    }

    /// Asks the core, once, what `author` is called (groups show it over each bubble).
    fn name_of(&mut self, author: [u8; 16], cx: &mut Context<Self>) {
        if self.names.contains_key(&author) {
            return;
        }
        self.names.insert(author, String::new());
        run(
            cx,
            move |core| async move { core.known(author).await },
            move |this, known: Result<Known, CoreError>, cx| {
                if let Ok(known) = known {
                    let name = if known.name.is_empty() {
                        known.username
                    } else {
                        known.name
                    };
                    this.names.insert(author, name);
                    cx.notify();
                }
            },
        );
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let written = self.composer.read(cx).value().trim().to_owned();
        if written.is_empty() {
            return;
        }
        self.composer
            .update(cx, |state, cx| state.set_value("", window, cx));
        let chat = self.chat;
        attempt(cx, "Couldn't send the message", move |core| async move {
            core.send_text(chat, written, None).await
        });
        cx.notify();
    }

    /// The header: who this is, and what can be done with them.
    fn header(&self, l: Look, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let chat = self.chat;
        let (title, kind) = self
            .model
            .read(cx)
            .chat(chat)
            .map_or((String::new(), ChatKind::Direct), |c| (c.title.clone(), c.kind));
        let narrow_back = icon_btn(
            "conversation-back",
            if l.m.back_arrow { Icon::ArrowLeft } else { Icon::Back },
            "Back to chats",
        )
        .on_click(|_, _, cx| nav::close_chat(cx));
        let subtitle = match kind {
            ChatKind::Direct => "",
            ChatKind::Group => "Group",
            ChatKind::Announcement => "Announcements",
            ChatKind::Channel => "Channel",
        };
        div()
            .h(px(l.m.header_h + 8.))
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .px_3()
            .border_b_1()
            .border_color(c(l.p.border))
            .when(!wide, |el| el.child(narrow_back))
            .child(
                div()
                    .id("conversation-who")
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!("{title}, info")))
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_3()
                    .on_click(move |_, window, cx| crate::info::open(chat, window, cx))
                    .child(avatar(chat, &title, 36., l, cx))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("conversation-title")
                                    .role(Role::Heading)
                                    .aria_level(1)
                                    .aria_label(SharedString::from(title.clone()))
                                    .truncate()
                                    .text_size(px(dt::font::BODY_DESKTOP))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(SharedString::from(title)),
                            )
                            .when(!subtitle.is_empty(), |el| {
                                el.child(text(subtitle, dt::font::CAPTION, 16., l.p.muted_foreground))
                            }),
                    ),
            )
            .child(
                icon_btn("conversation-voice", Icon::Phone, "Voice call")
                    .on_click(move |_, window, cx| crate::calls::start(chat, false, window, cx)),
            )
            .child(
                icon_btn("conversation-video", Icon::Video, "Video call")
                    .on_click(move |_, window, cx| crate::calls::start(chat, true, window, cx)),
            )
            .child(
                icon_btn("conversation-info", Icon::Info, "Chat info")
                    .on_click(move |_, window, cx| crate::info::open(chat, window, cx)),
            )
            .into_any_element()
    }

    /// One message's row: its bubble on its side, and before it the day where one starts.
    fn message(&self, index: usize, window: &mut Window, cx: &mut App) -> AnyElement {
        let l = look(window, cx);
        let Some(message) = self.open.messages.get(index) else {
            return div().into_any_element();
        };
        let earlier = index.checked_sub(1).and_then(|i| self.open.messages.get(i));
        let new_day = earlier.is_none_or(|e| day_of(e.sent_ms) != day_of(message.sent_ms));
        let group = self
            .model
            .read(cx)
            .chat(self.chat)
            .is_some_and(|c| c.kind != ChatKind::Direct);
        let author: String = if message.mine {
            "You".to_owned()
        } else if group {
            self.names
                .get(&message.author)
                .filter(|n| !n.is_empty())
                .cloned()
                .unwrap_or_else(|| "Someone".to_owned())
        } else {
            self.model
                .read(cx)
                .chat(self.chat)
                .map(|c| c.title.clone())
                .unwrap_or_default()
        };
        let starts_run = new_day || earlier.is_none_or(|e| e.author != message.author);
        let time = time_label(message.sent_ms, false);
        let words = preview(&message.body);
        let mut spoken = format!("{author}, {time}: {words}");
        if message.edited {
            spoken.push_str(", edited");
        }
        if message.mine {
            spoken.push_str(match message.status {
                Status::Failed => ", not sent",
                Status::Sending => ", sending",
                Status::Sent => ", sent",
                Status::Delivered => ", delivered",
                Status::Read => ", read",
                Status::Played => ", played",
            });
        }
        let (plate, ink) = if message.mine {
            (l.p.bubble_out, l.p.bubble_out_foreground)
        } else {
            (l.p.bubble_in, l.p.bubble_in_foreground)
        };
        let content: AnyElement = match crate::rich::body(self.chat, message, window, cx) {
            Some(rich) => rich,
            None => {
                let shown = match &message.body {
                    MessageBody::Text { text, .. } => text.clone(),
                    other => preview(other),
                };
                div()
                    .text_size(px(dt::font::BODY_DESKTOP))
                    .line_height(px(21.))
                    .child(SharedString::from(shown))
                    .into_any_element()
            }
        };
        let foot = div()
            .flex()
            .items_center()
            .justify_end()
            .gap_1()
            .when(message.edited, |el| {
                el.child(text("edited", 11., 14., ink.opacity(0.6)))
            })
            .child(text(time, 11., 14., ink.opacity(0.6)))
            .when(message.mine, |el| el.child(receipt(message, l)));
        let bubble = div()
            .max_w(px(520.))
            .px_3()
            .py_2()
            .flex()
            .flex_col()
            .gap_1()
            .rounded(px(l.r.bubble))
            .bg(c(plate))
            .text_color(c(ink))
            .when(group && !message.mine && starts_run, |el| {
                el.child(
                    div()
                        .text_size(px(dt::font::CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(crate::design::avatar::hue(&message.author, l)))
                        .child(SharedString::from(author.clone())),
                )
            })
            .child(content)
            .child(foot);
        let line = div()
            .id(("message", index))
            .role(Role::ListItem)
            .aria_label(SharedString::from(spoken))
            .aria_position_in_set(index + 1)
            .aria_size_of_set(self.open.messages.len())
            .w_full()
            .flex()
            .px_4()
            .pt(px(if starts_run { 8. } else { 2. }))
            .when(message.mine, gpui_kit::Styled::justify_end)
            .child(bubble);
        if new_day {
            let day = day_label(message.sent_ms);
            div()
                .flex()
                .flex_col()
                .child(
                    div().flex().justify_center().pt_3().pb_1().child(
                        div()
                            .id(("day", index))
                            .role(Role::Label)
                            .aria_label(SharedString::from(day.clone()))
                            .px_3()
                            .py(px(2.))
                            .rounded_full()
                            .bg(c(l.p.secondary))
                            .text_size(px(dt::font::CAPTION))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(l.p.muted_foreground))
                            .child(SharedString::from(day)),
                    ),
                )
                .child(line)
                .into_any_element()
        } else {
            line.into_any_element()
        }
    }

    /// The composer: attach, the field, and Send once something is written.
    fn composer(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let chat = self.chat;
        let empty = self.composer.read(cx).value().trim().is_empty();
        div()
            .flex_none()
            .px_3()
            .pb_3()
            .pt_1()
            .child(
                capsule(l)
                    .h_auto()
                    .min_h(px(l.m.capsule_h))
                    .rounded(px(l.r.sheet))
                    .shadow(shadow(l.p.foreground, 0.08, 2., 8.))
                    .flex()
                    .items_end()
                    .gap_1()
                    .p(px(4.))
                    .child(
                        icon_btn("composer-attach", Icon::Paperclip, "Attach").on_click(
                            move |event, window, cx| {
                                crate::rich::attach_menu(chat, event.position(), window, cx);
                            },
                        ),
                    )
                    .child(
                        div().flex_1().min_w_0().py(px(2.)).child(
                            Textarea::new(&self.composer)
                                .appearance(false)
                                .aria_label("Message"),
                        ),
                    )
                    .child(
                        icon_btn("composer-send", Icon::Send, "Send")
                            .ink(if empty { l.p.muted_foreground } else { l.p.primary })
                            .disabled(empty)
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                    ),
            )
            .into_any_element()
    }
}

/// The receipt circle of a message of this account's (NSH's, D-0248): an empty ring while
/// sending, one tick sent, two delivered, a filled disc read.
fn receipt(message: &MessageItem, l: Look) -> AnyElement {
    let ink = l.p.bubble_out_foreground;
    let mark = |path: &'static str, color: dt::Rgba| {
        svg().path(path).size(px(14.)).flex_none().text_color(c(color))
    };
    match message.status {
        Status::Failed => mark(assets::TICK_FAILED, l.p.destructive).into_any_element(),
        Status::Sending => mark(assets::TICK_SENDING, ink.opacity(0.6)).into_any_element(),
        Status::Sent => mark(assets::TICK_SENT, ink.opacity(0.6)).into_any_element(),
        Status::Delivered => mark(assets::TICK_DELIVERED, ink.opacity(0.6)).into_any_element(),
        Status::Read => div()
            .relative()
            .size(px(14.))
            .flex_none()
            .child(mark(assets::TICK_READ_DISC, l.p.primary).absolute())
            .child(mark(assets::TICK_READ_MARKS, l.p.primary_foreground).absolute())
            .into_any_element(),
        Status::Played => div()
            .relative()
            .size(px(14.))
            .flex_none()
            .child(mark(assets::TICK_PLAYED_DISC, l.p.primary).absolute())
            .child(mark(assets::TICK_PLAYED_MARKS, l.p.primary_foreground).absolute())
            .into_any_element(),
    }
}

impl Render for Conversation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let wide = crate::shell::root::is_wide(window);
        let header = self.header(l, wide, cx);
        let composer = self.composer(l, cx);
        let recorder = crate::rich::recorder(self.chat, window, cx);
        let messages = list(
            self.messages.clone(),
            cx.processor(|this: &mut Self, index: usize, window, cx| this.message(index, window, cx)),
        )
        .size_full();
        div()
            .id("conversation")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !wide {
                    nav::close_chat(cx);
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(c(l.p.chat_bg))
            .child(header)
            .child(
                div()
                    .id("messages")
                    .role(Role::List)
                    .aria_label("Messages")
                    .flex_1()
                    .min_h_0()
                    .child(messages),
            )
            .child(recorder.unwrap_or(composer))
    }
}
