//! Bounds and shapes after decoding (`proto/content.proto` writes each bound next to its field).
//!
//! Decoding is already bounded by the plaintext's size (checked first, [`crate::MAX_PADDED`]); these
//! checks keep every list, string and ID to what the specification allows, so app code never
//! meets a 10,000-option poll or a 3-byte account ID. Unknown enum values are accepted (a newer
//! writer may add one; apps show the unknown as plain), the "unspecified" zero is not.
//! Unknown `oneof` members (a newer writer's new kind) decode as `None` and are accepted: apps show
//! "update to see this" when `required_version` asks for it, and otherwise ignore them.

use crate::schema::{
    AttachmentPointer, CallEvent, CallLive, ChatRef, ContactCard, Content, DataMessage,
    EventCreate, GroupReceipt, GroupReceiptBatch, GroupUpdate, LinkPreview, LiveLocation,
    LocationPin, Message, MessageRef, PollClose, PollCreate, PollVote, Quote, ReceiptMessage,
    RequestResponse, SceneChange, SentTranscript, StickerRef, SyncMessage, Text, content::Body,
    data_message::Kind as DataKind, span, sync_message::Kind as SyncKind,
};
use crate::{Error, ID_LEN, KEY_LEN, MAX_CONTENT};

/// Longest text body.
pub const MAX_TEXT: usize = 32_768;
/// Longest attachment caption in UTF-8 bytes.
pub const MAX_CAPTION: usize = 4_096;
/// Longest quoted text.
pub const MAX_QUOTE_TEXT: usize = 2_048;
/// Most formatting spans and mentions in one text.
pub const MAX_SPANS: usize = 256;
/// Most items in one album.
pub const MAX_ALBUM: u32 = 100;
/// Most pictures inside one text.
pub const MAX_INLINE_IMAGES: usize = 64;
/// Most distinct pictures inside one text.
pub const MAX_INLINE_FILES: usize = 16;
/// The largest picture inside a text: a keyboard's Genmoji is a few tens of KiB.
pub const MAX_INLINE_FILE: u64 = 256 * 1024;
/// What a picture inside a text may be: every app draws these.
pub const INLINE_TYPES: [&str; 2] = ["image/png", "image/webp"];

/// Most attachments in one message.
pub const MAX_ATTACHMENTS: usize = 32;
/// Most poll options.
pub const MAX_POLL_OPTIONS: usize = 12;
/// Most entries in one receipt, read sync, starred sync or chat-state sync.
pub const MAX_BATCH: usize = 512;
/// Most group members a message names (vote heads, group updates).
pub const MAX_MEMBERS: usize = 1_024;
/// Most accounts of a broadcast list (the server's default limit, PROTOCOL §5.10).
pub const MAX_BROADCAST: usize = 256;
/// Most entries in a block list sync, per kind.
pub const MAX_BLOCKED: usize = 1_024;
/// Longest disappearing timer: 4 weeks.
pub const MAX_TIMER_S: u32 = 28 * 24 * 3600;
/// Shortest disappearing timer.
pub const MIN_TIMER_S: u32 = 5;
/// The pin durations: 24 hours, 7 days, 30 days.
pub const PIN_DURATIONS_S: [u32; 3] = [86_400, 604_800, 2_592_000];

type R = Result<(), Error>;

fn check(ok: bool, field: &'static str) -> R {
    if ok {
        Ok(())
    } else {
        Err(Error::Invalid(field))
    }
}

fn id(b: &[u8], field: &'static str) -> R {
    check(b.len() == ID_LEN, field)
}

fn opt_id(b: &[u8], field: &'static str) -> R {
    check(b.is_empty() || b.len() == ID_LEN, field)
}

fn len(s: &str, max: usize, field: &'static str) -> R {
    check(s.len() <= max, field)
}

fn nonempty(s: &str, max: usize, field: &'static str) -> R {
    check(!s.is_empty() && s.len() <= max, field)
}

fn ids(v: &[Vec<u8>], max: usize, field: &'static str) -> R {
    check(v.len() <= max && v.iter().all(|b| b.len() == ID_LEN), field)
}

fn some<'a, T>(v: Option<&'a T>, field: &'static str) -> Result<&'a T, Error> {
    v.ok_or(Error::Invalid(field))
}

