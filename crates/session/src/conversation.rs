//! The conversation: a chat's messages as the screens show them, decoded from the
//! store on the actor, and everything a user does in one: send, reply, edit, delete, react,
//! forward, polls, pins, the timer, locations, contacts, events, stars and nudges.
//!
//! Every visible message goes through app-core's `send_message`, which seals for a 1:1 chat or
//! a group alike, so locations, contacts and events reach groups too.
//!
//! Stars use the synced record `c/<chat id>/stars` (a JSON list of `author:id`, hex), so
//! both apps share them.

use std::collections::{HashMap, HashSet};

use prost::Message as _;
use songbird_app_core::messenger::{
    album_in, attachment_label, attachments_of, location_of, poll_in, view_once_in,
};
use songbird_app_core::mls::private::gap::Gap;
use songbird_app_core::store::{MessageRow, Status};
use songbird_content::schema::{self, Content, DataMessage, content::Body, data_message};

use crate::actor::Core as Messenger;
use crate::core::{Core, CoreError};
use crate::observable::Observable;
use crate::records::Records;
use crate::wire;

/// Retained history does not authorize new messages. Check in the same
/// actor operation that would enqueue the message or its attachments.
pub(crate) fn ensure_not_left(m: &Messenger, chat: [u8; 16]) -> Result<(), CoreError> {
    if m.private_left(chat)? {
        return Err(CoreError::Invalid(
            "you’re no longer a member of this group",
        ));
    }
    if missed(m, chat)? {
        return Err(CoreError::Invalid(
            "messages are missing here, so someone needs to add you to this group again",
        ));
    }
    Ok(())
}

/// Messages of this group were deleted before this device read them, and it can't follow the
/// group until it is invited again.
pub(crate) fn missed(m: &Messenger, chat: [u8; 16]) -> songbird_app_core::Result<bool> {
    Ok(m.private_gap(chat)? == Some(Gap::Certain))
}

/// An answer to an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rsvp {
    Going,
    Maybe,
    Declined,
}

impl Rsvp {
    fn of(v: i32) -> Option<Self> {
        use songbird_content::schema::rsvp::Answer;
        match Answer::try_from(v) {
            Ok(Answer::Going) => Some(Self::Going),
            Ok(Answer::Maybe) => Some(Self::Maybe),
            Ok(Answer::Declined) => Some(Self::Declined),
            _ => None,
        }
    }
}

/// A live location's state, on this device's clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveState {
    /// When it ends, or ended.
    pub ends_ms: u64,
    /// When it last moved.
    pub updated_ms: u64,
    /// Metres (0 unknown).
    pub accuracy_m: u32,
    /// How long it was shared for.
    pub seconds: u32,
    /// Still running.
    pub running: bool,
}

/// How someone answered a location request.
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocationReply {
    /// Who answered.
    pub who: [u8; 16],
    /// How.
    pub answer: LocationAnswer,
    /// The message that carried it (their place or live location); `None` for a decline.
    pub reply: Option<[u8; 16]>,
}

/// What a message is, as the screens show it.
#[derive(Debug, Clone, PartialEq)]
pub enum MessageBody {
    /// Text, with the first link's preview when it carried one.
    Text {
        /// The text.
        text: String,
        /// Its link preview.
        link: Option<LinkCard>,
        /// The pictures inside it: each over its description in `text`, in order.
        pictures: Vec<InlinePicture>,
        /// The text is only a sticker pack's link: the screens draw a pack card,
        /// opening the pack's sheet from it ([`crate::Core::preview_pack`]).
        pack: Option<String>,
    },
    /// A photo.
    Image {
        /// Its caption.
        caption: String,
        /// Its file's name.
        name: String,
        /// Width and height (at least 1).
        width: u32,
        /// Height.
        height: u32,
        /// A GIF.
        gif: bool,
        /// Its blurred stand-in while the photo loads (empty when the sender sent none).
        blurhash: String,
    },
    /// A video.
    Video {
        /// Its caption.
        caption: String,
        /// Seconds.
        secs: u32,
    },
    /// A voice message.
    Voice {
        /// Seconds (at least 1).
        secs: u32,
        /// Played here (incoming) or by them (outgoing).
        played: bool,
        /// Its loudness over time as the sender measured it, 0 to 255 a sample (empty when
        /// the sender sent none).
        waveform: Vec<u8>,
    },
    /// A file.
    File {
        /// Its name.
        name: String,
        /// Bytes.
        size: u64,
        /// Its type.
        mime: String,
    },
    /// A poll.
    Poll {
        /// The question.
        question: String,
        /// The options and their votes.
        options: Vec<PollOption>,
        /// The options this account chose.
        mine: Vec<u32>,
        /// More than one choice allowed.
        multiple: bool,
        correct_option: Option<u32>,
        /// Its author closed it: the votes are final.
        closed: bool,
    },
    /// An event.
    Event {
        /// Its title.
        title: String,
        /// What it is about.
        description: String,
        /// Starts (ms).
        start_ms: u64,
        /// Ends (ms; 0 open).
        end_ms: u64,
        /// Where, when set.
        place: String,
        /// How many answered going, maybe and can't go (each person's last answer).
        going: u32,
        maybe: u32,
        declined: u32,
        /// This account's answer.
        mine: Option<Rsvp>,
    },
    /// A shared contact.
    Contact {
        /// Their name.
        name: String,
        /// Their account, when it is a Songbird account.
        account: Option<[u8; 16]>,
        /// Their username.
        username: String,
    },
    /// A place, or a live location where it is now.
    Location {
        /// Its name, else its coordinates.
        label: String,
        /// Its street and town, when the sender gave them.
        address: String,
        /// Latitude.
        lat: f64,
        /// Longitude.
        lon: f64,
        /// A live location's state; `None` for a place.
        live: Option<LiveState>,
    },
    /// Asks the chat where they are.
    LocationRequest {
        /// Until when it can be answered (this device's clock).
        open_until_ms: u64,
        /// Each person's answer so far, first answered first.
        replies: Vec<LocationReply>,
    },
    /// A sticker.
    Sticker {
        /// Its emoji.
        emoji: String,
        /// Its pack's id.
        pack: [u8; 16],
        /// Its artwork's media type (`image/webp`, `audio/ogg` for a sound sticker …), empty for
        /// none (the built-in pack's emoji). The artwork is the message's file 0.
        art: String,
        /// What the artwork shows, for screen readers (empty when the sender gave none).
        description: String,
    },
    /// A photo or video seen once.
    ViewOnce {
        /// A photo (else a video).
        photo: bool,
        /// Opened here already.
        opened: bool,
    },
    /// Deleted for everyone.
    Deleted,
}

/// A picture inside a text: a Genmoji or a keyboard's sticker among the words. It
/// stands over its description, `len` UTF-8 bytes of the text from `start`, which is what shows
/// until (or unless) the picture can be drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlinePicture {
    /// Where its description starts in the text, in UTF-8 bytes.
    pub start: u32,
    /// Its description's length, in UTF-8 bytes.
    pub len: u32,
    /// Its picture: the message's file number.
    pub file: u32,
}

/// A link's preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkCard {
    /// The link.
    pub url: String,
    /// Its page's title.
    pub title: String,
    /// Its page's description.
    pub description: String,
}

/// A poll's option.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PollOption {
    /// Its text.
    pub text: String,
    /// Votes for it.
    pub votes: u32,
    /// The first three voters in stable account order.
    pub voters: Vec<[u8; 16]>,
}

/// The message a message replies to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteItem {
    /// A story reference, never a jump target in chat history.
    pub story: bool,
    /// The story is still up, so it can be shown above the answer and opened.
    pub live: bool,
    /// Its author.
    pub author: [u8; 16],
    /// The message.
    pub id: [u8; 16],
    /// What it said (the quoting message carries it, so it shows when the message is gone).
    pub text: String,
}

