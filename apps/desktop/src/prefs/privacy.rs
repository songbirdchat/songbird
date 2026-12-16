//! Privacy (SET-9): who sees what, receipts, groups, requests, the default timer, blocked
//! people, and what this device keeps to itself; with Presence and nudges (SET-20).
//!
//! Every switch here is the core's: it applies the audiences when it shares the profile key
//! and presence, the receipts and typing as it sends them, and the server-enforced ones on
//! the server before anything is kept. The page only shows what the core holds.

use std::collections::HashMap;

use gpui_kit::{AnyElement, AnyView, App, Context, Entity, Subscription, Window, div, prelude::*};
use songbird_session::{Audience, CoreError, Disappear, PresenceChoice, Settings};

use super::parts::{
    account_id, column, name_of, open_row, people, pick_person, radio_row, settings, simple,
    switch_row, value_row,
};
use crate::core::model::{AppModel, core, follow, model, run};
use crate::design::{
    INSET_AVATAR, INSET_PLAIN, INSET_TILE, Icon, Tone, avatar, banner, button, empty_state,
    footnote, group, hero_icon, look, row, section_title, small, toast,
};
use crate::shell::nav;
use crate::shell::page::page as frame;
use crate::you::{self, Setting};

const fn audience(a: Audience) -> &'static str {
    match a {
        Audience::Everyone => "Everyone",
        Audience::Contacts => "My contacts",
        Audience::Nobody => "Nobody",
    }
}

/// Who may see the profile and presence: only contacts hold the key that opens them, so
/// "Everyone" would mean the same as "My contacts" (D-0101).
const SEEING: [Audience; 2] = [Audience::Contacts, Audience::Nobody];

const TIMERS: [(Option<Disappear>, &str); 4] = [
    (None, "Off"),
    (Some(Disappear::Day), "24 hours"),
    (Some(Disappear::Week), "7 days"),
    (Some(Disappear::FourWeeks), "4 weeks"),
];

fn timer_label(timer: Option<Disappear>) -> &'static str {
    TIMERS
        .iter()
        .find(|(t, _)| *t == timer)
        .map_or("Off", |(_, label)| label)
}

pub(super) const fn presence_label(choice: PresenceChoice) -> &'static str {
    match choice {
        PresenceChoice::Online => "Online",
        PresenceChoice::Away => "Away",
        PresenceChoice::Busy => "Busy",
        PresenceChoice::Invisible => "Invisible",
    }
}

/// The people this account blocked, with the names this device knows them by. One list for
/// the Privacy page's count and the Blocked page.
struct Blocked {
    list: Option<Vec<([u8; 16], String)>>,
    /// The blocked chats in the list when it was last read: a block made on another device
    /// shows there first.
    seen: Vec<[u8; 16]>,
    _model: Subscription,
}

impl Blocked {
    fn new(cx: &mut Context<Self>) -> Self {
        let model = model(cx);
        let subscription = cx.observe(&model, |this: &mut Blocked, model, cx| {
            let now = blocked_chats(model.read(cx));
            if now != this.seen {
                this.seen = now;
                this.load(cx);
            }
        });
        let mut this = Self {
            list: None,
            seen: blocked_chats(model.read(cx)),
            _model: subscription,
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        run(
            cx,
            |core| async move {
                let accounts = core.blocked().await?;
                let mut out = Vec::with_capacity(accounts.len());
                for account in accounts {
                    let known = core.known(account).await.ok();
                    let name = known
                        .map(|k| {
                            if k.name.is_empty() {
                                k.username
                            } else {
                                k.name
                            }
                        })
                        .unwrap_or_default();
                    out.push((account, name));
                }
                Ok::<_, CoreError>(out)
            },
            |this, list, cx| {
                if let Ok(list) = list {
                    this.list = Some(list);
                    cx.notify();
                }
            },
        );
    }
}

fn blocked_chats(model: &AppModel) -> Vec<[u8; 16]> {
    model
        .chats
        .iter()
        .filter(|c| c.blocked)
        .map(|c| c.id)
        .collect()
}

/// The name a blocked account shows by: its chat's title, else its profile's name.
fn blocked_name(account: [u8; 16], known: &str, cx: &App) -> String {
    name_of(account, cx)
        .filter(|n| !n.is_empty())
        .or_else(|| (!known.is_empty()).then(|| known.to_owned()))
        .unwrap_or_else(|| "Someone you blocked".to_owned())
}

/// The Privacy page.
struct Privacy {
    blocked: Entity<Blocked>,
    presence: PresenceChoice,
    _subscriptions: Vec<Subscription>,
}

pub(super) fn page(cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let blocked = cx.new(Blocked::new);
        let subscriptions = vec![
            cx.observe(&model(cx), |_, _, cx| cx.notify()),
            cx.observe(&blocked, |_, _, cx| cx.notify()),
        ];
        follow(
            cx,
            core(cx).presence().changes(),
            |this: &mut Privacy, v, _| this.presence = v,
        );
        Privacy {
            blocked,
            presence: core(cx).presence().get(),
            _subscriptions: subscriptions,
        }
    })
    .into()
}

