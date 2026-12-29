//! The chat list's data, as plain Rust (NSH's `chats/model.rs` over the core's `ChatItem`):
//! which chats a view shows and in what order, what a row says, and the folding search uses.
//! Nothing here draws, so it is tested directly.

use songbird_session::{ChatItem, ChatKind, SavedContact, Status};

/// The most "Needs a reply" shows until "Show all".
pub const MAX_NEEDS: usize = 5;
/// The most pinned people above the list (two rows of four); further pins stay in the list.
pub const MAX_GRID: usize = 8;
/// The most message hits search shows.
pub const MAX_MESSAGE_HITS: u32 = 50;
/// Characters of context kept before a match in a message.
const CONTEXT: usize = 24;

/// Which chats the list shows: All, one of the views the list's menu offers, or one of the
/// person's own lists. Unread is not a view but a toggle over any of them.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Filter {
    /// Every chat of the inbox.
    #[default]
    All,
    /// The favourites.
    Favourites,
    /// Groups (announcement groups included).
    Groups,
    /// Channels.
    Channels,
    /// One of the person's lists ("Family", "Work").
    List(String),
}

impl Filter {
    /// The view's name.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Filter::All => "All".into(),
            Filter::Favourites => "Favourites".into(),
            Filter::Groups => "Groups".into(),
            Filter::Channels => "Channels".into(),
            Filter::List(name) => name.clone(),
        }
    }

    /// One of the views the list's menu offers: the capsule shows it only while it is chosen.
    #[must_use]
    pub fn is_from_menu(&self) -> bool {
        matches!(self, Filter::Favourites | Filter::Groups | Filter::Channels)
    }

    /// Whether `chat` belongs in this view.
    #[must_use]
    pub fn admits(&self, chat: &ChatItem) -> bool {
        match self {
            Filter::All => true,
            Filter::Favourites => chat.state.favourite,
            Filter::Groups => matches!(chat.kind, ChatKind::Group | ChatKind::Announcement),
            Filter::Channels => chat.kind == ChatKind::Channel,
            Filter::List(name) => chat.state.lists.iter().any(|l| l == name),
        }
    }

    /// The empty state's title and sentence for this view, with the Unread toggle on or off.
    #[must_use]
    pub fn empty_copy(&self, unread: bool) -> (String, String) {
        if unread {
            return match self {
                Filter::All => (
                    "You're all caught up".into(),
                    "Chats with new messages show here.".into(),
                ),
                other => (
                    format!("Nothing unread in {}", other.label()),
                    "Turn off Unread to see every chat here.".into(),
                ),
            };
        }
        match self {
            Filter::All => (
                "No chats yet".into(),
                "Start a chat with someone in your contacts, or invite a friend to Songbird."
                    .into(),
            ),
            Filter::Favourites => (
                "No favourites yet".into(),
                "Add a chat to favourites from its menu to find it here quickly.".into(),
            ),
            Filter::Groups => ("No groups yet".into(), "Groups you're in show here.".into()),
            Filter::Channels => (
                "No channels yet".into(),
                "Channels you follow show here.".into(),
            ),
            Filter::List(name) => (
                format!("No chats in {name}"),
                "Add chats to this list from a chat's menu.".into(),
            ),
        }
    }
}

/// Whether `chat` is in the Chats tab's list: not archived, not a request, not locked, not
/// blocked.
#[must_use]
pub fn in_inbox(chat: &ChatItem) -> bool {
    !chat.state.archived && !chat.request && !chat.locked && !chat.blocked
}

/// Whether `chat` is on the Archived page.
#[must_use]
pub fn in_archive(chat: &ChatItem) -> bool {
    chat.state.archived && !chat.request && !chat.locked
}

/// Unread at all: a count, or marked unread.
#[must_use]
pub fn is_unread(chat: &ChatItem) -> bool {
    chat.unread > 0 || chat.state.marked_unread
}

