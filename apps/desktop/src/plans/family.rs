//! Family (PL-5): the manager's seats (one link each, sent by hand), inviting and removing;
//! for anyone else, joining someone's family with the link they were sent, or leaving it.
//! Members never see each other's chats, contacts or activity. A seat's link is shown and
//! copied on the device that made it, and nowhere else (D-0232).

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, SharedString, Subscription, Window, div,
    prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{CoreError, FamilySeat, MAX_SEATS};

use super::facts::{self, Facts, Reading};
use super::parts::{card_heading, copy, initials_circle, loading, noted_field, reduced, words};
use crate::core::model::{AppModel, model, run};
use crate::design::overlay;
use crate::design::parts::Spoken as _;
use crate::design::{
    INSET_AVATAR, Icon, Look, Tone, avatar, banner, button, c, empty_state, footnote, group,
    icon_btn, look, muted, row, section_title, text, toast,
};
use crate::shell::nav;
use crate::shell::page::page;

const KEY: &str = "plans-family";

struct FamilyPage {
    model: Entity<AppModel>,
    facts: Entity<Facts>,
    link: Entity<InputState>,
    busy: bool,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// Opens Family.
pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = model(cx);
        let facts = facts::facts(cx);
        let link =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://songbird.chat/family#…"));
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&facts, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &link,
                window,
                |this: &mut FamilyPage, _, event: &InputEvent, _, cx| match event {
                    InputEvent::PressEnter { .. } => this.join(cx),
                    InputEvent::Change => {
                        this.problem = None;
                        cx.notify();
                    }
                    _ => {}
                },
            ),
        ];
        FamilyPage {
            model,
            facts,
            link,
            busy: false,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    facts::load(cx);
    nav::push(KEY, view, cx);
}

impl FamilyPage {
    /// Keeps the seat link the person was sent, then claims the seat.
    fn join(&mut self, cx: &mut Context<Self>) {
        let link = self.link.read(cx).value().trim().to_owned();
        if link.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        self.problem = None;
        cx.notify();
        run(
            cx,
            |core| async move {
                core.join_family(link).await?;
                // The seat may hold nothing yet: Plus then starts when its manager's month does.
                let now = core.claim_seat().await.unwrap_or(false);
                let _plan = core.refresh_plan().await;
                Ok(now)
            },
            |this, joined: Result<bool, CoreError>, cx| {
                this.busy = false;
                match joined {
                    Ok(true) => toast::show("You're in the family. Plus is on.", cx),
                    Ok(false) => toast::show(
                        "You're in the family. Plus starts when this month's seat is ready.",
                        cx,
                    ),
                    Err(e) => this.problem = Some(words(&e)),
                }
                facts::load(cx);
                cx.notify();
            },
        );
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        run(
            cx,
            |core| async move { core.leave_family().await },
            |this, left: Result<(), CoreError>, cx| {
                this.busy = false;
                match left {
                    Ok(()) => toast::show("You left the family", cx),
                    Err(e) => toast::show(words(&e), cx),
                }
                facts::load(cx);
                cx.notify();
            },
        );
    }

    fn remove(&mut self, seat: FamilySeat, cx: &mut Context<Self>) {
        let name = seat.name.clone();
        run(
            cx,
            move |core| async move { core.family_remove(seat.link).await },
            move |_, removed: Result<(), CoreError>, cx| {
                match removed {
                    Ok(()) => toast::show(format!("{name} removed from your family"), cx),
                    Err(e) => toast::show(words(&e), cx),
                }
                facts::load(cx);
            },
        );
    }

    /// The manager's list: this account, then each seat with its link to copy and Remove.
    fn manager(&self, seats: &[FamilySeat], l: Look, cx: &mut Context<Self>) -> AnyElement {
        let (me, name) = {
            let model = self.model.read(cx);
            (model.me().unwrap_or_default(), model.profile.name.clone())
        };
        let mut rows: Vec<AnyElement> = vec![
            row("family-me", format!("{name} (you)"))
                .lead(avatar(me, &name, 36., l, cx))
                .subtitle("Manager")
                .into_any_element(),
        ];
        for (i, seat) in seats.iter().enumerate() {
            rows.push(self.seat_row(i, seat, l, cx));
        }
        div()
            .flex()
            .flex_col()
            .child(section_title(format!("{} of 6 people", seats.len() + 1), l))
            .child(group(rows, INSET_AVATAR, l))
            .child(footnote(
                "Each link is a seat: whoever has it gets Plus. Send it only to the person it's for. Family members can't see each other's chats, contacts or activity. You only see who is in the family.",
                l,
            ))
            .child(
                div().px_4().pt_4().flex().child(
                    button("family-invite", "Invite someone…")
                        .primary()
                        .icon(Icon::UserPlus)
                        .disabled(seats.len() >= MAX_SEATS)
                        .on_click(|_, window, cx| open_invite(window, cx)),
                ),
            )
            .into_any_element()
    }