impl Render for Privacy {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let s = settings(cx);
        let blocked_label = match self.blocked.read(cx).list.as_ref().map(Vec::len) {
            None => String::new(),
            Some(0) => "None".to_owned(),
            Some(n) => n.to_string(),
        };
        let blocked = self.blocked.clone();

        let mut device = vec![value_row(
            "privacy-app-lock",
            "App lock",
            Some(Icon::Lock),
            if s.app_lock { "On" } else { "Off" },
            crate::lock::open_settings,
        )];
        if songbird_device::screen::can_block() {
            device.push(switch_row(
                "privacy-screenshots",
                "Block screenshots",
                "Stops screenshots and screen recording of Songbird on this device.",
                Some(Icon::EyeOff),
                s.block_screenshots,
                |s, on| s.block_screenshots = on,
            ));
        }
        device.push(switch_row(
            "privacy-previews",
            "Link previews",
            "Previews are made on your device. Nobody else learns which links you share.",
            Some(Icon::Link),
            s.link_previews,
            |s, on| s.link_previews = on,
        ));

        let body = column()
            .child(div().pt_4().child(group(
                [open_row(
                    "privacy-centre",
                    "What Songbird can see",
                    "In plain words: what our servers know, and what they never see.",
                    Some(Icon::ShieldCheck),
                    |window, cx| you::open(Setting::WhatSongbirdSees, window, cx),
                )],
                INSET_TILE,
                l,
            )))
            .child(section_title("Who can see my personal info", l))
            .child(group(
                [
                    value_row("privacy-last-seen", "Last seen and online", Some(Icon::Eye), audience(s.last_seen), |_, cx| {
                        nav::push("privacy-last-seen", last_seen(cx), cx);
                    }),
                    value_row("privacy-photo", "Profile photo", Some(Icon::User), audience(s.photo), |_, cx| {
                        nav::push("privacy-photo", audience_page(Part::Photo, cx), cx);
                    }),
                    value_row("privacy-about", "About", Some(Icon::Info), audience(s.about), |_, cx| {
                        nav::push("privacy-about", audience_page(Part::About, cx), cx);
                    }),
                    value_row("privacy-status", "Status", Some(Icon::Smile), audience(s.status), |_, cx| {
                        nav::push("privacy-status", audience_page(Part::Status, cx), cx);
                    }),
                    value_row("privacy-presence", "Presence and nudges", Some(Icon::Zap), presence_label(self.presence), |_, cx| {
                        nav::push("presence", presence(cx), cx);
                    }),
                ],
                INSET_TILE,
                l,
            ))
            .child(footnote(
                "Your profile is end\u{2011}to\u{2011}end encrypted. These choices decide who gets the key to read it.",
                l,
            ))
            .child(div().pt_4().child(group(
                [
                    switch_row(
                        "privacy-receipts",
                        "Read receipts",
                        "When it's off, you don't send or see read receipts, except in groups.",
                        None,
                        s.read_receipts,
                        |s, on| s.read_receipts = on,
                    ),
                    switch_row(
                        "privacy-typing",
                        "Typing indicators",
                        "When it's off, people don't see when you're typing, and you don't see when they are.",
                        None,
                        s.typing_indicators,
                        |s, on| s.typing_indicators = on,
                    ),
                ],
                INSET_PLAIN,
                l,
            )))
            .child(section_title("Messages and groups", l))
            .child(group(
                [
                    value_row("privacy-groups", "Groups", Some(Icon::Users), audience(s.groups_add), |_, cx| {
                        nav::push("privacy-groups", groups_add(cx), cx);
                    }),
                    value_row(
                        "privacy-requests",
                        "Message requests",
                        Some(Icon::Chats),
                        if s.message_requests { "Everyone" } else { "Nobody" },
                        |_, cx| nav::push("privacy-requests", message_requests(cx), cx),
                    ),
                    switch_row(
                        "privacy-discoverable",
                        "Find me by username",
                        "When it's off, people can still reach you with your username link or QR code.",
                        Some(Icon::AtSign),
                        s.discoverable,
                        |s, on| s.discoverable = on,
                    ),
                    value_row(
                        "privacy-timer",
                        "Default message timer",
                        Some(Icon::Timer),
                        timer_label(s.default_timer),
                        |_, cx| nav::push("privacy-timer", default_timer(cx), cx),
                    ),
                    value_row("privacy-blocked", "Blocked contacts", Some(Icon::Ban), blocked_label, move |window, cx| {
                        let page = blocked_page(blocked.clone(), window, cx);
                        nav::push("privacy-blocked", page, cx);
                    }),
                ],
                INSET_TILE,
                l,
            ))
            .child(section_title("On this device", l))
            .child(group(device, INSET_TILE, l))
            .child(section_title("Advanced", l))
            .child(group(
                [
                    // Every call's media goes through Songbird's call server (D-0177): the
                    // other person never sees this device's address, so there is nothing to
                    // turn on (D-0220).
                    row("privacy-ip", "IP address in calls")
                        .tile(Icon::Shield)
                        .subtitle("Calls always go through Songbird's servers, so the people you call never see your IP address.")
                        .into_any_element(),
                    switch_row(
                        "privacy-crash",
                        "Send crash reports",
                        "Off by default. Reports are scrubbed on your device before sending: no messages, names or numbers.",
                        Some(Icon::Alert),
                        s.crash_reports,
                        |s, on| s.crash_reports = on,
                    ),
                    value_row(
                        "privacy-proxy",
                        "Proxy",
                        Some(Icon::Globe),
                        if s.proxy.is_some() { "On" } else { "Off" },
                        |window, cx| you::open(Setting::Server, window, cx),
                    ),
                    switch_row(
                        "privacy-sealed-only",
                        "Only send sealed",
                        "Songbird hides who sent each message from its servers when it can, and Message info says when it couldn't. With this on, what can't be hidden isn't sent: message requests, channel posts and nudges included.",
                        Some(Icon::Shield),
                        s.sealed_only,
                        |s, on| s.sealed_only = on,
                    ),
                ],
                INSET_TILE,
                l,
            ));
        frame("privacy", "Privacy", Vec::new(), body, window, cx)
    }
}

