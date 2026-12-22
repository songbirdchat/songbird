//! A space's home: its mark, name, members and description; Announcements; its
//! groups and, for admins, Add group (a new one, or one they admin); Invite members by link;
//! Members; Leave space. And the pages it opens: Add group, Members, Invite members.

use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Entity, FontWeight, Role, SharedString, Subscription,
    Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{ChatItem, ChatKind, CoreError, GroupInfo, Member, Role as GroupRole};

use super::list::{
    At, chat_line, home_key, list_box, list_row, read_spaces, space_mark, square_tile,
};
use crate::chats::{counted, key, sentence, shown_title};
use crate::core::model::{AppModel, model as app_model, run};
use crate::design::overlay;
use crate::design::{
    INSET_AVATAR, INSET_TILE, Icon, Look, avatar, button, c, footnote, group, icon_btn, look,
    muted, row, said, section_title, spinner, toast,
};
use crate::shell::nav;
use crate::shell::page::page;

/// How long a space's invite link made here works: 7 days.
const LINK_TTL_S: u64 = 7 * 86_400;

/// Whether `role` may manage a space or a group.
fn is_admin(role: GroupRole) -> bool {
    role >= GroupRole::Admin
}

/// What the core knows of a space: its groups and its info.
#[derive(Default)]
struct Known {
    groups: Vec<[u8; 16]>,
    info: Option<GroupInfo>,
    loaded: bool,
}

/// A space's home.
struct Home {
    space: [u8; 16],
    model: Entity<AppModel>,
    known: Known,
    leaving: bool,
    _subscriptions: Vec<Subscription>,
}

/// Opens the home of `space`.
pub fn open(space: [u8; 16], _window: &mut Window, cx: &mut App) {
    show(space, cx);
}

/// Shows the home of `space` (from where no window is at hand).
pub fn show(space: [u8; 16], cx: &mut App) {
    let view = cx.new(|cx| {
        let model = app_model(cx);
        let subscriptions = vec![cx.observe(&model, |_, _, cx| cx.notify())];
        let mut home = Home {
            space,
            model,
            known: Known::default(),
            leaving: false,
            _subscriptions: subscriptions,
        };
        home.load(cx);
        home
    });
    nav::set_tab(nav::Tab::Spaces, cx);
    nav::show(home_key(&space), view, cx);
}

impl Home {
    /// Reads the space's groups and info.
    fn load(&mut self, cx: &mut Context<Self>) {
        let space = self.space;
        run(
            cx,
            move |core| async move {
                let groups = core.community_groups(space).await;
                let info = core.group_info(space).await;
                (groups, info)
            },
            |this: &mut Home, (groups, info), cx| {
                this.known.groups = groups.ok().flatten().unwrap_or_default();
                this.known.info = info.ok();
                this.known.loaded = true;
                cx.notify();
            },
        );
    }

    fn admin(&self) -> bool {
        self.known
            .info
            .as_ref()
            .is_some_and(|i| is_admin(i.my_role))
    }

    fn listed_groups(&self, cx: &App) -> Vec<[u8; 16]> {
        let app = self.model.read(cx);
        self.known
            .groups
            .iter()
            .copied()
            .filter(|g| {
                app.chat(*g)
                    .is_some_and(|c| !c.locked && !c.blocked && !c.request)
            })
            .collect()
    }

    fn leave(&mut self, confirmed: Vec<[u8; 16]>, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        self.leaving = true;
        cx.notify();
        let space = self.space;
        run(
            cx,
            move |core| async move { core.request_space_exit(space, confirmed).await },
            |this: &mut Home, left: Result<(), CoreError>, cx| {
                this.leaving = false;
                cx.notify();
                match left {
                    Ok(()) => {
                        toast::show("Removal requested", cx);
                        super::list::changed(cx);
                        nav::pop_to_root(cx);
                    }
                    Err(e) => toast::show(sentence(&e.to_string()), cx),
                }
            },
        );
    }