/// A whole [`Content`].
///
/// # Errors
/// [`Error::Invalid`] naming the first field out of bounds.
pub fn content(c: &Content) -> R {
    check(c.version >= 1, "content.version")?;
    id(&c.message_id, "content.message_id")?;
    match &c.body {
        None => Ok(()),
        Some(Body::Data(d)) => data(d),
        Some(Body::Receipt(r)) => receipt(r),
        Some(Body::GroupReceipt(g)) => group_receipt(g),
        Some(Body::Story(s)) => story(s),
        Some(Body::StoryResponse(r)) => {
            id(&r.id, "story_response.id")?;
            check(
                if r.like.is_some() {
                    r.text.is_empty()
                } else {
                    !r.text.trim().is_empty() && r.text.len() <= 1024
                },
                "story_response.body",
            )
        }
        Some(Body::StoryView(id) | Body::StoryDelete(id)) => check(id.len() == 16, "story.id"),
        Some(Body::Typing(t)) => opt_id(&t.group_id, "typing.group_id"),
        Some(Body::Sync(s)) => sync(s),
        Some(Body::RequestResponse(r)) => request_response(r),
        Some(Body::Call(c)) => crate::call::validate(c),
        Some(Body::ProfileChanged(p)) => check(p.version > 0, "profile_changed.version"),
        Some(Body::Presence(p)) => {
            let state = crate::presence::State::try_from(p.state).ok();
            check(
                state.is_some_and(|s| s != crate::presence::State::Unspecified),
                "presence.state",
            )?;
            check(
                p.last_seen_ms == 0 || state == Some(crate::presence::State::Offline),
                "presence.last_seen_ms",
            )
        }
        Some(Body::Attention(a)) => check(
            a.kind == i32::from(crate::presence::AttentionKind::Nudge),
            "attention.kind",
        ),
    }
}

/// A message reference.
///
/// # Errors
/// [`Error::Invalid`].
pub fn message_ref(r: &MessageRef) -> R {
    id(&r.author, "ref.author")?;
    id(&r.message_id, "ref.message_id")
}

fn opt_ref(r: Option<&MessageRef>, field: &'static str) -> R {
    message_ref(some(r, field)?)
}

/// A chat: exactly one of an account or a group.
///
/// # Errors
/// [`Error::Invalid`].
pub fn chat_ref(c: &ChatRef) -> R {
    check(
        (c.account.len() == ID_LEN && c.group_id.is_empty())
            || (c.account.is_empty() && c.group_id.len() == ID_LEN),
        "chat",
    )
}

fn data(d: &DataMessage) -> R {
    opt_id(&d.group_id, "data.group_id")?;
    timer(d.expire_timer_s, "data.expire_timer_s")?;
    let Some(kind) = &d.kind else {
        return Ok(());
    };
    match kind {
        DataKind::Message(m) => {
            if !m.story_id.is_empty() {
                id(&m.story_id, "message.story_id")?;
                check(
                    d.group_id.is_empty() && m.quote.is_none() && m.forward_count == 0,
                    "message.story_reply",
                )?;
            }
            message(m)
        }
        DataKind::Reaction(r) => {
            opt_ref(r.target.as_ref(), "reaction.target")?;
            check(r.remove || !r.emoji.is_empty(), "reaction.emoji")?;
            len(&r.emoji, 32, "reaction.emoji")?;
            check(r.counter >= 1, "reaction.counter")?;
            reaction_picture(r)
        }
        DataKind::Edit(e) => {
            id(&e.target_message_id, "edit.target_message_id")?;
            text(some(e.text.as_ref(), "edit.text")?, MAX_TEXT)?;
            check(e.revision >= 1, "edit.revision")
        }
        DataKind::Delete(x) => opt_ref(x.target.as_ref(), "delete.target"),
        DataKind::PollVote(v) => poll_vote(v),
        DataKind::PollClose(c) => poll_close(c),
        DataKind::Rsvp(r) => {
            opt_ref(r.event.as_ref(), "rsvp.event")?;
            check(r.answer != 0, "rsvp.answer")?;
            check(r.counter >= 1, "rsvp.counter")
        }
        DataKind::Pin(p) => {
            opt_ref(p.target.as_ref(), "pin.target")?;
            check(
                if p.unpin {
                    p.duration_s == 0
                } else {
                    PIN_DURATIONS_S.contains(&p.duration_s)
                },
                "pin.duration_s",
            )
        }
        DataKind::TimerChange(t) => timer(t.expire_timer_s, "timer.expire_timer_s"),
        DataKind::SceneChange(c) => scene_change(c),
        DataKind::Nudge(_) | DataKind::ChatPolicy(_) => Ok(()),
        DataKind::LiveLocation(l) => live_location(l),
        DataKind::LocationDecline(d) => opt_ref(d.request.as_ref(), "location_decline.request"),
        DataKind::CallEvent(c) => call(c),
        DataKind::GroupUpdate(g) => group_update(g),
    }
}