/// Unread and not muted: the title takes one weight step and the dot the accent.
#[must_use]
pub fn is_loud(chat: &ChatItem) -> bool {
    is_unread(chat) && !chat.muted
}

/// Waiting for the person ("Needs a reply"): someone else wrote last and it is unread in a
/// chat that isn't muted, or the person was mentioned and hasn't read it.
#[must_use]
pub fn needs_reply(chat: &ChatItem) -> bool {
    (!chat.last_mine && chat.unread > 0 && !chat.muted) || chat.mentions > 0
}

/// The last message the person sent didn't go out.
#[must_use]
pub fn failed(chat: &ChatItem) -> bool {
    chat.last_mine && chat.last_status == Some(Status::Failed)
}

/// What the second line of a row says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Preview {
    /// Nothing yet.
    #[default]
    None,
    /// Someone is typing.
    Typing,
    /// The person's unsent draft.
    Draft(String),
    /// The last message, after who sent it ("You: ", "Ana: ") where that is said.
    Message {
        /// "You: ", the sender's first name and a colon, or nothing.
        prefix: String,
        /// The message in one line.
        text: String,
    },
}

/// Who is typing in a group, in words, from their first names in the order they started:
/// "Ana is typing…", "Ana and Bo are typing…", "Ana, Bo and Cy are typing…", "Ana, Bo and 2
/// others are typing…". A direct chat says "typing…".
#[must_use]
pub fn typing_words(names: &[String]) -> String {
    let first = |n: &String| first_name(n);
    match names {
        [] => "typing…".to_owned(),
        [a] => format!("{} is typing…", first(a)),
        [a, b] => format!("{} and {} are typing…", first(a), first(b)),
        [a, b, c] => format!("{}, {} and {} are typing…", first(a), first(b), first(c)),
        [a, b, rest @ ..] => format!(
            "{}, {} and {} others are typing…",
            first(a),
            first(b),
            rest.len()
        ),
    }
}

/// The preview of `chat`: who is typing replaces it; a draft leads it, except in the open
/// chat (the draft is in the composer right there).
#[must_use]
pub fn preview(chat: &ChatItem, typing: bool, open: bool) -> Preview {
    if typing {
        return Preview::Typing;
    }
    if !chat.draft.is_empty() && !open {
        return Preview::Draft(chat.draft.clone());
    }
    if chat.preview.is_empty() {
        return Preview::None;
    }
    let prefix = if chat.kind == ChatKind::Direct {
        String::new()
    } else if chat.last_mine {
        "You: ".into()
    } else if chat.last_author.is_empty() {
        String::new()
    } else {
        format!("{}: ", chat.last_author)
    };
    Preview::Message {
        prefix,
        text: crate::chat::plain(&chat.preview),
    }
}

/// What a screen reader says for a chat's row, in reading order. `when` is the time label,
/// `presence` the word for the other person's presence, if they share it.
#[must_use]
pub fn spoken(chat: &ChatItem, shown: &Preview, when: &str, presence: Option<&str>) -> String {
    let mut parts = vec![if chat.title.trim().is_empty() {
        "Someone new".to_owned()
    } else {
        chat.title.clone()
    }];
    match chat.kind {
        ChatKind::Direct => {}
        ChatKind::Group => parts.push("group".into()),
        ChatKind::Announcement => parts.push("announcements".into()),
        ChatKind::Channel => parts.push("channel".into()),
    }
    if chat.verified {
        parts.push("verified".into());
    }
    if chat.locked {
        parts.push("locked".into());
    }
    if chat.state.pinned {
        parts.push("pinned".into());
    }
    if chat.muted {
        parts.push("muted".into());
    }
    if chat.unread > 0 {
        parts.push(if chat.unread == 1 {
            "1 unread message".into()
        } else {
            format!("{} unread messages", chat.unread)
        });
    } else if chat.state.marked_unread {
        parts.push("marked as unread".into());
    }
    if chat.mentions > 0 {
        parts.push("you were mentioned".into());
    }
    if let Some(presence) = presence {
        parts.push(presence.to_lowercase());
    }
    match shown {
        Preview::None if chat.last_ms == 0 => parts.push("no messages yet".into()),
        Preview::None => {}
        Preview::Typing => parts.push("typing".into()),
        Preview::Draft(draft) => parts.push(format!("draft: {draft}")),
        Preview::Message { prefix, text } => {
            if chat.last_voice {
                parts.push(format!("{prefix}voice message, {text}"));
            } else {
                parts.push(format!("{prefix}{text}"));
            }
        }
    }
    if failed(chat) && !matches!(shown, Preview::Typing | Preview::Draft(_)) {
        parts.push("not sent".into());
    }
    if !when.is_empty() {
        parts.push(when.to_owned());
    }
    if chat.timer_secs > 0 {
        parts.push("disappearing messages on".into());
    }
    parts.join(", ")
}

