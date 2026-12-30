//! The chat list: every chat, built from the store on the actor, with the state
//! that follows the user across devices (PROTOCOL §10.2) and what stays on this device.
//!
//! - Synced, last writer wins: `c/<account or group, hex>/state` holding
//!   `a=;p=;m=;u=;f=;t=;b=;n=;r=;l=` (archived, pinned, muted until, marked unread, favourite, theme,
//!   bubble colour, notification tone and lists).
//! - A separate `c/<id>/wallpaper` keeps a chat-list edit from clobbering the scene another
//!   device just set. A missing record falls back to the original inline scene.
//! - This device's own: locks (a lock is about who holds the device) and drafts.
//! - Rebuilt after anything that may change it, coalesced ([`crate::views`]).

use std::collections::HashMap;
use std::fmt::Write as _;

use songbird_app_core::store::{MessageRow, Status};

use crate::actor::Core as Messenger;
use crate::core::{Core, CoreError};
use crate::kv;
use crate::observable::Observable;
use crate::profile;
use crate::records::Records;
use crate::wire;

/// Fail closed for operations that must honour local chat locks.
pub(crate) fn locked(m: &Messenger) -> Result<Vec<String>, CoreError> {
    match m.store.secret(kv::key::LOCKED)? {
        None => Ok(vec![]),
        Some(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| CoreError::Invalid("cannot check locked chats")),
    }
}

/// The conversation themes, in the picker's order (a chat's `theme` indexes this).
pub const CHAT_THEMES: [&str; 7] = ["Dusk", "Rose", "Sand", "Moss", "Sea", "Slate", "Night"];

/// A mute that never ends.
pub const MUTED_ALWAYS: u64 = u64::MAX;

/// The most chats pinned at once (as WhatsApp).
pub const MAX_PINNED: usize = 3;

/// What a chat is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatKind {
    /// With one other account.
    Direct,
    /// A group everyone writes in.
    Group,
    /// A group where only admins write.
    Announcement,
    /// A channel: admins post, subscribers read.
    Channel,
}

/// A chat's state that follows the user across devices.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent flags a screen shows"
)]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatState {
    /// Archived.
    pub archived: bool,
    /// Pinned to the top.
    pub pinned: bool,
    /// Muted until (ms since the epoch); 0 not muted, [`MUTED_ALWAYS`] always.
    pub muted_until: u64,
    /// Marked unread by the user.
    pub marked_unread: bool,
    /// A favourite.
    pub favourite: bool,
    /// The conversation theme ([`CHAT_THEMES`]).
    pub theme: u8,
    /// Independent outgoing bubble swatch. Zero inherits the conversation theme.
    pub bubble: u8,
    /// Message alert override. Empty inherits, "None" silences alerts.
    pub tone: String,
    /// Call ringtone override. Empty inherits the device default.
    pub ringtone: String,
    /// The custom lists it is in.
    pub lists: Vec<String>,
    /// The chat scene: an installed Scene pack drawn behind the messages;
    /// `None` for none.
    pub scene: Option<[u8; 16]>,
    /// Which of the pack's pictures (its object; 0 for the first, as before).
    pub scene_object: u32,
    /// How the picture sits behind the messages.
    pub scene_frame: crate::scenes::SceneFrame,
    /// The other person set this scene for both of you.
    pub scene_by_them: bool,
    /// Both people see this scene: set for both, by either of you.
    pub scene_shared: bool,
    /// This account's own scene from before they set theirs: "Use my own" goes back to it.
    pub scene_before: Option<crate::scenes::SceneChoice>,
}

impl ChatState {
    /// The record's value.
    #[must_use]
    pub fn encode(&self) -> String {
        let mut lists = self.lists.clone();
        lists.sort();
        format!(
            "a={};p={};m={};u={};f={};t={};b={};n={};r={};l={}",
            u8::from(self.archived),
            u8::from(self.pinned),
            self.muted_until,
            u8::from(self.marked_unread),
            u8::from(self.favourite),
            self.theme,
            self.bubble,
            self.tone,
            self.ringtone,
            lists
                .iter()
                .map(|l| l.replace([';', ','], " "))
                .collect::<Vec<_>>()
                .join(",")
        ) + &self.wallpaper()
    }

    /// The original inline fields. An empty value is an explicit reset, so that
    /// the pre-migration scene cannot reappear when the wallpaper is removed.
    pub(crate) fn wallpaper(&self) -> String {
        self.scene
            .map(|p| {
                // `so` and `sf` are; an older app reads `s` and shows the first picture.
                use std::fmt::Write as _;
                let mut s = format!(";s={}", wire::hex(&p));
                if self.scene_object != 0 {
                    let _ = write!(s, ";so={}", self.scene_object);
                }
                if self.scene_frame != crate::scenes::SceneFrame::default() {
                    let _ = write!(s, ";sf={}", self.scene_frame.encode());
                }
                if self.scene_by_them {
                    s.push_str(";st=1");
                }
                if self.scene_shared {
                    s.push_str(";sh=1");
                }
                if let Some(b) = &self.scene_before {
                    let _ = write!(s, ";sb={}", b.encode());
                }
                s
            })
            .unwrap_or_default()
    }

