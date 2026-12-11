//! New chat (MSG-80): someone's exact username or a pasted Songbird link, the saved contacts
//! A to Z, and the ways to a group, a space, a channel, a broadcast list, an invite and the
//! person's own link. The New group flow (MSG-83): people (search, chips, at least one), then
//! the details (name, photo, disappearing messages, who may add and join), then the invite link.
//! New channel (MSG-91).

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Entity, FontWeight, Image, ImageFormat,
    PathPromptOptions, Role, SharedString, Subscription, Window, div, img, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{
    ChatKind, CoreError, Disappear, Found, MAX_GROUP_TITLE_CHARS, SavedContact, check_username,
};

use super::model;
use super::row::{key, sentence, shown_title};
use crate::core::model::{AppModel, model as app_model, run, send};
use crate::design::{
    INSET_AVATAR, INSET_PLAIN, INSET_TILE, Icon, Look, avatar, button, c, empty_state, footnote,
    group, icon, labelled_field, look, ring, row, said, search_field, section_title, segmented,
    small, text, toast,
};
use crate::shell::nav;
use crate::shell::page::page;
use crate::you::Setting;

/// How long a new group's first invite link works: 7 days.
const LINK_TTL_S: u64 = 7 * 86_400;

/// The disappearing-messages choices a group starts with (the core's: a day, a week, 4 weeks).
const TIMERS: [(u32, &str); 4] = [
    (0, "Off"),
    (86_400, "24 hours"),
    (7 * 86_400, "7 days"),
    (28 * 86_400, "4 weeks"),
];

/// The seconds a disappearing timer setting stands for.
fn timer_secs(timer: Option<Disappear>) -> u32 {
    match timer {
        None => 0,
        Some(Disappear::Day) => 86_400,
        Some(Disappear::Week) => 7 * 86_400,
        Some(Disappear::FourWeeks) => 28 * 86_400,
    }
}

/// The initials of a saved contact (who has no account id here), on a disc in the hue their
/// name gives.
pub fn initials_disc(name: &str, size: f32, l: Look) -> AnyElement {
    let mut seed = [0u8; 16];
    for (i, byte) in name.bytes().enumerate() {
        if let Some(slot) = seed.get_mut(i % 16) {
            *slot ^= byte;
        }
    }
    div()
        .size(px(size))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(c(crate::design::avatar::hue(&seed, l)))
        .text_size(px(size * 0.38))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(l.p.avatar_foreground))
        .child(crate::design::avatar::initials(name))
        .into_any_element()
}

// ---------------------------------------------------------------- new chat

/// New chat.
struct NewChat {
    model: Entity<AppModel>,
    search: Entity<InputState>,
    /// The core is looking up what was typed.
    finding: bool,
    _subscriptions: Vec<Subscription>,
}

/// Opens New chat.
pub fn new_chat(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = app_model(cx);
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search name or username, or paste a link")
        });
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &search,
                window,
                |this: &mut NewChat, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.enter(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
        ];
        search.update(cx, |input, cx| input.focus(window, cx));
        NewChat {
            model,
            search,
            finding: false,
            _subscriptions: subscriptions,
        }
    });
    nav::set_tab(nav::Tab::Chats, cx);
    nav::show("new-chat", view, cx);
}

/// What the field holds: the raw text, the username without its "@", and whether it is a link.
fn typed(raw: &str) -> (String, String, bool) {
    let raw = raw.trim().to_owned();
    let name = raw.trim_start_matches('@').to_owned();
    let link = model::is_link(&raw);
    (raw, name, link)
}

