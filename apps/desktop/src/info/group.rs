//! Group info: the group's photo, name and description, what it has
//! shared, its settings, the admin pages, its members and what can be done with each, and
//! the ways out. A member who may not do something is told who to ask.

use std::collections::HashSet;

use gpui_kit::component::input::{InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, FontWeight, PathPromptOptions, Role, SharedString,
    Subscription, WeakEntity, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{ChatKind, CoreError, CoreEvent, GroupInfo, Member, Received};

use super::parts::{
    GroupRole, Shelf, action_tile, ask_line, count, el, first_word, is_admin, may_add, may_call,
    role_label, set_muted, settings_rows, shelf_of,
};
use crate::core::model::{AppModel, model, run, send};
use crate::core::picture::avatar_jpeg;
use crate::design::overlay;
use crate::design::parts::Spoken as _;
use crate::design::{
    INSET_AVATAR, INSET_TILE, Icon, Tone, avatar, banner, button, c, footnote, group,
    labelled_field, look, row, said, search_field, section_title, spinner, text, toast,
};
use crate::shell::nav;
use crate::shell::page::page;

/// What the page reads from the core.
struct Read {
    info: GroupInfo,
    requests: usize,
    shelf: Shelf,
    scene: Option<SharedString>,
}

/// One group's info page.
pub struct Group {
    chat: [u8; 16],
    key: SharedString,
    model: Entity<AppModel>,
    read: Option<Read>,
    /// The group couldn't be read: this account left it, or was removed.
    gone: bool,
    query: Entity<InputState>,
    scene_read: Option<[u8; 16]>,
    _subscriptions: Vec<Subscription>,
}

/// The info page of the group `chat`.
pub fn build(chat: [u8; 16], key: SharedString, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let model = model(cx);
        let nav = nav::state(cx);
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search members"));
        let subscriptions = vec![
            cx.observe(&model, |this: &mut Group, _, cx| {
                if this.scene_read != this.scene(cx) {
                    this.load(cx);
                }
                cx.notify();
            }),
            // Coming back from a page that changes the group (permissions, the link).
            cx.observe(&nav, |this: &mut Group, _, cx| this.load(cx)),
            cx.subscribe(&model, |this: &mut Group, _, event: &CoreEvent, cx| {
                if let CoreEvent::Received(
                    Received::Message(_)
                    | Received::Deleted { .. }
                    | Received::ProfileChanged { .. }
                    | Received::GroupUpdated { .. }
                    | Received::Joined { .. }
                    | Received::RemovedFromGroup { .. }
                    | Received::RequestAnswered { .. },
                ) = event
                {
                    this.load(cx);
                }
            }),
            cx.subscribe(&query, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        let mut this = Group {
            chat,
            key,
            model,
            read: None,
            gone: false,
            query,
            scene_read: None,
            _subscriptions: subscriptions,
        };
        this.load(cx);
        this
    })
    .into()
}

/// Where a role stands: the owner first.
fn rank(role: GroupRole) -> u8 {
    match role {
        GroupRole::Owner => 4,
        GroupRole::Admin => 3,
        GroupRole::Moderator => 2,
        GroupRole::Member => 1,
        GroupRole::ReadOnly => 0,
    }
}

/// The members matching `query` by name: this account first, then by role and name.
fn members_shown(info: &GroupInfo, query: &str) -> Vec<Member> {
    let q = query.trim().to_lowercase();
    let mut shown: Vec<Member> = info
        .members
        .iter()
        .filter(|m| {
            q.is_empty() || m.name.to_lowercase().contains(&q) || (m.me && "you".contains(&q))
        })
        .cloned()
        .collect();
    shown.sort_by(|a, b| {
        b.me.cmp(&a.me)
            .then(rank(b.role).cmp(&rank(a.role)))
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    shown
}

/// What leaving means for this account.
fn leave_words(info: &GroupInfo) -> String {
    if info.channel {
        return "You'll stop getting its updates. You can follow it again from Find channels."
            .to_owned();
    }
    if info.my_role == GroupRole::Owner {
        let heir = info
            .members
            .iter()
            .find(|m| !m.me && is_admin(m.role))
            .or_else(|| info.members.iter().find(|m| !m.me));
        if let Some(heir) = heir {
            return format!(
                "You're the owner. {} will become the owner. You won't get new messages from this group.",
                heir.name
            );
        }
    }
    "You won't get new messages from this group. Members will see that you left.".to_owned()
}

impl Group {
    fn scene(&self, cx: &App) -> Option<[u8; 16]> {
        self.model
            .read(cx)
            .chat(self.chat)
            .and_then(|c| c.state.scene)
    }

    /// Reads the group again: after something changed it, here or on another device.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let chat = self.chat;
        self.scene_read = self.scene(cx);
        let scene = self.scene_read;
        run(
            cx,
            move |core| async move {
                let info = super::admin::settled(core.group_info(chat).await?);
                let requests = if info.may_moderate && info.policy.approval {
                    core.join_requests(chat).await.map(|r| r.len()).unwrap_or(0)
                } else {
                    0
                };
                let shelf = shelf_of(&core, chat).await;
                let scene = match scene {
                    Some(pack) => core
                        .packs()
                        .await
                        .ok()
                        .and_then(|packs| packs.into_iter().find(|p| p.id == pack))
                        .map(|p| SharedString::from(p.title)),
                    None => None,
                };
                Ok::<_, CoreError>(Read {
                    info,
                    requests,
                    shelf,
                    scene,
                })
            },
            |this, read, cx| {
                match read {
                    Ok(read) => {
                        this.read = Some(read);
                        this.gone = false;
                    }
                    Err(_) => this.gone = this.read.is_none(),
                }
                cx.notify();
            },
        );
    }

    fn call(&self, video: bool, window: &mut Window, cx: &mut App) {
        match &self.read {
            Some(read) if !may_call(&read.info) => {
                toast::show(ask_line(&read.info, "start calls"), cx);
            }
            _ => crate::calls::start(self.chat, video, window, cx),
        }
    }

    fn add(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(read) = &self.read else { return };
        if may_add(&read.info) {
            open_add(self.chat, &read.info, cx.weak_entity(), window, cx);
        } else {
            toast::show(ask_line(&read.info, "add members"), cx);
        }
    }

    fn leave(&self, title: &str, window: &mut Window, cx: &mut App) {
        let Some(read) = &self.read else { return };
        let (chat, channel) = (self.chat, read.info.channel);
        overlay::confirm(
            &if channel {
                format!("Unfollow \u{201C}{title}\u{201D}?")
            } else {
                format!("Exit \u{201C}{title}\u{201D}?")
            },
            &leave_words(&read.info),
            if channel { "Unfollow" } else { "Exit" },
            window,
            cx,
            move |_, cx| {
                send(
                    cx,
                    move |core| async move { core.leave_group(chat).await },
                    move |done, cx| match done {
                        Ok(()) => {
                            toast::show(
                                if channel {
                                    "Unfollowed"
                                } else {
                                    "You left the group"
                                },
                                cx,
                            );
                            nav::close_chat(cx);
                        }
                        Err(e) => toast::show(e.to_string(), cx),
                    },
                );
            },
        );
    }

    /// The photo, the name, how many are in it, then the round actions.
    fn identity(
        &self,
        title: &SharedString,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = look(window, cx);
        let chat = self.chat;
        let info = self.read.as_ref().map(|r| &r.info);
        let channel = info.is_some_and(|i| i.channel);
        let line = info.map(membership_summary);
        let mut tiles = div().w_full().flex().justify_center().gap_3().pt_2();
        if channel {
            let muted = self.model.read(cx).chat(chat).is_some_and(|c| c.muted);
            tiles = tiles.child(action_tile(
                "info-mute-tile",
                Icon::BellOff,
                if muted { "Unmute" } else { "Mute" },
                l,
                move |_, _, cx| {
                    set_muted(
                        chat,
                        if muted {
                            0
                        } else {
                            songbird_session::MUTED_ALWAYS
                        },
                        cx,
                    );
                },
            ));
        } else {
            tiles = tiles
                .child(action_tile(
                    "info-audio",
                    Icon::Phone,
                    "Audio",
                    l,
                    cx.listener(|this, _, window, cx| this.call(false, window, cx)),
                ))
                .child(action_tile(
                    "info-video",
                    Icon::Video,
                    "Video",
                    l,
                    cx.listener(|this, _, window, cx| this.call(true, window, cx)),
                ))
                .child(action_tile(
                    "info-add",
                    Icon::UserPlus,
                    "Add",
                    l,
                    cx.listener(|this, _, window, cx| this.add(window, cx)),
                ));
        }
        tiles = tiles.child(action_tile(
            "info-search",
            Icon::Search,
            "Search",
            l,
            move |_, window, cx| {
                super::shelf::open_search(chat, window, cx);
            },
        ));
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .px_4()
            .pt_4()
            .child(avatar(chat, title, 96., l, cx))
            .child(
                div()
                    .id("info-name")
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(title.clone())
                    .mt_1()
                    .max_w_full()
                    .text_size(px(dt::font::HEADING))
                    .line_height(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(l.p.foreground))
                    .text_center()
                    .child(title.clone()),
            )
            .children(line.map(|line| said(line, dt::font::SMALL, 18., l.p.muted_foreground)))
            .child(tiles)
    }
}

fn membership_summary(info: &GroupInfo) -> String {
    let mut line = if info.channel {
        format!(
            "Channel · {}",
            count(info.members.len(), "follower", "followers")
        )
    } else {
        format!("Group · {}", count(info.members.len(), "member", "members"))
    };
    if info.invitations_pending {
        line.push_str(" · Invitations pending");
    }
    line
}

impl Render for Group {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let chat = self.chat;
        let (item, reduced, my_name) = {
            let model = self.model.read(cx);
            (
                model.chat(chat).cloned(),
                !model.settings.animations,
                model.profile.name.clone(),
            )
        };
        let info = self.read.as_ref().map(|r| r.info.clone());
        let channel = info.as_ref().is_some_and(|i| i.channel)
            || item.as_ref().is_some_and(|c| c.kind == ChatKind::Channel);
        let title: SharedString = info
            .as_ref()
            .map(|i| i.title.clone())
            .or_else(|| item.as_ref().map(|c| c.title.clone()))
            .unwrap_or_default()
            .into();

        let mut body = div()
            .flex()
            .flex_col()
            .child(self.identity(&title, window, cx));

        if let Some(about) = info
            .as_ref()
            .map(|i| i.about.trim())
            .filter(|a| !a.is_empty())
        {
            body = body.child(
                group(
                    [div()
                        .px_4()
                        .py_3()
                        .child(said(
                            about.to_owned(),
                            dt::font::BODY_DESKTOP,
                            20.,
                            l.p.foreground,
                        ))
                        .into_any_element()],
                    INSET_TILE,
                    l,
                )
                .mt_4(),
            );
        }

        if self.gone {
            body = body.child(div().px_4().pt_4().child(banner(
                Tone::Info,
                Icon::Info,
                "You're no longer in this group.",
                l,
            )));
        }

        // What the chat has shared, then its own settings.
        if item.is_some() {
            let shelf = self
                .read
                .as_ref()
                .map(|r| r.shelf.clone())
                .unwrap_or_default();
            body = body
                .child(group(super::shelf::card(chat, &shelf, window, cx), INSET_TILE, l).mt_5());
        }
        if let Some(item) = &item {
            let scene = self.read.as_ref().and_then(|r| r.scene.clone());
            body = body.child(group(settings_rows(item, scene), INSET_TILE, l).mt_5());
        }

        let members = info.as_ref().map_or(0, |i| i.members.len());
        body = body.child(
            group(
                [row("info-encryption", "Encryption")
                    .tile(Icon::ShieldCheck)
                    .subtitle("Messages and calls are end-to-end encrypted. Select to learn more.")
                    .chevron()
                    .on_click(move |_, window, cx| open_encryption(members, window, cx))
                    .into_any_element()],
                INSET_TILE,
                l,
            )
            .mt_5(),
        );

        if let (Some(info), Some(read)) = (&info, &self.read) {
            // The admin pages: everyone may look, admins may change.
            let me = cx.weak_entity();
            let changed: super::admin::Changed = std::rc::Rc::new(move |cx| {
                let _gone = me.update(cx, |page, cx| page.load(cx));
            });
            let mut admin: Vec<AnyElement> = vec![
                row("info-permissions", "Group permissions")
                    .tile(Icon::Sliders)
                    .subtitle(if is_admin(info.my_role) {
                        "Choose what members can do"
                    } else {
                        "See what members can do"
                    })
                    .chevron()
                    .on_click({
                        let changed = changed.clone();
                        move |_, window, cx| {
                            super::admin::open_permissions(chat, changed.clone(), window, cx)
                        }
                    })
                    .into_any_element(),
            ];
            if info.may_manage_links {
                admin.push(
                    row("info-link", "Invite via link")
                        .tile(Icon::Link)
                        .value(if info.link.is_some() { "On" } else { "Off" })
                        .on_click({
                            let changed = changed.clone();
                            move |_, window, cx| {
                                super::admin::open_link(chat, changed.clone(), window, cx)
                            }
                        })
                        .into_any_element(),
                );
            }
            if info.may_moderate && info.policy.approval {
                let mut requests = row("info-requests", "Join requests").tile(Icon::UserPlus);
                requests = if read.requests == 0 {
                    requests.chevron()
                } else {
                    requests.value(read.requests.to_string())
                };
                admin.push(
                    requests
                        .on_click(move |_, window, cx| {
                            super::admin::open_requests(chat, window, cx)
                        })
                        .into_any_element(),
                );
            }
            admin.push(
                row("info-changes", "View member changes")
                    .tile(Icon::Clock)
                    .chevron()
                    .on_click(move |_, window, cx| super::admin::open_changes(chat, window, cx))
                    .into_any_element(),
            );
            body = body
                .child(section_title("Admin", l))
                .child(group(admin, INSET_TILE, l));

            // The members.
            let query = self.query.read(cx).value().trim().to_owned();
            let shown = members_shown(info, &query);
            let mut rows: Vec<AnyElement> = Vec::new();
            if may_add(info) && !info.channel && query.is_empty() {
                rows.push(
                    row("info-add-members", "Add members")
                        .tile(Icon::UserPlus)
                        .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)))
                        .into_any_element(),
                );
            }
            let my_role = info.my_role;
            for m in &shown {
                let mut r = row(
                    el("member", &m.account),
                    if m.me {
                        "You".to_owned()
                    } else {
                        m.name.clone()
                    },
                )
                .lead(avatar(
                    m.account,
                    if m.me { &my_name } else { &m.name },
                    36.,
                    l,
                    cx,
                ));
                if m.role != GroupRole::Member {
                    r = r.subtitle(role_label(m.role));
                }
                // An admin's own entry brings back their other devices.
                if !m.me || is_admin(my_role) {
                    let member = m.clone();
                    let this = cx.weak_entity();
                    r = r.on_click(move |_, window, cx| {
                        open_member(chat, member.clone(), my_role, this.clone(), window, cx);
                    });
                }
                rows.push(r.into_any_element());
            }
            body = body
                .child(section_title(
                    if info.channel {
                        count(info.members.len(), "follower", "followers")
                    } else {
                        count(info.members.len(), "member", "members")
                    },
                    l,
                ))
                .child(div().px_4().pb_3().flex().child(search_field(
                    &self.query,
                    if info.channel {
                        "Search followers"
                    } else {
                        "Search members"
                    },
                    l,
                )));
            if !rows.is_empty() {
                body = body.child(
                    div()
                        .id("info-members")
                        .role(Role::List)
                        .aria_label(if info.channel { "Followers" } else { "Members" })
                        .child(group(rows, INSET_AVATAR, l)),
                );
            }
            if shown.is_empty() && !query.is_empty() {
                body = body.child(footnote(
                    format!("No one matches \u{201C}{query}\u{201D}."),
                    l,
                ));
            }
        } else if !self.gone {
            body = body.child(
                div()
                    .pt_8()
                    .flex()
                    .justify_center()
                    .child(spinner(24., l, reduced)),
            );
        }

        // The ways out.
        if item.is_some() && info.is_some() {
            let (for_leave, for_report) = (title.clone(), title.clone());
            body = body.child(
                group(
                    [
                        row("info-exit", if channel { "Unfollow channel" } else { "Exit group" })
                            .tile(Icon::LogOut)
                            .danger()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.leave(&for_leave, window, cx);
                            }))
                            .into_any_element(),
                        row("info-report", if channel { "Report channel" } else { "Report group" })
                            .tile(Icon::Flag)
                            .danger()
                            .on_click(move |_, window, cx| {
                                overlay::confirm(
                                    &format!("Report \u{201C}{for_report}\u{201D}?"),
                                    "The last five messages in this chat are sent to Songbird so we can review them. Nobody in the group is told.",
                                    "Report",
                                    window,
                                    cx,
                                    move |_, cx| {
                                        send(
                                            cx,
                                            move |core| async move { core.report_group(chat, 0, 5).await },
                                            |done, cx| match done {
                                                Ok(_) => toast::show("Reported. Thank you.", cx),
                                                Err(_) => toast::show(
                                                    "The report couldn't be sent. Try again in a while.",
                                                    cx,
                                                ),
                                            },
                                        );
                                    },
                                );
                            })
                            .into_any_element(),
                    ],
                    INSET_TILE,
                    l,
                )
                .mt_5(),
            );
        } else if self.gone && item.is_some() {
            let for_delete = title.clone();
            body = body.child(
                group(
                    [row("info-delete", "Delete chat")
                        .tile(Icon::Trash)
                        .danger()
                        .on_click(move |_, window, cx| {
                            super::parts::delete_chat(chat, &for_delete, window, cx);
                        })
                        .into_any_element()],
                    INSET_TILE,
                    l,
                )
                .mt_5(),
            );
        }

        let mut actions: Vec<AnyElement> = Vec::new();
        if let Some(info) = info.filter(|i| i.may_edit) {
            let this = cx.weak_entity();
            actions.push(
                button("info-edit", "Edit")
                    .ghost()
                    .small()
                    .on_click(move |_, window, cx| {
                        open_edit(info.clone(), this.clone(), window, cx)
                    })
                    .into_any_element(),
            );
        }
        page(
            self.key.clone(),
            if channel {
                "Channel info"
            } else {
                "Group info"
            },
            actions,
            body,
            window,
            cx,
        )
    }
}