fn scene_change(c: &SceneChange) -> R {
    if c.pack_id.is_empty() {
        let none = c.pack_key.is_empty()
            && c.object == 0
            && c.focus_x == 0
            && c.focus_y == 0
            && c.zoom == 0
            && c.strength == 0;
        return check(none, "scene_change.cleared");
    }
    check(c.pack_id.len() == ID_LEN, "scene_change.pack_id")?;
    check(c.pack_key.len() == KEY_LEN, "scene_change.pack_key")?;
    check(
        (1..=u32::try_from(crate::pack::MAX_ITEMS).unwrap_or(u32::MAX)).contains(&c.object),
        "scene_change.object",
    )?;
    check(c.focus_x <= 1000 && c.focus_y <= 1000, "scene_change.focus")?;
    check((100..=500).contains(&c.zoom), "scene_change.zoom")?;
    check(
        c.strength == 0 || (5..=100).contains(&c.strength),
        "scene_change.strength",
    )
}

fn timer(s: u32, field: &'static str) -> R {
    check(s == 0 || (MIN_TIMER_S..=MAX_TIMER_S).contains(&s), field)
}

/// [`message`], for the crate's tests.
#[cfg(test)]
pub(crate) fn message_for_tests(m: &Message) -> R {
    message(m)
}

fn message(m: &Message) -> R {
    let visible = m.text.as_ref().is_some_and(|t| !t.body.is_empty())
        || !m.attachments.is_empty()
        || !m.contacts.is_empty()
        || m.location.is_some()
        || m.sticker.is_some()
        || m.poll.is_some()
        || m.event.is_some()
        || m.location_request.is_some();
    check(visible, "message.empty")?;
    if m.location_request.is_some() {
        // A request is the whole message: nothing to quote, forward or open.
        check(
            m.text.is_none()
                && m.attachments.is_empty()
                && m.quote.is_none()
                && m.forward_count == 0
                && m.contacts.is_empty()
                && m.location.is_none()
                && m.sticker.is_none()
                && m.poll.is_none()
                && m.event.is_none()
                && !m.view_once
                && m.previews.is_empty()
                && m.album.is_none()
                && m.inline_images.is_empty()
                && m.inline_files.is_empty(),
            "message.location_request",
        )?;
    }
    if let Some(t) = &m.text {
        text(t, MAX_TEXT)?;
    }
    check(
        m.attachments.len() <= MAX_ATTACHMENTS,
        "message.attachments",
    )?;
    for a in &m.attachments {
        attachment(a)?;
    }
    if let Some(q) = &m.quote {
        quote(q)?;
    }
    check(m.contacts.len() <= 8, "message.contacts")?;
    for c in &m.contacts {
        contact(c)?;
    }
    if let Some(l) = &m.location {
        location(l)?;
    }
    if let Some(s) = &m.sticker {
        sticker(s)?;
    }
    if let Some(p) = &m.poll {
        poll_create(p)?;
    }
    if let Some(e) = &m.event {
        event(e)?;
    }
    check(
        !m.view_once || !m.attachments.is_empty(),
        "message.view_once",
    )?;
    check(m.previews.len() <= 4, "message.previews")?;
    m.previews.iter().try_for_each(preview)?;
    if let Some(a) = &m.album {
        // An album item is a photo or video message, seen more than once.
        check(
            a.id.len() == 16
                && (2..=MAX_ALBUM).contains(&a.count)
                && a.index < a.count
                && !m.attachments.is_empty()
                && !m.view_once,
            "message.album",
        )?;
    }
    inline_images(m)
}