/// One emoji's reactions to a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionItem {
    /// The emoji, or an emoticon's shortcode.
    pub emoji: String,
    /// An emoticon's picture: draw [`Core::reaction_picture`] of it, the shortcode
    /// until it arrives.
    pub picture: Option<[u8; 32]>,
    /// Who reacted with it.
    pub by: Vec<[u8; 16]>,
    /// This account is among them.
    pub mine: bool,
}

/// One of the photos and videos sent together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlbumPlace {
    /// The album.
    pub id: [u8; 16],
    /// This item's place, from 0.
    pub index: u32,
    /// How many items it has.
    pub count: u32,
}

/// A message as the screens show it.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent flags a screen shows"
)]
#[derive(Debug, Clone, PartialEq)]
pub struct MessageItem {
    /// The chat it is in.
    pub chat: [u8; 16],
    /// Its author.
    pub author: [u8; 16],
    /// Its id.
    pub id: [u8; 16],
    /// This account wrote it.
    pub mine: bool,
    /// The author's clock (ms).
    pub sent_ms: u64,
    /// When this device stored it (ms).
    pub stored_ms: u64,
    /// Its status (outgoing: sending to read; incoming: delivered, read, played).
    pub status: Status,
    /// What it is.
    pub body: MessageBody,
    /// The message it replies to.
    pub reply_to: Option<QuoteItem>,
    /// Its reactions, by emoji.
    pub reactions: Vec<ReactionItem>,
    /// Everyone who reacted, newest first (each [`ReactionItem::by`] is oldest first).
    pub reacted: Vec<[u8; 16]>,
    /// Starred by this account.
    pub starred: bool,
    /// Pinned in the chat.
    pub pinned: bool,
    /// Forwarded.
    pub forwarded: bool,
    /// Its files are on this device (downloaded, or sent from here); true without files.
    pub downloaded: bool,
    /// One of its files was deleted from this device to free space (Manage storage): it can't
    /// be downloaded again.
    pub removed: bool,
    /// The author changed the text after sending it.
    pub edited: bool,
    /// Its place in an album.
    pub album: Option<AlbumPlace>,
    /// How many files it has (to fetch with the media service).
    pub files: u32,
}

/// The visible message an encoded `Content` holds.
pub(crate) fn message_in(content: &[u8]) -> Option<schema::Message> {
    let c = Content::decode(content).ok()?;
    match c.body? {
        Body::Data(DataMessage {
            kind: Some(data_message::Kind::Message(m)),
            ..
        }) => Some(m),
        _ => None,
    }
}

/// Coordinates from a pin's fixed point.
fn degrees(e7: i32) -> f64 {
    f64::from(e7) / 1e7
}

/// Until when a location request can be answered: 24 hours from when it was sent, never past
/// that from when it arrived here.
pub(crate) fn request_open_until(row: &MessageRow) -> u64 {
    row.sent_ms
        .min(row.stored_ms)
        .saturating_add(songbird_content::validate::LOCATION_REQUEST_WINDOW_MS)
}

/// An uncaptioned attachment stores its label as the searchable preview.
/// A real caption can have that exact value, including after an edit.
pub(crate) fn caption_of(row: &MessageRow, file: &schema::AttachmentPointer) -> String {
    if row.edit_revision == 0
        && row.text == attachment_label(file)
        && message_in(&row.content)
            .and_then(|m| m.text)
            .is_none_or(|t| t.body.is_empty())
    {
        String::new()
    } else {
        row.text.clone()
    }
}