/// What a group's encryption means: who can read it, and that the keys change when
/// people join or leave.
struct Encryption {
    members: usize,
}

fn open_encryption(members: usize, window: &mut Window, cx: &mut App) {
    let view = cx.new(|_| Encryption { members });
    overlay::sheet("Encryption", view.into(), window, cx);
}

impl Render for Encryption {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        div()
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .child(banner(
                Tone::Secure,
                Icon::Lock,
                "Messages and calls in this group are end-to-end encrypted.",
                l,
            ))
            .child(said(
                format!(
                    "Only the {} in this group can read, listen to or share what's sent here. Not Songbird, not anyone else. When someone joins or leaves, the keys change, so new members can't read earlier messages.",
                    count(self.members, "person", "people")
                ),
                dt::font::BODY_DESKTOP,
                20.,
                l.p.foreground,
            ))
            .child(said(
                "To check you're talking to the right people, compare safety numbers with a member: open them in the member list.",
                dt::font::SMALL,
                18.,
                l.p.muted_foreground,
            ))
            .child(
                div().flex().child(
                    button("encryption-sees", "What Songbird can see")
                        .outline()
                        .on_click(|_, window, cx| {
                            overlay::close_sheet(window, cx);
                            crate::you::open(crate::you::Setting::WhatSongbirdSees, window, cx);
                        }),
                ),
            )
    }
}