impl NewChat {
    /// Return: the typed username or link, else the one contact found.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (raw, name, link) = typed(&self.search.read(cx).value());
        if link {
            self.find(raw, true, window, cx);
        } else if check_username(&name).is_ok() {
            self.find(name, false, window, cx);
        } else {
            let found = model::contacts_az(&self.model.read(cx).contacts, &name);
            if let [one] = found.as_slice()
                && !one.username.is_empty()
            {
                self.find(one.username.clone(), false, window, cx);
            }
        }
    }

    /// Opens what `input` names: a call link joins its call; a username, a person's or a
    /// group's link opens the chat (or asks to join).
    fn find(&mut self, input: String, link: bool, window: &mut Window, cx: &mut Context<Self>) {
        if input.is_empty() || self.finding {
            return;
        }
        self.finding = true;
        cx.notify();
        let handle = window.window_handle();
        let url = input.clone();
        run(
            cx,
            move |core| async move {
                if link && core.describe_call_link(input.clone()).await?.is_some() {
                    return Ok(None);
                }
                core.find(input).await.map(Some)
            },
            move |this: &mut NewChat, found: Result<Option<Found>, CoreError>, cx| {
                this.finding = false;
                cx.notify();
                match found {
                    Ok(None) => {
                        let _closed = handle.update(cx, |_, window, cx| {
                            crate::calls::open_link(&url, window, cx);
                        });
                    }
                    Ok(Some(Found::Account { account, .. })) => nav::open_chat(account, cx),
                    Ok(Some(Found::Group { group })) => nav::open_chat(group, cx),
                    Ok(Some(Found::WaitingForApproval)) => {
                        toast::show("You asked to join. An admin will let you in.", cx);
                    }
                    Err(e) => toast::show(sentence(&e.to_string()), cx),
                }
            },
        );
    }

    /// The row that messages the typed username or opens the pasted link.
    fn typed_row(&self, raw: &str, name: &str, link: bool, cx: &mut Context<Self>) -> AnyElement {
        let (title, subtitle, glyph) = if link {
            (
                if self.finding {
                    "Finding the link…".to_owned()
                } else {
                    "Open the link".to_owned()
                },
                "A call link joins its call; a group link asks to join",
                Icon::Link,
            )
        } else {
            (
                if self.finding {
                    format!("Finding @{name}…")
                } else {
                    format!("Message @{name}")
                },
                "Message this username on Songbird",
                Icon::AtSign,
            )
        };
        let input = if link {
            raw.to_owned()
        } else {
            name.to_owned()
        };
        row("new-chat-typed", title)
            .subtitle(subtitle)
            .tile(glyph)
            .disabled(self.finding)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.find(input.clone(), link, window, cx);
            }))
            .into_any_element()
    }

    /// The ways to other things to start.
    fn actions(l: Look) -> AnyElement {
        let rows = vec![
            row("new-chat-group", "New group")
                .tile(Icon::Users)
                .on_click(|_, window, cx| new_group(window, cx))
                .into_any_element(),
            row("new-chat-space", "New space")
                .tile(Icon::Spaces)
                .on_click(|_, window, cx| crate::spaces::new_space(window, cx))
                .into_any_element(),
            row("new-chat-channel", "New channel")
                .tile(Icon::Megaphone)
                .on_click(|_, window, cx| new_channel(window, cx))
                .into_any_element(),
            row("new-chat-broadcast", "New broadcast list")
                .tile(Icon::Send)
                .on_click(|_, window, cx| crate::you::open(Setting::BroadcastLists, window, cx))
                .into_any_element(),
            row("new-chat-invite", "Invite a friend")
                .tile(Icon::Share)
                .on_click(|_, window, cx| crate::plans::invite(window, cx))
                .into_any_element(),
            row("new-chat-my-link", "Copy your link")
                .subtitle("Anyone with it can message you")
                .tile(Icon::QrCode)
                .on_click(|_, _, cx| copy_my_link(cx))
                .into_any_element(),
            row("new-chat-contacts", "Saved contacts")
                .tile(Icon::Contact)
                .on_click(|_, window, cx| crate::you::open(Setting::Contacts, window, cx))
                .into_any_element(),
        ];
        group(rows, INSET_TILE, l).into_any_element()
    }
}

/// Copies the person's username link, made first if they have none yet.
fn copy_my_link(cx: &mut App) {
    send(
        cx,
        |core| async move {
            match core.username_link().await? {
                Some(link) => Ok(link),
                None => core.make_username_link().await,
            }
        },
        |answer: Result<String, CoreError>, cx| match answer {
            Ok(link) => {
                cx.write_to_clipboard(ClipboardItem::new_string(link));
                toast::show("Your link is copied", cx);
            }
            Err(e) => toast::show(sentence(&e.to_string()), cx),
        },
    );
}