    fn confirm_leave(&mut self, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let confirmed = self.listed_groups(cx);
        overlay::confirm(
            &format!("Leave \u{201C}{title}\u{201D}?"),
            &format!(
                "Request removal from Announcements and all listed groups ({}). Each admin processes requests separately. You may still receive messages until then.",
                confirmed.len()
            ),
            "Send requests",
            window,
            cx,
            move |_, cx| {
                let _gone = me.update(cx, |this, cx| this.leave(confirmed.clone(), cx));
            },
        );
    }

    /// The groups in the space, and Add group for admins.
    fn groups(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let admin = self.admin();
        let chats: Vec<([u8; 16], Option<ChatItem>)> = {
            let app = self.model.read(cx);
            self.known
                .groups
                .iter()
                .filter(|g| {
                    app.chat(**g)
                        .is_some_and(|c| !c.locked && !c.blocked && !c.request)
                })
                .map(|g| (*g, app.chat(*g).cloned()))
                .collect()
        };
        if chats.is_empty() && !admin {
            return footnote("No other groups yet.", l).into_any_element();
        }
        let count = chats.len() + usize::from(admin);
        let open = nav::current_chat(cx);
        let mut rows: Vec<AnyElement> = chats
            .into_iter()
            .enumerate()
            .map(|(i, (id, chat))| match chat {
                Some(chat) => chat_line(
                    &chat,
                    At {
                        index: i,
                        count,
                        chosen: open == Some(id),
                    },
                    l,
                    cx,
                ),
                None => div()
                    .id(("space-stranger", key(&id)))
                    .role(Role::ListBoxOption)
                    .aria_label("A group you're not in, ask one of its admins to add you")
                    .aria_selected(false)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .mx_2()
                    .px_2()
                    .min_h(px(60.))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(avatar(id, "", 40., l, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(crate::design::text(
                                "A group you're not in",
                                dt::font::BODY_DESKTOP,
                                20.,
                                l.p.foreground,
                            ))
                            .child(crate::design::text(
                                "Ask one of its admins to add you",
                                dt::font::SMALL,
                                18.,
                                l.p.muted_foreground,
                            )),
                    )
                    .into_any_element(),
            })
            .collect();
        if admin {
            let space = self.space;
            let inside = self.known.groups.clone();
            let me = cx.entity().downgrade();
            rows.push(list_row(
                "space-add-group",
                square_tile(Icon::Plus, l),
                "Add group".into(),
                Some("Create a new group or add one you admin".into()),
                None,
                "Add group, create a new group or add one you admin".into(),
                At {
                    index: count - 1,
                    count,
                    chosen: false,
                },
                l,
                move |_, window, cx| add_group(space, inside.clone(), me.clone(), window, cx),
            ));
        }
        list_box("space-groups", "Groups in this space", rows)
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let space = self.space;
        let chat = self.model.read(cx).chat(space).cloned();
        let title = self
            .known
            .info
            .as_ref()
            .map(|i| i.title.clone())
            .or_else(|| chat.as_ref().map(shown_title))
            .unwrap_or_else(|| "Space".into());
        let reduced = !self.model.read(cx).settings.animations;
        let groups = counted(self.listed_groups(cx).len(), "group", "groups");
        let summary = match &self.known.info {
            Some(info) => format!(
                "Space · {} · {groups}",
                counted(info.members.len(), "member", "members")
            ),
            None => format!("Space · {groups}"),
        };
        let about = self
            .known
            .info
            .as_ref()
            .map(|i| i.about.clone())
            .unwrap_or_default();
        let mut head = div()
            .px_4()
            .pt_6()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .child(space_mark(space, &title, 88., l))
            .child(
                div()
                    .id("space-title")
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(SharedString::from(title.clone()))
                    .mt_3()
                    .text_center()
                    .text_size(px(dt::font::HEADING))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(l.p.foreground))
                    .child(SharedString::from(title.clone())),
            )
            .child(muted(summary, l));
        if !about.is_empty() {
            head = head.child(
                said(about, dt::font::BODY_DESKTOP, 20., l.p.foreground)
                    .mt_2()
                    .max_w(px(480.))
                    .text_center(),
            );
        }
        let mut body = div().flex().flex_col().child(head);
        if !self.known.loaded {
            body = body.child(
                div()
                    .p_6()
                    .flex()
                    .justify_center()
                    .child(spinner(20., l, reduced)),
            );
            return page(home_key(&space), title, Vec::new(), body, window, cx);
        }
        // Announcements: the space's own group.
        let announce = chat.as_ref().map(|chat| {
            let line = if chat.preview.is_empty() {
                "Reach everyone in the space at once".to_owned()
            } else {
                chat.preview.clone()
            };
            let mut r = row("space-announcements", "Announcements")
                .subtitle(line)
                .tile(Icon::Megaphone);
            if chat.unread > 0 {
                r = r.value(counted(chat.unread as usize, "unread", "unread"));
            }
            r.on_click(move |_, _, cx| nav::open_chat(space, cx))
                .into_any_element()
        });
        body = body
            .child(section_title("Announcements", l))
            .children(announce.map(|a| group(vec![a], INSET_TILE, l)))
            .child(footnote(
                "Everyone in the space gets announcements. Only admins post.",
                l,
            ))
            .child(section_title("Groups in this space", l))
            .child(self.groups(l, cx));
        // Invite members and Members.
        let mut links: Vec<AnyElement> = Vec::new();
        if let Some(info) = &self.known.info {
            if info.may_manage_links {
                let made = info.link.clone();
                let may = info.may_manage_links;
                let approval = info.policy.approval;
                let name = title.clone();
                links.push(
                    row("space-invite", "Invite members")
                        .subtitle("Share a link to the space")
                        .tile(Icon::Link)
                        .chevron()
                        .on_click(move |_, _, cx| {
                            invite(space, name.clone(), made.clone(), may, approval, cx)
                        })
                        .into_any_element(),
                );
            }
            let members = info.members.clone();
            let name = title.clone();
            links.push(
                row("space-members", "Members")
                    .tile(Icon::Users)
                    .value(info.members.len().to_string())
                    .on_click(move |_, _, cx| {
                        members_page(space, name.clone(), members.clone(), cx)
                    })
                    .into_any_element(),
            );
        }
        if !links.is_empty() {
            body = body.child(div().pt_5().child(group(links, INSET_TILE, l)));
        }
        let owner = self
            .known
            .info
            .as_ref()
            .is_some_and(|i| i.my_role == GroupRole::Owner);
        let pending = self.known.info.as_ref().is_none_or(|i| i.removal_pending);
        let leave_title = title.clone();
        body = body
            .child(
                div().pt_5().child(group(
                    vec![
                        row("space-leave", if owner { "You own this space" } else if self.leaving { "Sending requests…" } else { "Request to leave" })
                            .tile(Icon::LogOut)
                            .danger()
                            .disabled(self.leaving || owner || pending)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.confirm_leave(&leave_title, window, cx);
                            }))
                            .into_any_element(),
                    ],
                    INSET_TILE,
                    l,
                )),
            )
            .child(footnote(
                "The space's name and its list of groups are end-to-end encrypted. Members of one group can't see the messages of another.",
                l,
            ));
        let actions = vec![
            icon_btn("space-info", Icon::Info, "Space info")
                .on_click(move |_, window, cx| crate::info::open(space, window, cx))
                .into_any_element(),
        ];
        page(home_key(&space), title, actions, body, window, cx)
    }
}