/// One member: message them, see their safety number, change their role, remove
/// them.
struct MemberSheet {
    chat: [u8; 16],
    member: Member,
    my_role: GroupRole,
    page: WeakEntity<Group>,
}

fn open_member(
    chat: [u8; 16],
    member: Member,
    my_role: GroupRole,
    page: WeakEntity<Group>,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|_| MemberSheet {
        chat,
        member,
        my_role,
        page,
    });
    overlay::sheet("Group member", view.into(), window, cx);
}

/// Changes the group and, when it took, reads it again and says so.
fn change_group<Fut>(
    page: WeakEntity<Group>,
    done_words: SharedString,
    cx: &mut App,
    work: impl FnOnce(std::sync::Arc<songbird_session::Core>) -> Fut + Send + 'static,
) where
    Fut: Future<Output = Result<(), CoreError>> + Send + 'static,
{
    send(cx, work, move |done, cx| match done {
        Ok(()) => {
            if !done_words.is_empty() {
                toast::show(done_words, cx);
            }
            let _gone = page.update(cx, |page, cx| page.load(cx));
        }
        Err(e) => toast::show(e.to_string(), cx),
    });
}

impl MemberSheet {
    fn set_role(&self, role: GroupRole, words: String, window: &mut Window, cx: &mut App) {
        let (chat, account) = (self.chat, self.member.account);
        overlay::close_sheet(window, cx);
        change_group(
            self.page.clone(),
            words.into(),
            cx,
            move |core| async move { core.set_role(chat, account, role).await },
        );
    }
}

