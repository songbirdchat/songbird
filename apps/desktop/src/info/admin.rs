//! A group's admin pages: what members may do (MSG-87; what the protocol fixes is shown as
//! a fact, not a switch: GAP-22), the invite link (MSG-88), the people asking to join and
//! the log of member changes (MSG-89). Everyone may look; a member who may not change
//! something sees who to ask.

use std::rc::Rc;

use gpui_kit::{AnyElement, App, Context, Role, SharedString, Window, div, prelude::*, px};
use songbird_design_tokens as dt;
use songbird_session::{Change, CoreError, GroupInfo, GroupPolicy};

use super::parts::{ask_line, copy, el, is_admin};
use crate::core::model::{model, run};
use crate::design::overlay;
use crate::design::time::{full, now_ms, when_label};
use crate::design::{
    INSET_AVATAR, INSET_PLAIN, INSET_TILE, Icon, Tone, avatar, banner, button, empty_state,
    footnote, group, look, row, said, section_title, segmented, spinner, text, toast,
};
use crate::shell::nav;
use crate::shell::page::page;

/// What a page calls after it changed the group, so the group's own page beside it reads it
/// again.
pub type Changed = Rc<dyn Fn(&mut App)>;

/// The group as the pages show it: a link the core keeps as an empty string after it was
/// turned off is no link.
pub(super) fn settled(mut info: GroupInfo) -> GroupInfo {
    if info.link.as_deref().is_some_and(str::is_empty) {
        info.link = None;
        info.link_terms = None;
    }
    info
}

/// A page's body while the core reads.
fn loading(window: &Window, cx: &mut App) -> AnyElement {
    let l = look(window, cx);
    let reduced = !model(cx).read(cx).settings.animations;
    div()
        .pt_10()
        .flex()
        .justify_center()
        .child(spinner(24., l, reduced))
        .into_any_element()
}

/// What members may do.
struct Permissions {
    chat: [u8; 16],
    key: SharedString,
    info: Option<GroupInfo>,
    changed: Changed,
}

/// Opens the permissions of group `chat`.
pub fn open_permissions(chat: [u8; 16], changed: Changed, _window: &mut Window, cx: &mut App) {
    let key: SharedString = format!("group-permissions:{}", nav::hex(&chat)).into();
    let view = cx.new(|cx| {
        let mut this = Permissions {
            chat,
            key: key.clone(),
            info: None,
            changed,
        };
        this.load(cx);
        this
    });
    nav::push(key, view, cx);
}

impl Permissions {
    fn load(&mut self, cx: &mut Context<Self>) {
        let chat = self.chat;
        run(
            cx,
            move |core| async move { core.group_info(chat).await },
            |this: &mut Self, info, cx| {
                match info {
                    Ok(info) => this.info = Some(info),
                    Err(e) => toast::show(e.to_string(), cx),
                }
                cx.notify();
            },
        );
    }

    /// Changes one rule: shown at once, put back if the group refuses it.
    fn set(&mut self, change: impl FnOnce(&mut GroupPolicy), cx: &mut Context<Self>) {
        let Some(info) = &mut self.info else { return };
        let before = info.policy;
        change(&mut info.policy);
        let (chat, policy) = (self.chat, info.policy);
        cx.notify();
        run(
            cx,
            move |core| async move { core.set_group_policy(chat, policy).await },
            move |this: &mut Self, done, cx| match done {
                Ok(()) => (this.changed)(cx),
                Err(e) => {
                    if let Some(info) = &mut this.info {
                        info.policy = before;
                    }
                    toast::show(e.to_string(), cx);
                    cx.notify();
                }
            },
        );
    }
}

