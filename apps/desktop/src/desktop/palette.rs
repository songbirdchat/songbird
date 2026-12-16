//! The ⌘K palette (DT-9, NSH's `jump.rs`): one field that finds a chat, a person, a settings
//! page or an action, with the keyboard all the way: type, ↑ and ↓ to move, ↩ to open, esc to
//! close. What is searched is read from the core when the palette opens.

use std::collections::HashMap;
use std::ops::Range;
use std::time::Duration;

use gpui_kit::base::input::{Escape, IndentInline, MoveDown, MoveUp, OutdentInline};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, AnyWindowHandle, App, AppContext as _, Context,
    Entity, FocusHandle, FontWeight, Global, HighlightStyle, Pixels, Point, Role, ScrollHandle,
    SharedString, StyledText, Subscription, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{ChatItem, ChatKind, CoreError, Found, SavedContact};

use super::announce;
use super::keys::{self, Command};
use crate::core::model::{model, run, send};
use crate::design::avatar::{hue, initials};
use crate::design::parts::Spoken as _;
use crate::design::{
    Icon, Look, avatar, c, hairline, icon, key_caps, key_label, look, pane, shadow, toast,
};
use crate::shell::nav;
use crate::you::Setting;

// ---- what is searched -----------------------------------------------------------------

/// What opening a row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Opens the chat.
    Chat([u8; 16]),
    /// Opens the direct chat with the person of this username.
    Person(String),
    /// Runs a command of the shortcuts.
    Run(Command),
    /// Opens New space.
    NewSpace,
    /// Opens Find channels.
    FindChannels,
    /// Marks every chat read.
    MarkAllRead,
    /// Opens a settings page.
    Setting(Setting),
    /// Opens the Desktop settings page.
    Desktop,
    /// Opens Subscription.
    Subscription,
    /// Opens Invite a friend.
    Invite,
    /// Opens Help and feedback.
    Help,
    /// Opens Chat backup.
    Backup,
    /// Carries on here the call going on on another of this account's devices (D-0319).
    SwitchCall,
    /// Opens the call's "Move to…".
    MoveCall,
}

/// Which section a row belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A chat.
    Chat,
    /// A saved contact with no chat yet.
    Person,
    /// An action or a settings page.
    Action,
}

/// What a row shows before its title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lead {
    /// The picture of a chat or a person.
    Picture([u8; 16]),
    /// Initials on a tint: a person this device has no account id for yet.
    Initials,
    /// A glyph.
    Glyph(Icon),
}

/// One thing the palette can open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What it is called.
    pub title: String,
    /// Other words it is found by: a username, an action's keywords.
    pub words: String,
    /// What shows at the row's end: "Chat", "Person", a shortcut.
    pub hint: String,
    /// What shows before the title.
    pub lead: Lead,
    /// Its section.
    pub kind: Kind,
    /// What opening it does.
    pub target: Target,
}

fn action(title: &str, words: &str, glyph: Icon, target: Target) -> Entry {
    let hint = match &target {
        Target::Run(command) => keys::key_of(*command).map(key_label).unwrap_or_default(),
        _ => String::new(),
    };
    Entry {
        title: title.to_owned(),
        words: words.to_owned(),
        hint,
        lead: Lead::Glyph(glyph),
        kind: Kind::Action,
        target,
    }
}

/// The settings pages that go by their own name; the others are "Settings: {title}".
const BARE: [Setting; 7] = [
    Setting::Contacts,
    Setting::LinkedDevices,
    Setting::BroadcastLists,
    Setting::Starred,
    Setting::WhatsApp,
    Setting::WhatSongbirdSees,
    Setting::Server,
];