    fn apply_wallpaper(&mut self, value: &str) {
        let mut scene = Self::default();
        scene.apply(value);
        self.scene = scene.scene;
        self.scene_object = scene.scene_object;
        self.scene_frame = scene.scene_frame;
        self.scene_shared = scene.scene_shared;
        self.scene_by_them = scene.scene_by_them;
        self.scene_before = scene.scene_before;
    }

    /// Applies a record's value; unknown or bad fields are left alone.
    pub fn apply(&mut self, v: &str) {
        for part in v.split(';') {
            let Some((k, val)) = part.split_once('=') else {
                continue;
            };
            let flag = val == "1";
            match k {
                "a" => self.archived = flag,
                "p" => self.pinned = flag,
                "u" => self.marked_unread = flag,
                "f" => self.favourite = flag,
                "m" => {
                    if let Ok(until) = val.parse::<u64>() {
                        self.muted_until = until;
                    }
                }
                "r" if val.is_empty()
                    || crate::RINGTONES.contains(&val)
                    || crate::sounds::valid_id(val, true) =>
                {
                    val.clone_into(&mut self.ringtone);
                }
                "n" if val.is_empty()
                    || crate::MESSAGE_TONES.contains(&val)
                    || crate::sounds::valid_id(val, false) =>
                {
                    val.clone_into(&mut self.tone);
                }
                "b" => {
                    if let Ok(index) = val.parse::<u8>()
                        && index <= 40
                    {
                        self.bubble = index;
                    }
                }
                "t" => {
                    if let Some(t) = val
                        .parse::<u8>()
                        .ok()
                        .filter(|t| usize::from(*t) < CHAT_THEMES.len())
                    {
                        self.theme = t;
                    }
                }
                "s" => self.scene = wire::unhex_array::<16>(val),
                "so" => {
                    if let Ok(o) = val.parse::<u32>() {
                        self.scene_object = o;
                    }
                }
                "sf" => {
                    if let Some(f) = crate::scenes::SceneFrame::decode(val) {
                        self.scene_frame = f;
                    }
                }
                "st" => self.scene_by_them = flag,
                "sh" => self.scene_shared = flag,
                "sb" => self.scene_before = crate::scenes::SceneChoice::decode(val),
                "l" => {
                    self.lists = val
                        .split(',')
                        .filter(|l| !l.is_empty())
                        .map(str::to_owned)
                        .collect();
                }
                _ => {}
            }
        }
    }

    /// Whether it is muted at `now_ms`.
    #[must_use]
    pub fn muted_at(&self, now_ms: u64) -> bool {
        self.muted_until > now_ms
    }
}

/// A chat's state record key.
fn state_key(chat: &[u8; 16]) -> String {
    format!("c/{}/state", wire::hex(chat))
}

pub(crate) fn wallpaper_key(chat: &[u8; 16]) -> String {
    format!("c/{}/wallpaper", wire::hex(chat))
}

fn forget_state(records: &Records, chat: &[u8; 16]) {
    records.put_many(vec![(state_key(chat), None), (wallpaper_key(chat), None)]);
}

/// Only touch the scene record. The original state remains readable until the
/// first wallpaper edit. This also covers a chat with no other custom settings.
pub(crate) fn edit_wallpaper(
    records: &Records,
    chat: &[u8; 16],
    change: impl FnOnce(&mut ChatState),
) -> bool {
    let key = wallpaper_key(chat);
    let mut state = ChatState::default();
    if let Some(value) = records.get(&key).or_else(|| records.get(&state_key(chat))) {
        state.apply_wallpaper(&value);
    }
    let before = state.wallpaper();
    change(&mut state);
    let after = state.wallpaper();
    if after == before {
        return false;
    }
    records.put(&key, Some(after));
    true
}

/// Changes `chat`'s synced state with `change`, writing its record when it changed (then
/// `true`).
pub(crate) fn edit_state(
    records: &Records,
    chat: &[u8; 16],
    change: impl FnOnce(&mut ChatState) -> Result<(), CoreError>,
) -> Result<bool, CoreError> {
    let key = state_key(chat);
    let mut state = ChatState::default();
    if let Some(v) = records.get(&key) {
        state.apply(&v);
    }
    let before = state.encode();
    change(&mut state)?;
    let after = state.encode();
    if after == before {
        return Ok(false);
    }
    records.put(&key, Some(after));
    Ok(true)
}

/// Every chat's synced state, by chat.
pub(crate) fn states(records: &Records) -> HashMap<[u8; 16], ChatState> {
    let mut out = HashMap::<_, ChatState>::new();
    // Records::under returns one sorted snapshot, including queued edits.
    // For a given chat, /state precedes /wallpaper.
    for (key, value) in records.under("c/") {
        let Some((hex, name @ ("state" | "wallpaper"))) =
            key.strip_prefix("c/").and_then(|k| k.split_once('/'))
        else {
            continue;
        };
        let Some(id) = wire::unhex_array::<16>(hex) else {
            continue;
        };
        let state = out.entry(id).or_default();
        if name == "wallpaper" {
            state.apply_wallpaper(&value);
        } else {
            state.apply(&value);
        }
    }
    out
}

