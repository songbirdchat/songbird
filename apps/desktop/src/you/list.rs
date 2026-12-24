//! The You destination's list: the profile card, presence and status, the
//! call-out to what Songbird can see, then every settings page in NSH's groups, with a search
//! over their titles and the words inside them. The row of the page open beside the list
//! shows chosen.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, FontWeight, Role, SharedString, Subscription,
    Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::PresenceChoice;

use super::Setting;
use super::parts::{pill, presence_mark};
use crate::core::model::{AppModel, attempt, core, follow, model};
use crate::design::time::{clock, day_of, now_ms};
use crate::design::{
    INSET_TILE, Icon, Look, avatar, c, empty_state, footnote, group, icon, icon_btn, icon_tile,
    look, ring, row, search_field, text, toast, wash,
};
use crate::shell::nav::{self, Nav};
use crate::shell::page::list_header;
use crate::shell::root::is_wide;

/// What a row or a search result opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// One of the settings pages.
    Page(Setting),
    /// Account security, over Account.
    Security,
    /// The status sheet.
    Status,
    /// App lock (the lock area's page).
    Lock,
    /// Subscription (the plans area's page).
    Plans,
    /// Invite a friend (the plans area's page).
    Invite,
    /// Backups (the backups area's page).
    Backups,
    /// Help and feedback (the help area's page).
    Help,
    /// The desktop's own settings.
    Desktop,
    /// The keyboard shortcuts.
    Shortcuts,
}

/// Something the list or its search leads to.
struct Entry {
    title: &'static str,
    /// The words the search finds it by, besides its title.
    keywords: &'static str,
    glyph: Icon,
    target: Target,
}

const fn entry(title: &'static str, keywords: &'static str, glyph: Icon, target: Target) -> Entry {
    Entry {
        title,
        keywords,
        glyph,
        target,
    }
}

