//! The core's services for the apps: onboarding, the chat list, the conversation,
//! media, contacts, groups, settings and the profile. State crosses as a snapshot and a stream
//! each (the chat list, the open conversation, the settings, the profile, the saved contacts,
//! the sync problem); commands are methods, `async` when they wait on the network or the
//! actor. Ids cross as 16 bytes.
#![allow(
    clippy::needless_pass_by_value,
    reason = "BoltFFI's exports take their arguments as owned values from the other side"
)]

use std::sync::Arc;

use boltffi::{EventSubscription, data, export};
use songbird_session as core;
use songbird_session::Core;

use crate::{
    AccountInfo, CoreFailure, MessageStatus, STREAM_BUFFER, SongbirdCore, feed_opened, id16,
};

// ---------------------------------------------------------------------- the chat list

/// What a chat is.
/// A link's preview: its page's title and description, fetched through Songbird's
/// content relay.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoredKind {
    Photo,
    Video,
    Voice,
    Document,
}

/// A file this device keeps (Manage storage).
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredFile {
    /// Its chat (16 bytes).
    pub chat: Vec<u8>,
    /// Its message's author and id (16 bytes each), and its place in the message.
    pub author: Vec<u8>,
    pub id: Vec<u8>,
    pub idx: u32,
    pub kind: StoredKind,
    /// Its name as sent, or what it is ("Photo").
    pub name: String,
    pub bytes: u64,
    /// When its message arrived (ms since 1970).
    pub stored_ms: u64,
    /// Whether its chat is locked here: the screens keep its name out of the list.
    pub locked: bool,
}

/// One kept file, to delete: its message's author and id, and its place in the message.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredFileRef {
    pub author: Vec<u8>,
    pub id: Vec<u8>,
    pub idx: u32,
}

/// Network usage on this device since the last reset, in bytes.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkUsage {
    pub messages_sent: u64,
    pub messages_received: u64,
    pub media_sent: u64,
    pub media_received: u64,
    pub calls_sent: u64,
    pub calls_received: u64,
    /// When counting began (ms since 1970).
    pub since_ms: u64,
}

#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkPreview {
    /// The link, as the text has it.
    pub url: String,
    /// Its page's title.
    pub title: String,
    /// Its page's description (may be empty).
    pub description: String,
}

#[data]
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

impl From<core::ChatKind> for ChatKind {
    fn from(k: core::ChatKind) -> Self {
        match k {
            core::ChatKind::Direct => Self::Direct,
            core::ChatKind::Group => Self::Group,
            core::ChatKind::Announcement => Self::Announcement,
            core::ChatKind::Channel => Self::Channel,
        }
    }
}

/// A device-local sound. Only its random identifier can enter encrypted settings.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalSound {
    pub id: String,
    pub title: String,
}

/// A chat in the list.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatEntry {
    /// The chat: the other account, or the group (16 bytes).
    pub id: Vec<u8>,
    /// What it is.
    pub kind: ChatKind,
    /// Read-only: this device has confirmed departure, even though chat history remains, or
    /// it can't follow the group any more (`missed`).
    pub left_group: bool,
    /// This device was away so long that messages of the group are gone. Someone needs to add
    /// it again (`ask_to_return`).
    pub missed: bool,
    /// Its title.
    pub title: String,
    /// When its last message came (ms).
    pub last_ms: u64,
    /// Its last message, one line.
    pub preview: String,
    /// This account sent the last message.
    pub last_mine: bool,
    /// The last message's status, when this account sent it.
    pub last_status: Option<MessageStatus>,
    /// Unread messages.
    pub unread: u32,
    /// A message request.
    pub request: bool,
    /// The other account is blocked.
    pub blocked: bool,
    /// Archived.
    pub archived: bool,
    /// Pinned.
    pub pinned: bool,
    /// Muted until (ms; 0 not muted, `u64::MAX` always).
    pub muted_until: u64,
    /// Muted now.
    pub muted: bool,
    /// Marked unread.
    pub marked_unread: bool,
    /// A favourite.
    pub favourite: bool,
    /// The conversation theme (an index into the themes).
    pub theme: u8,
    pub bubble: u8,
    pub tone: String,
    pub ringtone: String,
    /// The custom lists it is in.
    pub lists: Vec<String>,
    /// Locked on this device.
    pub locked: bool,
    /// The unsent draft.
    pub draft: String,
    /// The disappearing-messages timer (s; 0 off).
    pub timer_secs: u32,
    /// The peer's safety number is verified (direct chats).
    pub verified: bool,
    /// Unread messages mentioning this account's `@username` (groups).
    pub mentions: u32,
    /// The chat scene: an installed Scene pack's id (16 bytes), drawn behind the messages.
    pub scene: Option<Vec<u8>>,
    /// Which picture of the scene's pack (its object; 0 for the first).
    pub scene_object: u32,
    /// How the scene's picture sits behind the messages.
    pub scene_frame: crate::stickers::SceneFrame,
    /// The other person set this scene for both: "Use my own" goes back to this account's.
    pub scene_by_them: bool,
    /// Both people see this scene (set for both, by either): removing it can be for both.
    pub scene_shared: bool,
    /// The last message's sender's first name in groups, when it isn't yours; empty otherwise.
    pub last_author: String,
    /// The last message is a voice message.
    pub last_voice: bool,
}

impl From<core::ChatItem> for ChatEntry {
    fn from(c: core::ChatItem) -> Self {
        Self {
            id: c.id.to_vec(),
            kind: c.kind.into(),
            left_group: c.left_group,
            missed: c.missed,
            title: c.title,
            last_ms: c.last_ms,
            preview: c.preview,
            last_mine: c.last_mine,
            last_status: c.last_status.map(MessageStatus::from),
            unread: c.unread,
            request: c.request,
            blocked: c.blocked,
            archived: c.state.archived,
            pinned: c.state.pinned,
            muted_until: c.state.muted_until,
            muted: c.muted,
            marked_unread: c.state.marked_unread,
            favourite: c.state.favourite,
            theme: c.state.theme,
            bubble: c.state.bubble,
            tone: c.state.tone,
            ringtone: c.state.ringtone,
            lists: c.state.lists,
            locked: c.locked,
            draft: c.draft,
            timer_secs: c.timer_secs,
            verified: c.verified,
            mentions: c.mentions,
            scene: c.state.scene.map(|p| p.to_vec()),
            scene_object: c.state.scene_object,
            scene_frame: c.state.scene_frame.into(),
            scene_by_them: c.state.scene_by_them,
            scene_shared: c.state.scene_shared,
            last_author: c.last_author,
            last_voice: c.last_voice,
        }
    }
}

/// The chat list, as its stream says it.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatList {
    /// Pinned first, then most recent.
    pub chats: Vec<ChatEntry>,
}

/// A message found by search.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    /// Its chat (16 bytes).
    pub chat: Vec<u8>,
    /// The chat's title.
    pub chat_title: String,
    /// Its author (16 bytes).
    pub author: Vec<u8>,
    /// The message (16 bytes).
    pub id: Vec<u8>,
    /// When it was sent (ms).
    pub sent_ms: u64,
    /// Its text.
    pub text: String,
}

// ---------------------------------------------------------------------- the conversation

/// An answer to an event.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rsvp {
    Going,
    Maybe,
    Declined,
}

impl From<core::Rsvp> for Rsvp {
    fn from(r: core::Rsvp) -> Self {
        match r {
            core::Rsvp::Going => Self::Going,
            core::Rsvp::Maybe => Self::Maybe,
            core::Rsvp::Declined => Self::Declined,
        }
    }
}

impl From<Rsvp> for core::Rsvp {
    fn from(r: Rsvp) -> Self {
        match r {
            Rsvp::Going => Self::Going,
            Rsvp::Maybe => Self::Maybe,
            Rsvp::Declined => Self::Declined,
        }
    }
}

/// What a message is.
#[data]
#[derive(Debug, Clone, PartialEq)]
pub enum MessageBody {
    /// Text, with its link's preview.
    Text {
        text: String,
        link_url: Option<String>,
        link_title: String,
        link_description: String,
        /// The pictures inside it, in order: each over its description in `text`.
        pictures: Vec<InlinePicture>,
        /// The text is only a sticker pack's link: draw a pack card that opens the
        /// pack's sheet ([`SongbirdCore::preview_pack`]).
        pack_link: Option<String>,
    },
    /// A photo.
    Image {
        caption: String,
        name: String,
        width: u32,
        height: u32,
        gif: bool,
        /// Its blurred stand-in while it loads; draw it with `blurhash_pixels`.
        blurhash: String,
    },
    /// A video.
    Video { caption: String, secs: u32 },
    /// A voice message, with its loudness over time (0 to 255 a sample; empty if none came).
    Voice {
        secs: u32,
        played: bool,
        waveform: Vec<u8>,
    },
    /// A file.
    File {
        name: String,
        size: u64,
        mime: String,
    },
    /// A poll.
    Poll {
        question: String,
        options: Vec<PollChoice>,
        mine: Vec<u32>,
        multiple: bool,
        correct_option: Option<u32>,
        closed: bool,
    },
    /// An event.
    Event {
        title: String,
        description: String,
        start_ms: u64,
        end_ms: u64,
        place: String,
        /// How many answered going, maybe and can't go.
        going: u32,
        maybe: u32,
        declined: u32,
        /// This account's answer.
        mine: Option<Rsvp>,
    },
    /// A shared contact.
    Contact {
        name: String,
        account: Option<Vec<u8>>,
        username: String,
    },
    /// A place, or a live location where it is now.
    Location {
        label: String,
        /// A found place's street and town (empty: none).
        address: String,
        lat: f64,
        lon: f64,
        /// A live location's length in seconds; 0 for a place.
        live_seconds: u32,
        /// When it ends or ended (this device's clock).
        live_ends_ms: u64,
        /// When it last moved.
        live_updated_ms: u64,
        /// Metres (0 unknown).
        accuracy_m: u32,
        /// Still running.
        live_running: bool,
    },
    /// Asks the chat where they are: answerable until `open_until_ms` (this
    /// device's clock); each person's answer so far, first answered first.
    LocationRequest {
        open_until_ms: u64,
        replies: Vec<LocationReply>,
    },
    /// A sticker; `art` is its artwork's media type (empty: none), the message's file 0.
    /// `description` says what it shows (empty when the sender gave none).
    Sticker {
        emoji: String,
        pack: Vec<u8>,
        art: String,
        description: String,
    },
    /// A photo or video seen once.
    ViewOnce { photo: bool, opened: bool },
    /// Deleted for everyone.
    Deleted,
}

/// How someone answered a location request.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocationAnswer {
    /// Sent where they are, once.
    Place,
    /// Shared their live location.
    Live,
    /// Won't share.
    Declined,
}

/// One person's answer to a location request.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocationReply {
    /// Who answered (16 bytes).
    pub who: Vec<u8>,
    /// How.
    pub answer: LocationAnswer,
    /// The message that carried it (16 bytes); `None` for a decline.
    pub reply: Option<Vec<u8>>,
}

impl From<core::LocationReply> for LocationReply {
    fn from(r: core::LocationReply) -> Self {
        Self {
            who: r.who.to_vec(),
            answer: match r.answer {
                core::LocationAnswer::Place => LocationAnswer::Place,
                core::LocationAnswer::Live => LocationAnswer::Live,
                core::LocationAnswer::Declined => LocationAnswer::Declined,
            },
            reply: r.reply.map(|id| id.to_vec()),
        }
    }
}

/// A picture inside a text: a Genmoji or a keyboard's sticker among the words. It
/// stands over its description, `len` UTF-16 code units of the text from `start` (the units
/// Swift's `NSString` and Kotlin's `String` count), which shows until or unless it is drawn.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlinePicture {
    /// Where its description starts, in UTF-16 code units.
    pub start: u32,
    /// Its description's length, in UTF-16 code units.
    pub len: u32,
    /// Its picture: the message's file number (`file(author, id, file)`).
    pub file: u32,
}

impl InlinePicture {
    /// `p`'s place in `text` counted in UTF-16 code units; `None` off a character boundary.
    fn utf16(text: &str, p: core::InlinePicture) -> Option<Self> {
        let units = |bytes: u32| -> Option<u32> {
            let head = text.get(..usize::try_from(bytes).ok()?)?;
            u32::try_from(head.encode_utf16().count()).ok()
        };
        let start = units(p.start)?;
        let end = units(p.start.checked_add(p.len)?)?;
        Some(Self {
            start,
            len: end - start,
            file: p.file,
        })
    }
}

/// A poll's option and its votes.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PollChoice {
    /// Its text.
    pub text: String,
    /// Votes for it.
    pub votes: u32,
    /// Up to three voter portraits, by account.
    pub voters: Vec<Vec<u8>>,
}

impl MessageBody {
    /// A poll, its choices with their votes.
    fn poll(poll: core::MessageBody) -> Self {
        let core::MessageBody::Poll {
            question,
            options,
            mine,
            multiple,
            correct_option,
            closed,
        } = poll
        else {
            return Self::Deleted;
        };
        Self::Poll {
            question,
            options: options
                .into_iter()
                .map(|o| PollChoice {
                    text: o.text,
                    votes: o.votes,
                    voters: o.voters.iter().map(|a| a.to_vec()).collect(),
                })
                .collect(),
            mine,
            multiple,
            correct_option,
            closed,
        }
    }

    /// A text, its link card flattened and its pictures placed in UTF-16 code units.
    fn text(
        text: String,
        link: Option<core::LinkCard>,
        pictures: Vec<core::InlinePicture>,
        pack_link: Option<String>,
    ) -> Self {
        let (link_url, link_title, link_description) = match link {
            Some(l) => (Some(l.url), l.title, l.description),
            None => (None, String::new(), String::new()),
        };
        let pictures = pictures
            .into_iter()
            .filter_map(|p| InlinePicture::utf16(&text, p))
            .collect();
        Self::Text {
            text,
            link_url,
            link_title,
            link_description,
            pictures,
            pack_link,
        }
    }

    /// A place, or a live location's state flattened for Swift and Kotlin.
    fn location(place: core::MessageBody) -> Self {
        let core::MessageBody::Location {
            label,
            address,
            lat,
            lon,
            live,
        } = place
        else {
            return Self::Deleted;
        };
        Self::Location {
            label,
            address,
            lat,
            lon,
            live_seconds: live.map_or(0, |l| l.seconds),
            live_ends_ms: live.map_or(0, |l| l.ends_ms),
            live_updated_ms: live.map_or(0, |l| l.updated_ms),
            accuracy_m: live.map_or(0, |l| l.accuracy_m),
            live_running: live.is_some_and(|l| l.running),
        }
    }
}

impl From<core::MessageBody> for MessageBody {
    fn from(b: core::MessageBody) -> Self {
        use core::MessageBody as B;
        match b {
            B::Text {
                text,
                link,
                pictures,
                pack,
            } => Self::text(text, link, pictures, pack),
            B::Image {
                caption,
                name,
                width,
                height,
                gif,
                blurhash,
            } => Self::Image {
                caption,
                name,
                width,
                height,
                gif,
                blurhash,
            },
            B::Video { caption, secs } => Self::Video { caption, secs },
            B::Voice {
                secs,
                played,
                waveform,
            } => Self::Voice {
                secs,
                played,
                waveform,
            },
            B::File { name, size, mime } => Self::File { name, size, mime },
            poll @ B::Poll { .. } => Self::poll(poll),
            B::Event {
                title,
                description,
                start_ms,
                end_ms,
                place,
                going,
                maybe,
                declined,
                mine,
            } => Self::Event {
                title,
                description,
                start_ms,
                end_ms,
                place,
                going,
                maybe,
                declined,
                mine: mine.map(Into::into),
            },
            B::Contact {
                name,
                account,
                username,
            } => Self::Contact {
                name,
                account: account.map(|a| a.to_vec()),
                username,
            },
            place @ B::Location { .. } => Self::location(place),
            B::LocationRequest {
                open_until_ms,
                replies,
            } => Self::LocationRequest {
                open_until_ms,
                replies: replies.into_iter().map(LocationReply::from).collect(),
            },
            B::Sticker {
                emoji,
                pack,
                art,
                description,
            } => Self::Sticker {
                emoji,
                pack: pack.to_vec(),
                art,
                description,
            },
            B::ViewOnce { photo, opened } => Self::ViewOnce { photo, opened },
            B::Deleted => Self::Deleted,
        }
    }
}