impl Render for Permissions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let Some(info) = self.info.clone() else {
            let body = loading(window, cx);
            return page(
                self.key.clone(),
                "Group permissions",
                Vec::new(),
                body,
                window,
                cx,
            );
        };
        let admin = is_admin(info.my_role);
        let p = info.policy;
        let mut body = div().flex().flex_col();
        if !admin {
            body = body.child(div().px_4().pt_4().child(banner(
                Tone::Info,
                Icon::Lock,
                ask_line(&info, "change these"),
                l,
            )));
        }
        let members_can = vec![
            row("perm-edit", "Edit group info")
                .subtitle("Change the group's name, photo, description and disappearing messages.")
                .switch(!p.admins_edit)
                .disabled(!admin)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set(|p| p.admins_edit = !p.admins_edit, cx);
                }))
                .into_any_element(),
            row("perm-add", "Add members")
                .subtitle("Add people and share the invite link. When off, only admins can.")
                .switch(!p.admins_add)
                .disabled(!admin)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set(|p| p.admins_add = !p.admins_add, cx);
                }))
                .into_any_element(),
            row("perm-send", "Send messages")
                .subtitle("When off, only admins can send. Members can still read and react.")
                .switch(!p.admins_send)
                .disabled(!admin)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set(|p| p.admins_send = !p.admins_send, cx);
                }))
                .into_any_element(),
            row("perm-call", "Start calls")
                .subtitle("Start a voice or video call with the whole group.")
                .switch(!p.admins_call)
                .disabled(!admin)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set(|p| p.admins_call = !p.admins_call, cx);
                }))
                .into_any_element(),
        ];
        body = body
            .child(section_title("Members can", l))
            .child(group(members_can, INSET_PLAIN, l))
            .child(section_title("Admins", l))
            .child(group(
                [row("perm-approval", "Approve new members")
                    .subtitle("An admin approves anyone who joins with the invite link.")
                    .switch(p.approval)
                    .disabled(!admin)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set(|p| p.approval = !p.approval, cx);
                    }))
                    .into_any_element()],
                INSET_PLAIN,
                l,
            ))
            .child(section_title("Announcement group", l))
            .child(group(
                [row("perm-announce", "Only admins can send")
                    .subtitle("Turns the group into announcements. Members read and react; admins post.")
                    .switch(p.admins_send)
                    .disabled(!admin)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set(|p| p.admins_send = !p.admins_send, cx);
                    }))
                    .into_any_element()],
                INSET_PLAIN,
                l,
            ))
            // What no group can change: said as it is, with no switch to try.
            .child(section_title("The same in every group", l))
            .child(group(
                [
                    row("perm-pin", "Pin messages")
                        .value("Admins and moderators")
                        .into_any_element(),
                    row("perm-delete", "Delete others' messages")
                        .value("Admins and moderators")
                        .into_any_element(),
                ],
                INSET_PLAIN,
                l,
            ))
            .child(footnote(
                "Set by Songbird for every group: admins and moderators pin messages and delete others' messages for everyone. Members delete only their own.",
                l,
            ))
            .child(section_title("Roles", l))
            .child(group(
                [
                    row("role-owner", "Owner")
                        .tile(Icon::Key)
                        .subtitle("Everything, including choosing admins. Nobody can remove the owner.")
                        .into_any_element(),
                    row("role-admins", "Admins")
                        .tile(Icon::Shield)
                        .subtitle("Add and remove people, approve requests, manage the link and these settings.")
                        .into_any_element(),
                    row("role-moderators", "Moderators")
                        .tile(Icon::Hand)
                        .subtitle("Pin messages and delete others' messages.")
                        .into_any_element(),
                    row("role-members", "Members")
                        .tile(Icon::Users)
                        .subtitle("What's switched on above.")
                        .into_any_element(),
                ],
                INSET_TILE,
                l,
            ))
            .child(footnote(
                "Roles and these settings are part of the group's encrypted state. Every member's app checks them; Songbird's servers can't change them.",
                l,
            ));
        page(
            self.key.clone(),
            "Group permissions",
            Vec::new(),
            body.into_any_element(),
            window,
            cx,
        )
    }
}

/// How long a new link works, in seconds (0: for ever).
const TTLS: [u64; 3] = [0, 86_400, 7 * 86_400];
/// How many people a new link lets in (0: any number).
const USES: [u32; 4] = [0, 1, 10, 100];

/// What a live link was made with (when it stops working, and for how many), in words.
fn terms_words(expires_ms: u64, max_uses: u32, now: u64) -> String {
    let until = if expires_ms == 0 {
        "This link never expires".to_owned()
    } else if expires_ms < now {
        "This link has expired".to_owned()
    } else {
        format!("This link works until {}", full(expires_ms))
    };
    let who = match max_uses {
        0 => "anyone who has it can use it".to_owned(),
        1 => "one person can use it".to_owned(),
        n => format!("up to {n} people can use it"),
    };
    format!("{until}, and {who}.")
}

/// The choice of [`TTLS`] a live link's expiry stands for.
fn ttl_of(expires_ms: u64, now: u64) -> u64 {
    if expires_ms == 0 {
        0
    } else if expires_ms.saturating_sub(now) > 86_400_000 {
        7 * 86_400
    } else {
        86_400
    }
}

