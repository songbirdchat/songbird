//! Over the messages: the header's floating capsules (who this is, the calls, More), the
//! search in this chat, the selection's bar, the pinned banner, the button back to the latest
//! message, a locked chat's cover and the target a dragged file is dropped on.

use crate::design::parts::Spoken as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, Context, ExternalPaths, FontWeight, Role, SharedString, WeakEntity, Window,
    div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{
    ChatItem, ChatKind, CoreError, MUTED_ALWAYS, MessageBody, Role as Rank, SearchHit, preview,
};

use super::ink::Ink;
use super::parts::{TIMER_CHOICES, choice, choose, first_name, presence_line, timer_words};
use super::rows::name;
use super::view::{Conversation, Search};
use crate::core::model::{core, run, send};
use crate::design::overlay::{self, item};
use crate::design::time::now_ms;
use crate::design::{
    CAPSULE_INSET, CONTENT_MAX_W, Icon, Look, Presence, avatar, avatar_with_presence, button, c,
    capsule, hero_icon, icon, icon_btn, key_label, muted, ring, text, title, toast, unread_badge,
};
use crate::shell::nav;

/// How many matches a search asks the core for (across every chat; this chat's are kept).
const SEARCH_LIMIT: u32 = 500;

impl Conversation {
    /// Whether this account may write here: not in a channel it only follows, nor in a group
    /// where only admins send.
    pub(super) fn may_write(&self, chat: &ChatItem) -> bool {
        let admin = self
            .group
            .as_ref()
            .is_some_and(|g| matches!(g.my_role, Rank::Admin | Rank::Owner));
        match chat.kind {
            ChatKind::Direct => true,
            ChatKind::Group => self
                .group
                .as_ref()
                .is_none_or(|g| !g.policy.admins_send || admin),
            ChatKind::Announcement | ChatKind::Channel => admin,
        }
    }

    /// Whether a message can be sent to this chat now.
    pub(super) fn can_send(&self, cx: &App) -> bool {
        self.chat_item(cx)
            .is_some_and(|chat| !chat.blocked && !chat.request && self.may_write(chat))
    }

    /// The line under the title.
    fn subtitle(&self, chat: &ChatItem, cx: &Context<Self>) -> String {
        if !self.typing.is_empty() {
            return self.typing_words(cx);
        }
        if chat.blocked {
            return "Blocked".to_owned();
        }
        let model = self.model.read(cx);
        match chat.kind {
            ChatKind::Direct
                if !chat.request
                    && !chat.locked
                    && self
                        .peer_status
                        .as_ref()
                        .is_some_and(|s| s.live_at(now_ms())) =>
            {
                self.peer_status
                    .as_ref()
                    .map(|s| format!("{} {}", s.emoji, s.text).trim().to_owned())
                    .unwrap_or_default()
            }
            ChatKind::Direct => model
                .presence
                .get(&chat.id)
                .map_or_else(|| "Click here for contact info".to_owned(), presence_line),
            ChatKind::Channel => match &self.group {
                Some(group) => {
                    let n = group.members.len();
                    format!("Channel · {n} follower{}", if n == 1 { "" } else { "s" })
                }
                None => "Channel".to_owned(),
            },
            ChatKind::Group | ChatKind::Announcement => match &self.group {
                Some(group) => {
                    let n = group.members.len();
                    let online = group
                        .members
                        .iter()
                        .filter(|m| {
                            !m.me
                                && model
                                    .presence
                                    .get(&m.account)
                                    .and_then(Presence::of)
                                    .is_some()
                        })
                        .count();
                    let people = format!("{n} {}", if n == 1 { "person" } else { "people" });
                    if online > 0 {
                        format!("{people} · {online} online")
                    } else {
                        people
                    }
                }
                None => "Group".to_owned(),
            },
        }
    }