impl Render for MemberSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (chat, account) = (self.chat, self.member.account);
        let name: SharedString = self.member.name.clone().into();
        let first: SharedString = first_word(&name).to_owned().into();
        let role = self.member.role;
        let head = div()
            .id("member-head")
            .spoken(SharedString::from(format!("{name}, {}", role_label(role))))
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .pt_1()
            .pb_3()
            .child(avatar(account, &name, 48., l, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        text(name.clone(), dt::font::TITLE, 22., l.p.foreground)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(text(
                        role_label(role),
                        dt::font::SMALL,
                        18.,
                        l.p.muted_foreground,
                    )),
            );
        let for_safety = name.clone();
        let first_rows: Vec<AnyElement> = vec![
            row("member-message", format!("Message {first}"))
                .tile(Icon::Chats)
                .on_click(move |_, window, cx| {
                    overlay::close_sheet(window, cx);
                    nav::open_chat(account, cx);
                })
                .into_any_element(),
            row("member-safety", "View safety number")
                .tile(Icon::ShieldCheck)
                .on_click(move |_, window, cx| {
                    overlay::close_sheet(window, cx);
                    super::safety::open(account, for_safety.clone(), window, cx);
                })
                .into_any_element(),
        ];
        let mut body = div().flex().flex_col().pb_4().child(head);
        let mine = self.member.me;
        let again = |page: WeakEntity<Group>| {
            let done = if mine {
                "Your other devices were added again".to_owned()
            } else {
                format!("{first} was added again")
            };
            row("member-again", "Add again")
                .tile(Icon::UserPlus)
                .subtitle(if mine {
                    "For your other device, if it was away for more than 30 days and can’t read \
                     new messages."
                } else {
                    "For someone who was away for more than 30 days and can’t read new messages."
                })
                .on_click(move |_, window, cx| {
                    overlay::close_sheet(window, cx);
                    change_group(
                        page.clone(),
                        done.clone().into(),
                        cx,
                        move |core| async move { core.add_again(chat, account).await },
                    );
                })
                .into_any_element()
        };
        if mine {
            return body.child(group(vec![again(self.page.clone())], INSET_TILE, l));
        }
        body = body.child(group(first_rows, INSET_TILE, l));
        if is_admin(self.my_role) && role != GroupRole::Owner {
            let mut rows: Vec<AnyElement> = Vec::new();
            if is_admin(role) {
                let words = format!("{first} is no longer an admin");
                rows.push(
                    row("member-dismiss", "Dismiss as admin")
                        .tile(Icon::Shield)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_role(GroupRole::Member, words.clone(), window, cx);
                        }))
                        .into_any_element(),
                );
            } else {
                let words = format!("{first} is now an admin");
                rows.push(
                    row("member-admin", "Make group admin")
                        .tile(Icon::Shield)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_role(GroupRole::Admin, words.clone(), window, cx);
                        }))
                        .into_any_element(),
                );
            }
            if role == GroupRole::Moderator {
                let words = format!("{first} is no longer a moderator");
                rows.push(
                    row("member-unmoderate", "Dismiss as moderator")
                        .tile(Icon::Hand)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_role(GroupRole::Member, words.clone(), window, cx);
                        }))
                        .into_any_element(),
                );
            } else if !is_admin(role) {
                let words = format!("{first} is now a moderator");
                rows.push(
                    row("member-moderator", "Make moderator")
                        .tile(Icon::Hand)
                        .subtitle("Moderators pin messages and delete others' messages.")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_role(GroupRole::Moderator, words.clone(), window, cx);
                        }))
                        .into_any_element(),
                );
            }
            rows.push(again(self.page.clone()));
            let (page, shown) = (self.page.clone(), name.clone());
            rows.push(
                row("member-remove", "Remove from group")
                    .tile(Icon::Ban)
                    .danger()
                    .on_click(move |_, window, cx| {
                        let (page, shown) = (page.clone(), shown.clone());
                        overlay::close_sheet(window, cx);
                        overlay::confirm(
                            &format!("Remove {shown}?"),
                            "They stop getting this group's messages. The group's keys change, so they can't read what comes next.",
                            "Remove",
                            window,
                            cx,
                            move |_, cx| {
                                change_group(
                                    page,
                                    format!("{shown} removed").into(),
                                    cx,
                                    move |core| async move {
                                        core.remove_members(chat, vec![account]).await
                                    },
                                );
                            },
                        );
                    })
                    .into_any_element(),
            );
            body = body.child(group(rows, INSET_TILE, l).mt_4());
        } else if role == GroupRole::Owner {
            body = body.child(footnote(
                "The owner can't be removed or dismissed. They can hand the group over by leaving it.",
                l,
            ));
        }
        body
    }
}

