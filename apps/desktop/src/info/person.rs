//! Contact info (MSG-61 to MSG-66): who they are, what the chat has shared, the chat's own
//! settings, the encryption and the safety number, the groups in common, and the ways out.

use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, FontWeight, Role, SharedString, Subscription,
    Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{ChatItem, ChatKind, CoreEvent, Known, Received, SavedContact};

use super::parts::{
    Shelf, action_tile, copy, count, delete_chat, el, first_word, presence_line, settings_rows,
    shelf_of,
};
use crate::core::model::{AppModel, core, model, run, send};
use crate::design::avatar::Presence;
use crate::design::overlay;
use crate::design::time::now_ms;
use crate::design::{
    INSET_AVATAR, INSET_TILE, Icon, avatar, avatar_with_presence, c, footnote, group, icon, look,
    ring, row, said, section_title, text, toast,
};
use crate::shell::nav;
use crate::shell::page::page;

/// What the page reads from the core besides the model.
#[derive(Default)]
struct Read {
    known: Known,
    blocked: bool,
    nudges: bool,
    shelf: Shelf,
    /// The groups both are in: id, title, how many members.
    common: Vec<([u8; 16], String, usize)>,
    scene: Option<SharedString>,
}

/// One person's info page.
pub struct Person {
    account: [u8; 16],
    key: SharedString,
    model: Entity<AppModel>,
    read: Option<Read>,
    /// What the last read was made for: the chat's scene and how many chats there are.
    read_for: (Option<[u8; 16]>, usize),
    _subscriptions: Vec<Subscription>,
}

/// The info page of the person `account`.
pub fn build(account: [u8; 16], key: SharedString, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let model = model(cx);
        let nav = nav::state(cx);
        let subscriptions = vec![
            cx.observe(&model, |this: &mut Person, _, cx| {
                if this.read_for != this.reads_for(cx) {
                    this.load(cx);
                }
                cx.notify();
            }),
            // Coming back from a page that may have changed what this one counts (a message
            // unstarred, a scene chosen).
            cx.observe(&nav, |this: &mut Person, _, cx| this.load(cx)),
            cx.subscribe(&model, |this: &mut Person, _, event: &CoreEvent, cx| {
                if let CoreEvent::Received(
                    Received::Message(_)
                    | Received::Deleted { .. }
                    | Received::ProfileChanged { .. }
                    | Received::GroupUpdated { .. }
                    | Received::Joined { .. }
                    | Received::RemovedFromGroup { .. },
                ) = event
                {
                    this.load(cx);
                }
            }),
        ];
        // Their profile as it is now, not as this device last saw it.
        send(
            cx,
            move |core| async move { core.refresh_profile(account).await },
            |_, _| {},
        );
        let mut this = Person {
            account,
            key,
            model,
            read: None,
            read_for: (None, 0),
            _subscriptions: subscriptions,
        };
        this.load(cx);
        this
    })
    .into()
}

impl Person {
    fn reads_for(&self, cx: &App) -> (Option<[u8; 16]>, usize) {
        let model = self.model.read(cx);
        (
            model.chat(self.account).and_then(|c| c.state.scene),
            model.chats.len(),
        )
    }