    /// One seat: who it is for, then its two actions, each a control of its own.
    fn seat_row(&self, i: usize, seat: &FamilySeat, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let name = seat.name.clone();
        let link = seat.link.clone();
        let removed = seat.clone();
        let weak = cx.weak_entity();
        let copied: SharedString = format!("Link copied. Send it to {name} yourself.").into();
        div()
            .min_h(px(l.m.row_h))
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_2()
            .child(initials_circle(&name, 36., l))
            .child(
                div()
                    .id(("seat", i))
                    .spoken(SharedString::from(format!(
                        "{name}, their seat link is ready to send"
                    )))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(text(name.clone(), dt::font::BODY_DESKTOP, 20., l.p.foreground).truncate())
                    .child(text(
                        "Their seat link is ready to send",
                        dt::font::SMALL,
                        18.,
                        l.p.muted_foreground,
                    )),
            )
            .child(
                icon_btn(("seat-copy", i), Icon::Copy, format!("Copy {name}'s link"))
                    .ink(l.p.muted_foreground)
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(link.clone()));
                        toast::show(copied.clone(), cx);
                    }),
            )
            .child(
                icon_btn(("seat-remove", i), Icon::Close, format!("Remove {name}"))
                    .ink(l.p.muted_foreground)
                    .on_click(move |_, window, cx| {
                        let (weak, seat) = (weak.clone(), removed.clone());
                        overlay::confirm(
                            &format!("Remove {}?", seat.name),
                            "They go back to Free at the end of this period. Their account and chats stay theirs.",
                            "Remove",
                            window,
                            cx,
                            move |_, cx| {
                                let _gone = weak.update(cx, |this, cx| this.remove(seat, cx));
                            },
                        );
                    }),
            )
            .into_any_element()
    }

    /// For someone who doesn't manage a family: join one with its link, or leave it.
    fn member(&self, member: bool, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let section = div()
            .flex()
            .flex_col()
            .child(section_title("In someone's family?", l));
        if member {
            let weak = cx.weak_entity();
            return section
                .child(
                    div()
                        .px_4()
                        .child(muted("You're in a family. Your Plus comes from its manager.", l)),
                )
                .child(
                    div().px_4().pt_3().flex().child(
                        button("family-leave", "Leave the family")
                            .disabled(self.busy)
                            .on_click(move |_, window, cx| {
                                let weak = weak.clone();
                                overlay::confirm(
                                    "Leave the family?",
                                    "You keep Plus until the end of this month, then you're on Free.",
                                    "Leave",
                                    window,
                                    cx,
                                    move |_, cx| {
                                        let _gone = weak.update(cx, |this, cx| this.leave(cx));
                                    },
                                );
                            }),
                    ),
                )
                .into_any_element();
        }
        let empty = self.link.read(cx).value().trim().is_empty();
        section
            .child(div().px_4().child(noted_field(
                &self.link,
                "Family link",
                "The link the family's manager sent you. Nobody else learns you joined.",
                self.problem.clone(),
                l,
            )))
            .child(
                div().px_4().pt_3().flex().child(
                    button("family-join", if self.busy { "Joining…" } else { "Join" })
                        .primary()
                        .disabled(empty || self.busy)
                        .on_click(cx.listener(|this, _, _, cx| this.join(cx))),
                ),
            )
            .into_any_element()
    }
}