/// Pictures inside the text: only in a text with no attachment or sticker, each over
/// its own stretch of the body (in order, never overlapping), every picture used, each a small
/// PNG or WebP.
fn inline_images(m: &Message) -> R {
    if m.inline_images.is_empty() && m.inline_files.is_empty() {
        return Ok(());
    }
    let body = m.text.as_ref().map_or("", |t| t.body.as_str());
    check(
        !m.inline_images.is_empty()
            && !body.is_empty()
            && m.attachments.is_empty()
            && m.sticker.is_none()
            && !m.view_once,
        "message.inline_images",
    )?;
    check(
        m.inline_images.len() <= MAX_INLINE_IMAGES,
        "message.inline_images",
    )?;
    check(
        !m.inline_files.is_empty() && m.inline_files.len() <= MAX_INLINE_FILES,
        "message.inline_files",
    )?;
    let mut used = [false; MAX_INLINE_FILES];
    let mut after = 0usize;
    for i in &m.inline_images {
        let start = usize::try_from(i.start).map_err(|_| Error::Invalid("inline_image.start"))?;
        let length =
            usize::try_from(i.length).map_err(|_| Error::Invalid("inline_image.length"))?;
        let end = start
            .checked_add(length)
            .ok_or(Error::Invalid("inline_image.length"))?;
        check(
            length >= 1
                && start >= after
                && end <= body.len()
                && body.is_char_boundary(start)
                && body.is_char_boundary(end),
            "inline_image.range",
        )?;
        after = end;
        let file = usize::try_from(i.file).map_err(|_| Error::Invalid("inline_image.file"))?;
        check(file < m.inline_files.len(), "inline_image.file")?;
        if let Some(u) = used.get_mut(file) {
            *u = true;
        }
    }
    check(
        used.iter().take(m.inline_files.len()).all(|u| *u),
        "message.inline_files",
    )?;
    for f in &m.inline_files {
        attachment(f)?;
        check(
            (1..=MAX_INLINE_FILE).contains(&f.size)
                && INLINE_TYPES.contains(&f.content_type.as_str()),
            "inline_file",
        )?;
    }
    Ok(())
}

/// A text with its spans: offsets in UTF-8 bytes, on character boundaries, within the body.
///
/// # Errors
/// [`Error::Invalid`].
pub fn text(t: &Text, max: usize) -> R {
    len(&t.body, max, "text.body")?;
    check(t.spans.len() <= MAX_SPANS, "text.spans")?;
    for s in &t.spans {
        let start = usize::try_from(s.start).map_err(|_| Error::Invalid("span.start"))?;
        let length = usize::try_from(s.length).map_err(|_| Error::Invalid("span.length"))?;
        let end = start
            .checked_add(length)
            .ok_or(Error::Invalid("span.length"))?;
        check(
            length >= 1
                && end <= t.body.len()
                && t.body.is_char_boundary(start)
                && t.body.is_char_boundary(end),
            "span.range",
        )?;
        match &s.kind {
            None => return Err(Error::Invalid("span.kind")),
            Some(span::Kind::Style(st)) => check(*st != 0, "span.style")?,
            Some(span::Kind::Mention(a)) => id(a, "span.mention")?,
        }
    }
    Ok(())
}

fn quote(q: &Quote) -> R {
    opt_ref(q.target.as_ref(), "quote.target")?;
    if let Some(t) = &q.text {
        text(t, MAX_QUOTE_TEXT)?;
    }
    len(&q.attachment_type, 128, "quote.attachment_type")?;
    q.thumbnail.as_ref().map_or(Ok(()), attachment)
}

/// An attachment pointer.
///
/// # Errors
/// [`Error::Invalid`].
/// The largest emoticon a reaction carries, in bytes.
pub const MAX_REACTION_PICTURE: u64 = 64 * 1024;

