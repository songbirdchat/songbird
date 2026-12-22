//! A message's menu (NSH's `actions.rs`): the reaction bar over it and the actions under it,
//! opened by a right click, the bubble's "Message actions" button, or Enter on a message that
//! has the keyboard. Also what the actions and the selection's bar do: react, reply, copy,
//! forward, star, pin, edit, message info, select and delete.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, FontWeight, KeyDownEvent,
    MouseButton, Pixels, Point, Role, SharedString, Window, anchored, deferred, div, point,
    prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{ChatKind, Core, CoreError, MessageBody, MessageItem, StickerOrigin};

use super::composer::editable;
use super::rows::{Name, name};
use super::view::{Conversation, MessageMenu};
use crate::design::time::now_ms;
use crate::design::{Icon, Look, c, icon, popup, ring, text, toast, wash};

/// How long after it was sent a message can still be deleted for everyone (two days).
const EVERYONE_WINDOW_MS: u64 = 2 * 24 * 3_600_000;
/// How long a pin can last.
const PIN_FOR: [(u32, &str); 3] = [
    (86_400, "24 hours"),
    (7 * 86_400, "7 days"),
    (30 * 86_400, "30 days"),
];
/// The menu's width.
const MENU_W: f32 = 240.;

/// What a menu row does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Reply,
    PrivateReply,
    Sender,
    SaveMedia,
    Copy,
    Forward,
    Star,
    Pin,
    PinFor(u32),
    Unpin,
    Edit,
    Info,
    Select,
    Delete,
    Favorite,
    Unfavorite,
    ViewPack,
    AddToPack,
}

fn can_export(m: &MessageItem, cx: &App) -> bool {
    !m.removed
        && !matches!(m.body, MessageBody::Deleted | MessageBody::ViewOnce { .. })
        && crate::core::model::model(cx)
            .read(cx)
            .chat(m.chat)
            .is_some_and(|c| !c.locked && !c.blocked && !c.request && c.timer_secs == 0)
}

fn can_reply_privately(m: &MessageItem, cx: &App) -> bool {
    let model = crate::core::model::model(cx);
    let app = model.read(cx);
    !m.mine
        && can_export(m, cx)
        && app.chat(m.chat).is_some_and(|c| c.kind == ChatKind::Group)
        && app
            .chat(m.author)
            .is_none_or(|p| p.kind == ChatKind::Direct && !p.blocked && !p.request && !p.locked)
}

struct PrivateReply {
    source: MessageItem,
    input: Entity<InputState>,
}

impl Render for PrivateReply {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::design::{button, field, look, overlay};
        let l = look(window, cx);
        let preview = copy_text(&self.source);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                text(
                    if preview.is_empty() {
                        "Group message".to_owned()
                    } else {
                        preview
                    },
                    dt::font::SMALL,
                    18.,
                    l.p.muted_foreground,
                )
                .truncate(),
            )
            .child(field(&self.input, "Private reply", l))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        button("private-cancel", "Cancel")
                            .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
                    )
                    .child(
                        button("private-send", "Send privately")
                            .primary()
                            .disabled(
                                self.input.read(cx).value().trim().is_empty()
                                    || !can_reply_privately(&self.source, cx),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                let words = this.input.read(cx).value().trim().to_owned();
                                if words.is_empty() || !can_reply_privately(&this.source, cx) {
                                    return;
                                }
                                let (peer, id) = name(&this.source);
                                overlay::close_sheet(window, cx);
                                crate::core::model::send(
                                    cx,
                                    move |core| async move {
                                        core.send_text(peer, words, Some((peer, id))).await
                                    },
                                    move |answer, cx| match answer {
                                        Ok(_) => crate::shell::nav::open_chat(peer, cx),
                                        Err(e) => {
                                            toast::show(crate::chats::sentence(&e.to_string()), cx)
                                        }
                                    },
                                );
                            })),
                    ),
            )
    }
}

