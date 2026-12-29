//! The conversation pane: what it keeps and how the core's conversation reaches it. The header
//! is in `header.rs`, the rows of the list in `bubble.rs`, the composer in `composer.rs`, a
//! message's menu and what it does in `menu.rs`, and the sheets in `sheets.rs`.
//!
//! The core keeps one open conversation: its latest messages and its notices. This view shows
//! that one when it is this chat's, with the older pages it read behind it. When the core's
//! open conversation is another chat's (this chat is in a window of its own while the main
//! window shows another), the view reads this chat's messages itself and reads them again
//! when something in the chat changes.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::{
    AnyView, AnyWindowHandle, App, Context, Entity, ExternalPaths, FocusHandle, FollowMode, Global,
    KeystrokeEvent, ListAlignment, ListOffset, ListState, Pixels, Point, Role, Subscription,
    WeakEntity, Window, div, list, prelude::*, px,
};
use songbird_session::{
    CallRecord, Change, ChatItem, ChatKind, ChatNotice, Conversation as Open, CoreError, CoreEvent,
    GroupInfo, Known, MessageItem, Received, SearchHit, Status,
};

use super::ink::Ink;
use super::rows::{self, Key, Name, Row, name};
use crate::core::model::{AppModel, attempt, core, follow, model, run};
use crate::design::{Icon, Look, c, empty_state, look, overlay, toast};
use crate::shell::nav;

/// How many of the latest messages the core keeps for the open chat.
pub(super) const WINDOW: u32 = 120;
/// How many older messages one read brings.
pub(super) const PAGE: u32 = 60;
/// How many a read brings while looking for one message far back.
const SEEK_PAGE: u32 = 300;
/// How long after a failed read of older messages before scrolling up tries again.
const OLDER_AGAIN: std::time::Duration = std::time::Duration::from_secs(3);

/// The calls of `chat` in the call history.
fn calls_of(chat: [u8; 16], history: Vec<CallRecord>) -> Vec<CallRecord> {
    history.into_iter().filter(|c| c.chat == chat).collect()
}

/// What waits for a conversation's view: how many messages were unread when the chat was
/// opened, a message to show, and the views that are open.
#[derive(Default)]
struct Waiting {
    unread: HashMap<[u8; 16], u32>,
    reveal: Option<([u8; 16], Name)>,
    reply: Option<([u8; 16], Name)>,
    search: Option<[u8; 16]>,
    views: Vec<WeakEntity<Conversation>>,
}

impl Global for Waiting {}

/// The open views of `chat`, the one in `window` first.
fn views(
    chat: [u8; 16],
    window: Option<AnyWindowHandle>,
    cx: &mut App,
) -> Vec<Entity<Conversation>> {
    let waiting = cx.default_global::<Waiting>();
    waiting.views.retain(|v| v.upgrade().is_some());
    let mut open: Vec<Entity<Conversation>> = waiting
        .views
        .iter()
        .filter_map(WeakEntity::upgrade)
        .collect();
    open.retain(|v| v.read(cx).chat == chat);
    open.sort_by_key(|v| Some(v.read(cx).window) != window);
    open
}

/// `chat` became the open chat: the core's conversation follows it, and it is read.
pub fn opened(chat: [u8; 16], cx: &mut App) {
    let unread = model(cx).read(cx).chat(chat).map_or(0, |c| c.unread);
    cx.default_global::<Waiting>().unread.insert(chat, unread);
    attempt(cx, "Couldn't open the chat", move |core| async move {
        core.open_chat(chat, WINDOW).await?;
        core.mark_read(chat).await
    });
}

/// Opens `chat`, scrolls to the message and flashes it.
pub fn reveal(chat: [u8; 16], author: [u8; 16], id: [u8; 16], window: &mut Window, cx: &mut App) {
    cx.default_global::<Waiting>().reveal = Some((chat, (author, id)));
    nav::open_chat(chat, cx);
    for view in views(chat, Some(window.window_handle()), cx)
        .into_iter()
        .take(1)
    {
        view.update(cx, |view, cx| view.take_waiting(window, cx));
    }
}

/// Opens `chat` with a reply to the message already set.
pub fn reply_to(chat: [u8; 16], author: [u8; 16], id: [u8; 16], window: &mut Window, cx: &mut App) {
    cx.default_global::<Waiting>().reply = Some((chat, (author, id)));
    nav::open_chat(chat, cx);
    for view in views(chat, Some(window.window_handle()), cx)
        .into_iter()
        .take(1)
    {
        view.update(cx, |view, cx| view.take_waiting(window, cx));
    }
}

/// Opens `chat` with its search already started.
pub fn search_in(chat: [u8; 16], window: &mut Window, cx: &mut App) {
    cx.default_global::<Waiting>().search = Some(chat);
    nav::open_chat(chat, cx);
    for view in views(chat, Some(window.window_handle()), cx)
        .into_iter()
        .take(1)
    {
        view.update(cx, |view, cx| view.take_waiting(window, cx));
    }
}

/// Puts `text` into the composer of `chat` where the caret is.
pub fn insert_text(chat: [u8; 16], text: &str, window: &mut Window, cx: &mut App) {
    for view in views(chat, Some(window.window_handle()), cx)
        .into_iter()
        .take(1)
    {
        view.update(cx, |view, cx| view.insert(text, window, cx));
    }
}

/// Puts emoticon `e` in `chat`'s composer (the tray's Emoticons).
pub fn insert_emoticon(
    chat: [u8; 16],
    e: songbird_session::Emoticon,
    window: &mut Window,
    cx: &mut App,
) {
    for view in views(chat, Some(window.window_handle()), cx)
        .into_iter()
        .take(1)
    {
        view.update(cx, |view, cx| view.insert_emoticon(&e, window, cx));
    }
}

/// A message's menu, open at a point.
pub(super) struct MessageMenu {
    pub(super) at: Point<Pixels>,
    pub(super) message: MessageItem,
    /// The menu offers how long to pin for.
    pub(super) pinning: bool,
    pub(super) focus: FocusHandle,
    /// A sticker message's sticker, once the core said which it is: its favorite and
    /// pack rows wait for it.
    pub(super) sticker: Option<songbird_session::MessageSticker>,
}