/// The Chats tab's list, split into its parts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inbox {
    /// Pinned people, in the core's order, as large avatars above the list.
    pub pinned: Vec<ChatItem>,
    /// "Needs a reply", newest first, cut at [`MAX_NEEDS`] unless all are shown.
    pub needs: Vec<ChatItem>,
    /// How many more need a reply than `needs` holds.
    pub more_needs: usize,
    /// Everything else, in the core's order (pinned first, then most recent).
    pub recent: Vec<ChatItem>,
}

impl Inbox {
    /// Nothing to show.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pinned.is_empty() && self.needs.is_empty() && self.recent.is_empty()
    }

    /// Every chat, in the order the list shows them.
    #[must_use]
    pub fn order(&self) -> Vec<[u8; 16]> {
        self.pinned
            .iter()
            .chain(&self.needs)
            .chain(&self.recent)
            .map(|c| c.id)
            .collect()
    }
}

/// Splits the core's `chats` (pinned first, then most recent) into the inbox's parts for the
/// view `filter`. `unread` keeps only unread chats; `triage` makes "Needs a reply" (a wide
/// window); `show_all` lifts its cut. The pinned grid shows in All with Unread off; elsewhere
/// a pinned chat is a row like the others.
#[must_use]
pub fn inbox(
    chats: &[ChatItem],
    filter: &Filter,
    unread: bool,
    triage: bool,
    show_all: bool,
) -> Inbox {
    let shown = chats
        .iter()
        .filter(|c| in_inbox(c) && filter.admits(c) && (!unread || is_unread(c)));
    let grid = *filter == Filter::All && !unread;
    let mut out = Inbox::default();
    for chat in shown {
        if grid && chat.state.pinned && out.pinned.len() < MAX_GRID {
            out.pinned.push(chat.clone());
        } else if triage && needs_reply(chat) {
            out.needs.push(chat.clone());
        } else {
            out.recent.push(chat.clone());
        }
    }
    out.needs.sort_by_key(|a| std::cmp::Reverse(a.last_ms));
    if !show_all && out.needs.len() > MAX_NEEDS {
        out.more_needs = out.needs.len() - MAX_NEEDS;
        out.needs.truncate(MAX_NEEDS);
    }
    out
}

/// The capsule's list names: the person's own order first, then any a chat names that the
/// order lacks (a list made on another device that hasn't synced its name yet).
#[must_use]
pub fn list_names(order: &[String], chats: &[ChatItem]) -> Vec<String> {
    let mut out: Vec<String> = order.to_vec();
    for chat in chats {
        for list in &chat.state.lists {
            if !out.contains(list) {
                out.push(list.clone());
            }
        }
    }
    out
}

/// How many chats are archived, and whether any of them is unread.
#[must_use]
pub fn archived(chats: &[ChatItem]) -> (usize, bool) {
    let inside = chats.iter().filter(|c| in_archive(c));
    inside.fold((0, false), |(n, unread), c| (n + 1, unread || is_unread(c)))
}