/// A saved contact: pressing it opens their chat.
fn contact_row(
    person: &SavedContact,
    index: usize,
    l: Look,
    cx: &mut Context<NewChat>,
) -> AnyElement {
    let username = person.username.clone();
    let handle = if username.is_empty() {
        "No username saved".to_owned()
    } else {
        format!("@{username}")
    };
    row(("new-chat-contact", index), person.name.clone())
        .subtitle(handle)
        .lead(initials_disc(&person.name, 36., l))
        .disabled(username.is_empty())
        .on_click(cx.listener(move |this, _, window, cx| {
            this.find(username.clone(), false, window, cx);
        }))
        .into_any_element()
}

impl Render for NewChat {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (raw, name, link) = typed(&self.search.read(cx).value());
        let reachable = !name.is_empty() && (link || check_username(&name).is_ok());
        let contacts = if link {
            Vec::new()
        } else {
            model::contacts_az(&self.model.read(cx).contacts, &name)
        };
        let mut body = div()
            .flex()
            .flex_col()
            .child(div().px_4().pt_2().pb_3().flex().child(search_field(
                &self.search,
                "Search name or username, or paste a link",
                l,
            )));
        if reachable {
            let typed_row = self.typed_row(&raw, &name, link, cx);
            body = body.child(group(vec![typed_row], INSET_TILE, l));
        }
        if name.is_empty() {
            body = body.child(Self::actions(l));
        }
        body = body.child(section_title("Contacts on Songbird", l));
        if contacts.is_empty() {
            body = body.child(footnote(
                if name.is_empty() {
                    "Type someone's exact username above to message them, or invite a friend. There's no search: only someone who knows a person's exact username can find them."
                } else {
                    "Check the spelling, or invite them to Songbird with a link."
                },
                l,
            ));
        } else {
            let rows: Vec<AnyElement> = contacts
                .iter()
                .enumerate()
                .map(|(i, person)| contact_row(person, i, l, cx))
                .collect();
            body = body.child(group(rows, INSET_AVATAR, l));
        }
        page("new-chat", "New chat", Vec::new(), body, window, cx)
    }
}

// ---------------------------------------------------------------- new group: people

/// Someone a new group can start with: a person the user has a direct chat with.
#[derive(Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Their account.
    pub id: [u8; 16],
    /// Their name as the chat shows it.
    pub name: String,
}

/// People with a direct chat, not blocked and not a request, A to Z.
pub fn candidates(app: &AppModel) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = app
        .chats
        .iter()
        .filter(|c| c.kind == ChatKind::Direct && !c.blocked && !c.request)
        .map(|c| Candidate {
            id: c.id,
            name: shown_title(c),
        })
        .collect();
    out.sort_by_key(|c| model::fold(&c.name).into_iter().collect::<String>());
    out
}

/// New group, step 1: search and pick people; the picked show as chips over the list.
struct NewGroup {
    model: Entity<AppModel>,
    search: Entity<InputState>,
    picked: Vec<Candidate>,
    /// The space the group joins once made (Add group in a space's home).
    space: Option<[u8; 16]>,
    _subscriptions: Vec<Subscription>,
}

/// Opens New group.
pub fn new_group(window: &mut Window, cx: &mut App) {
    open_new_group(None, window, cx);
}

/// Opens New group for a group that joins `space` once made.
pub fn new_group_in(space: [u8; 16], window: &mut Window, cx: &mut App) {
    open_new_group(Some(space), window, cx);
}

fn open_new_group(space: Option<[u8; 16]>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = app_model(cx);
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search name or username"));
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |_: &mut NewGroup, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        search.update(cx, |input, cx| input.focus(window, cx));
        NewGroup {
            model,
            search,
            picked: Vec::new(),
            space,
            _subscriptions: subscriptions,
        }
    });
    if space.is_none() {
        nav::set_tab(nav::Tab::Chats, cx);
        nav::show("new-group", view, cx);
    } else {
        nav::push("new-group", view, cx);
    }
}