/// Keeps `chat`'s unsent draft; an empty one goes.
pub(crate) fn save_draft(
    m: &crate::actor::Core,
    chat: [u8; 16],
    draft: String,
) -> songbird_app_core::Result<()> {
    let mut all: HashMap<String, String> = kv::get_or_default(&m.store, kv::key::DRAFTS);
    let hex = wire::hex(&chat);
    if draft.trim().is_empty() {
        all.remove(&hex);
    } else {
        all.insert(hex, draft);
    }
    kv::put(&m.store, kv::key::DRAFTS, &all)
}

/// A chat as the list shows it.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent flags a screen shows"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatItem {
    /// The chat: the peer's account, or the group.
    pub id: [u8; 16],
    /// What it is.
    pub kind: ChatKind,
    /// Read-only: this device has confirmed departure, even though chat history remains, or
    /// it can't follow the group any more ([`Self::missed`]).
    pub left_group: bool,
    /// This device was away so long that messages of the group are gone. It is still listed as
    /// a member, and needs to be added again ([`Core::ask_to_return`]).
    pub missed: bool,
    /// Its title: the contact's name, or the group's.
    pub title: String,
    /// When its last message came (ms).
    pub last_ms: u64,
    /// Its last message, one line.
    pub preview: String,
    /// Whether this account sent the last message.
    pub last_mine: bool,
    /// The last message's status, when this account sent it.
    pub last_status: Option<Status>,
    /// Unread messages.
    pub unread: u32,
    /// A message request (someone this account never wrote to).
    pub request: bool,
    /// The peer is blocked.
    pub blocked: bool,
    /// The synced state.
    pub state: ChatState,
    /// Muted now.
    pub muted: bool,
    /// Locked on this device.
    pub locked: bool,
    /// The unsent draft.
    pub draft: String,
    /// The disappearing-messages timer (seconds; 0 off).
    pub timer_secs: u32,
    /// The peer's safety number is verified (direct chats).
    pub verified: bool,
    /// Unread messages that mention this account's `@username` (groups; 's "@" badge).
    pub mentions: u32,
    /// The last message's sender's first name, in groups when it isn't this account's ('s
    /// "Ana: text"); empty otherwise.
    pub last_author: String,
    /// The last message is a voice message (the row shows a microphone before its length).
    pub last_voice: bool,
}

/// Whether `text` mentions `handle` (`@name`, lowercase): case aside, and not inside a longer
/// name (`@ana` isn't in `@anabel`).
fn mentions(text: &str, handle: &str) -> bool {
    let lower = text.to_lowercase();
    lower.match_indices(handle).any(|(at, _)| {
        let before = lower[..at].chars().next_back();
        let after = lower[at + handle.len()..].chars().next();
        before.is_none_or(|c| !c.is_alphanumeric() && c != '_')
            && after.is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != '.')
    })
}

/// How many of a group's unread messages mention `handle`. Only the unread ones are read again,
/// at most 99.
fn mentioned(
    m: &Messenger,
    chat: &[u8; 16],
    unread: u32,
    me: &[u8; 16],
    handle: &str,
) -> songbird_app_core::Result<u32> {
    if unread == 0 {
        return Ok(0);
    }
    let hits = m
        .store
        .messages(chat, None, unread.min(99))?
        .iter()
        .filter(|r| r.author != *me)
        .filter(|r| {
            matches!(
                crate::conversation::body_of(r, false),
                crate::conversation::MessageBody::Text { text, .. } if mentions(&text, handle)
            )
        })
        .count();
    Ok(u32::try_from(hits).unwrap_or(u32::MAX))
}