/// Which piece of the profile an audience page is for.
#[derive(Clone, Copy)]
enum Part {
    Photo,
    About,
    Status,
}

impl Part {
    const fn of(self, s: &Settings) -> Audience {
        match self {
            Part::Photo => s.photo,
            Part::About => s.about,
            Part::Status => s.status,
        }
    }

    fn set(self, s: &mut Settings, a: Audience) {
        match self {
            Part::Photo => s.photo = a,
            Part::About => s.about = a,
            Part::Status => s.status = a,
        }
    }
}

/// Who sees one piece of the profile.
fn audience_page(part: Part, cx: &mut App) -> AnyView {
    let (key, title, heading) = match part {
        Part::Photo => (
            "privacy-photo",
            "Profile photo",
            "Who can see my profile photo",
        ),
        Part::About => ("privacy-about", "About", "Who can see my about"),
        Part::Status => ("privacy-status", "Status", "Who can see my custom status"),
    };
    simple(
        key,
        title,
        move |l, _, cx| {
            let now = part.of(&settings(cx));
            column()
                .child(section_title(heading, l))
                .child(group(
                    SEEING.iter().enumerate().map(|(i, a)| {
                        let a = *a;
                        radio_row(("audience", i), audience(a), "", now == a, move |s| part.set(s, a))
                    }),
                    INSET_PLAIN,
                    l,
                ))
                .child(footnote(
                    "Changing who can see it gives your profile a new key, so people you take off can't read what you change next.",
                    l,
                ))
        },
        cx,
    )
}

