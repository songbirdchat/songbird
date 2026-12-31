//! What deserves a notification, decided on the device.
//! The server never learns which chats are muted or what the user turned off; it only
//! wakes the device. The core decides and hands the app a [`Notice`] on the event broadcast; the
//! app shows it with the system (and the iOS extension, which can't run the core, mirrors the
//! same rules from the App Group preferences).
//!
//! The rules: a message notifies when its kind is on (direct or group), the chat isn't muted and
//! the user isn't reading it; a reaction to one of the user's own messages likewise, under its
//! own switches; a call rings
//! even in a muted chat or an open one (it needs an answer), unless calls are off. Hiding
//! notification content (or a locked chat) shows only "Songbird" and "New message".

use std::sync::atomic::{AtomicBool, Ordering};

use songbird_app_core::messenger::Received;

use crate::actor::Core as Messenger;

use crate::chats::{self, ChatKind};
use crate::group_wakes;
use crate::profile;
use crate::records::Records;
use crate::settings::Settings;
use crate::views::Views;
use crate::wire;

/// What a notice is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Message,
    Reaction,
    Call,
}

/// A notification to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The chat it is about (one notice per chat: a newer one replaces the older).
    pub chat: [u8; 16],
    pub kind: NoticeKind,
    pub title: String,
    pub body: String,
    /// No sound (the user turned sounds off, or the tone is "None").
    pub silent: bool,
    /// The sound: the message tone, or the ringtone for a call.
    pub tone: String,
    /// Who it's from, for the sender's photo on the notice (iOS's communication notifications,
    /// Android's `MessagingStyle`): the author of a message or reaction, the caller of a 1:1
    /// call. `None` when the content is hidden, and for a group's call.
    pub from: Option<[u8; 16]>,
    /// Their name, as the title names them in a 1:1 chat; empty when `from` is `None`.
    pub from_name: String,
    /// A group's notice: the group's photo leads, the sender's beside it. `false` when the
    /// content is hidden.
    pub group: bool,
}

/// The title shown when content is hidden.
pub const PRIVATE_TITLE: &str = "Songbird";

/// Something that may deserve a notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Event {
    /// A message from someone else (`sender` named in groups).
    Message { sender: String, preview: String },
    /// Someone reacted to one of the user's messages.
    Reaction { sender: String, emoji: String },
    /// An incoming call.
    Call { video: bool },
}

/// What the rules need to know of the chat.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts a notice follows"
)]
pub(crate) struct ChatFacts {
    pub(crate) id: [u8; 16],
    pub(crate) group: bool,
    pub(crate) title: String,
    pub(crate) tone: String,
    pub(crate) ringtone: String,
    pub(crate) muted: bool,
    pub(crate) locked: bool,
    /// Archived, and kept archived when a message comes (`keep_archived`): such a chat is
    /// out of sight on purpose, so its messages don't call for attention either.
    pub(crate) archived: bool,
}

/// Whether and what to notify for `event` in `chat`; `reading`: the app is in front with this
/// chat open.
pub(crate) fn decide(
    event: &Event,
    chat: &ChatFacts,
    s: &Settings,
    reading: bool,
) -> Option<Notice> {
    let (kind, body) = match event {
        Event::Message { sender, preview } => {
            let on = if chat.group {
                s.notify_groups
            } else {
                s.notify_messages
            };
            if !on || chat.muted || chat.archived || reading {
                return None;
            }
            let body = if chat.group {
                format!("{sender}: {preview}")
            } else {
                preview.clone()
            };
            (NoticeKind::Message, body)
        }
        Event::Reaction { sender, emoji } => {
            let on = if chat.group {
                s.reactions_groups
            } else {
                s.reactions_messages
            };
            if !on || chat.muted || chat.archived || reading {
                return None;
            }
            (
                NoticeKind::Reaction,
                format!("{sender} reacted {emoji} to your message"),
            )
        }
        Event::Call { video } => {
            if !s.notify_calls {
                return None;
            }
            let what = if *video { "video" } else { "voice" };
            (NoticeKind::Call, format!("Incoming {what} call"))
        }
    };
    let (title, body) = if hides_content(s, chat) {
        let generic = if kind == NoticeKind::Call {
            "Incoming call"
        } else {
            "New message"
        };
        (PRIVATE_TITLE.to_owned(), generic.to_owned())
    } else {
        (chat.title.clone(), body)
    };
    let custom = if !chat.tone.is_empty() {
        &chat.tone
    } else if chat.group && !s.group_tone.is_empty() {
        &s.group_tone
    } else {
        &s.message_tone
    };
    let tone = if kind == NoticeKind::Call {
        if chat.ringtone.is_empty() || hides_content(s, chat) {
            s.ringtone.clone()
        } else {
            chat.ringtone.clone()
        }
    } else if hides_content(s, chat) && custom != "None" {
        // Hide identifying tones together with names. Silence always wins.
        s.message_tone.clone()
    } else {
        custom.clone()
    };
    Some(Notice {
        chat: chat.id,
        kind,
        title,
        body,
        silent: !s.notify_sound || tone == "None",
        tone,
        from: None,
        from_name: String::new(),
        group: false,
    })
}