/// One emoji's reactions.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reactions {
    /// The emoji, or an emoticon's shortcode.
    pub emoji: String,
    /// An emoticon's picture (32 bytes): draw `reaction_picture` of it, the shortcode
    /// until it arrives.
    pub picture: Option<Vec<u8>>,
    /// Who reacted (16 bytes each).
    pub by: Vec<Vec<u8>>,
    /// This account is among them.
    pub mine: bool,
}

/// A message as the conversation shows it.
#[data]
#[derive(Debug, Clone, PartialEq)]
pub struct MessageEntry {
    /// Its chat (16 bytes).
    pub chat: Vec<u8>,
    /// Its author (16 bytes).
    pub author: Vec<u8>,
    /// Its id (16 bytes).
    pub id: Vec<u8>,
    /// This account wrote it.
    pub mine: bool,
    /// The author's clock (ms).
    pub sent_ms: u64,
    /// When this device stored it (ms).
    pub stored_ms: u64,
    /// Its status.
    pub status: MessageStatus,
    /// What it is.
    pub body: MessageBody,
    /// The message it replies to: author, id (16 bytes each) and its words.
    pub reply_author: Option<Vec<u8>>,
    /// The replied-to message's id.
    pub reply_id: Option<Vec<u8>>,
    /// The story it answers instead of a message, by `reply_author`, while it is up.
    pub reply_story: Option<Vec<u8>>,
    /// The replied-to message's words.
    pub reply_text: String,
    /// Its reactions.
    pub reactions: Vec<Reactions>,
    /// Everyone who reacted, newest first: the Reactions sheet's "All" (each `by` is oldest
    /// first).
    pub reacted: Vec<Vec<u8>>,
    /// Starred.
    pub starred: bool,
    /// Pinned in the chat.
    pub pinned: bool,
    /// Forwarded.
    pub forwarded: bool,
    /// Its files are on this device (downloaded, or sent from here); true without files.
    pub downloaded: bool,
    /// One of its files was deleted from this device to free space: it can't come back.
    pub removed: bool,
    pub edited: bool,
    /// Its album (16 bytes), place and size, when it is one of several sent together.
    pub album: Option<Vec<u8>>,
    /// Its place in the album.
    pub album_index: u32,
    /// The album's size.
    pub album_count: u32,
    /// How many files it has.
    pub files: u32,
}

impl From<core::MessageItem> for MessageEntry {
    fn from(m: core::MessageItem) -> Self {
        Self {
            chat: m.chat.to_vec(),
            author: m.author.to_vec(),
            id: m.id.to_vec(),
            mine: m.mine,
            sent_ms: m.sent_ms,
            stored_ms: m.stored_ms,
            status: m.status.into(),
            body: m.body.into(),
            reply_author: m.reply_to.as_ref().map(|q| q.author.to_vec()),
            reply_id: m
                .reply_to
                .as_ref()
                .filter(|q| !q.story)
                .map(|q| q.id.to_vec()),
            reply_story: m
                .reply_to
                .as_ref()
                .filter(|q| q.live)
                .map(|q| q.id.to_vec()),
            reply_text: m.reply_to.map(|q| q.text).unwrap_or_default(),
            reacted: m.reacted.iter().map(|a| a.to_vec()).collect(),
            reactions: m
                .reactions
                .into_iter()
                .map(|r| Reactions {
                    emoji: r.emoji,
                    picture: r.picture.map(|p| p.to_vec()),
                    by: r.by.iter().map(|a| a.to_vec()).collect(),
                    mine: r.mine,
                })
                .collect(),
            starred: m.starred,
            pinned: m.pinned,
            forwarded: m.forwarded,
            downloaded: m.downloaded,
            removed: m.removed,
            edited: m.edited,
            album: m.album.map(|a| a.id.to_vec()),
            album_index: m.album.map_or(0, |a| a.index),
            album_count: m.album.map_or(0, |a| a.count),
            files: m.files,
        }
    }
}

/// The open conversation, as its stream says it.
#[data]
#[derive(Debug, Clone, PartialEq)]
pub struct ConversationView {
    /// The open chat (16 bytes), none when no chat is open.
    pub chat: Option<Vec<u8>>,
    /// Its latest messages, oldest first.
    pub messages: Vec<MessageEntry>,
    /// Security lines from the oldest of those on, oldest first: placed among the messages
    /// by time.
    pub security: Vec<SecurityLine>,
}

impl From<core::Conversation> for ConversationView {
    fn from(c: core::Conversation) -> Self {
        Self {
            chat: c.chat.map(|c| c.to_vec()),
            messages: c.messages.into_iter().map(MessageEntry::from).collect(),
            security: c.notices.into_iter().map(SecurityLine::from).collect(),
        }
    }
}

/// What a security line in a chat says.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityLineKind {
    /// They linked `count` new devices: their safety number changed.
    NewDevices { count: u32 },
    /// Songbird's key log doesn't match the devices the server lists for them: check the
    /// safety number before sharing anything sensitive.
    KeyLogMismatch,
    /// This account nudged them.
    NudgeSent,
    /// They nudged this account.
    NudgeReceived,
    /// The disappearing-messages timer was set (`secs` 0: off), by this account (`mine`) or by
    /// the line's `who`.
    TimerChanged { secs: u32, mine: bool },
    /// The chat's scene was set for both people (`removed`: taken away), by this account
    /// (`mine`) or by the line's `who`.
    SceneChanged { removed: bool, mine: bool },
    /// The server kept refusing this account's messages here sealed, with no reason this
    /// device could find: they went identified. "Only send sealed" stops that.
    SealedRefused,
    /// Messages of this group were deleted before this device could read them (`certain`), or
    /// may have been.
    Missed { certain: bool },
}

/// The way back into a group whose messages this device missed.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WayBack {
    /// A note asking to be added again is ready in the chat with this person. Only the user
    /// sends it.
    Ask { account: Vec<u8>, name: String },
    /// This account's other device can do it, on its own entry in the member list.
    OtherDevice,
    /// Nobody can: a new group is needed.
    NewGroup,
}

impl From<core::WayBack> for WayBack {
    fn from(w: core::WayBack) -> Self {
        match w {
            core::WayBack::Ask { account, name } => Self::Ask {
                account: account.to_vec(),
                name,
            },
            core::WayBack::OtherDevice => Self::OtherDevice,
            core::WayBack::NewGroup => Self::NewGroup,
        }
    }
}

/// A line in a chat this device keeps (its own, never sent): a security notice, a nudge or a
/// timer change.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityLine {
    /// When this device noticed it (ms).
    pub at_ms: u64,
    /// What it says.
    pub kind: SecurityLineKind,
    /// The name of whoever it is about (a timer's setter); empty when none or this account.
    pub who: String,
}

impl From<core::ChatNotice> for SecurityLine {
    fn from(n: core::ChatNotice) -> Self {
        Self {
            at_ms: n.at_ms,
            kind: match n.kind {
                core::ChatNoticeKind::NewDevices { count } => {
                    SecurityLineKind::NewDevices { count }
                }
                core::ChatNoticeKind::KeyLogMismatch => SecurityLineKind::KeyLogMismatch,
                core::ChatNoticeKind::NudgeSent => SecurityLineKind::NudgeSent,
                core::ChatNoticeKind::NudgeReceived => SecurityLineKind::NudgeReceived,
                core::ChatNoticeKind::TimerChanged { secs, mine } => {
                    SecurityLineKind::TimerChanged { secs, mine }
                }
                core::ChatNoticeKind::SceneChanged { removed, mine } => {
                    SecurityLineKind::SceneChanged { removed, mine }
                }
                core::ChatNoticeKind::SealedRefused => SecurityLineKind::SealedRefused,
                core::ChatNoticeKind::Missed { certain } => SecurityLineKind::Missed { certain },
            },
            who: n.who,
        }
    }
}

/// How one of this account's messages reached the server, for Message info.
/// Everything but `Sealed` went identified: the server saw who sent it.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SentAs {
    /// Not known: sent before this was kept, by another device, or not sent yet.
    Unknown,
    /// Sealed: the server wasn't told who sent it.
    Sealed,
    /// A message request, or to someone who hasn't shared their profile key.
    Request,
    /// A channel post: the server checks who posts.
    Channel,
    /// The server takes no sealed sends.
    ServerOff,
    /// The server refused it sealed.
    Refused,
    /// This device's own group change was in flight.
    GroupChanging,
    /// To this account's own devices.
    Own,
    /// A nudge (the server knows who nudges whom).
    Nudge,
}

impl From<songbird_session::SentAs> for SentAs {
    fn from(v: songbird_session::SentAs) -> Self {
        use songbird_session::SentAs as S;
        match v {
            S::Unknown => Self::Unknown,
            S::Sealed => Self::Sealed,
            S::Request => Self::Request,
            S::Channel => Self::Channel,
            S::ServerOff => Self::ServerOff,
            S::Refused => Self::Refused,
            S::GroupChanging => Self::GroupChanging,
            S::Own => Self::Own,
            S::Nudge => Self::Nudge,
        }
    }
}

/// How far one file message's upload has gone.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadEntry {
    /// The message (16 bytes, this account's).
    pub message: Vec<u8>,
    /// The file going now (from 0); the ones before it are uploaded.
    pub file: u32,
    /// How many files the message has.
    pub files: u32,
    /// The bytes of this file gone so far.
    pub sent: u64,
    /// This file's bytes.
    pub size: u64,
    /// Stopped for want of a connection; it goes on after the next connect or
    /// `resume_uploads`.
    pub paused: bool,
}

impl From<core::Upload> for UploadEntry {
    fn from(u: core::Upload) -> Self {
        Self {
            message: u.message.to_vec(),
            file: u.file,
            files: u.files,
            sent: u.sent,
            size: u.size,
            paused: u.paused,
        }
    }
}

/// The file messages on their way, as their stream says it.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadList {
    pub uploads: Vec<UploadEntry>,
}

/// Whether the key log contradicted itself this session, as its stream says it.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyLogState {
    /// A fork: the server may show this account something others don't see.
    pub forked: bool,
}

/// Who read or got a message, and when.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    /// Who (16 bytes).
    pub account: Vec<u8>,
    /// When it reached them (ms), when known.
    pub delivered_ms: Option<u64>,
    /// When they read it (ms), when known.
    pub read_ms: Option<u64>,
    /// When they played it (ms), when known.
    pub played_ms: Option<u64>,
}

/// A file to send.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileToSend {
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// Its type (`image/jpeg`).
    pub mime: String,
    /// Its name.
    pub name: String,
    /// Pixels (photos and videos).
    pub width: u32,
    /// Pixels.
    pub height: u32,
    /// Milliseconds (audio and video).
    pub duration_ms: u32,
    /// A voice message.
    pub voice: bool,
    /// A GIF.
    pub gif: bool,
    /// Voice messages: amplitude samples.
    pub waveform: Vec<u8>,
    /// A photo's blurred stand-in.
    pub blurhash: String,
}

impl From<FileToSend> for core::OutgoingFile {
    fn from(f: FileToSend) -> Self {
        Self {
            bytes: f.bytes,
            mime: f.mime,
            name: f.name,
            width: f.width,
            height: f.height,
            duration_ms: f.duration_ms,
            voice: f.voice,
            gif: f.gif,
            waveform: f.waveform,
            blurhash: f.blurhash,
        }
    }
}

// ---------------------------------------------------------------------- onboarding, profile

/// Who a username or a link found.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// An account: open a chat with it.
    Account { account: Vec<u8>, username: String },
    /// A group the link joined.
    Group { group: Vec<u8> },
    /// A group whose admins must let this account in first.
    WaitingForApproval,
}

impl From<core::Found> for Found {
    fn from(f: core::Found) -> Self {
        match f {
            core::Found::Account { account, username } => Self::Account {
                account: account.to_vec(),
                username,
            },
            core::Found::Group { group } => Self::Group {
                group: group.to_vec(),
            },
            core::Found::WaitingForApproval => Self::WaitingForApproval,
        }
    }
}

/// Invites this account may make.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invites {
    /// How many more codes it may create.
    pub allowance: u64,
    /// The server takes new accounts only with a code.
    pub invite_only: bool,
}

/// This account's profile.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// The name contacts see.
    pub name: String,
    /// About.
    pub about: String,
    /// The status line.
    pub status: String,
    /// The status's emoji.
    pub status_emoji: String,
    /// When the status clears (ms; 0 never).
    pub status_expires_ms: u64,
    /// The username, once claimed.
    pub username: Option<String>,
    /// The photo's object (32 bytes), empty without one: a new photo is a new object, so the
    /// app asks for it again ([`SongbirdCore::avatar`]) when this changes.
    pub photo: Vec<u8>,
}

impl From<core::MyProfile> for Profile {
    fn from(p: core::MyProfile) -> Self {
        let status = p.status.unwrap_or_default();
        Self {
            name: p.name,
            about: p.about,
            status: status.text,
            status_emoji: status.emoji,
            status_expires_ms: status.expires_ms,
            username: p.username,
            photo: p.avatar.map(|(id, _)| id.to_vec()).unwrap_or_default(),
        }
    }
}

/// Someone who opened or liked a post of this account.
#[data]
#[derive(Clone, PartialEq, Eq)]
pub struct StoryPerson {
    pub peer: Vec<u8>,
    pub liked: bool,
    pub seen: bool,
}
impl std::fmt::Debug for StoryPerson {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StoryPerson(..)")
    }
}

/// A live Story. Media is fetched only when explicitly opened.
#[data]
#[derive(Clone, PartialEq, Eq)]
pub struct StoryFrame {
    pub seen: bool,
    pub liked: bool,
    pub allow_likes: bool,
    pub allow_replies: bool,
    pub author: Vec<u8>,
    pub id: Vec<u8>,
    pub expires_ms: u64,
    pub text: String,
    pub palette: u32,
    pub font: u32,
    pub mime: String,
}
impl From<core::stories::Frame> for StoryFrame {
    fn from(f: core::stories::Frame) -> Self {
        Self {
            seen: f.seen,
            liked: f.liked,
            allow_likes: f.post.allow_likes,
            allow_replies: f.post.allow_replies,
            author: f.author.to_vec(),
            id: f.id.to_vec(),
            expires_ms: f.expires_ms,
            text: f.post.text,
            palette: f.post.palette,
            font: f.post.font,
            mime: f.post.media.map(|p| p.content_type).unwrap_or_default(),
        }
    }
}

/// A live story an answer is about.
#[data]
#[derive(Clone, PartialEq, Eq)]
pub struct StoryPreview {
    pub frame: StoryFrame,
    /// The small JPEG kept of it on this device, or empty.
    pub picture: Vec<u8>,
    /// This account's own photo or clip while no picture of it is kept, or empty: make one and
    /// keep it with `keep_story_picture`.
    pub media: Vec<u8>,
}
impl std::fmt::Debug for StoryPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StoryPreview(..)")
    }
}