/// The group's invite link.
struct Link {
    chat: [u8; 16],
    key: SharedString,
    info: Option<GroupInfo>,
    ttl: u64,
    uses: u32,
    working: bool,
    changed: Changed,
}

/// A change to a live link, made by making a new one.
#[derive(Default, Clone, Copy)]
struct Pending {
    ttl: Option<u64>,
    uses: Option<u32>,
    approval: Option<bool>,
}

/// Opens the invite link of group `chat`.
pub fn open_link(chat: [u8; 16], changed: Changed, _window: &mut Window, cx: &mut App) {
    let key: SharedString = format!("group-link:{}", nav::hex(&chat)).into();
    let view = cx.new(|cx| {
        let mut this = Link {
            chat,
            key: key.clone(),
            info: None,
            ttl: 7 * 86_400,
            uses: 0,
            working: false,
            changed,
        };
        this.load(true, cx);
        this
    });
    nav::push(key, view, cx);
}

impl Link {
    /// Reads the group; `adopt` takes the live link's own terms as the choices shown.
    fn load(&mut self, adopt: bool, cx: &mut Context<Self>) {
        let chat = self.chat;
        run(
            cx,
            move |core| async move { core.group_info(chat).await.map(settled) },
            move |this: &mut Self, info, cx| {
                match info {
                    Ok(info) => {
                        if let (true, Some(terms)) = (adopt, &info.link_terms) {
                            this.uses = terms.max_uses;
                            this.ttl = ttl_of(terms.expires_ms, now_ms());
                        }
                        // Read again after a change made here: the group's page follows.
                        if this.info.replace(info).is_some() {
                            (this.changed)(cx);
                        }
                    }
                    Err(e) => toast::show(e.to_string(), cx),
                }
                this.working = false;
                cx.notify();
            },
        );
    }

    /// Makes the link with the choices shown.
    fn make(&mut self, said: Option<&'static str>, cx: &mut Context<Self>) {
        let Some(info) = &self.info else { return };
        let (chat, approval, ttl, uses) = (self.chat, info.policy.approval, self.ttl, self.uses);
        self.working = true;
        cx.notify();
        run(
            cx,
            move |core| async move { core.create_group_link(chat, approval, ttl, uses).await },
            move |this: &mut Self, made, cx| {
                match made {
                    Ok(_) => {
                        if let Some(said) = said {
                            toast::show(said, cx);
                        }
                    }
                    Err(e) => toast::show(e.to_string(), cx),
                }
                this.load(false, cx);
            },
        );
    }

    /// Applies `pending`, then revokes the link and makes a new one with it.
    fn reset(&mut self, pending: Pending, cx: &mut Context<Self>) {
        let Some(info) = &self.info else { return };
        let chat = self.chat;
        let mut policy = info.policy;
        let change_policy = pending.approval.is_some_and(|a| a != policy.approval);
        if let Some(approval) = pending.approval {
            policy.approval = approval;
        }
        if let Some(ttl) = pending.ttl {
            self.ttl = ttl;
        }
        if let Some(uses) = pending.uses {
            self.uses = uses;
        }
        let (ttl, uses) = (self.ttl, self.uses);
        self.working = true;
        cx.notify();
        run(
            cx,
            move |core| async move {
                if change_policy {
                    core.set_group_policy(chat, policy).await?;
                }
                core.revoke_group_link(chat).await?;
                core.create_group_link(chat, policy.approval, ttl, uses)
                    .await?;
                Ok::<(), CoreError>(())
            },
            |this: &mut Self, done, cx| {
                match done {
                    Ok(()) => toast::show("New link made", cx),
                    Err(e) => toast::show(e.to_string(), cx),
                }
                this.load(true, cx);
            },
        );
    }

    /// Asks before the live link is replaced.
    fn ask_reset(&mut self, pending: Pending, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        overlay::confirm(
            "Reset the invite link?",
            "The current link stops working at once. Anyone who has it will need the new one.",
            "Reset",
            window,
            cx,
            move |_, cx| {
                let _gone = this.update(cx, |this, cx| this.reset(pending, cx));
            },
        );
    }

    fn turn_off(&mut self, cx: &mut Context<Self>) {
        let chat = self.chat;
        self.working = true;
        cx.notify();
        run(
            cx,
            move |core| async move { core.revoke_group_link(chat).await },
            |this: &mut Self, done, cx| {
                match done {
                    Ok(()) => toast::show("The link no longer works", cx),
                    Err(e) => toast::show(e.to_string(), cx),
                }
                this.load(false, cx);
            },
        );
    }

