//! What a conversation's list holds, in order: the top (the encryption note, or older messages
//! on their way), time labels, the group's changes, notices, the chat's calls, the unread
//! divider, the messages in their runs, and who is typing. Each row has a key, so a change to the conversation moves
//! only the rows that changed and the list keeps its place.

use songbird_session::{CallRecord, Change, ChatNotice, ChatNoticeKind, MessageItem, Status};

use crate::design::time::day_of;

/// A message's name: its author and its id.
pub(super) type Name = ([u8; 16], [u8; 16]);

/// The name of `message`.
pub(super) fn name(message: &MessageItem) -> Name {
    (message.author, message.id)
}

/// A pause this long between two messages gets a time label.
const PAUSE_MS: u64 = 60 * 60 * 1000;
/// Messages of one author this close together are one run.
const RUN_MS: u64 = 10 * 60 * 1000;

/// What tells one row from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Key {
    Top,
    Time(u64),
    Change(u64, usize),
    Notice(u64, u8),
    Call([u8; 16]),
    Unread,
    Message(Name),
    Typing,
}

/// A message in its run.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Line {
    /// The message.
    pub(super) item: MessageItem,
    /// Its place among the conversation's messages, from 0.
    pub(super) index: usize,
    /// It starts a run (the sender's name goes over it in a group).
    pub(super) first: bool,
    /// It ends a run (the sender's avatar goes beside it in a group).
    pub(super) last: bool,
    /// Its status line shows: this account's latest message, or one that wasn't sent.
    pub(super) receipt: bool,
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "nearly every row is a message: a box would cost an allocation a row and save nothing"
)]
pub(super) enum Row {
    /// The top of what is loaded.
    Top,
    /// A time label; with the day where a day starts.
    Time { at: u64, day: bool },
    /// A line of the group's change log.
    Change(String),
    /// A notice the core keeps with the conversation.
    Notice(ChatNotice),
    /// A call of this chat, from the call history.
    Call(CallRecord),
    /// "Unread messages", over the first one.
    Unread,
    /// A message.
    Message(Line),
    /// Someone is typing.
    Typing,
}

fn notice_tag(kind: &ChatNoticeKind) -> u8 {
    match kind {
        ChatNoticeKind::NewDevices { .. } => 0,
        ChatNoticeKind::KeyLogMismatch => 1,
        ChatNoticeKind::NudgeSent => 2,
        ChatNoticeKind::NudgeReceived => 3,
        ChatNoticeKind::TimerChanged { .. } => 4,
        ChatNoticeKind::SealedRefused => 5,
        ChatNoticeKind::SceneChanged { .. } => 6,
        ChatNoticeKind::Missed { .. } => 7,
    }
}

/// What a conversation is made of when its rows are laid out.
pub(super) struct Parts<'a> {
    pub(super) messages: &'a [MessageItem],
    pub(super) notices: &'a [ChatNotice],
    pub(super) changes: &'a [Change],
    /// This chat's calls from the call history, in any order.
    pub(super) calls: &'a [CallRecord],
    /// The first unread message, where the divider goes.
    pub(super) unread: Option<Name>,
    /// Everything from the chat's start is loaded: notices and changes older than the first
    /// message show too.
    pub(super) whole: bool,
    /// Someone is typing.
    pub(super) typing: bool,
}

