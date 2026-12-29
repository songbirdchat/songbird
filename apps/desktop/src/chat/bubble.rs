//! The rows of the message list as they are drawn: NSH's bubbles in their runs, the
//! reply quote, the reaction chips on a bubble's lower edge, the marks, the status line under
//! this account's latest message, and the lines between messages (time labels, notices, the
//! unread divider, who is typing).
//!
//! To a screen reader each message is one list item that says its author, time and words, so
//! the author is never told by the bubble's side alone.

use crate::design::parts::Spoken as _;
use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, ClickEvent, Context, Div, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, Role, SharedString, Stateful, Window, div, prelude::*, px,
    relative,
};
use songbird_design_tokens as dt;
use songbird_session::{
    CallDirection, CallRecord, ChatKind, ChatNotice, ChatNoticeKind, LinkCard, MessageBody,
    MessageItem, Status, preview,
};

use super::ink::Ink;
use super::parts::{column, receipt_mark, status_words, timer_words};
use super::rows::{Key, Line, Name, Row, name};
use super::view::{Conversation, PAGE};
use super::words;
use crate::core::model::attempt;
use crate::design::time::{clock, day_label, time_label};
use crate::design::{Icon, Look, avatar, c, hint, icon, look, ring, spinner, text, wash};
use crate::shell::nav;

/// A bubble's corner, and the corner where it joins the next of its run.
const JOINED: f32 = 6.;
/// An emoticon reaction's picture in its chip, the size of the chips' emoji.
const CHIP_PICTURE: f32 = 16.;
/// How many chips' places are kept for the Reactions popover before they are all let go.
const CHIPS_KEPT: usize = 512;

impl Conversation {
    /// The row at `index` of the list.
    pub(super) fn row(
        &mut self,
        index: usize,
        wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = look(window, cx);
        let ink = self.ink(l, cx);
        let gutter = if wide { 20. } else { 12. };
        let Some(row) = self.rows.get(index).cloned() else {
            return div().into_any_element();
        };
        let inner: AnyElement = match row {
            Row::Message(line) => return self.message(&line, gutter, ink, l, window, cx),
            Row::Call(call) => self.call_card(&call, ink, l, cx),
            Row::Top => self.top(ink, l, cx),
            Row::Time { at, day } => {
                let label = SharedString::from(time_label(at, day));
                div()
                    .flex()
                    .justify_center()
                    .pt(px(14.))
                    .pb(px(4.))
                    .child(
                        div()
                            .id(("time", usize::try_from(at / 1000).unwrap_or(0)))
                            .spoken(label.clone())
                            .text_size(px(dt::font::CAPTION))
                            .line_height(px(16.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(ink.meta))
                            .child(label),
                    )
                    .into_any_element()
            }
            Row::Change(words) => {
                notice_line(("change", index), Icon::Users, words, ink).into_any_element()
            }
            Row::Notice(notice) => self.notice(index, &notice, ink, l, cx),
            Row::Unread => div()
                .flex()
                .items_center()
                .gap_3()
                .pt(px(12.))
                .pb(px(4.))
                .child(div().h(px(1.)).flex_1().bg(wash(l.p.primary, 0.35)))
                .child(
                    div()
                        .id("unread-divider")
                        .spoken("Unread messages")
                        .text_size(px(dt::font::CAPTION))
                        .line_height(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(l.p.primary))
                        .child("Unread messages"),
                )
                .child(div().h(px(1.)).flex_1().bg(wash(l.p.primary, 0.35)))
                .into_any_element(),
            Row::Typing => self.typing_row(ink, l, cx),
        };
        let (outer, column) = column(gutter);
        outer.child(column.child(inner)).into_any_element()
    }

    /// The top of what is loaded: older messages on their way, or, at the chat's start, the
    /// encryption note.
    fn top(&mut self, ink: Ink, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let reduced = !self.model.read(cx).settings.animations;
        if !self.loaded || !self.whole() {
            if self.loaded {
                self.load_older(PAGE, cx);
            }
            return div()
                .h(px(44.))
                .flex()
                .items_center()
                .justify_center()
                .child(spinner(18., l, reduced))
                .into_any_element();
        }
        let kind = self.chat_item(cx).map_or(ChatKind::Direct, |c| c.kind);
        if kind == ChatKind::Channel {
            return div().h(px(12.)).into_any_element();
        }
        let chat = self.chat;
        let note = "Messages and calls are end-to-end encrypted. Only the people in this chat can read or listen to them.";
        div()
            .flex()
            .justify_center()
            .pt(px(16.))
            .pb(px(8.))
            .child(
                div()
                    .id("encryption-note")
                    .role(Role::Button)
                    .aria_label(note)
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| crate::info::open(chat, window, cx))
                    .max_w(px(420.))
                    .min_w_0()
                    .flex()
                    .items_start()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded(px(l.r.card))
                    .bg(wash(l.p.foreground, 0.05))
                    .child(div().pt(px(1.)).child(icon(Icon::Lock, 14., ink.meta)))
                    .child(
                        text(note, dt::font::CAPTION, 16., ink.meta)
                            .flex_1()
                            .min_w_0(),
                    ),
            )
            .into_any_element()
    }