    fn set_approval(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(info) = &mut self.info else { return };
        if info.link.is_some() {
            self.ask_reset(
                Pending {
                    approval: Some(on),
                    ..Pending::default()
                },
                window,
                cx,
            );
            return;
        }
        let chat = self.chat;
        let mut policy = info.policy;
        policy.approval = on;
        info.policy = policy;
        cx.notify();
        run(
            cx,
            move |core| async move { core.set_group_policy(chat, policy).await },
            |this: &mut Self, done, cx| {
                if let Err(e) = done {
                    toast::show(e.to_string(), cx);
                }
                this.load(false, cx);
            },
        );
    }
}

impl Render for Link {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let Some(info) = self.info.clone() else {
            let body = loading(window, cx);
            return page(
                self.key.clone(),
                "Invite via link",
                Vec::new(),
                body,
                window,
                cx,
            );
        };
        let working = self.working;
        let live = info.link.is_some();
        let mut body = div().flex().flex_col();
        if let Some(link) = &info.link {
            let code = crate::design::qr::qr_code(link, 180., "Code to join the group", l);
            let words = link.clone();
            body = body
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_3()
                        .px_4()
                        .pt_4()
                        .children(code)
                        .child(
                            said(link.clone(), dt::font::SMALL, 18., l.p.foreground)
                                .max_w_full()
                                .text_center(),
                        ),
                )
                .child(
                    group(
                        [
                            row("link-copy", "Copy link")
                                .tile(Icon::Copy)
                                .disabled(working)
                                .on_click(move |_, _, cx| copy(words.clone(), "Link copied", cx))
                                .into_any_element(),
                            row("link-reset", "Reset link")
                                .tile(Icon::Refresh)
                                .danger()
                                .disabled(working)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.ask_reset(Pending::default(), window, cx);
                                }))
                                .into_any_element(),
                            row("link-off", "Turn off the link")
                                .tile(Icon::Ban)
                                .danger()
                                .disabled(working)
                                .on_click(cx.listener(|_, _, window, cx| {
                                    let this = cx.weak_entity();
                                    overlay::confirm(
                                        "Turn off the link?",
                                        "It stops working at once. You can make a new one any time.",
                                        "Turn off",
                                        window,
                                        cx,
                                        move |_, cx| {
                                            let _gone = this.update(cx, |this, cx| this.turn_off(cx));
                                        },
                                    );
                                }))
                                .into_any_element(),
                        ],
                        INSET_TILE,
                        l,
                    )
                    .mt_4(),
                );
        } else {
            body = body.child(
                div().h(px(300.)).child(empty_state(
                    Icon::Link,
                    "No invite link",
                    "Make a link anyone can use to join. Share it only with people you trust.",
                    Some(
                        button(
                            "link-create",
                            if working { "Making…" } else { "Create link" },
                        )
                        .primary()
                        .disabled(working)
                        .on_click(cx.listener(|this, _, _, cx| this.make(None, cx)))
                        .into_any_element(),
                    ),
                    l,
                )),
            );
        }

        let ttl_labels: [SharedString; 3] = ["Never".into(), "1 day".into(), "7 days".into()];
        let uses_labels: [SharedString; 4] =
            ["No limit".into(), "1".into(), "10".into(), "100".into()];
        let ttl_at = TTLS.iter().position(|t| *t == self.ttl).unwrap_or(2);
        let uses_at = USES.iter().position(|u| *u == self.uses).unwrap_or(0);
        let (for_ttl, for_uses) = (cx.weak_entity(), cx.weak_entity());
        body = body
            .child(section_title("Link expires", l))
            .child(
                div().px_4().flex().child(
                    segmented(
                        "link-ttl",
                        "Link expires",
                        &ttl_labels,
                        ttl_at,
                        l,
                        move |i, window, cx| {
                            let _gone = for_ttl.update(cx, |this, cx| {
                                let ttl = TTLS[i];
                                if ttl == this.ttl || this.working {
                                    return;
                                }
                                if this.info.as_ref().is_some_and(|i| i.link.is_some()) {
                                    this.ask_reset(
                                        Pending {
                                            ttl: Some(ttl),
                                            ..Pending::default()
                                        },
                                        window,
                                        cx,
                                    );
                                } else {
                                    this.ttl = ttl;
                                    cx.notify();
                                }
                            });
                        },
                    )
                    .flex_1(),
                ),
            )
            .child(section_title("People who can join", l))
            .child(
                div().px_4().flex().child(
                    segmented(
                        "link-uses",
                        "People who can join",
                        &uses_labels,
                        uses_at,
                        l,
                        move |i, window, cx| {
                            let _gone = for_uses.update(cx, |this, cx| {
                                let uses = USES[i];
                                if uses == this.uses || this.working {
                                    return;
                                }
                                if this.info.as_ref().is_some_and(|i| i.link.is_some()) {
                                    this.ask_reset(
                                        Pending {
                                            uses: Some(uses),
                                            ..Pending::default()
                                        },
                                        window,
                                        cx,
                                    );
                                } else {
                                    this.uses = uses;
                                    cx.notify();
                                }
                            });
                        },
                    )
                    .flex_1(),
                ),
            );
        if live {
            if let Some(terms) = &info.link_terms {
                body = body.child(footnote(
                    terms_words(terms.expires_ms, terms.max_uses, now_ms()),
                    l,
                ));
            }
            body = body.child(footnote(
                "Changing these makes a new link. The current one stops working.",
                l,
            ));
        }
        let approval = info.policy.approval;
        let admin = is_admin(info.my_role);
        body = body
            .child(
                group(
                    [row("link-approval", "Approve new members")
                        .subtitle("An admin approves each person who uses the link.")
                        .switch(approval)
                        .disabled(!admin || working)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_approval(!approval, window, cx);
                        }))
                        .into_any_element()],
                    INSET_PLAIN,
                    l,
                )
                .mt_5(),
            )
            .children((!admin).then(|| footnote(ask_line(&info, "change this"), l)))
            .child(footnote(
                "Anyone with the link sees the group's name and photo and can ask to join. The link itself never shows the group's messages.",
                l,
            ));
        page(
            self.key.clone(),
            "Invite via link",
            Vec::new(),
            body.into_any_element(),
            window,
            cx,
        )
    }
}