/// A reaction's emoticon: a small PNG or WebP with its hash, named by a shortcode, never
/// with `remove`.
fn reaction_picture(r: &super::schema::Reaction) -> R {
    let Some(p) = &r.picture else {
        return check(r.picture_sha256.is_empty(), "reaction.picture_sha256");
    };
    check(!r.remove, "reaction.picture")?;
    attachment(p)?;
    check(
        matches!(p.content_type.as_str(), "image/png" | "image/webp"),
        "reaction.picture.content_type",
    )?;
    check(
        p.size >= 1 && p.size <= MAX_REACTION_PICTURE,
        "reaction.picture.size",
    )?;
    check(p.width <= 512 && p.height <= 512, "reaction.picture.size")?;
    check(r.picture_sha256.len() == 32, "reaction.picture_sha256")?;
    let name = r.emoji.strip_prefix(':').and_then(|n| n.strip_suffix(':'));
    check(
        name.is_some_and(|n| {
            (2..=30).contains(&n.len())
                && n.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-+".contains(&b))
        }),
        "reaction.emoji",
    )
}

pub fn attachment(a: &AttachmentPointer) -> R {
    check(a.object_id.len() == KEY_LEN, "attachment.object_id")?;
    check(a.key.len() == 2 * KEY_LEN, "attachment.key")?;
    check(a.digest.len() == KEY_LEN, "attachment.digest")?;
    len(&a.content_type, 128, "attachment.content_type")?;
    len(&a.file_name, 256, "attachment.file_name")?;
    len(&a.blurhash, 128, "attachment.blurhash")?;
    check(a.waveform.len() <= 256, "attachment.waveform")?;
    len(&a.caption, MAX_CAPTION, "attachment.caption")
}

/// Checks a Story before sending and after opening.
///
/// # Errors
/// Invalid text, style or media.
pub fn story(s: &crate::schema::Story) -> R {
    check(s.palette < 12 && s.font < 4, "story.style")?;
    len(&s.text, 1024, "story.text")?;
    check(
        !s.text.trim().is_empty() || s.media.is_some(),
        "story.empty",
    )?;
    if let Some(media) = &s.media {
        attachment(media)?;
        check(
            matches!(
                media.content_type.as_str(),
                "image/jpeg" | "video/mp4" | "audio/mp4" | "audio/mpeg" | "audio/ogg"
            ) && (1..=16_777_216).contains(&media.size)
                && media.duration_ms <= 60_000,
            "story.media",
        )?;
    }
    Ok(())
}

fn contact(c: &ContactCard) -> R {
    len(&c.name, 256, "contact.name")?;
    opt_id(&c.account, "contact.account")?;
    len(&c.username, 64, "contact.username")?;
    check(
        c.phones.len() <= 8 && c.phones.iter().all(|p| p.len() <= 64),
        "contact.phones",
    )?;
    check(
        c.emails.len() <= 8 && c.emails.iter().all(|e| e.len() <= 256),
        "contact.emails",
    )?;
    len(&c.organization, 256, "contact.organization")?;
    c.avatar.as_ref().map_or(Ok(()), attachment)
}

/// How long a live location may be shared: 15 minutes, an hour, 8 hours.
pub const LIVE_DURATIONS_S: [u32; 3] = [900, 3_600, 28_800];
/// The least precise accuracy carried, metres.
pub const MAX_ACCURACY_M: u32 = 100_000;
/// How long a location request can be answered, from when it was sent.
pub const LOCATION_REQUEST_WINDOW_MS: u64 = 24 * 60 * 60 * 1000;

fn location(l: &LocationPin) -> R {
    check(
        l.latitude_e7.unsigned_abs() <= 900_000_000
            && l.longitude_e7.unsigned_abs() <= 1_800_000_000,
        "location.coordinates",
    )?;
    check(
        l.live_s == 0 || LIVE_DURATIONS_S.contains(&l.live_s),
        "location.live_s",
    )?;
    check(l.accuracy_m <= MAX_ACCURACY_M, "location.accuracy_m")?;
    if let Some(r) = &l.answers {
        message_ref(r)?;
    }
    len(&l.name, 256, "location.name")?;
    len(&l.address, 1_024, "location.address")
}

fn live_location(l: &LiveLocation) -> R {
    id(&l.target_message_id, "live_location.target_message_id")?;
    check(
        l.latitude_e7.unsigned_abs() <= 900_000_000
            && l.longitude_e7.unsigned_abs() <= 1_800_000_000,
        "live_location.coordinates",
    )?;
    check(l.accuracy_m <= MAX_ACCURACY_M, "live_location.accuracy_m")?;
    check(l.counter >= 1, "live_location.counter")
}