    /// A notice the core keeps with the conversation.
    fn notice(
        &self,
        index: usize,
        notice: &ChatNotice,
        ink: Ink,
        l: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chat = self.chat;
        let who = if notice.who.is_empty() {
            self.author_name(chat, cx)
        } else {
            notice.who.clone()
        };
        match notice.kind {
            ChatNoticeKind::NudgeSent => notice_line(
                ("notice", index),
                Icon::Zap,
                "You sent a nudge".to_owned(),
                ink,
            )
            .into_any_element(),
            // The server kept refusing to take messages here sealed.
            ChatNoticeKind::SealedRefused => notice_line(
                ("notice", index),
                Icon::Eye,
                "The server kept refusing to hide that messages here are from you, so they went \
                 with your name. Only send sealed, in Privacy, stops that."
                    .to_owned(),
                ink,
            )
            .into_any_element(),
            ChatNoticeKind::Missed { certain } => notice_line(
                ("notice", index),
                Icon::Alert,
                if certain {
                    "Messages are missing here. Songbird keeps group messages for 30 days, and \
                     these were deleted before this device could get them."
                } else {
                    "Messages may be missing here. This device was away for more than 30 days, \
                     and Songbird keeps group messages for 30 days."
                }
                .to_owned(),
                ink,
            )
            .into_any_element(),
            ChatNoticeKind::NudgeReceived => notice_line(
                ("notice", index),
                Icon::Zap,
                format!("{who} sent you a nudge"),
                ink,
            )
            .into_any_element(),
            ChatNoticeKind::TimerChanged { secs, mine } => {
                let who = if mine { "You".to_owned() } else { who };
                let words = if secs == 0 {
                    format!("{who} turned off disappearing messages")
                } else {
                    format!(
                        "{who} set messages to disappear after {}",
                        timer_words(secs)
                    )
                };
                notice_line(("notice", index), Icon::Timer, words, ink).into_any_element()
            }
            // A scene set for both people, or taken away.
            ChatNoticeKind::SceneChanged { removed, mine } => {
                let words = match (mine, removed) {
                    (true, false) => "You set this chat's scene for you both".to_owned(),
                    (true, true) => "You took away the scene you set for you both".to_owned(),
                    (false, false) => format!("{who} set this chat's scene for you both"),
                    (false, true) => format!("{who} took away the scene they set"),
                };
                // Their scene shows until this person goes back to their own.
                let theirs =
                    !mine && !removed && self.chat_item(cx).is_some_and(|c| c.state.scene_by_them);
                if !theirs {
                    return notice_line(("notice", index), Icon::Image, words, ink)
                        .into_any_element();
                }
                notice_line(("notice", index), Icon::Image, words, ink)
                    .items_center()
                    .gap_2()
                    .child(
                        crate::design::button(("notice-own-scene", index), "Use my own")
                            .small()
                            .ghost()
                            .on_click(move |_, _, cx| {
                                attempt(
                                    cx,
                                    "Couldn't go back to your scene",
                                    move |core| async move { core.use_own_scene(chat).await },
                                );
                            }),
                    )
                    .into_any_element()
            }
            ChatNoticeKind::NewDevices { count } => {
                let words = if count > 1 {
                    format!("{who} added {count} devices. Check that it is really them.")
                } else {
                    format!("{who} added a device. Check that it is really them.")
                };
                div()
                    .flex()
                    .justify_center()
                    .py(px(6.))
                    .child(
                        div()
                            .max_w(px(460.))
                            .flex()
                            .items_center()
                            .gap_2()
                            .pl_3()
                            .pr_1()
                            .py_1()
                            .rounded(px(l.r.card))
                            .bg(c(l.p.warning_bg))
                            .child(icon(Icon::Shield, 14., l.p.warning))
                            .child(
                                div()
                                    .id(("notice", index))
                                    .spoken(SharedString::from(words.clone()))
                                    .flex_1()
                                    .text_size(px(dt::font::CAPTION))
                                    .line_height(px(16.))
                                    .text_color(c(l.p.foreground))
                                    .child(SharedString::from(words)),
                            )
                            .child(
                                crate::design::button(("notice-verify", index), "Verify")
                                    .small()
                                    .ghost()
                                    .on_click(move |_, window, cx| {
                                        crate::info::open(chat, window, cx)
                                    }),
                            ),
                    )
                    .into_any_element()
            }
            ChatNoticeKind::KeyLogMismatch => {
                let words = "Songbird couldn't confirm this person's keys. Open their info to check the safety number.";
                div()
                    .flex()
                    .justify_center()
                    .py(px(6.))
                    .child(
                        div()
                            .id(("notice", index))
                            .role(Role::Button)
                            .aria_label(words)
                            .focusable()
                            .tab_stop(true)
                            .focus_visible(move |s| s.shadow(ring(l)))
                            .cursor_pointer()
                            .on_click(move |_, window, cx| crate::info::open(chat, window, cx))
                            .max_w(px(460.))
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .rounded(px(l.r.card))
                            .bg(c(l.p.danger_bg))
                            .child(icon(Icon::Alert, 14., l.p.destructive))
                            .child(text(words, dt::font::CAPTION, 16., l.p.foreground).flex_1()),
                    )
                    .into_any_element()
            }
        }
    }