/// Every action, in NSH's order: the commands, then the settings pages.
#[must_use]
pub fn actions() -> Vec<Entry> {
    let mut out = vec![
        action(
            "New chat",
            "message start conversation contact compose write",
            Icon::Compose,
            Target::Run(Command::NewChat),
        ),
        action(
            "New group",
            "create members people",
            Icon::Users,
            Target::Run(Command::NewGroup),
        ),
        action(
            "New space",
            "create community communities groups",
            Icon::Spaces,
            Target::NewSpace,
        ),
        action(
            "Find channels",
            "follow directory browse news",
            Icon::Megaphone,
            Target::FindChannels,
        ),
        action(
            "Mark all as read",
            "unread clear seen",
            Icon::Check,
            Target::MarkAllRead,
        ),
        action(
            "Go to Chats",
            "inbox list",
            Icon::Chats,
            Target::Run(Command::Chats),
        ),
        action(
            "Go to Calls",
            "history phone video",
            Icon::Calls,
            Target::Run(Command::Calls),
        ),
        action(
            "Go to Spaces",
            "communities groups channels",
            Icon::Spaces,
            Target::Run(Command::Spaces),
        ),
        action(
            "Go to You",
            "profile settings me",
            Icon::You,
            Target::Run(Command::You),
        ),
        action(
            "Keyboard shortcuts",
            "keys help cheat sheet",
            Icon::Keyboard,
            Target::Run(Command::Shortcuts),
        ),
    ];
    for setting in Setting::ALL {
        let (title, words) = crate::you::describe(setting);
        let title = if BARE.contains(&setting) {
            title.to_owned()
        } else {
            format!("Settings: {title}")
        };
        out.push(action(
            &title,
            &format!("settings {words}"),
            Icon::Settings,
            Target::Setting(setting),
        ));
    }
    out.extend([
        action(
            "Settings: Desktop",
            "settings login startup menu bar tray keyboard",
            Icon::Laptop,
            Target::Desktop,
        ),
        action(
            "Subscription",
            "settings plan plus family billing",
            Icon::Sparkles,
            Target::Subscription,
        ),
        action(
            "Invite a friend",
            "settings invite code share",
            Icon::Gift,
            Target::Invite,
        ),
        action(
            "Help and feedback",
            "settings support ticket status articles",
            Icon::HelpCircle,
            Target::Help,
        ),
        action(
            "Chat backup",
            "settings backup restore transfer",
            Icon::Cloud,
            Target::Backup,
        ),
    ]);
    out
}

/// What the palette offers about calls just now: "Switch call here" while a call goes on on
/// another of this account's devices, "Move call to…" while one is connected here.
fn call_entries(
    elsewhere: Option<&songbird_session::LiveElsewhere>,
    connected: bool,
) -> Vec<Entry> {
    let mut out = Vec::new();
    if let Some(live) = elsewhere.filter(|_| !connected) {
        let title = if live.device_name.is_empty() {
            "Switch call here".to_owned()
        } else {
            format!("Switch call here from {}", live.device_name)
        };
        out.push(action(
            &title,
            "call move continue handoff device phone transfer pick up",
            Icon::Phone,
            Target::SwitchCall,
        ));
    }
    if connected {
        out.push(action(
            "Move call to another device",
            "call switch continue handoff device phone transfer",
            Icon::Forward,
            Target::MoveCall,
        ));
    }
    out
}

/// The actions offered before anything is typed.
fn suggested(entry: &Entry) -> bool {
    matches!(
        entry.target,
        Target::SwitchCall
            | Target::Run(Command::NewChat | Command::NewGroup)
            | Target::NewSpace
            | Target::Setting(Setting::Privacy | Setting::Appearance | Setting::LinkedDevices)
    )
}

fn chat_entry(chat: &ChatItem, username: Option<&String>) -> Entry {
    let hint = if chat.state.archived {
        "Archived"
    } else {
        match chat.kind {
            ChatKind::Direct => "Chat",
            ChatKind::Group | ChatKind::Announcement => "Group",
            ChatKind::Channel => "Channel",
        }
    };
    Entry {
        title: chat.title.clone(),
        words: username.cloned().unwrap_or_default(),
        hint: hint.to_owned(),
        lead: Lead::Picture(chat.id),
        kind: Kind::Chat,
        target: Target::Chat(chat.id),
    }
}

/// The chats, as the palette lists them: the inbox as the list shows it, then every other
/// chat (archived ones too). Never a locked chat (its name stays behind the device's check)
/// or a message request.
#[must_use]
pub fn chat_entries(chats: &[ChatItem], usernames: &HashMap<[u8; 16], String>) -> Vec<Entry> {
    let listed = |c: &&ChatItem| !c.locked && !c.request && !c.blocked;
    let inbox = chats.iter().filter(listed).filter(|c| !c.state.archived);
    let rest = chats.iter().filter(listed).filter(|c| c.state.archived);
    inbox
        .chain(rest)
        .map(|c| chat_entry(c, usernames.get(&c.id)))
        .collect()
}

/// The saved contacts with a username and no chat yet, A to Z.
#[must_use]
pub fn people_entries(
    contacts: &[SavedContact],
    usernames: &HashMap<[u8; 16], String>,
) -> Vec<Entry> {
    let mut people: Vec<&SavedContact> = contacts
        .iter()
        .filter(|p| !p.username.is_empty())
        .filter(|p| {
            !usernames
                .values()
                .any(|u| u.eq_ignore_ascii_case(&p.username))
        })
        .collect();
    people.sort_by_key(|p| fold(&p.name));
    people
        .into_iter()
        .map(|p| Entry {
            title: if p.name.is_empty() {
                format!("@{}", p.username)
            } else {
                p.name.clone()
            },
            words: p.username.clone(),
            hint: "Person".to_owned(),
            lead: Lead::Initials,
            kind: Kind::Person,
            target: Target::Person(p.username.clone()),
        })
        .collect()
}