/// Add people to a group: the people this account has a chat with who aren't in it.
struct AddMembers {
    chat: [u8; 16],
    existing: HashSet<[u8; 16]>,
    model: Entity<AppModel>,
    picked: Vec<[u8; 16]>,
    query: Entity<InputState>,
    busy: bool,
    page: WeakEntity<Group>,
    _subscription: Subscription,
}

fn open_add(
    chat: [u8; 16],
    info: &GroupInfo,
    page: WeakEntity<Group>,
    window: &mut Window,
    cx: &mut App,
) {
    let existing: HashSet<[u8; 16]> = info.members.iter().map(|m| m.account).collect();
    let view = cx.new(|cx| {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search name"));
        let subscription = cx.subscribe(&query, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        query.update(cx, |input, cx| input.focus(window, cx));
        AddMembers {
            chat,
            existing,
            model: model(cx),
            picked: Vec::new(),
            query,
            busy: false,
            page,
            _subscription: subscription,
        }
    });
    overlay::sheet("Add members", view.into(), window, cx);
}

impl AddMembers {
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picked.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let (chat, accounts, page) = (self.chat, self.picked.clone(), self.page.clone());
        let words = format!("{} added", count(accounts.len(), "person", "people"));
        let sheet = window.window_handle();
        run(
            cx,
            move |core| async move { core.add_members(chat, accounts).await },
            move |this: &mut Self, done, cx| {
                this.busy = false;
                match done {
                    Ok(()) => {
                        toast::show(words, cx);
                        let _gone = page.update(cx, |page, cx| page.load(cx));
                        let _closed = sheet.update(cx, |_, window, cx| {
                            overlay::close_sheet(window, cx);
                        });
                    }
                    Err(e) => toast::show(e.to_string(), cx),
                }
                cx.notify();
            },
        );
    }
}