/// Builds the chat list on the actor: pinned first, then most recent.
pub(crate) fn build(
    m: &Messenger,
    states: &HashMap<[u8; 16], ChatState>,
    now_ms: u64,
) -> songbird_app_core::Result<Vec<ChatItem>> {
    let me = m.local().account;
    let names = profile::people(m);
    let locked: Vec<String> = kv::get_or_default(&m.store, kv::key::LOCKED);
    let drafts: HashMap<String, String> = kv::get_or_default(&m.store, kv::key::DRAFTS);
    let mine: profile::MyProfile = kv::get_or_default(&m.store, kv::key::PROFILE);
    let handle = mine
        .username
        .filter(|u| !u.is_empty())
        .map(|u| format!("@{}", u.to_lowercase()));
    let mut out = Vec::new();
    for row in m.store.chats()? {
        let hex = wire::hex(&row.id);
        let (kind, title) = if row.group {
            let kind = match m.group_kind(&row.id) {
                Ok((true, _, _)) => ChatKind::Channel,
                Ok((false, true, _)) => ChatKind::Announcement,
                _ => ChatKind::Group,
            };
            let title = m.group_title(&row.id).unwrap_or_default();
            let title = if title.trim().is_empty() {
                "Group".to_owned()
            } else {
                title
            };
            (kind, title)
        } else {
            (ChatKind::Direct, profile::display_name(&names, &row.id))
        };
        let last: Option<MessageRow> = m.store.messages(&row.id, None, 1)?.pop();
        let last_mine = last.as_ref().is_some_and(|l| l.author == me);
        let last_body = last
            .as_ref()
            .map(|l| crate::conversation::body_of(l, false));
        let last_voice = matches!(
            last_body,
            Some(crate::conversation::MessageBody::Voice { .. })
        );
        let last_author = match &last {
            Some(l) if !last_mine && matches!(kind, ChatKind::Group | ChatKind::Announcement) => {
                profile::first_word(&profile::display_name(&names, &l.author)).to_owned()
            }
            _ => String::new(),
        };
        let state = states.get(&row.id).cloned().unwrap_or_default();
        let mentioned = match &handle {
            Some(h) if row.group => mentioned(m, &row.id, row.unread, &me, h)?,
            _ => 0,
        };
        let missed = row.group && crate::conversation::missed(m, row.id)?;
        // The last message this device has isn't the group's last: the list says that instead.
        let last = last.filter(|_| !missed);
        let last_mine = last_mine && !missed;
        out.push(ChatItem {
            id: row.id,
            kind,
            left_group: missed || (row.group && m.private_left(row.id)?),
            missed,
            title,
            last_ms: row.last_ms,
            preview: if missed {
                "Messages are missing".to_owned()
            } else {
                last_body
                    .as_ref()
                    .map_or_else(|| row.preview.clone(), crate::conversation::preview)
            },
            last_mine,
            last_status: last
                .filter(|_| last_mine)
                .map(|l| m.visible_status(l.status)),
            unread: row.unread,
            request: !row.group && m.is_request(&row.id).unwrap_or(false),
            blocked: !row.group && m.store.is_blocked(&row.id).unwrap_or(false),
            muted: state.muted_at(now_ms),
            state,
            locked: locked.contains(&hex),
            draft: drafts.get(&hex).cloned().unwrap_or_default(),
            timer_secs: m.timer(&row.id).unwrap_or(0),
            verified: !row.group && m.store.is_verified(&row.id).unwrap_or(false),
            mentions: mentioned,
            last_author: if missed { String::new() } else { last_author },
            last_voice: last_voice && !missed,
        });
    }
    out.sort_by(|a, b| {
        b.state
            .pinned
            .cmp(&a.state.pinned)
            .then(b.last_ms.cmp(&a.last_ms))
    });
    Ok(out)
}

/// Rebuilds `view` from the store.
pub(crate) async fn refresh(
    actor: &crate::actor::Actor,
    records: &Records,
    view: &Observable<Vec<ChatItem>>,
) {
    let mut states = states(records);
    records.pending_scenes.mask(&mut states);
    let now = now_ms();
    if let Ok(Ok(list)) = actor.with(move |m| build(m, &states, now)).await {
        actor.publish(view, |v| {
            if *v == list {
                return false;
            }
            *v = list;
            true
        });
    }
}

/// Milliseconds since the epoch.
pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// A message found by search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// The chat it is in.
    pub chat: [u8; 16],
    /// The chat's title.
    pub chat_title: String,
    /// Its author.
    pub author: [u8; 16],
    /// The message.
    pub id: [u8; 16],
    /// When it was sent (ms).
    pub sent_ms: u64,
    /// Its text.
    pub text: String,
}

/// The longest list name.
pub const MAX_LIST_CHARS: usize = 24;

impl Core {
    /// The chats, pinned first then most recent, requests and archived included (the screen
    /// filters by its view), now and from now on.
    #[must_use]
    pub fn chats(&self) -> &Observable<Vec<ChatItem>> {
        &self.shared().views.chats
    }

    /// Changes `chat`'s synced state with `change`, writing its record when it changed.
    fn edit_state(
        &self,
        chat: [u8; 16],
        change: impl FnOnce(&mut ChatState) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        if edit_state(&s.records, &chat, change)? {
            self.shared().views.touch();
        }
        Ok(())
    }

    /// Pins or unpins `chat` (at most [`MAX_PINNED`]).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] past the limit.
    pub fn set_pinned(&self, chat: [u8; 16], pinned: bool) -> Result<(), CoreError> {
        if pinned {
            let s = self.session()?;
            let others = states(&s.records)
                .into_iter()
                .filter(|(id, st)| st.pinned && *id != chat)
                .count();
            if others >= MAX_PINNED {
                return Err(CoreError::Invalid("you can pin up to 3 chats"));
            }
        }
        self.edit_state(chat, |st| {
            st.pinned = pinned;
            Ok(())
        })
    }

    /// Archives or unarchives `chat`.
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn set_archived(&self, chat: [u8; 16], archived: bool) -> Result<(), CoreError> {
        self.edit_state(chat, |st| {
            st.archived = archived;
            if archived {
                st.pinned = false;
            }
            Ok(())
        })
    }