/// The search in this chat.
pub(super) struct Search {
    pub(super) input: Entity<InputState>,
    /// The matches, newest first.
    pub(super) hits: Vec<SearchHit>,
    /// The match showing, from 0.
    pub(super) at: usize,
    /// What the matches were found for.
    pub(super) query: String,
    pub(super) _subscription: Subscription,
}

/// A conversation's view.
pub struct Conversation {
    pub(super) chat: [u8; 16],
    pub(super) window: AnyWindowHandle,
    pub(super) model: Entity<AppModel>,
    /// This chat in the list, as it last was (the core's open conversation being another
    /// chat's, a change here says the messages must be read again).
    pub(super) item: Option<ChatItem>,

    /// The core's window of the latest messages (or this view's own read of it).
    latest: Vec<MessageItem>,
    /// Older pages read behind it, oldest first.
    older: Vec<MessageItem>,
    /// Everything shown, oldest first.
    pub(super) items: Vec<MessageItem>,
    pub(super) notices: Vec<ChatNotice>,
    pub(super) changes: Vec<Change>,
    /// This chat's calls from the call history.
    pub(super) calls: Vec<CallRecord>,
    pub(super) keys: Vec<Key>,
    pub(super) rows: Vec<Row>,
    pub(super) list: ListState,
    /// The first value has arrived.
    pub(super) loaded: bool,
    /// The core's open conversation is another chat's.
    pub(super) paged: bool,
    /// A read of older messages came back short: there are none before these.
    exhausted: bool,
    pub(super) loading_older: bool,
    /// When reading older messages last failed: tried again a moment later, not on every
    /// frame, and never given up for good.
    older_failed: Option<std::time::Instant>,

    /// How many were unread when the chat opened, until the divider is placed.
    unread_wait: u32,
    pub(super) unread: Option<Name>,
    /// Messages that arrived while the list wasn't at its end.
    pub(super) unseen: u32,
    /// Messages arrived while nobody was looking (the window behind another app, the list
    /// scrolled back, the app locked or a page over the chat): they're marked read, and their
    /// read receipts go, once the person can see them.
    read_pending: bool,

    pub(super) peer_status: Option<songbird_session::StatusLine>,
    pub(super) names: HashMap<[u8; 16], String>,
    /// Where each reaction chip drawn last sits (its lower-left corner), by its element id:
    /// the Reactions popover opens there.
    pub(super) chip_at:
        std::rc::Rc<std::cell::RefCell<HashMap<String, gpui_kit::Point<gpui_kit::Pixels>>>>,
    pub(super) usernames: HashMap<[u8; 16], String>,
    pub(super) group: Option<GroupInfo>,
    /// Who is typing, each with the turn of their last sign.
    pub(super) typing: Vec<([u8; 16], u64)>,
    pub(super) pinned: Vec<MessageItem>,
    /// Which pinned message the banner shows, from the newest.
    pub(super) pinned_at: usize,
    /// How many have read this account's latest message in a group.
    pub(super) read_by: Option<(Name, usize)>,

    pub(super) composer: Entity<TextareaState>,
    pub(super) reply: Option<MessageItem>,
    pub(super) editing: Option<MessageItem>,
    /// What was written before an edit started.
    pub(super) set_aside: String,
    pub(super) enter_sends: bool,
    /// Counts the timers this view starts, so each knows whether it is still the last.
    pub(super) turn: u64,
    /// Counts the composer's changes, so a timer knows whether they are still the last.
    pub(super) written_turn: u64,
    /// What the saved draft put in the composer, and whether the person wrote in it since.
    pub(super) drafted: super::composer::DraftField,
    pub(super) pending_send: super::composer::PendingSend,
    pub(super) typing_sent: bool,
    /// When "started" was last sent: said again while the typing goes on, so the others
    /// don't stop showing it 15 seconds in.
    pub(super) typing_said: Option<std::time::Instant>,
    /// The mention being written: where its `@` is, and the choice lit.
    pub(super) mention: Option<(usize, usize)>,
    /// The emoji and emoticons offered for the `:name` being written.
    pub(super) suggest: Option<super::suggest::Suggest>,
    /// The message under the pointer, which shows the reaction bar.
    pub(super) hovered: Option<[u8; 16]>,
    /// The emoticon last made an emoji, which Backspace right after takes back.
    pub(super) converted: Option<super::smileys::Converted>,
    /// The emoticons put in the composer, by shortcode.
    pub(super) emoticons: Vec<super::suggest::Put>,

    pub(super) selecting: bool,
    pub(super) selected: Vec<Name>,
    pub(super) menu: Option<MessageMenu>,
    pub(super) search: Option<Search>,
    /// The message flashing, with the turn it started on.
    pub(super) flashed: Option<(Name, u64)>,
    pub(super) text_submitted_ms: u64,
    pub(super) reaction_motion: Option<(Name, super::reactions::Kind, std::time::Instant)>,
    pub(super) send_motion: Option<super::bubble::SendMotion>,
    pub(super) field_bounds: std::rc::Rc<std::cell::Cell<gpui_kit::Bounds<Pixels>>>,
    /// A message to show once it is loaded.
    seeking: Option<Name>,
    /// Each message's focus, so the arrow keys walk the list.
    pub(super) message_focus: HashMap<Name, FocusHandle>,
    /// The message the Tab key lands on.
    pub(super) current: Option<Name>,
    /// Counts the nudges that arrived: each shakes the conversation once.
    pub(super) shakes: u64,
    /// The person proved it is them, where the chat is locked.
    pub(super) unlocked: bool,
    /// Files are being dragged over the conversation.
    pub(super) dragging: bool,
    /// The conversation is a window of its own: no Back, and Escape never closes the chat.
    pub(super) standalone: bool,
    /// The composer takes the keyboard at the next frame (it just appeared, after Accept).
    pub(super) focus_composer: bool,
    pub(super) focus: FocusHandle,
    /// The chat's live scene playing in this window, while it does.
    scene_player: super::live::Slot,
    _subscriptions: Vec<Subscription>,
}

/// The conversation with `chat`.
pub fn build(chat: [u8; 16], standalone: bool, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Conversation::new(chat, standalone, window, cx))
        .into()
}