/// The first word of a name that has a letter or a digit ("🏡 Familia Pop" → "Familia"). An
/// @username, or the core's stand-in for someone with no name, stays whole: its first word alone
/// would make everyone "Songbird".
#[must_use]
pub fn first_name(name: &str) -> String {
    if name.starts_with('@') || name == songbird_session::NO_NAME {
        return name.to_owned();
    }
    name.split_whitespace()
        .find(|w| w.chars().any(char::is_alphanumeric))
        .map_or_else(|| name.to_owned(), str::to_owned)
}

/// A character as search compares it: lower case, Latin accents and Romanian comma-below
/// letters folded ("Ș" finds "s").
fn fold_char(c: char) -> char {
    let lower = c.to_lowercase().next().unwrap_or(c);
    match lower {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ă' | 'ā' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ę' | 'ě' | 'ē' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ș' | 'ş' | 'ś' | 'š' | 'ß' => 's',
        'ț' | 'ţ' | 'ť' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        'ł' => 'l',
        other => other,
    }
}

/// `s` folded, one char per char of `s` (so positions map back).
#[must_use]
pub fn fold(s: &str) -> Vec<char> {
    s.chars().map(fold_char).collect()
}

/// Where `needle` first occurs in `hay`, in chars.
#[must_use]
pub fn find(hay: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Whether `text` holds `query`, case and accents ignored.
#[must_use]
pub fn holds(text: &str, query: &[char]) -> bool {
    find(&fold(text), query).is_some()
}

/// The bytes of `text` that the first match of `query` covers, for highlighting; `None` when
/// it doesn't match.
#[must_use]
pub fn match_range(text: &str, query: &str) -> Option<std::ops::Range<usize>> {
    let q = fold(query.trim());
    let at = find(&fold(text), &q)?;
    let mut offsets = text.char_indices().map(|(i, _)| i).chain([text.len()]);
    let start = offsets.clone().nth(at)?;
    let end = offsets.nth(at + q.len())?;
    Some(start..end)
}

/// A message's text cut around the first match of `query`: a short lead-in (with "…" when
/// cut), then the match and what follows, and the bytes of the match in the cut text.
/// `None` when the text doesn't hold the query in the way the list folds it (the core's
/// index found it another way): the text is then shown from its start.
#[must_use]
pub fn snippet(text: &str, query: &str) -> (String, Option<std::ops::Range<usize>>) {
    let one_line: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let q = fold(query.trim());
    let Some(at) = find(&fold(&one_line), &q) else {
        return (one_line, None);
    };
    let chars: Vec<char> = one_line.chars().collect();
    let start = at.saturating_sub(CONTEXT);
    let mut out = String::new();
    if start > 0 {
        out.push('…');
        let lead: String = chars.get(start..at).unwrap_or_default().iter().collect();
        out.push_str(lead.trim_start());
    } else {
        out.extend(chars.get(..at).unwrap_or_default());
    }
    let from = out.len();
    out.extend(chars.get(at..at + q.len()).unwrap_or_default());
    let to = out.len();
    out.extend(chars.get(at + q.len()..).unwrap_or_default());
    (out, Some(from..to))
}

/// The chats search finds by title, most recent first: locked chats and requests stay out.
#[must_use]
pub fn search_chats(chats: &[ChatItem], query: &str) -> Vec<ChatItem> {
    let q = fold(query.trim());
    if q.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<ChatItem> = chats
        .iter()
        .filter(|c| !c.locked && !c.request && !c.blocked && holds(&c.title, &q))
        .cloned()
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.last_ms));
    out
}

/// The saved contacts matching `query` (name or username), A to Z; every contact when the
/// query is empty.
#[must_use]
pub fn contacts_az(contacts: &[SavedContact], query: &str) -> Vec<SavedContact> {
    let q = fold(query.trim().trim_start_matches('@'));
    let mut out: Vec<SavedContact> = contacts
        .iter()
        .filter(|c| q.is_empty() || holds(&c.name, &q) || holds(&c.username, &q))
        .cloned()
        .collect();
    out.sort_by_key(|c| fold(&c.name).into_iter().collect::<String>());
    out
}