    /// Mutes `chat` until `until_ms` ([`MUTED_ALWAYS`]: always; 0: unmutes).
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn set_muted_until(&self, chat: [u8; 16], until_ms: u64) -> Result<(), CoreError> {
        self.edit_state(chat, |st| {
            st.muted_until = until_ms;
            Ok(())
        })
    }

    /// Marks `chat` unread (or not).
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn set_marked_unread(&self, chat: [u8; 16], unread: bool) -> Result<(), CoreError> {
        self.edit_state(chat, |st| {
            st.marked_unread = unread;
            Ok(())
        })
    }

    /// Makes `chat` a favourite (or not).
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn set_favourite(&self, chat: [u8; 16], favourite: bool) -> Result<(), CoreError> {
        self.edit_state(chat, |st| {
            st.favourite = favourite;
            Ok(())
        })
    }

    /// Sets `chat`'s conversation theme ([`CHAT_THEMES`]).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a theme there isn't.
    pub fn set_chat_theme(&self, chat: [u8; 16], theme: u8) -> Result<(), CoreError> {
        if usize::from(theme) >= CHAT_THEMES.len() {
            return Err(CoreError::Invalid("there's no such theme"));
        }
        // chat themes are Plus's (the catalogue); the default is everyone's.
        if !crate::plans::theme_allowed(&self.shared().views.plan.get(), theme) {
            return Err(CoreError::Refused("Chat themes come with Plus.".into()));
        }
        self.edit_state(chat, |st| {
            st.theme = theme;
            st.bubble = 0;
            Ok(())
        })
    }

    /// Choose a notification tone, or clear the override with an empty string.
    ///
    /// # Errors
    /// Invalid tone or unavailable device storage.
    pub fn set_chat_tone(&self, chat: [u8; 16], tone: String) -> Result<(), CoreError> {
        if !tone.is_empty()
            && !crate::MESSAGE_TONES.contains(&tone.as_str())
            && !crate::sounds::valid_id(&tone, false)
        {
            return Err(CoreError::Invalid("unknown notification tone"));
        }
        self.edit_state(chat, |st| {
            st.tone = tone;
            Ok(())
        })
    }

    /// Choose a call ringtone without changing the message sound.
    ///
    /// # Errors
    /// Invalid tone or missing account.
    pub fn set_chat_ringtone(&self, chat: [u8; 16], tone: String) -> Result<(), CoreError> {
        if !tone.is_empty()
            && !crate::RINGTONES.contains(&tone.as_str())
            && !crate::sounds::valid_id(&tone, true)
        {
            return Err(CoreError::Invalid("unknown ringtone"));
        }
        self.edit_state(chat, |st| {
            st.ringtone = tone;
            Ok(())
        })
    }

    /// Change the outgoing bubble without replacing a photo, scene or wallpaper.
    ///
    /// # Errors
    /// Invalid swatches and non-default choices without Plus are refused.
    pub fn set_chat_bubble(&self, chat: [u8; 16], index: u8) -> Result<(), CoreError> {
        if index > 40 {
            return Err(CoreError::Invalid("unknown bubble colour"));
        }
        if !crate::plans::theme_allowed(&self.shared().views.plan.get(), index) {
            return Err(CoreError::Refused("Chat themes come with Plus.".into()));
        }
        self.edit_state(chat, |st| {
            st.bubble = index;
            Ok(())
        })
    }

    /// Puts `chat` in `lists` (names from the settings' lists).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a list that isn't one of the user's.
    pub fn set_chat_lists(&self, chat: [u8; 16], lists: Vec<String>) -> Result<(), CoreError> {
        let known = self.shared().views.settings.get().lists;
        if let Some(bad) = lists.iter().find(|l| !known.contains(l)) {
            log::info!(
                "an unknown list ({} characters) was refused",
                bad.chars().count()
            );
            return Err(CoreError::Invalid("that list doesn't exist"));
        }
        self.edit_state(chat, move |st| {
            let mut lists = lists;
            lists.sort();
            lists.dedup();
            st.lists = lists;
            Ok(())
        })
    }