/// Every entry. A page's own entry (the one [`describe`] answers with) comes before the
/// entries that only lead into it.
const ENTRIES: [Entry; 37] = [
    entry(
        "Profile",
        "name photo picture about username link qr code status links",
        Icon::User,
        Target::Page(Setting::Profile),
    ),
    entry(
        "Account",
        "security notifications two-step pin passkey recovery key delete request info report inactivity log out",
        Icon::Key,
        Target::Page(Setting::Account),
    ),
    entry(
        "Privacy",
        "last seen online profile photo about status read receipts typing groups requests username blocked timer disappearing app lock screenshots link previews ip",
        Icon::Lock,
        Target::Page(Setting::Privacy),
    ),
    entry(
        "Chats",
        "wallpaper animations reactions enter send archive media download export clear history",
        Icon::Chats,
        Target::Page(Setting::ChatSettings),
    ),
    entry(
        "Backups",
        "backup restore recovery key transfer new phone cloud nextcloud s3 export",
        Icon::Cloud,
        Target::Backups,
    ),
    entry(
        "Appearance",
        "theme dark light mode high contrast app icon text size reduce motion",
        Icon::Palette,
        Target::Page(Setting::Appearance),
    ),
    entry(
        "Notifications",
        "sounds tone ringtone reactions groups calls preview hide sender alerts quiet mentions",
        Icon::Bell,
        Target::Page(Setting::Notifications),
    ),
    entry(
        "Storage and data",
        "storage space files delete network usage data wifi auto-download hd upload quality less data calls",
        Icon::Database,
        Target::Page(Setting::Storage),
    ),
    entry(
        "Contacts",
        "people address book save buddy groups notes friends work",
        Icon::Contact,
        Target::Page(Setting::Contacts),
    ),
    entry(
        "Linked devices",
        "devices computer tablet laptop phone link log out rename desktop",
        Icon::Laptop,
        Target::Page(Setting::LinkedDevices),
    ),
    entry(
        "Broadcast lists",
        "broadcast send many people megaphone announce",
        Icon::Megaphone,
        Target::Page(Setting::BroadcastLists),
    ),
    entry(
        "Starred messages",
        "saved favourite favourites star",
        Icon::Star,
        Target::Page(Setting::Starred),
    ),
    entry(
        "Parental controls",
        "child children kids family supervise supervision parent safety rules approve",
        Icon::Users,
        Target::Page(Setting::Parental),
    ),
    entry(
        "WhatsApp chats",
        "whatsapp bridge interop import",
        Icon::Chats,
        Target::Page(Setting::WhatsApp),
    ),
    entry(
        "Subscription",
        "plan plus family premium pay billing price manage cancel",
        Icon::Sparkles,
        Target::Plans,
    ),
    entry(
        "Help and feedback",
        "help support faq articles contact us question problem bug feedback ticket",
        Icon::HelpCircle,
        Target::Help,
    ),
    entry(
        "Invite a friend",
        "invite link qr share friend join beta codes",
        Icon::Heart,
        Target::Invite,
    ),
    entry(
        "Server connection",
        "server connection connected delivery reconnect endpoint address self-host own server account device id proxy",
        Icon::Server,
        Target::Page(Setting::Server),
    ),
    entry(
        "Desktop",
        "start at login tray menu bar close minimise spell check window",
        Icon::Laptop,
        Target::Desktop,
    ),
    entry(
        "Keyboard shortcuts",
        "keys hotkeys commands palette",
        Icon::Keyboard,
        Target::Shortcuts,
    ),
    entry(
        "About",
        "version build service status welcome open source licenses licences credits",
        Icon::Info,
        Target::Page(Setting::About),
    ),
    entry(
        "What Songbird can see",
        "privacy centre center servers data metadata encryption threat model gdpr trackers",
        Icon::ShieldCheck,
        Target::Page(Setting::WhatSongbirdSees),
    ),
    // Found by the search only: each opens the page that holds it.
    entry(
        "Status",
        "custom status emoji away meeting",
        Icon::Smile,
        Target::Status,
    ),
    entry(
        "Two-step PIN",
        "account security pin passkey recovery key",
        Icon::Key,
        Target::Security,
    ),
    entry(
        "Read receipts",
        "privacy seen read ticks",
        Icon::Check,
        Target::Page(Setting::Privacy),
    ),
    entry(
        "Last seen and online",
        "privacy presence invisible",
        Icon::Eye,
        Target::Page(Setting::Privacy),
    ),
    entry(
        "Presence and nudges",
        "online away busy invisible nudge shake attention buzz",
        Icon::Zap,
        Target::Page(Setting::Privacy),
    ),
    entry(
        "Blocked contacts",
        "privacy block unblock",
        Icon::Ban,
        Target::Page(Setting::Privacy),
    ),
    entry(
        "Default message timer",
        "privacy disappearing messages timer",
        Icon::Timer,
        Target::Page(Setting::Privacy),
    ),
    entry(
        "Crash reports",
        "privacy help diagnostics send crash reports",
        Icon::Alert,
        Target::Page(Setting::Privacy),
    ),
    entry(
        "App lock",
        "passcode touch id windows hello lock privacy",
        Icon::Lock,
        Target::Lock,
    ),
    entry(
        "Theme",
        "appearance dark light high contrast",
        Icon::Moon,
        Target::Page(Setting::Appearance),
    ),
    entry(
        "Chat wallpaper",
        "chats background colour",
        Icon::Image,
        Target::Page(Setting::ChatSettings),
    ),
    entry(
        "Lists",
        "custom chat lists family work filters",
        Icon::Filter,
        Target::Page(Setting::Contacts),
    ),
    entry(
        "Ringtone",
        "notifications calls sound ring message tone",
        Icon::Phone,
        Target::Page(Setting::Notifications),
    ),
    entry(
        "Proxy",
        "network blocked censorship circumvention connect ip address",
        Icon::Globe,
        Target::Page(Setting::Server),
    ),
    entry(
        "Open-source licences",
        "about licenses credits third party",
        Icon::File,
        Target::Page(Setting::About),
    ),
];

/// The rows of the list, group by group, in NSH's order.
const GROUPS: [&[&str]; 4] = [
    &[
        "Account",
        "Privacy",
        "Chats",
        "Backups",
        "Appearance",
        "Notifications",
        "Storage and data",
    ],
    &[
        "Contacts",
        "Linked devices",
        "Broadcast lists",
        "Starred messages",
    ],
    &["Parental controls", "WhatsApp chats"],
    &[
        "Subscription",
        "Help and feedback",
        "Invite a friend",
        "Server connection",
        "Desktop",
        "Keyboard shortcuts",
        "About",
    ],
];

/// The choices of presence, as the pills name them.
const PRESENCES: [(PresenceChoice, &str); 4] = [
    (PresenceChoice::Online, "Online"),
    (PresenceChoice::Away, "Away"),
    (PresenceChoice::Busy, "Busy"),
    (PresenceChoice::Invisible, "Invisible"),
];

/// A page's title and the words the search and the palette find it by.
pub fn describe(setting: Setting) -> (&'static str, &'static str) {
    ENTRIES
        .iter()
        .find(|e| e.target == Target::Page(setting))
        .map_or(("", ""), |e| (e.title, e.keywords))
}