impl Conversation {
    fn new(chat: [u8; 16], standalone: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = model(cx);
        let item = model.read(cx).chat(chat).cloned();
        let enter_sends = model.read(cx).settings.enter_sends;
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Message")
                .auto_grow(1, 6)
                .submit_on_enter(enter_sends)
        });
        let draft = item.as_ref().map(|c| c.draft.clone()).unwrap_or_default();
        let drafted = super::composer::DraftField::new(draft.clone());
        if !draft.is_empty() {
            let end = draft.len();
            composer.update(cx, |state, cx| {
                state.set_value(draft, window, cx);
                state.set_selected_range(end..end, cx);
            });
        }
        let weak = cx.entity().downgrade();
        let subscriptions = vec![
            cx.observe_in(&model, window, |this, _, window, cx| {
                this.model_changed(cx);
                this.take_draft(window, cx);
            }),
            cx.subscribe(&model, |this, _, event: &CoreEvent, cx| {
                this.heard(event, cx)
            }),
            cx.subscribe_in(
                &composer,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { secondary, shift } => {
                        let sends = if this.enter_sends {
                            !*shift
                        } else {
                            *secondary
                        };
                        if sends {
                            this.send(window, cx);
                        }
                    }
                    InputEvent::Change => this.typed(window, cx),
                    _ => {}
                },
            ),
            cx.intercept_keystrokes(move |event: &KeystrokeEvent, window, cx| {
                if let Some(view) = weak.upgrade() {
                    view.update(cx, |this, cx| this.key(event, window, cx));
                }
            }),
            cx.on_release(|this, cx| this.closed(cx)),
            // Coming to the front, or the app unlocking, may show messages that came meanwhile.
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
            {
                let weak = cx.entity().downgrade();
                crate::lock::observe(cx, move |cx| {
                    let _gone = weak.update(cx, |_, cx| cx.notify());
                })
            },
        ];
        let core = core(cx);
        follow(cx, core.conversation().changes(), |this, open: Open, cx| {
            this.took(open, cx)
        });
        let history = core.call_history();
        let calls = calls_of(chat, history.get());
        follow(
            cx,
            history.changes(),
            |this: &mut Self, all: Vec<CallRecord>, cx| {
                let calls = calls_of(this.chat, all);
                if calls != this.calls {
                    this.calls = calls;
                    this.lay(cx);
                }
            },
        );

        let list = ListState::new(1, ListAlignment::Bottom, px(600.));
        list.set_follow_mode(FollowMode::Tail);
        let weak = cx.entity().downgrade();
        list.set_scroll_handler(move |_, _, cx| {
            let _gone = weak.update(cx, |_, cx| cx.notify());
        });

        let me = cx.entity().downgrade();
        let waiting = cx.default_global::<Waiting>();
        let unread_wait = waiting.unread.remove(&chat).unwrap_or(0);
        waiting.views.push(me);

        let locked = item.as_ref().is_some_and(|c| c.locked);
        let mut this = Self {
            chat,
            window: window.window_handle(),
            model,
            item,
            latest: Vec::new(),
            older: Vec::new(),
            items: Vec::new(),
            chip_at: std::rc::Rc::default(),
            notices: Vec::new(),
            changes: Vec::new(),
            calls,
            keys: vec![Key::Top],
            rows: vec![Row::Top],
            list,
            loaded: false,
            paged: false,
            exhausted: false,
            loading_older: false,
            older_failed: None,
            unread_wait,
            unread: None,
            unseen: 0,
            read_pending: false,
            peer_status: None,
            names: HashMap::new(),
            usernames: HashMap::new(),
            group: None,
            typing: Vec::new(),
            pinned: Vec::new(),
            pinned_at: 0,
            read_by: None,
            composer,
            reply: None,
            editing: None,
            set_aside: String::new(),
            enter_sends,
            turn: 0,
            written_turn: 0,
            drafted,
            pending_send: Default::default(),
            typing_sent: false,
            typing_said: None,
            mention: None,
            suggest: None,
            hovered: None,
            converted: None,
            emoticons: Vec::new(),
            selecting: false,
            selected: Vec::new(),
            menu: None,
            search: None,
            flashed: None,
            text_submitted_ms: 0,
            reaction_motion: None,
            send_motion: None,
            field_bounds: Default::default(),
            seeking: None,
            message_focus: HashMap::new(),
            current: None,
            shakes: 0,
            unlocked: !locked,
            dragging: false,
            standalone,
            focus_composer: false,
            focus: cx.focus_handle(),
            scene_player: super::live::Slot::default(),
            _subscriptions: subscriptions,
        };
        this.load_group(cx);
        if !this.is_group(cx) {
            this.learn_name(chat, cx);
        }
        this.load_pinned(cx);
        this.tick_live(cx);
        if locked {
            this.ask_unlock(window, cx);
        } else {
            this.composer
                .update(cx, |state, cx| state.focus(window, cx));
        }
        this.take_waiting(window, cx);
        this
    }

    /// This chat in the chat list.
    pub(super) fn chat_item<'a>(&self, cx: &'a App) -> Option<&'a ChatItem> {
        self.model.read(cx).chat(self.chat)
    }

    /// Whether this is a group, an announcement group or a channel.
    pub(super) fn is_group(&self, cx: &App) -> bool {
        self.chat_item(cx)
            .is_some_and(|c| c.kind != ChatKind::Direct)
    }

    /// The colours this conversation is drawn in.
    pub(super) fn ink(&self, l: Look, cx: &App) -> Ink {
        let model = self.model.read(cx);
        let theme = model.chat(self.chat).map_or(0, |c| c.state.theme);
        let bubble = model.chat(self.chat).map_or(0, |c| c.state.bubble);
        Ink::of(theme, bubble, &model.settings, l)
    }

    /// Everything from the chat's first message on is here.
    pub(super) fn whole(&self) -> bool {
        self.loaded
            && (self.exhausted
                || (self.older.is_empty()
                    && self.latest.len() < usize::try_from(WINDOW).unwrap_or(usize::MAX)))
    }

    /// What `author` is called here: "You", the chat's title in a direct chat, else the name
    /// the core knows them by.
    pub(super) fn author_name(&self, author: [u8; 16], cx: &App) -> String {
        let model = self.model.read(cx);
        if model.me() == Some(author) {
            return "You".to_owned();
        }
        if author == self.chat
            && let Some(chat) = model.chat(self.chat)
        {
            return chat.title.clone();
        }
        self.names
            .get(&author)
            .filter(|n| !n.is_empty())
            .cloned()
            .unwrap_or_else(|| "Someone".to_owned())
    }

    /// A locked chat asks who is there before it shows.
    pub(super) fn ask_unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            crate::lock::confirm(
                "Open this locked chat",
                window,
                cx,
                move |yes, window, cx| {
                    let _gone = weak.update(cx, |this, cx| {
                        this.unlocked = yes;
                        if yes {
                            this.composer
                                .update(cx, |state, cx| state.focus(window, cx));
                        }
                        cx.notify();
                    });
                },
            );
        });
    }

    /// Takes what was asked of this chat before its view could hear it.
    pub(super) fn take_waiting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chat = self.chat;
        let waiting = cx.default_global::<Waiting>();
        let reveal = waiting.reveal.take_if(|(c, _)| *c == chat).map(|(_, n)| n);
        let reply = waiting.reply.take_if(|(c, _)| *c == chat).map(|(_, n)| n);
        let search = waiting.search.take_if(|c| *c == chat).is_some();
        if let Some(target) = reveal {
            self.reveal_message(target, cx);
        }
        if let Some((author, id)) = reply {
            run(
                cx,
                move |core| async move { core.message(author, id).await },
                |this, found: Result<Option<MessageItem>, CoreError>, cx| {
                    if let Ok(Some(message)) = found
                        && message.chat == this.chat
                    {
                        this.editing = None;
                        this.reply = Some(message);
                        cx.notify();
                    }
                },
            );
        }
        if search {
            self.open_search(window, cx);
        }
    }

    // ---------------------------------------------------------------- the core's side

    /// The core's open conversation changed.
    fn took(&mut self, open: Open, cx: &mut Context<Self>) {
        if open.chat == Some(self.chat) {
            self.paged = false;
            self.set_latest(open.messages, open.notices, cx);
        } else if !self.paged || !self.loaded {
            self.paged = true;
            self.read_latest(cx);
        }
    }

    /// Reads this chat's latest messages itself (the core's open conversation is another's).
    pub(super) fn read_latest(&mut self, cx: &mut Context<Self>) {
        let chat = self.chat;
        run(
            cx,
            move |core| async move { core.messages(chat, None, WINDOW).await },
            |this, read: Result<Vec<MessageItem>, CoreError>, cx| match read {
                Ok(messages) if this.paged => this.set_latest(messages, Vec::new(), cx),
                Ok(_) => {}
                Err(e) => {
                    log::warn!("reading the chat failed: {e}");
                    this.loaded = true;
                    cx.notify();
                }
            },
        );
    }

    /// Something about this chat may have changed: where this view reads the messages itself,
    /// it reads them again; either way an older page's messages are read again too.
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.paged {
            self.read_latest(cx);
        }
        self.load_pinned(cx);
    }

    /// Reads one message again where it sits in an older page (the core's window doesn't
    /// reach it): after it was changed here or by someone else.
    pub(super) fn refresh_one(&mut self, target: Name, cx: &mut Context<Self>) {
        if !self.older.iter().any(|m| name(m) == target) {
            return;
        }
        let (author, id) = target;
        run(
            cx,
            move |core| async move { core.message(author, id).await },
            move |this, found: Result<Option<MessageItem>, CoreError>, cx| {
                let Ok(found) = found else { return };
                match found {
                    Some(message) => {
                        if let Some(slot) = this.older.iter_mut().find(|m| name(m) == target) {
                            if let Some(kind) =
                                super::reactions::added(&slot.reactions, &message.reactions)
                            {
                                this.reaction_motion =
                                    Some((target, kind, std::time::Instant::now()));
                            }
                            *slot = message;
                        }
                    }
                    None => this.older.retain(|m| name(m) != target),
                }
                this.lay(cx);
            },
        );
    }

    /// The latest messages are these now.
    fn set_latest(
        &mut self,
        latest: Vec<MessageItem>,
        notices: Vec<ChatNotice>,
        cx: &mut Context<Self>,
    ) {
        let first_time = !self.loaded;
        self.loaded = true;
        let now: HashSet<Name> = latest.iter().map(name).collect();
        if latest.is_empty() {
            self.older.clear();
            self.exhausted = false;
        } else if !self.older.is_empty() {
            // The core's window moved on: what fell off its start stays here, behind it.
            let first = latest.first().map_or(0, |m| m.sent_ms);
            let fell: Vec<MessageItem> = self
                .latest
                .iter()
                .filter(|m| m.sent_ms <= first && !now.contains(&name(m)))
                .cloned()
                .collect();
            self.older.extend(fell);
            self.older.retain(|m| !now.contains(&name(m)));
        }
        let before: HashMap<Name, _> = self
            .latest
            .iter()
            .map(|m| (name(m), &m.reactions))
            .collect();
        if !first_time
            && !cx.reduce_motion()
            && self.model.read(cx).settings.animations
            && let Some(pulse) = latest.iter().rev().find_map(|m| {
                let previous = before.get(&name(m))?;
                let kind = super::reactions::added(previous, &m.reactions)?;
                Some((name(m), kind, std::time::Instant::now()))
            })
        {
            self.reaction_motion = Some(pulse);
        }
        let fresh: Vec<&MessageItem> = if first_time {
            Vec::new()
        } else {
            latest
                .iter()
                .filter(|m| !before.contains_key(&name(m)))
                .collect()
        };
        let incoming = fresh.iter().filter(|m| !m.mine).count();
        let mine = fresh.iter().any(|m| m.mine);
        // An album's first message owns the visible row. Later photos populate
        // its grid without starting the animation over.
        if let Some(last) = latest
            .iter()
            .rev()
            .find(|m| !crate::rich::hidden(m))
            .filter(|m| !before.contains_key(&name(m)))
        {
            let local = if matches!(last.body, songbird_session::MessageBody::Text { .. }) {
                last.sent_ms.wrapping_sub(self.text_submitted_ms) < 2_000
            } else if self.is_group(cx) {
                matches!(last.status, Status::Sending | Status::Sent)
            } else {
                last.status == Status::Sending || last.sent_ms == last.stored_ms
            };
            self.send_motion = (!first_time
                && !cx.reduce_motion()
                && self.list.is_following_tail()
                && self.model.read(cx).settings.animations
                && last.mine
                && !last.edited
                && local
                && crate::design::time::now_ms().abs_diff(last.sent_ms) < 2_000)
                .then(|| super::bubble::SendMotion::new(last, self.field_bounds.get()));
        }
        for message in &fresh {
            self.typing.retain(|(who, _)| *who != message.author);
        }
        self.latest = latest;
        self.notices = notices;

        if self.unread_wait > 0 && !self.latest.is_empty() {
            let nth = usize::try_from(self.unread_wait).unwrap_or(usize::MAX);
            self.unread = self
                .latest
                .iter()
                .rev()
                .filter(|m| !m.mine)
                .nth(nth.saturating_sub(1))
                .or_else(|| self.latest.iter().find(|m| !m.mine))
                .map(name);
        }
        if incoming > 0 {
            if !self.list.is_following_tail() {
                self.unseen += u32::try_from(incoming).unwrap_or(1);
            }
            self.read_pending = true;
        }
        if mine {
            self.unread = None;
        }
        let authors: HashSet<[u8; 16]> = self
            .latest
            .iter()
            .filter(|m| !m.mine)
            .map(|m| m.author)
            .collect();
        for author in authors {
            self.learn_name(author, cx);
        }
        self.lay(cx);
        if self.unread_wait > 8 {
            // Many unread: the list opens at the first of them.
            if let Some(row) = self.keys.iter().position(|k| *k == Key::Unread) {
                self.list.scroll_to(ListOffset {
                    item_ix: row,
                    offset_in_item: px(0.),
                });
            }
        }
        if !self.latest.is_empty() {
            self.unread_wait = 0;
        }
        if mine {
            self.list.set_follow_mode(FollowMode::Tail);
            self.unseen = 0;
        }
        self.count_readers(cx);
        if let Some(target) = self.seeking {
            self.reveal_message(target, cx);
        }
    }

    /// Whether the person can see this chat's newest messages: its window is in front, the
    /// list is at its end, the app isn't locked and no page covers the conversation. Only then
    /// are new messages marked read (iOS marks read only while the end of the list shows and
    /// the app is active).
    fn looking(&self, window: &Window, cx: &mut Context<Self>) -> bool {
        window.is_window_active()
            && self.list.is_following_tail()
            && !crate::lock::is_locked(cx)
            && (self.standalone
                || !nav::conversation_covered(f32::from(window.viewport_size().width), cx))
    }

    /// Lays the rows out again and tells the list what changed.
    pub(super) fn lay(&mut self, cx: &mut Context<Self>) {
        self.items = self.older.iter().chain(&self.latest).cloned().collect();
        let (keys, new) = rows::build(&rows::Parts {
            messages: &self.items,
            notices: &self.notices,
            changes: &self.changes,
            calls: &self.calls,
            unread: self.unread,
            whole: self.whole(),
            typing: !self.typing.is_empty(),
        });
        let (range, count) = rows::splice(&self.keys, &keys);
        let head = range.start;
        let tail = self.keys.len() - range.end;
        // Rows that stay but changed (a reaction, a receipt) may have another height.
        let mut changed: Vec<usize> = (0..head)
            .filter(|&i| self.rows.get(i) != new.get(i))
            .collect();
        changed.extend((1..=tail).filter_map(|back| {
            let (was, is) = (
                self.rows.len().checked_sub(back)?,
                new.len().checked_sub(back)?,
            );
            (self.rows.get(was) != new.get(is)).then_some(is)
        }));
        if !range.is_empty() || count > 0 {
            self.list.splice(range, count);
        }
        for row in changed {
            self.list.remeasure_items(row..row + 1);
        }
        self.keys = keys;
        self.rows = new;
        let here: HashSet<Name> = self.items.iter().map(name).collect();
        self.message_focus.retain(|n, _| here.contains(n));
        self.selected.retain(|n| here.contains(n));
        cx.notify();
    }

    /// Reads the page before the oldest message shown.
    pub(super) fn load_older(&mut self, limit: u32, cx: &mut Context<Self>) {
        let resting = self
            .older_failed
            .is_some_and(|at| at.elapsed() < OLDER_AGAIN);
        if self.loading_older || resting || self.whole() {
            return;
        }
        let Some(before) = self.items.first().map(|m| m.sent_ms) else {
            return;
        };
        self.loading_older = true;
        let chat = self.chat;
        run(
            cx,
            move |core| async move { core.messages(chat, Some(before), limit).await },
            move |this, page: Result<Vec<MessageItem>, CoreError>, cx| {
                this.loading_older = false;
                match page {
                    Ok(page) => {
                        this.older_failed = None;
                        if page.len() < usize::try_from(limit).unwrap_or(usize::MAX) {
                            this.exhausted = true;
                        }
                        let here: HashSet<Name> = this.items.iter().map(name).collect();
                        let mut page: Vec<MessageItem> = page
                            .into_iter()
                            .filter(|m| !here.contains(&name(m)))
                            .collect();
                        let authors: HashSet<[u8; 16]> =
                            page.iter().filter(|m| !m.mine).map(|m| m.author).collect();
                        page.append(&mut this.older);
                        this.older = page;
                        for author in authors {
                            this.learn_name(author, cx);
                        }
                        this.lay(cx);
                        if let Some(target) = this.seeking {
                            this.reveal_message(target, cx);
                        }
                    }
                    Err(e) => {
                        log::warn!("reading older messages failed: {e}");
                        this.older_failed = Some(std::time::Instant::now());
                        this.seeking = None;
                        cx.notify();
                    }
                }
            },
        );
    }

    /// Asks the core, once, what `author` is called (groups show it over each run).
    pub(super) fn learn_name(&mut self, author: [u8; 16], cx: &mut Context<Self>) {
        if self.names.contains_key(&author) {
            return;
        }
        self.names.insert(author, String::new());
        run(
            cx,
            move |core| async move { core.known(author).await },
            move |this, known: Result<Known, CoreError>, cx| {
                if let Ok(known) = known {
                    if author == this.chat {
                        this.peer_status = known.status;
                    }
                    let name = if known.name.is_empty() {
                        known.username.clone()
                    } else {
                        known.name
                    };
                    if !name.is_empty() {
                        this.names.insert(author, name);
                    }
                    if !known.username.is_empty() {
                        this.usernames.insert(author, known.username);
                    }
                    cx.notify();
                }
            },
        );
    }

    /// Reads the group's members, rules and change log (a group's header, composer and
    /// mentions need them).
    pub(super) fn load_group(&mut self, cx: &mut Context<Self>) {
        if !self.is_group(cx) {
            return;
        }
        let chat = self.chat;
        run(
            cx,
            move |core| async move { (core.group_info(chat).await, core.change_log(chat).await) },
            |this,
             (info, log): (Result<GroupInfo, CoreError>, Result<Vec<Change>, CoreError>),
             cx| {
                if let Ok(info) = info {
                    for member in &info.members {
                        if !member.name.is_empty() {
                            this.names.insert(member.account, member.name.clone());
                        }
                    }
                    this.group = Some(info);
                }
                if let Ok(log) = log
                    && log != this.changes
                {
                    this.changes = log;
                    this.lay(cx);
                }
                cx.notify();
            },
        );
    }

    /// Reads the chat's pinned messages (the banner over the list shows them).
    pub(super) fn load_pinned(&mut self, cx: &mut Context<Self>) {
        let chat = self.chat;
        run(
            cx,
            move |core| async move { core.pinned(chat).await },
            |this, pinned: Result<Vec<MessageItem>, CoreError>, cx| {
                if let Ok(pinned) = pinned
                    && pinned != this.pinned
                {
                    this.pinned = pinned;
                    cx.notify();
                }
            },
        );
    }

    /// In a group, counts who has read this account's latest message ("Read by 3").
    fn count_readers(&mut self, cx: &mut Context<Self>) {
        if !self.is_group(cx) {
            return;
        }
        let Some(last) = self.items.iter().rev().find(|m| m.mine) else {
            self.read_by = None;
            return;
        };
        let target = name(last);
        let (author, id) = target;
        run(
            cx,
            move |core| async move { core.receipts(author, id).await },
            move |this, times: Result<Vec<songbird_session::ReceiptTimes>, CoreError>, cx| {
                if let Ok(times) = times {
                    let readers = times
                        .iter()
                        .filter(|t| matches!(t.level, Status::Read | Status::Played))
                        .count();
                    if this.read_by != Some((target, readers)) {
                        this.read_by = Some((target, readers));
                        this.lay_row(target, cx);
                    }
                }
            },
        );
    }

    /// A row's content changed without its message changing: it is measured again.
    pub(super) fn lay_row(&mut self, target: Name, cx: &mut Context<Self>) {
        if let Some(row) = self.keys.iter().position(|k| *k == Key::Message(target)) {
            self.list.remeasure_items(row..row + 1);
        }
        cx.notify();
    }

    /// The chat list or the settings changed.
    fn model_changed(&mut self, cx: &mut Context<Self>) {
        let (item, enter_sends) = {
            let model = self.model.read(cx);
            (model.chat(self.chat).cloned(), model.settings.enter_sends)
        };
        if enter_sends != self.enter_sends {
            self.enter_sends = enter_sends;
            self.composer
                .update(cx, |state, cx| state.set_submit_on_enter(enter_sends, cx));
        }
        if item != self.item {
            let was_group = self
                .item
                .as_ref()
                .is_some_and(|c| c.kind != ChatKind::Direct);
            let said = |c: &Option<ChatItem>| {
                c.as_ref()
                    .map(|c| (c.last_ms, c.preview.clone(), c.last_status, c.unread))
            };
            let moved = said(&item) != said(&self.item);
            self.item = item;
            if self.paged && moved {
                self.read_latest(cx);
            }
            if !was_group && self.group.is_none() {
                self.load_group(cx);
            }
        }
        cx.notify();
    }

    /// Something arrived.
    fn heard(&mut self, event: &CoreEvent, cx: &mut Context<Self>) {
        if let CoreEvent::ProfileRefreshed(account) = event
            && *account == self.chat
        {
            self.peer_status = None;
            self.names.remove(account);
            self.learn_name(*account, cx);
            cx.notify();
        }
        let CoreEvent::Received(received) = event else {
            return;
        };
        match received {
            Received::Typing { account, started } if *account == self.chat => {
                self.typing_sign(*account, *started, cx);
            }
            Received::GroupTyping {
                account,
                started,
                group,
            } if *group == self.chat => {
                self.learn_name(*account, cx);
                self.typing_sign(*account, *started, cx);
            }
            Received::Nudge { account } if *account == self.chat => {
                let on = self.model.read(cx).settings.nudges;
                if on {
                    self.shakes += 1;
                    cx.notify();
                }
            }
            Received::Reaction { author, id, .. }
            | Received::Edited { author, id, .. }
            | Received::Deleted { author, id }
            | Received::PollChanged { author, id }
            | Received::LiveLocation { author, id, .. }
            | Received::LocationDeclined { author, id, .. } => {
                self.refresh_one((*author, *id), cx);
                if self.paged {
                    self.read_latest(cx);
                }
            }
            Received::Status { id, .. } => {
                if let Some(target) = self.older.iter().find(|m| m.id == *id).map(name) {
                    self.refresh_one(target, cx);
                }
                if self.paged {
                    self.read_latest(cx);
                }
                self.count_readers(cx);
            }
            Received::Pinned {
                chat, author, id, ..
            } if *chat == self.chat => {
                self.refresh_one((*author, *id), cx);
                self.refresh(cx);
            }
            Received::TimerChanged { chat, .. } if *chat == self.chat => self.refresh(cx),
            Received::Message(row) if row.chat == self.chat && self.paged => self.read_latest(cx),
            Received::Joined { group }
            | Received::RemovedFromGroup { group }
            | Received::GroupUpdated { group, .. }
                if *group == self.chat =>
            {
                self.load_group(cx);
            }
            _ => {}
        }
    }

    /// Every 30 seconds while the view is open, a live location on screen is drawn again: its
    /// "updated 2 min ago", and its end, which passes on this clock too.
    fn tick_live(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(crate::rich::LIVE_REFRESH)
                    .await;
                let alive = this.update(cx, |this, cx| {
                    let live = this.items.iter().any(|m| {
                        matches!(
                            m.body,
                            songbird_session::MessageBody::Location { live: Some(_), .. }
                        )
                    });
                    let expired = this
                        .peer_status
                        .as_ref()
                        .is_some_and(|s| !s.live_at(crate::design::time::now_ms()));
                    if expired {
                        this.peer_status = None;
                    }
                    if live || expired {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Someone started or stopped typing. A sign that isn't followed by another, or by their
    /// message, ends by itself.
    fn typing_sign(&mut self, who: [u8; 16], started: bool, cx: &mut Context<Self>) {
        if self.model.read(cx).me() == Some(who) {
            return;
        }
        if started {
            self.learn_name(who, cx);
        }
        let was = !self.typing.is_empty();
        self.typing.retain(|(account, _)| *account != who);
        if started {
            self.turn += 1;
            let turn = self.turn;
            self.typing.push((who, turn));
            // PROTOCOL §5.7: "typing" shows until 15 seconds after the last "started".
            self.later(Duration::from_secs(15), cx, move |this, cx| {
                let before = this.typing.len();
                this.typing.retain(|entry| *entry != (who, turn));
                if this.typing.len() != before {
                    this.typing_changed(cx);
                }
            });
        }
        if was != !self.typing.is_empty() {
            self.typing_changed(cx);
        } else {
            cx.notify();
        }
    }

    fn typing_changed(&mut self, cx: &mut Context<Self>) {
        self.lay(cx);
    }

    /// Runs `then` on this view after `wait`.
    pub(super) fn later(
        &mut self,
        wait: Duration,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _gone = this.update(cx, |this, cx| then(this, cx));
        })
        .detach();
    }

    // ---------------------------------------------------------------- showing a message

    /// Scrolls to a message and flashes it; reads older pages until it is there.
    pub(super) fn reveal_message(&mut self, target: Name, cx: &mut Context<Self>) {
        if let Some(row) = self.keys.iter().position(|k| *k == Key::Message(target)) {
            self.seeking = None;
            let in_view = self.list.item_is_above_viewport(row) == Some(false)
                && self.list.item_is_below_viewport(row) == Some(false);
            if !in_view {
                self.list.scroll_to(ListOffset {
                    item_ix: row.saturating_sub(1),
                    offset_in_item: px(0.),
                });
            }
            self.turn += 1;
            let turn = self.turn;
            self.flashed = Some((target, turn));
            self.current = Some(target);
            self.later(Duration::from_millis(1600), cx, move |this, cx| {
                if this.flashed == Some((target, turn)) {
                    this.flashed = None;
                    cx.notify();
                }
            });
            cx.notify();
            return;
        }
        if !self.loaded {
            self.seeking = Some(target);
            return;
        }
        if self.whole() {
            self.seeking = None;
            toast::show("That message is no longer in this chat.", cx);
            return;
        }
        if self
            .older_failed
            .is_some_and(|at| at.elapsed() < OLDER_AGAIN)
        {
            self.seeking = None;
            toast::show("Couldn't read older messages. Try again in a moment.", cx);
            return;
        }
        if self.seeking == Some(target) {
            self.load_older(SEEK_PAGE, cx);
            return;
        }
        // Before reading far back, ask whether it is still there at all.
        self.seeking = Some(target);
        let (author, id) = target;
        let chat = self.chat;
        run(
            cx,
            move |core| async move { core.message(author, id).await },
            move |this, found: Result<Option<MessageItem>, CoreError>, cx| {
                if this.seeking != Some(target) {
                    return;
                }
                if matches!(found, Ok(Some(ref m)) if m.chat == chat) {
                    this.load_older(SEEK_PAGE, cx);
                } else {
                    this.seeking = None;
                    toast::show("That message is no longer in this chat.", cx);
                }
            },
        );
    }

    /// Back to the newest message.
    pub(super) fn jump_to_latest(&mut self, cx: &mut Context<Self>) {
        self.list.set_follow_mode(FollowMode::Tail);
        self.unseen = 0;
        cx.notify();
    }

    // ---------------------------------------------------------------- keys

    /// A key, before anything else hears it: Escape closes the topmost layer, Up edits this
    /// account's last text when nothing is written, Page Up and Page Down scroll the
    /// messages, and Find searches this chat.
    fn key(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A message row keeps the keyboard even while scrolled out of what is drawn, and
        // nothing may be focused once a focused row went away: the keys are still the
        // conversation's, and it takes the keyboard back where nothing has it.
        let focused = window.focused(cx);
        let lost = focused.is_none();
        let on_row = focused.is_some_and(|f| self.message_focus.values().any(|h| *h == f));
        if window.window_handle() != self.window
            || !(lost || on_row || self.focus.contains_focused(window, cx))
            || overlay::is_open(window, cx)
            || !self.unlocked
            // A page or the info page over it has the keys, Escape going back from it.
            || (!self.standalone && nav::conversation_covered(f32::from(window.viewport_size().width), cx))
        {
            return;
        }
        if lost {
            window.focus(&self.focus, cx);
        }
        let keystroke = &event.keystroke;
        let mods = keystroke.modifiers;
        let plain = !(mods.control || mods.alt || mods.platform || mods.function);
        let handled = match keystroke.key.as_str() {
            "up" | "down" | "left" | "right" | "enter" | "tab" | "escape"
                if plain && !mods.shift && self.suggest.is_some() =>
            {
                self.suggest_key(keystroke.key.as_str(), window, cx)
            }
            "escape" if plain && !mods.shift => self.escape(window, cx),
            "backspace" if plain && !mods.shift && self.converted.is_some() => {
                self.undo_smiley(window, cx)
            }
            "up" | "down" | "enter" | "tab" if plain && !mods.shift && self.mention.is_some() => {
                self.mention_key(keystroke.key.as_str(), window, cx)
            }
            "up" if plain && !mods.shift => self.edit_last(window, cx),
            "pageup" | "pagedown" if plain => {
                let height = self.list.viewport_bounds().size.height;
                let page = height * 0.85;
                // At the bottom the list's offset names its bottom edge (no anchor yet), and
                // scroll_by counts from a top edge: start a viewport higher.
                let at_end = self.list.logical_scroll_top().item_ix >= self.keys.len();
                let distance = match (keystroke.key.as_str(), at_end) {
                    ("pageup", true) => -(page + height),
                    ("pageup", false) => -page,
                    (_, true) => px(0.),
                    _ => page,
                };
                if distance != px(0.) {
                    self.list.scroll_by(distance);
                    // scroll_to makes the new offset the list's own and stops the tail
                    // following, which comes back at the bottom.
                    let top = self.list.logical_scroll_top();
                    self.list.scroll_to(top);
                }
                cx.notify();
                true
            }
            "f" if mods.secondary(cx) && !mods.shift && !mods.alt => {
                self.open_search(window, cx);
                true
            }
            _ => false,
        };
        if handled {
            cx.stop_propagation();
        }
    }

    /// Closes the topmost layer; says whether there was one.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.menu.is_some() {
            self.close_menu(window, cx);
        } else if self.mention.is_some() {
            self.mention = None;
        } else if self.selecting {
            self.stop_selecting(cx);
        } else if self.search.is_some() {
            self.close_search(window, cx);
        } else if self.editing.is_some() || self.reply.is_some() {
            self.cancel_bar(window, cx);
        } else if !self.standalone
            && !crate::shell::root::is_wide(window)
            && nav::current_chat(cx) == Some(self.chat)
        {
            nav::close_chat(cx);
        } else {
            return false;
        }
        cx.notify();
        true
    }

    /// The view is going away: what was written is kept as the draft.
    fn closed(&mut self, cx: &mut App) {
        let chat = self.chat;
        let stop_typing = self.typing_sent;
        let written = self.composer.read(cx).value().to_string();
        let touched = self.drafted.holds(&written);
        let draft = if self.editing.is_some() {
            self.set_aside.clone()
        } else {
            written
        };
        crate::core::model::send(
            cx,
            move |core| async move {
                if stop_typing {
                    let _sent = core.typing(chat, false).await;
                }
                if touched {
                    core.set_draft(chat, draft).await
                } else {
                    Ok(())
                }
            },
            |saved, _| {
                if let Err(e) = saved {
                    log::warn!("the draft wasn't saved: {e}");
                }
            },
        );
    }

    /// Files were dropped on the conversation.
    fn dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging = false;
        let paths = paths.paths().to_vec();
        if !paths.is_empty() && self.can_send(cx) {
            crate::rich::send_files(self.chat, paths, window, cx);
        }
        cx.notify();
    }
}