    /// Reads what the model doesn't keep.
    fn load(&mut self, cx: &mut Context<Self>) {
        let account = self.account;
        self.read_for = self.reads_for(cx);
        let scene = self.read_for.0;
        let has_chat = self.model.read(cx).chat(account).is_some();
        let groups: Vec<[u8; 16]> = self
            .model
            .read(cx)
            .chats
            .iter()
            .filter(|c| matches!(c.kind, ChatKind::Group | ChatKind::Announcement))
            .map(|c| c.id)
            .collect();
        run(
            cx,
            move |core| async move {
                let known = core.known(account).await.unwrap_or_default();
                let blocked = core.is_blocked(account).await.unwrap_or(false);
                let nudges = !core
                    .nudges_off()
                    .await
                    .unwrap_or_default()
                    .contains(&account);
                let shelf = if has_chat {
                    shelf_of(&core, account).await
                } else {
                    Shelf::default()
                };
                let mut common = Vec::new();
                for gid in groups {
                    let Ok(info) = core.group_info(gid).await else {
                        continue;
                    };
                    if !info.channel && info.members.iter().any(|m| m.account == account && !m.me) {
                        common.push((gid, info.title, info.members.len()));
                    }
                }
                common.sort_by_key(|g| g.1.to_lowercase());
                let scene = match scene {
                    Some(pack) => core
                        .packs()
                        .await
                        .ok()
                        .and_then(|packs| packs.into_iter().find(|p| p.id == pack))
                        .map(|p| SharedString::from(p.title)),
                    None => None,
                };
                Read {
                    known,
                    blocked,
                    nudges,
                    shelf,
                    common,
                    scene,
                }
            },
            |this, read, cx| {
                this.read = Some(read);
                cx.notify();
            },
        );
    }

    fn set_nudges(&mut self, on: bool, cx: &mut Context<Self>) {
        match core(cx).set_chat_nudges(self.account, on) {
            Ok(()) => {
                if let Some(read) = &mut self.read {
                    read.nudges = on;
                }
                cx.notify();
            }
            Err(e) => toast::show(e.to_string(), cx),
        }
    }

    /// The chat written to a text file the person chooses (MSG-66). It leaves Songbird's
    /// encryption there: the page says so under the row.
    fn export(&mut self, cx: &mut Context<Self>) {
        let chat = self.account;
        let folder = std::env::home_dir()
            .map(|home| home.join("Downloads"))
            .filter(|downloads| downloads.is_dir())
            .or_else(std::env::home_dir)
            .unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&folder, Some("Songbird chat.txt"));
        let offset = chrono::Local::now().offset().local_minus_utc() / 60;
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            cx.update(|cx| {
                send(
                    cx,
                    move |core| async move {
                        let words = core.export_chat(chat, offset).await?;
                        Ok::<_, songbird_session::CoreError>(std::fs::write(&path, words).is_ok())
                    },
                    |done, cx| match done {
                        Ok(true) => toast::show("Chat exported", cx),
                        Ok(false) => toast::show("The export couldn't be written.", cx),
                        Err(e) => toast::show(e.to_string(), cx),
                    },
                );
            });
        })
        .detach();
    }

    /// The avatar, the name and what is known about them, then the round actions.
    fn identity(
        &self,
        name: &SharedString,
        chat: Option<&ChatItem>,
        cx: &mut Context<Self>,
        window: &Window,
    ) -> impl IntoElement + use<> {
        let l = look(window, cx);
        let account = self.account;
        let known = self
            .read
            .as_ref()
            .map(|r| r.known.clone())
            .unwrap_or_default();
        let seen = self.model.read(cx).presence.get(&account).copied();
        let verified = chat.is_some_and(|c| c.verified);
        let status = known.status.filter(|s| s.live_at(now_ms()));
        let handle = (!known.username.is_empty()).then(|| format!("@{}", known.username));
        let tiles = div()
            .w_full()
            .flex()
            .justify_center()
            .gap_3()
            .pt_2()
            .child(action_tile(
                "info-audio",
                Icon::Phone,
                "Audio",
                l,
                move |_, window, cx| {
                    crate::calls::start(account, false, window, cx);
                },
            ))
            .child(action_tile(
                "info-video",
                Icon::Video,
                "Video",
                l,
                move |_, window, cx| {
                    crate::calls::start(account, true, window, cx);
                },
            ))
            .child(if chat.is_some() {
                action_tile(
                    "info-search",
                    Icon::Search,
                    "Search",
                    l,
                    move |_, window, cx| {
                        super::shelf::open_search(account, window, cx);
                    },
                )
            } else {
                action_tile(
                    "info-message",
                    Icon::Chats,
                    "Message",
                    l,
                    move |_, _, cx| {
                        nav::open_chat(account, cx);
                    },
                )
            });
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .px_4()
            .pt_4()
            .child(avatar_with_presence(
                account,
                name,
                96.,
                seen.as_ref().and_then(Presence::of),
                l.p.pane,
                l,
                cx,
            ))
            .child(
                div()
                    .mt_1()
                    .max_w_full()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .id("info-name")
                            .role(Role::Heading)
                            .aria_level(2)
                            .aria_label(name.clone())
                            .min_w_0()
                            .text_size(px(dt::font::HEADING))
                            .line_height(px(26.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(l.p.foreground))
                            .text_center()
                            .child(name.clone()),
                    )
                    .when(verified, |el| {
                        el.child(
                            div()
                                .id("info-verified")
                                .role(Role::Image)
                                .aria_label("Verified")
                                .flex_none()
                                .child(icon(Icon::ShieldCheck, 18., l.p.success)),
                        )
                    }),
            )
            .children(handle.map(|handle| {
                let words = handle.clone();
                div()
                    .id("info-username")
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!("{handle}, copy")))
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .px_2()
                    .rounded(px(l.r.small))
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .on_click(move |_, _, cx| copy(words.clone(), "Username copied", cx))
                    .child(text(
                        handle,
                        dt::font::BODY_DESKTOP,
                        20.,
                        l.p.muted_foreground,
                    ))
            }))
            .children(seen.map(|seen| {
                let online = matches!(seen, songbird_session::Seen::Online);
                said(
                    presence_line(&seen),
                    dt::font::SMALL,
                    18.,
                    if online {
                        l.p.primary
                    } else {
                        l.p.muted_foreground
                    },
                )
            }))
            .children(status.map(|status| {
                let words = format!("{} {}", status.emoji, status.text)
                    .trim()
                    .to_owned();
                said(words, dt::font::SMALL, 18., l.p.foreground)
                    .px_3()
                    .py(px(6.))
                    .rounded_full()
                    .bg(c(l.p.secondary))
            }))
            .child(tiles)
    }
}