/// Opens a settings page beside the list in place of the page that was there. The page's
/// title is its key, so its row shows chosen.
pub fn open(setting: Setting, window: &mut Window, cx: &mut App) {
    let view = match setting {
        Setting::Profile => Some(super::profile::build(window, cx)),
        Setting::Account => Some(super::account::build(window, cx)),
        Setting::LinkedDevices => Some(super::devices::build(window, cx)),
        Setting::Server => Some(super::server::build(window, cx)),
        Setting::Parental => Some(super::parental::build(window, cx)),
        Setting::WhatSongbirdSees => Some(super::centre::build(window, cx)),
        Setting::About => Some(super::about::build(window, cx)),
        other => crate::prefs::page(other, window, cx),
    };
    if let Some(view) = view {
        nav::set_tab(nav::Tab::You, cx);
        nav::show(describe(setting).0, view, cx);
    }
}

/// The entries `query` finds: every word of it must be in the title or the keywords.
fn found(query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    ENTRIES
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            let hay = format!("{} {}", e.title, e.keywords).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .map(|(i, _)| i)
        .collect()
}

/// The You destination's content.
pub struct List {
    model: Entity<AppModel>,
    nav: Entity<Nav>,
    search: Entity<InputState>,
    presence: PresenceChoice,
    /// The row of another area's page, and the key that page took: it shows chosen while that
    /// page is the one open.
    other: Option<(&'static str, SharedString)>,
    _subscriptions: Vec<Subscription>,
}

/// The list, new.
pub fn build(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let model = model(cx);
        let nav = nav::state(cx);
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search settings")
                .clean_on_escape()
        });
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&nav, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &search,
                window,
                |this: &mut List, search, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => {
                        let query = search.read(cx).value();
                        if !query.trim().is_empty()
                            && let Some(&first) = found(&query).first()
                        {
                            this.go(first, window, cx);
                        }
                    }
                    _ => {}
                },
            ),
        ];
        let core = core(cx);
        let now = core.presence().get();
        follow(
            cx,
            core.presence().changes(),
            |this: &mut List, choice, _| this.presence = choice,
        );
        List {
            model,
            nav,
            search,
            presence: now,
            other: None,
            _subscriptions: subscriptions,
        }
    })
    .into()
}

impl List {
    /// Opens what `index` leads to.
    fn go(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = ENTRIES.get(index) else {
            return;
        };
        match entry.target {
            Target::Page(setting) => open(setting, window, cx),
            Target::Security => super::account::open_security(window, cx),
            Target::Status => super::profile::status_sheet(window, cx),
            target => {
                // Another area's page: whatever was open closes first, so a row whose page
                // didn't open never shows chosen.
                nav::set_tab(nav::Tab::You, cx);
                nav::pop_to_root(cx);
                match target {
                    Target::Lock => crate::lock::open_settings(window, cx),
                    Target::Plans => crate::plans::open(window, cx),
                    Target::Invite => crate::plans::invite(window, cx),
                    Target::Backups => crate::backups::open(window, cx),
                    Target::Help => crate::help::open(window, cx),
                    Target::Desktop => crate::desktop::open_settings(window, cx),
                    _ => crate::desktop::shortcuts(window, cx),
                }
                let key = self.nav.read(cx).root_key().cloned();
                self.other = key.map(|key| (entry.title, key));
                cx.notify();
            }
        }
    }

    /// Whether `entry`'s page is the one open beside the list.
    fn chosen(&self, entry: &Entry, root: Option<&SharedString>) -> bool {
        let Some(root) = root else {
            return false;
        };
        match entry.target {
            Target::Page(setting) => {
                let title = describe(setting).0;
                entry.title == title && root.as_ref() == title
            }
            Target::Security | Target::Status => false,
            _ => self
                .other
                .as_ref()
                .is_some_and(|(title, key)| *title == entry.title && key == root),
        }
    }

    fn set_presence(choice: PresenceChoice, cx: &mut App) {
        attempt(
            cx,
            "Couldn't change your presence",
            move |core| async move { core.set_presence(choice).await },
        );
        if choice == PresenceChoice::Invisible {
            toast::show("You're invisible. You can still chat.", cx);
        }
    }

