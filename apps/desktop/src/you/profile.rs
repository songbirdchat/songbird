//! Profile: the photo, the name and about, the username with its link and QR code,
//! the links on the profile; and the status sheet.

use std::path::PathBuf;
use std::time::Duration;

use chrono::{Local, NaiveDateTime};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyView, AnyWindowHandle, App, Context, Entity, ExternalPaths, PathPromptOptions,
    Role, SharedString, Subscription, Task, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{
    Audience, CoreError, MAX_ABOUT_CHARS, MAX_STATUS_CHARS, check_username, valid_link,
};

use super::list::{status_words, until_label};
use super::parts::{change_settings, copy, pill, suggestion};
use crate::core::model::{AppModel, model, run};
use crate::core::picture::avatar_jpeg;
use crate::design::overlay;
use crate::design::parts::Spoken as _;
use crate::design::qr::qr_code;
use crate::design::time::now_ms;
use crate::design::{
    INSET_PLAIN, INSET_TILE, Icon, Tone, avatar, banner, button, caption, card, footnote, group,
    icon_btn, labelled_field, look, ring, row, section_title, small, text, toast,
};
use crate::shell::page::page;

/// The longest name the profile takes (NSH's and the phones' limit).
const MAX_NAME: usize = 25;
/// The most links a profile carries, and the longest one.
const MAX_LINKS: usize = 5;
const MAX_LINK_CHARS: usize = 256;

/// The Profile page.
struct Profile {
    model: Entity<AppModel>,
    name: Entity<InputState>,
    about: Entity<InputState>,
    username: Entity<InputState>,
    new_link: Entity<InputState>,
    /// The username link kept on this device, once asked for.
    link: Option<String>,
    link_busy: bool,
    show_qr: bool,
    /// Waits for the typing to stop, then saves the name and about.
    save: Option<Task<()>>,
    /// What the name and about last said: "Saved", or why not.
    saved: Option<SharedString>,
    name_problem: Option<SharedString>,
    /// Why the username can't be had, and the words it was said about.
    username_problem: Option<(String, SharedString)>,
    username_busy: bool,
    /// Why the link can't be added, and the words it was said about.
    link_problem: Option<(String, SharedString)>,
    photo_busy: bool,
    _subscriptions: Vec<Subscription>,
}

/// The Profile page, new.
pub fn build(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let model = model(cx);
        let profile = model.read(cx).profile.clone();
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Your name")
                .default_value(profile.name.clone())
                .validate(|s, _| s.chars().count() <= MAX_NAME)
        });
        let about = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("A few words about you")
                .default_value(profile.about.clone())
                .validate(|s, _| s.chars().count() <= MAX_ABOUT_CHARS)
        });
        let username = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("e.g. ana.popescu")
                .default_value(profile.username.clone().unwrap_or_default())
                .validate(|s, _| s.chars().count() <= 33)
        });
        let new_link = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://")
                .validate(|s, _| s.chars().count() <= MAX_LINK_CHARS)
        });
        let typed = |this: &mut Profile,
                     _: Entity<InputState>,
                     event: &InputEvent,
                     cx: &mut Context<Profile>| {
            if matches!(event, InputEvent::Change) {
                this.typed(cx);
            }
        };
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe(&name, typed),
            cx.subscribe(&about, typed),
            cx.subscribe(
                &username,
                |this: &mut Profile, _, event: &InputEvent, cx| match event {
                    // Only new words clear the problem: the field also says Change when it
                    // merely settles what was typed (on Enter, or when it loses the focus).
                    InputEvent::Change => {
                        if stale(&this.username_problem, this.typed_username(cx)) {
                            this.username_problem = None;
                            cx.notify();
                        }
                    }
                    InputEvent::PressEnter { .. } => this.claim(cx),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &new_link,
                window,
                |this: &mut Profile, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        if stale(&this.link_problem, this.typed_link(cx)) {
                            this.link_problem = None;
                            cx.notify();
                        }
                    }
                    InputEvent::PressEnter { .. } => this.add_link(window, cx),
                    _ => {}
                },
            ),
        ];
        run(
            cx,
            |core| async move { core.username_link().await },
            |this: &mut Profile, link, cx| {
                this.link = link.ok().flatten();
                cx.notify();
            },
        );
        Profile {
            model,
            name,
            about,
            username,
            new_link,
            link: None,
            link_busy: false,
            show_qr: false,
            save: None,
            saved: None,
            name_problem: None,
            username_problem: None,
            username_busy: false,
            link_problem: None,
            photo_busy: false,
            _subscriptions: subscriptions,
        }
    })
    .into()
}