// ---------------------------------------------------------------- add group

/// Add group: create a new group in the space, or add a group the person admins that isn't in
/// a space yet.
struct AddGroup {
    space: [u8; 16],
    home: gpui_kit::WeakEntity<Home>,
    /// The groups the person admins that are in no space; `None` while the core looks.
    candidates: Option<Vec<ChatItem>>,
    adding: bool,
}

fn add_group(
    space: [u8; 16],
    inside: Vec<[u8; 16]>,
    home: gpui_kit::WeakEntity<Home>,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| {
        let chats = app_model(cx).read(cx).chats.clone();
        let announcements: Vec<[u8; 16]> = chats
            .iter()
            .filter(|c| c.kind == ChatKind::Announcement)
            .map(|c| c.id)
            .collect();
        let groups: Vec<ChatItem> = chats
            .into_iter()
            .filter(|c| c.kind == ChatKind::Group && !c.locked && !c.blocked && !c.request)
            .collect();
        run(
            cx,
            move |core| async move {
                let spaces = read_spaces(std::sync::Arc::clone(&core), announcements).await;
                let mut taken: Vec<[u8; 16]> = inside;
                taken.extend(spaces.values().flatten().copied());
                let mut found = Vec::new();
                for g in groups {
                    if taken.contains(&g.id) {
                        continue;
                    }
                    if let Ok(info) = core.group_info(g.id).await
                        && is_admin(info.my_role)
                    {
                        found.push(g);
                    }
                }
                found
            },
            |this: &mut AddGroup, found, cx| {
                this.candidates = Some(found);
                cx.notify();
            },
        );
        AddGroup {
            space,
            home,
            candidates: None,
            adding: false,
        }
    });
    overlay::sheet("Add group", view.into(), window, cx);
}