impl NewGroup {
    fn toggle(&mut self, person: Candidate, cx: &mut Context<Self>) {
        if let Some(at) = self.picked.iter().position(|p| p.id == person.id) {
            self.picked.remove(at);
        } else {
            self.picked.push(person);
        }
        cx.notify();
    }

    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picked.is_empty() {
            return;
        }
        details(self.picked.clone(), self.space, window, cx);
    }

    /// The picked people as chips: pressing one takes them out.
    fn chips(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let chips: Vec<AnyElement> = self
            .picked
            .iter()
            .map(|p| {
                let person = p.clone();
                div()
                    .id(("new-group-chip", key(&p.id)))
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!("Remove {}", p.name)))
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(3.))
                    .pr(px(10.))
                    .py(px(3.))
                    .rounded_full()
                    .bg(c(l.p.muted))
                    .hover(|s| s.opacity(0.85))
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(person.clone(), cx)))
                    .child(avatar(p.id, &p.name, 24., l, cx))
                    .child(
                        text(
                            model::first_name(&p.name),
                            dt::font::SMALL,
                            18.,
                            l.p.foreground,
                        )
                        .font_weight(FontWeight::MEDIUM),
                    )
                    .child(icon(Icon::Close, 13., l.p.muted_foreground))
                    .into_any_element()
            })
            .collect();
        div()
            .px_4()
            .pb_2()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(chips)
            .into_any_element()
    }
}

impl Render for NewGroup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let people = candidates(self.model.read(cx));
        let query = self.search.read(cx).value().trim().to_owned();
        let q = model::fold(query.trim_start_matches('@'));
        let shown: Vec<Candidate> = people
            .iter()
            .filter(|p| q.is_empty() || model::holds(&p.name, &q))
            .cloned()
            .collect();
        let mut body =
            div()
                .flex()
                .flex_col()
                .child(div().px_4().pt_2().pb_3().flex().child(search_field(
                    &self.search,
                    "Search name or username",
                    l,
                )));
        if !self.picked.is_empty() {
            body = body.child(self.chips(l, cx));
        }
        let count = self.picked.len();
        body = body.child(section_title(
            if count == 0 {
                "People".to_owned()
            } else {
                format!("People · {count} selected")
            },
            l,
        ));
        if people.is_empty() {
            body = body.child(footnote(
                "No one to add yet. Start a chat with someone first; then you can add them to a group.",
                l,
            ));
        } else if shown.is_empty() {
            body = body.child(footnote("No one found. Try another name or username.", l));
        } else {
            let rows: Vec<AnyElement> = shown
                .into_iter()
                .map(|p| {
                    let on = self.picked.iter().any(|x| x.id == p.id);
                    let person = p.clone();
                    row(("new-group-person", key(&p.id)), p.name.clone())
                        .lead(avatar(p.id, &p.name, 36., l, cx))
                        .check(on)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle(person.clone(), cx);
                        }))
                        .into_any_element()
                })
                .collect();
            body = body.child(group(rows, INSET_AVATAR, l));
        }
        let label = match count {
            0 => "Next".to_owned(),
            1 => "Next: 1 person".to_owned(),
            n => format!("Next: {n} people"),
        };
        body = body.child(
            div()
                .px_4()
                .pt_6()
                .flex()
                .flex_col()
                .items_start()
                .gap_2()
                .when(count == 0, |el| {
                    el.child(small("Pick at least one person to continue.", l))
                })
                .child(
                    button("new-group-next", label)
                        .primary()
                        .disabled(count == 0)
                        .on_click(cx.listener(|this, _, window, cx| this.next(window, cx))),
                ),
        );
        page("new-group", "New group", Vec::new(), body, window, cx)
    }
}

// ---------------------------------------------------------------- new group: details