    /// Locks or unlocks `chat` on this device (the screens ask for the device's
    /// authentication before showing a locked chat).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn set_locked(&self, chat: [u8; 16], locked: bool) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| {
                let mut all: Vec<String> = kv::get_or_default(&m.store, kv::key::LOCKED);
                let hex = wire::hex(&chat);
                all.retain(|c| *c != hex);
                if locked {
                    all.push(hex);
                }
                kv::put(&m.store, kv::key::LOCKED, &all)
            })
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Keeps `chat`'s unsent draft (empty clears it).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn set_draft(&self, chat: [u8; 16], draft: String) -> Result<(), CoreError> {
        // No longer than a message may be: every draft is rewritten on each keystroke's save.
        if draft.chars().count() > crate::MAX_TEXT_CHARS {
            return Err(CoreError::Invalid("that draft is too long"));
        }
        let s = self.session()?;
        s.actor.with(move |m| save_draft(m, chat, draft)).await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Marks a chat read (its senders get read receipts, when receipts are on, except while it
    /// is a message request: those go once it is accepted) and clears a marked-unread.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn mark_read(&self, chat: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.mark_read(&chat).await }))
            .await??;
        self.set_marked_unread(chat, false)?;
        self.shared().views.touch();
        Ok(())
    }

    /// Marks every chat read.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn mark_all_read(&self) -> Result<(), CoreError> {
        for c in self.chats().get() {
            if c.unread > 0 || c.state.marked_unread {
                self.mark_read(c.id).await?;
            }
        }
        Ok(())
    }

    /// Deletes `chat` and its messages from this device (and its synced state). A group this
    /// account is still in is left first, as WhatsApp does: deleted while still in it, the
    /// next message would bring it back, and the others would go on sending to this account.
    ///
    /// # Errors
    /// [`CoreError`] (a group that couldn't be left stays, messages and all).
    pub async fn delete_chat(&self, chat: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        if s.actor.with(move |m| m.in_group(&chat)).await?? {
            self.leave_group(chat).await?;
            if s.actor.with(move |m| m.has_private_group(chat)).await?? {
                return Err(CoreError::Refused("Waiting for a group admin to confirm your exit. Delete the chat once you have left.".into()));
            }
        }
        s.actor.with(move |m| m.delete_chat(&chat)).await??;
        forget_state(&s.records, &chat);
        self.set_draft(chat, String::new()).await?;
        self.shared().views.touch();
        Ok(())
    }

    /// Clears `chat`'s messages from this device; the chat stays.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn clear_chat(&self, chat: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor.with(move |m| m.clear_chat(&chat)).await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Archives every chat that isn't yet, requests and locked chats left where they
    /// are. Read from the store, not the list on screen, which may be a moment behind.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn archive_all(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        let ids = s
            .actor
            .with(|m| {
                let locked: Vec<String> = kv::get_or_default(&m.store, kv::key::LOCKED);
                Ok::<_, songbird_app_core::Error>(
                    m.store
                        .chats()?
                        .into_iter()
                        .filter(|r| !locked.contains(&wire::hex(&r.id)))
                        .filter(|r| r.group || !m.is_request(&r.id).unwrap_or(false))
                        .map(|r| r.id)
                        .collect::<Vec<_>>(),
                )
            })
            .await??;
        let states = states(&s.records);
        for id in ids {
            if !states.get(&id).is_some_and(|st| st.archived) {
                self.set_archived(id, true)?;
            }
        }
        Ok(())
    }

    /// Clears the messages of every chat on this device; the chats stay, empty.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn clear_all(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| {
                for row in m.store.chats()? {
                    m.clear_chat(&row.id)?;
                }
                Ok::<_, songbird_app_core::Error>(())
            })
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// `chat`'s messages on this device as plain text, oldest first, for "Export chat":
    /// a heading, then `[YYYY-MM-DD HH:MM] Name: message` lines in the phone's time
    /// (`utc_offset_min` east of UTC). The text leaves Songbird's protection once the user
    /// shares it; the screen says so.
    ///
    /// # Errors
    /// [`CoreError`]; [`CoreError::Invalid`] for a locked chat (it opens only after the
    /// device's check, so it isn't exported from here).
    pub async fn export_chat(
        &self,
        chat: [u8; 16],
        utc_offset_min: i32,
    ) -> Result<String, CoreError> {
        let s = self.session()?;
        let now_ms = wire::now_ms();
        s.actor
            .with(move |m| {
                let locked: Vec<String> = kv::get_or_default(&m.store, kv::key::LOCKED);
                if locked.contains(&wire::hex(&chat)) {
                    return Ok(Err(CoreError::Invalid("a locked chat can't be exported")));
                }
                let me = m.local().account;
                let names = profile::people(m);
                let group = m.store.chats()?.iter().any(|r| r.id == chat && r.group);
                let title = if group {
                    m.group_title(&chat).unwrap_or_default()
                } else {
                    profile::display_name(&names, &chat)
                };
                // Pages back from the newest, then oldest first.
                let mut rows: Vec<MessageRow> = Vec::new();
                let mut before = None;
                loop {
                    let page = m
                        .store
                        .messages(&chat, before, crate::conversation::MAX_PAGE)?;
                    let Some(first) = page.first() else { break };
                    before = Some(first.sent_ms);
                    let full = u32::try_from(page.len()).unwrap_or(u32::MAX)
                        >= crate::conversation::MAX_PAGE;
                    rows.splice(0..0, page);
                    if !full {
                        break;
                    }
                }
                let mut out = format!(
                    "Songbird chat: {title}\nExported {}\n\n",
                    date_time(now_ms, utc_offset_min)
                );
                for row in &rows {
                    let who = if row.author == me {
                        "You".to_owned()
                    } else {
                        profile::display_name(&names, &row.author)
                    };
                    let _ = writeln!(
                        out,
                        "[{}] {who}: {}",
                        date_time(row.sent_ms, utc_offset_min),
                        crate::conversation::preview_of(row)
                    );
                }
                Ok::<_, songbird_app_core::Error>(Ok(out))
            })
            .await??
    }

    /// Accepts `from`'s message request: they get this account's profile key and write as a
    /// contact; their calls ring from then on.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn accept_request(&self, from: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        let receipts = self.shared().views.settings.get().read_receipts;
        s.actor
            .run(move |m| {
                Box::pin(async move {
                    m.accept_request(&from).await?;
                    // What was read while it was a request was never told (`mark_read`).
                    if receipts {
                        m.send_held_reads(&from).await?;
                    }
                    Ok::<(), songbird_app_core::Error>(())
                })
            })
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Deletes `from`'s message request (and their chat).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn delete_request(&self, from: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.delete_request(&from).await }))
            .await??;
        forget_state(&s.records, &from);
        self.shared().views.touch();
        Ok(())
    }

    /// Whether `account`'s chat is a message request.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn is_request(&self, account: [u8; 16]) -> Result<bool, CoreError> {
        let s = self.session()?;
        Ok(s.actor.with(move |m| m.is_request(&account)).await??)
    }

    /// Messages whose text has `query`, newest first, at most `limit`.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn search(&self, query: String, limit: u32) -> Result<Vec<SearchHit>, CoreError> {
        let s = self.session()?;
        let q = query.trim().to_owned();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let titles: HashMap<[u8; 16], String> = self
            .chats()
            .get()
            .into_iter()
            .map(|c| (c.id, c.title))
            .collect();
        let rows = s
            .actor
            .with(move |m| m.store.search(&q, limit.min(500)))
            .await??;
        Ok(rows
            .into_iter()
            .map(|r| SearchHit {
                chat: r.chat,
                chat_title: titles.get(&r.chat).cloned().unwrap_or_default(),
                author: r.author,
                id: r.id,
                sent_ms: r.sent_ms,
                text: r.text,
            })
            .collect())
    }
}