fn sticker(s: &StickerRef) -> R {
    id(&s.pack_id, "sticker.pack_id")?;
    check(s.pack_key.len() == KEY_LEN, "sticker.pack_key")?;
    len(&s.emoji, 32, "sticker.emoji")?;
    len(&s.description, 256, "sticker.description")?;
    s.data.as_ref().map_or(Ok(()), attachment)?;
    if let Some(sound) = &s.sound {
        check(
            s.data.is_some() && sound.content_type.starts_with("audio/"),
            "sticker.sound",
        )?;
        attachment(sound)?;
    }
    Ok(())
}

fn preview(p: &LinkPreview) -> R {
    nonempty(&p.url, 2_048, "preview.url")?;
    len(&p.title, 512, "preview.title")?;
    len(&p.description, 2_048, "preview.description")?;
    p.image.as_ref().map_or(Ok(()), attachment)
}

fn poll_create(p: &PollCreate) -> R {
    nonempty(&p.question, 512, "poll.question")?;
    check(
        (2..=MAX_POLL_OPTIONS).contains(&p.options.len())
            && p.options.iter().all(|o| !o.is_empty() && o.len() <= 256),
        "poll.options",
    )?;
    check(
        p.correct_option.is_none_or(|index| {
            !p.multiple_choice && usize::try_from(index).is_ok_and(|i| i < p.options.len())
        }),
        "poll.correct_option",
    )
}

fn poll_vote(v: &PollVote) -> R {
    opt_ref(v.poll.as_ref(), "vote.poll")?;
    check(v.counter >= 1, "vote.counter")?;
    check(v.options.len() <= MAX_POLL_OPTIONS, "vote.options")?;
    let mut seen = 0u32;
    for o in &v.options {
        // Indices below 12 fit the bit set; a repeat is refused.
        let bit = 1u32
            .checked_shl(*o)
            .filter(|_| usize::try_from(*o).is_ok_and(|i| i < MAX_POLL_OPTIONS));
        let Some(bit) = bit else {
            return Err(Error::Invalid("vote.options"));
        };
        check(seen & bit == 0, "vote.options")?;
        seen |= bit;
    }
    Ok(())
}

fn poll_close(c: &PollClose) -> R {
    opt_ref(c.poll.as_ref(), "close.poll")?;
    check(c.heads.len() <= MAX_MEMBERS, "close.heads")?;
    let mut voters: Vec<&[u8]> = Vec::with_capacity(c.heads.len());
    for h in &c.heads {
        id(&h.voter, "close.voter")?;
        check(h.counter >= 1, "close.counter")?;
        voters.push(&h.voter);
    }
    voters.sort_unstable();
    check(
        voters.windows(2).all(|w| w.first() != w.get(1)),
        "close.voter",
    )
}

fn event(e: &EventCreate) -> R {
    nonempty(&e.title, 512, "event.title")?;
    len(&e.description, 4_096, "event.description")?;
    check(e.end_ms == 0 || e.end_ms >= e.start_ms, "event.end_ms")?;
    check(
        e.location.as_ref().is_none_or(|l| l.answers.is_none()),
        "event.location.answers",
    )?;
    e.location.as_ref().map_or(Ok(()), location)
}

fn call(c: &CallEvent) -> R {
    id(&c.call_id, "call.call_id")?;
    check(c.kind != 0, "call.kind")?;
    check(c.outcome != 0, "call.outcome")?;
    opt_id(&c.peer, "call.peer")?;
    opt_id(&c.group_id, "call.group_id")
}

fn group_update(g: &GroupUpdate) -> R {
    check(g.kind != 0, "group_update.kind")?;
    id(&g.actor, "group_update.actor")?;
    ids(&g.subjects, MAX_MEMBERS, "group_update.subjects")?;
    len(&g.value, 4_096, "group_update.value")?;
    check(
        g.log_key.is_empty() || g.log_key.len() == 32,
        "group_update.log_key",
    )
}

fn receipt(r: &ReceiptMessage) -> R {
    check(r.kind != 0, "receipt.kind")?;
    opt_id(&r.group_id, "receipt.group_id")?;
    ids(&r.message_ids, MAX_BATCH, "receipt.message_ids")?;
    opt_id(&r.up_to, "receipt.up_to")?;
    check(
        !r.message_ids.is_empty() || !r.up_to.is_empty(),
        "receipt.empty",
    )
}