impl Render for AddMembers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let query = self.query.read(cx).value().trim().to_lowercase();
        let people: Vec<([u8; 16], String)> = self
            .model
            .read(cx)
            .chats
            .iter()
            .filter(|c| {
                c.kind == ChatKind::Direct
                    && !c.request
                    && !c.blocked
                    && !self.existing.contains(&c.id)
                    && (query.is_empty() || c.title.to_lowercase().contains(&query))
            })
            .map(|c| (c.id, c.title.clone()))
            .collect();
        let rows: Vec<AnyElement> = people
            .iter()
            .map(|(id, name)| {
                let id = *id;
                let on = self.picked.contains(&id);
                row(el("add-person", &id), name.clone())
                    .lead(avatar(id, name, 36., l, cx))
                    .check(on)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if on {
                            this.picked.retain(|p| *p != id);
                        } else {
                            this.picked.push(id);
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let n = self.picked.len();
        let mut body =
            div()
                .flex()
                .flex_col()
                .pb_4()
                .child(div().px_4().pb_3().flex().child(search_field(
                    &self.query,
                    "Search name",
                    l,
                )));
        if rows.is_empty() {
            body = body
                .child(
                    div().px_4().pt_4().flex().justify_center().child(
                        said("No one to add", dt::font::TITLE, 22., l.p.foreground)
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
                )
                .child(div().px_4().pb_4().flex().justify_center().child(said(
                    "People you've chatted with show here.",
                    dt::font::BODY_DESKTOP,
                    20.,
                    l.p.muted_foreground,
                )));
        } else {
            body = body.child(group(rows, INSET_AVATAR, l));
        }
        body.child(
            div()
                .px_4()
                .pt_4()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    button("add-cancel", "Cancel")
                        .ghost()
                        .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
                )
                .child(
                    button(
                        "add-confirm",
                        if self.busy {
                            "Adding…".to_owned()
                        } else if n == 0 {
                            "Add".to_owned()
                        } else if n == 1 {
                            "Add 1 person".to_owned()
                        } else {
                            format!("Add {n} people")
                        },
                    )
                    .primary()
                    .disabled(n == 0 || self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                ),
        )
    }
}

/// Edit a group's photo, name and description. Opened only for those who
/// may edit the group's info; a photo change applies at once.
struct Edit {
    info: GroupInfo,
    title: Entity<InputState>,
    about: Entity<TextareaState>,
    /// Whether the group has a photo; `None` until read.
    has_photo: Option<bool>,
    busy: bool,
    problem: Option<SharedString>,
    page: WeakEntity<Group>,
    _subscriptions: Vec<Subscription>,
}

fn open_edit(info: GroupInfo, page: WeakEntity<Group>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let title = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Group name")
                .default_value(info.title.clone())
        });
        let about = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Add a description")
                .auto_grow(3, 8)
                .default_value(info.about.clone())
        });
        let subscriptions = vec![
            cx.subscribe(&title, |this: &mut Edit, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.problem = None;
                    cx.notify();
                }
            }),
            cx.observe(&model(cx), |_, _, cx| cx.notify()),
        ];
        let gid = info.id;
        run(
            cx,
            move |core| async move { core.group_photo(gid).await },
            |this: &mut Edit, photo, cx| {
                this.has_photo = Some(matches!(photo, Ok(Some(_))));
                cx.notify();
            },
        );
        Edit {
            info,
            title,
            about,
            has_photo: None,
            busy: false,
            problem: None,
            page,
            _subscriptions: subscriptions,
        }
    });
    overlay::sheet("Edit group info", view.into(), window, cx);
}