    /// One entry's row.
    fn entry_row(
        &self,
        index: usize,
        wide: bool,
        root: Option<&SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entry = &ENTRIES[index];
        let mut line = row(("you-row", index), entry.title)
            .tile(entry.glyph)
            .selected(wide && self.chosen(entry, root))
            .on_click(cx.listener(move |this, _, window, cx| this.go(index, window, cx)));
        if entry.target == Target::Plans {
            line = line.value(crate::plans::plan_name(cx));
        } else if !wide {
            line = line.chevron();
        }
        line.into_any_element()
    }

    /// The card that opens the profile: the photo, the name, the username.
    fn profile_card(
        &self,
        wide: bool,
        root: Option<&SharedString>,
        l: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (me, profile) = {
            let m = self.model.read(cx);
            (m.me().unwrap_or_default(), m.profile.clone())
        };
        let handle = profile.username.as_ref().map(|u| format!("@{u}"));
        let name = if profile.name.trim().is_empty() {
            handle.clone().unwrap_or_else(|| "You".to_owned())
        } else {
            profile.name.clone()
        };
        let chosen = wide && root.is_some_and(|k| k.as_ref() == describe(Setting::Profile).0);
        let status = profile
            .status
            .clone()
            .filter(|s| s.live_at(now_ms()))
            .map(|s| status_words(&s));
        div()
            .id("you-profile")
            .role(Role::Button)
            .aria_label(SharedString::from(format!("Your profile, {name}")))
            .aria_selected(chosen)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .mx_4()
            .p_3()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(l.r.card))
            .bg(c(if chosen { l.p.sidebar_accent } else { l.p.card }))
            .when(l.m.card_stroke || chosen, |el| {
                el.border_1()
                    .border_color(c(if chosen { l.p.primary } else { l.p.border }))
            })
            .hover(move |s| {
                if chosen {
                    s
                } else {
                    s.bg(wash(l.p.foreground, 0.05))
                }
            })
            .focus_visible(move |s| s.shadow(ring(l)))
            .on_click(|_, window, cx| open(Setting::Profile, window, cx))
            .child(avatar(me, &name, 56., l, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        text(name, dt::font::TITLE, 22., l.p.foreground)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .child(
                        text(
                            handle.unwrap_or_else(|| "Set a username".to_owned()),
                            dt::font::SMALL,
                            18.,
                            l.p.muted_foreground,
                        )
                        .truncate(),
                    )
                    .when(!profile.about.trim().is_empty(), |el| {
                        el.child(
                            text(
                                profile.about.clone(),
                                dt::font::SMALL,
                                18.,
                                l.p.muted_foreground,
                            )
                            .truncate(),
                        )
                    })
                    .children(
                        status.map(|line| text(line, dt::font::SMALL, 18., l.p.primary).truncate()),
                    ),
            )
            .when(!wide, |el| {
                el.child(icon(Icon::ChevronRight, 18., l.p.muted_foreground))
            })
            .into_any_element()
    }

    /// The presence pills and the status row.
    fn presence_and_status(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let status = self
            .model
            .read(cx)
            .profile
            .status
            .clone()
            .filter(|s| s.live_at(now_ms()));
        let pills = PRESENCES.iter().enumerate().map(|(i, (choice, label))| {
            let choice = *choice;
            let mark = presence_mark(choice, l);
            pill(
                ("presence", i),
                *label,
                Some(mark),
                self.presence == choice,
                l,
                move |_, _, cx| {
                    Self::set_presence(choice, cx);
                },
            )
        });
        let mut status_row = row(
            "you-status",
            if status.is_some() {
                "Change status"
            } else {
                "Set a status"
            },
        )
        .tile(Icon::Smile)
        .on_click(|_, window, cx| super::profile::status_sheet(window, cx));
        if let Some(status) = &status {
            status_row = status_row.subtitle(status_words(status));
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .id("you-presence")
                    .role(Role::RadioGroup)
                    .aria_label("Presence")
                    .mx_4()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(pills),
            )
            .child(group([status_row.into_any_element()], INSET_TILE, l))
            .into_any_element()
    }

    /// The call-out to the privacy centre.
    fn call_out(wide: bool, root: Option<&SharedString>, l: Look) -> AnyElement {
        let (title, _) = describe(Setting::WhatSongbirdSees);
        let sentence = "Exactly what our servers know, and what they never see.";
        let chosen = wide && root.is_some_and(|k| k.as_ref() == title);
        div()
            .id("you-can-see")
            .role(Role::Button)
            .aria_label(SharedString::from(format!("{title}, {sentence}")))
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .mx_4()
            .p_3()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(l.r.card))
            .bg(c(if chosen {
                l.p.sidebar_accent
            } else {
                l.p.info_bg
            }))
            .when(chosen, |el| el.border_1().border_color(c(l.p.primary)))
            .hover(|s| s.opacity(0.9))
            .focus_visible(move |s| s.shadow(ring(l)))
            .on_click(|_, window, cx| open(Setting::WhatSongbirdSees, window, cx))
            .child(icon_tile(Icon::ShieldCheck, l))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        text(title, dt::font::BODY_DESKTOP, 20., l.p.foreground)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(text(sentence, dt::font::SMALL, 18., l.p.muted_foreground)),
            )
            .into_any_element()
    }
}