/// The most parts a [`GroupReceipt`] has: one per device of each author answered.
pub const MAX_RECEIPT_PARTS: usize = 256;
/// The most bytes one part's sealed batch has (3 receipts of [`MAX_BATCH`] ids, and the tag).
pub const MAX_SEALED_RECEIPTS: usize = 32 << 10;

fn group_receipt(g: &GroupReceipt) -> R {
    id(&g.group_id, "group_receipt.group_id")?;
    check(g.ephemeral.len() == 32, "group_receipt.ephemeral")?;
    check(
        !g.parts.is_empty() && g.parts.len() <= MAX_RECEIPT_PARTS,
        "group_receipt.parts",
    )?;
    g.parts.iter().try_for_each(|p| {
        id(&p.device, "group_receipt.device")?;
        check(
            p.sealed.len() > 16 && p.sealed.len() <= MAX_SEALED_RECEIPTS,
            "group_receipt.sealed",
        )
    })
}

/// What one part of a [`GroupReceipt`] opens to.
///
/// # Errors
/// [`Error::Invalid`] naming the first field out of bounds.
pub fn group_receipt_batch(b: &GroupReceiptBatch) -> R {
    check(
        !b.receipts.is_empty() && b.receipts.len() <= 3,
        "group_receipt_batch.receipts",
    )?;
    b.receipts.iter().try_for_each(|r| {
        receipt(r)?;
        check(r.group_id.is_empty(), "group_receipt_batch.group_id")
    })
}

fn request_response(r: &RequestResponse) -> R {
    check(r.action != 0, "request_response.action")?;
    chat_ref(some(r.chat.as_ref(), "request_response.chat")?)
}

fn sync(s: &SyncMessage) -> R {
    let Some(kind) = &s.kind else {
        return Ok(());
    };
    match kind {
        SyncKind::Sent(t) => sent(t),
        SyncKind::Read(r) | SyncKind::Viewed(r) => {
            check(r.marks.len() <= MAX_BATCH, "read.marks")?;
            r.marks
                .iter()
                .try_for_each(|m| opt_ref(m.message.as_ref(), "read.message"))
        }
        SyncKind::Starred(s) => {
            check(
                s.added.len() <= MAX_BATCH && s.removed.len() <= MAX_BATCH,
                "starred",
            )?;
            s.added.iter().chain(&s.removed).try_for_each(message_ref)
        }
        SyncKind::ChatState(c) => {
            check(c.chats.len() <= MAX_BATCH, "chat_state.chats")?;
            c.chats
                .iter()
                .try_for_each(|c| chat_ref(some(c.chat.as_ref(), "chat_state.chat")?))
        }
        SyncKind::Settings(s) => s
            .default_expire_timer_s
            .map_or(Ok(()), |t| timer(t, "settings.default_expire_timer_s")),
        SyncKind::Blocked(b) => {
            ids(&b.accounts, MAX_BLOCKED, "blocked.accounts")?;
            ids(&b.group_ids, MAX_BLOCKED, "blocked.group_ids")
        }
        SyncKind::CallHistory(h) => {
            check(h.calls.len() <= 256, "call_history.calls")?;
            ids(&h.removed, 256, "call_history.removed")?;
            h.calls.iter().try_for_each(|c| {
                call(c)?;
                check(
                    c.peer.is_empty() != c.group_id.is_empty(),
                    "call_history.calls.chat",
                )
            })
        }
        SyncKind::RequestResponse(r) => request_response(r),
        SyncKind::Storage(st) => check(st.key.is_empty() || st.key.len() == KEY_LEN, "storage.key"),
        SyncKind::CallLive(l) => call_live(l),
        SyncKind::DeviceName(n) => {
            check(!n.name.trim().is_empty(), "device_name.name")?;
            len(&n.name, MAX_DEVICE_NAME, "device_name.name")
        }
        SyncKind::OwnStory(u) => {
            id(&u.id, "own_story.id")?;
            check(u.sent_at_ms > 0, "own_story.sent")?;
            if u.deleted {
                return check(
                    u.post.is_none() && u.audience.is_empty() && u.repliers.is_empty(),
                    "own_story.delete",
                );
            }
            check((1..=64).contains(&u.audience.len()), "own_story.audience")?;
            for (i, peer) in u.audience.iter().enumerate() {
                id(peer, "own_story.peer")?;
                check(
                    !u.audience.iter().take(i).any(|p| p == peer),
                    "own_story.duplicate",
                )?;
            }
            let post = some(u.post.as_ref(), "own_story.post")?;
            check(
                u.repliers.len() <= u.audience.len()
                    && (post.allow_replies || u.repliers.is_empty()),
                "own_story.grants",
            )?;
            for (i, p) in u.repliers.iter().enumerate() {
                check(
                    u.audience.contains(p) && !u.repliers.iter().take(i).any(|q| q == p),
                    "own_story.replier",
                )?;
            }
            story(post)
        }
        SyncKind::History(h) => {
            check(h.device.len() == 16, "history.device")?;
            check(h.secret.len() == KEY_LEN, "history.secret")?;
            attachment(some(h.archive.as_ref(), "history.archive")?)
        }
    }
}