// ---- finding --------------------------------------------------------------------------

/// A letter as the search compares it: lower case, and a Latin letter with an accent (the
/// Romanian comma-below ones too) as its base letter. One character for one, so a match's
/// place in the folded text is its place in the title.
#[must_use]
pub fn fold_char(ch: char) -> char {
    let ch = ch.to_lowercase().next().unwrap_or(ch);
    match ch {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ĥ' | 'ħ' => 'h',
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' | 'ß' => 's',
        'ţ' | 'ť' | 'ŧ' | 'ț' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ŵ' => 'w',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

/// `text` folded, one character for one.
#[must_use]
pub fn fold(text: &str) -> Vec<char> {
    text.chars().map(fold_char).collect()
}

/// What was typed, as it is compared: trimmed, inner spaces one each, folded.
#[must_use]
pub fn folded_query(typed: &str) -> Vec<char> {
    fold(&typed.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Where `needle` is in `hay`: every place it starts.
fn places(hay: &[char], needle: &[char]) -> impl Iterator<Item = usize> {
    let n = needle.len();
    (0..=hay.len().saturating_sub(n))
        .filter(move |&at| n > 0 && hay.len() >= n && hay[at..at + n] == *needle)
}

fn word_start(hay: &[char], at: usize) -> bool {
    at == 0 || !hay[at - 1].is_alphanumeric()
}

/// How well `query` (folded) finds a title with its extra words; lower is better, `None` is
/// no match. With the rank comes the run of the title to print heavier, in characters.
///
/// 0 the whole title, 1 the title's start, 2 the start of a word, 3 inside a word, 4 the
/// extra words (or, for several words, each at a word's start in the title or the words).
#[must_use]
pub fn score(title: &str, words: &str, query: &[char]) -> Option<(u8, Option<Range<usize>>)> {
    if query.is_empty() {
        return None;
    }
    let title = fold(title);
    let run = |at: usize| Some(at..at + query.len());
    if title == query {
        return Some((0, run(0)));
    }
    let mut inside = None;
    for at in places(&title, query) {
        if at == 0 {
            return Some((1, run(0)));
        }
        if word_start(&title, at) {
            return Some((2, run(at)));
        }
        inside.get_or_insert(at);
    }
    if let Some(at) = inside {
        return Some((3, run(at)));
    }
    let words = fold(words);
    if places(&words, query).next().is_some() {
        return Some((4, None));
    }
    // Several words: each begins a word of the title or of the extra words.
    let parts: Vec<&[char]> = query
        .split(|c| *c == ' ')
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() > 1 {
        let begins =
            |hay: &[char], part: &[char]| places(hay, part).find(|&at| word_start(hay, at));
        if parts
            .iter()
            .all(|part| begins(&title, part).is_some() || begins(&words, part).is_some())
        {
            let first = begins(&title, parts[0]).map(|at| at..at + parts[0].len());
            return Some((4, first));
        }
    }
    None
}

/// A row found: which entry, and the run of its title that matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// The entry's place in the pool.
    pub entry: usize,
    /// The matched run of the title, in characters.
    pub run: Option<Range<usize>>,
}

/// A titled run of rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// "Recent", "Chats", "People", "Actions"; empty for the row offered when nothing matched.
    pub title: &'static str,
    /// Its rows.
    pub hits: Vec<Hit>,
}

/// What the palette lists for what was typed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Results {
    /// The sections, in the order they show.
    pub sections: Vec<Section>,
    /// Nothing matched: New chat is offered under a note saying so.
    pub nothing: bool,
}

const MAX_RECENT: usize = 5;
const MAX_CHATS: usize = 5;
const MAX_PEOPLE: usize = 4;
const MAX_ACTIONS: usize = 5;

/// The rows for `typed` over `pool`. Nothing typed: the latest chats and a few actions.
/// Something typed: chats, people and actions, the section with the best match first.
#[must_use]
pub fn results(pool: &[Entry], typed: &str) -> Results {
    let query = folded_query(typed);
    let of = |kind: Kind| pool.iter().enumerate().filter(move |(_, e)| e.kind == kind);
    if query.is_empty() {
        let recent: Vec<Hit> = of(Kind::Chat)
            .filter(|(_, e)| e.hint != "Archived")
            .take(MAX_RECENT)
            .map(|(entry, _)| Hit { entry, run: None })
            .collect();
        let offered: Vec<Hit> = of(Kind::Action)
            .filter(|(_, e)| suggested(e))
            .map(|(entry, _)| Hit { entry, run: None })
            .collect();
        let mut sections = Vec::new();
        if !recent.is_empty() {
            sections.push(Section {
                title: "Recent",
                hits: recent,
            });
        }
        sections.push(Section {
            title: "Actions",
            hits: offered,
        });
        return Results {
            sections,
            nothing: false,
        };
    }
    let ranked = |kind: Kind, most: usize| {
        let mut found: Vec<(u8, Hit)> = of(kind)
            .filter_map(|(entry, e)| {
                score(&e.title, &e.words, &query).map(|(rank, run)| (rank, Hit { entry, run }))
            })
            .collect();
        // A stable sort: equal ranks keep the pool's order.
        found.sort_by_key(|(rank, _)| *rank);
        found.truncate(most);
        let best = found.first().map(|(rank, _)| *rank);
        (
            best,
            found.into_iter().map(|(_, hit)| hit).collect::<Vec<_>>(),
        )
    };
    let mut sections: Vec<(u8, Section)> = [
        ("Chats", ranked(Kind::Chat, MAX_CHATS)),
        ("People", ranked(Kind::Person, MAX_PEOPLE)),
        ("Actions", ranked(Kind::Action, MAX_ACTIONS)),
    ]
    .into_iter()
    .filter_map(|(title, (best, hits))| best.map(|best| (best, Section { title, hits })))
    .collect();
    sections.sort_by_key(|(best, _)| *best);
    if sections.is_empty() {
        let new_chat = pool
            .iter()
            .position(|e| e.target == Target::Run(Command::NewChat));
        return Results {
            sections: new_chat
                .map(|entry| Section {
                    title: "",
                    hits: vec![Hit { entry, run: None }],
                })
                .into_iter()
                .collect(),
            nothing: true,
        };
    }
    Results {
        sections: sections.into_iter().map(|(_, section)| section).collect(),
        nothing: false,
    }
}

// ---- the palette itself ---------------------------------------------------------------

const CARD_W: f32 = 560.;
const CARD_TOP: f32 = 96.;
const ROW_H: f32 = 36.;
const LIST_MAX_H: f32 = 400.;

/// A line of the list as it is drawn.
#[derive(Clone)]
enum Line {
    Label(&'static str),
    Note(SharedString),
    Row { hit: Hit, at: usize },
}

/// The palette while it is open.
pub struct Palette {
    input: Entity<InputState>,
    pool: Vec<Entry>,
    usernames: HashMap<[u8; 16], String>,
    typed: String,
    lines: Vec<Line>,
    /// How many rows can be opened.
    rows: usize,
    /// The lit row, counted among the rows.
    lit: usize,
    scroll: ScrollHandle,
    /// Where the pointer was last: the highlight follows it only when it moves itself.
    pointer: Option<Point<Pixels>>,
    /// What had the keyboard before the palette took it.
    before: Option<FocusHandle>,
    _subscriptions: Vec<Subscription>,
}

struct Open(Option<(AnyWindowHandle, Entity<Palette>)>);

impl Global for Open {}

fn open_one(cx: &App) -> Option<(AnyWindowHandle, Entity<Palette>)> {
    cx.try_global::<Open>().and_then(|open| open.0.clone())
}

/// Whether the palette is open.
pub fn is_open(cx: &App) -> bool {
    open_one(cx).is_some()
}

/// Opens the palette over `window`, or closes it when it is open.
pub fn toggle(window: &mut Window, cx: &mut App) {
    if is_open(cx) {
        close(window, cx);
        return;
    }
    let before = window.focused(cx);
    let palette = cx.new(|cx| Palette::new(before, window, cx));
    cx.set_global(Open(Some((window.window_handle(), palette))));
    window.refresh();
}

/// Closes the palette; the keyboard goes back where it was.
pub fn close(window: &mut Window, cx: &mut App) {
    let Some((_, palette)) = open_one(cx) else {
        return;
    };
    let before = palette.read(cx).before.clone();
    forget(before, window, cx);
}

/// Takes the palette away and gives the keyboard back to `before`. The palette's own
/// listeners call this with what they hold, since the palette can't be read while it acts.
fn forget(before: Option<FocusHandle>, window: &mut Window, cx: &mut App) {
    cx.set_global(Open(None));
    match before {
        Some(before) => window.focus(&before, cx),
        None => window.blur(cx),
    }
    window.refresh();
}

/// The palette over `window`'s content; `None` while it is closed.
pub fn layer(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let (owner, palette) = open_one(cx)?;
    (owner == window.window_handle()).then(|| palette.into_any_element())
}

impl Palette {
    fn new(before: Option<FocusHandle>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx
            .new(|cx| InputState::new(window, cx).placeholder("Search chats, people and actions"));
        let subscriptions = vec![cx.subscribe_in(
            &input,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let typed = input.read(cx).value().to_string();
                    if typed != this.typed {
                        this.typed = typed;
                        this.lit = 0;
                        this.find(cx);
                        this.announce_found(cx);
                    }
                }
                InputEvent::PressEnter { .. } => this.open_lit(window, cx),
                _ => {}
            },
        )];
        input.update(cx, |state, cx| state.focus(window, cx));
        let mut this = Self {
            input,
            pool: Vec::new(),
            usernames: HashMap::new(),
            typed: String::new(),
            lines: Vec::new(),
            rows: 0,
            lit: 0,
            scroll: ScrollHandle::new(),
            pointer: None,
            before,
            _subscriptions: subscriptions,
        };
        this.read_pool(cx);
        this.find(cx);
        this.ask_usernames(cx);
        this
    }

    /// Reads what can be found from the core's state, once per opening.
    fn read_pool(&mut self, cx: &mut Context<Self>) {
        let model = model(cx);
        let model = model.read(cx);
        let mut pool = chat_entries(&model.chats, &self.usernames);
        // People wait for the usernames of the chats there are, so nobody is listed twice.
        if !self.usernames.is_empty() || !model.chats.iter().any(|c| c.kind == ChatKind::Direct) {
            pool.extend(people_entries(&model.contacts, &self.usernames));
        }
        let connected = model
            .call
            .as_ref()
            .is_some_and(|call| call.phase == songbird_session::CallPhase::Connected);
        pool.extend(call_entries(model.elsewhere.as_ref(), connected));
        pool.extend(actions());
        self.pool = pool;
    }

    /// Asks the core for the usernames of the people there are chats with: a chat is found
    /// by its person's username too, and a saved contact with a chat is that chat.
    fn ask_usernames(&mut self, cx: &mut Context<Self>) {
        let people: Vec<[u8; 16]> = model(cx)
            .read(cx)
            .chats
            .iter()
            .filter(|c| c.kind == ChatKind::Direct && !c.locked && !c.request)
            .map(|c| c.id)
            .collect();
        if people.is_empty() {
            return;
        }
        run(
            cx,
            move |core| async move {
                let mut usernames = HashMap::new();
                for account in people {
                    if let Ok(known) = core.known(account).await {
                        usernames.insert(account, known.username);
                    }
                }
                usernames
            },
            |this, usernames: HashMap<[u8; 16], String>, cx| {
                this.usernames = usernames;
                this.read_pool(cx);
                this.find(cx);
                cx.notify();
            },
        );
    }

    /// Lists the rows for what is typed.
    fn find(&mut self, cx: &mut Context<Self>) {
        let found = results(&self.pool, &self.typed);
        let mut lines = Vec::new();
        let mut rows = 0;
        if found.nothing {
            lines.push(Line::Note(
                format!("No matches for “{}”", self.typed.trim()).into(),
            ));
        }
        for section in found.sections {
            if !section.title.is_empty() {
                lines.push(Line::Label(section.title));
            }
            for hit in section.hits {
                lines.push(Line::Row { hit, at: rows });
                rows += 1;
            }
        }
        self.lines = lines;
        self.rows = rows;
        self.lit = self.lit.min(rows.saturating_sub(1));
        self.reveal_lit();
        cx.notify();
    }

    /// The title a row shows: New chat, when nothing matched, says what it starts.
    fn title_of(&self, hit: &Hit) -> String {
        let entry = &self.pool[hit.entry];
        let nothing = matches!(self.lines.first(), Some(Line::Note(_)));
        if nothing {
            format!("Start a new chat with “{}”", self.typed.trim())
        } else {
            entry.title.clone()
        }
    }

    fn lit_hit(&self) -> Option<&Hit> {
        self.lines.iter().find_map(|line| match line {
            Line::Row { hit, at } if *at == self.lit => Some(hit),
            _ => None,
        })
    }

    /// Scrolls the lit row into view.
    fn reveal_lit(&mut self) {
        let line = self
            .lines
            .iter()
            .position(|line| matches!(line, Line::Row { at, .. } if *at == self.lit));
        if let Some(line) = line {
            // The first row takes its section's label with it.
            self.scroll.scroll_to_item(if line == 1 { 0 } else { line });
        }
    }

    /// Tells a screen reader how many rows there are for what was typed.
    fn announce_found(&self, cx: &mut Context<Self>) {
        let sentence = if matches!(self.lines.first(), Some(Line::Note(_))) {
            format!("No matches for {}", self.typed.trim())
        } else if self.rows == 1 {
            "1 result".to_owned()
        } else {
            format!("{} results", self.rows)
        };
        announce::say(sentence, cx);
    }

    /// Moves the highlight one row, going round, and says the row it lands on.
    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.rows == 0 {
            return;
        }
        self.lit = if forward {
            (self.lit + 1) % self.rows
        } else {
            (self.lit + self.rows - 1) % self.rows
        };
        self.reveal_lit();
        if let Some(hit) = self.lit_hit() {
            let hint = said_hint(&self.pool[hit.entry]);
            let title = self.title_of(hit);
            let spoken = if hint.is_empty() {
                title
            } else {
                format!("{title}, {hint}")
            };
            announce::say(spoken, cx);
        }
        cx.notify();
    }

    fn open_lit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self
            .lit_hit()
            .map(|hit| self.pool[hit.entry].target.clone())
        else {
            return;
        };
        forget(self.before.clone(), window, cx);
        open(target, window, cx);
    }

    fn row(&self, hit: &Hit, at: usize, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let entry = &self.pool[hit.entry];
        let title = self.title_of(hit);
        let lit = at == self.lit;
        let lead: AnyElement = match &entry.lead {
            Lead::Picture(id) => avatar(*id, &entry.title, 24., l, cx).into_any_element(),
            Lead::Initials => {
                // This device has no account id for them yet, so no photo: their initials on
                // a tint that comes from their username.
                let mut seed = [0u8; 16];
                for (i, b) in entry.words.bytes().enumerate() {
                    seed[i % 16] ^= b;
                }
                div()
                    .size(px(24.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(c(hue(&seed, l)))
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(l.p.avatar_foreground))
                    .child(SharedString::from(initials(&entry.title)))
                    .into_any_element()
            }
            Lead::Glyph(glyph) => div()
                .size(px(24.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .child(icon(*glyph, 16., l.p.muted_foreground))
                .into_any_element(),
        };
        // The matched run, heavier; the title's characters are the folded ones, one for one.
        let run = if title == entry.title {
            hit.run.clone()
        } else {
            None
        };
        let heavy: Vec<(Range<usize>, HighlightStyle)> = run
            .and_then(|run| {
                let mut offsets = title.char_indices().map(|(at, _)| at).chain([title.len()]);
                let start = offsets.clone().nth(run.start)?;
                let end = offsets.nth(run.end)?;
                Some((
                    start..end,
                    HighlightStyle {
                        font_weight: Some(FontWeight::SEMIBOLD),
                        ..Default::default()
                    },
                ))
            })
            .into_iter()
            .collect();
        let hint = said_hint(entry);
        let spoken: SharedString = if hint.is_empty() {
            title.clone().into()
        } else {
            format!("{title}, {hint}").into()
        };
        div()
            .id(("palette-row", at))
            .role(Role::ListBoxOption)
            .aria_label(spoken)
            .aria_selected(lit)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(self.rows)
            .h(px(ROW_H))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .rounded(px(l.r.control))
            .cursor_pointer()
            .when(lit, |el| el.bg(c(l.p.accent)))
            .on_mouse_move(
                cx.listener(move |this, event: &gpui_kit::MouseMoveEvent, _, cx| {
                    // A list that scrolls under a resting pointer doesn't move the highlight.
                    if this.pointer != Some(event.position) {
                        this.pointer = Some(event.position);
                        if this.lit != at {
                            this.lit = at;
                            cx.notify();
                        }
                    }
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.lit = at;
                this.open_lit(window, cx);
            }))
            .child(lead)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(dt::font::BODY_DESKTOP))
                    .text_color(c(l.p.foreground))
                    .child(StyledText::new(title).with_highlights(heavy)),
            )
            .when(!entry.hint.is_empty(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .text_size(px(dt::font::SMALL))
                        .text_color(c(l.p.muted_foreground))
                        .child(SharedString::from(entry.hint.clone())),
                )
            })
            .into_any_element()
    }
}