impl Profile {
    /// The name or about changed: saved once the typing has stopped for a moment.
    fn typed(&mut self, cx: &mut Context<Self>) {
        self.saved = None;
        self.name_problem = None;
        self.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(900))
                .await;
            let _gone = this.update(cx, |this, cx| this.save_now(cx));
        }));
        cx.notify();
    }

    fn save_now(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        let about = self.about.read(cx).value().trim().to_owned();
        if name.is_empty() {
            self.name_problem = Some("Your name can't be empty.".into());
            cx.notify();
            return;
        }
        let now = &self.model.read(cx).profile;
        if now.name == name && now.about == about {
            return;
        }
        run(
            cx,
            |core| async move { core.set_profile(name, about).await },
            |this, saved: Result<(), CoreError>, cx| {
                this.saved = Some(match saved {
                    Ok(()) => "Saved".into(),
                    Err(e) => format!("Couldn't save: {e}").into(),
                });
                cx.notify();
            },
        );
    }

    /// Asks for a picture file and makes it the photo.
    fn choose_photo(&mut self, cx: &mut Context<Self>) {
        if self.photo_busy {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose photo".into()),
        });
        cx.spawn(async move |this, cx| {
            let path = picked
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|mut p| p.pop());
            if let Some(path) = path {
                let _gone = this.update(cx, |this, cx| this.use_photo(path, cx));
            }
        })
        .detach();
    }

    /// Makes the picture in `path` the photo: cropped to a square and made small off the
    /// main thread, then uploaded sealed.
    fn use_photo(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.photo_busy {
            return;
        }
        self.photo_busy = true;
        cx.notify();
        let made = cx.background_executor().spawn(async move {
            std::fs::read(&path)
                .ok()
                .and_then(|bytes| avatar_jpeg(&bytes))
        });
        cx.spawn(async move |this, cx| {
            let jpeg = made.await;
            let _gone = this.update(cx, |this, cx| match jpeg {
                Some(jpeg) => run(
                    cx,
                    |core| async move { core.set_avatar(jpeg).await },
                    |this: &mut Profile, set: Result<(), CoreError>, cx| {
                        this.photo_busy = false;
                        match set {
                            Ok(()) => toast::show("Photo updated", cx),
                            Err(e) => toast::show(format!("Couldn't set your photo: {e}"), cx),
                        }
                        cx.notify();
                    },
                ),
                None => {
                    this.photo_busy = false;
                    toast::show("Songbird can't use that file as a photo. Choose a JPEG, PNG, GIF or WebP picture.", cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn remove_photo(&mut self, cx: &mut Context<Self>) {
        self.photo_busy = true;
        cx.notify();
        run(
            cx,
            |core| async move { core.remove_avatar().await },
            |this, removed: Result<(), CoreError>, cx| {
                this.photo_busy = false;
                match removed {
                    Ok(()) => toast::show("Photo removed", cx),
                    Err(e) => toast::show(format!("Couldn't remove your photo: {e}"), cx),
                }
                cx.notify();
            },
        );
    }

    /// The username typed, without the @ people put before it.
    fn typed_username(&self, cx: &App) -> String {
        self.username
            .read(cx)
            .value()
            .trim()
            .trim_start_matches('@')
            .to_owned()
    }

    /// Claims the username typed.
    fn claim(&mut self, cx: &mut Context<Self>) {
        let name = self.typed_username(cx);
        if self.username_busy || name.is_empty() {
            return;
        }
        if self.model.read(cx).profile.username.as_deref() == Some(name.as_str()) {
            return;
        }
        if let Err(why) = check_username(&name) {
            self.username_problem = Some((name, why.into()));
            cx.notify();
            return;
        }
        self.username_busy = true;
        cx.notify();
        let had_link = self.link.is_some();
        run(
            cx,
            move |core| async move {
                core.claim_username(name).await?;
                // The link seals the username: the old one would lead to the old name.
                if had_link {
                    return core.make_username_link().await.map(Some);
                }
                Ok(None)
            },
            |this, claimed: Result<Option<String>, CoreError>, cx| {
                this.username_busy = false;
                match claimed {
                    Ok(Some(link)) => {
                        this.link = Some(link);
                        toast::show("Username saved. New username link made.", cx);
                    }
                    Ok(None) => toast::show("Username saved", cx),
                    Err(e) => {
                        this.username_problem =
                            Some((this.typed_username(cx), e.to_string().into()))
                    }
                }
                cx.notify();
            },
        );
    }

    /// Makes the username link, or makes it again.
    fn make_link(&mut self, told: &'static str, cx: &mut Context<Self>) {
        if self.link_busy {
            return;
        }
        self.link_busy = true;
        cx.notify();
        run(
            cx,
            |core| async move { core.make_username_link().await },
            move |this, made: Result<String, CoreError>, cx| {
                this.link_busy = false;
                match made {
                    Ok(link) => {
                        this.link = Some(link);
                        toast::show(told, cx);
                    }
                    Err(e) => toast::show(format!("Couldn't make the link: {e}"), cx),
                }
                cx.notify();
            },
        );
    }

    /// Changes the profile's links to `links`.
    fn set_links(&mut self, links: Vec<String>, cx: &mut Context<Self>) {
        let page = cx.weak_entity();
        change_settings(
            cx,
            move |s| s.links = links,
            move |set, cx| {
                if let Err(e) = set {
                    let _gone = page.update(cx, |this, cx| {
                        this.link_problem = Some((this.typed_link(cx), e.to_string().into()));
                        cx.notify();
                    });
                }
            },
        );
    }

    /// The link being typed, trimmed.
    fn typed_link(&self, cx: &App) -> String {
        self.new_link.read(cx).value().trim().to_owned()
    }

    fn add_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.typed_link(cx);
        if link.is_empty() {
            return;
        }
        let mut links = self.model.read(cx).settings.links.clone();
        let why: Option<SharedString> = if links.len() >= MAX_LINKS {
            Some(format!("A profile carries at most {MAX_LINKS} links.").into())
        } else if !valid_link(&link) {
            Some("That isn't a link, like https://example.org".into())
        } else if links.contains(&link) {
            Some("That link is already on your profile.".into())
        } else {
            None
        };
        if let Some(why) = why {
            self.link_problem = Some((link, why));
        } else {
            links.push(link);
            self.set_links(links, cx);
            self.new_link
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        cx.notify();
    }
}

impl Render for Profile {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (me, profile, links) = {
            let m = self.model.read(cx);
            (
                m.me().unwrap_or_default(),
                m.profile.clone(),
                m.settings.links.clone(),
            )
        };
        let shown_name = if profile.name.trim().is_empty() {
            "You"
        } else {
            profile.name.as_str()
        };

        // The photo.
        let photo = div()
            .pt_4()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .child(
                div()
                    .id("profile-photo")
                    .role(Role::Image)
                    .aria_label(if profile.avatar.is_some() {
                        "Your photo"
                    } else {
                        "No photo yet"
                    })
                    .rounded_full()
                    .drag_over::<ExternalPaths>(move |s, _, _, _| s.shadow(ring(l)))
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                        if let Some(path) = paths.paths().first() {
                            this.use_photo(path.clone(), cx);
                        }
                    }))
                    .child(avatar(me, shown_name, 96., l, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_2()
                    .child(
                        button(
                            "profile-photo-choose",
                            if self.photo_busy {
                                "Working…"
                            } else if profile.avatar.is_some() {
                                "Change photo"
                            } else {
                                "Add a photo"
                            },
                        )
                        .outline()
                        .small()
                        .disabled(self.photo_busy)
                        .on_click(cx.listener(|this, _, _, cx| this.choose_photo(cx))),
                    )
                    .when(profile.avatar.is_some(), |el| {
                        el.child(
                            button("profile-photo-remove", "Remove photo")
                                .ghost()
                                .small()
                                .disabled(self.photo_busy)
                                .on_click(cx.listener(|this, _, _, cx| this.remove_photo(cx))),
                        )
                    }),
            );

        // Name and about.
        let name_count = self.name.read(cx).value().chars().count();
        let about_count = self.about.read(cx).value().chars().count();
        let names = div()
            .px_4()
            .pt_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(labelled_field(
                &self.name,
                "Name",
                Some(
                    format!("The people you talk to see this name. {name_count} of {MAX_NAME}")
                        .into(),
                ),
                self.name_problem.clone(),
                l,
            ))
            .child(labelled_field(
                &self.about,
                "About",
                Some(format!("{about_count} of {MAX_ABOUT_CHARS}").into()),
                None,
                l,
            ))
            .children(self.saved.clone().map(|note| caption(note, l)));

        // The username.
        let typed = self.typed_username(cx);
        let live_problem = if typed.is_empty() {
            None
        } else {
            check_username(&typed).err()
        };
        let same = profile.username.as_deref() == Some(typed.as_str());
        let username = div()
            .px_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(labelled_field(
                &self.username,
                "Username",
                Some("People find you only with your exact username or your link. There's no search.".into()),
                self.username_problem.clone().map(|(_, why)| why).or_else(|| live_problem.map(Into::into)),
                l,
            ))
            .child(
                div().flex().child(
                    button(
                        "profile-username-save",
                        if self.username_busy { "Saving…" } else { "Save username" },
                    )
                    .primary()
                    .small()
                    .disabled(self.username_busy || typed.is_empty() || same || live_problem.is_some())
                    .on_click(cx.listener(|this, _, _, cx| this.claim(cx))),
                ),
            );

        // The username's link.
        let link_part: Option<AnyElement> = profile.username.as_ref().map(|_| match &self.link {
            Some(link) => {
                let (to_copy, to_show) = (link.clone(), link.clone());
                let mut plate = card(l)
                    .mx_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .id("profile-link")
                            .spoken("Your username link")
                            .child(text(link.clone(), dt::font::SMALL, 18., l.p.muted_foreground).truncate()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                button("profile-link-copy", "Copy link")
                                    .outline()
                                    .small()
                                    .icon(Icon::Copy)
                                    .on_click(move |_, _, cx| copy(to_copy.clone(), "Username link copied", cx)),
                            )
                            .child(
                                button(
                                    "profile-link-qr",
                                    if self.show_qr { "Hide QR code" } else { "Show QR code" },
                                )
                                .outline()
                                .small()
                                .icon(Icon::QrCode)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_qr = !this.show_qr;
                                    cx.notify();
                                })),
                            )
                            .child(
                                button("profile-link-reset", if self.link_busy { "Resetting…" } else { "Reset link" })
                                    .ghost()
                                    .small()
                                    .disabled(self.link_busy)
                                    .on_click(cx.listener(|_, _, window, cx| {
                                        let this = cx.weak_entity();
                                        overlay::confirm(
                                            "Reset your username link?",
                                            "Your old link and QR code stop working. People who already have you as a contact aren't affected.",
                                            "Reset link",
                                            window,
                                            cx,
                                            move |_, cx| {
                                                let _gone = this.update(cx, |this, cx| {
                                                    this.make_link("New username link made", cx);
                                                });
                                            },
                                        );
                                    })),
                            ),
                    );
                if self.show_qr {
                    plate = plate.children(
                        qr_code(&to_show, 200., "QR code of your username link", l)
                            .map(|code| div().flex().justify_center().child(code)),
                    );
                }
                plate.into_any_element()
            }
            None => div()
                .mx_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(small(
                    "A link and a QR code let someone start a chat with you without typing your username. Songbird's servers can't read the username inside it.",
                    l,
                ))
                .child(banner(
                    Tone::Info,
                    Icon::Info,
                    "If you already made a link on your phone, making one here replaces it: the phone's link and QR code stop working.",
                    l,
                ))
                .child(
                    div().flex().child(
                        button("profile-link-make", if self.link_busy { "Making…" } else { "Make a link" })
                            .outline()
                            .small()
                            .icon(Icon::Link)
                            .disabled(self.link_busy)
                            .on_click(cx.listener(|this, _, _, cx| this.make_link("Username link made", cx))),
                    ),
                )
                .into_any_element(),
        });

        // The status.
        let status = profile.status.clone().filter(|s| s.live_at(now_ms()));
        let mut status_row = row(
            "profile-status",
            if status.is_some() {
                "Change status"
            } else {
                "Set a status"
            },
        )
        .tile(Icon::Smile)
        .chevron()
        .on_click(|_, window, cx| status_sheet(window, cx));
        if let Some(status) = &status {
            status_row = status_row.subtitle(status_words(status));
        }

        // The links on the profile.
        let link_rows: Vec<AnyElement> = links
            .iter()
            .enumerate()
            .map(|(i, link)| {
                let all = links.clone();
                row(("profile-link-row", i), link.clone())
                    .trailing(
                        icon_btn(
                            ("profile-link-remove", i),
                            Icon::Close,
                            format!("Remove {link}"),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut next = all.clone();
                            next.remove(i);
                            this.set_links(next, cx);
                        })),
                    )
                    .into_any_element()
            })
            .collect();
        let can_add = links.len() < MAX_LINKS;
        let new_empty = self.new_link.read(cx).value().trim().is_empty();

        let mut body = div()
            .flex()
            .flex_col()
            .child(photo)
            .child(names)
            .child(section_title("Username", l))
            .child(username);
        if let Some(link_part) = link_part {
            body = body
                .child(section_title("Username link", l))
                .child(link_part);
        }
        body = body
            .child(section_title("Status", l))
            .child(group([status_row.into_any_element()], INSET_TILE, l))
            .child(section_title("Links", l));
        if !link_rows.is_empty() {
            body = body.child(group(link_rows, INSET_PLAIN, l));
        }
        if can_add {
            body = body.child(
                div()
                    .px_4()
                    .pt_3()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(labelled_field(
                        &self.new_link,
                        "Add a link",
                        Some("Your website or another profile. The people who can see your about see your links.".into()),
                        self.link_problem.clone().map(|(_, why)| why),
                        l,
                    ))
                    .child(
                        div().flex().child(
                            button("profile-link-add", "Add link")
                                .outline()
                                .small()
                                .icon(Icon::Plus)
                                .disabled(new_empty)
                                .on_click(cx.listener(|this, _, window, cx| this.add_link(window, cx))),
                        ),
                    ),
            );
        } else {
            body = body.child(footnote(
                format!("A profile carries at most {MAX_LINKS} links. Remove one to add another."),
                l,
            ));
        }
        page("Profile", "Profile", Vec::new(), body, window, cx)
    }
}