/// New group, step 2: the name (at most 100 characters), a photo, disappearing messages, and
/// who may add and join; then the group is made and its invite link offered.
struct Details {
    members: Vec<Candidate>,
    space: Option<[u8; 16]>,
    name: Entity<InputState>,
    timer: u32,
    members_add: bool,
    approve: bool,
    /// The photo, made small (640 px a side) as it was picked.
    photo: Option<(Vec<u8>, Arc<Image>)>,
    creating: bool,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

fn details(members: Vec<Candidate>, space: Option<[u8; 16]>, window: &mut Window, cx: &mut App) {
    let timer = timer_secs(app_model(cx).read(cx).settings.default_timer);
    let view = cx.new(|cx| {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Group name"));
        let subscriptions = vec![cx.subscribe_in(
            &name,
            window,
            |this: &mut Details, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => this.create(cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            },
        )];
        name.update(cx, |input, cx| input.focus(window, cx));
        Details {
            members,
            space,
            name,
            timer,
            members_add: false,
            approve: true,
            photo: None,
            creating: false,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    nav::push("new-group-details", view, cx);
}

impl Details {
    fn title(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    /// Picks a photo with the system's dialog and makes it small.
    fn pick_photo(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path): Option<PathBuf> = paths.into_iter().next() else {
                return;
            };
            let small = cx
                .background_executor()
                .spawn(async move {
                    std::fs::read(&path)
                        .ok()
                        .and_then(|bytes| crate::core::picture::avatar_jpeg(&bytes))
                })
                .await;
            let _gone = this.update(cx, |this, cx| {
                match small {
                    Some(jpeg) => {
                        let shown = Arc::new(Image::from_bytes(ImageFormat::Jpeg, jpeg.clone()));
                        this.photo = Some((jpeg, shown));
                    }
                    None => toast::show("That photo couldn't be read.", cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Makes the real group, then its photo, its rules, its timer, its space and its invite
    /// link. A step after the group exists that fails says so and the rest go on.
    fn create(&mut self, cx: &mut Context<Self>) {
        let title = self.title(cx);
        if title.is_empty() || self.creating {
            return;
        }
        if title.chars().count() > MAX_GROUP_TITLE_CHARS {
            self.problem = Some("A group's name has at most 100 characters.".into());
            cx.notify();
            return;
        }
        self.creating = true;
        self.problem = None;
        cx.notify();
        let members: Vec<[u8; 16]> = self.members.iter().map(|p| p.id).collect();
        let (add, approve, secs, space) = (self.members_add, self.approve, self.timer, self.space);
        let photo = self.photo.as_ref().map(|(jpeg, _)| jpeg.clone());
        let name = title.clone();
        run(
            cx,
            move |core| async move {
                let id = core.create_group(name, members).await?;
                let mut missed: Vec<&'static str> = Vec::new();
                if let Some(jpeg) = photo
                    && core.set_group_photo(id, Some(jpeg)).await.is_err()
                {
                    missed.push("its photo");
                }
                let rules = async {
                    let mut policy = core.group_info(id).await?.policy;
                    if policy.admins_add == add || policy.approval != approve {
                        policy.admins_add = !add;
                        policy.approval = approve;
                        core.set_group_policy(id, policy).await?;
                    }
                    Ok::<(), CoreError>(())
                };
                if rules.await.is_err() {
                    missed.push("its rules");
                }
                if secs > 0 && core.set_timer(id, secs).await.is_err() {
                    missed.push("disappearing messages");
                }
                if let Some(space) = space
                    && core.community_add_group(space, id).await.is_err()
                {
                    missed.push("adding it to the space");
                }
                let link = core
                    .create_group_link(id, approve, LINK_TTL_S, 0)
                    .await
                    .ok();
                Ok::<_, CoreError>((id, link, missed))
            },
            move |this: &mut Details, made, cx| {
                this.creating = false;
                cx.notify();
                match made {
                    Ok((id, link, missed)) => {
                        if space.is_some() {
                            crate::spaces::changed(cx);
                        }
                        if !missed.is_empty() {
                            toast::show(
                                format!(
                                    "The group is made, but {} didn't work.",
                                    missed.join(", ")
                                ),
                                cx,
                            );
                        }
                        share_link(id, title.clone(), link, this.approve, cx);
                    }
                    Err(e) => this.problem = Some(sentence(&e.to_string()).into()),
                }
            },
        );
    }
}

impl Render for Details {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let title = self.title(cx);
        let length = title.chars().count();
        let lead: AnyElement = match &self.photo {
            Some((_, shown)) => img(shown.clone())
                .size(px(64.))
                .rounded_full()
                .into_any_element(),
            None => div()
                .size(px(64.))
                .rounded_full()
                .bg(c(l.p.secondary))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::Camera, 26., l.p.muted_foreground))
                .into_any_element(),
        };
        let photo_button = div()
            .id("new-group-photo")
            .role(Role::Button)
            .aria_label(if self.photo.is_some() {
                "Change group photo"
            } else {
                "Add group photo"
            })
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .flex_none()
            .rounded_full()
            .hover(|s| s.opacity(0.85))
            .focus_visible(move |s| s.shadow(ring(l)))
            .on_click(cx.listener(|this, _, _, cx| this.pick_photo(cx)))
            .child(lead);
        let labels: Vec<SharedString> = TIMERS.iter().map(|(_, label)| (*label).into()).collect();
        let chosen = TIMERS
            .iter()
            .position(|(s, _)| *s == self.timer)
            .unwrap_or(0);
        let me = cx.entity().downgrade();
        let timer = segmented(
            "new-group-timer",
            "Disappearing messages",
            &labels,
            chosen,
            l,
            move |i, _, cx| {
                let _gone = me.update(cx, |this, cx| {
                    this.timer = TIMERS.get(i).map_or(0, |(s, _)| *s);
                    cx.notify();
                });
            },
        );
        let settings = vec![
            div()
                .px_4()
                .py(px(10.))
                .flex()
                .flex_col()
                .gap_2()
                .child(text(
                    "Disappearing messages",
                    dt::font::BODY_DESKTOP,
                    20.,
                    l.p.foreground,
                ))
                .child(div().flex().child(timer))
                .into_any_element(),
            row("new-group-members-add", "Members can add others")
                .subtitle("When off, only admins can add people.")
                .switch(self.members_add)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.members_add = !this.members_add;
                    cx.notify();
                }))
                .into_any_element(),
            row("new-group-approve", "Approve new members")
                .subtitle("An admin approves anyone who joins with the invite link.")
                .switch(self.approve)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.approve = !this.approve;
                    cx.notify();
                }))
                .into_any_element(),
        ];
        let count = self.members.len();
        let members: Vec<AnyElement> = self
            .members
            .iter()
            .map(|p| {
                row(("new-group-member", key(&p.id)), p.name.clone())
                    .lead(avatar(p.id, &p.name, 36., l, cx))
                    .into_any_element()
            })
            .collect();
        let body = div()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_4()
                    .pt_4()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(photo_button)
                    .child(div().flex_1().min_w_0().child(labelled_field(
                        &self.name,
                        "Group name",
                        Some(format!("{length} of {MAX_GROUP_TITLE_CHARS}").into()),
                        self.problem.clone(),
                        l,
                    ))),
            )
            .child(section_title("Settings", l))
            .child(group(settings, INSET_PLAIN, l))
            .child(footnote(
                "You'll be the owner. You can change these later in Group permissions.",
                l,
            ))
            .child(section_title(model::counted(count, "member", "members"), l))
            .child(group(members, INSET_AVATAR, l))
            .child(
                div().px_4().pt_6().flex().child(
                    button(
                        "new-group-create",
                        if self.creating {
                            "Creating…"
                        } else {
                            "Create group"
                        },
                    )
                    .primary()
                    .disabled(self.creating || title.is_empty())
                    .on_click(cx.listener(|this, _, _, cx| this.create(cx))),
                ),
            );
        page(
            "new-group-details",
            "New group",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

// ---------------------------------------------------------------- new group: invite link

/// New group, step 3: the invite link (its code, Copy link) and Open group. With no link (it
/// couldn't be made) the group still opens, and its info can make one.
struct Share {
    group: [u8; 16],
    title: String,
    link: Option<String>,
    approval: bool,
}

fn share_link(group: [u8; 16], title: String, link: Option<String>, approval: bool, cx: &mut App) {
    let view = cx.new(|_| Share {
        group,
        title,
        link,
        approval,
    });
    nav::show("new-group-link", view, cx);
}

impl Render for Share {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let id = self.group;
        let open = button("new-group-open", "Open group")
            .primary()
            .on_click(move |_, _, cx| nav::open_chat(id, cx));
        let mut body = div().px_4().pt_5().flex().flex_col().items_center().gap_4();
        match &self.link {
            Some(link) => {
                let words = if self.approval {
                    format!(
                        "Anyone with this link can ask to join \u{201C}{}\u{201D}. You approve who gets in. It works for 7 days.",
                        self.title
                    )
                } else {
                    format!(
                        "Anyone with this link can join \u{201C}{}\u{201D}. It works for 7 days.",
                        self.title
                    )
                };
                let copied = link.clone();
                body = body
                    .child(
                        said(words, dt::font::BODY_DESKTOP, 20., l.p.muted_foreground)
                            .text_center()
                            .max_w(px(420.)),
                    )
                    .children(
                        crate::design::qr::qr_code(link, 200., "QR code of the invite link", l)
                            .map(|code| {
                                div()
                                    .p_3()
                                    .rounded(px(l.r.card))
                                    .bg(gpui_kit::white())
                                    .child(code)
                            }),
                    )
                    .child(
                        div()
                            .w_full()
                            .max_w(px(420.))
                            .px_3()
                            .py_2()
                            .rounded(px(l.r.control))
                            .bg(c(l.p.muted))
                            .child(
                                said(link.clone(), dt::font::SMALL, 18., l.p.foreground)
                                    .text_center()
                                    .truncate(),
                            ),
                    )
                    .child(
                        button("new-group-copy", "Copy link")
                            .icon(Icon::Copy)
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                                toast::show("Link copied", cx);
                            }),
                    );
            }
            None => {
                body = body.child(empty_state(
                    Icon::Link,
                    format!("\u{201C}{}\u{201D} is ready", self.title),
                    "Its invite link couldn't be made just now. Make one from the group's info, in Invite via link.",
                    None,
                    l,
                ));
            }
        }
        body = body.child(div().pt_2().child(open));
        page(
            "new-group-link",
            "Share invite link",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

// ---------------------------------------------------------------- new channel

/// New channel: a name; channels are one-way.
struct NewChannel {
    name: Entity<InputState>,
    creating: bool,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// Opens New channel.
pub fn new_channel(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Channel name"));
        let subscriptions = vec![cx.subscribe(
            &name,
            |this: &mut NewChannel, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => this.create(cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            },
        )];
        name.update(cx, |input, cx| input.focus(window, cx));
        NewChannel {
            name,
            creating: false,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    nav::push("new-channel", view, cx);
}

impl NewChannel {
    fn create(&mut self, cx: &mut Context<Self>) {
        let title = self.name.read(cx).value().trim().to_owned();
        if title.is_empty() || self.creating {
            return;
        }
        if title.chars().count() > MAX_GROUP_TITLE_CHARS {
            self.problem = Some("A channel's name has at most 100 characters.".into());
            cx.notify();
            return;
        }
        self.creating = true;
        cx.notify();
        run(
            cx,
            move |core| async move { core.create_channel(title).await },
            |this: &mut NewChannel, made: Result<[u8; 16], CoreError>, cx| {
                this.creating = false;
                match made {
                    Ok(id) => nav::open_chat(id, cx),
                    Err(e) => this.problem = Some(sentence(&e.to_string()).into()),
                }
                cx.notify();
            },
        );
    }
}

impl Render for NewChannel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let empty = self.name.read(cx).value().trim().is_empty();
        let body = div()
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .child(labelled_field(
                &self.name,
                "Channel name",
                Some("Channels are one-way: admins post, followers read.".into()),
                self.problem.clone(),
                l,
            ))
            .child(
                div().flex().child(
                    button(
                        "new-channel-create",
                        if self.creating {
                            "Creating…"
                        } else {
                            "Create channel"
                        },
                    )
                    .primary()
                    .disabled(self.creating || empty)
                    .on_click(cx.listener(|this, _, _, cx| this.create(cx))),
                ),
            );
        page("new-channel", "New channel", Vec::new(), body, window, cx)
    }
}