/// A row's hint as a screen reader says it: a shortcut in words ("Command N").
fn said_hint(entry: &Entry) -> String {
    match &entry.target {
        Target::Run(command) => keys::key_of(*command)
            .map(super::settings::spoken)
            .unwrap_or_default(),
        _ => entry.hint.clone(),
    }
}

/// Opens what a row stands for.
fn open(target: Target, window: &mut Window, cx: &mut App) {
    match target {
        Target::Chat(chat) => nav::open_chat(chat, cx),
        Target::Person(username) => {
            let asked = username.clone();
            send(
                cx,
                move |core| async move { core.find(asked).await },
                move |found: Result<Found, CoreError>, cx| match found {
                    Ok(Found::Account { account, .. }) => nav::open_chat(account, cx),
                    Ok(Found::Group { group }) => nav::open_chat(group, cx),
                    Ok(Found::WaitingForApproval) => {}
                    Err(e) => {
                        log::warn!("the palette's person: {e}");
                        toast::show(format!("Couldn't find @{username}"), cx);
                    }
                },
            );
        }
        Target::Run(command) => super::shell::run(command, cx),
        Target::NewSpace => crate::spaces::new_space(window, cx),
        Target::FindChannels => crate::spaces::find_channels(window, cx),
        Target::MarkAllRead => crate::chats::mark_all_read(cx),
        Target::Setting(setting) => crate::you::open(setting, window, cx),
        Target::Desktop => super::settings::open(window, cx),
        Target::Subscription => crate::plans::open(window, cx),
        Target::Invite => crate::plans::invite(window, cx),
        Target::Help => crate::help::open(window, cx),
        Target::Backup => crate::backups::open(window, cx),
        Target::SwitchCall => crate::calls::switch_here(cx),
        Target::MoveCall => crate::calls::move_menu(cx),
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let reduced = !model(cx).read(cx).settings.animations;
        let lines = self.lines.clone();
        let list = div()
            .id("palette-list")
            .role(Role::ListBox)
            .aria_label("Results")
            .max_h(px(LIST_MAX_H))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .p(px(6.))
            .children(lines.iter().map(|line| {
                match line {
                    Line::Label(title) => div()
                        .h(px(28.))
                        .flex()
                        .flex_none()
                        .items_end()
                        .px(px(10.))
                        .pb(px(4.))
                        .text_size(px(dt::font::CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(l.p.muted_foreground))
                        .child(*title)
                        .into_any_element(),
                    Line::Note(note) => div()
                        .id("palette-note")
                        .spoken(note.clone())
                        .flex_none()
                        .px(px(10.))
                        .py_2()
                        .text_size(px(dt::font::BODY_DESKTOP))
                        .text_color(c(l.p.muted_foreground))
                        .child(note.clone())
                        .into_any_element(),
                    Line::Row { hit, at } => self.row(hit, *at, l, cx),
                }
            }));
        let word = |text: &'static str| {
            div()
                .text_size(px(dt::font::CAPTION))
                .text_color(c(l.p.muted_foreground))
                .child(text)
        };
        let footer = div()
            .h(px(36.))
            .flex()
            .flex_none()
            .items_center()
            .px_4()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(key_caps("up", l))
                    .child(key_caps("down", l))
                    .child(word("to move").ml_1()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(key_caps("enter", l))
                    .child(word("to open")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(key_caps("escape", l))
                    .child(word("to close")),
            );
        let field = div()
            .h(px(52.))
            .flex()
            .flex_none()
            .items_center()
            .px_4()
            .gap_3()
            .text_size(px(dt::font::TITLE))
            .child(icon(Icon::Search, 18., l.p.muted_foreground))
            .child(
                Input::new(&self.input)
                    .appearance(false)
                    .aria_label("Jump to a chat, person or action"),
            );
        let card = pane(l)
            .id("palette")
            .role(Role::Dialog)
            .aria_label("Jump to")
            .occlude()
            .w(px(CARD_W))
            .max_w_full()
            .flex()
            .flex_col()
            .shadow(shadow(l.p.foreground, 0.22, 12., 36.))
            // A press on the card is not a press on what is behind it.
            .on_click(|_, _, cx| cx.stop_propagation())
            // The field's own keys, taken before it sees them: the arrows move the
            // highlight, Escape closes, and Tab stays in the field.
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                this.step(false, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                this.step(true, cx);
                cx.stop_propagation();
            }))
            .capture_action(|_: &Escape, window, cx| {
                close(window, cx);
                cx.stop_propagation();
            })
            .capture_action(|_: &IndentInline, _, cx| cx.stop_propagation())
            .capture_action(|_: &OutdentInline, _, cx| cx.stop_propagation())
            .child(field)
            .child(hairline(l))
            .child(list)
            .child(hairline(l))
            .child(footer);
        let card = if reduced {
            card.into_any_element()
        } else {
            card.with_animation(
                "palette-in",
                Animation::new(Duration::from_millis(180)).with_easing(gpui_kit::ease_out_quint()),
                |el, t| el.opacity(t).mt(px(6. * (1. - t))),
            )
            .into_any_element()
        };
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("palette-dim")
                    .role(Role::Button)
                    .aria_label("Close jump to")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(c(l.p.overlay))
                    .on_click(|_, window, cx| close(window, cx)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(
                        CARD_TOP.min(f32::from(window.viewport_size().height) * 0.12)
                    ))
                    .left_0()
                    .right_0()
                    .px_6()
                    .flex()
                    .justify_center()
                    .child(card),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(typed: &str) -> Vec<char> {
        folded_query(typed)
    }

    #[test]
    fn letters_fold_to_their_base() {
        assert_eq!(fold("Ștefan Țăran"), fold("stefan taran"));
        assert_eq!(fold("ÉCOLE Ångström"), fold("ecole angstrom"));
        assert_eq!(fold("Straße").len(), "Straße".chars().count());
        assert_eq!(q("  new   chat "), fold("new chat"));
    }

    #[test]
    fn ranks_go_from_the_whole_title_to_the_extra_words() {
        assert_eq!(score("Mara", "", &q("mara")), Some((0, Some(0..4))));
        assert_eq!(score("Mara Ionescu", "", &q("mar")), Some((1, Some(0..3))));
        assert_eq!(score("Mara Ionescu", "", &q("ion")), Some((2, Some(5..8))));
        assert_eq!(score("Mara Ionescu", "", &q("nes")), Some((3, Some(7..10))));
        assert_eq!(score("Mara Ionescu", "mara.i", &q("a.i")), Some((4, None)));
        assert_eq!(
            score("Settings: Privacy", "settings last seen", &q("priv seen")),
            Some((4, Some(10..14)))
        );
        assert_eq!(score("Mara", "", &q("zed")), None);
        assert_eq!(score("Ștefan", "", &q("ste")), Some((1, Some(0..3))));
    }

    fn pool() -> Vec<Entry> {
        let chat = |title: &str, id: u8| Entry {
            title: title.to_owned(),
            words: String::new(),
            hint: "Chat".to_owned(),
            lead: Lead::Picture([id; 16]),
            kind: Kind::Chat,
            target: Target::Chat([id; 16]),
        };
        let mut pool = vec![chat("Mara", 1), chat("Newton", 2), chat("Family", 3)];
        pool.extend(actions());
        pool
    }

    #[test]
    fn nothing_typed_lists_recent_chats_and_a_few_actions() {
        let pool = pool();
        let found = results(&pool, "  ");
        assert_eq!(found.sections[0].title, "Recent");
        assert_eq!(found.sections[0].hits.len(), 3);
        assert_eq!(found.sections[1].title, "Actions");
        let offered: Vec<&str> = found.sections[1]
            .hits
            .iter()
            .map(|h| pool[h.entry].title.as_str())
            .collect();
        assert_eq!(
            offered,
            [
                "New chat",
                "New group",
                "New space",
                "Settings: Privacy",
                "Settings: Appearance",
                "Linked devices"
            ]
        );
    }

    #[test]
    fn the_section_with_the_best_match_comes_first() {
        let pool = pool();
        let found = results(&pool, "new");
        let titles: Vec<&str> = found.sections.iter().map(|s| s.title).collect();
        // "New chat" and "Newton" both begin with it: a tie keeps Chats first.
        assert_eq!(titles, ["Chats", "Actions"]);
        let found = results(&pool, "new chat");
        assert_eq!(found.sections[0].title, "Actions");
        assert_eq!(pool[found.sections[0].hits[0].entry].title, "New chat");
        assert!(found.sections[0].hits.len() <= MAX_ACTIONS);
    }

    #[test]
    fn nothing_found_offers_a_new_chat() {
        let pool = pool();
        let found = results(&pool, "qqqq");
        assert!(found.nothing);
        assert_eq!(found.sections.len(), 1);
        assert_eq!(
            pool[found.sections[0].hits[0].entry].target,
            Target::Run(Command::NewChat)
        );
    }

    #[test]
    fn settings_pages_are_found_by_their_words() {
        let pool = pool();
        let found = results(&pool, "dark");
        let first = &pool[found.sections[0].hits[0].entry];
        assert_eq!(first.title, "Settings: Appearance");
    }
}