impl Render for Person {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let account = self.account;
        let (chat, nudges_allowed) = {
            let model = self.model.read(cx);
            (model.chat(account).cloned(), model.settings.nudges)
        };
        let known = self
            .read
            .as_ref()
            .map(|r| r.known.clone())
            .unwrap_or_default();
        let name: SharedString = chat
            .as_ref()
            .map(|c| c.title.clone())
            .filter(|title| !title.is_empty())
            .or_else(|| (!known.name.is_empty()).then(|| known.name.clone()))
            .or_else(|| (!known.username.is_empty()).then(|| known.username.clone()))
            .unwrap_or_else(|| "Songbird user".to_owned())
            .into();
        let first: SharedString = first_word(&name).to_owned().into();
        let saved: Option<SavedContact> = if known.username.is_empty() {
            None
        } else {
            self.model
                .read(cx)
                .contacts
                .iter()
                .find(|c| c.username == known.username)
                .cloned()
        };
        // Only the main device may unblock: the server keeps the block list for the phone.
        let main = core(cx).is_main_device();
        let blocked = chat.as_ref().map_or_else(
            || self.read.as_ref().is_some_and(|r| r.blocked),
            |c| c.blocked,
        );

        let mut body =
            div()
                .flex()
                .flex_col()
                .child(self.identity(&name, chat.as_ref(), cx, window));

        if !known.about.trim().is_empty() {
            body = body.child(section_title("About", l)).child(group(
                [div()
                    .px_4()
                    .py_3()
                    .child(said(
                        known.about.clone(),
                        dt::font::BODY_DESKTOP,
                        20.,
                        l.p.foreground,
                    ))
                    .into_any_element()],
                INSET_TILE,
                l,
            ));
        }