/// Last seen and online, with "Same as last seen".
fn last_seen(cx: &mut App) -> AnyView {
    simple(
        "privacy-last-seen",
        "Last seen and online",
        |l, _, cx| {
            let s = settings(cx);
            let same = s.online_same_as_last_seen;
            column()
                .child(section_title("Who can see my last seen", l))
                .child(group(
                    SEEING.iter().enumerate().map(|(i, a)| {
                        let a = *a;
                        radio_row(("last-seen", i), audience(a), "", s.last_seen == a, move |s| {
                            s.last_seen = a;
                            if s.online_same_as_last_seen {
                                s.online = a;
                            }
                        })
                    }),
                    INSET_PLAIN,
                    l,
                ))
                .child(section_title("Who can see when I'm online", l))
                .child(group(
                    [
                        radio_row("online-contacts", "My contacts", "", !same, |s| {
                            s.online_same_as_last_seen = false;
                            s.online = Audience::Contacts;
                        }),
                        radio_row("online-same", "Same as last seen", "", same, |s| {
                            s.online_same_as_last_seen = true;
                            s.online = s.last_seen;
                        }),
                    ],
                    INSET_PLAIN,
                    l,
                ))
                .child(footnote(
                    "If you don't share your last seen and online, you won't see other people's.",
                    l,
                ))
                .child(div().px_4().pt_4().child(banner(
                    Tone::Info,
                    Icon::EyeOff,
                    "To look offline for a while, set your presence to Invisible. Nothing is sent while you're invisible.",
                    l,
                )))
        },
        cx,
    )
}

/// Who can add me to groups (the server checks it).
fn groups_add(cx: &mut App) -> AnyView {
    simple(
        "privacy-groups",
        "Groups",
        |l, _, cx| {
            let now = settings(cx).groups_add;
            column()
                .child(section_title("Who can add me to groups", l))
                .child(group(
                    [Audience::Everyone, Audience::Contacts, Audience::Nobody]
                        .into_iter()
                        .enumerate()
                        .map(|(i, a)| {
                            let note = if a == Audience::Nobody {
                                "Contacts send you an invitation you can accept."
                            } else {
                                ""
                            };
                            radio_row(("groups-add", i), audience(a), note, now == a, move |s| s.groups_add = a)
                        }),
                    INSET_PLAIN,
                    l,
                ))
                .child(footnote(
                    "Songbird's servers refuse adds from people who aren't your contacts, so this holds even if someone's app ignores it.",
                    l,
                ))
        },
        cx,
    )
}

/// Who can send me message requests (the server checks it).
fn message_requests(cx: &mut App) -> AnyView {
    simple(
        "privacy-requests",
        "Message requests",
        |l, _, cx| {
            let everyone = settings(cx).message_requests;
            column()
                .child(section_title("Who can send me message requests", l))
                .child(group(
                    [
                        radio_row("requests-everyone", "Everyone", "", everyone, |s| s.message_requests = true),
                        radio_row("requests-nobody", "Nobody", "Only your contacts can reach you.", !everyone, |s| {
                            s.message_requests = false;
                        }),
                    ],
                    INSET_PLAIN,
                    l,
                ))
                .child(footnote(
                    "A request shows you who it's from before you open it. Blocked people never reach you either way.",
                    l,
                ))
        },
        cx,
    )
}

/// The timer new chats start with.
fn default_timer(cx: &mut App) -> AnyView {
    simple(
        "privacy-timer",
        "Default message timer",
        |l, _, cx| {
            let now = settings(cx).default_timer;
            column()
                .child(
                    div()
                        .px_6()
                        .pt_6()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_3()
                        .child(hero_icon(Icon::Timer, l))
                        .child(
                            small(
                                "Start new chats with disappearing messages. Messages vanish from every device after the time you pick.",
                                l,
                            )
                            .max_w(gpui_kit::px(420.))
                            .text_center(),
                        ),
                )
                .child(section_title("Message timer", l))
                .child(group(
                    TIMERS.iter().enumerate().map(|(i, (timer, label))| {
                        let timer = *timer;
                        radio_row(("timer", i), *label, "", now == timer, move |s| s.default_timer = timer)
                    }),
                    INSET_PLAIN,
                    l,
                ))
                .child(footnote(
                    "Your existing chats keep their timer. Anyone in a chat can still save what they see.",
                    l,
                ))
        },
        cx,
    )
}

/// Blocked contacts: unblock, or block someone you've chatted with.
struct BlockedPage {
    blocked: Entity<Blocked>,
    _subscriptions: Vec<Subscription>,
}

fn blocked_page(blocked: Entity<Blocked>, _window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let subscriptions = vec![
            cx.observe(&blocked, |_, _, cx| cx.notify()),
            cx.observe(&model(cx), |_, _, cx| cx.notify()),
        ];
        BlockedPage {
            blocked,
            _subscriptions: subscriptions,
        }
    })
    .into()
}