impl std::fmt::Debug for StoryFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StoryFrame(..)")
    }
}

/// What this device knows about another account.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// Their profile's name.
    pub name: String,
    /// The username typed to reach them.
    pub username: String,
    /// Their about.
    pub about: String,
    /// Their status line.
    pub status: String,
    /// Its emoji.
    pub status_emoji: String,
    /// When it clears (ms; 0 never).
    pub status_expires_ms: u64,
    /// Their photo's object, empty without one (as [`Profile::photo`]).
    pub photo: Vec<u8>,
}

impl From<core::Known> for Person {
    fn from(k: core::Known) -> Self {
        let status = k.status.unwrap_or_default();
        Self {
            name: k.name,
            username: k.username,
            about: k.about,
            status: status.text,
            status_emoji: status.emoji,
            status_expires_ms: status.expires_ms,
            photo: k.avatar.map(|(id, _)| id).unwrap_or_default(),
        }
    }
}

// ---------------------------------------------------------------------- contacts

/// A saved contact.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    /// Its id (empty for a new one).
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its username, without the `@`.
    pub username: String,
    /// Notes.
    pub notes: String,
    /// Buddy-list groups.
    pub groups: Vec<String>,
}

impl From<core::SavedContact> for Contact {
    fn from(c: core::SavedContact) -> Self {
        Self {
            id: c.id,
            name: c.name,
            username: c.username,
            notes: c.notes,
            groups: c.groups,
        }
    }
}

impl From<Contact> for core::SavedContact {
    fn from(c: Contact) -> Self {
        Self {
            id: c.id,
            name: c.name,
            username: c.username,
            notes: c.notes,
            groups: c.groups,
        }
    }
}

/// The saved contacts, as their stream says them.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactList {
    /// A to Z.
    pub contacts: Vec<Contact>,
}

/// A safety number.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafetyNumber {
    /// The 60 digits.
    pub digits: String,
    /// What the QR code carries.
    pub qr: Vec<u8>,
    /// Marked verified.
    pub verified: bool,
}

/// What reporting someone could send.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reportable {
    /// They wrote as a stranger, in the last 30 days: they can be reported.
    pub provable: bool,
    /// Their newest messages that can be shown with it, oldest first.
    pub messages: Vec<ReportableMessage>,
}

/// A message that can be shown with a report.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportableMessage {
    /// Its id (16 bytes).
    pub id: Vec<u8>,
    /// When it was sent (ms since 1970).
    pub at_ms: u64,
    /// All its words, as they'd be sent.
    pub text: String,
    /// Photos, videos and files it carries: whoever reads the report can open them.
    pub files: u32,
}

// ---------------------------------------------------------------------- groups

/// A member's role.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupRole {
    /// Reads only (a channel's subscribers).
    ReadOnly,
    /// A member.
    Member,
    /// A moderator.
    Moderator,
    /// An admin.
    Admin,
    /// The owner.
    Owner,
}

impl From<core::Role> for GroupRole {
    fn from(r: core::Role) -> Self {
        match r {
            core::Role::ReadOnly => Self::ReadOnly,
            core::Role::Member => Self::Member,
            core::Role::Moderator => Self::Moderator,
            core::Role::Admin => Self::Admin,
            core::Role::Owner => Self::Owner,
        }
    }
}

impl From<GroupRole> for core::Role {
    fn from(r: GroupRole) -> Self {
        match r {
            GroupRole::ReadOnly => Self::ReadOnly,
            GroupRole::Member => Self::Member,
            GroupRole::Moderator => Self::Moderator,
            GroupRole::Admin => Self::Admin,
            GroupRole::Owner => Self::Owner,
        }
    }
}

/// A group member.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupMember {
    /// Their account (16 bytes).
    pub account: Vec<u8>,
    /// Their name.
    pub name: String,
    /// Their role.
    pub role: GroupRole,
    /// This account.
    pub me: bool,
}

/// What a group allows.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupRules {
    /// Only admins send.
    pub admins_send: bool,
    /// Only admins add people.
    pub admins_add: bool,
    /// Only admins edit the info.
    pub admins_edit: bool,
    /// Only admins start calls.
    pub admins_call: bool,
    /// Joining by link waits for an admin.
    pub approval: bool,
}

impl From<core::GroupPolicy> for GroupRules {
    fn from(p: core::GroupPolicy) -> Self {
        Self {
            admins_send: p.admins_send,
            admins_add: p.admins_add,
            admins_edit: p.admins_edit,
            admins_call: p.admins_call,
            approval: p.approval,
        }
    }
}

impl From<GroupRules> for core::GroupPolicy {
    fn from(p: GroupRules) -> Self {
        Self {
            admins_send: p.admins_send,
            admins_add: p.admins_add,
            admins_edit: p.admins_edit,
            admins_call: p.admins_call,
            approval: p.approval,
        }
    }
}

/// What a group's invite link was made with.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupLinkTerms {
    /// Joins wait for an admin.
    pub approval: bool,
    /// When it stops working (ms; 0 never).
    pub expires_ms: u64,
    /// How many joins it allows (0 any).
    pub max_uses: u32,
}

/// A group's info screen.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupDetails {
    /// A signed device list no longer includes a current group device.
    pub removal_pending: bool,
    /// A signed device on this account still needs group admission.
    pub missing_devices: bool,
    /// Initial invitations on this device still await acknowledgement.
    pub invitations_pending: bool,
    /// The group (16 bytes).
    pub id: Vec<u8>,
    /// Its title.
    pub title: String,
    /// Its description.
    pub about: String,
    /// A channel.
    pub channel: bool,
    /// This account's role.
    pub my_role: GroupRole,
    /// Owners and admins first.
    pub members: Vec<GroupMember>,
    /// What it allows.
    pub rules: GroupRules,
    /// The invite link this device made.
    pub link: Option<String>,
    /// What that link was made with, when this device knows.
    pub link_terms: Option<GroupLinkTerms>,
    /// This account may edit the info.
    pub may_edit: bool,
    /// This account may manage links.
    pub may_manage_links: bool,
    /// This account may pin and delete other people's messages for everyone.
    pub may_moderate: bool,
    /// Its members send each other receipts (groups of up to 32 people).
    pub receipts: bool,
}

impl From<core::GroupInfo> for GroupDetails {
    fn from(g: core::GroupInfo) -> Self {
        Self {
            removal_pending: g.removal_pending,
            missing_devices: g.missing_devices,
            invitations_pending: g.invitations_pending,
            id: g.id.to_vec(),
            title: g.title,
            about: g.about,
            channel: g.channel,
            my_role: g.my_role.into(),
            members: g
                .members
                .into_iter()
                .map(|m| GroupMember {
                    account: m.account.to_vec(),
                    name: m.name,
                    role: m.role.into(),
                    me: m.me,
                })
                .collect(),
            rules: g.policy.into(),
            link: g.link,
            link_terms: g.link_terms.map(|t| GroupLinkTerms {
                approval: t.approval,
                expires_ms: t.expires_ms,
                max_uses: t.max_uses,
            }),
            may_edit: g.may_edit,
            may_manage_links: g.may_manage_links,
            may_moderate: g.may_moderate,
            receipts: g.receipts,
        }
    }
}

/// Local requests for device verification or an expanded send audience.
#[data]
#[derive(Clone, PartialEq, Eq)]
pub struct GroupKeyReview {
    pub token: String,
    pub title: String,
    pub sender: String,
    pub invitation: bool,
    pub applicant: bool,
    pub accounts: Vec<String>,
    pub outgoing: bool,
    pub preview: String,
    pub recipients: Vec<String>,
}
impl std::fmt::Debug for GroupKeyReview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GroupKeyReview(..)")
    }
}

/// A join request.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinRequest {
    /// Who (16 bytes).
    pub account: Vec<u8>,
    /// When (ms).
    pub at_ms: u64,
}

/// A line of a group's change log.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupChange {
    /// When (ms).
    pub at_ms: u64,
    /// What, in words.
    pub text: String,
}

// ---------------------------------------------------------------------- settings

/// Who sees something.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// Everyone.
    Everyone,
    /// Contacts only.
    Contacts,
    /// Nobody.
    Nobody,
}

impl From<core::Audience> for Audience {
    fn from(a: core::Audience) -> Self {
        match a {
            core::Audience::Everyone => Self::Everyone,
            core::Audience::Contacts => Self::Contacts,
            core::Audience::Nobody => Self::Nobody,
        }
    }
}

impl From<Audience> for core::Audience {
    fn from(a: Audience) -> Self {
        match a {
            Audience::Everyone => Self::Everyone,
            Audience::Contacts => Self::Contacts,
            Audience::Nobody => Self::Nobody,
        }
    }
}

/// The app's look.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    /// As the system.
    System,
    /// Light.
    Light,
    /// Dark.
    Dark,
    /// High contrast.
    HighContrast,
}

impl From<core::ThemeChoice> for Theme {
    fn from(t: core::ThemeChoice) -> Self {
        match t {
            core::ThemeChoice::System => Self::System,
            core::ThemeChoice::Light => Self::Light,
            core::ThemeChoice::Dark => Self::Dark,
            core::ThemeChoice::HighContrast => Self::HighContrast,
        }
    }
}

impl From<Theme> for core::ThemeChoice {
    fn from(t: Theme) -> Self {
        match t {
            Theme::System => Self::System,
            Theme::Light => Self::Light,
            Theme::Dark => Self::Dark,
            Theme::HighContrast => Self::HighContrast,
        }
    }
}

/// When the app locks itself.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockAfter {
    /// At once.
    Immediately,
    /// After a minute.
    Minute,
    /// After an hour.
    Hour,
}

impl From<core::LockAfter> for LockAfter {
    fn from(l: core::LockAfter) -> Self {
        match l {
            core::LockAfter::Immediately => Self::Immediately,
            core::LockAfter::Minute => Self::Minute,
            core::LockAfter::Hour => Self::Hour,
        }
    }
}

impl From<LockAfter> for core::LockAfter {
    fn from(l: LockAfter) -> Self {
        match l {
            LockAfter::Immediately => Self::Immediately,
            LockAfter::Minute => Self::Minute,
            LockAfter::Hour => Self::Hour,
        }
    }
}

/// A broadcast list.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BroadcastList {
    /// Its id.
    pub id: u64,
    /// Its name.
    pub name: String,
    /// Its members (chat IDs).
    pub members: Vec<u64>,
}

/// What sending to a broadcast list did.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BroadcastSent {
    /// The people it went to.
    pub sent: u32,
    /// The people it skipped: they haven't saved this account, or are blocked.
    pub skipped: u32,
}

/// Every setting.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSettings {
    pub last_seen: Audience,
    pub online: Audience,
    pub online_same_as_last_seen: bool,
    pub photo: Audience,
    pub about: Audience,
    pub status: Audience,
    pub groups_add: Audience,
    pub read_receipts: bool,
    /// "Only send sealed": what can't go sealed to another account fails, saying why.
    pub sealed_only: bool,
    pub typing_indicators: bool,
    /// The default disappearing timer for new chats (s; 0 off).
    pub default_timer_secs: u32,
    pub link_previews: bool,
    pub security_notifications: bool,
    pub discoverable: bool,
    pub message_requests: bool,
    pub inactivity_months: u8,
    pub notify_messages: bool,
    pub notify_groups: bool,
    pub notify_calls: bool,
    pub reactions_messages: bool,
    pub reactions_groups: bool,
    pub notify_sound: bool,
    pub hide_notification_content: bool,
    pub ringtone: String,
    pub message_tone: String,
    pub group_tone: String,
    pub theme: Theme,
    pub app_icon: u8,
    pub app_tint: u8,
    pub chat_wallpaper: u8,
    pub animations: bool,
    pub default_reactions: Vec<String>,
    pub keep_archived: bool,
    pub nudges: bool,
    pub sound_stickers_autoplay: bool,
    pub lists: Vec<String>,
    pub links: Vec<String>,
    pub broadcasts: Vec<BroadcastList>,
    pub auto_photos_wifi: bool,
    pub auto_photos_cellular: bool,
    pub auto_audio_wifi: bool,
    pub auto_audio_cellular: bool,
    pub auto_video_wifi: bool,
    pub auto_video_cellular: bool,
    pub auto_docs_wifi: bool,
    pub auto_docs_cellular: bool,
    pub hd_uploads: bool,
    pub app_lock: bool,
    pub app_lock_after: LockAfter,
    pub app_lock_biometrics: bool,
    pub block_screenshots: bool,
    pub hide_in_switcher: bool,
    pub enter_sends: bool,
    pub save_to_photos: bool,
    pub low_data_calls: bool,
    /// The proxy (empty: none).
    pub proxy: String,
    pub crash_reports: bool,
    pub launch_at_login: bool,
}

impl From<core::Settings> for AppSettings {
    fn from(s: core::Settings) -> Self {
        Self {
            last_seen: s.last_seen.into(),
            online: s.online.into(),
            online_same_as_last_seen: s.online_same_as_last_seen,
            photo: s.photo.into(),
            about: s.about.into(),
            status: s.status.into(),
            groups_add: s.groups_add.into(),
            read_receipts: s.read_receipts,
            sealed_only: s.sealed_only,
            typing_indicators: s.typing_indicators,
            default_timer_secs: s.default_timer.map_or(0, core::Disappear::secs),
            link_previews: s.link_previews,
            security_notifications: s.security_notifications,
            discoverable: s.discoverable,
            message_requests: s.message_requests,
            inactivity_months: s.inactivity_months,
            notify_messages: s.notify_messages,
            notify_groups: s.notify_groups,
            notify_calls: s.notify_calls,
            reactions_messages: s.reactions_messages,
            reactions_groups: s.reactions_groups,
            notify_sound: s.notify_sound,
            hide_notification_content: s.hide_notification_content,
            ringtone: s.ringtone,
            message_tone: s.message_tone,
            group_tone: s.group_tone,
            theme: s.theme.into(),
            app_icon: s.app_icon,
            app_tint: s.app_tint,
            chat_wallpaper: s.chat_wallpaper,
            animations: s.animations,
            default_reactions: s.default_reactions,
            keep_archived: s.keep_archived,
            nudges: s.nudges,
            sound_stickers_autoplay: s.sound_stickers_autoplay,
            lists: s.lists,
            links: s.links,
            broadcasts: s
                .broadcasts
                .into_iter()
                .map(|b| BroadcastList {
                    id: b.id,
                    name: b.name,
                    members: b.members,
                })
                .collect(),
            auto_photos_wifi: s.auto_photos.0,
            auto_photos_cellular: s.auto_photos.1,
            auto_audio_wifi: s.auto_audio.0,
            auto_audio_cellular: s.auto_audio.1,
            auto_video_wifi: s.auto_video.0,
            auto_video_cellular: s.auto_video.1,
            auto_docs_wifi: s.auto_docs.0,
            auto_docs_cellular: s.auto_docs.1,
            hd_uploads: s.hd_uploads,
            app_lock: s.app_lock,
            app_lock_after: s.app_lock_after.into(),
            app_lock_biometrics: s.app_lock_biometrics,
            block_screenshots: s.block_screenshots,
            hide_in_switcher: s.hide_in_switcher,
            enter_sends: s.enter_sends,
            save_to_photos: s.save_to_photos,
            low_data_calls: s.low_data_calls,
            proxy: s.proxy.unwrap_or_default(),
            crash_reports: s.crash_reports,
            launch_at_login: s.launch_at_login,
        }
    }
}