impl AddGroup {
    fn add(&mut self, group: [u8; 16], window: &mut Window, cx: &mut Context<Self>) {
        if self.adding {
            return;
        }
        self.adding = true;
        cx.notify();
        let space = self.space;
        let home = self.home.clone();
        let handle = window.window_handle();
        run(
            cx,
            move |core| async move { core.community_add_group(space, group).await },
            move |this: &mut AddGroup, added: Result<(), CoreError>, cx| {
                this.adding = false;
                cx.notify();
                match added {
                    Ok(()) => {
                        toast::show("Group added", cx);
                        super::list::changed(cx);
                        let _gone = home.update(cx, |home, cx| home.load(cx));
                        let _closed =
                            handle.update(cx, |_, window, cx| overlay::close_sheet(window, cx));
                    }
                    Err(e) => toast::show(sentence(&e.to_string()), cx),
                }
            },
        );
    }
}

impl Render for AddGroup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let space = self.space;
        let reduced = !app_model(cx).read(cx).settings.animations;
        let create = row("add-group-new", "Create new group")
            .tile(Icon::Plus)
            .on_click(move |_, window, cx| {
                overlay::close_sheet(window, cx);
                crate::chats::new_group_in(space, window, cx);
            })
            .into_any_element();
        let mut body = div()
            .flex()
            .flex_col()
            .pb_4()
            .child(group(vec![create], INSET_TILE, l))
            .child(section_title("Groups you admin", l));
        match &self.candidates {
            None => {
                body = body.child(
                    div()
                        .p_6()
                        .flex()
                        .justify_center()
                        .child(spinner(20., l, reduced)),
                );
            }
            Some(found) if found.is_empty() => {
                body = body.child(footnote(
                    "Groups you admin that aren't in a space show here.",
                    l,
                ));
            }
            Some(found) => {
                let rows: Vec<AnyElement> = found
                    .iter()
                    .map(|g| {
                        let id = g.id;
                        let title = shown_title(g);
                        row(("add-group", key(&id)), title.clone())
                            .lead(avatar(id, &title, 36., l, cx))
                            .disabled(self.adding)
                            .on_click(
                                cx.listener(move |this, _, window, cx| this.add(id, window, cx)),
                            )
                            .into_any_element()
                    })
                    .collect();
                body = body.child(group(rows, INSET_AVATAR, l));
            }
        }
        body.child(footnote(
            "A group's messages stay within the group. Members of the space see its name in the space.",
            l,
        ))
    }
}

// ---------------------------------------------------------------- members

/// A space's members, the person first, then by role and name.
struct Members {
    space: [u8; 16],
    title: String,
    members: Vec<Member>,
}