    /// The header: the selection's bar while messages are being selected, the search while
    /// it is open, else who this is and what can be done with them.
    pub(super) fn header(
        &mut self,
        chat: &ChatItem,
        ink: Ink,
        l: Look,
        wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.selecting {
            return self.selection_bar(l, cx);
        }
        if self.search.is_some() {
            return self.search_bar(l, cx);
        }
        let id = self.chat;
        let name = chat.title.clone();
        let subtitle = self.subtitle(chat, cx);
        let typing = !self.typing.is_empty();
        let presence = (chat.kind == ChatKind::Direct && !chat.blocked)
            .then(|| self.model.read(cx).presence.get(&id).and_then(Presence::of))
            .flatten();
        let face = if chat.kind == ChatKind::Direct {
            avatar_with_presence(id, &name, 32., presence, l.p.capsule, l, cx).into_any_element()
        } else {
            avatar(id, &name, 32., l, cx).into_any_element()
        };
        let marks = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .when(chat.verified, |el| {
                el.child(icon(Icon::ShieldCheck, 13., l.p.primary))
            })
            .when(chat.locked, |el| {
                el.child(icon(Icon::Lock, 12., l.p.muted_foreground))
            })
            .when(chat.muted, |el| {
                el.child(icon(Icon::BellOff, 12., l.p.muted_foreground))
            })
            .when(chat.timer_secs > 0, |el| {
                el.child(icon(Icon::Timer, 12., l.p.muted_foreground))
            });
        let mut said = format!("{name}, {subtitle}");
        if chat.verified {
            said.push_str(", verified");
        }
        if chat.muted {
            said.push_str(", muted");
        }
        if chat.timer_secs > 0 {
            said.push_str(&format!(
                ", messages disappear after {}",
                timer_words(chat.timer_secs)
            ));
        }
        said.push_str(", chat info");
        let who = capsule(l)
            .id("conversation-who")
            .role(Role::Button)
            .aria_label(SharedString::from(said))
            .focusable()
            .tab_stop(true)
            .focus_visible(move |s| s.shadow(ring(l)))
            .cursor_pointer()
            .on_click(move |_, window, cx| crate::info::open(id, window, cx))
            .min_w_0()
            .max_w(px(420.))
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(6.))
            .pr(px(16.))
            .child(face)
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .child(
                                text(name, dt::font::BODY_DESKTOP, 18., l.p.foreground)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(marks),
                    )
                    .child(
                        text(
                            subtitle,
                            dt::font::CAPTION,
                            15.,
                            if typing {
                                l.p.primary
                            } else {
                                l.p.muted_foreground
                            },
                        )
                        .truncate(),
                    ),
            );
        let calls = (matches!(chat.kind, ChatKind::Direct | ChatKind::Group)
            && !chat.blocked
            && !chat.request)
            .then(|| {
                capsule(l)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(2.))
                    .px(px(5.))
                    .child(
                        icon_btn("conversation-video", Icon::Video, "Video call").on_click(
                            move |_, window, cx| crate::calls::start(id, true, window, cx),
                        ),
                    )
                    .child(
                        icon_btn("conversation-voice", Icon::Phone, "Voice call").on_click(
                            move |_, window, cx| crate::calls::start(id, false, window, cx),
                        ),
                    )
            });
        let weak = cx.entity().downgrade();
        let chat_for_menu = chat.clone();
        let nudges = self.model.read(cx).settings.nudges;
        let main = !self.standalone
            && nav::current_chat(cx) == Some(id)
            && window.window_handle() == self.window;
        let more = capsule(l)
            .w(px(l.m.capsule_h))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .child(icon_btn("conversation-more", Icon::More, "More").on_click(
                move |event, window, cx| {
                    let items = more_items(&weak, &chat_for_menu, nudges, main);
                    overlay::menu_at_click(event, items, window, cx);
                },
            ));
        let back = (!wide && !self.standalone).then(|| {
            capsule(l)
                .w(px(l.m.capsule_h))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .child(
                    icon_btn(
                        "conversation-back",
                        if l.m.back_arrow {
                            Icon::ArrowLeft
                        } else {
                            Icon::Back
                        },
                        "Back to chats",
                    )
                    .on_click(|_, _, cx| nav::close_chat(cx)),
                )
        });
        let _ = ink;
        let strip = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .p(px(CAPSULE_INSET));
        if wide {
            strip
                .child(div().flex_1().min_w_0())
                .child(who)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .children(calls)
                        .child(more),
                )
                .into_any_element()
        } else {
            strip
                .children(back)
                .child(div().flex_1().min_w_0().flex().child(who))
                .children(calls)
                .child(more)
                .into_any_element()
        }
    }

    // ---------------------------------------------------------------- More

    /// Mutes the chat until `until_ms` (0 unmutes) and says so.
    fn mute(&mut self, until_ms: u64, said: &'static str, cx: &mut Context<Self>) {
        match core(cx).set_muted_until(self.chat, until_ms) {
            Ok(()) => toast::show(said, cx),
            Err(e) => {
                log::warn!("muting failed: {e}");
                toast::show("Couldn't change notifications", cx);
            }
        }
    }

    fn ask_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chat = self.chat;
        overlay::confirm(
            "Clear this chat?",
            "Messages will be removed from this device. Starred messages are removed too.",
            "Clear chat",
            window,
            cx,
            move |_, cx| {
                send(
                    cx,
                    move |core| async move { core.clear_chat(chat).await },
                    |cleared: Result<(), CoreError>, cx| match cleared {
                        Ok(()) => toast::show("Chat cleared", cx),
                        Err(e) => {
                            log::warn!("clearing the chat failed: {e}");
                            toast::show("Couldn't clear the chat", cx);
                        }
                    },
                );
            },
        );
    }

    pub(super) fn ask_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chat = self.chat;
        let name = self.author_name(chat, cx);
        let first = first_name(&name).to_owned();
        overlay::confirm(
            &format!("Block {first}?"),
            "Blocked contacts can't call you or send you messages. They won't be told you blocked them.",
            "Block",
            window,
            cx,
            move |_, cx| {
                send(
                    cx,
                    move |core| async move { core.block(chat).await },
                    move |blocked: Result<(), CoreError>, cx| match blocked {
                        Ok(()) => toast::show(format!("{first} blocked"), cx),
                        Err(e) => {
                            log::warn!("blocking failed: {e}");
                            toast::show("Couldn't block this contact", cx);
                        }
                    },
                );
            },
        );
    }

    /// Asks why, then reports the chat with its last five messages.
    pub(super) fn ask_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chat = self.chat;
        let group = self.is_group(cx);
        let reasons = [
            (1u8, "Spam or scam"),
            (2, "Harassment or threats"),
            (3, "Content that may be illegal"),
            (4, "Pretending to be someone else"),
            (5, "Something else"),
        ];
        let choices = reasons
            .into_iter()
            .map(|(reason, label)| {
                choice(label, move |_, cx| {
                    send(
                        cx,
                        move |core| async move {
                            if group {
                                core.report_group(chat, reason, 5).await
                            } else {
                                core.report(chat, reason, 5).await
                            }
                        },
                        |reported: Result<u32, CoreError>, cx| match reported {
                            Ok(_) => toast::show("Reported. Thank you.", cx),
                            Err(e) => {
                                log::warn!("reporting failed: {e}");
                                toast::show("Couldn't send the report", cx);
                            }
                        },
                    );
                })
            })
            .collect();
        choose(
            "Report this chat?",
            "The last five messages are sent to Songbird so we can look into it. Nobody in the chat is told. Why are you reporting it?",
            choices,
            window,
            cx,
        );
    }

    /// The disappearing-messages timer: off, or how long messages last for everyone here.
    fn ask_timer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chat = self.chat;
        let now = self.chat_item(cx).map_or(0, |c| c.timer_secs);
        let weak = cx.entity().downgrade();
        let choices = TIMER_CHOICES
            .into_iter()
            .map(|secs| {
                let label = timer_words(secs);
                let weak = weak.clone();
                choice(label, move |_, cx| {
                    let weak = weak.clone();
                    send(
                        cx,
                        move |core| async move { core.set_timer(chat, secs).await },
                        move |set: Result<(), CoreError>, cx| match set {
                            Ok(()) => {
                                let _gone = weak.update(cx, |this, cx| this.refresh(cx));
                            }
                            Err(CoreError::Refused(why)) => toast::show(why, cx),
                            Err(e) => {
                                log::warn!("setting the timer failed: {e}");
                                toast::show("Couldn't change disappearing messages", cx);
                            }
                        },
                    );
                })
                .chosen(now == secs)
            })
            .collect();
        choose(
            "Disappearing messages",
            "New messages in this chat disappear, for everyone in it, this long after they are sent.",
            choices,
            window,
            cx,
        );
    }

    /// Sends a nudge; the first time on this computer, asks.
    fn nudge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = crate::core::config::data_dir().join("nudge-asked");
        if asked.exists() {
            self.send_nudge(cx);
            return;
        }
        let name = self.author_name(self.chat, cx);
        let first = first_name(&name).to_owned();
        let weak = cx.entity().downgrade();
        overlay::ask_first(
            "Send a nudge?",
            &format!(
                "{first}'s chat window shakes, or their phone vibrates, to get their attention. They can turn nudges off for you. Songbird only asks this once."
            ),
            "Send nudge",
            window,
            cx,
            move |_, cx| {
                if let Err(e) = std::fs::write(&asked, b"1") {
                    log::warn!("couldn't remember the nudge was asked about: {e}");
                }
                let _gone = weak.update(cx, |this, cx| this.send_nudge(cx));
            },
        );
    }

    fn send_nudge(&mut self, cx: &mut Context<Self>) {
        let chat = self.chat;
        run(
            cx,
            move |core| async move { core.nudge(chat).await },
            |this, sent: Result<u32, CoreError>, cx| match sent {
                Ok(left) => {
                    toast::show(
                        if left == 0 {
                            "Nudge sent. That's all for today."
                        } else {
                            "Nudge sent"
                        },
                        cx,
                    );
                    this.refresh(cx);
                }
                Err(CoreError::Refused(why)) => toast::show(why, cx),
                Err(CoreError::Invalid(why)) => {
                    let mut said = why.to_owned();
                    if let Some(first) = said.get_mut(..1) {
                        first.make_ascii_uppercase();
                    }
                    toast::show(said, cx);
                }
                Err(e) => {
                    log::warn!("sending a nudge failed: {e}");
                    toast::show("Couldn't send the nudge", cx);
                }
            },
        );
    }

    // ---------------------------------------------------------------- search

    /// Opens the search in this chat, or puts the keyboard back in it.
    pub(super) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selecting = false;
        self.selected.clear();
        if self.search.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search this chat"));
            let subscription = cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => this.search_changed(cx),
                    InputEvent::PressEnter { shift, .. } => this.step_search(!*shift, cx),
                    _ => {}
                },
            );
            self.search = Some(Search {
                input,
                hits: Vec::new(),
                at: 0,
                query: String::new(),
                _subscription: subscription,
            });
        }
        if let Some(search) = &self.search {
            search.input.update(cx, |state, cx| state.focus(window, cx));
        }
        cx.notify();
    }

    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search = None;
        self.composer
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// The words searched for changed: at least two characters find this chat's matches.
    fn search_changed(&mut self, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else {
            return;
        };
        let query = search.input.read(cx).value().trim().to_owned();
        if query == search.query {
            return;
        }
        search.query.clone_from(&query);
        if query.chars().count() < 2 {
            search.hits.clear();
            search.at = 0;
            cx.notify();
            return;
        }
        let chat = self.chat;
        let asked = query.clone();
        run(
            cx,
            move |core| async move { core.search(query, SEARCH_LIMIT).await },
            move |this, found: Result<Vec<SearchHit>, CoreError>, cx| {
                let Some(search) = &mut this.search else {
                    return;
                };
                if search.query != asked {
                    return;
                }
                let mut hits: Vec<SearchHit> = found
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|hit| hit.chat == chat)
                    .collect();
                hits.sort_by_key(|hit| std::cmp::Reverse(hit.sent_ms));
                search.hits = hits;
                search.at = 0;
                let first = search.hits.first().map(|hit| (hit.author, hit.id));
                if let Some(target) = first {
                    this.reveal_message(target, cx);
                }
                cx.notify();
            },
        );
    }

    /// Goes to the next older match, or the next newer one.
    fn step_search(&mut self, older: bool, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else {
            return;
        };
        if search.hits.is_empty() {
            return;
        }
        let at = if older {
            (search.at + 1).min(search.hits.len() - 1)
        } else {
            search.at.saturating_sub(1)
        };
        if at == search.at {
            return;
        }
        search.at = at;
        let target = search.hits.get(at).map(|hit| (hit.author, hit.id));
        if let Some(target) = target {
            self.reveal_message(target, cx);
        }
        cx.notify();
    }

    fn search_bar(&mut self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let Some(search) = &self.search else {
            return div().into_any_element();
        };
        let count = search.hits.len();
        let typed = search.query.chars().count() >= 2;
        let said = if count > 0 {
            format!("{} of {count}", search.at + 1)
        } else if typed {
            "No results".to_owned()
        } else {
            String::new()
        };
        let (oldest, newest) = (
            count == 0 || search.at + 1 >= count,
            count == 0 || search.at == 0,
        );
        div()
            .flex()
            .flex_none()
            .justify_center()
            .p(px(CAPSULE_INSET))
            .child(
                capsule(l)
                    .id("chat-search")
                    .role(Role::Search)
                    .aria_label("Search this chat")
                    .w_full()
                    .max_w(px(CONTENT_MAX_W))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px(px(6.))
                    .child(
                        icon_btn("chat-search-close", Icon::Close, "Close search").on_click(
                            cx.listener(|this, _, window, cx| this.close_search(window, cx)),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(dt::font::BODY_DESKTOP))
                            .child(
                                Input::new(&search.input)
                                    .appearance(false)
                                    .aria_label("Search this chat"),
                            ),
                    )
                    .when(!said.is_empty(), |el| {
                        el.child(
                            div()
                                .id("chat-search-count")
                                .spoken(SharedString::from(said.clone()))
                                .flex_none()
                                .px_1()
                                .text_size(px(dt::font::SMALL))
                                .text_color(c(l.p.muted_foreground))
                                .child(SharedString::from(said)),
                        )
                    })
                    .child(
                        icon_btn("chat-search-older", Icon::ChevronUp, "Older match")
                            .disabled(oldest)
                            .on_click(cx.listener(|this, _, _, cx| this.step_search(true, cx))),
                    )
                    .child(
                        icon_btn("chat-search-newer", Icon::ChevronDown, "Newer match")
                            .disabled(newest)
                            .on_click(cx.listener(|this, _, _, cx| this.step_search(false, cx))),
                    ),
            )
            .into_any_element()
    }

    // ---------------------------------------------------------------- selection

    fn selection_bar(&mut self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let count = self.selected.len();
        let said = match count {
            0 => "Select messages".to_owned(),
            1 => "1 selected".to_owned(),
            n => format!("{n} selected"),
        };
        let none = count == 0;
        div()
            .flex()
            .flex_none()
            .justify_center()
            .p(px(CAPSULE_INSET))
            .child(
                capsule(l)
                    .id("selection-bar")
                    .role(Role::Toolbar)
                    .aria_label("Selected messages")
                    .w_full()
                    .max_w(px(CONTENT_MAX_W))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px(px(6.))
                    .child(
                        icon_btn("selection-cancel", Icon::Close, "Cancel selection")
                            .on_click(cx.listener(|this, _, _, cx| this.stop_selecting(cx))),
                    )
                    .child(
                        div()
                            .id("selection-count")
                            .spoken(SharedString::from(said.clone()))
                            .flex_1()
                            .px_1()
                            .text_size(px(dt::font::BODY_DESKTOP))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(l.p.foreground))
                            .child(SharedString::from(said)),
                    )
                    .child(
                        icon_btn("selection-star", Icon::Star, "Star")
                            .disabled(none)
                            .on_click(cx.listener(|this, _, _, cx| this.star_selected(cx))),
                    )
                    .child(
                        icon_btn("selection-copy", Icon::Copy, "Copy")
                            .disabled(none)
                            .on_click(cx.listener(|this, _, _, cx| this.copy_selected(cx))),
                    )
                    .child(
                        icon_btn("selection-forward", Icon::Forward, "Forward")
                            .disabled(none)
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.forward_selected(window, cx)
                                }),
                            ),
                    )
                    .child(
                        icon_btn("selection-delete", Icon::Trash, "Delete")
                            .ink(l.p.destructive)
                            .disabled(none)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.delete_selected(window, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }

    // ---------------------------------------------------------------- pinned

    /// The banner under the header while the chat has pinned messages: pressing it
    /// goes to the one it shows and then shows the one before; the list has them all.
    pub(super) fn pinned_bar(
        &mut self,
        ink: Ink,
        l: Look,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.pinned.is_empty() || self.selecting {
            return None;
        }
        let count = self.pinned.len();
        if self.pinned_at >= count {
            self.pinned_at = 0;
        }
        // The newest pin shows first.
        let shown = self.pinned.get(count - 1 - self.pinned_at)?.clone();
        let words = match &shown.body {
            MessageBody::Text { text, .. } => super::words::plain(text),
            other => preview(other),
        };
        let label = if count > 1 {
            format!("Pinned message · {count}")
        } else {
            "Pinned message".to_owned()
        };
        let target = name(&shown);
        let _ = ink;
        Some(
            div()
                .flex()
                .flex_none()
                .justify_center()
                .px(px(CAPSULE_INSET))
                .pb(px(4.))
                .child(
                    capsule(l)
                        .w_full()
                        .max_w(px(CONTENT_MAX_W))
                        .flex()
                        .items_center()
                        .gap_2()
                        .pl(px(14.))
                        .pr(px(6.))
                        .child(icon(Icon::Pin, 16., l.p.primary))
                        .child(
                            div()
                                .id("pinned-banner")
                                .role(Role::Button)
                                .aria_label(SharedString::from(format!("{label}: {words}")))
                                .focusable()
                                .tab_stop(true)
                                .focus_visible(move |s| s.shadow(ring(l)))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.reveal_message(target, cx);
                                    this.pinned_at =
                                        (this.pinned_at + 1) % this.pinned.len().max(1);
                                }))
                                .flex_1()
                                .min_w_0()
                                .rounded(px(l.r.control))
                                .flex()
                                .flex_col()
                                .child(
                                    text(label, 11., 14., l.p.primary)
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(
                                    text(words, dt::font::SMALL, 17., l.p.foreground).truncate(),
                                ),
                        )
                        .child(
                            icon_btn("pinned-all", Icon::Layers, "All pinned messages").on_click(
                                cx.listener(|this, _, window, cx| this.open_pinned(window, cx)),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }

    // ---------------------------------------------------------------- over the list

    /// The button back to the newest message, with how many arrived meanwhile.
    pub(super) fn jump(&mut self, l: Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.list.is_following_tail() {
            return None;
        }
        let unseen = self.unseen;
        let said = if unseen > 0 {
            format!("Scroll to latest message, {unseen} new")
        } else {
            "Scroll to latest message".to_owned()
        };
        Some(
            div()
                .absolute()
                .right(px(16.))
                .bottom(px(8.))
                .child(
                    capsule(l)
                        .id("jump-to-latest")
                        .role(Role::Button)
                        .aria_label(SharedString::from(said))
                        .focusable()
                        .tab_stop(true)
                        .focus_visible(move |s| s.shadow(ring(l)))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.jump_to_latest(cx)))
                        .relative()
                        .size(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::ChevronDown, 20., l.p.foreground))
                        .when(unseen > 0, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .top(px(-8.))
                                    .right(px(-4.))
                                    .child(unread_badge(unseen, false, l)),
                            )
                        }),
                )
                .into_any_element(),
        )
    }

    /// A locked chat before the person proved it is them.
    pub(super) fn locked(
        &mut self,
        chat: &ChatItem,
        ink: Ink,
        l: Look,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let back = (!wide && !self.standalone).then(|| {
            div()
                .absolute()
                .top(px(CAPSULE_INSET))
                .left(px(CAPSULE_INSET))
                .child(
                    capsule(l)
                        .w(px(l.m.capsule_h))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            icon_btn(
                                "conversation-back",
                                if l.m.back_arrow {
                                    Icon::ArrowLeft
                                } else {
                                    Icon::Back
                                },
                                "Back to chats",
                            )
                            .on_click(|_, _, cx| nav::close_chat(cx)),
                        ),
                )
        });
        div()
            .id("conversation")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(c(ink.canvas))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .p_6()
            .child(hero_icon(Icon::Lock, l))
            .child(title(chat.title.clone(), l))
            .child(muted("This chat is locked.", l))
            .child(
                button("conversation-unlock", "Unlock")
                    .primary()
                    .on_click(cx.listener(|this, _, window, cx| this.ask_unlock(window, cx))),
            )
            .children(back)
    }

    /// Where a dragged file is dropped: it shows while files are held over the
    /// conversation.
    pub(super) fn drop_target(&self, chat: &ChatItem, l: Look) -> Option<AnyElement> {
        if chat.blocked || chat.request || !self.may_write(chat) {
            return None;
        }
        Some(
            div()
                .absolute()
                .inset(px(12.))
                .rounded(px(l.r.card))
                .border_2()
                .border_color(c(l.p.primary))
                .bg(c(l.p.accent))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .opacity(0.)
                .drag_over::<ExternalPaths>(|style, _, _, _| style.opacity(1.))
                .child(icon(Icon::Upload, 28., l.p.primary))
                .child(
                    text(
                        format!("Drop to send to {}", chat.title),
                        dt::font::TITLE,
                        22.,
                        l.p.foreground,
                    )
                    .font_weight(FontWeight::SEMIBOLD),
                )
                .into_any_element(),
        )
    }
}