impl TryFrom<AppSettings> for core::Settings {
    type Error = CoreFailure;

    fn try_from(s: AppSettings) -> Result<Self, CoreFailure> {
        let default_timer = match s.default_timer_secs {
            0 => None,
            secs => Some(core::Disappear::of_secs(secs).ok_or(CoreFailure::Rejected {
                reason: "messages disappear after a day, a week or 4 weeks".into(),
            })?),
        };
        Ok(Self {
            last_seen: s.last_seen.into(),
            online: s.online.into(),
            online_same_as_last_seen: s.online_same_as_last_seen,
            photo: s.photo.into(),
            about: s.about.into(),
            status: s.status.into(),
            groups_add: s.groups_add.into(),
            read_receipts: s.read_receipts,
            sealed_only: s.sealed_only,
            typing_indicators: s.typing_indicators,
            default_timer,
            link_previews: s.link_previews,
            security_notifications: s.security_notifications,
            discoverable: s.discoverable,
            message_requests: s.message_requests,
            inactivity_months: s.inactivity_months,
            notify_messages: s.notify_messages,
            notify_groups: s.notify_groups,
            notify_calls: s.notify_calls,
            reactions_messages: s.reactions_messages,
            reactions_groups: s.reactions_groups,
            notify_sound: s.notify_sound,
            hide_notification_content: s.hide_notification_content,
            ringtone: s.ringtone,
            message_tone: s.message_tone,
            group_tone: s.group_tone,
            theme: s.theme.into(),
            app_icon: s.app_icon,
            app_tint: s.app_tint,
            chat_wallpaper: s.chat_wallpaper,
            animations: s.animations,
            default_reactions: s.default_reactions,
            keep_archived: s.keep_archived,
            nudges: s.nudges,
            sound_stickers_autoplay: s.sound_stickers_autoplay,
            lists: s.lists,
            links: s.links,
            broadcasts: s
                .broadcasts
                .into_iter()
                .map(|b| core::Broadcast {
                    id: b.id,
                    name: b.name,
                    members: b.members,
                })
                .collect(),
            auto_photos: (s.auto_photos_wifi, s.auto_photos_cellular),
            auto_audio: (s.auto_audio_wifi, s.auto_audio_cellular),
            auto_video: (s.auto_video_wifi, s.auto_video_cellular),
            auto_docs: (s.auto_docs_wifi, s.auto_docs_cellular),
            hd_uploads: s.hd_uploads,
            app_lock: s.app_lock,
            app_lock_after: s.app_lock_after.into(),
            app_lock_biometrics: s.app_lock_biometrics,
            block_screenshots: s.block_screenshots,
            hide_in_switcher: s.hide_in_switcher,
            enter_sends: s.enter_sends,
            save_to_photos: s.save_to_photos,
            low_data_calls: s.low_data_calls,
            proxy: (!s.proxy.trim().is_empty()).then(|| s.proxy.trim().to_owned()),
            crash_reports: s.crash_reports,
            launch_at_login: s.launch_at_login,
        })
    }
}

/// The sync problem, as its stream says it.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncProblem {
    /// The problem in words; none once a sync passes.
    pub problem: Option<String>,
}

// ---------------------------------------------------------------------- the account

/// What a new passkey must be made with: the relying party, the server's challenge, and the
/// account as the passkey's user.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyRegistration {
    pub rp_id: String,
    pub challenge: Vec<u8>,
    pub user_id: Vec<u8>,
    pub user_name: String,
}

/// The account's second factors.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Factors {
    /// A two-step PIN is set.
    pub pin: bool,
    /// Seconds until a PIN locked by wrong tries may be tried again (0: not locked).
    pub pin_locked_secs: u64,
    /// Too many wrong tries: set the PIN again.
    pub pin_unusable: bool,
    /// Passkeys registered.
    pub passkeys: u32,
}

// ---------------------------------------------------------------------- app lock

/// Whether the app lock is on, and how the passcode's guesses stand.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockStatus {
    /// A passcode is set and the lock is on.
    pub on: bool,
    /// Wrong guesses since the last right one.
    pub wrong: u32,
    /// The wait before the next guess (ms); 0 when one may be made now.
    pub wait_ms: u64,
}

impl From<songbird_session::LockStatus> for LockStatus {
    fn from(s: songbird_session::LockStatus) -> Self {
        Self {
            on: s.on,
            wrong: s.wrong,
            wait_ms: s.wait_ms,
        }
    }
}

/// What a passcode opened.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unlock {
    /// It was right.
    Opened,
    /// It was wrong: the count and the wait it earned (ms).
    Wrong {
        /// Wrong guesses since the last right one.
        wrong: u32,
        /// The wait before the next guess (ms).
        wait_ms: u64,
    },
    /// A wait is still running: nothing was checked.
    Waiting {
        /// The wait left (ms).
        wait_ms: u64,
    },
}

impl From<songbird_session::Unlock> for Unlock {
    fn from(u: songbird_session::Unlock) -> Self {
        match u {
            songbird_session::Unlock::Opened => Self::Opened,
            songbird_session::Unlock::Wrong { wrong, wait_ms } => Self::Wrong { wrong, wait_ms },
            songbird_session::Unlock::Waiting { wait_ms } => Self::Waiting { wait_ms },
        }
    }
}

// ---------------------------------------------------------------------- presence

/// What the user chose for themselves ('s presence pills).
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresenceChoice {
    /// Online while the app is in front.
    Online,
    /// Away.
    Away,
    /// Busy.
    Busy,
    /// Invisible: nothing is ever sent.
    Invisible,
}

impl From<core::PresenceChoice> for PresenceChoice {
    fn from(c: core::PresenceChoice) -> Self {
        match c {
            core::PresenceChoice::Online => Self::Online,
            core::PresenceChoice::Away => Self::Away,
            core::PresenceChoice::Busy => Self::Busy,
            core::PresenceChoice::Invisible => Self::Invisible,
        }
    }
}

impl From<PresenceChoice> for core::PresenceChoice {
    fn from(c: PresenceChoice) -> Self {
        match c {
            PresenceChoice::Online => Self::Online,
            PresenceChoice::Away => Self::Away,
            PresenceChoice::Busy => Self::Busy,
            PresenceChoice::Invisible => Self::Invisible,
        }
    }
}

/// What a contact's presence shows.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresenceState {
    /// Their app is in front.
    Online,
    /// Away.
    Away,
    /// Busy.
    Busy,
    /// Offline since `last_seen_ms`.
    LastSeen,
    /// Offline, when not shared.
    Recently,
}

/// One contact's presence, as their app last said.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactPresence {
    pub account: Vec<u8>,
    pub state: PresenceState,
    /// With [`PresenceState::LastSeen`]: the minute (ms); else 0.
    pub last_seen_ms: u64,
}

/// Every contact presence has been heard from.
#[data]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PresenceList {
    pub contacts: Vec<ContactPresence>,
}

impl From<std::collections::HashMap<[u8; 16], core::Seen>> for PresenceList {
    fn from(m: std::collections::HashMap<[u8; 16], core::Seen>) -> Self {
        let mut contacts: Vec<ContactPresence> = m
            .into_iter()
            .map(|(account, seen)| {
                let (state, last_seen_ms) = match seen {
                    core::Seen::Online => (PresenceState::Online, 0),
                    core::Seen::Away => (PresenceState::Away, 0),
                    core::Seen::Busy => (PresenceState::Busy, 0),
                    core::Seen::LastSeen(at) => (PresenceState::LastSeen, at),
                    core::Seen::Recently => (PresenceState::Recently, 0),
                };
                ContactPresence {
                    account: account.to_vec(),
                    state,
                    last_seen_ms,
                }
            })
            .collect();
        contacts.sort_by(|a, b| a.account.cmp(&b.account));
        Self { contacts }
    }
}

// ---------------------------------------------------------------------- streams

/// The services' state streams.
pub(crate) struct Streams {
    chats: Arc<EventSubscription<ChatList>>,
    conversation: Arc<EventSubscription<ConversationView>>,
    settings: Arc<EventSubscription<AppSettings>>,
    profile: Arc<EventSubscription<Profile>>,
    contacts: Arc<EventSubscription<ContactList>>,
    sync: Arc<EventSubscription<SyncProblem>>,
    calls: Arc<EventSubscription<CallHistory>>,
    key_log: Arc<EventSubscription<KeyLogState>>,
    uploads: Arc<EventSubscription<UploadList>>,
    presence: Arc<EventSubscription<PresenceChoice>>,
    contact_presence: Arc<EventSubscription<PresenceList>>,
}

impl Streams {
    pub(crate) fn new() -> Self {
        Self {
            chats: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            conversation: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            settings: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            profile: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            contacts: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            sync: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            calls: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            key_log: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            uploads: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            presence: Arc::new(EventSubscription::new(STREAM_BUFFER)),
            contact_presence: Arc::new(EventSubscription::new(STREAM_BUFFER)),
        }
    }

    pub(crate) fn feed(&self, core: &Core) {
        feed_opened(
            core,
            core.call_history().changes(),
            &self.calls,
            CallHistory::from,
        );
        feed_opened(core, core.chats().changes(), &self.chats, |c| ChatList {
            chats: c.into_iter().map(ChatEntry::from).collect(),
        });
        feed_opened(
            core,
            core.conversation().changes(),
            &self.conversation,
            ConversationView::from,
        );
        feed_opened(
            core,
            core.settings().changes(),
            &self.settings,
            AppSettings::from,
        );
        feed_opened(core, core.profile().changes(), &self.profile, Profile::from);
        feed_opened(core, core.contacts().changes(), &self.contacts, |c| {
            ContactList {
                contacts: c.into_iter().map(Contact::from).collect(),
            }
        });
        feed_opened(core, core.sync_problem().changes(), &self.sync, |problem| {
            SyncProblem { problem }
        });
        feed_opened(
            core,
            core.key_log_forked().changes(),
            &self.key_log,
            |forked| KeyLogState { forked },
        );
        feed_opened(
            core,
            core.presence().changes(),
            &self.presence,
            PresenceChoice::from,
        );
        feed_opened(
            core,
            core.contact_presence().changes(),
            &self.contact_presence,
            PresenceList::from,
        );
        feed_opened(core, core.uploads().changes(), &self.uploads, |u| {
            UploadList {
                uploads: u.into_iter().map(UploadEntry::from).collect(),
            }
        });
    }
}

fn ids(list: &[Vec<u8>], what: &str) -> Result<Vec<[u8; 16]>, CoreFailure> {
    list.iter().map(|b| id16(b, what)).collect()
}

// ---------------------------------------------------------------------- commands

// ---------------------------------------------------------------------- devices and linking

/// Where linking stands on the new device.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkStep {
    /// Linked: the account is this device's.
    Linked { account: AccountInfo },
    /// The account has a second factor: ask for its PIN or a passkey.
    NeedsFactor,
    /// The PIN or passkey given wasn't right.
    WrongFactor,
}

impl From<core::LinkStep> for LinkStep {
    fn from(s: core::LinkStep) -> Self {
        match s {
            core::LinkStep::Linked(a) => Self::Linked { account: a.into() },
            core::LinkStep::NeedsFactor => Self::NeedsFactor,
            core::LinkStep::WrongFactor => Self::WrongFactor,
        }
    }
}

/// What a passkey signs to approve this link.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyChallenge {
    pub rp_id: String,
    pub challenge: Vec<u8>,
}

/// A passkey's assertion, as the platform's authenticator gave it.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyAssertion {
    pub credential_id: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    pub client_data_json: Vec<u8>,
    pub signature: Vec<u8>,
}

/// One of the account's devices.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: Vec<u8>,
    pub name: String,
    pub primary: bool,
    /// The device this core runs on.
    pub current: bool,
    pub pending: bool,
}

impl From<core::DeviceInfo> for Device {
    fn from(d: core::DeviceInfo) -> Self {
        Self {
            id: d.id.to_vec(),
            name: d.name,
            primary: d.primary,
            current: d.this_device,
            pending: d.pending,
        }
    }
}

// ---------------------------------------------------------------------- calls tab

/// Which way a call went.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallDirection {
    Incoming,
    Outgoing,
    Missed,
    Failed,
}

/// One call in the history.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallEntry {
    pub id: Vec<u8>,
    pub chat: Vec<u8>,
    pub group: bool,
    pub video: bool,
    pub direction: CallDirection,
    pub at_ms: u64,
    pub secs: u32,
    /// The device of this account that answered it, or that it moved to (empty: unnamed).
    pub elsewhere: Option<String>,
}

/// The call history, newest first.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallHistory {
    pub calls: Vec<CallEntry>,
}

impl From<Vec<core::CallRecord>> for CallHistory {
    fn from(list: Vec<core::CallRecord>) -> Self {
        use core::CallDirection as D;
        Self {
            calls: list
                .into_iter()
                .map(|r| CallEntry {
                    id: r.id.to_vec(),
                    chat: r.chat.to_vec(),
                    group: r.group,
                    video: r.video,
                    direction: match r.direction {
                        D::Incoming => CallDirection::Incoming,
                        D::Outgoing => CallDirection::Outgoing,
                        D::Missed => CallDirection::Missed,
                        D::Failed => CallDirection::Failed,
                    },
                    at_ms: r.at_ms,
                    secs: r.secs,
                    elsewhere: r.elsewhere,
                })
                .collect(),
        }
    }
}

/// A call link this device made.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallLink {
    pub url: String,
    pub name: String,
    pub video: bool,
    pub lobby: bool,
    pub expires_ms: u64,
}

impl From<core::CallLinkInfo> for CallLink {
    fn from(l: core::CallLinkInfo) -> Self {
        Self {
            url: l.url,
            name: l.name,
            video: l.video,
            lobby: l.lobby,
            expires_ms: l.expires_ms,
        }
    }
}

#[export]
impl SongbirdCore {
    // ---------------------------------------------------------------- streams

    /// The chat list now.
    pub fn chat_list(&self) -> ChatList {
        ChatList {
            chats: self
                .core()
                .map(|c| c.chats().get().into_iter().map(ChatEntry::from).collect())
                .unwrap_or_default(),
        }
    }

    /// The chat list from now on, starting with the current one.
    #[ffi_stream(item = ChatList)]
    pub fn chat_lists(&self) -> Arc<EventSubscription<ChatList>> {
        Arc::clone(&self.views.chats)
    }

    /// The open conversation now.
    pub fn conversation(&self) -> ConversationView {
        self.core().map_or(
            ConversationView {
                chat: None,
                messages: Vec::new(),
                security: Vec::new(),
            },
            |c| c.conversation().get().into(),
        )
    }

    /// The open conversation from now on.
    #[ffi_stream(item = ConversationView)]
    pub fn conversations(&self) -> Arc<EventSubscription<ConversationView>> {
        Arc::clone(&self.views.conversation)
    }

    /// Every setting now.
    pub fn settings(&self) -> AppSettings {
        self.core()
            .map_or_else(|_| core::Settings::default(), |c| c.settings().get())
            .into()
    }

    /// The settings from now on.
    #[ffi_stream(item = AppSettings)]
    pub fn settings_changes(&self) -> Arc<EventSubscription<AppSettings>> {
        Arc::clone(&self.views.settings)
    }

    /// This account's profile now.
    pub fn profile(&self) -> Profile {
        self.core()
            .map(|c| c.profile().get())
            .unwrap_or_default()
            .into()
    }

    /// The profile from now on.
    #[ffi_stream(item = Profile)]
    pub fn profiles(&self) -> Arc<EventSubscription<Profile>> {
        Arc::clone(&self.views.profile)
    }