impl Render for FamilyPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (reading, manages, seats, member) = {
            let facts = self.facts.read(cx);
            (
                facts.reading,
                facts.manages_family(),
                facts.seats.clone(),
                facts.member,
            )
        };
        let mut body = div().flex().flex_col();
        if manages {
            body = body.child(self.manager(&seats, l, cx));
        } else if matches!(reading, Reading::Not | Reading::Loading) {
            body = body.child(loading(l, reduced(cx)));
        } else {
            body = body.child(empty_state(
                Icon::Users,
                "Share Plus with your family",
                "With the Family plan, up to 6 people get Plus. Everyone keeps their own private account, and nobody can read anyone else's messages.",
                Some(
                    button("family-see-plan", "See the Family plan")
                        .primary()
                        .on_click(|_, window, cx| {
                            // Back to Subscription when that is where this page came from.
                            if nav::state(cx).read(cx).has(super::subscription::KEY) {
                                nav::pop(cx);
                            } else {
                                super::subscription::open(window, cx);
                            }
                        })
                        .into_any_element(),
                ),
                l,
            ));
            if reading == Reading::Failed {
                body = body.child(div().px_4().child(banner(
                    Tone::Warning,
                    Icon::WifiOff,
                    "Couldn't check what this computer pays for. Check your connection.",
                    l,
                )));
            }
            body = body.child(self.member(member, l, cx)).child(footnote(
                "A family made on your phone is managed there: its seat links stay on the device that made them.",
                l,
            ));
        }
        page(KEY, "Family", Vec::new(), body, window, cx)
    }
}

// ------------------------------------------------------------------ inviting

/// Naming a new seat, then its link to copy.
struct InviteSheet {
    name: Entity<InputState>,
    made: Option<FamilySeat>,
    busy: bool,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

fn open_invite(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Their name")
                .validate(|s, _| s.chars().count() <= 40)
        });
        let subscriptions = vec![cx.subscribe_in(
            &name,
            window,
            |this: &mut InviteSheet, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => this.invite(cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            },
        )];
        InviteSheet {
            name,
            made: None,
            busy: false,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    let name = view.read(cx).name.clone();
    overlay::sheet("Invite to Family", view.into(), window, cx);
    name.update(cx, |input, cx| input.focus(window, cx));
}

impl InviteSheet {
    fn invite(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() || self.busy || self.made.is_some() {
            return;
        }
        self.busy = true;
        self.problem = None;
        cx.notify();
        run(
            cx,
            |core| async move { core.family_invite(name).await },
            |this, seat: Result<FamilySeat, CoreError>, cx| {
                this.busy = false;
                match seat {
                    Ok(seat) => this.made = Some(seat),
                    Err(e) => this.problem = Some(words(&e)),
                }
                facts::load(cx);
                cx.notify();
            },
        );
    }
}

impl Render for InviteSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let body = div().flex().flex_col().gap_3().px_4().pb_2();
        if let Some(seat) = &self.made {
            let link = seat.link.clone();
            return body
                .child(card_heading(
                    "seat-ready",
                    format!("{}'s seat is ready", seat.name),
                    dt::font::TITLE,
                    FontWeight::SEMIBOLD,
                    l,
                ))
                .child(muted(
                    "Send them this link yourself, in a chat or in person. Whoever opens it gets the seat, so send it only to them.",
                    l,
                ))
                .child(
                    // The link is a secret: drawn for the person, never read out or logged.
                    div()
                        .px_3()
                        .py_2()
                        .rounded(px(l.r.control))
                        .bg(c(l.p.muted))
                        .child(
                            text(seat.link.clone(), dt::font::CAPTION, 18., l.p.foreground)
                                .font_family(cx.theme().mono_font_family.clone())
                                .truncate(),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .pt_1()
                        .child(
                            div().flex_1().child(
                                button("seat-done", "Done")
                                    .large()
                                    .full()
                                    .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
                            ),
                        )
                        .child(
                            div().flex_1().child(
                                button("seat-copy-link", "Copy link")
                                    .primary()
                                    .large()
                                    .full()
                                    .icon(Icon::Copy)
                                    .on_click(move |_, _, cx| {
                                        copy(link.clone(), "Link copied. Send it to them yourself.", cx);
                                    }),
                            ),
                        ),
                );
        }
        let empty = self.name.read(cx).value().trim().is_empty();
        body.child(noted_field(
            &self.name,
            "Name",
            "They get a link to join. You can remove them at any time.",
            self.problem.clone(),
            l,
        ))
        .child(
            button(
                "seat-make",
                if self.busy {
                    "Making their seat…"
                } else {
                    "Make their seat"
                },
            )
            .primary()
            .large()
            .full()
            .disabled(empty || self.busy)
            .on_click(cx.listener(|this, _, _, cx| this.invite(cx))),
        )
    }
}