/// The people asking to join.
struct Requests {
    chat: [u8; 16],
    key: SharedString,
    /// Who asks, their name, and when.
    waiting: Option<Vec<([u8; 16], String, u64)>>,
}

/// Opens the join requests of group `chat`.
pub fn open_requests(chat: [u8; 16], _window: &mut Window, cx: &mut App) {
    let key: SharedString = format!("group-requests:{}", nav::hex(&chat)).into();
    let view = cx.new(|cx| {
        let mut this = Requests {
            chat,
            key: key.clone(),
            waiting: None,
        };
        this.load(cx);
        this
    });
    nav::push(key, view, cx);
}

impl Requests {
    fn load(&mut self, cx: &mut Context<Self>) {
        let chat = self.chat;
        run(
            cx,
            move |core| async move {
                let asked = core.join_requests(chat).await?;
                let mut waiting = Vec::with_capacity(asked.len());
                let now = now_ms();
                // The server answers how long ago each asked, in seconds (its `age_secs`),
                // though the core calls the number "when, ms".
                for (account, age_secs) in asked {
                    let at = now.saturating_sub(age_secs.saturating_mul(1000));
                    // Someone this device has never met: their profile is fetched first.
                    let mut known = core.known(account).await.unwrap_or_default();
                    if known.name.is_empty() && core.refresh_profile(account).await.is_ok() {
                        known = core.known(account).await.unwrap_or_default();
                    }
                    let name = if !known.name.is_empty() {
                        known.name
                    } else if !known.username.is_empty() {
                        format!("@{}", known.username)
                    } else {
                        "Someone new".to_owned()
                    };
                    waiting.push((account, name, at));
                }
                Ok::<_, CoreError>(waiting)
            },
            |this: &mut Self, waiting, cx| {
                match waiting {
                    Ok(waiting) => this.waiting = Some(waiting),
                    Err(e) => {
                        this.waiting = Some(Vec::new());
                        toast::show(e.to_string(), cx);
                    }
                }
                cx.notify();
            },
        );
    }

    fn answer(&mut self, account: [u8; 16], approve: bool, cx: &mut Context<Self>) {
        let chat = self.chat;
        run(
            cx,
            move |core| async move { core.answer_join_request(chat, account, approve).await },
            move |this: &mut Self, done, cx| {
                match done {
                    Ok(()) => {
                        if let Some(waiting) = &mut this.waiting {
                            waiting.retain(|w| w.0 != account);
                        }
                        toast::show(if approve { "Approved" } else { "Declined" }, cx);
                    }
                    Err(e) => toast::show(e.to_string(), cx),
                }
                cx.notify();
            },
        );
    }
}