/// The rows of a conversation, with their keys.
pub(super) fn build(parts: &Parts<'_>) -> (Vec<Key>, Vec<Row>) {
    enum Entry<'a> {
        Message(usize, &'a MessageItem),
        Notice(&'a ChatNotice),
        Change(usize, &'a Change),
        Call(&'a CallRecord),
    }
    let floor = if parts.whole {
        0
    } else {
        parts.messages.first().map_or(u64::MAX, |m| m.sent_ms)
    };
    let mut entries: Vec<(u64, u8, Entry<'_>)> = parts
        .messages
        .iter()
        .enumerate()
        // An album's later items are drawn inside its first item's grid.
        .filter(|(_, m)| !crate::rich::hidden(m))
        .map(|(i, m)| (m.sent_ms, 0, Entry::Message(i, m)))
        .collect();
    entries.extend(
        parts
            .notices
            .iter()
            .filter(|n| n.at_ms >= floor || parts.messages.is_empty())
            .map(|n| (n.at_ms, 2, Entry::Notice(n))),
    );
    entries.extend(
        parts
            .changes
            .iter()
            .enumerate()
            .filter(|(_, c)| c.at_ms >= floor || parts.messages.is_empty())
            .map(|(i, c)| (c.at_ms, 1, Entry::Change(i, c))),
    );
    entries.extend(
        parts
            .calls
            .iter()
            .filter(|c| c.at_ms >= floor || parts.messages.is_empty())
            .map(|c| (c.at_ms, 3, Entry::Call(c))),
    );
    // Messages keep the order the core gave them; the rest slots in by time.
    entries.sort_by_key(|(at, rank, _)| (*at, *rank));

    let last_mine = parts.messages.iter().rposition(|m| m.mine);
    let mut keys = vec![Key::Top];
    let mut rows = vec![Row::Top];
    // The last thing laid out: the time of the last message, and the run it leaves open.
    let mut last_at: Option<u64> = None;
    let mut open_run: Option<(usize, [u8; 16], u64)> = None;
    let close = |rows: &mut Vec<Row>, open: &mut Option<(usize, [u8; 16], u64)>| {
        if let Some((row, _, _)) = open.take()
            && let Some(Row::Message(line)) = rows.get_mut(row)
        {
            line.last = true;
        }
    };
    // A time label before what is laid out at `at`: where a day starts, or after a pause.
    let label = |keys: &mut Vec<Key>,
                 rows: &mut Vec<Row>,
                 open: &mut Option<(usize, [u8; 16], u64)>,
                 last_at: Option<u64>,
                 at: u64| {
        let day = last_at.is_none_or(|before| day_of(before) != day_of(at));
        if day || last_at.is_some_and(|before| at.saturating_sub(before) >= PAUSE_MS) {
            close(rows, open);
            keys.push(Key::Time(at));
            rows.push(Row::Time { at, day });
        }
    };
    for (at, _, entry) in entries {
        match entry {
            Entry::Message(index, message) => {
                label(&mut keys, &mut rows, &mut open_run, last_at, at);
                if parts.unread == Some(name(message)) {
                    close(&mut rows, &mut open_run);
                    keys.push(Key::Unread);
                    rows.push(Row::Unread);
                }
                let continues = open_run.is_some_and(|(_, author, before)| {
                    author == message.author && at.saturating_sub(before) < RUN_MS
                });
                if !continues {
                    close(&mut rows, &mut open_run);
                }
                keys.push(Key::Message(name(message)));
                rows.push(Row::Message(Line {
                    item: message.clone(),
                    index,
                    first: !continues,
                    last: false,
                    receipt: message.mine
                        && (last_mine == Some(index) || message.status == Status::Failed),
                }));
                open_run = Some((rows.len() - 1, message.author, at));
                last_at = Some(at);
            }
            Entry::Notice(notice) => {
                close(&mut rows, &mut open_run);
                keys.push(Key::Notice(notice.at_ms, notice_tag(&notice.kind)));
                rows.push(Row::Notice(notice.clone()));
            }
            Entry::Change(index, change) => {
                close(&mut rows, &mut open_run);
                keys.push(Key::Change(change.at_ms, index));
                rows.push(Row::Change(change.text.clone()));
            }
            Entry::Call(call) => {
                // A call card has no clock of its own: the time labels say when, as for a
                // message.
                label(&mut keys, &mut rows, &mut open_run, last_at, at);
                close(&mut rows, &mut open_run);
                keys.push(Key::Call(call.id));
                rows.push(Row::Call(call.clone()));
                last_at = Some(at);
            }
        }
    }
    close(&mut rows, &mut open_run);
    if parts.typing {
        keys.push(Key::Typing);
        rows.push(Row::Typing);
    }
    (keys, rows)
}

/// How a list of rows with `old` keys becomes one with `new` keys: the range of old rows to
/// replace and how many new rows take its place. What comes before and after is unchanged.
pub(super) fn splice(old: &[Key], new: &[Key]) -> (std::ops::Range<usize>, usize) {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(old.len().min(new.len()) - head)
        .take_while(|(a, b)| a == b)
        .count();
    (head..old.len() - tail, new.len() - head - tail)
}

#[cfg(test)]
mod tests {
    use songbird_session::MessageBody;

    use super::*;
    use crate::design::time::now_ms;

    fn message(id: u8, author: u8, mine: bool, at: u64) -> MessageItem {
        MessageItem {
            chat: [9; 16],
            author: [author; 16],
            id: [id; 16],
            mine,
            sent_ms: at,
            stored_ms: at,
            status: Status::Sent,
            body: MessageBody::Text {
                pack: None,
                text: "hi".to_owned(),
                link: None,
                pictures: Vec::new(),
            },
            reply_to: None,
            reactions: Vec::new(),
            reacted: Vec::new(),
            starred: false,
            pinned: false,
            forwarded: false,
            downloaded: true,
            removed: false,
            edited: false,
            album: None,
            files: 0,
        }
    }

    fn rows_of(messages: &[MessageItem]) -> (Vec<Key>, Vec<Row>) {
        build(&Parts {
            messages,
            notices: &[],
            changes: &[],
            calls: &[],
            unread: None,
            whole: true,
            typing: false,
        })
    }

    #[test]
    fn one_author_close_together_is_one_run() {
        let now = now_ms();
        let messages = vec![
            message(1, 1, false, now),
            message(2, 1, false, now + 1_000),
            message(3, 2, true, now + 2_000),
            message(4, 1, false, now + 3_000),
        ];
        let (keys, rows) = rows_of(&messages);
        assert_eq!(keys.len(), 6);
        let lines: Vec<(bool, bool, bool)> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Message(l) => Some((l.first, l.last, l.receipt)),
                _ => None,
            })
            .collect();
        assert_eq!(
            lines,
            vec![
                (true, false, false),
                (false, true, false),
                (true, true, true),
                (true, true, false)
            ]
        );
        assert!(matches!(rows.get(1), Some(Row::Time { day: true, .. })));
    }

    #[test]
    fn a_long_pause_gets_a_time_label_and_ends_the_run() {
        // Midday today (UTC), so the pause never crosses midnight into a day label.
        let now = now_ms() / 86_400_000 * 86_400_000 + 12 * 3_600_000;
        let messages = vec![
            message(1, 1, false, now),
            message(2, 1, false, now + PAUSE_MS),
        ];
        let (_, rows) = rows_of(&messages);
        assert!(matches!(rows.get(3), Some(Row::Time { day: false, .. })));
        assert!(matches!(rows.get(2), Some(Row::Message(l)) if l.last));
    }

    #[test]
    fn a_call_sits_among_the_messages_by_time_and_ends_the_run() {
        use songbird_session::{CallDirection, CallRecord};
        let now = now_ms();
        let messages = vec![message(1, 1, false, now), message(2, 1, false, now + 2_000)];
        let call = CallRecord {
            id: [5; 16],
            chat: [9; 16],
            group: false,
            video: true,
            direction: CallDirection::Missed,
            at_ms: now + 1_000,
            secs: 0,
            elsewhere: None,
        };
        let (keys, rows) = build(&Parts {
            messages: &messages,
            notices: &[],
            changes: &[],
            calls: std::slice::from_ref(&call),
            unread: None,
            whole: true,
            typing: false,
        });
        assert_eq!(keys.get(3), Some(&Key::Call([5; 16])));
        assert!(matches!(rows.get(2), Some(Row::Message(l)) if l.last));
        assert!(matches!(rows.get(4), Some(Row::Message(l)) if l.first));
        // A call older than what is loaded waits until its messages are.
        let (keys, _) = build(&Parts {
            messages: &messages[1..],
            notices: &[],
            changes: &[],
            calls: std::slice::from_ref(&call),
            unread: None,
            whole: false,
            typing: false,
        });
        assert!(!keys.contains(&Key::Call([5; 16])));
    }

    #[test]
    fn a_new_message_replaces_nothing_before_it() {
        let now = now_ms();
        let mut messages = vec![message(1, 1, false, now), message(2, 1, false, now + 1_000)];
        let (old, _) = rows_of(&messages);
        messages.push(message(3, 1, false, now + 2_000));
        let (new, _) = rows_of(&messages);
        assert_eq!(splice(&old, &new), (old.len()..old.len(), 1));
        // Older messages put in front leave the rest where it was.
        let older = [vec![message(7, 2, false, now - 5_000)], messages.clone()].concat();
        let (newer, _) = rows_of(&older);
        let (range, count) = splice(&new, &newer);
        assert_eq!(count - range.len(), 1);
        assert!(range.end <= 2);
    }
}