/// After a message arrives in `chat`: an archived chat comes back unless the user keeps
/// archived chats archived, and a marked-unread stays.
pub(crate) fn on_message(records: &Records, keep_archived: bool, chat: &[u8; 16]) {
    if keep_archived {
        return;
    }
    let key = state_key(chat);
    let Some(v) = records.get(&key) else { return };
    let mut st = ChatState::default();
    st.apply(&v);
    if st.archived {
        st.archived = false;
        records.put(&key, Some(st.encode()));
    }
}

/// `ms` since the epoch as `YYYY-MM-DD HH:MM`, `offset_min` east of UTC (the proleptic
/// Gregorian calendar, by Howard Hinnant's `civil_from_days`).
fn date_time(ms: u64, offset_min: i32) -> String {
    let secs = i64::try_from(ms / 1000).unwrap_or(i64::MAX / 2) + i64::from(offset_min) * 60;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        rest / 3600,
        rest % 3600 / 60
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_mention_is_the_whole_handle_case_aside() {
        let h = "@ana";
        assert!(mentions("@ana can you look?", h));
        assert!(mentions("Thanks, @Ana!", h));
        assert!(mentions("(@ANA)", h));
        assert!(!mentions("@anabel can you look?", h));
        assert!(!mentions("mail me at x@ana.example", h));
        assert!(!mentions("@ana_b is here", h));
        assert!(!mentions("no handle here", h));
    }

    #[test]
    fn a_group_row_names_the_sender_by_first_name() {
        assert_eq!(profile::first_word("Elena Rădulescu"), "Elena");
        assert_eq!(profile::first_word("  Ana  "), "Ana");
        assert_eq!(profile::first_word("@ben"), "@ben");
        assert_eq!(profile::first_word(""), "");
    }

    #[test]
    fn export_dates_are_civil_in_the_phones_time() {
        assert_eq!(date_time(0, 0), "1970-01-01 00:00");
        assert_eq!(date_time(1_795_000_000_000, 0), "2026-11-18 11:06");
        assert_eq!(date_time(1_795_000_000_000, 120), "2026-11-18 13:06");
        assert_eq!(date_time(0, -60), "1969-12-31 23:00");
        assert_eq!(date_time(951_782_400_000, 0), "2000-02-29 00:00");
    }

    use super::*;

    #[test]
    fn wallpaper_overlays_old_inline_scenes_without_reviving_old_frames_or_flags() {
        let old = ChatState {
            favourite: true,
            scene: Some([1; 16]),
            scene_object: 3,
            scene_frame: crate::scenes::SceneFrame {
                zoom: 200,
                ..Default::default()
            },
            scene_shared: true,
            scene_by_them: true,
            scene_before: Some(crate::scenes::SceneChoice {
                pack: [2; 16],
                object: 1,
                frame: crate::scenes::SceneFrame::default(),
            }),
            ..ChatState::default()
        };
        let mut read = ChatState::default();
        read.apply(&old.encode());
        assert_eq!(read, old);
        let new = ChatState {
            scene: Some([3; 16]),
            ..ChatState::default()
        };
        read.apply_wallpaper(&new.wallpaper());
        assert_eq!(
            read,
            ChatState {
                favourite: true,
                ..new
            }
        );
        let mut clear = old;
        clear.apply_wallpaper(&ChatState::default().wallpaper());
        assert_eq!(
            clear,
            ChatState {
                favourite: true,
                ..ChatState::default()
            }
        );
    }

    #[test]
    fn personal_sounds_are_separate_and_old_chat_records_still_work() {
        let ring = format!("sbring-{}", "a".repeat(32));
        let alert = format!("sbmsg-{}", "b".repeat(32));
        let mut state = ChatState::default();
        state.apply("n=Chirp");
        assert_eq!(state.ringtone, "");
        state.apply(&format!("r={ring};n={alert}"));
        let mut second = ChatState::default();
        second.apply(&state.encode());
        second.apply(&format!("r={alert};n={ring}"));
        assert_eq!(second.ringtone, ring);
        assert_eq!(second.tone, alert);
        second.apply("r=;n=");
        assert_eq!(second.ringtone, "");
        assert_eq!(second.tone, "");
    }

    #[test]
    fn notification_tone_round_trips_and_can_be_cleared() {
        let mut state = ChatState::default();
        state.apply("a=0;m=99");
        assert_eq!(state.tone, "");
        state.apply("n=None");
        state.apply("n=unknown");
        assert_eq!(state.tone, "None");
        let mut copy = ChatState::default();
        copy.apply(&state.encode());
        assert_eq!(copy, state);
        copy.apply("n=");
        assert_eq!(copy.tone, "");
        assert_eq!(copy.muted_until, 99);
    }

    #[test]
    fn bubble_selection_survives_sync_and_ignores_out_of_range_swatches() {
        let state = ChatState {
            theme: 6,
            bubble: 40,
            ..ChatState::default()
        };
        let mut read = ChatState::default();
        read.apply(&state.encode());
        read.apply("b=41;t=7");
        assert_eq!((read.theme, read.bubble), (6, 40));
        read.apply("b=0");
        assert_eq!(read.bubble, 0);
    }

    #[test]
    fn state_round_trips_and_ignores_what_it_does_not_know() {
        let s = ChatState {
            archived: true,
            pinned: false,
            muted_until: 1234,
            marked_unread: true,
            favourite: true,
            theme: 4,
            lists: vec!["Work".into(), "Family".into()],
            ..ChatState::default()
        };
        let v = s.encode();
        assert_eq!(v, "a=1;p=0;m=1234;u=1;f=1;t=4;b=0;n=;r=;l=Family,Work");
        let with_scene = ChatState {
            scene: Some([0xab; 16]),
            ..s.clone()
        };
        let mut back = ChatState::default();
        back.apply(&with_scene.encode());
        assert_eq!(back.scene, Some([0xab; 16]));
        assert_eq!(
            back.encode(),
            format!("{v};s={}", "ab".repeat(16)),
            "no picture or frame: as before"
        );
        back.apply("s=");
        assert_eq!(back.scene, None);
        // A picture and its frame round-trip; an older reader keeps `s`.
        let framed = ChatState {
            scene: Some([0xcd; 16]),
            scene_object: 3,
            scene_frame: crate::scenes::SceneFrame {
                x: 250,
                y: 700,
                zoom: 180,
                strength: 100,
            },
            ..s.clone()
        };
        let mut again = ChatState::default();
        again.apply(&framed.encode());
        assert_eq!(again.encode(), framed.encode());
        assert_eq!(
            (again.scene_object, again.scene_frame),
            (3, framed.scene_frame)
        );
        assert!(framed.encode().ends_with(";so=3;sf=250,700,180,100"));
        // Set by them, with this account's own kept to go back to.
        let theirs = ChatState {
            scene_by_them: true,
            scene_before: Some(crate::scenes::SceneChoice {
                pack: [0xef; 16],
                object: 2,
                frame: crate::scenes::SceneFrame::default(),
            }),
            ..framed.clone()
        };
        let mut t = ChatState::default();
        t.apply(&theirs.encode());
        assert!(t.scene_by_them && !t.scene_shared);
        assert_eq!(t.scene_before, theirs.scene_before);
        let mut d = ChatState::default();
        d.apply(&format!("{v};z=7"));
        assert_eq!(d.lists, vec!["Family".to_owned(), "Work".to_owned()]);
        assert!(d.archived && d.marked_unread && d.favourite && !d.pinned);
        assert_eq!((d.muted_until, d.theme), (1234, 4));
        d.apply("t=99;m=x");
        assert_eq!((d.muted_until, d.theme), (1234, 4));
    }

    #[test]
    fn a_mute_ends() {
        let s = ChatState {
            muted_until: 10,
            ..ChatState::default()
        };
        assert!(s.muted_at(9) && !s.muted_at(10));
        let always = ChatState {
            muted_until: MUTED_ALWAYS,
            ..ChatState::default()
        };
        assert!(always.muted_at(u64::MAX - 1));
    }
}