/// Whether `text` is a pasted Songbird link (a call's, a group's or a person's), not a
/// username.
#[must_use]
pub fn is_link(text: &str) -> bool {
    let t = text.trim().to_lowercase();
    t.starts_with("https://") || t.starts_with("songbird.chat/") || t.starts_with("songbird://")
}

/// "1 chat", "3 chats": a count with its noun.
#[must_use]
pub fn counted(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

#[cfg(test)]
mod tests {
    use songbird_session::ChatState;

    use super::*;

    fn chat(n: u8, title: &str) -> ChatItem {
        ChatItem {
            id: [n; 16],
            kind: ChatKind::Direct,
            left_group: false,
            missed: false,
            title: title.into(),
            last_ms: u64::from(n) * 1000,
            preview: "Hello".into(),
            last_mine: false,
            last_status: None,
            unread: 0,
            request: false,
            blocked: false,
            state: ChatState::default(),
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
    fn the_inbox_leaves_out_archived_requests_locked_and_blocked() {
        let mut archived = chat(1, "Archived");
        archived.state.archived = true;
        let mut request = chat(2, "Request");
        request.request = true;
        let mut locked = chat(3, "Locked");
        locked.locked = true;
        let mut blocked = chat(4, "Blocked");
        blocked.blocked = true;
        let chats = vec![archived, request, locked, blocked, chat(5, "Mara")];
        let inbox = inbox(&chats, &Filter::All, false, true, false);
        assert_eq!(inbox.order(), vec![[5; 16]]);
        assert_eq!(super::archived(&chats), (1, false));
    }

    #[test]
    fn pinned_people_sit_above_and_only_in_all() {
        let mut pinned = chat(1, "Ana");
        pinned.state.pinned = true;
        pinned.state.favourite = true;
        let chats = vec![pinned, chat(2, "Mara")];
        let all = inbox(&chats, &Filter::All, false, false, false);
        assert_eq!(all.pinned.len(), 1);
        assert_eq!(all.recent.len(), 1);
        let favourites = inbox(&chats, &Filter::Favourites, false, false, false);
        assert!(favourites.pinned.is_empty());
        assert_eq!(favourites.order(), vec![[1; 16]]);
    }

    #[test]
    fn needs_a_reply_is_theirs_unread_and_loud_or_a_mention() {
        let mut theirs = chat(1, "Ana");
        theirs.unread = 2;
        let mut muted = chat(2, "Mara");
        muted.unread = 2;
        muted.muted = true;
        let mut mention = chat(3, "Group");
        mention.muted = true;
        mention.mentions = 1;
        let mut mine = chat(4, "Ion");
        mine.last_mine = true;
        assert!(needs_reply(&theirs));
        assert!(!needs_reply(&muted));
        assert!(needs_reply(&mention));
        assert!(!needs_reply(&mine));
        let chats = vec![theirs, muted, mention, mine];
        let wide = inbox(&chats, &Filter::All, false, true, false);
        assert_eq!(
            wide.needs.iter().map(|c| c.id[0]).collect::<Vec<_>>(),
            vec![3, 1]
        );
        let narrow = inbox(&chats, &Filter::All, false, false, false);
        assert!(narrow.needs.is_empty());
        assert_eq!(narrow.recent.len(), 4);
    }

    #[test]
    fn needs_a_reply_cuts_at_five_until_show_all() {
        let chats: Vec<ChatItem> = (1..=7)
            .map(|n| {
                let mut c = chat(n, "Someone");
                c.unread = 1;
                c
            })
            .collect();
        let cut = inbox(&chats, &Filter::All, false, true, false);
        assert_eq!((cut.needs.len(), cut.more_needs), (MAX_NEEDS, 2));
        let all = inbox(&chats, &Filter::All, false, true, true);
        assert_eq!((all.needs.len(), all.more_needs), (7, 0));
    }

    #[test]
    fn unread_keeps_only_unread_chats() {
        let mut marked = chat(1, "Ana");
        marked.state.marked_unread = true;
        let chats = vec![marked, chat(2, "Mara")];
        let inbox = inbox(&chats, &Filter::All, true, false, false);
        assert_eq!(inbox.order(), vec![[1; 16]]);
    }

    #[test]
    fn previews_say_who_typing_and_drafts() {
        let mut group = chat(1, "Familia");
        group.kind = ChatKind::Group;
        group.last_author = "Ana".into();
        assert_eq!(
            preview(&group, false, false),
            Preview::Message {
                prefix: "Ana: ".into(),
                text: "Hello".into()
            }
        );
        group.draft = "On my".into();
        assert_eq!(
            preview(&group, false, false),
            Preview::Draft("On my".into())
        );
        // The open chat's draft is in its composer.
        assert!(matches!(
            preview(&group, false, true),
            Preview::Message { .. }
        ));
        assert_eq!(preview(&group, true, false), Preview::Typing);
        let names = |n: &[&str]| n.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(typing_words(&[]), "typing…");
        assert_eq!(typing_words(&names(&["Ana Pop"])), "Ana is typing…");
        assert_eq!(
            typing_words(&names(&["Ana", "Bo"])),
            "Ana and Bo are typing…"
        );
        assert_eq!(
            typing_words(&names(&[songbird_session::NO_NAME, "@bo"])),
            "Songbird user and @bo are typing…"
        );
        assert_eq!(
            typing_words(&names(&["Ana", "Bo", "Cy"])),
            "Ana, Bo and Cy are typing…"
        );
        assert_eq!(
            typing_words(&names(&["Ana", "Bo", "Cy", "Di"])),
            "Ana, Bo and 2 others are typing…"
        );
        group.last_mine = true;
        group.draft.clear();
        assert_eq!(
            preview(&group, false, false),
            Preview::Message {
                prefix: "You: ".into(),
                text: "Hello".into()
            }
        );
    }

    #[test]
    fn a_row_is_spoken_whole() {
        let mut c = chat(1, "Mara Ionescu");
        c.unread = 3;
        c.verified = true;
        let shown = preview(&c, false, false);
        assert_eq!(
            spoken(&c, &shown, "18:02", Some("Online")),
            "Mara Ionescu, verified, 3 unread messages, online, Hello, 18:02"
        );
    }

    #[test]
    fn search_folds_case_and_accents() {
        let chats = vec![chat(1, "Ștefan Țurcanu"), chat(2, "Mara")];
        let found = search_chats(&chats, "stef");
        assert_eq!(found.len(), 1);
        assert_eq!(match_range("Ștefan Țurcanu", "TUR"), Some(8..12));
        assert_eq!(match_range("Mara", "x"), None);
    }

    #[test]
    fn a_snippet_keeps_a_short_lead_in() {
        let text = "We said we would meet at the station by the old clock tower at six";
        let (cut, range) = snippet(text, "clock");
        assert!(cut.starts_with('…'));
        let range = range.expect("the match");
        assert_eq!(&cut[range], "clock");
        let (whole, none) = snippet("Nothing here", "zebra");
        assert_eq!((whole.as_str(), none), ("Nothing here", None));
    }

    #[test]
    fn links_are_not_usernames() {
        assert!(is_link("https://songbird.chat/g#abc"));
        assert!(is_link("songbird.chat/u#abc"));
        assert!(!is_link("ana.pop"));
    }

    #[test]
    fn list_names_keep_the_persons_order() {
        let mut c = chat(1, "Ana");
        c.state.lists = vec!["Club".into(), "Work".into()];
        let names = list_names(&["Family".into(), "Work".into()], &[c]);
        assert_eq!(names, vec!["Family", "Work", "Club"]);
    }

    #[test]
    fn first_names_skip_emoji_words() {
        assert_eq!(first_name("🏡 Familia Pop"), "Familia");
        assert_eq!(first_name("Ana"), "Ana");
    }
}