/// The words a copy of `message` takes: its text, or a photo's or video's caption, or a
/// place's name. Empty when there are none.
pub(super) fn copy_text(message: &MessageItem) -> String {
    match &message.body {
        MessageBody::Text { text, .. } => text.clone(),
        MessageBody::Image { caption, .. } | MessageBody::Video { caption, .. } => caption.clone(),
        // A live location's words are only "Live location".
        MessageBody::Location { live: Some(_), .. } => String::new(),
        MessageBody::Location { label, .. } => label.clone(),
        _ => String::new(),
    }
}

/// Whether `message` can be forwarded: not a view-once photo or video, nor a live location
/// (it moves only in its own chat, as WhatsApp has it), nor a location request (it asks its
/// own chat).
fn forwardable(message: &MessageItem) -> bool {
    !matches!(
        message.body,
        MessageBody::ViewOnce { .. }
            | MessageBody::Location { live: Some(_), .. }
            | MessageBody::LocationRequest { .. }
    )
}

/// Runs a sticker action on the core; when it fails, a toast says the core's own sentence
/// (a full favorites list, a full pack).
fn sticker_act<T, Fut>(cx: &mut gpui_kit::App, work: impl FnOnce(Arc<Core>) -> Fut + Send + 'static)
where
    T: Send + 'static,
    Fut: Future<Output = Result<T, CoreError>> + Send + 'static,
{
    crate::core::model::send(cx, work, |answer, cx| {
        if let Err(e) = answer {
            toast::show(crate::chats::sentence(&e.to_string()), cx);
        }
    });
}

impl Conversation {
    /// Runs `work` on the core; says `failed` (or the core's own words when it refused) if it
    /// failed, and reads `target` again where it sits in an older page.
    pub(super) fn act<T, Fut>(
        &mut self,
        target: Option<Name>,
        failed: &'static str,
        cx: &mut Context<Self>,
        work: impl FnOnce(Arc<Core>) -> Fut + Send + 'static,
    ) where
        T: Send + 'static,
        Fut: Future<Output = Result<T, CoreError>> + Send + 'static,
    {
        crate::core::model::run(
            cx,
            work,
            move |this, answer: Result<T, CoreError>, cx| match answer {
                Ok(_) => {
                    if let Some(target) = target {
                        this.refresh_one(target, cx);
                    }
                    if this.paged {
                        this.read_latest(cx);
                    }
                }
                Err(CoreError::Refused(why)) => toast::show(why, cx),
                Err(e) => {
                    log::warn!("{failed}: {e}");
                    toast::show(failed, cx);
                }
            },
        );
    }

    /// Opens the menu of a message at `at`.
    pub(super) fn open_menu(
        &mut self,
        target: Name,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(message) = self.items.iter().find(|m| name(m) == target).cloned() else {
            return;
        };
        let is_sticker = matches!(message.body, MessageBody::Sticker { .. });
        self.mention = None;
        self.current = Some(target);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.menu = Some(MessageMenu {
            at,
            message,
            pinning: false,
            focus,
            sticker: None,
        });
        // A sticker's favorite and pack rows need to know which sticker it is.
        if is_sticker {
            let (author, id) = target;
            crate::core::model::run(
                cx,
                move |core| async move { core.message_sticker(author, id).await },
                move |this: &mut Self, held, cx| {
                    if let (Some(menu), Ok(held)) = (&mut this.menu, held)
                        && name(&menu.message) == target
                    {
                        menu.sticker = Some(held);
                        cx.notify();
                    }
                },
            );
        }
        cx.notify();
    }

    /// Closes the menu; the keyboard goes back to the message it was for.
    pub(super) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else {
            return;
        };
        match self.message_focus.get(&name(&menu.message)) {
            Some(focus) => window.focus(focus, cx),
            None => self
                .composer
                .update(cx, |state, cx| state.focus(window, cx)),
        }
        cx.notify();
    }

    /// What the menu offers for `m`: what each row does, its glyph and words, and whether it
    /// deletes.
    fn actions(
        &self,
        m: &MessageItem,
        pinning: bool,
        cx: &Context<Self>,
    ) -> Vec<(Action, Icon, String, bool)> {
        if pinning {
            return PIN_FOR
                .iter()
                .map(|(secs, words)| (Action::PinFor(*secs), Icon::Pin, (*words).to_owned(), false))
                .collect();
        }
        let deleted = matches!(m.body, MessageBody::Deleted);
        let writes = self.can_send(cx);
        let mut rows = Vec::new();
        if !deleted {
            if writes {
                rows.push((Action::Reply, Icon::Reply, "Reply".to_owned(), false));
            }
            if can_reply_privately(m, cx) {
                rows.push((
                    Action::PrivateReply,
                    Icon::Reply,
                    "Reply privately…".to_owned(),
                    false,
                ));
                rows.push((Action::Sender, Icon::User, "View sender".to_owned(), false));
            }
            if can_export(m, cx)
                && m.album.is_none()
                && matches!(
                    m.body,
                    MessageBody::Image { .. } | MessageBody::Video { .. }
                )
            {
                rows.push((
                    Action::SaveMedia,
                    Icon::Download,
                    "Save as…".to_owned(),
                    false,
                ));
            }
            if !copy_text(m).is_empty() {
                rows.push((Action::Copy, Icon::Copy, "Copy".to_owned(), false));
            }
            if forwardable(m) {
                rows.push((Action::Forward, Icon::Forward, "Forward".to_owned(), false));
            }
            rows.push((
                Action::Star,
                Icon::Star,
                if m.starred { "Unstar" } else { "Star" }.to_owned(),
                false,
            ));
            if writes {
                if m.pinned {
                    rows.push((Action::Unpin, Icon::Pin, "Unpin".to_owned(), false));
                } else {
                    rows.push((Action::Pin, Icon::Pin, "Pin…".to_owned(), false));
                }
            }
            if editable(m) && writes {
                rows.push((Action::Edit, Icon::Edit, "Edit".to_owned(), false));
            }
            if let Some(held) = self.menu.as_ref().and_then(|menu| menu.sticker.as_ref()) {
                rows.push(if held.favorite {
                    (
                        Action::Unfavorite,
                        Icon::Star,
                        "Remove from Favorites".to_owned(),
                        false,
                    )
                } else {
                    (
                        Action::Favorite,
                        Icon::Star,
                        "Add to Favorites".to_owned(),
                        false,
                    )
                });
                // Only a sticker from an older app still names its pack.
                if held.origin == StickerOrigin::Pack {
                    rows.push((
                        Action::ViewPack,
                        Icon::Layers,
                        "View pack".to_owned(),
                        false,
                    ));
                }
                if held.origin != StickerOrigin::Builtin {
                    rows.push((
                        Action::AddToPack,
                        Icon::Plus,
                        "Add to my pack…".to_owned(),
                        false,
                    ));
                }
            }
        }
        if m.mine {
            rows.push((Action::Info, Icon::Info, "Message info".to_owned(), false));
        }
        rows.push((Action::Select, Icon::Check, "Select".to_owned(), false));
        rows.push((Action::Delete, Icon::Trash, "Delete".to_owned(), true));
        rows
    }

    /// Does what a menu row says.
    fn run_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.menu.as_ref().map(|menu| menu.message.clone()) else {
            return;
        };
        if action == Action::Pin {
            if let Some(menu) = &mut self.menu {
                menu.pinning = true;
                window.focus(&menu.focus, cx);
            }
            cx.notify();
            return;
        }
        let at = self.menu.as_ref().map(|menu| menu.at);
        let held = self.menu.as_ref().and_then(|menu| menu.sticker.clone());
        self.close_menu(window, cx);
        let target = name(&m);
        let (author, id) = target;
        let chat = self.chat;
        // An album is acted on as one (the phones'): its every photo.
        let all = crate::rich::members(&m, &self.items);
        match action {
            Action::Reply => self.start_reply(target, window, cx),
            Action::PrivateReply => {
                if !can_reply_privately(&m, cx) {
                    return;
                }
                let title = format!("Reply privately to {}", self.author_name(author, cx));
                let input = cx.new(|cx| InputState::new(window, cx).placeholder("Private reply"));
                let sheet = cx.new(|cx| {
                    cx.subscribe_in(
                        &input,
                        window,
                        |_: &mut PrivateReply, _, event: &InputEvent, _, cx| {
                            if let InputEvent::Change = event {
                                cx.notify();
                            }
                        },
                    )
                    .detach();
                    PrivateReply { source: m, input }
                });
                crate::design::overlay::sheet(title, sheet.into(), window, cx);
            }
            Action::Sender => {
                if can_reply_privately(&m, cx) {
                    crate::info::open(author, window, cx);
                }
            }
            Action::SaveMedia => {
                if can_export(&m, cx) {
                    crate::rich::save_as(&m, 0, window, cx);
                }
            }
            Action::Copy => self.copy(&all, cx),
            Action::Forward => self.ask_forward(all, window, cx),
            Action::Star => self.star(&all, cx),
            Action::PinFor(secs) => {
                self.act(
                    Some(target),
                    "Couldn't pin the message",
                    cx,
                    move |core| async move { core.pin(chat, author, id, secs, false).await },
                );
                toast::show("Message pinned", cx);
                self.refresh_soon(target, cx);
            }
            Action::Unpin => {
                self.act(
                    Some(target),
                    "Couldn't unpin the message",
                    cx,
                    move |core| async move { core.pin(chat, author, id, 0, true).await },
                );
                toast::show("Message unpinned", cx);
                self.refresh_soon(target, cx);
            }
            Action::Edit => self.start_edit(target, window, cx),
            Action::Info => self.message_info(m, window, cx),
            Action::Select => self.start_selecting(Some(target), cx),
            Action::Delete => self.ask_delete(all, window, cx),
            Action::Favorite => sticker_act(cx, move |core| async move {
                core.favorite_message_sticker(author, id).await
            }),
            Action::Unfavorite => {
                if let Some(held) = held {
                    let key = held.key;
                    sticker_act(
                        cx,
                        move |core| async move { core.unfavorite_sticker(key).await },
                    );
                }
            }
            Action::ViewPack => crate::rich::open_pack_of_message(author, id, window, cx),
            Action::AddToPack => {
                if let Some(at) = at {
                    crate::rich::add_sticker_to_pack_menu(author, id, at, window, cx);
                }
            }
            Action::Pin => {}
        }
    }

    // ---------------------------------------------------------------- the actions

    /// Copies the words of `messages`, one after another.
    pub(super) fn copy(&mut self, messages: &[MessageItem], cx: &mut Context<Self>) {
        let words: Vec<String> = messages
            .iter()
            .map(copy_text)
            .filter(|w| !w.is_empty())
            .collect();
        if words.is_empty() {
            toast::show("There are no words to copy in these messages.", cx);
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(words.join("\n")));
        toast::show(
            if words.len() > 1 {
                "Messages copied"
            } else {
                "Message copied"
            },
            cx,
        );
    }

    /// Stars `messages`, or unstars them when they all are.
    pub(super) fn star(&mut self, messages: &[MessageItem], cx: &mut Context<Self>) {
        let starred = !messages.iter().all(|m| m.starred);
        let core = crate::core::model::core(cx);
        let mut failed = false;
        for m in messages {
            if let Err(e) = core.set_starred(m.chat, m.author, m.id, starred) {
                log::warn!("starring failed: {e}");
                failed = true;
            }
        }
        if failed {
            toast::show("Couldn't star the message", cx);
        } else {
            toast::show(if starred { "Starred" } else { "Unstarred" }, cx);
        }
        for m in messages {
            self.refresh_one(name(m), cx);
        }
        if self.paged {
            self.read_latest(cx);
        }
    }

    /// Asks where to send copies of `messages`.
    pub(super) fn ask_forward(
        &mut self,
        messages: Vec<MessageItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if messages.is_empty() {
            return;
        }
        let view = cx.entity().downgrade();
        super::sheets::forward(messages, view, window, cx);
    }

    /// Shows who `message` reached and when.
    fn message_info(&mut self, message: MessageItem, window: &mut Window, cx: &mut Context<Self>) {
        let group = self.is_group(cx);
        let members = self
            .group
            .as_ref()
            .map(|g| g.members.clone())
            .unwrap_or_default();
        let names = self.names.clone();
        super::sheets::info(message, group, members, names, window, cx);
    }

    /// Asks how to delete `messages`: for everyone (this account's own, not two days old yet,
    /// or one message by anyone where this account moderates the group), or only here.
    pub(super) fn ask_delete(
        &mut self,
        messages: Vec<MessageItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if messages.is_empty() {
            return;
        }
        let now = now_ms();
        let all_mine = messages.iter().all(|m| {
            m.mine
                && !matches!(m.body, MessageBody::Deleted)
                && now.saturating_sub(m.sent_ms) < EVERYONE_WINDOW_MS
        });
        let moderates = self.is_group(cx)
            && messages.len() == 1
            && self.group.as_ref().is_some_and(|g| g.may_moderate)
            && messages
                .iter()
                .all(|m| !matches!(m.body, MessageBody::Deleted));
        let for_everyone = all_mine || moderates;
        let chat = self.chat;
        let weak = cx.entity().downgrade();
        let count = messages.len();
        let title = if count > 1 {
            format!("Delete {count} messages?")
        } else {
            "Delete message?".to_owned()
        };
        let detail = match (for_everyone, count > 1) {
            (true, false) => {
                "Delete for everyone removes it from everyone's devices in this chat. They'll see that a message was deleted."
            }
            (true, true) => {
                "Delete for everyone removes them from everyone's devices in this chat. They'll see that messages were deleted."
            }
            (false, false) => "It will be removed from this device only.",
            (false, true) => "They will be removed from this device only.",
        };
        let mut choices = Vec::new();
        if for_everyone {
            let gone = messages.clone();
            let weak = weak.clone();
            choices.push(
                super::parts::choice("Delete for everyone", move |_, cx| {
                    let gone = gone.clone();
                    let _gone = weak.update(cx, |this, cx| {
                        this.stop_selecting(cx);
                        let targets: Vec<Name> = gone.iter().map(name).collect();
                        this.act(
                            None,
                            "Couldn't delete the message",
                            cx,
                            move |core| async move {
                                for m in gone {
                                    if m.mine {
                                        core.delete_for_everyone(chat, m.id).await?;
                                    } else {
                                        core.delete_member_message(chat, m.author, m.id).await?;
                                    }
                                }
                                Ok::<(), CoreError>(())
                            },
                        );
                        for target in targets {
                            this.refresh_soon(target, cx);
                        }
                        toast::show("Deleted for everyone", cx);
                    });
                })
                .danger(),
            );
        }
        let gone = messages;
        choices.push(
            super::parts::choice("Delete for me", move |_, cx| {
                let gone = gone.clone();
                let _gone = weak.update(cx, |this, cx| {
                    this.stop_selecting(cx);
                    let targets: Vec<Name> = gone.iter().map(name).collect();
                    this.act(
                        None,
                        "Couldn't delete the message",
                        cx,
                        move |core| async move {
                            for m in gone {
                                core.delete_for_me(m.author, m.id).await?;
                            }
                            Ok::<(), CoreError>(())
                        },
                    );
                    for target in targets {
                        this.refresh_soon(target, cx);
                    }
                    toast::show("Deleted for you", cx);
                });
            })
            .danger(),
        );
        super::parts::choose(title, detail, choices, window, cx);
    }

    /// Reads a message again a moment after something was asked of it (its older page doesn't
    /// follow the core by itself), and the pinned messages with it.
    pub(super) fn refresh_soon(&mut self, target: Name, cx: &mut Context<Self>) {
        self.later(Duration::from_millis(500), cx, move |this, cx| {
            this.refresh_one(target, cx);
            if this.paged {
                this.read_latest(cx);
            }
            this.load_pinned(cx);
        });
    }

    // ---------------------------------------------------------------- selection

    /// Starts selecting messages, with `first` chosen.
    pub(super) fn start_selecting(&mut self, first: Option<Name>, cx: &mut Context<Self>) {
        self.search = None;
        self.mention = None;
        self.selecting = true;
        self.selected = first.into_iter().collect();
        self.remeasure_all(cx);
    }

    pub(super) fn stop_selecting(&mut self, cx: &mut Context<Self>) {
        if !self.selecting {
            return;
        }
        self.selecting = false;
        self.selected.clear();
        self.remeasure_all(cx);
    }

    pub(super) fn toggle_selected(&mut self, target: Name, cx: &mut Context<Self>) {
        if let Some(at) = self.selected.iter().position(|n| *n == target) {
            self.selected.remove(at);
        } else {
            self.selected.push(target);
        }
        self.lay_row(target, cx);
    }

    /// Every row is measured again (the selection's marks change the messages' widths).
    fn remeasure_all(&mut self, cx: &mut Context<Self>) {
        let count = self.keys.len();
        self.list.remeasure_items(0..count);
        cx.notify();
    }

    /// The selected messages, oldest first.
    fn chosen(&self) -> Vec<MessageItem> {
        // A chosen album brings its every photo (its later items have no rows of their own).
        let mut out: Vec<MessageItem> = Vec::new();
        for m in self
            .items
            .iter()
            .filter(|m| self.selected.contains(&name(m)))
        {
            for member in crate::rich::members(m, &self.items) {
                if !out.iter().any(|o| name(o) == name(&member)) {
                    out.push(member);
                }
            }
        }
        out
    }

    pub(super) fn star_selected(&mut self, cx: &mut Context<Self>) {
        let chosen: Vec<MessageItem> = self
            .chosen()
            .into_iter()
            .filter(|m| !matches!(m.body, MessageBody::Deleted))
            .collect();
        if chosen.is_empty() {
            return;
        }
        self.star(&chosen, cx);
        self.stop_selecting(cx);
    }

    pub(super) fn copy_selected(&mut self, cx: &mut Context<Self>) {
        let chosen = self.chosen();
        self.copy(&chosen, cx);
        self.stop_selecting(cx);
    }

    pub(super) fn forward_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen: Vec<MessageItem> = self
            .chosen()
            .into_iter()
            .filter(|m| !matches!(m.body, MessageBody::Deleted) && forwardable(m))
            .collect();
        if chosen.is_empty() {
            toast::show("These messages can't be forwarded.", cx);
            return;
        }
        self.ask_forward(chosen, window, cx);
    }

    pub(super) fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.chosen();
        self.ask_delete(chosen, window, cx);
    }

    // ---------------------------------------------------------------- drawing

    /// The menu over the conversation, while it is open: a faint scrim (a press on it closes
    /// the menu), the reaction bar and the actions, kept inside the window.
    #[expect(clippy::too_many_lines, reason = "one menu, read top to bottom")]
    pub(super) fn message_menu(&mut self, l: Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let m = menu.message.clone();
        let (at, pinning, focus) = (menu.at, menu.pinning, menu.focus.clone());
        let deleted = matches!(m.body, MessageBody::Deleted);
        let follower = self
            .chat_item(cx)
            .is_some_and(|chat| chat.kind == ChatKind::Channel && !chat.blocked);
        let reacts = !deleted && !pinning && (self.can_send(cx) || follower);
        let reactions = reacts.then(|| {
            let quick = self.bar_choices(&m, cx);
            popup(l, 22.)
                .id("reactions")
                .role(Role::Group)
                .aria_label("Reactions")
                .p_1()
                .flex()
                .items_center()
                .gap(px(2.))
                .children(quick.into_iter().enumerate().map(|(i, choice)| {
                    super::react::choice_button(
                        SharedString::from(format!("react-{i}")),
                        &choice,
                        36.,
                        26.,
                        l,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let Some(m) = this.menu.as_ref().map(|menu| menu.message.clone()) else {
                            return;
                        };
                        this.close_menu(window, cx);
                        this.choose(&m, &choice, cx);
                    }))
                }))
                .child(
                    div()
                        .id("react-more")
                        .role(Role::Button)
                        .aria_label("More reactions")
                        .focusable()
                        .tab_stop(true)
                        .focus_visible(move |s| s.shadow(ring(l)))
                        .cursor_pointer()
                        .size(px(36.))
                        .flex_none()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(c(l.p.secondary))
                        .hover(move |s| s.bg(c(l.p.accent)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            let Some(m) = this.menu.as_ref().map(|menu| menu.message.clone())
                            else {
                                return;
                            };
                            this.close_menu(window, cx);
                            this.react_more(&m, window, cx);
                        }))
                        .child(icon(Icon::Plus, 18., l.p.foreground)),
                )
                .into_any_element()
        });

        let actions = self.actions(&m, pinning, cx);
        let count = actions.len();
        let rows: Vec<AnyElement> = actions
            .into_iter()
            .enumerate()
            .map(|(i, (action, glyph, label, danger))| {
                let ink = if danger {
                    l.p.destructive
                } else {
                    l.p.foreground
                };
                let spoken = SharedString::from(if pinning {
                    format!("Pin for {label}")
                } else {
                    label.clone()
                });
                let rule =
                    (danger && i > 0).then(|| div().h(px(1.)).my_1().mx_3().bg(c(l.p.border)));
                let row = div()
                    .id(("message-action", i))
                    .role(Role::MenuItem)
                    .aria_label(spoken)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .min_h(px(34.))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded(px(l.r.control))
                    .hover(move |s| s.bg(c(l.p.accent)))
                    .focus(move |s| s.bg(c(l.p.accent)))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.run_action(action, window, cx)),
                    )
                    .child(icon(glyph, 18., ink))
                    .child(
                        text(label, dt::font::BODY_DESKTOP, 20., ink)
                            .flex_1()
                            .whitespace_nowrap(),
                    );
                div()
                    .flex()
                    .flex_col()
                    .children(rule)
                    .child(row)
                    .into_any_element()
            })
            .collect();
        let heading = pinning.then(|| {
            div().px_3().pt_1().pb_1().child(
                text(
                    "Keep it pinned for",
                    dt::font::CAPTION,
                    16.,
                    l.p.muted_foreground,
                )
                .font_weight(FontWeight::MEDIUM),
            )
        });
        let panel = popup(l, l.r.card)
            .id("message-actions")
            .role(Role::Menu)
            .aria_label("Message actions")
            .max_h(px(380.))
            .overflow_y_scroll()
            .w(px(MENU_W))
            .p_1()
            .flex()
            .flex_col()
            .children(heading)
            .children(rows);

        let stack = div()
            .id("message-menu")
            .track_focus(&focus)
            .occlude()
            .flex()
            .flex_col()
            .gap_2()
            .when(m.mine, |el| el.items_end())
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => this.close_menu(window, cx),
                    "down" | "right" => window.focus_next(cx),
                    "up" | "left" => window.focus_prev(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .children(reactions)
            .child(panel);
        // This account's messages open the menu leftwards, under the bubble's own side.
        let at = if m.mine {
            at - point(px(MENU_W), px(0.))
        } else {
            at
        };
        Some(
            div()
                .id("message-menu-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .bg(wash(l.p.foreground, 0.04))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close_menu(window, cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, window, cx| this.close_menu(window, cx)),
                )
                .child(
                    deferred(
                        anchored()
                            .position(at)
                            .snap_to_window_with_margin(px(8.))
                            .child(stack),
                    )
                    .with_priority(1),
                )
                .into_any_element(),
        )
    }
}