/// A stored message's body (`body_of` in the NSH app). `opened`: a view-once was shown here.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "one reading per kind of message, in order"
)]
pub(crate) fn body_of(row: &MessageRow, opened: bool) -> MessageBody {
    if row.content.is_empty() {
        return MessageBody::Deleted;
    }
    if let Some((pack, emoji, has_art)) = songbird_app_core::packs::sticker_in(&row.content) {
        let description = message_in(&row.content)
            .and_then(|m| m.sticker)
            .map(|s| s.description)
            .unwrap_or_default();
        let art = if has_art {
            attachments_of(&row.content)
                .into_iter()
                .next()
                .map(|p| p.content_type)
                .unwrap_or_default()
        } else {
            String::new()
        };
        return MessageBody::Sticker {
            emoji,
            pack,
            art,
            description,
        };
    }
    // A text's pictures are its files, but it is still a text.
    let pictures_inside = message_in(&row.content).is_some_and(|m| !m.inline_images.is_empty());
    if let Some(p) = attachments_of(&row.content)
        .into_iter()
        .next()
        .filter(|_| !pictures_inside)
    {
        if view_once_in(&row.content) {
            return MessageBody::ViewOnce {
                photo: !p.content_type.starts_with("video/"),
                opened,
            };
        }
        if p.flags & 1 == 1 || p.content_type.starts_with("audio/") {
            return MessageBody::Voice {
                secs: p.duration_ms.div_ceil(1000).max(1),
                played: row.status == Status::Played,
                waveform: p.waveform,
            };
        }
        let caption = caption_of(row, &p);
        if p.content_type.starts_with("video/") {
            return MessageBody::Video {
                caption,
                secs: p.duration_ms.div_ceil(1000),
            };
        }
        return if p.content_type.starts_with("image/") {
            MessageBody::Image {
                caption,
                name: p.file_name,
                width: p.width.max(1),
                height: p.height.max(1),
                gif: p.flags & 4 != 0,
                blurhash: p.blurhash,
            }
        } else {
            MessageBody::File {
                name: if p.file_name.is_empty() {
                    "File".into()
                } else {
                    p.file_name
                },
                size: p.size,
                mime: p.content_type,
            }
        };
    }
    if message_in(&row.content).is_some_and(|m| m.location_request.is_some()) {
        return MessageBody::LocationRequest {
            open_until_ms: request_open_until(row),
            replies: Vec::new(),
        };
    }
    if let Some(p) = poll_in(&row.content) {
        return MessageBody::Poll {
            question: p.question,
            options: p
                .options
                .into_iter()
                .map(|text| PollOption {
                    text,
                    votes: 0,
                    voters: Vec::new(),
                })
                .collect(),
            mine: Vec::new(),
            multiple: p.multiple_choice,
            correct_option: p.correct_option,
            closed: false,
        };
    }
    if let Some((lat, lon, name)) = location_of(&row.content) {
        let (live_s, address) = message_in(&row.content)
            .and_then(|m| m.location)
            .map_or((0, String::new()), |l| (l.live_s, l.address));
        let label = if live_s > 0 {
            "Live location".to_owned()
        } else if name.is_empty() {
            format!("{lat:.5}, {lon:.5}")
        } else {
            name
        };
        // A live location's state comes from the store ([`items`]); until then it reads as
        // ended at its start, never as running.
        let live = (live_s > 0).then_some(LiveState {
            ends_ms: row.sent_ms,
            updated_ms: row.sent_ms,
            accuracy_m: 0,
            seconds: live_s,
            running: false,
        });
        return MessageBody::Location {
            label,
            address,
            lat,
            lon,
            live,
        };
    }
    if let Some(m) = message_in(&row.content) {
        if let Some(c) = m.contacts.into_iter().next() {
            return MessageBody::Contact {
                name: c.name,
                account: <[u8; 16]>::try_from(c.account.as_slice()).ok(),
                username: c.username,
            };
        }
        if let Some(e) = m.event {
            return MessageBody::Event {
                title: e.title,
                description: e.description,
                start_ms: e.start_ms,
                end_ms: e.end_ms,
                place: e
                    .location
                    .map(|l| {
                        if l.name.is_empty() {
                            format!(
                                "{:.5}, {:.5}",
                                degrees(l.latitude_e7),
                                degrees(l.longitude_e7)
                            )
                        } else {
                            l.name
                        }
                    })
                    .unwrap_or_default(),
                going: 0,
                maybe: 0,
                declined: 0,
                mine: None,
            };
        }
        // A card shows only for a link the text itself has, so a sender can't dress one link
        // up as another.
        let link = m
            .previews
            .into_iter()
            .find(|p| row.text.contains(p.url.as_str()))
            .map(|p| LinkCard {
                url: p.url,
                title: p.title,
                description: p.description,
            });
        // The pictures stand over the text as sent: an edit's new words have none.
        let pictures = if m.text.as_ref().is_some_and(|t| t.body == row.text) {
            songbird_app_core::inline::places(&m.inline_images)
                .into_iter()
                .filter_map(|p| {
                    Some(InlinePicture {
                        start: u32::try_from(p.start).ok()?,
                        len: u32::try_from(p.len).ok()?,
                        file: p.file,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        // The stored text, which an edit replaces; the content keeps the original.
        return MessageBody::Text {
            pack: pack_card(&row.text),
            text: row.text.clone(),
            link,
            pictures,
        };
    }
    MessageBody::Text {
        pack: pack_card(&row.text),
        text: row.text.clone(),
        link: None,
        pictures: Vec::new(),
    }
}

/// A text that is only a sticker pack's link, as the link.
fn pack_card(text: &str) -> Option<String> {
    let link = text.trim();
    songbird_app_core::packs::parse_link(link).map(|_| link.to_owned())
}

/// What a notice about an arriving message says: its preview, and that it answers a story
/// where it does.
pub(crate) fn notice(row: &MessageRow) -> String {
    let words = preview(&body_of(row, false));
    if message_in(&row.content).is_some_and(|m| !m.story_id.is_empty()) {
        format!("Replied to your story: {words}")
    } else {
        words
    }
}

/// A one-line preview for the chat list and notifications.
#[must_use]
pub fn preview(body: &MessageBody) -> String {
    match body {
        MessageBody::Text { text, .. } => text.lines().next().unwrap_or_default().to_owned(),
        MessageBody::Image { caption, gif, .. } => {
            let what = if *gif { "GIF" } else { "Photo" };
            if caption.is_empty() {
                what.to_owned()
            } else {
                format!("{what} · {caption}")
            }
        }
        MessageBody::Video { caption, .. } if !caption.is_empty() => format!("Video · {caption}"),
        MessageBody::Video { .. } => "Video".into(),
        MessageBody::Voice { secs, .. } => {
            format!("Voice message ({}:{:02})", secs / 60, secs % 60)
        }
        MessageBody::File { name, .. } => name.clone(),
        MessageBody::Poll {
            question,
            correct_option: Some(_),
            ..
        } => format!("Quiz: {question}"),
        MessageBody::Poll { question, .. } => format!("Poll: {question}"),
        MessageBody::Event { title, .. } => format!("Event: {title}"),
        MessageBody::Contact { name, .. } => format!("Contact: {name}"),
        MessageBody::Location { live: Some(_), .. } => "Live location".into(),
        MessageBody::Location { label, .. } => format!("Location · {label}"),
        MessageBody::LocationRequest { .. } => "Location request".into(),
        MessageBody::Sticker { emoji, .. } => format!("{emoji} Sticker").trim_start().to_owned(),
        MessageBody::ViewOnce { photo: true, .. } => "View once photo".into(),
        MessageBody::ViewOnce { photo: false, .. } => "View once video".into(),
        MessageBody::Deleted => "This message was deleted".into(),
    }
}

/// A stored message's preview.
#[must_use]
pub(crate) fn preview_of(row: &MessageRow) -> String {
    preview(&body_of(row, false))
}

/// NSH's chat id for synced per-chat records (`backend::chat::ui_id`).
#[must_use]
pub(crate) fn ui_id(chat: &[u8; 16]) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(chat.get(..8).unwrap_or(&[0; 8]));
    u64::from_be_bytes(b) | (1 << 63)
}

/// Whether nudges go both ways with `account`: on for this account ("Allow nudges") and not
/// turned off for them. A nudge from someone it's off for is dropped as it arrives.
pub(crate) fn nudges_on(
    views: &crate::views::Views,
    records: &Records,
    account: &[u8; 16],
) -> bool {
    views.settings.get().nudges
        && records.get(&chat_record(account, "nudges")).as_deref() != Some("off")
}

/// A per-chat record's key.
#[must_use]
pub(crate) fn chat_record(chat: &[u8; 16], name: &str) -> String {
    format!("c/{:032x}/{name}", ui_id(chat))
}

/// The messages starred in `chat`.
fn stars(records: &Records, chat: &[u8; 16]) -> Vec<([u8; 16], [u8; 16])> {
    records
        .get(&chat_record(chat, "stars"))
        .and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok())
        .unwrap_or_default()
        .iter()
        .filter_map(|s| {
            let (a, i) = s.split_once(':')?;
            Some((wire::unhex_array(a)?, wire::unhex_array(i)?))
        })
        .collect()
}

/// Fills an event's answers: counts and this account's own.
fn tally_rsvps(
    m: &Messenger,
    row: &MessageRow,
    me: [u8; 16],
    body: &mut MessageBody,
) -> songbird_app_core::Result<()> {
    let MessageBody::Event {
        going,
        maybe,
        declined,
        mine,
        ..
    } = body
    else {
        return Ok(());
    };
    for (who, answer) in m.rsvps(&row.author, &row.id)? {
        let Some(a) = Rsvp::of(answer) else { continue };
        match a {
            Rsvp::Going => *going += 1,
            Rsvp::Maybe => *maybe += 1,
            Rsvp::Declined => *declined += 1,
        }
        if who == me {
            *mine = Some(a);
        }
    }
    Ok(())
}

/// A location request's answers as this device has them now: only from someone
/// other than its author, in its own chat.
fn replies_now(
    m: &Messenger,
    row: &MessageRow,
    body: &mut MessageBody,
) -> songbird_app_core::Result<()> {
    use songbird_app_core::store::LocationAnswer as A;
    if let MessageBody::LocationRequest { replies, .. } = body {
        *replies = m
            .store
            .location_replies(&row.author, &row.id)?
            .into_iter()
            .filter(|r| r.chat == row.chat && r.responder != row.author)
            .map(|r| LocationReply {
                who: r.responder,
                answer: match r.answer {
                    A::Place => LocationAnswer::Place,
                    A::Live => LocationAnswer::Live,
                    A::Declined => LocationAnswer::Declined,
                },
                reply: r.reply,
            })
            .collect();
    }
    Ok(())
}

/// A live location's position and state as this device has them now.
fn live_now(
    m: &Messenger,
    row: &MessageRow,
    body: &mut MessageBody,
) -> songbird_app_core::Result<()> {
    if let MessageBody::Location {
        lat,
        lon,
        live: Some(live),
        ..
    } = body
        && let Some(r) = m.store.live_location(&row.author, &row.id)?
    {
        *lat = f64::from(r.lat_e7) / 1e7;
        *lon = f64::from(r.lon_e7) / 1e7;
        live.ends_ms = r.ends_ms;
        live.updated_ms = r.updated_ms;
        live.accuracy_m = r.accuracy_m;
        live.running = r.ends_ms > crate::chats::now_ms();
    }
    Ok(())
}

/// A message's reactions grouped by emoji (or emoticon), and everyone who reacted, newest first.
fn reactions_of(
    m: &Messenger,
    author: &[u8; 16],
    id: &[u8; 16],
    me: &[u8; 16],
) -> songbird_app_core::Result<(Vec<ReactionItem>, Vec<[u8; 16]>)> {
    let mut reactions: Vec<ReactionItem> = Vec::new();
    let mut reacted = Vec::new();
    for (who, emoji, picture) in m.store.reactions(author, id)? {
        if emoji.is_empty() {
            continue;
        }
        reacted.insert(0, who);
        match reactions
            .iter_mut()
            .find(|r| r.emoji == emoji && r.picture == picture)
        {
            Some(r) => {
                r.by.push(who);
                r.mine |= who == *me;
            }
            None => reactions.push(ReactionItem {
                emoji,
                picture,
                by: vec![who],
                mine: who == *me,
            }),
        }
    }
    Ok((reactions, reacted))
}

fn reply_context(
    msg: &schema::Message,
    row: &MessageRow,
    me: [u8; 16],
    live: impl FnOnce(&([u8; 16], [u8; 16])) -> bool,
) -> Option<QuoteItem> {
    if let Ok(id) = msg.story_id.as_slice().try_into() {
        let author = if row.author == me { row.chat } else { me };
        return Some(QuoteItem {
            story: true,
            live: live(&(author, id)),
            id,
            author,
            text: if row.author == me {
                "Replied to their story"
            } else {
                "Replied to your story"
            }
            .into(),
        });
    }
    let quote = msg.quote.as_ref()?;
    let target = quote.target.as_ref()?;
    Some(QuoteItem {
        story: false,
        live: false,
        author: target.author.as_slice().try_into().ok()?,
        id: target.message_id.as_slice().try_into().ok()?,
        text: quote
            .text
            .as_ref()
            .map(|t| t.body.clone())
            .unwrap_or_default(),
    })
}

/// Decorates stored rows: bodies, quotes, reactions, polls, pins and stars. On the actor.
pub(crate) fn items(
    m: &Messenger,
    rows: Vec<MessageRow>,
    starred: &HashSet<([u8; 16], [u8; 16])>,
) -> songbird_app_core::Result<Vec<MessageItem>> {
    let me = m.local().account;
    let removed = crate::usage::removed(&m.store);
    let mut pinned: HashMap<[u8; 16], HashSet<MessageKey>> = HashMap::new();
    // Read once, and only for a chat with an answer to a story.
    let mut stories = None;
    let mut out = Vec::with_capacity(rows.len());
    for mut row in rows {
        if row.author == me {
            row.status = m.visible_status(row.status);
        }
        let pins = match pinned.entry(row.chat) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(
                m.pins(&row.chat)?
                    .into_iter()
                    .map(|(a, i, _)| (a, i))
                    .collect(),
            ),
        };
        let is_pinned = pins.contains(&(row.author, row.id));
        let opened = view_once_in(&row.content) && m.view_once_opened(&row.author, &row.id)?;
        let mut body = body_of(&row, opened);
        if let MessageBody::Poll {
            options,
            mine,
            closed,
            ..
        } = &mut body
        {
            let result = m.poll_results(&row.author, &row.id)?;
            for ((o, count), voters) in options.iter_mut().zip(result.counts).zip(result.faces) {
                o.votes = count;
                o.voters = voters;
            }
            *mine = result.mine;
            *closed = result.closed;
        }
        tally_rsvps(m, &row, me, &mut body)?;
        live_now(m, &row, &mut body)?;
        replies_now(m, &row, &mut body)?;
        let first = message_in(&row.content);
        let reply_to = first.as_ref().and_then(|msg| {
            reply_context(msg, &row, me, |post| {
                stories
                    .get_or_insert_with(|| crate::stories::live(m))
                    .contains(post)
            })
        });
        let (reactions, reacted) = reactions_of(m, &row.author, &row.id, &me)?;
        let forwarded = first.as_ref().is_some_and(|m| m.forward_count > 0);
        // An edit replaces the stored text and leaves the content as it arrived.
        let edited = row.edit_revision != 0
            || first
                .and_then(|m| m.text)
                .is_some_and(|t| t.body != row.text && !row.content.is_empty());
        let files = u32::try_from(attachments_of(&row.content).len()).unwrap_or(u32::MAX);
        out.push(MessageItem {
            chat: row.chat,
            author: row.author,
            id: row.id,
            mine: row.author == me,
            sent_ms: row.sent_ms,
            stored_ms: row.stored_ms,
            status: row.status,
            files,
            downloaded: m.files_kept(&row.author, &row.id)? >= files,
            removed: !removed.is_empty()
                && (0..files)
                    .any(|i| removed.contains(&crate::usage::file_key(&row.author, &row.id, i))),
            album: album_in(&row.content).map(|a| AlbumPlace {
                id: a.id,
                index: a.index,
                count: a.count,
            }),
            starred: starred.contains(&(row.author, row.id)),
            pinned: is_pinned,
            forwarded,
            edited,
            reply_to,
            reactions,
            reacted,
            body,
        });
    }
    Ok(out)
}

/// The conversation a screen has open: its chat and its latest messages, oldest first.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Conversation {
    /// The chat (`None`: none open).
    pub chat: Option<[u8; 16]>,
    /// Its latest messages, oldest first.
    pub messages: Vec<MessageItem>,
    /// Security lines from the oldest of those on (all of them while the chat holds fewer
    /// than the window), oldest first: the screen places them among the messages by time.
    pub notices: Vec<crate::security::ChatNotice>,
    /// How many of the latest it holds.
    pub window: u32,
}

/// The most messages one page reads.
pub const MAX_PAGE: u32 = 500;
/// The longest text message (PROTOCOL's content limit is far above; this is the screens').
pub const MAX_TEXT_CHARS: usize = 65_536;
/// The longest poll question.
pub const MAX_QUESTION_CHARS: usize = 255;
/// The most options a poll has.
pub const MAX_OPTIONS: usize = 12;

/// `chat`'s latest `window` messages and the security lines among them.
async fn build(
    actor: &crate::actor::Actor,
    records: &Records,
    chat: [u8; 16],
    window: u32,
) -> Option<(Vec<MessageItem>, Vec<crate::security::ChatNotice>)> {
    let starred: HashSet<_> = stars(records, &chat).into_iter().collect();
    let built = actor
        .with(move |m| {
            let rows = m.store.messages(&chat, None, window)?;
            // A full window may have older messages, and older lines with them.
            let since = if rows.len() >= usize::try_from(window).unwrap_or(usize::MAX) {
                rows.first().map_or(0, |r| r.stored_ms)
            } else {
                0
            };
            let notices = crate::security::lines(m, &chat, since)?;
            Ok::<_, songbird_app_core::Error>((items(m, rows, &starred)?, notices))
        })
        .await;
    match built {
        Ok(Ok(b)) => Some(b),
        _ => None,
    }
}

/// Rebuilds the open conversation.
pub(crate) async fn refresh(
    actor: &crate::actor::Actor,
    records: &Records,
    view: &Observable<Conversation>,
) {
    let open = view.get();
    let Some(chat) = open.chat else { return };
    let window = open.window.clamp(1, MAX_PAGE);
    if let Some((messages, notices)) = build(actor, records, chat, window).await {
        actor.publish(view, |v| {
            if v.chat != Some(chat) || (v.messages == messages && v.notices == notices) {
                return false;
            }
            v.messages = messages;
            v.notices = notices;
            true
        });
    }
}

/// A message to send.
fn text_message(text: &str) -> schema::Message {
    schema::Message {
        text: Some(schema::Text {
            body: text.into(),
            spans: Vec::new(),
        }),
        ..Default::default()
    }
}

/// Checks text the screens are about to send.
fn check_text(text: &str) -> Result<(), CoreError> {
    if text.trim().is_empty() {
        return Err(CoreError::Invalid("there's nothing to send"));
    }
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(CoreError::Invalid("that message is too long"));
    }
    Ok(())
}