impl Render for Conversation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let wide = crate::shell::root::is_wide(window);
        // A drag that left the window without dropping ends with no event here.
        if self.dragging && !cx.has_active_drag() {
            self.dragging = false;
        }
        if std::mem::take(&mut self.focus_composer) {
            self.composer
                .update(cx, |state, cx| state.focus(window, cx));
        }
        if self.list.is_following_tail() {
            self.unseen = 0;
        }
        if self.read_pending && self.looking(window, cx) {
            self.read_pending = false;
            let chat = self.chat;
            attempt(
                cx,
                "Couldn't mark the chat as read",
                move |core| async move { core.mark_read(chat).await },
            );
        }
        let Some(chat) = self.chat_item(cx).cloned() else {
            return div()
                .id("conversation")
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(c(l.p.chat_bg))
                .child(empty_state(
                    Icon::Chats,
                    "Chat not found",
                    "This chat isn't on this device any more.",
                    None,
                    l,
                ))
                .into_any_element();
        };
        let ink = self.ink(l, cx);
        if !self.unlocked {
            return self.locked(&chat, ink, l, wide, cx).into_any_element();
        }

        let header = self.header(&chat, ink, l, wide, window, cx);
        let pinned = self.pinned_bar(ink, l, cx);
        let foot = self.foot(&chat, ink, l, wide, window, cx);
        let jump = self.jump(l, cx);
        let menu = self.message_menu(l, cx);
        let drop_target = self.drop_target(&chat, l);
        let messages = list(
            self.list.clone(),
            cx.processor(move |this: &mut Self, index: usize, window, cx| {
                this.row(index, wide, window, cx)
            }),
        )
        .size_full();
        let shake = self.shakes;
        let reduced = !self.model.read(cx).settings.animations;
        // The chat's scene, behind the messages only.
        let under = super::live::Under {
            canvas: ink.canvas,
            tint: ink.wallpaper,
        };
        let scene = super::scene::behind(self.chat, &mut self.scene_player, under, window, cx);

        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .children(pinned)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .children(scene)
                    .child(
                        div()
                            .id("messages")
                            .role(Role::List)
                            .aria_label("Messages")
                            .size_full()
                            .child(messages),
                    )
                    .children(jump),
            )
            .child(foot);
        let scene = self
            .chat_item(cx)
            .and_then(|chat| chat.state.scene)
            .and_then(|pack| crate::rich::chat_scene(pack, cx));
        div()
            .id("conversation")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(c(ink.canvas))
            .when_some(ink.wallpaper, |el, tint| {
                el.child(div().absolute().inset_0().bg(c(tint)))
            })
            .children(scene)
            .drag_over::<ExternalPaths>(|style, _, _, _| style)
            .on_drag_move(cx.listener(
                |this, event: &gpui_kit::DragMoveEvent<ExternalPaths>, _, cx| {
                    let over = event.bounds.contains(&event.event.position);
                    if over != this.dragging {
                        this.dragging = over;
                        cx.notify();
                    }
                },
            ))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.dropped(paths, window, cx)
            }))
            .child(super::parts::shaken(
                div().relative().size_full().child(body),
                shake,
                reduced,
            ))
            .children(menu)
            .children(drop_target)
            .into_any_element()
    }
}