        // What the chat has shared, and its starred messages.
        if chat.is_some() {
            let shelf = self
                .read
                .as_ref()
                .map(|r| r.shelf.clone())
                .unwrap_or_default();
            body = body.child(
                group(
                    super::shelf::card(account, &shelf, window, cx),
                    INSET_TILE,
                    l,
                )
                .mt_5(),
            );
        }

        // Their place in this account's contacts.
        let contact: Option<AnyElement> = if let Some(saved) = &saved {
            let mut r = row("info-contact", "In your contacts")
                .tile(Icon::Contact)
                .chevron();
            if !saved.notes.trim().is_empty() {
                r = r.subtitle(saved.notes.clone());
            }
            Some(
                r.on_click(|_, window, cx| {
                    crate::you::open(crate::you::Setting::Contacts, window, cx);
                })
                .into_any_element(),
            )
        } else if known.username.is_empty() {
            None
        } else {
            let (shown, username) = (name.clone(), known.username.clone());
            Some(
                row("info-save", "Save to contacts")
                    .tile(Icon::UserPlus)
                    .subtitle("Add notes and groups. Encrypted, and synced to your devices.")
                    .on_click(move |_, _, cx| {
                        let saved = core(cx).save_contact(SavedContact {
                            id: String::new(),
                            name: shown.to_string(),
                            username: username.clone(),
                            notes: String::new(),
                            groups: Vec::new(),
                        });
                        match saved {
                            Ok(_) => toast::show(format!("{shown} saved to your contacts"), cx),
                            Err(e) => toast::show(e.to_string(), cx),
                        }
                    })
                    .into_any_element(),
            )
        };
        if let Some(contact) = contact {
            body = body.child(group([contact], INSET_TILE, l).mt_5());
        }

        // The chat's own settings.
        if let Some(chat) = &chat {
            let scene = self.read.as_ref().and_then(|r| r.scene.clone());
            let mut rows = settings_rows(chat, scene);
            if let (true, Some(read)) = (nudges_allowed, &self.read) {
                let on = read.nudges;
                rows.push(
                    row("info-nudges", "Nudges")
                        .tile(Icon::Zap)
                        .subtitle(if on {
                            format!("{name} can nudge you, and you can nudge them")
                        } else {
                            "Their nudges don't reach you, and you can't nudge them. They aren't told."
                                .to_owned()
                        })
                        .switch(on)
                        .on_click(cx.listener(move |this, _, _, cx| this.set_nudges(!on, cx)))
                        .into_any_element(),
                );
            }
            body = body.child(group(rows, INSET_TILE, l).mt_5());
        }

        // The encryption, and the number that proves it.
        let shown = name.clone();
        body = body.child(
            group(
                [row("info-encryption", "Encryption")
                    .tile(Icon::Lock)
                    .subtitle("Messages and calls are end-to-end encrypted. Select to verify.")
                    .chevron()
                    .on_click(move |_, window, cx| {
                        super::safety::open(account, shown.clone(), window, cx);
                    })
                    .into_any_element()],
                INSET_TILE,
                l,
            )
            .mt_5(),
        );

        // The groups both are in.
        if let Some(read) = &self.read {
            body = body.child(section_title(
                count(read.common.len(), "group in common", "groups in common"),
                l,
            ));
            if read.common.is_empty() {
                body = body.child(footnote("No groups in common.", l).mt_0());
            } else {
                let rows: Vec<AnyElement> = read
                    .common
                    .iter()
                    .map(|(gid, title, members)| {
                        let gid = *gid;
                        row(el("info-common", &gid), title.clone())
                            .lead(avatar(gid, title, 36., l, cx))
                            .subtitle(count(*members, "member", "members"))
                            .chevron()
                            .on_click(move |_, _, cx| nav::open_chat(gid, cx))
                            .into_any_element()
                    })
                    .collect();
                body = body.child(
                    div()
                        .id("info-common-list")
                        .role(Role::List)
                        .aria_label("Groups in common")
                        .child(group(rows, INSET_AVATAR, l)),
                );
            }
        }