    /// The saved contacts now.
    pub fn saved_contacts(&self) -> ContactList {
        ContactList {
            contacts: self
                .core()
                .map(|c| c.contacts().get().into_iter().map(Contact::from).collect())
                .unwrap_or_default(),
        }
    }

    /// The saved contacts from now on.
    #[ffi_stream(item = ContactList)]
    pub fn contact_lists(&self) -> Arc<EventSubscription<ContactList>> {
        Arc::clone(&self.views.contacts)
    }

    /// The sync problems from now on.
    #[ffi_stream(item = SyncProblem)]
    pub fn sync_problems(&self) -> Arc<EventSubscription<SyncProblem>> {
        Arc::clone(&self.views.sync)
    }

    /// Whether the key log contradicted itself this session.
    pub fn key_log(&self) -> KeyLogState {
        KeyLogState {
            forked: self.core().is_ok_and(|c| c.key_log_forked().get()),
        }
    }

    /// The key log's state from now on.
    #[ffi_stream(item = KeyLogState)]
    pub fn key_log_states(&self) -> Arc<EventSubscription<KeyLogState>> {
        Arc::clone(&self.views.key_log)
    }

    // ---------------------------------------------------------------- media helpers

    /// A photo's blurred stand-in, from the photo drawn small: `rgb` is 3 bytes a
    /// pixel, rows top to bottom, at most 32 pixels a side. Empty when it can't be made (the
    /// photo is still sent without one).
    pub fn blurhash(&self, rgb: Vec<u8>, width: u32, height: u32) -> String {
        core::blurhash_of_pixels(&rgb, width, height)
    }

    /// The picture a stand-in describes, `width` × `height` pixels of opaque RGBA (at most 64
    /// a side); none for a hash that isn't one.
    pub fn blurhash_pixels(&self, hash: String, width: u32, height: u32) -> Option<Vec<u8>> {
        core::blurhash_pixels(&hash, width, height)
    }

    // ---------------------------------------------------------------- onboarding

    /// Why a username isn't one, in words; none when it is.
    pub fn username_problem(&self, name: String) -> Option<String> {
        core::check_username(&name).err().map(str::to_owned)
    }

    /// Creates the account, then claims `username`.
    pub async fn register_with_username(
        &self,
        invite: Option<String>,
        username: String,
    ) -> Result<AccountInfo, CoreFailure> {
        self.on_core(move |core| async move { core.register_with_username(invite, username).await })
            .await
            .map(AccountInfo::from)
    }

