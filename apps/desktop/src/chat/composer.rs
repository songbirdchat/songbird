//! Under the messages: the floating composer (attach, the field that grows to six lines,
//! emoji, and Send or the microphone), the reply and edit bar over it, the people a mention
//! can name, and the bars that take the composer's place (a message request, a blocked
//! contact, a group only admins write in, a channel that is followed).

use crate::design::parts::Spoken as _;
use std::time::Duration;

use gpui_kit::component::input::Textarea;
use gpui_kit::{
    AnyElement, App, ClipboardEntry, ClipboardItem, Context, Focusable as _, FontWeight,
    ImageFormat, Role, SharedString, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{
    ChatItem, ChatKind, CoreError, MUTED_ALWAYS, MessageBody, MessageItem, Status, WayBack, preview,
};

use super::ink::Ink;
use super::parts::first_name;
use super::rows::{Name, name};
use super::view::Conversation;
use crate::core::model::{attempt, core, run, send};
use crate::design::time::now_ms;
use crate::design::{
    CONTENT_MAX_W, Icon, Look, avatar, button, c, capsule, icon, icon_btn, popup, ring, text,
    toast, wash,
};
use crate::shell::nav;

/// How long after it was sent a text can still be edited.
pub(super) const EDIT_WINDOW_MS: u64 = 15 * 60 * 1000;
/// How long after the last key the draft is saved.
const DRAFT_AFTER: Duration = Duration::from_millis(1500);
/// How long after the last key the others stop seeing "typing…".
const QUIET_AFTER: Duration = Duration::from_secs(5);
/// How often "started" is said again while the typing goes on: well inside the 15 seconds the
/// others show it for (PROTOCOL §5.7).
const TYPING_AGAIN: Duration = Duration::from_secs(10);
/// How many people a mention offers at once.
const MENTION_ROWS: usize = 5;

/// Images and files pasted into the composer go to the send sheet, as a drop's do, with a
/// look before they go and a caption; text is left to the field. Returns whether it took the
/// paste.
fn pasted(chat: [u8; 16], item: &ClipboardItem, window: &mut Window, cx: &mut App) -> bool {
    let mut images: Vec<(&'static str, &[u8])> = Vec::new();
    let mut paths = Vec::new();
    for entry in item.entries() {
        match entry {
            ClipboardEntry::Image(image) => {
                let ext = match image.format {
                    ImageFormat::Png => "png",
                    ImageFormat::Jpeg => "jpg",
                    ImageFormat::Webp => "webp",
                    ImageFormat::Gif => "gif",
                    ImageFormat::Bmp => "bmp",
                    ImageFormat::Tiff => "tiff",
                    // Not photos the send sheet can make ready.
                    ImageFormat::Svg | ImageFormat::Ico | ImageFormat::Pnm => continue,
                };
                images.push((ext, &image.bytes));
            }
            ClipboardEntry::ExternalPaths(copied) => paths.extend(copied.paths().iter().cloned()),
            ClipboardEntry::String(_) => {}
        }
    }
    paths.extend(crate::rich::write_pasted(&images));
    if paths.is_empty() {
        return false;
    }
    crate::rich::send_files(chat, paths, window, cx);
    true
}

/// Whether `message` is one this account can still edit.
pub(super) fn editable(message: &MessageItem) -> bool {
    message.mine
        && matches!(message.body, MessageBody::Text { .. })
        && message.status != Status::Failed
        && now_ms().saturating_sub(message.sent_ms) < EDIT_WINDOW_MS
}

/// Only the last submission may replace the empty field on rejection.
/// Pressing Enter can emit an extra Change when the field is cleared.
#[derive(Default)]
pub(super) struct PendingSend(Option<u64>);

impl PendingSend {
    fn changed(&mut self, text: &str) -> bool {
        if self.0.is_some() && text.is_empty() {
            return false;
        }
        self.0 = None;
        true
    }

    fn finish(&mut self, turn: u64) -> bool {
        self.0.take_if(|pending| *pending == turn).is_some()
    }
}

/// The composer and the saved draft. A draft can arrive after the chat is open (the core writes
/// one when asking to be added again), so the composer takes it until the person types. A
/// composer nobody typed in is never saved: that would erase the draft it didn't show.
#[derive(Default)]
pub(super) struct DraftField {
    given: String,
    touched: bool,
}

impl DraftField {
    pub(super) fn new(given: String) -> Self {
        Self {
            given,
            touched: false,
        }
    }

    /// The composer holds `text`: other words than the draft's are the person's.
    /// Says whether they wrote in it.
    pub(super) fn holds(&mut self, text: &str) -> bool {
        self.touched |= text != self.given;
        self.touched
    }

    /// The words to show for the draft there is now, unless the person wrote their own.
    pub(super) fn arrives(&mut self, draft: &str) -> Option<String> {
        if self.touched || draft == self.given {
            return None;
        }
        draft.clone_into(&mut self.given);
        Some(self.given.clone())
    }
}

impl Conversation {
    /// Puts a draft written while the chat is open in the composer.
    pub(super) fn take_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let written = self.written(cx);
        self.drafted.holds(&written);
        let draft = self.item.as_ref().map_or("", |c| c.draft.as_str());
        if let Some(words) = self.drafted.arrives(draft) {
            // Without taking the focus: the person may be in the search box or a menu.
            let end = words.len();
            self.composer.update(cx, |state, cx| {
                state.set_value(words, window, cx);
                state.set_selected_range(end..end, cx);
            });
        }
    }

    /// What is written in the composer.
    fn written(&self, cx: &Context<Self>) -> String {
        self.composer.read(cx).value().to_string()
    }

    /// Something was typed: the others see "typing…" (where the setting allows), the draft is
    /// saved once the keys rest, and a mention's choices follow what is written.
    pub(super) fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.written(cx);
        if !self.pending_send.changed(&text) {
            return;
        }
        self.written_turn += 1;
        let turn = self.written_turn;
        let chat = self.chat;
        // A draft put in the composer is neither typing nor new words to save.
        if self.drafted.holds(&text) && self.editing.is_none() {
            if text.trim().is_empty() {
                self.stop_typing(cx);
            } else if self.can_send(cx) {
                let stale = self
                    .typing_said
                    .is_none_or(|at| at.elapsed() >= TYPING_AGAIN);
                if !self.typing_sent || stale {
                    self.typing_sent = true;
                    self.typing_said = Some(std::time::Instant::now());
                    attempt(cx, "Couldn't reach the chat", move |core| async move {
                        core.typing(chat, true).await
                    });
                }
                self.later(QUIET_AFTER, cx, move |this, cx| {
                    if this.written_turn == turn {
                        this.stop_typing(cx);
                    }
                });
            }
            self.later(DRAFT_AFTER, cx, move |this, cx| {
                if this.written_turn == turn && this.editing.is_none() {
                    let draft = this.written(cx);
                    attempt(cx, "Couldn't save the draft", move |core| async move {
                        core.set_draft(chat, draft).await
                    });
                }
            });
        }
        self.follow_words(window, cx);
        self.follow_mention(window, cx);
        cx.notify();
    }

    fn stop_typing(&mut self, cx: &mut Context<Self>) {
        if self.typing_sent {
            self.typing_sent = false;
            self.typing_said = None;
            let chat = self.chat;
            attempt(cx, "Couldn't reach the chat", move |core| async move {
                core.typing(chat, false).await
            });
        }
    }

    /// The emoji picker, on every system; on macOS it links to the Character Viewer.
    fn emoji_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::rich::emoji_sheet(self.chat, window, cx);
    }

    /// Puts `text` where the caret is (an emoji from the emoji sheet).
    pub(super) fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.composer.update(cx, |state, cx| {
            state.insert(text, window, cx);
            state.focus(window, cx);
        });
        self.typed(window, cx);
    }

    /// Replaces what is written.
    fn write(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        let end = text.len();
        self.composer.update(cx, |state, cx| {
            state.set_value(text, window, cx);
            state.set_selected_range(end..end, cx);
            state.focus(window, cx);
        });
        self.mention = None;
        self.suggest = None;
        self.converted = None;
        if self.written(cx).is_empty() {
            self.emoticons.clear();
        }
    }

    /// Sends what is written, or saves the edit.
    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let original = self.written(cx);
        let written = original.trim().to_owned();
        if written.is_empty() || !self.can_send(cx) {
            return;
        }
        if written.chars().count() > songbird_session::MAX_TEXT_CHARS {
            toast::show("That message is too long", cx);
            return;
        }
        let chat = self.chat;
        self.written_turn += 1;
        self.stop_typing(cx);
        if let Some(editing) = self.editing.take() {
            let was = match &editing.body {
                MessageBody::Text { text, .. } => text.clone(),
                _ => String::new(),
            };
            let aside = std::mem::take(&mut self.set_aside);
            self.write(&aside, window, cx);
            if written != was {
                let target = name(&editing);
                self.act(
                    Some(target),
                    "Couldn't edit the message",
                    cx,
                    move |core| async move { core.edit(chat, target.1, written).await },
                );
            }
        } else {
            let reply = self.reply.take();
            let target = reply.as_ref().map(name);
            self.text_submitted_ms = crate::design::time::now_ms();
            let (text, put) = self
                .with_emoticons(&written)
                .unwrap_or((written, Vec::new()));
            let emoticons = std::mem::take(&mut self.emoticons);
            let submitted = self.written_turn;
            self.pending_send = PendingSend(Some(submitted));
            self.write("", window, cx);
            self.unread = None;
            let core = core(cx);
            let task = core.clone().spawn(async move {
                let pictures = super::suggest::pictures(&core, put).await?;
                core.send_text_with_pictures(chat, text, pictures, target)
                    .await
            });
            cx.spawn_in(window, async move |this, cx| {
                let Ok(answer) = task.await else {
                    return;
                };
                let _gone = this.update_in(cx, |this, window, cx| {
                    // A preview fetch or an inline attachment can take longer
                    // than the next draft's save. Never clear or replace it.
                    let untouched = this.pending_send.finish(submitted)
                        && this.editing.is_none()
                        && this.composer.read(cx).value().is_empty();
                    match answer {
                        Ok(_) => {
                            if untouched {
                                attempt(cx, "Couldn't clear the draft", move |core| async move {
                                    core.set_draft(chat, String::new()).await
                                });
                            }
                            if this.paged {
                                this.read_latest(cx);
                            }
                        }
                        Err(e) => {
                            if untouched && this.reply.is_none() {
                                this.reply = reply;
                                this.emoticons = emoticons;
                                this.composer.update(cx, |state, cx| {
                                    let end = original.len();
                                    state.set_value(original.clone(), window, cx);
                                    state.set_selected_range(end..end, cx);
                                });
                                attempt(cx, "Couldn't save the draft", move |core| async move {
                                    core.set_draft(chat, original).await
                                });
                            }
                            match e {
                                CoreError::Refused(why) => toast::show(why, cx),
                                _ => toast::show("Couldn't send the message", cx),
                            }
                            cx.notify();
                        }
                    }
                });
            })
            .detach();
            // A new message goes to the end; an edit keeps the reader where they were.
            self.jump_to_latest(cx);
        }
    }

    /// Starts a reply to a message.
    pub(super) fn start_reply(
        &mut self,
        target: Name,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_send(cx) {
            return;
        }
        let Some(message) = self.items.iter().find(|m| name(m) == target).cloned() else {
            return;
        };
        if matches!(message.body, MessageBody::Deleted) {
            return;
        }
        if self.editing.take().is_some() {
            let aside = std::mem::take(&mut self.set_aside);
            self.write(&aside, window, cx);
        }
        self.reply = Some(message);
        self.composer
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// Starts editing one of this account's texts: its words go into the composer, and what
    /// was written there is set aside.
    pub(super) fn start_edit(&mut self, target: Name, window: &mut Window, cx: &mut Context<Self>) {
        let Some(message) = self.items.iter().find(|m| name(m) == target).cloned() else {
            return;
        };
        let MessageBody::Text { text, .. } = &message.body else {
            return;
        };
        if !editable(&message) {
            toast::show(
                "A message can be edited for 15 minutes after it is sent.",
                cx,
            );
            return;
        }
        if self.editing.is_none() {
            self.set_aside = self.written(cx);
        }
        self.stop_typing(cx);
        self.reply = None;
        let text = text.clone();
        self.editing = Some(message);
        self.write(&text, window, cx);
        cx.notify();
    }

    /// Cancels the edit (what was written before comes back) or the reply.
    pub(super) fn cancel_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.take().is_some() {
            let aside = std::mem::take(&mut self.set_aside);
            self.write(&aside, window, cx);
        } else {
            self.reply = None;
        }
        cx.notify();
    }

    /// Up, with nothing written: edits this account's last text. Says whether it did.
    pub(super) fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let in_composer = self.composer.read(cx).focus_handle(cx).is_focused(window);
        if !in_composer || self.editing.is_some() || !self.written(cx).is_empty() {
            return false;
        }
        let Some(last) = self
            .items
            .iter()
            .rev()
            .find(|m| m.mine)
            .filter(|m| editable(m))
            .map(name)
        else {
            return false;
        };
        self.start_edit(last, window, cx);
        true
    }

    // ---------------------------------------------------------------- mentions

    /// The mention being written at the caret, if any: where its `@` is and what follows it.
    fn mention_at_caret(&self, cx: &Context<Self>) -> Option<(usize, String)> {
        let state = self.composer.read(cx);
        let text = state.value().to_string();
        let caret = state.cursor().min(text.len());
        let before = text.get(..caret)?;
        let at = before.rfind('@')?;
        let starts_word = before
            .get(..at)?
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        let query = before.get(at + 1..)?;
        let fits = query
            .chars()
            .all(|ch| ch.is_alphanumeric() || ch == '.' || ch == '_');
        (starts_word && fits).then(|| (at, query.to_lowercase()))
    }

    /// The members a mention can name now: those whose name or username starts with what is
    /// written after the `@` (else holds it), at most five.
    fn mention_choices(&self, cx: &Context<Self>) -> Vec<([u8; 16], String, String)> {
        let Some((_, query)) = self.mention_at_caret(cx) else {
            return Vec::new();
        };
        let Some(group) = &self.group else {
            return Vec::new();
        };
        let mut found: Vec<(u8, [u8; 16], String, String)> = group
            .members
            .iter()
            .filter(|m| !m.me)
            .filter_map(|m| {
                let username = self.usernames.get(&m.account)?.clone();
                let name = if m.name.is_empty() {
                    username.clone()
                } else {
                    m.name.clone()
                };
                let (lower_name, lower_user) = (name.to_lowercase(), username.to_lowercase());
                let rank = if lower_user.starts_with(&query) || lower_name.starts_with(&query) {
                    0
                } else if lower_name.split_whitespace().any(|w| w.starts_with(&query)) {
                    1
                } else if lower_user.contains(&query) || lower_name.contains(&query) {
                    2
                } else {
                    return None;
                };
                Some((rank, m.account, name, username))
            })
            .collect();
        found.sort_by(|a, b| (a.0, &a.2).cmp(&(b.0, &b.2)));
        found
            .into_iter()
            .take(MENTION_ROWS)
            .map(|(_, id, name, user)| (id, name, user))
            .collect()
    }

    /// Opens, keeps or closes the mention's choices as the words change.
    fn follow_mention(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_group(cx) || self.editing.is_some() {
            self.mention = None;
            return;
        }
        match self.mention_at_caret(cx) {
            Some((at, _)) => {
                // A member's username is asked for once; the choices fill in as they land.
                let members: Vec<[u8; 16]> = self
                    .group
                    .as_ref()
                    .map(|g| {
                        g.members
                            .iter()
                            .filter(|m| !m.me)
                            .map(|m| m.account)
                            .collect()
                    })
                    .unwrap_or_default();
                for member in members {
                    if !self.usernames.contains_key(&member) {
                        self.names.remove(&member);
                        self.learn_name(member, cx);
                    }
                }
                let lit = self
                    .mention
                    .filter(|(was, _)| *was == at)
                    .map_or(0, |(_, lit)| lit);
                self.mention = Some((at, lit));
            }
            None => self.mention = None,
        }
    }

    /// A key while a mention's choices show. Says whether it was theirs.
    pub(super) fn mention_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let choices = self.mention_choices(cx);
        let Some((at, lit)) = self.mention else {
            return false;
        };
        if choices.is_empty() {
            return false;
        }
        match key {
            "up" => self.mention = Some((at, (lit + choices.len() - 1) % choices.len())),
            "down" => self.mention = Some((at, (lit + 1) % choices.len())),
            _ => {
                if let Some((_, _, username)) = choices.get(lit.min(choices.len() - 1)) {
                    self.put_mention(&username.clone(), window, cx);
                }
            }
        }
        cx.notify();
        true
    }

    /// Writes `@username ` in place of what was typed of it.
    fn put_mention(&mut self, username: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((at, _)) = self.mention.take() else {
            return;
        };
        let mention = format!("@{username} ");
        self.composer.update(cx, |state, cx| {
            let caret = state.cursor();
            state.set_selected_range(at..caret.max(at), cx);
            state.replace(mention, window, cx);
            state.focus(window, cx);
        });
        self.typed(window, cx);
        self.mention = None;
    }

    fn mention_list(&mut self, l: Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, lit) = self.mention?;
        let choices = self.mention_choices(cx);
        if choices.is_empty() {
            return None;
        }
        let count = choices.len();
        let lit = lit.min(count - 1);
        let rows: Vec<AnyElement> =
            choices
                .into_iter()
                .enumerate()
                .map(|(i, (id, name, username))| {
                    let picked = username.clone();
                    div()
                        .id(("mention", i))
                        .role(Role::ListBoxOption)
                        .aria_label(SharedString::from(format!("Mention {name}, @{username}")))
                        .aria_selected(i == lit)
                        .aria_position_in_set(i + 1)
                        .aria_size_of_set(count)
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.put_mention(&picked, window, cx)
                        }))
                        .h(px(40.))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .rounded(px(l.r.control))
                        .when(i == lit, |el| el.bg(c(l.p.accent)))
                        .hover(move |s| s.bg(c(l.p.accent)))
                        .child(avatar(id, &name, 28., l, cx))
                        .child(text(name, dt::font::BODY_DESKTOP, 20., l.p.foreground).truncate())
                        .child(
                            text(
                                format!("@{username}"),
                                dt::font::SMALL,
                                18.,
                                l.p.muted_foreground,
                            )
                            .truncate(),
                        )
                        .into_any_element()
                })
                .collect();
        Some(
            popup(l, l.r.card)
                .id("mentions")
                .role(Role::ListBox)
                .aria_label("People to mention")
                .p_1()
                .flex()
                .flex_col()
                .children(rows)
                .into_any_element(),
        )
    }

    // ---------------------------------------------------------------- the foot

    /// What sits under the messages.
    pub(super) fn foot(
        &mut self,
        chat: &ChatItem,
        ink: Ink,
        l: Look,
        wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let inset = if wide { 12. } else { 8. };
        let frame = |inner: AnyElement| {
            div()
                .flex()
                .flex_none()
                .justify_center()
                .px(px(inset))
                .pb(px(inset))
                .pt(px(4.))
                .child(
                    div()
                        .w_full()
                        .max_w(px(CONTENT_MAX_W))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(inner),
                )
                .into_any_element()
        };
        if chat.request {
            return frame(self.request_bar(chat, l, cx));
        }
        if chat.blocked {
            // Only the phone (the account's primary device) may unblock: the server refuses
            // a linked device, which a desktop always is.
            return frame(
                bar(l)
                    .child(icon(Icon::Ban, 16., l.p.muted_foreground))
                    .child(said_line(
                        "blocked-note",
                        "You blocked this contact. You can unblock them on your phone.",
                        l,
                    ))
                    .into_any_element(),
            );
        }
        if chat.missed {
            return frame(Self::missed_bar(chat.id, l));
        }
        if chat.left_group {
            return frame(
                bar(l)
                    .child(icon(Icon::Lock, 16., l.p.muted_foreground))
                    .child(said_line(
                        "left-note",
                        "You’re no longer a member of this group.",
                        l,
                    ))
                    .into_any_element(),
            );
        }
        if !self.may_write(chat) {
            if chat.kind == ChatKind::Channel {
                let muted = chat.muted;
                let id = chat.id;
                return frame(
                    bar(l)
                        .justify_center()
                        .child(
                            button("channel-mute", if muted { "Unmute" } else { "Mute" })
                                .ghost()
                                .icon(if muted { Icon::Bell } else { Icon::BellOff })
                                .on_click(move |_, _, cx| {
                                    let (until, said) = if muted {
                                        (0, "Notifications on")
                                    } else {
                                        (MUTED_ALWAYS, "Muted until you unmute")
                                    };
                                    match core(cx).set_muted_until(id, until) {
                                        Ok(()) => toast::show(said, cx),
                                        Err(e) => {
                                            log::warn!("muting failed: {e}");
                                            toast::show("Couldn't change notifications", cx);
                                        }
                                    }
                                }),
                        )
                        .into_any_element(),
                );
            }
            return frame(
                bar(l)
                    .justify_center()
                    .child(icon(Icon::Megaphone, 16., l.p.muted_foreground))
                    .child(
                        said_line("admins-only", "Only admins can send messages.", l).flex_none(),
                    )
                    .into_any_element(),
            );
        }
        if let Some(recorder) = crate::rich::recorder(self.chat, window, cx) {
            return frame(recorder);
        }
        let _ = ink;
        let id = self.chat;
        let empty = self.written(cx).trim().is_empty();
        let editing = self.editing.is_some();
        let pad = (l.m.capsule_h - 2. - 32.) / 2.;
        let trailing: AnyElement = if empty && !editing {
            icon_btn("composer-record", Icon::Mic, "Record voice message")
                .on_click(move |_, window, cx| crate::rich::record(id, window, cx))
                .into_any_element()
        } else {
            let label = if editing { "Save edit" } else { "Send" };
            div()
                .id("composer-send")
                .role(Role::Button)
                .aria_label(label)
                .focusable()
                .tab_stop(true)
                .focus_visible(move |s| s.shadow(ring(l)))
                .cursor_pointer()
                .size(px(32.))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(c(if empty { l.p.muted } else { l.p.primary }))
                .when(!empty, |el| el.hover(move |s| s.bg(wash(l.p.primary, 0.9))))
                .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
                .child(icon(
                    if editing { Icon::Check } else { Icon::Send },
                    18.,
                    if empty {
                        l.p.muted_foreground
                    } else {
                        l.p.primary_foreground
                    },
                ))
                .into_any_element()
        };
        let field_bounds = self.field_bounds.clone();
        let field = capsule(l)
            .h_auto()
            .min_h(px(l.m.capsule_h))
            .rounded(px(l.m.capsule_h / 2.))
            .flex()
            .items_end()
            .gap_1()
            .p(px(pad))
            .child(icon_btn("composer-attach", Icon::Plus, "Attach").on_click(
                move |event, window, cx| crate::rich::attach_menu(id, event.position(), window, cx),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h(px(32.))
                    .flex()
                    .items_center()
                    .text_size(px(dt::font::BODY_DESKTOP))
                    .on_children_prepainted(move |children, _, _| {
                        if let Some(bounds) = children.first() {
                            field_bounds.set(*bounds);
                        }
                    })
                    .child(
                        Textarea::new(&self.composer)
                            .appearance(false)
                            .aria_label("Message")
                            .on_paste(move |item, window, cx| {
                                // While a message is being edited, as Attach is off then.
                                !editing && pasted(id, item, window, cx)
                            }),
                    ),
            )
            .child(
                icon_btn("composer-stickers", Icon::Sticker, "Stickers and GIFs").on_click(
                    move |event, window, cx| crate::rich::picker(id, event.position(), window, cx),
                ),
            )
            .child(
                icon_btn("composer-emoji", Icon::Smile, "Emoji")
                    .on_click(cx.listener(|this, _, window, cx| this.emoji_panel(window, cx))),
            )
            .child(trailing);
        div()
            .flex()
            .flex_none()
            .justify_center()
            .px(px(inset))
            .pb(px(inset))
            .pt(px(4.))
            .child(
                div()
                    .w_full()
                    .max_w(px(CONTENT_MAX_W))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(self.suggest_strip(l, cx))
                    .children(self.mention_list(l, cx))
                    .children(self.reply_bar(l, cx))
                    .child(field),
            )
            .into_any_element()
    }

    /// The bar over the composer while replying or editing.
    fn reply_bar(&mut self, l: Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (title, message, cancel) = match (&self.editing, &self.reply) {
            (Some(editing), _) => ("Edit message".to_owned(), editing.clone(), "Cancel edit"),
            (None, Some(reply)) => (
                format!("Reply to {}", self.author_name(reply.author, cx)),
                reply.clone(),
                "Cancel reply",
            ),
            (None, None) => return None,
        };
        let words = match &message.body {
            MessageBody::Text { text, .. } => super::words::plain(text),
            other => preview(other),
        };
        Some(
            div()
                .id("composer-bar")
                .role(Role::Group)
                .aria_label(SharedString::from(format!("{title}: {words}")))
                .flex()
                .items_center()
                .gap_2()
                .pl(px(10.))
                .pr(px(4.))
                .py(px(4.))
                .rounded(px(l.r.card))
                .border_1()
                .border_color(c(l.p.capsule_border))
                .bg(c(l.p.capsule))
                .child(
                    div()
                        .w(px(3.))
                        .h(px(30.))
                        .flex_none()
                        .rounded_full()
                        .bg(c(l.p.primary)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            text(title, dt::font::CAPTION, 16., l.p.primary)
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(text(words, dt::font::SMALL, 18., l.p.muted_foreground).truncate()),
                )
                .child(
                    icon_btn("composer-bar-cancel", Icon::Close, cancel)
                        .on_click(cx.listener(|this, _, window, cx| this.cancel_bar(window, cx))),
                )
                .into_any_element(),
        )
    }

    /// Messages of this group are gone, and new ones can't be read: the way back in.
    fn missed_bar(id: [u8; 16], l: Look) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .p_3()
            .rounded(px(l.r.card))
            .border_1()
            .border_color(c(l.p.capsule_border))
            .bg(c(l.p.capsule))
            .child(said_line(
                "missed-note",
                "Messages are missing here. You can’t read or send new ones until someone adds you \
                 to this group again.",
                l,
            ))
            .child(div().flex().justify_end().child(
                button("missed-ask", "Ask to be added again").on_click(move |_, _, cx| {
                    send(
                        cx,
                        move |core| async move { core.ask_to_return(id).await },
                        |done: Result<WayBack, CoreError>, cx| match done {
                            Ok(WayBack::Ask { account, .. }) => nav::open_chat(account, cx),
                            Ok(WayBack::OtherDevice) => toast::show(
                                "Open this group on your other device, tap your own name in \
                                     the member list and choose “Add again”.",
                                cx,
                            ),
                            Ok(WayBack::NewGroup) => toast::show(
                                "Nobody else can add you again. Start a new group to keep \
                                     talking.",
                                cx,
                            ),
                            Err(e) => toast::show(e.to_string(), cx),
                        },
                    );
                }),
            ))
            .into_any_element()
    }

    /// A message request: who it is from, and Block, Report or Accept.
    fn request_bar(&mut self, chat: &ChatItem, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let id = chat.id;
        let who = first_name(&chat.title).to_owned();
        let note = format!(
            "{who} is not in your contacts. They won't know you've seen their message until you accept."
        );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .p_3()
            .rounded(px(l.r.card))
            .border_1()
            .border_color(c(l.p.capsule_border))
            .bg(c(l.p.capsule))
            .child(said_line("request-note", &note, l))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(button("request-block", "Block").danger().on_click(cx.listener(
                        move |this, _, window, cx| {
                            let name = this.author_name(id, cx);
                            crate::design::overlay::confirm(
                                &format!("Block {}?", first_name(&name)),
                                "They can't call you or send you messages, and this chat is deleted. They won't be told.",
                                "Block",
                                window,
                                cx,
                                move |_, cx| {
                                    send(
                                        cx,
                                        move |core| async move {
                                            core.block(id).await?;
                                            core.delete_request(id).await
                                        },
                                        move |done: Result<(), CoreError>, cx| match done {
                                            Ok(()) => {
                                                toast::show("Blocked and deleted", cx);
                                                if nav::current_chat(cx) == Some(id) {
                                                    nav::close_chat(cx);
                                                }
                                            }
                                            Err(e) => {
                                                log::warn!("blocking a request failed: {e}");
                                                toast::show("Couldn't block this contact", cx);
                                            }
                                        },
                                    );
                                },
                            );
                        },
                    )))
                    .child(
                        button("request-report", "Report")
                            .on_click(cx.listener(|this, _, window, cx| this.report_request(window, cx))),
                    )
                    .child(button("request-accept", "Accept").primary().on_click(cx.listener(
                        move |_, _, _, cx| {
                            run(
                                cx,
                                move |core| async move { core.accept_request(id).await },
                                |this, done: Result<(), CoreError>, cx| match done {
                                    Ok(()) => {
                                        toast::show("Request accepted", cx);
                                        this.focus_composer = true;
                                        this.refresh(cx);
                                    }
                                    Err(e) => {
                                        log::warn!("accepting a request failed: {e}");
                                        toast::show("Couldn't accept the request", cx);
                                    }
                                },
                            );
                        },
                    ))),
            )
            .into_any_element()
    }
}