impl Edit {
    /// Sets the group's photo (a JPEG made small, as the profile photo is) or takes it away.
    fn set_photo(&mut self, jpeg: Option<Vec<u8>>, cx: &mut Context<Self>) {
        let gid = self.info.id;
        let has = jpeg.is_some();
        self.busy = true;
        cx.notify();
        run(
            cx,
            move |core| async move { core.set_group_photo(gid, jpeg).await },
            move |this: &mut Self, done, cx| {
                this.busy = false;
                match done {
                    Ok(()) => {
                        this.has_photo = Some(has);
                        model(cx).update(cx, |model, cx| model.forget_photo(gid, cx));
                        toast::show(
                            if has {
                                "Group photo updated"
                            } else {
                                "Group photo removed"
                            },
                            cx,
                        );
                        let _gone = this.page.update(cx, |page, cx| page.load(cx));
                    }
                    Err(e) => toast::show(e.to_string(), cx),
                }
                cx.notify();
            },
        );
    }

    /// Asks for a picture with the system's file dialog, and sets it.
    fn choose_photo(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let jpeg = cx
                .background_executor()
                .spawn(async move {
                    std::fs::read(&path)
                        .ok()
                        .and_then(|bytes| avatar_jpeg(&bytes))
                })
                .await;
            let _gone = this.update(cx, |this, cx| match jpeg {
                Some(jpeg) => this.set_photo(Some(jpeg), cx),
                None => toast::show("That photo couldn't be read.", cx),
            });
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.title.read(cx).value().trim().to_owned();
        let about = self.about.read(cx).value().trim().to_owned();
        if title.is_empty() || self.busy {
            return;
        }
        let new_title = (title != self.info.title).then_some(title);
        let new_about = (about != self.info.about).then_some(about);
        if new_title.is_none() && new_about.is_none() {
            overlay::close_sheet(window, cx);
            return;
        }
        self.busy = true;
        cx.notify();
        let (gid, page) = (self.info.id, self.page.clone());
        let sheet = window.window_handle();
        run(
            cx,
            move |core| async move { core.set_group_info(gid, new_title, new_about).await },
            move |this: &mut Self, done, cx| {
                this.busy = false;
                match done {
                    Ok(()) => {
                        let _gone = page.update(cx, |page, cx| page.load(cx));
                        let _closed = sheet.update(cx, |_, window, cx| {
                            overlay::close_sheet(window, cx);
                        });
                    }
                    Err(e) => this.problem = Some(e.to_string().into()),
                }
                cx.notify();
            },
        );
    }
}