fn members_page(space: [u8; 16], title: String, mut members: Vec<Member>, cx: &mut App) {
    members.sort_by(|a, b| {
        b.me.cmp(&a.me)
            .then(b.role.cmp(&a.role))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let view = cx.new(|_| Members {
        space,
        title,
        members,
    });
    nav::push(format!("{}-members", home_key(&space)), view, cx);
}

/// A role's word, for the roles above member.
fn role_word(role: GroupRole) -> Option<&'static str> {
    match role {
        GroupRole::Owner => Some("Owner"),
        GroupRole::Admin => Some("Admin"),
        GroupRole::Moderator => Some("Moderator"),
        GroupRole::Member | GroupRole::ReadOnly => None,
    }
}

impl Render for Members {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let mine = app_model(cx).read(cx).profile.name.clone();
        let rows: Vec<AnyElement> = self
            .members
            .iter()
            .map(|m| {
                let account = m.account;
                let shown = if m.me && !mine.trim().is_empty() {
                    mine.clone()
                } else {
                    m.name.clone()
                };
                let name = if m.me {
                    format!("{shown} (you)")
                } else {
                    shown.clone()
                };
                let mut r = row(("space-member", key(&account)), name)
                    .lead(avatar(account, &shown, 36., l, cx));
                if let Some(word) = role_word(m.role) {
                    r = r.value(word);
                }
                if !m.me {
                    r = r.on_click(move |_, window, cx| crate::info::open(account, window, cx));
                }
                r.into_any_element()
            })
            .collect();
        let body = div()
            .flex()
            .flex_col()
            .child(section_title(
                counted(self.members.len(), "member", "members"),
                l,
            ))
            .child(group(rows, INSET_AVATAR, l))
            .child(footnote(
                format!("Everyone in {} gets its announcements.", self.title),
                l,
            ));
        page(
            format!("{}-members", home_key(&self.space)),
            "Members",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

// ---------------------------------------------------------------- invite

/// Invite members: the space's link (its code, Copy link), made here when the person may.
struct Invite {
    space: [u8; 16],
    title: String,
    link: Option<String>,
    may_make: bool,
    approval: bool,
    making: bool,
}

fn invite(
    space: [u8; 16],
    title: String,
    link: Option<String>,
    may_make: bool,
    approval: bool,
    cx: &mut App,
) {
    let view = cx.new(|_| Invite {
        space,
        title,
        link,
        may_make,
        approval,
        making: false,
    });
    nav::push(format!("{}-invite", home_key(&space)), view, cx);
}

impl Invite {
    fn make(&mut self, cx: &mut Context<Self>) {
        if self.making {
            return;
        }
        self.making = true;
        cx.notify();
        let (space, approval) = (self.space, self.approval);
        run(
            cx,
            move |core| async move { core.create_group_link(space, approval, LINK_TTL_S, 0).await },
            |this: &mut Invite, made: Result<String, CoreError>, cx| {
                this.making = false;
                match made {
                    Ok(link) => this.link = Some(link),
                    Err(e) => toast::show(sentence(&e.to_string()), cx),
                }
                cx.notify();
            },
        );
    }
}

impl Render for Invite {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let mut body = div().px_4().pt_5().flex().flex_col().items_center().gap_4();
        match self.link.clone() {
            Some(link) => {
                let words = if self.approval {
                    format!(
                        "Anyone with this link can ask to join \u{201C}{}\u{201D}. An admin approves who gets in.",
                        self.title
                    )
                } else {
                    format!(
                        "Anyone with this link can join \u{201C}{}\u{201D}.",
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
                        crate::design::qr::qr_code(
                            &link,
                            200.,
                            "QR code of the space's invite link",
                            l,
                        )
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
                                said(link, dt::font::SMALL, 18., l.p.foreground)
                                    .text_center()
                                    .truncate(),
                            ),
                    )
                    .child(
                        button("space-copy-link", "Copy link")
                            .icon(Icon::Copy)
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                                toast::show("Link copied", cx);
                            }),
                    );
            }
            None if self.may_make => {
                body = body
                    .child(
                        said(
                            "Make a link anyone can use to ask to join the space. It works for 7 days.",
                            dt::font::BODY_DESKTOP,
                            20.,
                            l.p.muted_foreground,
                        )
                        .text_center()
                        .max_w(px(420.)),
                    )
                    .child(
                        button("space-make-link", if self.making { "Making the link…" } else { "Make an invite link" })
                            .primary()
                            .disabled(self.making)
                            .on_click(cx.listener(|this, _, _, cx| this.make(cx))),
                    );
            }
            None => {
                body = body.child(said(
                    "Only the space's admins can make its invite link.",
                    dt::font::BODY_DESKTOP,
                    20.,
                    l.p.muted_foreground,
                ));
            }
        }
        page(
            format!("{}-invite", home_key(&self.space)),
            "Invite members",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}