/// A bar that takes the composer's place.
fn bar(l: Look) -> gpui_kit::Div {
    capsule(l)
        .h_auto()
        .min_h(px(l.m.capsule_h))
        .rounded(px(l.m.capsule_h / 2.))
        .flex()
        .items_center()
        .gap_2()
        .px(px(14.))
        .py(px(6.))
}

/// A sentence in a bar, said once by a screen reader.
fn said_line(id: &'static str, words: &str, l: Look) -> gpui_kit::Stateful<gpui_kit::Div> {
    let words = SharedString::from(words.to_owned());
    div()
        .id(id)
        .spoken(words.clone())
        .flex_1()
        .min_w_0()
        .text_size(px(dt::font::SMALL))
        .line_height(px(18.))
        .text_color(c(l.p.muted_foreground))
        .child(words)
}

#[cfg(test)]
mod tests {
    use super::{DraftField, PendingSend};

    #[test]
    fn a_draft_that_comes_late_is_shown_until_someone_types() {
        let mut late = DraftField::new(String::new());
        assert_eq!(late.arrives(""), None);
        assert_eq!(late.arrives("add me").as_deref(), Some("add me"));
        assert!(!late.holds("add me"), "closing now must not save");

        assert!(late.holds("add me, Ana"));
        assert_eq!(late.arrives("older words"), None);
        assert!(late.holds(""), "cleared by hand: that is saved");
        assert_eq!(late.arrives("older words"), None);
    }

    #[test]
    fn rejection_restores_after_enter_but_never_over_a_new_draft() {
        let mut enter = PendingSend(Some(8));
        assert!(!enter.changed(""));
        assert!(enter.finish(8));
        assert!(!enter.finish(8));

        let mut mouse = PendingSend(Some(9));
        assert!(!mouse.finish(8));
        assert!(mouse.finish(9));

        let mut next = PendingSend(Some(10));
        assert!(next.changed("a"));
        assert!(next.changed(""));
        assert!(!next.finish(10));
    }
}