impl Render for Edit {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let empty = self.title.read(cx).value().trim().is_empty();
        let busy = self.busy;
        let has_photo = self.has_photo == Some(true);
        let mut photo_buttons = div().flex().flex_col().items_start().gap_2().child(
            button(
                "edit-photo",
                if has_photo {
                    "Change photo"
                } else {
                    "Add photo"
                },
            )
            .outline()
            .small()
            .disabled(busy || self.has_photo.is_none())
            .on_click(cx.listener(|this, _, _, cx| this.choose_photo(cx))),
        );
        if has_photo {
            photo_buttons = photo_buttons.child(
                button("edit-photo-remove", "Remove photo")
                    .danger()
                    .small()
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.set_photo(None, cx))),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(avatar(self.info.id, &self.info.title, 64., l, cx))
                    .child(photo_buttons),
            )
            .child(said(
                "Everyone in the group sees the photo, the name and the description. They're encrypted like the group's messages.",
                dt::font::SMALL,
                18.,
                l.p.muted_foreground,
            ))
            .child(labelled_field(
                &self.title,
                "Group name",
                None,
                self.problem.clone(),
                l,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        text("Description", dt::font::SMALL, 18., l.p.muted_foreground)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        div()
                            .rounded(px(l.r.control))
                            .bg(c(l.p.card))
                            .border_1()
                            .border_color(c(l.p.input))
                            .text_size(px(dt::font::BODY_DESKTOP))
                            .child(
                                Textarea::new(&self.about)
                                    .appearance(false)
                                    .aria_label("Description"),
                            ),
                    )
                    .child(text(
                        "Shown at the top of the group's info.",
                        dt::font::SMALL,
                        18.,
                        l.p.muted_foreground,
                    )),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        button("edit-cancel", "Cancel")
                            .ghost()
                            .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
                    )
                    .child(
                        button("edit-save", if busy { "Saving…" } else { "Save" })
                            .primary()
                            .disabled(empty || busy)
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use songbird_session::GroupPolicy;

    fn member(name: &str, role: GroupRole, me: bool) -> Member {
        Member {
            account: [name.len() as u8; 16],
            name: name.to_owned(),
            role,
            me,
        }
    }

    fn info(my_role: GroupRole, members: Vec<Member>) -> GroupInfo {
        GroupInfo {
            id: [1; 16],
            title: "Trip".to_owned(),
            removal_pending: false,
            missing_devices: false,
            invitations_pending: false,
            about: String::new(),
            channel: false,
            my_role,
            members,
            policy: GroupPolicy {
                admins_send: false,
                admins_add: false,
                admins_edit: false,
                admins_call: false,
                approval: false,
            },
            link: None,
            link_terms: None,
            may_edit: true,
            may_manage_links: true,
            may_moderate: true,
            receipts: true,
        }
    }

    #[test]
    fn roster_size_does_not_imply_invitation_delivery() {
        let mut group = info(
            GroupRole::Owner,
            vec![
                member("Ana", GroupRole::Owner, true),
                member("Mara", GroupRole::Member, false),
            ],
        );
        group.invitations_pending = true;
        assert_eq!(
            membership_summary(&group),
            "Group · 2 members · Invitations pending"
        );
        group.invitations_pending = false;
        assert_eq!(membership_summary(&group), "Group · 2 members");
        group.channel = true;
        assert_eq!(membership_summary(&group), "Channel · 2 followers");
    }

    #[test]
    fn members_show_this_account_first_then_by_role() {
        let g = info(
            GroupRole::Member,
            vec![
                member("Zed", GroupRole::Member, false),
                member("Mara", GroupRole::Owner, false),
                member("Ana P", GroupRole::Member, true),
                member("Bo", GroupRole::Admin, false),
            ],
        );
        let names: Vec<String> = members_shown(&g, "").into_iter().map(|m| m.name).collect();
        assert_eq!(names, ["Ana P", "Mara", "Bo", "Zed"]);
        let found: Vec<String> = members_shown(&g, "ma")
            .into_iter()
            .map(|m| m.name)
            .collect();
        assert_eq!(found, ["Mara"]);
    }

    #[test]
    fn an_owner_leaving_names_the_heir() {
        let g = info(
            GroupRole::Owner,
            vec![
                member("Ana", GroupRole::Owner, true),
                member("Ion", GroupRole::Member, false),
                member("Mara", GroupRole::Admin, false),
            ],
        );
        assert!(leave_words(&g).contains("Mara will become the owner"));
        let plain = info(
            GroupRole::Member,
            vec![member("Ana", GroupRole::Member, true)],
        );
        assert!(leave_words(&plain).contains("Members will see that you left"));
    }
}