impl Core {
    /// The open conversation, now and from now on.
    #[must_use]
    pub fn conversation(&self) -> &Observable<Conversation> {
        &self.shared().views.conversation
    }

    /// Opens `chat`: [`Self::conversation`] holds its latest `window` messages and follows it.
    /// The view names `chat` only once its messages are in it.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn open_chat(&self, chat: [u8; 16], window: u32) -> Result<(), CoreError> {
        let s = self.session()?;
        let view = &self.shared().views.conversation;
        let window = window.clamp(1, MAX_PAGE);
        // Read first, then shown in one step: the chat never shows empty while its messages
        // load, so a screen that sees `chat` set has them. A screen laid out around an
        // empty list, then given 80 messages at once, could stay blank until scrolled.
        let (messages, notices) = build(&s.actor, &s.records, chat, window)
            .await
            .ok_or(CoreError::NotReady)?;
        view.set(Conversation {
            chat: Some(chat),
            messages,
            notices,
            window,
        });
        // Keep local history available immediately, even offline. Fetch
        // unseen private log entries without blocking the first render.
        {
            let actor = s.actor.downgrade();
            let views = std::sync::Arc::clone(&self.shared().views);
            self.shared().handle.spawn(async move {
                if let Some(actor) = actor.upgrade()
                    && crate::groups::catch_up(&actor, chat, &crate::groups::Limit::none()).await
                {
                    views.touch();
                }
            });
        }
        Ok(())
    }

    /// Closes the open conversation.
    pub fn close_chat(&self) {
        self.shared()
            .views
            .conversation
            .set(Conversation::default());
    }

    /// `chat`'s messages before `before_ms` (oldest first), at most `limit`: older pages.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn messages(
        &self,
        chat: [u8; 16],
        before_ms: Option<u64>,
        limit: u32,
    ) -> Result<Vec<MessageItem>, CoreError> {
        let s = self.session()?;
        let starred: HashSet<_> = stars(&s.records, &chat).into_iter().collect();
        let limit = limit.clamp(1, MAX_PAGE);
        Ok(s.actor
            .with(move |m| {
                let rows = m.store.messages(&chat, before_ms, limit)?;
                items(m, rows, &starred)
            })
            .await??)
    }

    /// One message.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn message(
        &self,
        author: [u8; 16],
        id: [u8; 16],
    ) -> Result<Option<MessageItem>, CoreError> {
        let s = self.session()?;
        let records = std::sync::Arc::clone(&s.records);
        Ok(s.actor
            .with(move |m| {
                let Some(row) = m.store.message(&author, &id)? else {
                    return Ok(None);
                };
                let starred: HashSet<_> = stars(&records, &row.chat).into_iter().collect();
                Ok::<_, songbird_app_core::Error>(items(m, vec![row], &starred)?.pop())
            })
            .await??)
    }

    /// Sends `message` to `chat` (1:1 or group), shown as `preview` in lists.
    pub(crate) async fn send(
        &self,
        target: impl Into<crate::SendTarget>,
        message: schema::Message,
        preview: String,
    ) -> Result<[u8; 16], CoreError> {
        let target = target.into();
        let chat = target.chat();
        let s = self.session()?;
        let id = s
            .actor
            .run(move |m| {
                Box::pin(async move {
                    crate::stories::check_target(m, target)?;
                    ensure_not_left(m, chat)?;
                    Ok::<_, CoreError>(m.send_message(target, message, &preview).await?)
                })
            })
            .await??;
        self.shared().views.touch();
        Ok(id)
    }

    /// Sends `text` to everyone on broadcast list `list`, each in their own chat, as if written
    /// to them alone. Only people who saved this account (shared their profile key) get it, and
    /// never someone blocked; the answer is how many it went to and how many it skipped (a member
    /// with no chat here can't have saved this account either).
    ///
    /// # Errors
    /// [`CoreError`]: the list is gone, or the text is not sendable.
    pub async fn send_broadcast(&self, list: u64, text: String) -> Result<(u32, u32), CoreError> {
        check_text(&text)?;
        let members = self
            .settings()
            .get()
            .broadcasts
            .iter()
            .find(|b| b.id == list)
            .map(|b| b.members.clone())
            .ok_or(CoreError::Invalid("that broadcast list is gone"))?;
        let members_len = members.len();
        let s = self.session()?;
        // Each member is kept by its NSH chat id; find their direct chats, and who saved us.
        let targets = s
            .actor
            .with(
                move |m| -> songbird_app_core::Result<Vec<([u8; 16], bool)>> {
                    let mut out = Vec::new();
                    for row in m.store.chats()? {
                        if row.group || !members.contains(&ui_id(&row.id)) {
                            continue;
                        }
                        let reachable = !m.store.is_blocked(&row.id)?
                            && m.store.profile_key(&row.id)?.is_some();
                        out.push((row.id, reachable));
                    }
                    Ok(out)
                },
            )
            .await??;
        let mut sent = 0u32;
        let mut skipped =
            u32::try_from(members_len.saturating_sub(targets.len())).unwrap_or(u32::MAX);
        for (chat, reachable) in targets {
            if reachable {
                self.send_text(chat, text.clone(), None).await?;
                sent += 1;
            } else {
                skipped += 1;
            }
        }
        Ok((sent, skipped))
    }

    /// Sends a text to `chat`, replying to `reply_to` (its author and id) when set; the answer
    /// is the message's id. Stored at once as sending; without a connection it waits queued.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn send_text(
        &self,
        chat: impl Into<crate::SendTarget>,
        text: String,
        reply_to: Option<([u8; 16], [u8; 16])>,
    ) -> Result<[u8; 16], CoreError> {
        self.send_text_with_pictures(chat, text, Vec::new(), reply_to)
            .await
    }

    /// [`Self::send_text`] with pictures inside the text: a keyboard's Genmoji or
    /// stickers among the words. `text` has U+FFFC where each picture sits and `pictures` are
    /// those pictures in order, each a PNG or WebP up to 256 KiB with its description. Each
    /// place carries its description, which shows wherever the picture can't; the pictures go
    /// encrypted like any photo, before the message.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] when the places and the pictures don't match, or for a picture
    /// that can't go; [`CoreError`].
    pub async fn send_text_with_pictures(
        &self,
        target: impl Into<crate::SendTarget>,
        text: String,
        pictures: Vec<songbird_app_core::inline::Picture>,
        reply_to: Option<([u8; 16], [u8; 16])>,
    ) -> Result<[u8; 16], CoreError> {
        let target = target.into();
        let chat = target.chat();
        let (mut message, files) = if pictures.is_empty() {
            check_text(&text)?;
            (text_message(&text), Vec::new())
        } else {
            songbird_app_core::inline::compose(&text, &pictures).map_err(|_| {
                CoreError::Invalid("a picture in this message can't be sent: it is too large")
            })?
        };
        let text = message
            .text
            .as_ref()
            .map(|t| t.body.clone())
            .unwrap_or_default();
        check_text(&text)?;
        if text.len() > songbird_content::validate::MAX_TEXT {
            return Err(CoreError::Invalid("that message is too long"));
        }
        if let Some((author, id)) = reply_to {
            let s = self.session()?;
            let source = s
                .actor
                .with(move |m| m.store.message(&author, &id))
                .await??
                .ok_or(CoreError::Invalid(
                    "the original message is no longer available",
                ))?;
            if source.chat != chat {
                // A private reply can quote only the recipient's own group message.
                // Recheck the latest state if a chat was locked while composing.
                let chats = self.chats().get();
                let allowed = |c: &crate::ChatItem| !c.locked && !c.request && !c.blocked;
                if chat != author
                    || !chats.iter().any(|c| {
                        c.id == source.chat
                            && c.kind == crate::ChatKind::Group
                            && allowed(c)
                            && c.timer_secs == 0
                    })
                    || chats
                        .iter()
                        .any(|c| c.id == chat && (!allowed(c) || c.kind != crate::ChatKind::Direct))
                    || matches!(
                        body_of(&source, false),
                        MessageBody::ViewOnce { .. } | MessageBody::Deleted
                    )
                {
                    return Err(CoreError::Invalid("this message can't be quoted privately"));
                }
            }
            message.quote = Some(schema::Quote::from_preview(author, id, preview_of(&source)));
        }
        if let Some(card) = self.preview_to_send(&text).await {
            message.previews = vec![schema::LinkPreview {
                url: card.url,
                title: card.title,
                description: card.description,
                image: None,
            }];
        }
        let id = self
            .send_with_pictures(target, message, files, text.clone())
            .await?;
        self.count_emoji(&text).await;
        Ok(id)
    }

    /// Sends `message`; with pictures inside its text they upload first, as a photo
    /// message's files do.
    async fn send_with_pictures(
        &self,
        target: impl Into<crate::SendTarget>,
        message: schema::Message,
        files: Vec<(Vec<u8>, songbird_app_core::attachments::FileMeta)>,
        preview: String,
    ) -> Result<[u8; 16], CoreError> {
        let target = target.into();
        let chat = target.chat();
        if files.is_empty() {
            return self.send(target, message, preview).await;
        }
        let s = self.session()?;
        let id = s
            .actor
            .with(move |m| {
                crate::stories::check_target(m, target)?;
                ensure_not_left(m, chat)?;
                Ok::<_, CoreError>(m.prepare_inline_text(target, message, files)?)
            })
            .await??;
        self.shared().views.touch();
        self.upload_and_send(vec![id])?;
        Ok(id)
    }

    /// A received text's pictures as they go again: the text with U+FFFC in each
    /// picture's place, and the pictures, read here or downloaded first.
    async fn pictures_of(
        &self,
        author: [u8; 16],
        id: [u8; 16],
        m: &schema::Message,
    ) -> Result<(String, Vec<songbird_app_core::inline::Picture>), CoreError> {
        let body = m.text.as_ref().map(|t| t.body.as_str()).unwrap_or_default();
        let mut files = Vec::with_capacity(m.inline_files.len());
        for i in 0..m.inline_files.len() {
            files.push(
                self.file(author, id, u32::try_from(i).unwrap_or(u32::MAX))
                    .await?,
            );
        }
        let mut text = String::with_capacity(body.len());
        let mut pictures = Vec::new();
        let mut at = 0;
        for p in songbird_app_core::inline::places(&m.inline_images) {
            let (Some(before), Some(words), Some(bytes)) = (
                body.get(at..p.start),
                body.get(p.start..p.start + p.len),
                usize::try_from(p.file).ok().and_then(|f| files.get(f)),
            ) else {
                return Err(CoreError::Invalid("that message can't be forwarded"));
            };
            text.push_str(before);
            text.push(songbird_app_core::inline::PLACEHOLDER);
            pictures.push(songbird_app_core::inline::Picture {
                bytes: bytes.clone(),
                description: words.to_owned(),
            });
            at = p.start + p.len;
        }
        text.push_str(body.get(at..).unwrap_or_default());
        Ok((text, pictures))
    }

    /// Edits this account's text or media caption. Empty text removes a caption.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn edit(&self, chat: [u8; 16], id: [u8; 16], text: String) -> Result<(), CoreError> {
        if !text.is_empty() {
            check_text(&text)?;
        }
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.edit(&chat, &id, &text).await }))
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Deletes this account's message `id` in `chat` for everyone.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn delete_for_everyone(&self, chat: [u8; 16], id: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.delete_for_everyone(&chat, &id).await }))
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Deletes someone else's message `id` (by `author`) in group `gid` for everyone, as a
    /// moderator or above. Every member checks the sender's role as it arrives.
    ///
    /// # Errors
    /// [`CoreError::Refused`] when this account's role doesn't allow it; [`CoreError`].
    pub async fn delete_member_message(
        &self,
        gid: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        let allowed = s.actor.with(move |m| m.may_delete_others(&gid)).await??;
        if !allowed {
            return Err(CoreError::Refused(
                "Only admins and moderators can delete other people's messages.".into(),
            ));
        }
        s.actor
            .run(move |m| {
                Box::pin(async move { m.delete_member_message(&gid, &author, &id).await })
            })
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Deletes a message from this device only.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn delete_for_me(&self, author: [u8; 16], id: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| m.delete_for_me(&author, &id))
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Reacts to a message with `emoji` (empty: takes the reaction back).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn react(
        &self,
        chat: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
        emoji: String,
    ) -> Result<(), CoreError> {
        if emoji.len() > 32 {
            return Err(CoreError::Invalid("that isn't one emoji"));
        }
        let s = self.session()?;
        s.actor
            .run({
                let emoji = emoji.clone();
                move |m| Box::pin(async move { m.react(&chat, &author, &id, &emoji).await })
            })
            .await??;
        self.shared().views.touch();
        self.count_emoji(&emoji).await;
        Ok(())
    }

    /// Tells `chat`'s other side this account started or stopped typing, when typing
    /// indicators are on: a 1:1 chat's devices, or a group's members (not a channel's
    /// followers).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn typing(&self, chat: [u8; 16], started: bool) -> Result<(), CoreError> {
        if !self.shared().views.settings.get().typing_indicators {
            return Ok(());
        }
        let s = self.session()?;
        Ok(s.actor
            .run(move |m| {
                Box::pin(async move {
                    if m.is_group(&chat) {
                        if matches!(m.group_kind(&chat), Ok((true, _, _))) {
                            return Ok(());
                        }
                        return m.group_typing(&chat, started).await;
                    }
                    m.typing(&chat, started).await
                })
            })
            .await??)
    }

    /// Keep local playback and tell the author when receipts are allowed.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn mark_played(&self, author: [u8; 16], id: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.mark_played(&author, &id).await }))
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Claim a decoded view-once message before showing it. A failure must prevent presentation.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn consume_view_once(&self, author: [u8; 16], id: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| m.consume_view_once(&author, &id))
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Sends a poll.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a poll the screens refuse.
    pub async fn send_poll(
        &self,
        target: impl Into<crate::SendTarget>,
        question: String,
        options: Vec<String>,
        multiple: bool,
        correct_option: Option<u32>,
    ) -> Result<[u8; 16], CoreError> {
        let target = target.into();
        let chat = target.chat();
        let question = question.trim().to_owned();
        // Never shift a quiz key by silently dropping a blank choice.
        if let Some(index) = correct_option
            && (multiple
                || options.iter().any(|o| o.trim().is_empty())
                || !usize::try_from(index).is_ok_and(|i| i < options.len()))
        {
            return Err(CoreError::Invalid("choose one correct answer"));
        }
        let options: Vec<String> = options
            .into_iter()
            .map(|o| o.trim().to_owned())
            .filter(|o| !o.is_empty())
            .collect();
        if question.is_empty()
            || question.chars().count() > MAX_QUESTION_CHARS
            || question.len() > 512
        {
            return Err(CoreError::Invalid(
                "a poll needs a question of up to 255 characters",
            ));
        }
        if options.len() < 2 || options.len() > MAX_OPTIONS || options.iter().any(|o| o.len() > 256)
        {
            return Err(CoreError::Invalid("a poll has 2 to 12 options"));
        }
        let mut seen = HashSet::new();
        if !options.iter().all(|o| seen.insert(o.to_lowercase())) {
            return Err(CoreError::Invalid("a poll's options are all different"));
        }
        let s = self.session()?;
        let id = s
            .actor
            .run(move |m| {
                Box::pin(async move {
                    crate::stories::check_target(m, target)?;
                    ensure_not_left(m, chat)?;
                    Ok::<_, CoreError>(
                        Box::pin(m.send_poll(
                            target,
                            &question,
                            &options,
                            multiple,
                            correct_option,
                        ))
                        .await?,
                    )
                })
            })
            .await??;
        self.shared().views.touch();
        Ok(id)
    }

    /// Votes in a poll (no options: takes the vote back).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn vote(
        &self,
        chat: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
        options: Vec<u32>,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.vote(&chat, &author, &id, &options).await }))
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Closes this account's poll: the votes are final.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn close_poll(&self, chat: [u8; 16], id: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.close_poll(&chat, &id).await }))
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Pins a message in the chat for `duration_s` (0: until unpinned), or unpins it.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn pin(
        &self,
        chat: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
        duration_s: u32,
        unpin: bool,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| {
                Box::pin(async move { m.pin(&chat, &author, &id, duration_s, unpin).await })
            })
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Sets the chat's disappearing-messages timer (0: off; else a day, a week or 4 weeks).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for another length.
    pub async fn set_timer(&self, chat: [u8; 16], secs: u32) -> Result<(), CoreError> {
        // `of_secs` snaps timers set elsewhere; one set here is exactly one of the choices.
        if secs != 0
            && crate::settings::Disappear::of_secs(secs).map(crate::settings::Disappear::secs)
                != Some(secs)
        {
            return Err(CoreError::Invalid(
                "messages disappear after a day, a week or 4 weeks",
            ));
        }
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.set_timer(&chat, secs).await }))
            .await??;
        // "You set messages to disappear …".
        s.actor
            .with(move |m| {
                let me = m.local().account;
                crate::security::keep_timer(m, &chat, &me, secs)
            })
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Shares a place: its name ("Cafe Central", or a pinned point's street address) and its
    /// address (a found place's street and town; empty when the name says it all).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for coordinates that aren't on Earth.
    pub async fn send_location(
        &self,
        chat: impl Into<crate::SendTarget>,
        lat: f64,
        lon: f64,
        name: String,
        address: String,
    ) -> Result<[u8; 16], CoreError> {
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            return Err(CoreError::Invalid("that place isn't on the map"));
        }
        let pin = schema::LocationPin {
            latitude_e7: e7(lat),
            longitude_e7: e7(lon),
            name: name.trim().chars().take(200).collect(),
            address: address.trim().chars().take(500).collect(),
            ..Default::default()
        };
        let message = schema::Message {
            location: Some(pin),
            ..Default::default()
        };
        self.send(chat, message, "Location".into()).await
    }

    /// Shares a contact (a Songbird account, with the name and username to show).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] without a name.
    pub async fn send_contact(
        &self,
        chat: impl Into<crate::SendTarget>,
        account: Option<[u8; 16]>,
        name: String,
        username: String,
    ) -> Result<[u8; 16], CoreError> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(CoreError::Invalid("a contact needs a name"));
        }
        let preview = format!("Contact: {name}");
        let message = schema::Message {
            contacts: vec![schema::ContactCard {
                name,
                account: account.map(|a| a.to_vec()).unwrap_or_default(),
                username: username.trim().trim_start_matches('@').to_owned(),
                ..Default::default()
            }],
            ..Default::default()
        };
        self.send(chat, message, preview).await
    }

    /// Answers an event for everyone in the chat; the last answer counts.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] when the message isn't an event of `chat`; [`CoreError`].
    pub async fn rsvp(
        &self,
        chat: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
        answer: Rsvp,
    ) -> Result<(), CoreError> {
        use songbird_content::schema::rsvp::Answer;
        let answer = match answer {
            Rsvp::Going => Answer::Going,
            Rsvp::Maybe => Answer::Maybe,
            Rsvp::Declined => Answer::Declined,
        };
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.rsvp(&chat, &author, &id, answer).await }))
            .await?
            .map_err(|e| match e {
                songbird_app_core::Error::Malformed => {
                    CoreError::Invalid("that isn't an event here")
                }
                e => e.into(),
            })?;
        self.shared().views.touch();
        Ok(())
    }

    /// Shares an event.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] without a title, or ending before it starts.
    pub async fn send_event(
        &self,
        chat: impl Into<crate::SendTarget>,
        title: String,
        description: String,
        start_ms: u64,
        end_ms: u64,
        place: String,
    ) -> Result<[u8; 16], CoreError> {
        let title = title.trim().to_owned();
        if title.is_empty() || title.chars().count() > 200 {
            return Err(CoreError::Invalid(
                "an event needs a title of up to 200 characters",
            ));
        }
        if end_ms != 0 && end_ms < start_ms {
            return Err(CoreError::Invalid("an event can't end before it starts"));
        }
        let preview = format!("Event: {title}");
        let place = place.trim().to_owned();
        let message = schema::Message {
            event: Some(schema::EventCreate {
                title,
                description: description.trim().chars().take(2000).collect(),
                start_ms,
                end_ms,
                location: (!place.is_empty()).then(|| schema::LocationPin {
                    name: place,
                    ..Default::default()
                }),
            }),
            ..Default::default()
        };
        self.send(chat, message, preview).await
    }

    /// Forwards a message to each of `to` (at most 5 chats, as WhatsApp): its text, place,
    /// contact, poll or event, marked forwarded. Files go with the media service's
    /// [`Self::forward_files`].
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn forward(
        &self,
        author: [u8; 16],
        id: [u8; 16],
        to: Vec<[u8; 16]>,
    ) -> Result<Vec<[u8; 16]>, CoreError> {
        if to.is_empty() || to.len() > 5 {
            return Err(CoreError::Invalid("forward to 1 to 5 chats"));
        }
        let s = self.session()?;
        let row = s
            .actor
            .with(move |m| m.store.message(&author, &id))
            .await??
            .ok_or(CoreError::Invalid("that message is gone"))?;
        let original = message_in(&row.content);
        // A text with pictures goes as a text, its pictures uploaded again; a sticker
        // made on a device goes as one.
        let inline = original
            .as_ref()
            .is_some_and(|m| !m.inline_images.is_empty());
        let own = original
            .as_ref()
            .and_then(|m| m.sticker.as_ref())
            .filter(|s| s.pack_id == songbird_app_core::inline::OWN_PACK_ID && s.data.is_some());
        if let Some(sticker) = own {
            let bytes = self.file(author, id, 0).await?;
            let sound = if sticker.sound.is_some() {
                self.message_sticker_sound(author, id).await.ok()
            } else {
                None
            };
            let mut ids = Vec::with_capacity(to.len());
            for chat in to {
                ids.push(
                    self.send_made_sticker(
                        chat,
                        bytes.clone(),
                        sticker.description.clone(),
                        sticker.emoji.clone(),
                        sound.clone(),
                    )
                    .await?,
                );
            }
            return Ok(ids);
        }
        if !inline && !attachments_of(&row.content).is_empty() {
            return self.forward_files(author, id, to).await;
        }
        let mut message = original.ok_or(CoreError::Invalid("that message can't be forwarded"))?;
        if message.view_once {
            return Err(CoreError::Invalid("a view once message can't be forwarded"));
        }
        // A request asks this chat, and a live location moves only in its own.
        if message.location_request.is_some() {
            return Err(CoreError::Invalid("a location request can't be forwarded"));
        }
        if let Some(l) = &mut message.location {
            if l.live_s > 0 {
                return Err(CoreError::Invalid("a live location can't be forwarded"));
            }
            l.answers = None;
        }
        let mut files = Vec::new();
        if inline {
            let (text, pictures) = self.pictures_of(author, id, &message).await?;
            let (composed, f) = songbird_app_core::inline::compose(&text, &pictures)
                .map_err(|_| CoreError::Invalid("that message can't be forwarded"))?;
            message.text = composed.text;
            message.inline_images = composed.inline_images;
            message.inline_files = Vec::new();
            files = f;
        }
        message.quote = None;
        message.story_id.clear();
        message.album = None;
        message.forward_count = message.forward_count.saturating_add(1);
        let preview = preview_of(&row);
        let mut ids = Vec::with_capacity(to.len());
        for chat in to {
            ids.push(
                self.send_with_pictures(chat, message.clone(), files.clone(), preview.clone())
                    .await?,
            );
        }
        Ok(ids)
    }

    /// Stars or unstars a message.
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn set_starred(
        &self,
        chat: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
        starred: bool,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        let mut all = stars(&s.records, &chat);
        all.retain(|x| *x != (author, id));
        if starred {
            all.push((author, id));
        }
        let value = (!all.is_empty()).then(|| {
            serde_json::to_string(
                &all.iter()
                    .map(|(a, i)| format!("{}:{}", wire::hex(a), wire::hex(i)))
                    .collect::<Vec<_>>(),
            )
            .unwrap_or_default()
        });
        s.records.put(&chat_record(&chat, "stars"), value);
        self.shared().views.touch();
        Ok(())
    }

    /// Every starred message, newest first.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn starred(&self) -> Result<Vec<MessageItem>, CoreError> {
        let s = self.session()?;
        let chats: Vec<[u8; 16]> = self.chats().get().into_iter().map(|c| c.id).collect();
        let wanted: Vec<([u8; 16], [u8; 16])> =
            chats.iter().flat_map(|c| stars(&s.records, c)).collect();
        let set: HashSet<_> = wanted.iter().copied().collect();
        let mut out = s
            .actor
            .with(move |m| {
                let mut rows = Vec::new();
                for (a, i) in wanted {
                    if let Some(r) = m.store.message(&a, &i)? {
                        rows.push(r);
                    }
                }
                items(m, rows, &set)
            })
            .await??;
        out.sort_by_key(|m| std::cmp::Reverse(m.sent_ms));
        Ok(out)
    }

    /// The chat's pinned messages still pinned now, the one pinned longest first (the
    /// pinned banner and list).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn pinned(&self, chat: [u8; 16]) -> Result<Vec<MessageItem>, CoreError> {
        let s = self.session()?;
        let set: HashSet<_> = stars(&s.records, &chat).into_iter().collect();
        Ok(s.actor
            .with(move |m| {
                let mut rows = Vec::new();
                for (author, id, _) in m.pins(&chat)? {
                    if let Some(r) = m.store.message(&author, &id)? {
                        rows.push(r);
                    }
                }
                items(m, rows, &set)
            })
            .await??)
    }

    /// Nudges `account` (their device buzzes), unless nudges are off for this account or for
    /// their chat. The answer is how many of their devices got it.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] when nudges are off.
    pub async fn nudge(&self, account: [u8; 16]) -> Result<u32, CoreError> {
        let s = self.session()?;
        if !nudges_on(&self.shared().views, &s.records, &account) {
            return Err(CoreError::Invalid("nudges are off"));
        }
        // A supervised child's "nudges off".
        if s.actor
            .with(|m| crate::supervision::nudges_off(&m.store))
            .await?
        {
            return Err(CoreError::Invalid("Nudges are off by your parent's rules."));
        }
        let n = s
            .actor
            .run(move |m| Box::pin(async move { m.nudge(&account).await }))
            .await??;
        // "You sent a nudge" in the chat, once some device of theirs got it.
        if n > 0 {
            let _ = s
                .actor
                .with(move |m| crate::security::keep_nudge(m, &account, true))
                .await;
            self.shared().views.touch();
        }
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    /// The people this account turned nudges off for (their direct chats), in the chat
    /// list's order.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn nudges_off(&self) -> Result<Vec<[u8; 16]>, CoreError> {
        let s = self.session()?;
        let direct = s
            .actor
            .with(|m| -> songbird_app_core::Result<Vec<[u8; 16]>> {
                Ok(m.store
                    .chats()?
                    .into_iter()
                    .filter(|r| !r.group)
                    .map(|r| r.id)
                    .collect())
            })
            .await??;
        Ok(direct
            .into_iter()
            .filter(|id| s.records.get(&chat_record(id, "nudges")).as_deref() == Some("off"))
            .collect())
    }

    /// Turns nudges in `chat` on or off (synced).
    ///
    /// # Errors
    /// [`CoreError`].
    pub fn set_chat_nudges(&self, chat: [u8; 16], on: bool) -> Result<(), CoreError> {
        let s = self.session()?;
        s.records.put(
            &chat_record(&chat, "nudges"),
            (!on).then(|| "off".to_owned()),
        );
        Ok(())
    }

    /// Who read or got a message of this account's, and when (groups: each member).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn receipts(
        &self,
        author: [u8; 16],
        id: [u8; 16],
    ) -> Result<Vec<songbird_app_core::store::ReceiptTimes>, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .with(move |m| {
                let mut times = m.store.receipt_times(&author, &id)?;
                for t in &mut times {
                    t.level = m.visible_status(t.level);
                    if t.level <= Status::Delivered {
                        t.read_ms = None;
                        t.played_ms = None;
                    }
                }
                Ok::<_, songbird_app_core::Error>(times)
            })
            .await??)
    }

    /// How one of this account's messages reached the server: sealed, or identified and why
    pub async fn sent_as(
        &self,
        author: [u8; 16],
        id: [u8; 16],
    ) -> Result<songbird_app_core::store::SentAs, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .with(move |m| m.store.sent_as(&author, &id))
            .await??)
    }
}