/// A status as one line: its emoji, its words and when it clears.
pub fn status_words(status: &songbird_session::StatusLine) -> String {
    let mut out = String::new();
    if !status.emoji.is_empty() {
        out.push_str(&status.emoji);
        out.push(' ');
    }
    out.push_str(status.text.trim());
    if status.expires_ms != 0 {
        out.push_str(" · until ");
        out.push_str(&until_label(status.expires_ms));
    }
    out
}

/// When something ends, as a person says it: the clock today, else the day too.
pub fn until_label(ms: u64) -> String {
    match day_of(ms) {
        0 => clock(ms),
        1 => format!("tomorrow {}", clock(ms)),
        _ => crate::design::time::full(ms),
    }
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let wide = is_wide(window);
        let root = self.nav.read(cx).root_key().cloned();
        let root = root.as_ref();
        let query = self.search.read(cx).value().trim().to_owned();
        let actions = vec![
            icon_btn("you-qr", Icon::QrCode, "My QR code")
                .on_click(|_, window, cx| open(Setting::Profile, window, cx))
                .into_any_element(),
        ];
        let mut content = div().flex().flex_col().gap_4().pt_2().pb_6();
        if query.is_empty() {
            content = content
                .child(self.profile_card(wide, root, l, cx))
                .child(self.presence_and_status(l, cx))
                .child(Self::call_out(wide, root, l));
            for titles in GROUPS {
                let rows: Vec<AnyElement> = titles
                    .iter()
                    .filter_map(|title| ENTRIES.iter().position(|e| e.title == *title))
                    .map(|index| self.entry_row(index, wide, root, cx))
                    .collect();
                content = content.child(group(rows, INSET_TILE, l));
            }
            content = content.child(
                footnote(
                    format!("Songbird {} · Made in the EU", env!("CARGO_PKG_VERSION")),
                    l,
                )
                .text_center(),
            );
        } else {
            let hits = found(&query);
            if hits.is_empty() {
                content = content.child(empty_state(
                    Icon::Search,
                    "No settings found",
                    "Try another word, like \u{201C}theme\u{201D} or \u{201C}blocked\u{201D}.",
                    None,
                    l,
                ));
            } else {
                let rows: Vec<AnyElement> = hits
                    .into_iter()
                    .map(|index| self.entry_row(index, wide, root, cx))
                    .collect();
                content = content.child(group(rows, INSET_TILE, l));
            }
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(list_header("You", actions, l))
            .child(div().px_4().pt_1().pb_2().flex().child(search_field(
                &self.search,
                "Search settings",
                l,
            )))
            .child(
                div()
                    .id("you-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(content),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_has_its_own_entry() {
        for setting in Setting::ALL {
            let (title, keywords) = describe(setting);
            assert!(!title.is_empty(), "{setting:?}");
            assert!(!keywords.is_empty(), "{setting:?}");
        }
    }

    #[test]
    fn every_row_has_an_entry_and_no_title_is_there_twice() {
        for title in GROUPS.iter().flat_map(|g| g.iter()) {
            assert_eq!(
                ENTRIES.iter().filter(|e| e.title == *title).count(),
                1,
                "{title}"
            );
        }
        for e in &ENTRIES {
            assert_eq!(
                ENTRIES.iter().filter(|o| o.title == e.title).count(),
                1,
                "{}",
                e.title
            );
        }
    }

    #[test]
    fn every_word_of_a_search_must_match() {
        let titles =
            |q: &str| -> Vec<&str> { found(q).into_iter().map(|i| ENTRIES[i].title).collect() };
        assert!(titles("theme").contains(&"Appearance"));
        assert!(titles("theme").contains(&"Theme"));
        assert_eq!(titles("LOG out rename"), ["Linked devices"]);
        assert!(titles("blocked").contains(&"Blocked contacts"));
        assert!(titles("theme zebra").is_empty());
        assert!(titles("proxy").contains(&"Server connection"));
    }
}