/// What the More menu offers for `chat`.
fn more_items(
    view: &WeakEntity<Conversation>,
    chat: &ChatItem,
    nudges: bool,
    main: bool,
) -> Vec<overlay::MenuItem> {
    let id = chat.id;
    let on = |view: &WeakEntity<Conversation>,
              f: fn(&mut Conversation, &mut Window, &mut Context<Conversation>)| {
        let view = view.clone();
        move |window: &mut Window, cx: &mut App| {
            let _gone = view.update(cx, |this, cx| f(this, window, cx));
        }
    };
    let info = match chat.kind {
        ChatKind::Direct => "Contact info",
        ChatKind::Group | ChatKind::Announcement => "Group info",
        ChatKind::Channel => "Channel info",
    };
    let mut items = vec![
        item(
            "Search",
            on(view, |this, window, cx| this.open_search(window, cx)),
        )
        .icon(Icon::Search)
        .hint(key_label("mod+f")),
        item(info, move |window, cx| crate::info::open(id, window, cx)).icon(Icon::Info),
        item(
            "Select messages",
            on(view, |this, _, cx| this.start_selecting(None, cx)),
        )
        .icon(Icon::Check),
    ];
    if main {
        items.push(
            item("Open in new window", move |_, cx| {
                crate::desktop::pop_out(id, cx)
            })
            .icon(Icon::Maximize),
        );
    }
    if chat.muted {
        items.push(
            item(
                "Unmute notifications",
                on(view, |this, _, cx| this.mute(0, "Notifications on", cx)),
            )
            .icon(Icon::Bell)
            .rule(),
        );
    } else {
        items.push(
            item(
                "Mute for 8 hours",
                on(view, |this, _, cx| {
                    this.mute(now_ms() + 8 * 3_600_000, "Muted for 8 hours", cx)
                }),
            )
            .icon(Icon::BellOff)
            .rule(),
        );
        items.push(
            item(
                "Mute for 1 week",
                on(view, |this, _, cx| {
                    this.mute(now_ms() + 7 * 24 * 3_600_000, "Muted for 1 week", cx)
                }),
            )
            .icon(Icon::BellOff),
        );
        items.push(
            item(
                "Mute always",
                on(view, |this, _, cx| {
                    this.mute(MUTED_ALWAYS, "Muted until you unmute", cx)
                }),
            )
            .icon(Icon::BellOff),
        );
    }
    if chat.kind != ChatKind::Channel && !chat.request {
        items.push(
            item(
                "Disappearing messages",
                on(view, |this, window, cx| this.ask_timer(window, cx)),
            )
            .icon(Icon::Timer)
            .hint(timer_words(chat.timer_secs)),
        );
    }
    if chat.kind == ChatKind::Direct && nudges && !chat.blocked && !chat.request {
        items.push(
            item(
                "Send a nudge",
                on(view, |this, window, cx| this.nudge(window, cx)),
            )
            .icon(Icon::Zap),
        );
    }
    items.push(
        item(
            "Clear chat",
            on(view, |this, window, cx| this.ask_clear(window, cx)),
        )
        .icon(Icon::Trash)
        .danger()
        .rule(),
    );
    if chat.kind == ChatKind::Direct {
        let first = first_name(&chat.title).to_owned();
        if !chat.blocked {
            items.push(
                item(
                    format!("Block {first}"),
                    on(view, |this, window, cx| this.ask_block(window, cx)),
                )
                .icon(Icon::Ban)
                .danger(),
            );
        }
    }
    items.push(
        item(
            "Report",
            on(view, |this, window, cx| this.ask_report(window, cx)),
        )
        .icon(Icon::Flag)
        .danger(),
    );
    items
}