impl BlockedPage {
    fn unblock(&mut self, account: [u8; 16], cx: &mut Context<Self>) {
        let blocked = self.blocked.clone();
        run(
            cx,
            move |core| async move { core.unblock(account).await },
            move |_, answer: Result<(), CoreError>, cx| match answer {
                Ok(()) => {
                    toast::show("Unblocked", cx);
                    blocked.update(cx, Blocked::load);
                }
                Err(e) => toast::show(e.to_string(), cx),
            },
        );
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let blocked = self.blocked.clone();
        let exclude = blocked
            .read(cx)
            .list
            .iter()
            .flatten()
            .map(|(account, _)| *account)
            .collect();
        pick_person(
            "Block someone",
            exclude,
            ("No one to block", "People you chat with show here."),
            move |account, name, window, cx| {
                crate::design::overlay::close_sheet(window, cx);
                let blocked = blocked.clone();
                crate::core::model::send(
                    cx,
                    move |core| async move { core.block(account).await },
                    move |answer: Result<(), CoreError>, cx| match answer {
                        Ok(()) => {
                            toast::show(format!("{name} is blocked"), cx);
                            blocked.update(cx, Blocked::load);
                        }
                        Err(e) => toast::show(e.to_string(), cx),
                    },
                );
            },
            window,
            cx,
        );
    }
}