// --- The status sheet ---

/// The emoji a status can carry, with what a screen reader says for each.
const EMOJI: [(&str, &str); 8] = [
    ("💬", "Speech bubble"),
    ("📅", "Calendar"),
    ("💼", "Briefcase"),
    ("🏠", "House"),
    ("🚗", "Car"),
    ("🎧", "Headphones"),
    ("🌴", "Palm tree"),
    ("🤒", "Thermometer face"),
];

const PRESETS: [(&str, &str); 12] = [
    ("🌙", "Away, leave a message"),
    ("😴", "Sleeping"),
    ("💼", "At work"),
    ("✈️", "Traveling"),
    ("💪", "At the gym"),
    ("📅", "In a meeting"),
    ("🎧", "Focusing"),
    ("🚗", "On the road"),
    ("💬", "Free to chat"),
    ("🌴", "On holiday"),
    ("🤒", "Off sick"),
    ("🔋", "Low battery"),
];

const EXPIRY: [(&str, u64); 6] = [
    ("30 minutes", 30),
    ("1 hour", 60),
    ("8 hours", 480),
    ("1 day", 1440),
    ("2 days", 2880),
    ("1 week", 10080),
];

#[derive(Copy, Clone, PartialEq, Eq)]
enum End {
    Minutes(u64),
    Custom,
    Never,
}