impl Render for Requests {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let body: AnyElement = match &self.waiting {
            None => loading(window, cx),
            Some(waiting) if waiting.is_empty() => div()
                .pt_4()
                .child(footnote("No one is waiting.", l))
                .into_any_element(),
            Some(waiting) => {
                let rows: Vec<AnyElement> = waiting
                    .iter()
                    .map(|(account, name, at)| {
                        let account = *account;
                        let buttons = div()
                            .flex()
                            .flex_none()
                            .gap_2()
                            .child(
                                button(el("request-decline", &account), "Decline")
                                    .outline()
                                    .small()
                                    .spoken(format!("Decline {name}"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.answer(account, false, cx);
                                    })),
                            )
                            .child(
                                button(el("request-approve", &account), "Approve")
                                    .primary()
                                    .small()
                                    .spoken(format!("Approve {name}"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.answer(account, true, cx);
                                    })),
                            );
                        row(el("request", &account), name.clone())
                            .lead(avatar(account, name, 36., l, cx))
                            .subtitle(format!("Asked {}", when_label(*at)))
                            .trailing(buttons)
                            .into_any_element()
                    })
                    .collect();
                div()
                    .pt_4()
                    .child(
                        div()
                            .id("requests-list")
                            .role(Role::List)
                            .aria_label("Join requests")
                            .child(group(rows, INSET_AVATAR, l)),
                    )
                    .child(footnote(
                        "Someone you approve joins at once and reads what is sent from then on.",
                        l,
                    ))
                    .into_any_element()
            }
        };
        page(
            self.key.clone(),
            "Join requests",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

/// Who joined, left, and changed what.
struct Changes {
    key: SharedString,
    changes: Option<Vec<Change>>,
}

/// Opens the member changes of group `chat`.
pub fn open_changes(chat: [u8; 16], _window: &mut Window, cx: &mut App) {
    let key: SharedString = format!("group-changes:{}", nav::hex(&chat)).into();
    let view = cx.new(|cx| {
        run(
            cx,
            move |core| async move { core.change_log(chat).await },
            |this: &mut Changes, log, cx| {
                // The newest first.
                this.changes = Some(
                    log.map(|mut log| {
                        log.reverse();
                        log
                    })
                    .unwrap_or_default(),
                );
                cx.notify();
            },
        );
        Changes {
            key: key.clone(),
            changes: None,
        }
    });
    nav::push(key, view, cx);
}

impl Render for Changes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let body: AnyElement = match &self.changes {
            None => loading(window, cx),
            Some(changes) if changes.is_empty() => div()
                .h(px(260.))
                .child(empty_state(
                    Icon::Clock,
                    "No changes yet",
                    "Who joins, leaves or changes the group shows here.",
                    None,
                    l,
                ))
                .into_any_element(),
            Some(changes) => {
                let rows: Vec<AnyElement> = changes
                    .iter()
                    .enumerate()
                    .map(|(i, change)| {
                        let when = full(change.at_ms);
                        div()
                            .id(("change", i))
                            .role(Role::ListItem)
                            .aria_label(SharedString::from(format!("{}, {when}", change.text)))
                            .px_4()
                            .py_2()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(text(
                                change.text.clone(),
                                dt::font::BODY_DESKTOP,
                                20.,
                                l.p.foreground,
                            ))
                            .child(text(when, dt::font::CAPTION, 16., l.p.muted_foreground))
                            .into_any_element()
                    })
                    .collect();
                div()
                    .pt_4()
                    .child(
                        div()
                            .id("changes-list")
                            .role(Role::List)
                            .aria_label("Member changes")
                            .child(group(rows, INSET_PLAIN, l)),
                    )
                    .into_any_element()
            }
        };
        page(
            self.key.clone(),
            "Member changes",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_links_terms_read_in_words() {
        assert_eq!(
            terms_words(0, 0, 1000),
            "This link never expires, and anyone who has it can use it."
        );
        assert_eq!(
            terms_words(500, 1, 1000),
            "This link has expired, and one person can use it."
        );
        assert!(terms_words(0, 10, 0).ends_with("up to 10 people can use it."));
    }

    #[test]
    fn a_links_expiry_maps_to_its_choice() {
        let day = 86_400_000;
        assert_eq!(ttl_of(0, 5), 0);
        assert_eq!(ttl_of(day - 5, 0), 86_400);
        assert_eq!(ttl_of(6 * day, 0), 7 * 86_400);
    }
}