impl Render for BlockedPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let list = self.blocked.read(cx).list.clone();
        // The server lets a linked device block, which tightens, and keeps unblocking, which
        // loosens, for the phone: a computer someone else got into can't let a person back in.
        let main = core(cx).is_main_device();
        let mut body = column();
        if let Some(list) = list {
            if list.is_empty() {
                body = body.child(empty_state(
                    Icon::Ban,
                    "No one is blocked",
                    "Blocked people can't call you or send you messages. They aren't told you blocked them.",
                    None,
                    l,
                ));
            } else {
                let rows: Vec<AnyElement> =
                    list.iter()
                        .map(|(account, known)| {
                            let account = *account;
                            let name = blocked_name(account, known, cx);
                            let r = row(account_id("blocked", &account), name.clone())
                                .lead(avatar(account, &name, 36., l, cx));
                            if main {
                                r.trailing(
                                    button(account_id("unblock", &account), "Unblock")
                                        .outline()
                                        .small()
                                        .spoken(format!("Unblock {name}"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.unblock(account, cx)
                                        })),
                                )
                                .into_any_element()
                            } else {
                                r.into_any_element()
                            }
                        })
                        .collect();
                body = body.child(div().pt_4().child(group(rows, INSET_AVATAR, l)));
                if !main {
                    body = body.child(footnote(
                        "To unblock someone, use Songbird on your phone. A linked computer can block, but only your phone can unblock.",
                        l,
                    ));
                }
            }
        }
        body = body
            .child(
                div().px_4().pt_4().flex().child(
                    button("block-someone", "Block someone")
                        .outline()
                        .icon(Icon::Plus)
                        .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx))),
                ),
            )
            .child(footnote(
                "Blocking is kept on your devices. Songbird's servers only keep a code that drops their message requests, not who you blocked.",
                l,
            ));
        frame(
            "privacy-blocked",
            "Blocked contacts",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

/// Presence and nudges (SET-20): this account's presence, whether anyone may nudge it, and
/// the people nudges are off for. The core enforces both ways: a nudge ruled out is dropped
/// as it arrives, and this account can't nudge someone it turned them off for.
struct PresencePage {
    presence: PresenceChoice,
    off: Vec<[u8; 16]>,
    _model: Subscription,
}

/// The Presence and nudges page.
pub(super) fn presence(cx: &mut App) -> AnyView {
    cx.new(|cx| {
        follow(
            cx,
            core(cx).presence().changes(),
            |this: &mut PresencePage, v, _| this.presence = v,
        );
        let mut this = PresencePage {
            presence: core(cx).presence().get(),
            off: Vec::new(),
            _model: cx.observe(&model(cx), |_, _, cx| cx.notify()),
        };
        this.reload(cx);
        this
    })
    .into()
}

const PRESENCES: [(PresenceChoice, &str); 4] = [
    (
        PresenceChoice::Online,
        "Contacts you allow see you're here.",
    ),
    (
        PresenceChoice::Away,
        "When you're idle, or when you choose it.",
    ),
    (PresenceChoice::Busy, "Nudges and call sounds stay quiet."),
    (
        PresenceChoice::Invisible,
        "You look offline. Your last seen stops updating.",
    ),
];

impl PresencePage {
    fn reload(&mut self, cx: &mut Context<Self>) {
        run(
            cx,
            |core| async move { core.nudges_off().await },
            |this, off, cx| {
                if let Ok(off) = off {
                    this.off = off;
                    cx.notify();
                }
            },
        );
    }

    fn choose(&mut self, choice: PresenceChoice, cx: &mut Context<Self>) {
        if choice == self.presence {
            return;
        }
        run(
            cx,
            move |core| async move { core.set_presence(choice).await },
            move |_, answer: Result<(), CoreError>, cx| match answer {
                Ok(()) if choice == PresenceChoice::Invisible => {
                    toast::show("You're invisible. You can still chat.", cx);
                }
                Ok(()) => {}
                Err(e) => toast::show(e.to_string(), cx),
            },
        );
    }

    /// Turns nudges with `account` on or off: a synced record the core keeps and obeys.
    fn set(&mut self, account: [u8; 16], on: bool, cx: &mut Context<Self>) {
        let name = name_of(account, cx).unwrap_or_default();
        match core(cx).set_chat_nudges(account, on) {
            Ok(()) => {
                if on {
                    self.off.retain(|a| *a != account);
                } else if !self.off.contains(&account) {
                    self.off.push(account);
                }
                toast::show(
                    if on {
                        format!("Nudges from {name} are on")
                    } else {
                        format!("Nudges from {name} are off")
                    },
                    cx,
                );
                cx.notify();
            }
            Err(e) => toast::show(e.to_string(), cx),
        }
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let mut exclude: std::collections::HashSet<[u8; 16]> = self.off.iter().copied().collect();
        // Blocked people can't nudge anyway.
        exclude.extend(blocked_chats(model(cx).read(cx)));
        pick_person(
            "Turn off nudges from",
            exclude,
            (
                "No one to choose",
                "Nudges come only from people you chat with, and they're all here already.",
            ),
            move |account, _, window, cx| {
                crate::design::overlay::close_sheet(window, cx);
                let _gone = this.update(cx, |this, cx| this.set(account, false, cx));
            },
            window,
            cx,
        );
    }
}

impl Render for PresencePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let allow = settings(cx).nudges;
        let mut body = column()
            .child(section_title("My presence", l))
            .child(group(
                PRESENCES.iter().enumerate().map(|(i, (choice, note))| {
                    let choice = *choice;
                    row(("presence", i), presence_label(choice))
                        .subtitle(*note)
                        .radio(self.presence == choice)
                        .on_click(cx.listener(move |this, _, _, cx| this.choose(choice, cx)))
                        .into_any_element()
                }),
                INSET_PLAIN,
                l,
            ))
            .child(footnote(
                "Presence is sent encrypted, only to the contacts your Last seen setting allows. Songbird's servers never show anyone that you're online.",
                l,
            ))
            .child(section_title("Nudges", l))
            .child(group(
                [switch_row(
                    "nudges-allow",
                    "Allow nudges",
                    "A nudge shakes the chat to get someone's attention. Off means nobody can nudge you, and you can't nudge anyone.",
                    Some(Icon::Zap),
                    allow,
                    |s, on| s.nudges = on,
                )],
                INSET_TILE,
                l,
            ));
        if allow {
            body = body.child(section_title("Nudges off for", l));
            if self.off.is_empty() {
                body = body.child(footnote("No one. Everyone you chat with can nudge you.", l));
            } else {
                let names: HashMap<[u8; 16], String> = people(cx).into_iter().collect();
                let rows: Vec<AnyElement> = self
                    .off
                    .iter()
                    .map(|account| {
                        let account = *account;
                        let name = names.get(&account).cloned().unwrap_or_default();
                        row(account_id("nudges-off", &account), name.clone())
                            .lead(avatar(account, &name, 36., l, cx))
                            .trailing(
                                button(account_id("nudges-allow", &account), "Allow")
                                    .outline()
                                    .small()
                                    .spoken(format!("Allow nudges from {name}"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set(account, true, cx)
                                    })),
                            )
                            .into_any_element()
                    })
                    .collect();
                body = body.child(group(rows, INSET_AVATAR, l));
            }
            body = body
                .child(
                    div().px_4().pt_3().flex().child(
                        button("nudges-pick", "Turn off for someone")
                            .outline()
                            .icon(Icon::BellOff)
                            .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx))),
                    ),
                )
                .child(footnote(
                    "They aren't told. Their nudges just don't reach you, and you can't nudge them.",
                    l,
                ));
        }
        frame(
            "presence",
            "Presence and nudges",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}