/// Longest device name a call note carries.
pub const MAX_DEVICE_NAME: usize = 64;

/// A call going on on another of this account's devices: while live, exactly one of a
/// 1:1 call (its peer and secret), a group call or a call link's grant.
fn call_live(l: &CallLive) -> R {
    id(&l.call_id, "call_live.call_id")?;
    len(&l.device_name, MAX_DEVICE_NAME, "call_live.device_name")?;
    opt_id(&l.move_to, "call_live.move_to")?;
    opt_id(&l.peer, "call_live.peer")?;
    opt_id(&l.group_id, "call_live.group_id")?;
    check(
        l.call_secret.is_empty() || l.call_secret.len() == KEY_LEN,
        "call_live.call_secret",
    )?;
    if let Some(g) = &l.link {
        check(g.root.len() == KEY_LEN, "call_live.link.root")?;
        check(
            g.admin.is_empty() || g.admin.len() == KEY_LEN,
            "call_live.link.admin",
        )?;
        len(&g.name, crate::call::MAX_NAME, "call_live.link.name")?;
    }
    if l.ended {
        return check(l.move_to.is_empty(), "call_live.move_to");
    }
    check(l.media != 0, "call_live.media")?;
    let one_to_one = !l.peer.is_empty() && !l.call_secret.is_empty();
    let group = !l.group_id.is_empty();
    let link = l.link.is_some();
    check(
        [one_to_one, group, link].iter().filter(|k| **k).count() == 1
            && (one_to_one || (l.peer.is_empty() && l.call_secret.is_empty())),
        "call_live.kind",
    )
}

/// A sent transcript carries one chat message, never another sync message (so nesting stops at
/// one level).
fn sent(t: &SentTranscript) -> R {
    match &t.chat {
        Some(c) => {
            chat_ref(c)?;
            check(t.broadcast_to.is_empty(), "sent.broadcast_to")?;
        }
        None => check(!t.broadcast_to.is_empty(), "sent.chat")?,
    }
    ids(&t.broadcast_to, MAX_BROADCAST, "sent.broadcast_to")?;
    check(
        t.franking_key.is_empty() || t.franking_key.len() == KEY_LEN,
        "sent.franking_key",
    )?;
    check(t.content.len() <= MAX_CONTENT, "sent.content")?;
    let inner = <Content as prost::Message>::decode(t.content.as_slice())
        .map_err(|_| Error::Invalid("sent.content"))?;
    check(matches!(inner.body, Some(Body::Data(_))), "sent.content")?;
    content(&inner)
}

#[cfg(test)]
mod quiz_tests {
    use super::{PollCreate, poll_create};

    #[test]
    fn quiz_has_one_in_range_answer() {
        let mut p = PollCreate {
            question: "Two plus two?".into(),
            options: vec!["Three".into(), "Four".into()],
            ..Default::default()
        };
        for answer in [None, Some(0), Some(1), Some(2), Some(u32::MAX)] {
            p.correct_option = answer;
            p.multiple_choice = false;
            assert_eq!(poll_create(&p).is_ok(), answer.is_none_or(|i| i < 2));
            p.multiple_choice = true;
            assert_eq!(poll_create(&p).is_ok(), answer.is_none());
        }
    }
}