    /// A call of this chat, from the call history, as NSH draws it: voice or video,
    /// which way it went, missed in red with its own glyph, the length or "Tap to call back",
    /// and Call back, which starts a call with the same media. Outgoing calls sit on this
    /// account's side, the others on theirs. The time labels say when.
    fn call_card(
        &self,
        call: &CallRecord,
        ink: Ink,
        l: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mine = call.direction == CallDirection::Outgoing;
        let missed = matches!(
            call.direction,
            CallDirection::Missed | CallDirection::Failed
        );
        let (plate, on) = (ink.plate(mine), ink.text(mine));
        let callable = self.chat_item(cx).is_some_and(|c| {
            matches!(c.kind, ChatKind::Direct | ChatKind::Group) && !c.blocked && !c.request
        });
        let (title, detail) = call_words(call);
        let glyph = match (missed, call.video, mine) {
            (true, _, _) => Icon::PhoneMissed,
            (false, true, _) => Icon::Video,
            (false, false, true) => Icon::PhoneOutgoing,
            (false, false, false) => Icon::PhoneIncoming,
        };
        // The glyph in the app's colour, or the bubble's words on this account's own plate.
        let mark = if missed {
            l.p.destructive
        } else if mine {
            on
        } else {
            l.p.primary
        };
        let hex = nav::hex(&call.id);
        let (chat, video) = (self.chat, call.video);
        let spoken = SharedString::from(format!(
            "{title}, {detail}, {}, {}",
            day_label(call.at_ms),
            clock(call.at_ms)
        ));
        let summary = div()
            .id(SharedString::from(format!("call-{hex}")))
            .when(missed && callable, |el| {
                // A missed call says "Tap to call back", so the line calls back too.
                el.role(Role::Button)
                    .aria_label(spoken.clone())
                    .cursor_pointer()
                    .on_click(move |_, window, cx| crate::calls::start(chat, video, window, cx))
            })
            .when(!(missed && callable), |el| el.spoken(spoken.clone()))
            .flex()
            .items_center()
            .gap_3()
            .px(px(12.))
            .pt(px(10.))
            .when(!callable, |el| el.pb(px(10.)))
            .child(
                div()
                    .size(px(38.))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(if missed {
                        wash(l.p.destructive, 0.12)
                    } else {
                        wash(on, 0.07)
                    })
                    .child(icon(glyph, 18., mark)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        text(
                            title,
                            dt::font::BODY_DESKTOP,
                            20.,
                            if missed { l.p.destructive } else { on },
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(text(detail, dt::font::CAPTION, 16., ink.quiet(mine))),
            );
        let back = callable.then(|| {
            let label = if video {
                "Call back, starts a video call"
            } else {
                "Call back, starts a voice call"
            };
            div()
                .id(SharedString::from(format!("call-back-{hex}")))
                .role(Role::Button)
                .aria_label(label)
                .focusable()
                .tab_stop(true)
                .focus_visible(move |s| s.shadow(ring(l)))
                .cursor_pointer()
                .on_click(move |_, window, cx| crate::calls::start(chat, video, window, cx))
                .mx(px(4.))
                .mb(px(4.))
                .h(px(32.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap_2()
                .rounded(px(l.r.control))
                .hover(move |s| s.bg(wash(on, 0.08)))
                .child(icon(Icon::Phone, 16., on))
                .child(text("Call back", dt::font::SMALL, 18., on).font_weight(FontWeight::MEDIUM))
        });
        div()
            .flex()
            .py(px(6.))
            .when(mine, |el| el.child(div().flex_1()))
            .child(
                div()
                    .w(px(250.))
                    .max_w_full()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .rounded(px(l.r.bubble))
                    .bg(c(plate))
                    .child(summary)
                    .children(back),
            )
            .into_any_element()
    }

    /// The bubble with three dots at the end while someone is typing.
    fn typing_row(&self, ink: Ink, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let reduced = !self.model.read(cx).settings.animations;
        let label = SharedString::from(self.typing_said(cx));
        let dot = |i: usize| {
            let dot = div().size(px(7.)).rounded_full().bg(c(ink.quiet(false)));
            if reduced {
                return dot.into_any_element();
            }
            dot.with_animation(
                ("typing-dot", i),
                Animation::new(Duration::from_millis(1200)).repeat(),
                move |dot, t| {
                    // Each dot brightens a third of a turn after the one before it.
                    let phase = (t - i as f32 / 3.).rem_euclid(1.);
                    let lift = (1. - (phase * 2. - 1.).abs()).clamp(0., 1.);
                    dot.opacity(0.35 + 0.65 * lift)
                },
            )
            .into_any_element()
        };
        let bubble = div()
            .id("typing")
            .spoken(label)
            .h(px(36.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded(px(l.r.bubble))
            .bg(c(ink.inc))
            .children((0..3).map(dot));
        if !self.is_group(cx) || self.typing.is_empty() {
            return div().flex().pt(px(10.)).child(bubble).into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .pt(px(10.))
            .child(self.typing_names(ink, l, cx))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(8.))
                    .child(self.typing_faces(ink, l, cx))
                    .child(bubble),
            )
            .into_any_element()
    }

    /// Who is typing, in words.
    pub(super) fn typing_words(&self, cx: &Context<Self>) -> String {
        if !self.is_group(cx) {
            return "typing…".to_owned();
        }
        self.group_typing_words(cx)
    }

    /// Who is typing, said alone: "Mara is typing…".
    fn typing_said(&self, cx: &Context<Self>) -> String {
        if self.is_group(cx) {
            return self.group_typing_words(cx);
        }
        let name = self.author_name(self.chat, cx);
        format!("{} is typing…", super::parts::first_name(&name))
    }

    fn group_typing_words(&self, cx: &Context<Self>) -> String {
        let names: Vec<String> = self
            .typing
            .iter()
            .map(|(who, _)| self.author_name(*who, cx))
            .collect();
        crate::chats::typing_words(&names)
    }

    /// In a group, who is typing sits where their next message will: up to three avatars,
    /// overlapping, the first to start in front and each ringed in the canvas, then "+N".
    fn typing_faces(&self, ink: Ink, l: Look, cx: &mut Context<Self>) -> Div {
        const FACE: f32 = 28.;
        const OVERLAP: f32 = 10.;
        let shown: Vec<[u8; 16]> = self.typing.iter().take(3).map(|(who, _)| *who).collect();
        let more = self.typing.len().saturating_sub(shown.len());
        let ring = |el: Div| {
            el.flex_none()
                .rounded_full()
                .border_2()
                .border_color(c(ink.canvas))
        };
        let mut row = div().flex().flex_none().items_end();
        for (i, who) in shown.iter().enumerate() {
            let name = self.author_name(*who, cx);
            let face = ring(div().child(avatar(*who, &name, FACE, l, cx)));
            row = row.child(if i == 0 { face } else { face.ml(px(-OVERLAP)) });
        }
        if more > 0 {
            row = row.child(
                ring(
                    div()
                        .ml(px(-OVERLAP))
                        .size(px(FACE + 4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(c(ink.inc)),
                )
                .child(
                    text(format!("+{more}"), dt::font::CAPTION, 16., ink.on_inc)
                        .font_weight(FontWeight::SEMIBOLD),
                ),
            );
        }
        row
    }

    /// Over the bubble: one typist's name in their colour, as their message will show it, or
    /// several names, quietly.
    fn typing_names(&self, ink: Ink, l: Look, cx: &Context<Self>) -> Div {
        // The faces' width (each 32 with its ring, 22 apart) and the gap to the bubble.
        let faces = self.typing.len().min(3) + usize::from(self.typing.len() > 3);
        let lead = 32. + 22. * faces.saturating_sub(1) as f32 + 8.;
        let (words, hue) = match self.typing.as_slice() {
            [(one, _)] => (
                self.author_name(*one, cx),
                ink.sender(crate::design::avatar::hue(one, l), l),
            ),
            list => {
                let mut names: Vec<String> = list
                    .iter()
                    .take(3)
                    .map(|(who, _)| crate::chats::first_name(&self.author_name(*who, cx)))
                    .collect();
                if list.len() > 3 {
                    names.push(format!("+{}", list.len() - 3));
                }
                (names.join(", "), ink.meta)
            }
        };
        text(words, dt::font::CAPTION, 16., hue)
            .font_weight(FontWeight::SEMIBOLD)
            .pl(px(lead + 12.))
            .pb(px(2.))
            .truncate()
    }

    /// What a screen reader says for a message.
    fn spoken(&self, m: &MessageItem, author: &str, receipt: bool, cx: &Context<Self>) -> String {
        let words = match &m.body {
            MessageBody::Deleted if m.mine => "You deleted this message".to_owned(),
            MessageBody::Deleted => "This message was deleted".to_owned(),
            MessageBody::Text { text, .. } => words::plain(text),
            other => preview(other),
        };
        let mut spoken = format!("{author}, {}: ", time_label(m.sent_ms, false));
        if let Some(quote) = &m.reply_to {
            spoken.push_str(&format!(
                "replying to {}, ",
                self.author_name(quote.author, cx)
            ));
        }
        if m.forwarded {
            spoken.push_str("forwarded, ");
        }
        spoken.push_str(&words);
        if m.edited {
            spoken.push_str(", edited");
        }
        if m.starred {
            spoken.push_str(", starred");
        }
        if m.pinned {
            spoken.push_str(", pinned");
        }
        if !m.reactions.is_empty() {
            let all: Vec<String> = m
                .reactions
                .iter()
                .map(|r| {
                    if r.by.len() > 1 {
                        format!("{} {}", r.emoji, r.by.len())
                    } else {
                        r.emoji.clone()
                    }
                })
                .collect();
            spoken.push_str(&format!(", reactions: {}", all.join(" ")));
        }
        if m.mine && (receipt || m.status == Status::Failed) {
            spoken.push_str(", ");
            spoken.push_str(&self.status_line(m, cx).to_lowercase());
        }
        spoken
    }

    /// The spoken words for this account's latest message: its status, or in a group how many
    /// have read it.
    fn status_line(&self, m: &MessageItem, cx: &Context<Self>) -> String {
        if self.is_group(cx)
            && m.status != Status::Failed
            && m.status != Status::Sending
            && let Some((target, readers)) = self.read_by
            && target == name(m)
            && readers > 0
        {
            return format!("Read by {readers}");
        }
        status_words(m.status).to_owned()
    }

    /// A message's row: its bubble on its side, in its run.
    #[expect(clippy::too_many_lines, reason = "one row, read top to bottom")]
    fn message(
        &mut self,
        line: &Line,
        gutter: f32,
        ink: Ink,
        l: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let m = &line.item;
        let target = name(m);
        let mine = m.mine;
        let group = self.is_group(cx);
        let channel = self
            .chat_item(cx)
            .is_some_and(|c| c.kind == ChatKind::Channel);
        let author = self.author_name(m.author, cx);
        let chosen = self.selected.contains(&target);
        let selecting = self.selecting;
        let flashed = self.flashed.is_some_and(|(n, _)| n == target);
        let deleted = matches!(m.body, MessageBody::Deleted);
        let hex = nav::hex(&m.id);
        let focus = self
            .message_focus
            .entry(target)
            .or_insert_with(|| cx.focus_handle())
            .clone();
        let current = self.current.or_else(|| self.items.last().map(name)) == Some(target);
        let spoken = self.spoken(m, &author, line.receipt, cx);
        let (plate, on) = (ink.plate(mine), ink.text(mine));
        let quiet = ink.quiet(mine);

        // What the bubble holds.
        let rich = if deleted {
            None
        } else {
            crate::rich::body(self.chat, m, &self.items, window, cx)
        };
        let is_rich = rich.is_some();
        let marks = (!deleted && (m.edited || m.starred || m.pinned)).then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .h(px(20.))
                .when(m.pinned, |el| el.child(icon(Icon::Pin, 11., quiet)))
                .when(m.starred, |el| el.child(icon(Icon::Star, 11., quiet)))
                .when(m.edited, |el| el.child(text("Edited", 11., 14., quiet)))
        });
        let content: AnyElement = match rich {
            Some(rich) => rich,
            None => match &m.body {
                MessageBody::Deleted => div()
                    .text_size(px(dt::font::BODY_DESKTOP))
                    .line_height(px(20.))
                    .italic()
                    .text_color(c(quiet))
                    .child(if mine {
                        "You deleted this message"
                    } else {
                        "This message was deleted"
                    })
                    .into_any_element(),
                MessageBody::Text { text, link, .. }
                    if link.is_none()
                        && let Some(moving) =
                            crate::rich::animated_emoji(text, m.id, m.sent_ms, on, window, cx) =>
                {
                    moving
                }
                MessageBody::Text { text, link, .. } => {
                    let (size, height) =
                        words::big_emoji(text).unwrap_or((dt::font::BODY_DESKTOP, 20.));
                    let key = SharedString::from(format!("words-{hex}"));
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(words_in(key, text, on, size, height))
                        .children(
                            link.as_ref()
                                .map(|card| link_card(&hex, card, ink, mine, l)),
                        )
                        .into_any_element()
                }
                other => words_in(
                    SharedString::from(format!("words-{hex}")),
                    &preview(other),
                    on,
                    dt::font::BODY_DESKTOP,
                    20.,
                ),
            },
        };
        let forwarded = (m.forwarded && !deleted).then(|| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(icon(Icon::Forward, 12., quiet))
                .child(text("Forwarded", 11., 14., quiet).italic())
        });
        let quote = m.reply_to.as_ref().filter(|_| !deleted).map(|quote| {
            if quote.story {
                let post = (quote.author, quote.id);
                let small = quote
                    .live
                    .then(|| crate::you::stories::preview::thumbnail(post, cx))
                    .flatten();
                return div()
                    .id(SharedString::from(format!("story-ref-{hex}")))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .items_center()
                            .child(icon(Icon::Reply, 14., quiet))
                            .child(text(quote.text.clone(), dt::font::CAPTION, 18., quiet)),
                    )
                    .children(small.map(|picture| {
                        div()
                            .id(SharedString::from(format!("story-open-{hex}")))
                            .role(Role::Button)
                            .aria_label("Open the story")
                            .cursor_pointer()
                            .on_click(cx.listener(move |_, _, window, cx| {
                                cx.stop_propagation();
                                crate::you::stories::open_on(Some(post), window, cx);
                            }))
                            .child(picture)
                    }));
            }
            let who = self.author_name(quote.author, cx);
            let to = (quote.author, quote.id);
            let label =
                SharedString::from(format!("Replying to {who}: {}", words::plain(&quote.text)));
            div()
                .id(SharedString::from(format!("quote-{hex}")))
                .role(Role::Button)
                .aria_label(label)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.reveal_message(to, cx);
                }))
                .flex()
                .gap_2()
                .p(px(6.))
                .rounded(px(12.))
                .bg(c(ink.wash(mine)))
                .child(div().w(px(3.)).flex_none().rounded_full().bg(c(on)))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            text(who, dt::font::CAPTION, 16., on).font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            text(words::plain(&quote.text), dt::font::SMALL, 18., quiet)
                                .line_clamp(2)
                                .text_ellipsis(),
                        ),
                )
        });

        // The bubble: 20pt corners, joined to its neighbours of the run on the sender's side.
        let round = l.r.bubble;
        let (top, bottom) = (
            if line.first { round } else { JOINED },
            if line.last { round } else { JOINED },
        );
        let sent_at = SharedString::from(format!("{}, {}", day_label(m.sent_ms), clock(m.sent_ms)));
        let mut bubble = div()
            .id(SharedString::from(format!("bubble-{hex}")))
            .min_w(px(44.))
            .max_w_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .bg(c(plate))
            .text_color(c(on))
            .rounded(px(round))
            // No time tip over an open message menu or while selecting.
            .when(self.menu.is_none() && !selecting, |el| {
                el.tooltip(move |_, cx| hint(sent_at.clone(), cx))
            });
        bubble = if mine {
            bubble.rounded_tr(px(top)).rounded_br(px(bottom))
        } else {
            bubble.rounded_tl(px(top)).rounded_bl(px(bottom))
        };
        // A sticker, and a photo, video or album with nothing beside it (no caption, quote,
        // "Forwarded" or marks), shows as the picture alone: no plate around it.
        // A message of one to three emoji has no plate either.
        let big = !deleted
            && matches!(&m.body, MessageBody::Text { text, link: None, .. } if words::big_emoji(text).is_some());
        let bare = (is_rich || big)
            && marks.is_none()
            && forwarded.is_none()
            && quote.is_none()
            && match &m.body {
                MessageBody::Sticker { .. } => true,
                MessageBody::Text { .. } => big,
                MessageBody::Image { caption, .. } | MessageBody::Video { caption, .. } => {
                    caption.trim().is_empty()
                }
                _ => false,
            };
        bubble = if bare {
            let sticker = matches!(
                m.body,
                MessageBody::Sticker { .. } | MessageBody::Text { .. }
            );
            bubble
                .bg(gpui_kit::transparent_black())
                .rounded(px(16.))
                .when(!sticker, |el| {
                    el.overflow_hidden()
                        .border_1()
                        .border_color(c(l.p.border.opacity(0.5)))
                })
        } else if is_rich {
            bubble.p(px(4.))
        } else {
            bubble.px(px(12.)).py(px(8.))
        };
        let center_short_text = marks.is_none()
            && quote.is_none()
            && !m.forwarded
            && matches!(&m.body, MessageBody::Text { link: None, .. });
        bubble = bubble.children(forwarded).children(quote);
        bubble = if is_rich {
            bubble
                .child(content)
                .children(marks.map(|marks| div().flex().justify_end().px(px(8.)).child(marks)))
        } else {
            // The marks sit beside the last words where they fit, else under them.
            bubble.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .map(|row| {
                        if center_short_text {
                            row.justify_center()
                        } else {
                            row.justify_end()
                        }
                    })
                    .gap_x(px(8.))
                    .child(div().min_w_0().child(content))
                    .children(marks),
            )
        };

        // Around the bubble: the "Message actions" button on hover, the chips on its edge.
        let actions = (!selecting && !deleted && self.hovered == Some(m.id))
            .then(|| self.hover_bar(m, mine, l, cx));
        // The chips' hints name who reacted.
        for who in m.reactions.iter().flat_map(|r| r.by.iter()) {
            self.learn_name(*who, cx);
        }
        let chips =
            (!m.reactions.is_empty() && !deleted).then(|| self.chips(m, &hex, ink, l, window, cx));
        let status = (line.receipt && !deleted).then(|| self.status(m, &hex, ink, l, cx));
        let sender = (group && !mine && !channel && line.first).then(|| {
            let hue = ink.sender(crate::design::avatar::hue(&m.author, l), l);
            text(author.clone(), dt::font::CAPTION, 16., hue)
                .font_weight(FontWeight::SEMIBOLD)
                .pl(px(12.))
                .pb(px(2.))
                .truncate()
        });
        let stack = div()
            .max_w(relative(0.72))
            .min_w_0()
            .flex()
            .flex_col()
            .when(mine, |el| el.items_end())
            .when(!mine, |el| el.items_start())
            .children(sender)
            .child(
                div()
                    .relative()
                    .max_w_full()
                    .child(bubble)
                    .children(actions),
            )
            .children(chips)
            .children(status);

        let stack = if let Some(motion) = self.send_motion.as_ref().filter(|f| {
            f.key == target
                && !cx.reduce_motion()
                && self.model.read(cx).settings.animations
                && !deleted
                && !selecting
        }) {
            motion.draw(stack, window)
        } else {
            stack.into_any_element()
        };

        let face = (group && !mine && !channel).then(|| {
            if line.last {
                avatar(m.author, &author, 28., l, cx)
            } else {
                div().size(px(28.)).flex_none()
            }
        });
        let (outer, column) = column(gutter);
        let mut outer: Stateful<Div> = outer
            .id(SharedString::from(format!("message-{hex}")))
            .group("message")
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let id = target.1;
                if *hovered {
                    if this.hovered.is_none() {
                        // The bar's extra reactions follow what was sent or reacted lately.
                        crate::rich::refresh_emoji(cx);
                    }
                    this.hovered = Some(id);
                } else if this.hovered == Some(id) {
                    this.hovered = None;
                }
                cx.notify();
            }))
            .role(Role::ListItem)
            .aria_label(SharedString::from(spoken))
            .track_focus(&focus)
            .tab_stop(current)
            .focus_visible(move |s| s.bg(wash(l.p.foreground, 0.06)))
            .pt(px(if line.first { 10. } else { 2. }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                this.message_key(target, event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if !this.selecting {
                        this.open_menu(target, event.position, window, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if this.selecting {
                    if !event.is_keyboard() {
                        this.toggle_selected(target, cx);
                    }
                } else if event.click_count() == 2 {
                    this.start_reply(target, window, cx);
                }
            }));
        if selecting {
            outer = outer.aria_selected(chosen).cursor_pointer();
        }
        if chosen {
            outer = outer.bg(wash(l.p.primary, 0.10));
        } else if flashed {
            outer = outer.bg(wash(l.p.primary, 0.16));
        }
        outer
            .child(
                column
                    .flex()
                    .items_end()
                    .gap_2()
                    .children(selecting.then(|| div().self_center().child(self_check(chosen, l))))
                    .when(mine, |el| el.child(div().flex_1()))
                    .children(face)
                    .child(stack),
            )
            .into_any_element()
    }

    /// The reaction chips on a bubble's lower edge: pressing one adds or takes back this
    /// account's reaction.
    fn chips(
        &self,
        m: &MessageItem,
        hex: &str,
        ink: Ink,
        l: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let target = name(m);
        let me = self.model.read(cx).me();
        div()
            .relative()
            .mt(px(-8.))
            .px(px(8.))
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .children(m.reactions.iter().enumerate().map(|(i, reaction)| {
                let count = reaction.by.len();
                let theirs = reaction.mine;
                let label = super::reactions::chip_label(
                    &super::reactions::reaction_name(reaction),
                    count,
                    theirs,
                );
                // Who, as the hint says it: "You" first, then the newest (the core's order).
                let names: Vec<String> = me
                    .filter(|me| reaction.by.contains(me))
                    .into_iter()
                    .chain(
                        m.reacted
                            .iter()
                            .copied()
                            .filter(|w| Some(*w) != me && reaction.by.contains(w)),
                    )
                    .map(|who| self.author_name(who, cx))
                    .collect();
                let who = super::reactions::who_reacted(&names);
                let kind = super::reactions::Kind::of(reaction);
                let face = match reaction.by.as_slice() {
                    [id] if self
                        .chat_item(cx)
                        .is_some_and(|c| c.kind == ChatKind::Group) =>
                    {
                        Some(avatar(*id, &self.author_name(*id, cx), 16., l, cx))
                    }
                    _ => None,
                };
                let mut lift = 0.;
                if let Some((id, which, start)) = &self.reaction_motion
                    && *id == target
                    && which == &kind
                    && !cx.reduce_motion()
                    && self.model.read(cx).settings.animations
                {
                    let progress = start.elapsed().as_secs_f32() / 0.38;
                    if progress < 1. {
                        window.request_animation_frame();
                        lift =
                            8. * (progress * std::f32::consts::TAU).sin() * (1. - progress).powi(2);
                    }
                }
                // An emoticon draws its picture; its shortcode until it comes.
                let picture = reaction
                    .picture
                    .and_then(|sha| crate::rich::reaction_picture(sha, CHIP_PICTURE, cx));
                let key = format!("chip-{hex}-{i}");
                let corner = std::rc::Rc::clone(&self.chip_at);
                let kept = key.clone();
                let here = gpui_kit::canvas(
                    move |bounds, _, _| {
                        let mut at = corner.borrow_mut();
                        if at.len() > CHIPS_KEPT && !at.contains_key(&kept) {
                            at.clear();
                        }
                        at.insert(kept.clone(), bounds.bottom_left());
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0();
                let opened = key.clone();
                div()
                    .id(SharedString::from(key))
                    .role(Role::Button)
                    .aria_label(SharedString::from(label))
                    .cursor_pointer()
                    .relative()
                    .bottom(px(lift))
                    .tooltip(move |_, cx| hint(who.clone(), cx))
                    .tooltip_show_delay(super::reactions::WHO_DELAY)
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        let at = this.chip_corner(&opened, event.position());
                        this.open_reactions(target, kind.clone(), at, window, cx);
                    }))
                    .child(here)
                    .h(px(24.))
                    .px(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .rounded_full()
                    .map(|el| ink.chip_ring(el))
                    .bg(c(ink.chip(theirs, l)))
                    .child(picture.unwrap_or_else(|| {
                        div()
                            .text_size(px(13.))
                            .line_height(px(16.))
                            .child(SharedString::from(reaction.emoji.clone()))
                            .into_any_element()
                    }))
                    .children(face)
                    .when(count > 1, |el| {
                        el.child(
                            text(
                                count.to_string(),
                                11.,
                                14.,
                                if theirs {
                                    l.p.accent_foreground
                                } else {
                                    l.p.muted_foreground
                                },
                            )
                            .font_weight(FontWeight::SEMIBOLD),
                        )
                    })
            }))
    }

    /// The line under this account's latest message: the mobile receipt, or
    /// "Not sent" with Retry.
    fn status(&self, m: &MessageItem, hex: &str, ink: Ink, l: Look, cx: &mut Context<Self>) -> Div {
        let row = div()
            .flex()
            .items_center()
            .gap_1()
            .h(px(18.))
            .pt(px(2.))
            .pr(px(4.));
        if let Some(mark) = receipt_mark(m.status, ink, l) {
            return row.child(mark);
        }
        let message = m.clone();
        row.child(text(status_words(m.status), 11., 14., l.p.destructive))
            .child(text("·", 11., 14., l.p.destructive))
            .child(
                div()
                    .id(SharedString::from(format!("retry-{hex}")))
                    .role(Role::Button)
                    .aria_label("Retry")
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .cursor_pointer()
                    .rounded(px(l.r.small))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.retry(&message, cx);
                    }))
                    .child(
                        text("Retry", 11., 14., l.p.destructive).font_weight(FontWeight::SEMIBOLD),
                    ),
            )
    }

    /// Sends a message that wasn't sent once more: its words again (the copy that failed is
    /// removed), or its files from where their upload stopped.
    fn retry(&mut self, m: &MessageItem, cx: &mut Context<Self>) {
        let chat = self.chat;
        let (author, id) = name(m);
        if let MessageBody::Text { text, .. } = &m.body {
            let text = text.clone();
            let reply = m.reply_to.as_ref().map(|q| (q.author, q.id));
            attempt(cx, "Couldn't send the message", move |core| async move {
                core.send_text(chat, text, reply).await?;
                core.delete_for_me(author, id).await
            });
        } else {
            attempt(cx, "Couldn't send the message", move |core| async move {
                core.resume_uploads().await
            });
        }
    }

    /// A key on a message that has the keyboard: the arrows walk the list, Enter or Space
    /// opens its menu (or, while selecting, selects it).
    fn message_key(
        &mut self,
        target: Name,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if mods.control || mods.alt || mods.platform {
            return;
        }
        let Some(row) = self.keys.iter().position(|k| *k == Key::Message(target)) else {
            return;
        };
        match key {
            "up" | "down" => {
                let next = if key == "up" {
                    self.keys.get(..row).and_then(|before| {
                        before.iter().rev().find_map(|k| match k {
                            Key::Message(n) => Some(*n),
                            _ => None,
                        })
                    })
                } else {
                    self.keys.get(row + 1..).and_then(|after| {
                        after.iter().find_map(|k| match k {
                            Key::Message(n) => Some(*n),
                            _ => None,
                        })
                    })
                };
                if let Some(next) = next {
                    self.current = Some(next);
                    if let Some(at) = self.keys.iter().position(|k| *k == Key::Message(next)) {
                        self.list.scroll_to_reveal_item(at);
                    }
                    let focus = self
                        .message_focus
                        .entry(next)
                        .or_insert_with(|| cx.focus_handle())
                        .clone();
                    window.focus(&focus, cx);
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "enter" | "space" => {
                if self.selecting {
                    self.toggle_selected(target, cx);
                } else {
                    let at = self
                        .list
                        .bounds_for_item(row)
                        .map_or_else(|| window.mouse_position(), |b| b.center());
                    self.open_menu(target, at, window, cx);
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }
}

/// A centred line between messages: a glyph and a few words.
fn notice_line(id: (&'static str, usize), glyph: Icon, words: String, ink: Ink) -> Div {
    let words = SharedString::from(words);
    div().flex().justify_center().py(px(6.)).child(
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(14.))
            .px(px(10.))
            .py(px(5.))
            .bg(c(ink.inc))
            .child(icon(glyph, 13., ink.on_inc))
            .child(
                div()
                    .id(id)
                    .spoken(words.clone())
                    .text_size(px(dt::font::CAPTION))
                    .line_height(px(16.))
                    .text_color(c(ink.on_inc))
                    .child(words),
            ),
    )
}

/// A text message's words; a Songbird link in them opens in the app.
fn words_in(key: SharedString, words: &str, on: dt::Rgba, size: f32, height: f32) -> AnyElement {
    words::rich(key, words, on, size, height)
}

/// A link's card under the words that hold it: its title, a line about it and where it goes.
fn link_card(hex: &str, card: &LinkCard, ink: Ink, mine: bool, l: Look) -> Stateful<Div> {
    let url = card.url.clone();
    let host = card
        .url
        .split("://")
        .nth(1)
        .unwrap_or(&card.url)
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned();
    let title = if card.title.is_empty() {
        host.clone()
    } else {
        card.title.clone()
    };
    div()
        .id(SharedString::from(format!("link-{hex}")))
        .role(Role::Link)
        .aria_label(SharedString::from(format!("{title}, {host}")))
        .focusable()
        .tab_stop(true)
        .focus_visible(move |s| s.shadow(ring(l)))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            super::links::open(&url, window, cx);
        })
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(8.))
        .rounded(px(12.))
        .bg(c(ink.wash(mine)))
        .child(
            text(title, dt::font::SMALL, 18., ink.text(mine))
                .font_weight(FontWeight::SEMIBOLD)
                .line_clamp(2),
        )
        .when(!card.description.is_empty(), |el| {
            el.child(
                text(
                    card.description.clone(),
                    dt::font::CAPTION,
                    16.,
                    ink.quiet(mine),
                )
                .line_clamp(2),
            )
        })
        .child(text(host, 11., 14., ink.quiet(mine)))
}

/// The selection circle at the start of a row while messages are being selected.
fn self_check(chosen: bool, l: Look) -> Div {
    let mark = div()
        .size(px(22.))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center();
    if chosen {
        mark.bg(c(l.p.primary))
            .child(icon(Icon::Check, 14., l.p.primary_foreground))
    } else {
        mark.border_2().border_color(c(l.p.muted_foreground))
    }
}

/// What a call card says: "Missed video call" and "Tap to call back", "Outgoing voice call"
/// and its length, "Incoming video call" and "Declined".
fn call_words(call: &CallRecord) -> (String, String) {
    let media = if call.video { "video" } else { "voice" };
    let title = match call.direction {
        CallDirection::Missed => format!("Missed {media} call"),
        CallDirection::Failed if call.video => "Video call".to_owned(),
        CallDirection::Failed => "Voice call".to_owned(),
        CallDirection::Outgoing => format!("Outgoing {media} call"),
        CallDirection::Incoming => format!("Incoming {media} call"),
    };
    // Answered on, or moved to, another of this account's devices: named.
    let device = call.elsewhere.as_deref().map(|name| {
        if name.is_empty() {
            "another device"
        } else {
            name
        }
    });
    let detail = match (call.direction, device) {
        (CallDirection::Incoming, Some(device)) if call.secs == 0 => {
            format!("Answered on {device}")
        }
        (CallDirection::Incoming | CallDirection::Outgoing, Some(device)) => {
            format!("On {device} · {}", crate::calls::length(call.secs))
        }
        _ => String::new(),
    };
    if !detail.is_empty() {
        return (title, detail);
    }
    let detail = match call.direction {
        CallDirection::Missed => "Tap to call back".to_owned(),
        CallDirection::Failed => "Couldn't connect".to_owned(),
        CallDirection::Incoming if call.secs == 0 => "Declined".to_owned(),
        CallDirection::Outgoing if call.secs == 0 => "No answer".to_owned(),
        CallDirection::Incoming | CallDirection::Outgoing => crate::calls::length(call.secs),
    };
    (title, detail)
}

// One clock for the active send. GPUI can rebuild the row on each receipt, so the
// clock belongs to the conversation and the final row keeps its normal list height.
type BubbleBounds = gpui_kit::Bounds<gpui_kit::Pixels>;

pub(super) struct SendMotion {
    key: Name,
    start: std::time::Instant,
    field: BubbleBounds,
    destination: std::rc::Rc<std::cell::Cell<Option<BubbleBounds>>>,
    text: bool,
}

impl SendMotion {
    pub(super) fn new(m: &MessageItem, field: BubbleBounds) -> Self {
        Self {
            key: name(m),
            start: std::time::Instant::now(),
            field,
            destination: Default::default(),
            text: matches!(m.body, MessageBody::Text { .. }),
        }
    }

    fn draw(&self, stack: Div, window: &mut Window) -> AnyElement {
        let duration = if self.text { 0.32 } else { 0.36 };
        let t = self.start.elapsed().as_secs_f32() / duration;
        if t >= 1. || self.field.size.width <= px(0.) {
            return stack.into_any_element();
        }
        window.request_animation_frame();
        let Some(end) = self.destination.get() else {
            let destination = self.destination.clone();
            return stack
                .on_children_prepainted(move |children, _, _| {
                    destination.set(children.first().copied());
                })
                .opacity(0.)
                .into_any_element();
        };
        let (x, y, opacity) = send_pose(t);
        let dx = if self.text {
            self.field.left() - end.left() - px(12.)
        } else {
            self.field.right() - end.right() + px(36.)
        };
        // The list clips below the composer. Let large cards clear its edge quickly.
        let dy = (self.field.center().y - end.center().y).clamp(px(0.), px(88.));
        stack
            .relative()
            .left(dx * x)
            .top(dy * y)
            .opacity(opacity)
            .into_any_element()
    }
}

fn send_pose(progress: f32) -> (f32, f32, f32) {
    let t = progress.clamp(0., 1.);
    let remaining = (1. - t).powi(3);
    (remaining, remaining * (1. - t), (t * 5.).min(1.))
}

#[cfg(test)]
mod send_motion_tests {
    use super::send_pose;
    #[test]
    fn handoff_settles_without_overshoot() {
        let mut previous = send_pose(0.);
        assert_eq!(previous, (1., 1., 0.));
        for step in 1_u16..=100 {
            let pose = send_pose(f32::from(step) / 100.);
            assert!(pose.0 <= previous.0 && pose.1 <= previous.1 && pose.2 >= previous.2);
            previous = pose;
        }
        assert_eq!(send_pose(1.1), (0., 0., 1.));
    }
}