fn custom_ms(text: &str, now: u64) -> Option<u64> {
    let time = NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M").ok()?;
    // Reject skipped and repeated local times at daylight saving boundaries.
    let ms = u64::try_from(time.and_local_timezone(Local).single()?.timestamp_millis()).ok()?;
    (ms > now).then_some(ms)
}

struct StatusSheet {
    model: Entity<AppModel>,
    words: Entity<InputState>,
    emoji: String,
    expiry: End,
    custom: Entity<InputState>,
    original: Option<(String, u64)>,
    audience: Audience,
    busy: bool,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// Opens the status sheet.
pub fn status_sheet(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = model(cx);
        let now = model
            .read(cx)
            .profile
            .status
            .clone()
            .filter(|s| s.live_at(now_ms()));
        let words = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("What's happening?")
                .default_value(now.as_ref().map(|s| s.text.clone()).unwrap_or_default())
                .validate(|s, _| s.chars().count() <= MAX_STATUS_CHARS)
        });
        let audience = if model.read(cx).settings.status == Audience::Contacts {
            Audience::Contacts
        } else {
            Audience::Nobody
        };
        let expiry = match now.as_ref().map(|s| s.expires_ms) {
            None => End::Minutes(1440),
            Some(0) => End::Never,
            Some(_) => End::Custom,
        };
        let target = now
            .as_ref()
            .map(|s| s.expires_ms)
            .filter(|ms| *ms != 0)
            .unwrap_or(now_ms() + 86_400_000);
        let date = i64::try_from(target)
            .ok()
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|t| t.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default();
        let original = (expiry == End::Custom).then(|| (date.clone(), target));
        let custom = cx.new(|cx| InputState::new(window, cx).default_value(date));
        let subscriptions = vec![
            cx.observe(&custom, |_, _, cx| cx.notify()),
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &words,
                window,
                |this: &mut StatusSheet, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        this.problem = None;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.save(window, cx),
                    _ => {}
                },
            ),
        ];
        words.update(cx, |input, cx| input.focus(window, cx));
        StatusSheet {
            model,
            words,
            emoji: now.map_or_else(|| "💬".into(), |s| s.emoji),
            expiry,
            custom,
            original,
            audience,
            busy: false,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    overlay::sheet("Status", view.into(), window, cx);
}