/// A message's key: (author, id).
type MessageKey = ([u8; 16], [u8; 16]);

/// A coordinate in the pin's fixed point (1e-7 degrees).
pub(crate) fn e7(deg: f64) -> i32 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::as_conversions,
        reason = "a float has no checked conversion; the range is clamped below"
    )]
    let v = (deg * 1e7).round() as i64;
    i32::try_from(v).unwrap_or(if v < 0 { i32::MIN } else { i32::MAX })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(content: Vec<u8>, text: &str) -> MessageRow {
        MessageRow {
            chat: [1; 16],
            author: [2; 16],
            id: [3; 16],
            sent_ms: 1,
            stored_ms: 1,
            text: text.into(),
            content,
            status: Status::Delivered,
            edit_revision: 0,
        }
    }

    fn content(m: schema::Message) -> Vec<u8> {
        Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: vec![3; 16],
            sent_at_ms: 1,
            body: Some(Body::Data(DataMessage {
                kind: Some(data_message::Kind::Message(m)),
                ..Default::default()
            })),
        }
        .encode_to_vec()
    }

    #[test]
    fn a_notice_says_when_a_message_answers_a_story() {
        let said = |story_id: Vec<u8>| {
            let m = schema::Message {
                text: Some(schema::Text {
                    body: "So good".into(),
                    spans: Vec::new(),
                }),
                story_id,
                ..Default::default()
            };
            notice(&row(content(m), "So good"))
        };
        assert_eq!(said(Vec::new()), "So good");
        assert_eq!(said(vec![7; 16]), "Replied to your story: So good");
    }

    #[test]
    fn media_caption_equal_to_its_label_is_still_a_caption() {
        for (mime, flags, label) in [
            ("image/jpeg", 0, "Photo"),
            ("image/gif", 4, "GIF"),
            ("video/mp4", 0, "Video"),
        ] {
            let post = schema::Message {
                attachments: vec![schema::AttachmentPointer {
                    content_type: mime.into(),
                    flags,
                    ..Default::default()
                }],
                ..Default::default()
            };
            let empty = row(content(post.clone()), label);
            assert_eq!(preview_of(&empty), label);
            let literal = row(
                content(schema::Message {
                    text: text_message(label).text,
                    ..post
                }),
                label,
            );
            assert_eq!(preview_of(&literal), format!("{label} · {label}"));
        }
    }

    #[test]
    fn bodies_decode_as_the_nsh_app_showed_them() {
        assert_eq!(body_of(&row(Vec::new(), ""), false), MessageBody::Deleted);
        let text = content(text_message("hello\nworld"));
        let b = body_of(&row(text, "hello\nworld"), false);
        assert_eq!(preview(&b), "hello");
        let contact = content(schema::Message {
            contacts: vec![schema::ContactCard {
                name: "Ana".into(),
                account: vec![9; 16],
                username: "ana".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        assert_eq!(
            body_of(&row(contact, "Contact: Ana"), false),
            MessageBody::Contact {
                name: "Ana".into(),
                account: Some([9; 16]),
                username: "ana".into()
            }
        );
        let place = content(schema::Message {
            location: Some(schema::LocationPin {
                latitude_e7: e7(44.4268),
                longitude_e7: e7(26.1025),
                ..Default::default()
            }),
            ..Default::default()
        });
        let b = body_of(&row(place, "Location"), false);
        assert_eq!(preview(&b), "Location · 44.42680, 26.10250");
        let event = content(schema::Message {
            event: Some(schema::EventCreate {
                title: "Dinner".into(),
                start_ms: 5,
                ..Default::default()
            }),
            ..Default::default()
        });
        assert_eq!(
            preview(&body_of(&row(event, "Event: Dinner"), false)),
            "Event: Dinner"
        );
    }

    #[test]
    fn per_chat_records_use_the_nsh_ids() {
        let chat = [0x12; 16];
        assert_eq!(
            chat_record(&chat, "stars"),
            format!("c/{:032x}/stars", 0x9212_1212_1212_1212_u64)
        );
    }
}