        // The ways out.
        if let Some(chat) = &chat {
            let title = chat.title.clone();
            let mut rows: Vec<AnyElement> = vec![
                row("info-export", "Export chat")
                    .tile(Icon::Upload)
                    .on_click(cx.listener(|this, _, _, cx| this.export(cx)))
                    .into_any_element(),
                row("info-clear", "Clear chat")
                    .tile(Icon::Trash)
                    .danger()
                    .on_click(move |_, window, cx| {
                        overlay::confirm(
                            "Clear this chat?",
                            "Messages will be removed from this device.",
                            "Clear",
                            window,
                            cx,
                            move |_, cx| {
                                send(
                                    cx,
                                    move |core| async move { core.clear_chat(account).await },
                                    |done, cx| match done {
                                        Ok(()) => toast::show("Chat cleared", cx),
                                        Err(e) => toast::show(e.to_string(), cx),
                                    },
                                );
                            },
                        );
                    })
                    .into_any_element(),
            ];
            if blocked {
                rows.push(unblock_row(account, &name, &first, main));
            } else {
                let shown = name.clone();
                rows.push(
                    row("info-block", format!("Block {first}"))
                        .tile(Icon::Ban)
                        .danger()
                        .on_click(move |_, window, cx| {
                            let shown = shown.clone();
                            overlay::confirm(
                                &format!("Block {shown}?"),
                                "Blocked contacts can't call you or send you messages. They won't be told you blocked them.",
                                "Block",
                                window,
                                cx,
                                move |_, cx| {
                                    send(
                                        cx,
                                        move |core| async move { core.block(account).await },
                                        move |done, cx| match done {
                                            Ok(()) => toast::show(format!("{shown} blocked"), cx),
                                            Err(e) => toast::show(e.to_string(), cx),
                                        },
                                    );
                                },
                            );
                        })
                        .into_any_element(),
                );
            }
            rows.push(
                row("info-report", format!("Report {first}"))
                    .tile(Icon::Flag)
                    .danger()
                    .on_click(move |_, window, cx| {
                        overlay::confirm(
                            "Report this contact?",
                            "The last five messages are sent to Songbird so we can look into it. They won't be told.",
                            "Report",
                            window,
                            cx,
                            move |_, cx| {
                                send(
                                    cx,
                                    // Reason 0: other (the report says what the messages show).
                                    move |core| async move { core.report(account, 0, 5).await },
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
            );
            rows.push(
                row("info-delete", "Delete chat")
                    .tile(Icon::Trash)
                    .danger()
                    .on_click(move |_, window, cx| delete_chat(account, &title, window, cx))
                    .into_any_element(),
            );
            body = body
                .child(group(rows, INSET_TILE, l).mt_5())
                .child(footnote(
                    "An exported chat is a file on this device. Once you share it, it's no longer protected by Songbird.",
                    l,
                ));
        } else if blocked {
            body = body
                .child(group([unblock_row(account, &name, &first, main)], INSET_TILE, l).mt_5());
        }
        page(
            self.key.clone(),
            "Contact info",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

/// The row that lifts a block. The server lets only the main device do it, so on a linked
/// device it says where to go instead of offering a press that would fail.
fn unblock_row(
    account: [u8; 16],
    name: &SharedString,
    first: &SharedString,
    main: bool,
) -> AnyElement {
    let r = row("info-unblock", format!("Unblock {first}")).tile(Icon::Ban);
    if !main {
        return r
            .subtitle(format!("Blocked. Only your phone can unblock {first}."))
            .disabled(true)
            .into_any_element();
    }
    let shown = name.clone();
    r.on_click(move |_, _, cx| {
        let shown = shown.clone();
        send(
            cx,
            move |core| async move { core.unblock(account).await },
            move |done, cx| match done {
                Ok(()) => toast::show(format!("{shown} unblocked"), cx),
                Err(_) => toast::show(format!("{shown} couldn't be unblocked. Try again."), cx),
            },
        );
    })
    .into_any_element()
}