impl StatusSheet {
    fn expires(&self, cx: &App) -> Option<u64> {
        match self.expiry {
            End::Minutes(m) => Some(now_ms() + m * 60_000),
            End::Never => Some(0),
            End::Custom => {
                let input = self.custom.read(cx).value();
                if let Some((label, target)) = &self.original
                    && input.trim() == label
                {
                    return (*target > now_ms()).then_some(*target);
                }
                custom_ms(&input, now_ms())
            }
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.words.read(cx).value().trim().to_owned();
        if words.is_empty() || self.busy {
            return;
        }
        let Some(expires) = self.expires(cx) else {
            self.problem = Some("Enter a valid future date and time.".into());
            cx.notify();
            return;
        };
        self.busy = true;
        cx.notify();
        let (emoji, audience) = (self.emoji.clone(), self.audience);
        let handle = window.window_handle();
        run(
            cx,
            move |core| async move { core.set_status(words, emoji, expires, audience).await },
            move |this, set: Result<(), CoreError>, cx| done(this, set, "Status set", handle, cx),
        );
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let handle = window.window_handle();
        run(
            cx,
            |core| async move { core.clear_status().await },
            move |this, cleared: Result<(), CoreError>, cx| {
                done(this, cleared, "Status cleared", handle, cx)
            },
        );
    }
}

/// The core answered a change of status: the sheet closes, or says why not.
fn done(
    this: &mut StatusSheet,
    answer: Result<(), CoreError>,
    told: &'static str,
    window: AnyWindowHandle,
    cx: &mut Context<StatusSheet>,
) {
    this.busy = false;
    match answer {
        Ok(()) => {
            let _closed = window.update(cx, |_, window, cx| overlay::close_sheet(window, cx));
            toast::show(told, cx);
        }
        Err(e) => this.problem = Some(e.to_string().into()),
    }
    cx.notify();
}

impl Render for StatusSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let live = self
            .model
            .read(cx)
            .profile
            .status
            .clone()
            .is_some_and(|s| s.live_at(now_ms()));
        let text = self.words.read(cx).value();
        let empty = text.trim().is_empty() || text.trim().len() > 140 || self.expires(cx).is_none();
        let emoji = EMOJI.iter().enumerate().map(|(i, (glyph, spoken))| {
            let glyph = *glyph;
            pill(
                ("status-emoji", i),
                glyph,
                None,
                self.emoji == glyph,
                l,
                cx.listener(move |this, _, _, cx| {
                    this.emoji = glyph.to_owned();
                    cx.notify();
                }),
            )
            .aria_label(*spoken)
            .text_size(px(16.))
        });
        let presets = PRESETS.iter().enumerate().map(|(i, (glyph, words))| {
            let (glyph, words) = (*glyph, *words);
            suggestion(
                ("status-preset", i),
                format!("{glyph} {words}"),
                words,
                l,
                cx.listener(move |this, _, window, cx| {
                    this.emoji = glyph.to_owned();
                    this.words
                        .update(cx, |input, cx| input.set_value(words, window, cx));
                    cx.notify();
                }),
            )
        });
        let expiry = EXPIRY
            .into_iter()
            .map(|(label, m)| (label, End::Minutes(m)))
            .chain([("Custom", End::Custom), ("Until cleared", End::Never)])
            .enumerate()
            .map(|(i, (label, end))| {
                pill(
                    ("status-expiry", i),
                    label,
                    None,
                    self.expiry == end,
                    l,
                    cx.listener(move |this, _, _, cx| {
                        this.expiry = end;
                        this.problem = None;
                        cx.notify();
                    }),
                )
            });
        let until = match self.expires(cx) {
            Some(0) => "Until you clear it".to_owned(),
            Some(at) => format!("Until {}", until_label(at)),
            None => "Enter a future local time. Avoid ambiguous daylight saving times.".to_owned(),
        };
        let audience = [
            ("My contacts", Audience::Contacts),
            ("Nobody", Audience::Nobody),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (label, a))| {
            pill(
                ("status-audience", i),
                label,
                None,
                self.audience == a,
                l,
                cx.listener(move |this, _, _, cx| {
                    this.audience = a;
                    cx.notify();
                }),
            )
        });
        let preview = format!("{} {}", self.emoji, self.words.read(cx).value().trim());
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .id("status-emoji")
                    .role(Role::RadioGroup)
                    .aria_label("Emoji")
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(emoji),
            )
            .child(labelled_field(
                &self.words,
                "Status",
                Some(
                    format!(
                        "{} of {MAX_STATUS_CHARS}. The people you chose in Privacy see it.",
                        self.words.read(cx).value().chars().count()
                    )
                    .into(),
                ),
                self.problem.clone(),
                l,
            ))
            .child(div().flex().flex_wrap().gap(px(6.)).children(audience))
            .child(
                div()
                    .p_3()
                    .rounded_lg()
                    .bg(crate::design::c(l.p.secondary))
                    .child(small(
                        if self.audience == Audience::Nobody {
                            "Preview · Only you"
                        } else {
                            "Preview · My contacts"
                        },
                        l,
                    ))
                    .child(small(preview, l)),
            )
            .child(div().flex().flex_wrap().gap(px(6.)).children(presets))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(small("Clear after", l))
                    .child(
                        div()
                            .id("status-expiry")
                            .role(Role::RadioGroup)
                            .aria_label("Clear after")
                            .flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .children(expiry),
                    )
                    .when(self.expiry == End::Custom, |el| {
                        el.child(labelled_field(
                            &self.custom,
                            "Local date and time · YYYY-MM-DD HH:MM",
                            None,
                            None,
                            l,
                        ))
                    })
                    .child(caption(until, l)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .when(live, |el| {
                        el.child(
                            button("status-clear", "Clear status")
                                .ghost()
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.clear(window, cx)),
                                ),
                        )
                    })
                    .child(
                        button(
                            "status-save",
                            if self.busy { "Saving…" } else { "Set status" },
                        )
                        .primary()
                        .disabled(self.busy || empty)
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

/// Whether a problem no longer fits the field: its words have changed since it was said.
fn stale(problem: &Option<(String, SharedString)>, now: String) -> bool {
    problem.as_ref().is_some_and(|(about, _)| *about != now)
}

#[cfg(test)]
mod status_tests {
    use super::custom_ms;

    #[test]
    fn local_deadline_is_exact_and_strictly_in_the_future() {
        let Some(at) = custom_ms("2032-02-29 12:45", 0) else {
            panic!("valid leap day")
        };
        assert_eq!(custom_ms("2032-02-29 12:45", at - 1), Some(at));
        assert_eq!(custom_ms("2032-02-29 12:45", at), None);
        assert_eq!(custom_ms("2031-02-29 12:45", 0), None);
        assert_eq!(custom_ms("2032-02-29 24:10", 0), None);
    }
}