    /// Claims a username (the old one is released).
    pub async fn claim_username(&self, name: String) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.claim_username(name).await })
            .await
    }

    /// The username link, once made.
    pub async fn username_link(&self) -> Result<Option<String>, CoreFailure> {
        self.on_core(|core| async move { core.username_link().await })
            .await
    }

    /// Makes the username link (again: the old one stops working).
    pub async fn make_username_link(&self) -> Result<String, CoreFailure> {
        self.on_core(|core| async move { core.make_username_link().await })
            .await
    }

    /// Finds who a username, username link or group link names.
    pub async fn find(&self, input: String) -> Result<Found, CoreFailure> {
        self.on_core(move |core| async move { core.find(input).await })
            .await
            .map(Found::from)
    }

    /// How many invites this account may still make.
    pub async fn invite_allowance(&self) -> Result<Invites, CoreFailure> {
        self.on_core(|core| async move { core.invite_allowance().await })
            .await
            .map(|a| Invites {
                allowance: a.allowance,
                invite_only: a.invite_only,
            })
    }

    /// Makes an invite code.
    pub async fn create_invite(&self) -> Result<String, CoreFailure> {
        self.on_core(|core| async move { core.create_invite().await })
            .await
    }

    /// The invite codes this account made.
    pub async fn my_invites(&self) -> Result<Vec<String>, CoreFailure> {
        self.on_core(|core| async move { core.my_invites().await })
            .await
    }

    // ---------------------------------------------------------------- profile

    /// Sets the name and about, and uploads the profile.
    pub async fn set_profile(&self, name: String, about: String) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.set_profile(name, about).await })
            .await
    }

    /// Sets the profile photo: a small JPEG (at most 640 pixels a side), sealed and uploaded.
    pub async fn set_avatar(&self, image: Vec<u8>) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.set_avatar(image).await })
            .await
    }

    /// Takes the profile photo away.
    pub async fn remove_avatar(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.remove_avatar().await })
            .await
    }

    /// An account's photo (this account's own too), opened; none when there is none.
    pub async fn avatar(&self, account: Vec<u8>) -> Result<Option<Vec<u8>>, CoreFailure> {
        let account = id16(&account, "account")?;
        self.on_core(move |core| async move { core.avatar(account).await })
            .await
    }

    // ---------------------------------------------------------------- push

    /// Registers this device's APNs tokens (the alert token, and `PushKit`'s `VoIP` token).
    pub async fn set_apns_tokens(
        &self,
        alert: Vec<u8>,
        voip: Option<Vec<u8>>,
    ) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.set_apns_tokens(alert, voip).await })
            .await
    }

    /// Registers this device's FCM token.
    pub async fn set_fcm_token(&self, token: String) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.set_fcm_token(token).await })
            .await
    }

    /// Registers this device's Web Push subscription (UnifiedPush on Android): the endpoint,
    /// the P-256 public key (65 bytes) and the auth secret (16 bytes).
    pub async fn set_web_push(
        &self,
        endpoint: String,
        p256dh: Vec<u8>,
        auth: Vec<u8>,
    ) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.set_web_push(endpoint, p256dh, auth).await })
            .await
    }

    /// Stops pushes to this device.
    pub async fn clear_push(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.clear_push().await })
            .await
    }

    /// Synchronous first-frame visibility from the open account's local preference.
    pub fn stories_enabled_now(&self) -> bool {
        self.core().is_ok_and(|core| core.stories_enabled_now())
    }

    /// Whether Stories are enabled here.
    pub async fn stories_enabled(&self) -> Result<bool, CoreFailure> {
        self.on_core(|core| async move { core.stories_enabled().await })
            .await
    }
    /// Turn Stories on or clear and disable them.
    pub async fn set_stories_enabled(&self, enabled: bool) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.set_stories_enabled(enabled).await })
            .await
    }
    /// Private audience shortcut.
    pub async fn close_friends(&self) -> Result<Vec<Vec<u8>>, CoreFailure> {
        self.on_core(|core| async move { core.close_friends().await })
            .await
            .map(|v| v.into_iter().map(|p| p.to_vec()).collect())
    }
    /// Save a private audience shortcut.
    pub async fn set_close_friends(&self, peers: Vec<Vec<u8>>) -> Result<(), CoreFailure> {
        let peers = ids(&peers, "the audience")?;
        self.on_core(move |core| async move { core.set_close_friends(peers).await })
            .await
    }
    /// Local interaction settings for new stories.
    pub async fn story_policy(&self) -> Result<u8, CoreFailure> {
        self.on_core(|core| async move { core.story_policy().await })
            .await
    }
    /// Update interaction settings.
    pub async fn set_story_policy(&self, mode: u8) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.set_story_policy(mode).await })
            .await
    }
    /// Per-author visibility and in-app notification settings.
    pub async fn set_story_delivery(&self, author: Vec<u8>, mode: u8) -> Result<(), CoreFailure> {
        let author = id16(&author, "the author")?;
        self.on_core(move |core| async move { core.set_story_delivery(author, mode).await })
            .await
    }
    /// Contacts with a local override.
    pub async fn story_contacts(&self, mode: u8) -> Result<Vec<Vec<u8>>, CoreFailure> {
        self.on_core(move |core| async move { core.story_contacts(mode).await })
            .await
            .map(|v| v.into_iter().map(|p| p.to_vec()).collect())
    }
    /// Unseen new stories by authors with alerts enabled.
    pub async fn take_story_alerts(&self) -> Result<Vec<Vec<u8>>, CoreFailure> {
        self.on_core(|core| async move { core.take_story_alerts().await })
            .await
            .map(|v| v.into_iter().map(|p| p.to_vec()).collect())
    }
    /// Like or unlike a post.
    pub async fn like_story(
        &self,
        author: Vec<u8>,
        id: Vec<u8>,
        liked: bool,
    ) -> Result<(), CoreFailure> {
        let author = id16(&author, "the author")?;
        let id = id16(&id, "the story")?;
        self.on_core(move |core| async move { core.like_story(author, id, liked).await })
            .await
    }
    /// Who liked or opened one of this account's live posts. Its likes count as
    /// looked at from now on.
    pub async fn story_activity(&self, id: Vec<u8>) -> Result<Vec<StoryPerson>, CoreFailure> {
        let id = id16(&id, "the story")?;
        self.on_core(move |core| async move { core.story_activity(id).await })
            .await
            .map(|v| {
                v.into_iter()
                    .map(|p| StoryPerson {
                        peer: p.peer.to_vec(),
                        liked: p.liked,
                        seen: p.seen,
                    })
                    .collect()
            })
    }
    /// How many likes on this account's live posts it hasn't looked at yet.
    pub async fn new_story_likes(&self) -> Result<u32, CoreFailure> {
        self.on_core(|core| async move { core.new_story_likes().await })
            .await
    }
    /// Live frames.
    pub async fn stories(&self) -> Result<Vec<StoryFrame>, CoreFailure> {
        self.on_core(|core| async move { core.stories().await })
            .await
            .map(|v| v.into_iter().map(StoryFrame::from).collect())
    }
    /// The live story an answer is about, as this device can show it. Asks nobody.
    pub async fn story_preview(
        &self,
        author: Vec<u8>,
        id: Vec<u8>,
    ) -> Result<Option<StoryPreview>, CoreFailure> {
        let author = id16(&author, "the author")?;
        let id = id16(&id, "the story")?;
        self.on_core(move |core| async move { core.story_preview(author, id).await })
            .await
            .map(|found| {
                found.map(|p| StoryPreview {
                    frame: p.frame.into(),
                    picture: p.picture,
                    media: p.media,
                })
            })
    }
    /// Keeps a small JPEG of a story just shown, for `story_preview`. It goes with the story.
    pub async fn keep_story_picture(
        &self,
        author: Vec<u8>,
        id: Vec<u8>,
        jpeg: Vec<u8>,
    ) -> Result<(), CoreFailure> {
        let author = id16(&author, "the author")?;
        let id = id16(&id, "the story")?;
        self.on_core(move |core| async move { core.keep_story_picture(author, id, jpeg).await })
            .await
    }
    /// Report an opened story to the author if receipts are enabled.
    pub async fn view_story(&self, author: Vec<u8>, id: Vec<u8>) -> Result<(), CoreFailure> {
        let author = id16(&author, "the author")?;
        let id = id16(&id, "the story")?;
        self.on_core(move |core| async move { core.view_story(author, id).await })
            .await
    }
    /// Remove one own story and return the number of failed retractions.
    pub async fn delete_story(&self, id: Vec<u8>) -> Result<u32, CoreFailure> {
        let id = id16(&id, "the story")?;
        self.on_core(move |core| async move { core.delete_story(id).await })
            .await
    }

    /// Open a story attachment.
    pub async fn story_media(&self, author: Vec<u8>, id: Vec<u8>) -> Result<Vec<u8>, CoreFailure> {
        let author = id16(&author, "the author")?;
        let id = id16(&id, "the story")?;
        self.on_core(move |core| async move { core.story_media(author, id).await })
            .await
    }
    /// Share a story with selected contacts.
    pub async fn post_story(
        &self,
        peers: Vec<Vec<u8>>,
        text: String,
        palette: u32,
        font: u32,
        mime: String,
        bytes: Vec<u8>,
    ) -> Result<u32, CoreFailure> {
        let peers = ids(&peers, "the audience")?;
        self.on_core(move |core| async move {
            core.post_story(peers, text, palette, font, mime, bytes)
                .await
        })
        .await
    }

    /// Sets the status line (it clears at `expires_ms`; 0 never).
    pub async fn set_status(
        &self,
        text: String,
        emoji: String,
        expires_ms: u64,
        audience: Audience,
    ) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move {
            core.set_status(text, emoji, expires_ms, audience.into())
                .await
        })
        .await
    }

    /// Clears the status line.
    pub async fn clear_status(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.clear_status().await })
            .await
    }

    /// What the user chose for themselves now (online, away, busy, invisible).
    pub fn presence(&self) -> PresenceChoice {
        self.core()
            .map(|c| c.presence().get())
            .unwrap_or_default()
            .into()
    }

    /// The choice from now on.
    #[ffi_stream(item = PresenceChoice)]
    pub fn presence_changes(&self) -> Arc<EventSubscription<PresenceChoice>> {
        Arc::clone(&self.views.presence)
    }

    /// Sets online, away, busy or invisible: told to the contacts the privacy settings allow,
    /// and invisible tells nobody anything.
    pub async fn set_presence(&self, choice: PresenceChoice) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.set_presence(choice.into()).await })
            .await
    }

    /// Prioritize a visible direct conversation at the next sealed refresh.
    pub fn set_contact_visible(&self, account: Vec<u8>, visible: bool) -> Result<(), CoreFailure> {
        self.core()?
            .set_contact_visible(id16(&account, "the account")?, visible);
        Ok(())
    }

    /// The contacts' presence now, as their apps last said.
    pub fn contact_presence(&self) -> PresenceList {
        self.core()
            .map(|c| c.contact_presence().get().into())
            .unwrap_or_default()
    }

    /// The contacts' presence from now on.
    #[ffi_stream(item = PresenceList)]
    pub fn contact_presences(&self) -> Arc<EventSubscription<PresenceList>> {
        Arc::clone(&self.views.contact_presence)
    }

    /// What this device knows about an account.
    pub async fn person(&self, account: Vec<u8>) -> Result<Person, CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.known(account).await })
            .await
            .map(Person::from)
    }

    /// Fetches an account's profile again.
    pub async fn refresh_profile(&self, account: Vec<u8>) -> Result<(), CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.refresh_profile(account).await })
            .await
    }

    // ---------------------------------------------------------------- the chat list

    /// Pins or unpins a chat.
    pub fn set_pinned(&self, chat: Vec<u8>, pinned: bool) -> Result<(), CoreFailure> {
        Ok(self.core()?.set_pinned(id16(&chat, "the chat")?, pinned)?)
    }

    /// Archives or unarchives a chat.
    pub fn set_archived(&self, chat: Vec<u8>, archived: bool) -> Result<(), CoreFailure> {
        Ok(self
            .core()?
            .set_archived(id16(&chat, "the chat")?, archived)?)
    }

    /// Mutes a chat until `until_ms` (`u64::MAX` always; 0 unmutes).
    pub fn set_muted_until(&self, chat: Vec<u8>, until_ms: u64) -> Result<(), CoreFailure> {
        Ok(self
            .core()?
            .set_muted_until(id16(&chat, "the chat")?, until_ms)?)
    }

    /// Marks a chat unread (or not).
    pub fn set_marked_unread(&self, chat: Vec<u8>, unread: bool) -> Result<(), CoreFailure> {
        Ok(self
            .core()?
            .set_marked_unread(id16(&chat, "the chat")?, unread)?)
    }

    /// Makes a chat a favourite (or not).
    pub fn set_favourite(&self, chat: Vec<u8>, favourite: bool) -> Result<(), CoreFailure> {
        Ok(self
            .core()?
            .set_favourite(id16(&chat, "the chat")?, favourite)?)
    }

    /// Empty restores the default tone, "None" delivers without sound.
    pub fn set_chat_tone(&self, chat: Vec<u8>, tone: String) -> Result<(), CoreFailure> {
        Ok(self.core()?.set_chat_tone(id16(&chat, "the chat")?, tone)?)
    }

    /// Empty restores the default ringtone.
    pub fn set_chat_ringtone(&self, chat: Vec<u8>, tone: String) -> Result<(), CoreFailure> {
        Ok(self
            .core()?
            .set_chat_ringtone(id16(&chat, "the chat")?, tone)?)
    }

    /// Personal sounds on this device.
    pub fn personal_sounds(&self, ring: bool) -> Result<Vec<PersonalSound>, CoreFailure> {
        Ok(self
            .core()?
            .personal_sounds(ring)
            .into_iter()
            .map(|(id, title)| PersonalSound { id, title })
            .collect())
    }

    /// Parse and trim an audio file without uploading it.
    pub async fn import_sound(
        &self,
        ring: bool,
        title: String,
        bytes: Vec<u8>,
    ) -> Result<String, CoreFailure> {
        self.on_core(move |core| async move { core.import_sound(ring, title, bytes).await })
            .await
    }

    /// Remove an imported file from this device only.
    pub fn remove_sound(&self, id: String) -> Result<(), CoreFailure> {
        Ok(self.core()?.remove_sound(&id)?)
    }

    /// Sets the outgoing bubble independently of this chat's wallpaper.
    pub fn set_chat_bubble(&self, chat: Vec<u8>, index: u8) -> Result<(), CoreFailure> {
        Ok(self
            .core()?
            .set_chat_bubble(id16(&chat, "the chat")?, index)?)
    }

    /// Sets a chat's conversation theme.
    pub fn set_chat_theme(&self, chat: Vec<u8>, theme: u8) -> Result<(), CoreFailure> {
        Ok(self
            .core()?
            .set_chat_theme(id16(&chat, "the chat")?, theme)?)
    }

    /// Sets a chat's scene: picture `object` (0 for the first) of an installed Scene pack,
    /// framed by `frame`, or none. With `for_both`, in a 1:1 chat, the other
    /// person's app shows it too.
    pub async fn set_chat_scene(
        &self,
        chat: Vec<u8>,
        pack: Option<Vec<u8>>,
        object: u32,
        frame: crate::stickers::SceneFrame,
        for_both: bool,
    ) -> Result<(), CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        let pack = pack.map(|p| id16(&p, "the pack")).transpose()?;
        self.on_core(move |core| async move {
            core.set_chat_scene(chat, pack, object, frame.into(), for_both)
                .await
        })
        .await
    }

    /// Goes back to this account's own scene after the other person set one for both.
    pub async fn use_own_scene(&self, chat: Vec<u8>) -> Result<(), CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(move |core| async move { core.use_own_scene(chat).await })
            .await
    }

    /// The conversation themes' names, in the picker's order.
    pub fn chat_themes(&self) -> Vec<String> {
        core::CHAT_THEMES.iter().map(|t| (*t).to_owned()).collect()
    }

    /// Puts a chat in custom lists.
    pub fn set_chat_lists(&self, chat: Vec<u8>, lists: Vec<String>) -> Result<(), CoreFailure> {
        Ok(self
            .core()?
            .set_chat_lists(id16(&chat, "the chat")?, lists)?)
    }

    /// Locks or unlocks a chat on this device.
    pub async fn set_locked(&self, chat: Vec<u8>, locked: bool) -> Result<(), CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(move |core| async move { core.set_locked(chat, locked).await })
            .await
    }

    /// Keeps a chat's draft.
    pub async fn set_draft(&self, chat: Vec<u8>, draft: String) -> Result<(), CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(move |core| async move { core.set_draft(chat, draft).await })
            .await
    }

    /// Marks a chat read.
    pub async fn mark_read(&self, chat: Vec<u8>) -> Result<(), CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(move |core| async move { core.mark_read(chat).await })
            .await
    }

    /// Marks every chat read.
    pub async fn mark_all_read(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.mark_all_read().await })
            .await
    }

    /// Deletes a chat from this device.
    pub async fn delete_chat(&self, chat: Vec<u8>) -> Result<(), CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(move |core| async move { core.delete_chat(chat).await })
            .await
    }

    /// Clears a chat's messages from this device.
    pub async fn clear_chat(&self, chat: Vec<u8>) -> Result<(), CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(move |core| async move { core.clear_chat(chat).await })
            .await
    }

    /// Archives every chat that isn't yet; requests and locked chats stay.
    pub async fn archive_all(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.archive_all().await })
            .await
    }

    /// Clears every chat's messages from this device; the chats stay, empty.
    pub async fn clear_all(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.clear_all().await })
            .await
    }

    /// A chat's messages on this device as plain text for "Export chat", in the phone's time
    /// (`utc_offset_min` east of UTC). Refused for a locked chat.
    pub async fn export_chat(
        &self,
        chat: Vec<u8>,
        utc_offset_min: i32,
    ) -> Result<String, CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(move |core| async move { core.export_chat(chat, utc_offset_min).await })
            .await
    }

    /// Every file this device keeps, largest first (Manage storage).
    pub async fn stored_files(&self) -> Result<Vec<StoredFile>, CoreFailure> {
        let files = self
            .on_core(|core| async move { core.stored_files().await })
            .await?;
        Ok(files
            .into_iter()
            .map(|f| StoredFile {
                chat: f.chat.to_vec(),
                author: f.author.to_vec(),
                id: f.id.to_vec(),
                idx: f.idx,
                kind: match f.kind {
                    songbird_session::StoredKind::Photo => StoredKind::Photo,
                    songbird_session::StoredKind::Video => StoredKind::Video,
                    songbird_session::StoredKind::Voice => StoredKind::Voice,
                    songbird_session::StoredKind::Document => StoredKind::Document,
                },
                name: f.name,
                bytes: f.bytes,
                stored_ms: f.stored_ms,
                locked: f.locked,
            })
            .collect())
    }

    /// Deletes kept files from this device (their messages stay); answers the bytes freed. A
    /// locked chat's files are left alone.
    pub async fn delete_stored_files(&self, files: Vec<StoredFileRef>) -> Result<u64, CoreFailure> {
        let files = files
            .iter()
            .map(|f| {
                Ok((
                    id16(&f.author, "the author")?,
                    id16(&f.id, "the message")?,
                    f.idx,
                ))
            })
            .collect::<Result<Vec<_>, CoreFailure>>()?;
        self.on_core(move |core| async move { core.delete_stored_files(files).await })
            .await
    }

    /// Network usage on this device since the last reset.
    pub async fn network_usage(&self) -> Result<NetworkUsage, CoreFailure> {
        let u = self
            .on_core(|core| async move { core.network_usage().await })
            .await?;
        Ok(NetworkUsage {
            messages_sent: u.messages_sent,
            messages_received: u.messages_received,
            media_sent: u.media_sent,
            media_received: u.media_received,
            calls_sent: u.calls_sent,
            calls_received: u.calls_received,
            since_ms: u.since_ms,
        })
    }

    /// Starts network usage again from zero, from now.
    pub async fn reset_network_usage(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.reset_network_usage().await })
            .await
    }

    /// Whether an account's chat is a message request.
    pub async fn is_request(&self, account: Vec<u8>) -> Result<bool, CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.is_request(account).await })
            .await
    }

    /// Accepts a message request.
    pub async fn accept_request(&self, account: Vec<u8>) -> Result<(), CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.accept_request(account).await })
            .await
    }

    /// Deletes a message request.
    pub async fn delete_request(&self, account: Vec<u8>) -> Result<(), CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.delete_request(account).await })
            .await
    }

    /// Messages whose text has `query`.
    pub async fn search(
        &self,
        query: String,
        limit: u32,
    ) -> Result<Vec<SearchResult>, CoreFailure> {
        let hits = self
            .on_core(move |core| async move { core.search(query, limit).await })
            .await?;
        Ok(hits
            .into_iter()
            .map(|h| SearchResult {
                chat: h.chat.to_vec(),
                chat_title: h.chat_title,
                author: h.author.to_vec(),
                id: h.id.to_vec(),
                sent_ms: h.sent_ms,
                text: h.text,
            })
            .collect())
    }

    // ---------------------------------------------------------------- the conversation

    /// Opens a chat: the conversation stream holds its latest `window` messages.
    pub async fn open_chat(&self, chat: Vec<u8>, window: u32) -> Result<(), CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(move |core| async move { core.open_chat(chat, window).await })
            .await
    }

    /// Closes the open chat.
    pub fn close_chat(&self) -> Result<(), CoreFailure> {
        self.core()?.close_chat();
        Ok(())
    }

    /// A chat's messages before `before_ms`, oldest first: older pages.
    pub async fn messages(
        &self,
        chat: Vec<u8>,
        before_ms: Option<u64>,
        limit: u32,
    ) -> Result<Vec<MessageEntry>, CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        let items = self
            .on_core(move |core| async move { core.messages(chat, before_ms, limit).await })
            .await?;
        Ok(items.into_iter().map(MessageEntry::from).collect())
    }

    /// One message.
    pub async fn message(
        &self,
        author: Vec<u8>,
        id: Vec<u8>,
    ) -> Result<Option<MessageEntry>, CoreFailure> {
        let (author, id) = (id16(&author, "the author")?, id16(&id, "the message")?);
        self.on_core(move |core| async move { core.message(author, id).await })
            .await
            .map(|m| m.map(MessageEntry::from))
    }

    /// The preview of the first `https` link in `text`, for the composer; the send carries the
    /// same one. `None` when "Link previews" is off or there's nothing to show.
    pub async fn link_preview(&self, text: String) -> Result<Option<LinkPreview>, CoreFailure> {
        self.on_core(move |core| async move { core.link_preview(text).await })
            .await
            .map(|card| {
                card.map(|c| LinkPreview {
                    url: c.url,
                    title: c.title,
                    description: c.description,
                })
            })
    }

    /// Sends `text` to each person on broadcast list `list` who saved this account, each in
    /// their own chat.
    pub async fn send_broadcast(
        &self,
        list: u64,
        text: String,
    ) -> Result<BroadcastSent, CoreFailure> {
        self.on_core(move |core| async move { core.send_broadcast(list, text).await })
            .await
            .map(|(sent, skipped)| BroadcastSent { sent, skipped })
    }

    /// Sends a text, replying to a message when `reply_author` and `reply_id` are set: its id.
    pub async fn send_text(
        &self,
        chat: Vec<u8>,
        text: String,
        reply_author: Option<Vec<u8>>,
        reply_id: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = crate::send_target(&chat)?;
        let reply = match (reply_author, reply_id) {
            (Some(a), Some(i)) => Some((id16(&a, "the author")?, id16(&i, "the message")?)),
            _ => None,
        };
        self.on_core(move |core| async move { core.send_text(chat, text, reply).await })
            .await
            .map(|id| id.to_vec())
    }

    /// Edits this account's message.
    pub async fn edit(&self, chat: Vec<u8>, id: Vec<u8>, text: String) -> Result<(), CoreFailure> {
        let (chat, id) = (id16(&chat, "the chat")?, id16(&id, "the message")?);
        self.on_core(move |core| async move { core.edit(chat, id, text).await })
            .await
    }

    /// Deletes this account's message for everyone.
    pub async fn delete_for_everyone(&self, chat: Vec<u8>, id: Vec<u8>) -> Result<(), CoreFailure> {
        let (chat, id) = (id16(&chat, "the chat")?, id16(&id, "the message")?);
        self.on_core(move |core| async move { core.delete_for_everyone(chat, id).await })
            .await
    }

    /// Deletes someone else's message in a group for everyone, as a moderator or above
    /// (`GroupDetails.may_moderate`).
    pub async fn delete_member_message(
        &self,
        group: Vec<u8>,
        author: Vec<u8>,
        id: Vec<u8>,
    ) -> Result<(), CoreFailure> {
        let (group, author, id) = (
            id16(&group, "the group")?,
            id16(&author, "the author")?,
            id16(&id, "the message")?,
        );
        self.on_core(move |core| async move { core.delete_member_message(group, author, id).await })
            .await
    }

    /// Answers an event for everyone in the chat; the last answer counts.
    pub async fn rsvp(
        &self,
        chat: Vec<u8>,
        author: Vec<u8>,
        id: Vec<u8>,
        answer: Rsvp,
    ) -> Result<(), CoreFailure> {
        let (chat, author, id) = (
            id16(&chat, "the chat")?,
            id16(&author, "the author")?,
            id16(&id, "the message")?,
        );
        self.on_core(move |core| async move { core.rsvp(chat, author, id, answer.into()).await })
            .await
    }

    /// Deletes a message from this device.
    pub async fn delete_for_me(&self, author: Vec<u8>, id: Vec<u8>) -> Result<(), CoreFailure> {
        let (author, id) = (id16(&author, "the author")?, id16(&id, "the message")?);
        self.on_core(move |core| async move { core.delete_for_me(author, id).await })
            .await
    }

    /// Reacts to a message (an empty emoji takes the reaction back).
    pub async fn react(
        &self,
        chat: Vec<u8>,
        author: Vec<u8>,
        id: Vec<u8>,
        emoji: String,
    ) -> Result<(), CoreFailure> {
        let (chat, author, id) = (
            id16(&chat, "the chat")?,
            id16(&author, "the author")?,
            id16(&id, "the message")?,
        );
        self.on_core(move |core| async move { core.react(chat, author, id, emoji).await })
            .await
    }

    /// Reacts with an installed emoticon: its picture goes with the reaction, so the
    /// other side needs no pack.
    pub async fn react_with_emoticon(
        &self,
        chat: Vec<u8>,
        author: Vec<u8>,
        id: Vec<u8>,
        pack: Vec<u8>,
        object: u32,
    ) -> Result<(), CoreFailure> {
        let (chat, author, id, pack) = (
            id16(&chat, "the chat")?,
            id16(&author, "the author")?,
            id16(&id, "the message")?,
            id16(&pack, "the pack")?,
        );
        self.on_core(move |core| async move {
            core.react_with_emoticon(chat, author, id, pack, object)
                .await
        })
        .await
    }

    /// The `Reactions.picture` an emoticon reaction with `art` carries: whether a reaction is
    /// a given installed emoticon (`pack_item` bytes).
    pub fn reaction_picture_id(&self, art: Vec<u8>) -> Vec<u8> {
        songbird_session::reaction_picture_id(&art).to_vec()
    }

    /// An emoticon reaction's picture (`Reactions.picture`): kept here, or downloaded once and
    /// checked against its hash.
    pub async fn reaction_picture(&self, picture: Vec<u8>) -> Result<Vec<u8>, CoreFailure> {
        let sha: [u8; 32] =
            picture
                .as_slice()
                .try_into()
                .map_err(|_| CoreFailure::InvalidArgument {
                    reason: "the picture must be 32 bytes".into(),
                })?;
        self.on_core(move |core| async move { core.reaction_picture(sha).await })
            .await
    }

    /// Says this account started or stopped typing.
    pub async fn typing(&self, chat: Vec<u8>, started: bool) -> Result<(), CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(move |core| async move { core.typing(chat, started).await })
            .await
    }

    /// A voice message was played here.
    pub async fn mark_played(&self, author: Vec<u8>, id: Vec<u8>) -> Result<(), CoreFailure> {
        let (author, id) = (id16(&author, "the author")?, id16(&id, "the message")?);
        self.on_core(move |core| async move { core.mark_played(author, id).await })
            .await
    }

    /// Claim a decoded view-once message before showing it. Do not present on failure.
    pub async fn consume_view_once(&self, author: Vec<u8>, id: Vec<u8>) -> Result<(), CoreFailure> {
        let (author, id) = (id16(&author, "the author")?, id16(&id, "the message")?);
        self.on_core(move |core| async move { core.consume_view_once(author, id).await })
            .await
    }

    /// Sends a poll: its id.
    pub async fn send_poll(
        &self,
        chat: Vec<u8>,
        question: String,
        options: Vec<String>,
        multiple: bool,
        correct_option: Option<u32>,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = crate::send_target(&chat)?;
        self.on_core(move |core| async move {
            core.send_poll(chat, question, options, multiple, correct_option)
                .await
        })
        .await
        .map(|id| id.to_vec())
    }

    /// Votes in a poll.
    pub async fn vote(
        &self,
        chat: Vec<u8>,
        author: Vec<u8>,
        id: Vec<u8>,
        options: Vec<u32>,
    ) -> Result<(), CoreFailure> {
        let (chat, author, id) = (
            id16(&chat, "the chat")?,
            id16(&author, "the author")?,
            id16(&id, "the message")?,
        );
        self.on_core(move |core| async move { core.vote(chat, author, id, options).await })
            .await
    }

    /// Closes this account's poll.
    pub async fn close_poll(&self, chat: Vec<u8>, id: Vec<u8>) -> Result<(), CoreFailure> {
        let (chat, id) = (id16(&chat, "the chat")?, id16(&id, "the message")?);
        self.on_core(move |core| async move { core.close_poll(chat, id).await })
            .await
    }

    /// Pins (for `duration_s`; 0 until unpinned) or unpins a message.
    pub async fn pin(
        &self,
        chat: Vec<u8>,
        author: Vec<u8>,
        id: Vec<u8>,
        duration_s: u32,
        unpin: bool,
    ) -> Result<(), CoreFailure> {
        let (chat, author, id) = (
            id16(&chat, "the chat")?,
            id16(&author, "the author")?,
            id16(&id, "the message")?,
        );
        self.on_core(move |core| async move { core.pin(chat, author, id, duration_s, unpin).await })
            .await
    }

    /// Sets a chat's disappearing timer (s; 0 off).
    pub async fn set_timer(&self, chat: Vec<u8>, secs: u32) -> Result<(), CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(move |core| async move { core.set_timer(chat, secs).await })
            .await
    }

    /// Shares a place (its name, and a found place's street and town): its id.
    pub async fn send_location(
        &self,
        chat: Vec<u8>,
        lat: f64,
        lon: f64,
        name: String,
        address: String,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = crate::send_target(&chat)?;
        self.on_core(
            move |core| async move { core.send_location(chat, lat, lon, name, address).await },
        )
        .await
        .map(|id| id.to_vec())
    }

    /// Shares a contact: its id.
    pub async fn send_contact(
        &self,
        chat: Vec<u8>,
        account: Option<Vec<u8>>,
        name: String,
        username: String,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = crate::send_target(&chat)?;
        let account = account.map(|a| id16(&a, "the account")).transpose()?;
        self.on_core(
            move |core| async move { core.send_contact(chat, account, name, username).await },
        )
        .await
        .map(|id| id.to_vec())
    }

    /// Shares an event: its id.
    pub async fn send_event(
        &self,
        chat: Vec<u8>,
        title: String,
        description: String,
        start_ms: u64,
        end_ms: u64,
        place: String,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = crate::send_target(&chat)?;
        self.on_core(move |core| async move {
            core.send_event(chat, title, description, start_ms, end_ms, place)
                .await
        })
        .await
        .map(|id| id.to_vec())
    }

    /// Forwards a message to up to 5 chats: the new messages' ids.
    pub async fn forward(
        &self,
        author: Vec<u8>,
        id: Vec<u8>,
        to: Vec<Vec<u8>>,
    ) -> Result<Vec<Vec<u8>>, CoreFailure> {
        let (author, id) = (id16(&author, "the author")?, id16(&id, "the message")?);
        let to = ids(&to, "a chat")?;
        self.on_core(move |core| async move { core.forward(author, id, to).await })
            .await
            .map(|v| v.into_iter().map(|i| i.to_vec()).collect())
    }

    /// Stars or unstars a message.
    pub fn set_starred(
        &self,
        chat: Vec<u8>,
        author: Vec<u8>,
        id: Vec<u8>,
        starred: bool,
    ) -> Result<(), CoreFailure> {
        Ok(self.core()?.set_starred(
            id16(&chat, "the chat")?,
            id16(&author, "the author")?,
            id16(&id, "the message")?,
            starred,
        )?)
    }

    /// Every starred message, newest first.
    pub async fn starred(&self) -> Result<Vec<MessageEntry>, CoreFailure> {
        self.on_core(|core| async move { core.starred().await })
            .await
            .map(|v| v.into_iter().map(MessageEntry::from).collect())
    }

    /// Nudges an account: how many of their devices got it.
    pub async fn nudge(&self, account: Vec<u8>) -> Result<u32, CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.nudge(account).await })
            .await
    }

    /// The people nudges are off for.
    pub async fn nudges_off(&self) -> Result<Vec<Vec<u8>>, CoreFailure> {
        self.on_core(|core| async move { core.nudges_off().await })
            .await
            .map(|ids| ids.into_iter().map(|id| id.to_vec()).collect())
    }

    /// Turns nudges in a chat on or off.
    pub fn set_chat_nudges(&self, chat: Vec<u8>, on: bool) -> Result<(), CoreFailure> {
        Ok(self.core()?.set_chat_nudges(id16(&chat, "the chat")?, on)?)
    }

    /// Who got or read this account's message, and when.
    pub async fn receipts(
        &self,
        author: Vec<u8>,
        id: Vec<u8>,
    ) -> Result<Vec<Receipt>, CoreFailure> {
        let (author, id) = (id16(&author, "the author")?, id16(&id, "the message")?);
        let list = self
            .on_core(move |core| async move { core.receipts(author, id).await })
            .await?;
        Ok(list
            .into_iter()
            .map(|r| Receipt {
                account: r.account.to_vec(),
                delivered_ms: r.delivered_ms,
                read_ms: r.read_ms,
                played_ms: r.played_ms,
            })
            .collect())
    }

    /// How one of this account's messages reached the server.
    pub async fn sent_as(&self, author: Vec<u8>, id: Vec<u8>) -> Result<SentAs, CoreFailure> {
        let (author, id) = (id16(&author, "the author")?, id16(&id, "the message")?);
        self.on_core(move |core| async move { core.sent_as(author, id).await })
            .await
            .map(SentAs::from)
    }

    // ---------------------------------------------------------------- media

    /// Sends files (photos and videos together go as an album): each message's id.
    pub async fn send_files(
        &self,
        chat: Vec<u8>,
        files: Vec<FileToSend>,
        caption: String,
    ) -> Result<Vec<Vec<u8>>, CoreFailure> {
        let chat = crate::send_target(&chat)?;
        let files = files.into_iter().map(core::OutgoingFile::from).collect();
        self.on_core(move |core| async move { core.send_files(chat, files, caption).await })
            .await
            .map(|v| v.into_iter().map(|i| i.to_vec()).collect())
    }

    /// Sends one photo or video to be viewed once: its message's id.
    pub async fn send_view_once(
        &self,
        chat: Vec<u8>,
        file: FileToSend,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = crate::send_target(&chat)?;
        let file = core::OutgoingFile::from(file);
        self.on_core(move |core| async move { core.send_view_once(chat, file).await })
            .await
            .map(|id| id.to_vec())
    }

    /// A message's file `idx`: from this device, else downloaded and kept.
    pub async fn file(
        &self,
        author: Vec<u8>,
        id: Vec<u8>,
        idx: u32,
    ) -> Result<Vec<u8>, CoreFailure> {
        let (author, id) = (id16(&author, "the author")?, id16(&id, "the message")?);
        self.on_core(move |core| async move { core.file(author, id, idx).await })
            .await
    }

    // ---------------------------------------------------------------- contacts

    /// Saves a contact (a new one when its id is empty): its id.
    pub fn save_contact(&self, contact: Contact) -> Result<String, CoreFailure> {
        Ok(self.core()?.save_contact(contact.into())?)
    }

    /// Deletes a saved contact.
    pub fn delete_contact(&self, id: String) -> Result<(), CoreFailure> {
        Ok(self.core()?.delete_contact(&id)?)
    }

    /// The buddy-list groups in use.
    pub fn buddy_groups(&self) -> Result<Vec<String>, CoreFailure> {
        Ok(self.core()?.buddy_groups()?)
    }

    /// Blocks an account.
    pub async fn block(&self, account: Vec<u8>) -> Result<(), CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.block(account).await })
            .await
    }

    /// Unblocks an account.
    pub async fn unblock(&self, account: Vec<u8>) -> Result<(), CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.unblock(account).await })
            .await
    }

    /// The blocked accounts.
    pub async fn blocked(&self) -> Result<Vec<Vec<u8>>, CoreFailure> {
        self.on_core(|core| async move { core.blocked().await })
            .await
            .map(|v| v.into_iter().map(|a| a.to_vec()).collect())
    }

    /// What reporting an account could send.
    pub async fn reportable(&self, account: Vec<u8>) -> Result<Reportable, CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.reportable(account).await })
            .await
            .map(|r| Reportable {
                provable: r.provable,
                messages: r
                    .messages
                    .into_iter()
                    .map(|m| ReportableMessage {
                        id: m.id.to_vec(),
                        at_ms: m.at_ms,
                        text: m.text,
                        files: m.files,
                    })
                    .collect(),
            })
    }

    /// Blocks an account, then reports it: only that it wrote, or with the messages picked from
    /// `reportable` (their ids) and why. Answers whether the report went; the block stands
    /// either way.
    pub async fn report_and_block(
        &self,
        account: Vec<u8>,
        reason: u8,
        messages: Vec<Vec<u8>>,
    ) -> Result<bool, CoreFailure> {
        let account = id16(&account, "the account")?;
        let messages = messages
            .iter()
            .map(|m| id16(m, "a message"))
            .collect::<Result<_, _>>()?;
        self.on_core(
            move |core| async move { core.report_and_block(account, reason, messages).await },
        )
        .await
    }

    /// The safety number with an account.
    pub async fn safety_number(&self, account: Vec<u8>) -> Result<SafetyNumber, CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.safety(account).await })
            .await
            .map(|s| SafetyNumber {
                digits: s.digits,
                qr: s.qr,
                verified: s.verified,
            })
    }

    /// Marks an account verified (or not).
    pub async fn set_verified(&self, account: Vec<u8>, verified: bool) -> Result<(), CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.set_verified(account, verified).await })
            .await
    }

    /// Accepts an account's new identity key.
    pub async fn accept_identity_change(&self, account: Vec<u8>) -> Result<(), CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.accept_identity_change(account).await })
            .await
    }

    /// Whether an account's safety key changed since this device pinned it.
    pub async fn identity_changed(&self, account: Vec<u8>) -> Result<bool, CoreFailure> {
        let account = id16(&account, "the account")?;
        self.on_core(move |core| async move { core.identity_changed(account).await })
            .await
    }

    // ---------------------------------------------------------------- groups

    /// Creates a group: its id.
    pub async fn create_group(
        &self,
        title: String,
        members: Vec<Vec<u8>>,
    ) -> Result<Vec<u8>, CoreFailure> {
        let members = ids(&members, "a member")?;
        self.on_core(move |core| async move { core.create_group(title, members).await })
            .await
            .map(|g| g.to_vec())
    }

    /// Creates a channel: its id.
    pub async fn create_channel(&self, title: String) -> Result<Vec<u8>, CoreFailure> {
        self.on_core(move |core| async move { core.create_channel(title).await })
            .await
            .map(|g| g.to_vec())
    }

    /// Creates a community: its id.
    pub async fn create_community(
        &self,
        title: String,
        members: Vec<Vec<u8>>,
    ) -> Result<Vec<u8>, CoreFailure> {
        let members = ids(&members, "a member")?;
        self.on_core(move |core| async move { core.create_community(title, members).await })
            .await
            .map(|g| g.to_vec())
    }

    /// Puts a group into a community.
    pub async fn community_add_group(
        &self,
        community: Vec<u8>,
        group: Vec<u8>,
    ) -> Result<(), CoreFailure> {
        let (c, g) = (
            id16(&community, "the community")?,
            id16(&group, "the group")?,
        );
        self.on_core(move |core| async move { core.community_add_group(c, g).await })
            .await
    }

    /// A community's groups (none: not a community this account can read).
    pub async fn community_groups(
        &self,
        community: Vec<u8>,
    ) -> Result<Option<Vec<Vec<u8>>>, CoreFailure> {
        let c = id16(&community, "the community")?;
        self.on_core(move |core| async move { core.community_groups(c).await })
            .await
            .map(|v| v.map(|g| g.into_iter().map(|x| x.to_vec()).collect()))
    }

    /// Queue removal requests only for a Space and the reviewed linked groups.
    pub async fn request_space_exit(
        &self,
        community: Vec<u8>,
        groups: Vec<Vec<u8>>,
    ) -> Result<(), CoreFailure> {
        let c = id16(&community, "the community")?;
        let ids = groups
            .into_iter()
            .map(|g| id16(&g, "the group"))
            .collect::<Result<Vec<_>, _>>()?;
        self.on_core(move |core| async move { core.request_space_exit(c, ids).await })
            .await
    }

    /// A group's info, members and rules.
    pub async fn group_info(&self, group: Vec<u8>) -> Result<GroupDetails, CoreFailure> {
        let g = id16(&group, "the group")?;
        self.on_core(move |core| async move { core.group_info(g).await })
            .await
            .map(GroupDetails::from)
    }

    /// Adds people to a group.
    pub async fn add_members(
        &self,
        group: Vec<u8>,
        accounts: Vec<Vec<u8>>,
    ) -> Result<(), CoreFailure> {
        let (g, a) = (id16(&group, "the group")?, ids(&accounts, "an account")?);
        self.on_core(move |core| async move { core.add_members(g, a).await })
            .await
    }

    /// Removes people from a group.
    pub async fn remove_members(
        &self,
        group: Vec<u8>,
        accounts: Vec<Vec<u8>>,
    ) -> Result<(), CoreFailure> {
        let (g, a) = (id16(&group, "the group")?, ids(&accounts, "an account")?);
        self.on_core(move |core| async move { core.remove_members(g, a).await })
            .await
    }

    /// Takes a member out and invites them again with fresh keys, for someone who was away for
    /// more than 30 days. For this account it does so with its other devices.
    pub async fn add_again(&self, group: Vec<u8>, account: Vec<u8>) -> Result<(), CoreFailure> {
        let (g, a) = (id16(&group, "the group")?, id16(&account, "the account")?);
        self.on_core(move |core| async move { core.add_again(g, a).await })
            .await
    }

    /// The way back into a group this device missed messages of. When someone can help, a note
    /// to them is ready as the draft of the chat with them.
    pub async fn ask_to_return(&self, group: Vec<u8>) -> Result<WayBack, CoreFailure> {
        let g = id16(&group, "the group")?;
        self.on_core(move |core| async move { core.ask_to_return(g).await })
            .await
            .map(WayBack::from)
    }

    /// Leaves a group.
    pub async fn leave_group(&self, group: Vec<u8>) -> Result<(), CoreFailure> {
        let g = id16(&group, "the group")?;
        self.on_core(move |core| async move { core.leave_group(g).await })
            .await
    }

    /// Gives a member another role.
    pub async fn set_role(
        &self,
        group: Vec<u8>,
        account: Vec<u8>,
        role: GroupRole,
    ) -> Result<(), CoreFailure> {
        let (g, a) = (id16(&group, "the group")?, id16(&account, "the account")?);
        self.on_core(move |core| async move { core.set_role(g, a, role.into()).await })
            .await
    }

    /// Changes a group's rules.
    pub async fn set_group_rules(
        &self,
        group: Vec<u8>,
        rules: GroupRules,
    ) -> Result<(), CoreFailure> {
        let g = id16(&group, "the group")?;
        self.on_core(move |core| async move { core.set_group_policy(g, rules.into()).await })
            .await
    }

    /// Renames a group and changes its description (none: unchanged).
    pub async fn set_group_info(
        &self,
        group: Vec<u8>,
        title: Option<String>,
        about: Option<String>,
    ) -> Result<(), CoreFailure> {
        let g = id16(&group, "the group")?;
        self.on_core(move |core| async move { core.set_group_info(g, title, about).await })
            .await
    }

    /// Sets a group's photo (a small JPEG, at most 640 pixels a side), or takes it away
    /// (`None`).
    pub async fn set_group_photo(
        &self,
        group: Vec<u8>,
        image: Option<Vec<u8>>,
    ) -> Result<(), CoreFailure> {
        let g = id16(&group, "the group")?;
        self.on_core(move |core| async move { core.set_group_photo(g, image).await })
            .await
    }

    /// A group's photo, `None` when it has none.
    pub async fn group_photo(&self, group: Vec<u8>) -> Result<Option<Vec<u8>>, CoreFailure> {
        let g = id16(&group, "the group")?;
        self.on_core(move |core| async move { core.group_photo(g).await })
            .await
    }

    /// Makes a group's invite link.
    pub async fn create_group_link(
        &self,
        group: Vec<u8>,
        approval: bool,
        ttl_s: u64,
        max_uses: u32,
    ) -> Result<String, CoreFailure> {
        let g = id16(&group, "the group")?;
        self.on_core(move |core| async move {
            core.create_group_link(g, approval, ttl_s, max_uses).await
        })
        .await
    }

    /// Revokes a group's invite link.
    pub async fn revoke_group_link(&self, group: Vec<u8>) -> Result<(), CoreFailure> {
        let g = id16(&group, "the group")?;
        self.on_core(move |core| async move { core.revoke_group_link(g).await })
            .await
    }

    /// Local inspection only.
    pub async fn group_key_reviews(&self) -> Result<Vec<GroupKeyReview>, CoreFailure> {
        self.on_core(move |core| async move { core.group_key_reviews().await })
            .await
            .map(|rs| {
                rs.into_iter()
                    .map(|r| GroupKeyReview {
                        token: r.token,
                        title: r.title,
                        sender: r.sender,
                        invitation: r.invitation,
                        applicant: r.applicant,
                        outgoing: r.outgoing,
                        preview: r.preview,
                        recipients: r.recipients,
                        accounts: r
                            .accounts
                            .into_iter()
                            .map(|id| format!("{:032x}", u128::from_be_bytes(id)))
                            .collect(),
                    })
                    .collect()
            })
    }

    /// Retry this draft with the displayed recipients or stop retrying.
    pub async fn decide_group_send(&self, token: String, send: bool) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.decide_group_send(token, send).await })
            .await
    }

    /// Fetch the exact account list shown for one review.
    pub async fn request_group_keys(&self, token: String) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.request_group_keys(token).await })
            .await
    }

    /// Who asked to join.
    pub async fn join_requests(&self, group: Vec<u8>) -> Result<Vec<JoinRequest>, CoreFailure> {
        let g = id16(&group, "the group")?;
        self.on_core(move |core| async move { core.join_requests(g).await })
            .await
            .map(|v| {
                v.into_iter()
                    .map(|(a, at_ms)| JoinRequest {
                        account: a.to_vec(),
                        at_ms,
                    })
                    .collect()
            })
    }

    /// Lets someone in (or not).
    pub async fn answer_join_request(
        &self,
        group: Vec<u8>,
        account: Vec<u8>,
        approve: bool,
    ) -> Result<(), CoreFailure> {
        let (g, a) = (id16(&group, "the group")?, id16(&account, "the account")?);
        self.on_core(move |core| async move { core.answer_join_request(g, a, approve).await })
            .await
    }

    /// A group's change log, in words.
    pub async fn change_log(&self, group: Vec<u8>) -> Result<Vec<GroupChange>, CoreFailure> {
        let g = id16(&group, "the group")?;
        self.on_core(move |core| async move { core.change_log(g).await })
            .await
            .map(|v| {
                v.into_iter()
                    .map(|c| GroupChange {
                        at_ms: c.at_ms,
                        text: c.text,
                    })
                    .collect()
            })
    }

    // ---------------------------------------------------------------- settings

    /// Changes the settings.
    pub async fn set_settings(&self, settings: AppSettings) -> Result<(), CoreFailure> {
        let next = core::Settings::try_from(settings)?;
        self.on_core(move |core| async move { core.set_settings(next).await })
            .await
    }

    /// Reads the server-enforced settings again.
    pub async fn refresh_server_settings(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.server_settings().await.map(|_| ()) })
            .await
    }

    /// Syncs the records now.
    pub fn sync_now(&self) -> Result<(), CoreFailure> {
        self.core()?.sync_now();
        Ok(())
    }

    // ------------------------------------------------------------------ devices and linking

    /// Whether this device is the account's main phone.
    pub fn is_main_device(&self) -> Result<bool, CoreFailure> {
        Ok(self.core()?.is_main_device())
    }

    /// On a new device: the link code to show as a QR code.
    pub async fn link_code(&self) -> Result<String, CoreFailure> {
        self.on_core(|core| async move { core.link_code().await })
            .await
    }

    /// On the new device: waits for the main phone, then links.
    pub async fn accept_link(&self) -> Result<LinkStep, CoreFailure> {
        self.on_core(|core| async move { core.accept_link().await })
            .await
            .map(LinkStep::from)
    }

    /// Links with the account's PIN.
    pub async fn link_with_pin(&self, pin: String) -> Result<LinkStep, CoreFailure> {
        self.on_core(move |core| async move { core.link_with_pin(pin).await })
            .await
            .map(LinkStep::from)
    }

    /// What a passkey must sign to approve this link.
    pub async fn link_passkey_challenge(&self) -> Result<PasskeyChallenge, CoreFailure> {
        self.on_core(|core| async move { core.link_passkey_challenge().await })
            .await
            .map(|c| PasskeyChallenge {
                rp_id: c.rp_id,
                challenge: c.challenge,
            })
    }

    /// Links with a passkey's assertion.
    pub async fn link_with_passkey(&self, a: PasskeyAssertion) -> Result<LinkStep, CoreFailure> {
        let a = core::PasskeyAssertion {
            credential_id: a.credential_id,
            authenticator_data: a.authenticator_data,
            client_data_json: a.client_data_json,
            signature: a.signature,
        };
        self.on_core(move |core| async move { core.link_with_passkey(a).await })
            .await
            .map(LinkStep::from)
    }

    /// Drops the link this device started.
    pub async fn cancel_link(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move {
            core.cancel_link().await;
            Ok(())
        })
        .await
    }

    /// On the main phone: links the device whose code was read.
    pub async fn link_device(&self, code: String) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.link_device(code).await })
            .await
    }

    /// The account's devices, this one first.
    pub async fn devices(&self) -> Result<Vec<Device>, CoreFailure> {
        self.on_core(|core| async move { core.devices().await })
            .await
            .map(|list| list.into_iter().map(Device::from).collect())
    }

    /// Names one of the account's devices (on this device only).
    pub async fn rename_device(&self, device: Vec<u8>, name: String) -> Result<(), CoreFailure> {
        let device = id16(&device, "the device")?;
        self.on_core(move |core| async move { core.rename_device(device, name).await })
            .await
    }

    /// On the main phone: logs a device out.
    pub async fn remove_device(&self, device: Vec<u8>) -> Result<(), CoreFailure> {
        let device = id16(&device, "the device")?;
        self.on_core(move |core| async move { core.remove_device(device).await })
            .await
    }

    // ------------------------------------------------------------------ notifications

    /// The app came to the front or went away (a chat open in front isn't notified).
    pub fn set_app_focused(&self, focused: bool) -> Result<(), CoreFailure> {
        self.core()?.set_app_focused(focused);
        Ok(())
    }

    /// The app was put away and will stop the core. Answers once it may: when this phone has
    /// left its groups the addresses they wake it at, or couldn't within about eight seconds.
    pub async fn put_away(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move {
            core.put_away().await;
            Ok(())
        })
        .await
    }

    /// The link in use is mobile or metered (`false`: Wi-Fi or unmetered), for the
    /// auto-download settings. Call it at start and as the link changes.
    pub fn set_metered(&self, metered: bool) -> Result<(), CoreFailure> {
        self.core()?.set_metered(metered);
        Ok(())
    }

    /// The file messages on their way now, and how far each has gone.
    pub fn uploads(&self) -> UploadList {
        UploadList {
            uploads: self
                .core()
                .map(|c| {
                    c.uploads()
                        .get()
                        .into_iter()
                        .map(UploadEntry::from)
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// The uploads from now on.
    #[ffi_stream(item = UploadList)]
    pub fn upload_lists(&self) -> Arc<EventSubscription<UploadList>> {
        Arc::clone(&self.views.uploads)
    }

    /// Starts every paused upload again (they also go on after the next connect).
    pub async fn resume_uploads(&self) -> Result<(), CoreFailure> {
        Ok(self.core()?.resume_uploads().await?)
    }

    /// The app icon's badge: unread messages in chats that aren't muted or archived.
    pub fn badge(&self) -> Result<u32, CoreFailure> {
        Ok(self.core()?.badge())
    }

    // ------------------------------------------------------------------ calls tab

    /// The call history now.
    pub fn call_history(&self) -> CallHistory {
        self.core().map_or(CallHistory { calls: Vec::new() }, |c| {
            CallHistory::from(c.call_history().get())
        })
    }

    /// The call history from now on.
    #[ffi_stream(item = CallHistory)]
    pub fn call_histories(&self) -> Arc<EventSubscription<CallHistory>> {
        Arc::clone(&self.views.calls)
    }

    /// Removes calls from the history (empty: all of them).
    pub async fn clear_call_history(&self, ids: Vec<Vec<u8>>) -> Result<(), CoreFailure> {
        let ids = if ids.is_empty() {
            None
        } else {
            Some(
                ids.iter()
                    .map(|i| id16(i, "the call"))
                    .collect::<Result<Vec<_>, _>>()?,
            )
        };
        self.on_core(move |core| async move { core.clear_call_history(ids).await })
            .await
    }

    /// Makes a call link.
    pub async fn create_call_link(
        &self,
        name: String,
        video: bool,
        lobby: bool,
    ) -> Result<CallLink, CoreFailure> {
        self.on_core(move |core| async move { core.create_call_link(name, video, lobby).await })
            .await
            .map(CallLink::from)
    }

    /// The call links this device made.
    pub async fn call_links(&self) -> Result<Vec<CallLink>, CoreFailure> {
        self.on_core(|core| async move { core.call_links().await })
            .await
            .map(|v| v.into_iter().map(CallLink::from).collect())
    }

    /// Revokes a call link this device made.
    pub async fn revoke_call_link(&self, url: String) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.revoke_call_link(url).await })
            .await
    }

    /// Whether a text is a call link, and its name when this device made it.
    pub async fn describe_call_link(&self, url: String) -> Result<Option<CallLink>, CoreFailure> {
        self.on_core(move |core| async move { core.describe_call_link(url).await })
            .await
            .map(|l| l.map(CallLink::from))
    }

    /// A chat's pinned messages.
    pub async fn pinned(&self, chat: Vec<u8>) -> Result<Vec<MessageEntry>, CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(move |core| async move { core.pinned(chat).await })
            .await
            .map(|v| v.into_iter().map(MessageEntry::from).collect())
    }

    // ------------------------------------------------------------------ the account

    /// Sets the two-step PIN.
    pub async fn set_pin(&self, pin: String) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.set_pin(pin).await })
            .await
    }

    /// Turns the two-step PIN off.
    pub async fn clear_pin(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.clear_pin().await })
            .await
    }

    /// The account's second factors as the server keeps them.
    pub async fn factors(&self) -> Result<Factors, CoreFailure> {
        self.on_core(|core| async move { core.factors().await })
            .await
            .map(|f| Factors {
                pin: f.pin,
                pin_locked_secs: f.pin_locked_secs,
                pin_unusable: f.pin_unusable,
                passkeys: f.passkeys,
            })
    }

    /// The account's passkeys: their credential IDs (hex), as the server lists them.
    pub async fn passkeys(&self) -> Result<Vec<String>, CoreFailure> {
        self.on_core(|core| async move { core.passkeys().await })
            .await
    }

    /// What a new passkey must be made with (the main phone only).
    pub async fn passkey_registration(&self) -> Result<PasskeyRegistration, CoreFailure> {
        self.on_core(|core| async move { core.passkey_registration().await })
            .await
            .map(|r| PasskeyRegistration {
                rp_id: r.rp_id,
                challenge: r.challenge,
                user_id: r.user_id,
                user_name: r.user_name,
            })
    }

    /// Registers a passkey the system made over `passkey_registration`'s challenge.
    pub async fn add_passkey(
        &self,
        client_data_json: Vec<u8>,
        attestation_object: Vec<u8>,
    ) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move {
            core.add_passkey(client_data_json, attestation_object).await
        })
        .await
    }

    /// Removes a passkey (its hex ID, as `passkeys` lists it).
    pub async fn remove_passkey(&self, id: String) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.remove_passkey(id).await })
            .await
    }

    /// What the server holds about the account (pretty JSON).
    pub async fn account_report(&self) -> Result<String, CoreFailure> {
        self.on_core(|core| async move { core.account_report().await })
            .await
    }

    /// Deletes the account (the main phone), then erases it here.
    pub async fn delete_account(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.delete_account().await })
            .await
    }

    /// On a linked device: logs this device out and erases the account here.
    pub fn forget_this_device(&self) -> Result<(), CoreFailure> {
        Ok(self.core()?.forget_this_device()?)
    }

    // ------------------------------------------------------------------ app lock

    /// Whether the app lock is on, and the passcode's guesses and wait.
    pub async fn app_lock_status(&self) -> Result<LockStatus, CoreFailure> {
        self.on_core(|core| async move { core.app_lock_status().await })
            .await
            .map(Into::into)
    }

    /// Sets the six-digit passcode and turns the lock on (kept on this device as a slow hash).
    pub async fn set_app_passcode(&self, code: String) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.set_app_passcode(code).await })
            .await
    }

    /// Checks a passcode on the lock screen.
    pub async fn check_app_passcode(&self, code: String) -> Result<Unlock, CoreFailure> {
        self.on_core(|core| async move { core.check_app_passcode(code).await })
            .await
            .map(Into::into)
    }

    /// Face ID or a fingerprint opened the lock: the guesses start again.
    pub async fn app_lock_opened(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.app_lock_opened().await })
            .await
    }

    /// Turns the lock off with the passcode.
    pub async fn turn_off_app_lock(&self, code: String) -> Result<Unlock, CoreFailure> {
        self.on_core(|core| async move { core.turn_off_app_lock(code).await })
            .await
            .map(Into::into)
    }

    /// The app went to the background.
    pub fn app_went_away(&self) -> Result<(), CoreFailure> {
        self.core()?.app_went_away();
        Ok(())
    }

    /// The app came back: whether the lock is due.
    pub fn app_came_back(&self) -> Result<bool, CoreFailure> {
        Ok(self.core()?.app_came_back())
    }
}