/// With the app lock on, a notice shows neither who nor what: the person put
/// the app's content behind a passcode, and a banner, the lock screen or the system's
/// notification store would otherwise hold it outside the lock. Hidden content, or a locked
/// chat, the same.
fn hides_content(s: &Settings, chat: &ChatFacts) -> bool {
    s.hide_notification_content || chat.locked || s.app_lock
}

/// Whether the app is in front (the app says so as it comes and goes).
#[derive(Debug, Default)]
pub(crate) struct Focus(AtomicBool);

impl Focus {
    pub(crate) fn set(&self, focused: bool) {
        self.0.store(focused, Ordering::Relaxed);
    }

    pub(crate) fn get(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The chat's facts and the sender's name, read on the actor.
fn facts(
    m: &Messenger,
    records_muted: bool,
    archived: bool,
    chat: &[u8; 16],
    sender: &[u8; 16],
) -> Option<(ChatFacts, String)> {
    let names = profile::people(m);
    let locked = chats::locked(m).ok()?;
    // Someone can call with no chat here: it was deleted, or nobody wrote yet.
    let group = m.is_group(chat);
    let title = if group {
        let t = m.group_title(chat).unwrap_or_default();
        if t.trim().is_empty() {
            "Group".to_owned()
        } else {
            t
        }
    } else {
        profile::display_name(&names, chat)
    };
    Some((
        ChatFacts {
            id: *chat,
            group,
            title,
            tone: String::new(),
            ringtone: String::new(),
            muted: records_muted,
            locked: locked.contains(&wire::hex(chat)),
            archived,
        },
        profile::display_name(&names, sender),
    ))
}

/// How old a message may be and still raise a notice while the app is in front.
const CATCH_UP_MS: u64 = 60_000;

/// Whether a message is one the app catches up on as it comes to the front (it waited on the
/// server while this device was away): with the app open, the list shows it; a banner
/// for each, moments after opening, only repeats what the push already said. Away from the
/// front every message still notifies, late or not.
fn caught_up(focused: bool, sent_ms: u64, now_ms: u64) -> bool {
    focused && now_ms.saturating_sub(sent_ms) > CATCH_UP_MS
}

/// The notice `r` deserves, if any (a message from someone else, a reaction to one of this
/// account's messages).
pub(crate) async fn for_received(
    actor: &crate::actor::Actor,
    records: &Records,
    views: &Views,
    focus: &Focus,
    r: &Received,
) -> Option<Notice> {
    let me = actor.with(|m| m.local().account).await.ok()?;
    let (chat, sender, event) = match r {
        Received::Message(row) if row.author != me => {
            if caught_up(focus.get(), row.sent_ms, wire::now_ms()) {
                return None;
            }
            (
                row.chat,
                row.author,
                Event::Message {
                    sender: String::new(),
                    preview: crate::conversation::notice(row),
                },
            )
        }
        Received::Reaction {
            author,
            id,
            reactor,
            emoji,
        } if *author == me && *reactor != me && !emoji.is_empty() => {
            let (author, id) = (*author, *id);
            let chat = actor
                .with(move |m| m.store.message(&author, &id).ok().flatten().map(|r| r.chat))
                .await
                .ok()
                .flatten()?;
            (
                chat,
                *reactor,
                Event::Reaction {
                    sender: String::new(),
                    emoji: emoji.clone(),
                },
            )
        }
        _ => return None,
    };
    notice(actor, records, views, focus, chat, sender, event).await
}

/// The notice for an incoming call from `peer` (1:1) or in `group`.
pub(crate) async fn for_call(
    actor: &crate::actor::Actor,
    records: &Records,
    views: &Views,
    focus: &Focus,
    chat: [u8; 16],
    video: bool,
) -> Option<Notice> {
    notice(
        actor,
        records,
        views,
        focus,
        chat,
        chat,
        Event::Call { video },
    )
    .await
}

async fn notice(
    actor: &crate::actor::Actor,
    records: &Records,
    views: &Views,
    focus: &Focus,
    chat: [u8; 16],
    sender: [u8; 16],
    event: Event,
) -> Option<Notice> {
    // A supervised child's quiet hours: nothing notifies, calls included.
    let quiet = actor
        .with(|m| crate::supervision::quiet_at(&m.store, wire::now_ms()))
        .await
        .unwrap_or(false);
    if quiet {
        return None;
    }
    let state = chats::states(records).remove(&chat).unwrap_or_default();
    let muted = state.muted_at(chats::now_ms());
    let archived = state.archived && views.settings.get().keep_archived;
    let (mut facts, name) = actor
        .with(move |m| facts(m, muted, archived, &chat, &sender))
        .await
        .ok()
        .flatten()?;
    facts.tone = state.tone;
    facts.ringtone = state.ringtone;
    let from_name = name.clone();
    let event = match event {
        Event::Message { preview, .. } => Event::Message {
            sender: name,
            preview,
        },
        Event::Reaction { emoji, .. } => Event::Reaction {
            sender: name,
            emoji,
        },
        call @ Event::Call { .. } => call,
    };
    let reading = focus.get() && views.conversation.get().chat == Some(chat);
    let settings = views.settings.get();
    let mut n = decide(&event, &facts, &settings, reading)?;
    with_sender(&mut n, &facts, &settings, sender, from_name);
    Some(n)
}

/// Names who a shown notice is from (their photo goes on it); a hidden one stays anonymous. A
/// group's call is the group's, not one member's.
fn with_sender(n: &mut Notice, chat: &ChatFacts, s: &Settings, sender: [u8; 16], name: String) {
    if hides_content(s, chat) || (chat.group && n.kind == NoticeKind::Call) {
        return;
    }
    n.from = Some(sender);
    n.from_name = name;
    n.group = chat.group;
}

/// The badge: unread messages in the chats the list shows at once — not muted, archived, blocked,
/// locked (hidden behind the lock), message requests (strangers don't get to raise the
/// count) or channels. A chat marked unread counts one when nothing in it is.
#[must_use]
pub(crate) fn badge(list: &[chats::ChatItem]) -> u32 {
    list.iter()
        .filter(|c| {
            !c.muted
                && !c.state.archived
                && !c.blocked
                && !c.locked
                && !c.request
                && c.kind != ChatKind::Channel
        })
        .map(|c| c.unread.max(u32::from(c.state.marked_unread)))
        .sum()
}

impl crate::core::Core {
    /// The app came to the front (`true`) or went away: a chat open in front isn't notified.
    pub fn set_app_focused(&self, focused: bool) {
        let views = &self.shared().views;
        if views.focus.get() == focused {
            return;
        }
        views.focus.set(focused);
        views.wakes.moved(focused);
        // Gone away: the sealed sends' burst connection ends.
        if !focused {
            crate::http::end_bursts(&self.shared().bursts);
        }
        // The presence rules spawn on the core's runtime, never the caller's thread.
        views.presence.set_focused(focused);
    }

    /// The app was put away and is about to stop this core. Answers once it may: when this phone
    /// has left its groups the addresses they wake it at, or couldn't within a few seconds.
    pub async fn put_away(&self) {
        self.set_app_focused(false);
        // Nothing is left with a server whose push key this app doesn't know.
        let leaves =
            |s: std::sync::Arc<crate::core::Session>| group_wakes::push_key(s.net.endpoint());
        if self.session().ok().and_then(leaves).is_some() {
            self.shared().views.wakes.put_away().await;
        }
    }

    /// The app icon's badge: unread messages in chats that aren't muted or archived.
    #[must_use]
    pub fn badge(&self) -> u32 {
        badge(&self.shared().views.chats.get())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_waited_on_the_server_raises_no_banner_once_the_app_is_open() {
        let now = 10_000_000;
        assert!(caught_up(true, now - 5 * 60_000, now));
        assert!(
            !caught_up(true, now - 2_000, now),
            "a fresh one still shows"
        );
        assert!(
            !caught_up(false, now - 5 * 60_000, now),
            "away, a late one still notifies"
        );
        assert!(
            !caught_up(true, now + 5_000, now),
            "a sender's clock ahead of ours"
        );
    }

    fn chat(group: bool, muted: bool) -> ChatFacts {
        ChatFacts {
            id: [7; 16],
            group,
            title: "Ana".into(),
            tone: String::new(),
            ringtone: String::new(),
            muted,
            locked: false,
            archived: false,
        }
    }

    fn msg(text: &str) -> Event {
        Event::Message {
            sender: "Ana".into(),
            preview: text.into(),
        }
    }

    #[test]
    fn a_message_notifies_with_its_chat_and_text() {
        let s = Settings::default();
        let n = decide(&msg("hi"), &chat(false, false), &s, false).unwrap();
        assert_eq!((n.title.as_str(), n.body.as_str()), ("Ana", "hi"));
        assert_eq!(n.kind, NoticeKind::Message);
        assert_eq!(n.tone, s.message_tone);
        let g = decide(&msg("hi"), &chat(true, false), &s, false).unwrap();
        assert_eq!(g.body, "Ana: hi", "groups name the sender");
    }

    #[test]
    fn tones_respect_conversation_type_privacy_and_silence() {
        let mut s = Settings {
            group_tone: "Pip".into(),
            ..Settings::default()
        };
        let mut c = chat(true, false);
        assert_eq!(decide(&msg("hi"), &c, &s, false).unwrap().tone, "Pip");
        c.locked = true;
        s.group_tone = "None".into();
        assert!(decide(&msg("hi"), &c, &s, false).unwrap().silent);
        c.locked = false;
        for group in [true, false] {
            c.group = group;
            c.tone = "Flutter".into();
            assert_eq!(decide(&msg("hi"), &c, &s, false).unwrap().tone, "Flutter");
            assert_eq!(
                decide(&Event::Call { video: false }, &c, &s, false)
                    .unwrap()
                    .tone,
                s.ringtone
            );
            c.ringtone = "Robin".into();
            assert_eq!(
                decide(&Event::Call { video: true }, &c, &s, false)
                    .unwrap()
                    .tone,
                "Robin"
            );
            c.locked = true;
            assert_eq!(
                decide(&Event::Call { video: true }, &c, &s, false)
                    .unwrap()
                    .tone,
                s.ringtone
            );
            c.ringtone.clear();
            c.locked = false;
            s.notify_sound = false;
            assert!(decide(&msg("hi"), &c, &s, false).unwrap().silent);
            s.notify_sound = true;
            c.locked = true;
            assert_eq!(
                decide(&msg("hi"), &c, &s, false).unwrap().tone,
                s.message_tone
            );
            c.tone = "None".into();
            assert!(decide(&msg("hi"), &c, &s, false).unwrap().silent);
            c.locked = false;
        }
    }

    #[test]
    fn muted_open_or_switched_off_chats_stay_quiet() {
        let s = Settings::default();
        assert!(decide(&msg("hi"), &chat(false, true), &s, false).is_none());
        assert!(decide(&msg("hi"), &chat(false, false), &s, true).is_none());
        let off = Settings {
            notify_groups: false,
            ..Settings::default()
        };
        assert!(decide(&msg("hi"), &chat(true, false), &off, false).is_none());
        assert!(decide(&msg("hi"), &chat(false, false), &off, false).is_some());
    }

    #[test]
    fn a_call_rings_even_in_a_muted_open_chat() {
        let s = Settings::default();
        let n = decide(&Event::Call { video: true }, &chat(false, true), &s, true).unwrap();
        assert_eq!(n.body, "Incoming video call");
        assert_eq!(n.tone, s.ringtone);
        let off = Settings {
            notify_calls: false,
            ..Settings::default()
        };
        assert!(
            decide(
                &Event::Call { video: false },
                &chat(false, false),
                &off,
                false
            )
            .is_none()
        );
    }

    #[test]
    fn reactions_follow_their_own_switches() {
        let r = Event::Reaction {
            sender: "Ben".into(),
            emoji: "👍".into(),
        };
        let s = Settings::default();
        let n = decide(&r, &chat(false, false), &s, false).unwrap();
        assert_eq!(n.body, "Ben reacted 👍 to your message");
        // Off in groups by default.
        assert!(decide(&r, &chat(true, false), &s, false).is_none());
    }

    #[test]
    fn the_app_lock_hides_who_and_what() {
        let s = Settings {
            app_lock: true,
            ..Settings::default()
        };
        let n = decide(&msg("secret"), &chat(true, false), &s, false).unwrap();
        assert_eq!(
            (n.title.as_str(), n.body.as_str()),
            (PRIVATE_TITLE, "New message")
        );
        let c = decide(
            &Event::Call { video: false },
            &chat(false, false),
            &s,
            false,
        )
        .unwrap();
        assert_eq!(
            (c.title.as_str(), c.body.as_str()),
            (PRIVATE_TITLE, "Incoming call")
        );
        let r = Event::Reaction {
            sender: "Ben".into(),
            emoji: "👍".into(),
        };
        let n = decide(&r, &chat(false, false), &s, false).unwrap();
        assert_eq!(n.body, "New message");
    }

    #[test]
    fn hidden_content_and_locked_chats_say_only_new_message() {
        let s = Settings {
            hide_notification_content: true,
            notify_sound: false,
            ..Settings::default()
        };
        let n = decide(&msg("secret"), &chat(false, false), &s, false).unwrap();
        assert_eq!(
            (n.title.as_str(), n.body.as_str()),
            (PRIVATE_TITLE, "New message")
        );
        assert!(n.silent);
        let locked = ChatFacts {
            locked: true,
            ..chat(false, false)
        };
        let n = decide(&msg("secret"), &locked, &Settings::default(), false).unwrap();
        assert_eq!(n.body, "New message");
    }

    #[test]
    fn a_shown_notice_names_its_sender_for_the_photo_and_a_hidden_one_never_does() {
        let ben = [9; 16];
        let shown = |c: &ChatFacts, s: &Settings, e: &Event| {
            let mut n = decide(e, c, s, false).unwrap();
            with_sender(&mut n, c, s, ben, "Ben".into());
            n
        };
        let n = shown(&chat(true, false), &Settings::default(), &msg("hi"));
        assert_eq!(
            (n.from, n.from_name.as_str(), n.group),
            (Some(ben), "Ben", true)
        );
        // A group's call is the group's: no one member's photo.
        let call = Event::Call { video: false };
        let n = shown(&chat(true, false), &Settings::default(), &call);
        assert_eq!((n.from, n.group), (None, false));
        let n = shown(&chat(false, false), &Settings::default(), &call);
        assert_eq!(n.from, Some(ben));
        // Hidden content, the app lock or a locked chat: nobody, and not even "a group".
        for (s, c) in [
            (
                Settings {
                    hide_notification_content: true,
                    ..Settings::default()
                },
                chat(true, false),
            ),
            (
                Settings {
                    app_lock: true,
                    ..Settings::default()
                },
                chat(true, false),
            ),
            (
                Settings::default(),
                ChatFacts {
                    locked: true,
                    ..chat(true, false)
                },
            ),
        ] {
            let n = shown(&c, &s, &msg("secret"));
            assert_eq!((n.from, n.from_name.as_str(), n.group), (None, "", false));
        }
    }

    #[test]
    fn a_kept_archived_chat_stays_quiet_but_its_calls_ring() {
        let archived = ChatFacts {
            archived: true,
            ..chat(false, false)
        };
        let s = Settings::default();
        assert!(decide(&msg("hi"), &archived, &s, false).is_none());
        let r = Event::Reaction {
            sender: "Ben".into(),
            emoji: "👍".into(),
        };
        assert!(decide(&r, &archived, &s, false).is_none());
        assert!(decide(&Event::Call { video: false }, &archived, &s, false).is_some());
    }

    fn item(unread: u32) -> chats::ChatItem {
        chats::ChatItem {
            id: [1; 16],
            kind: ChatKind::Direct,
            left_group: false,
            missed: false,
            title: "Ana".into(),
            last_ms: 0,
            preview: String::new(),
            last_mine: false,
            last_status: None,
            unread,
            request: false,
            blocked: false,
            state: chats::ChatState::default(),
            muted: false,
            locked: false,
            draft: String::new(),
            timer_secs: 0,
            verified: false,
            mentions: 0,
            last_author: String::new(),
            last_voice: false,
        }
    }

    #[test]
    fn the_badge_counts_only_what_the_list_shows_at_once() {
        let mut marked = item(0);
        marked.state.marked_unread = true;
        let mut locked = item(4);
        locked.locked = true;
        let mut request = item(5);
        request.request = true;
        let mut archived = item(6);
        archived.state.archived = true;
        let mut muted = item(7);
        muted.muted = true;
        let mut blocked = item(8);
        blocked.blocked = true;
        let mut channel = item(9);
        channel.kind = ChatKind::Channel;
        let list = [
            item(2),
            marked,
            locked,
            request,
            archived,
            muted,
            blocked,
            channel,
            item(0),
        ];
        assert_eq!(badge(&list), 3);
    }
}
