//! A limited or suspended account (PL-13, D-0131): a calm banner for the top of Chats and a
//! page that says what it means, what still works, and how to appeal. Never a dead end:
//! receiving, export, deletion and appeals always work. The standing is the server's, read
//! with the plan.

use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, Subscription, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{CoreError, Standing, Ticket, TicketKind};

use super::parts::{card_heading, text_area, unsent};
use crate::core::model::{AppModel, model, run, send};
use crate::design::{
    INSET_TILE, Icon, Tone, banner, body, button, c, card, footnote, group, icon, look, row,
    section_title, small, toast,
};
use crate::shell::nav;
use crate::shell::page::page;
use crate::you::Setting;

const KEY: &str = "Account status";
/// An appeal is a few sentences, not a file.
const LONGEST: usize = 2000;

const fn title(standing: Standing) -> &'static str {
    match standing {
        Standing::Good => "In good standing",
        Standing::Limited => "Account limited",
        Standing::Suspended => "Account suspended",
    }
}

const fn headline(standing: Standing) -> &'static str {
    match standing {
        Standing::Good => "You can message, call and invite as usual.",
        Standing::Limited => {
            "New conversations are slowed for a while. Your chats with contacts aren't affected."
        }
        Standing::Suspended => {
            "Your account can't send messages or start calls. You can still read, export and appeal."
        }
    }
}

const fn meaning(standing: Standing) -> &'static str {
    match standing {
        Standing::Good => {
            "If that ever changes, you'll see it at the top of Chats, with what it means and how to appeal. Limits come from how an account is used (reports and blocks), never from what it says."
        }
        Standing::Limited => {
            "For about a week, you can start only a couple of new conversations an hour, and you can't make new group invite links. It lifts by itself if nothing new comes up."
        }
        Standing::Suspended => {
            "A moderator suspended this account. You can't send messages, start calls or make links until it's lifted. You still receive messages, and you can export or delete your account."
        }
    }
}

const fn glyph(standing: Standing) -> Icon {
    match standing {
        Standing::Good => Icon::ShieldCheck,
        Standing::Limited => Icon::Clock,
        Standing::Suspended => Icon::Ban,
    }
}

/// The banner for the top of Chats: what changed, and "What this means". Nothing while the
/// account is in good standing.
pub fn standing_banner(window: &Window, cx: &mut App) -> Option<AnyElement> {
    let l = look(window, cx);
    let standing = model(cx).read(cx).plan.standing;
    if standing == Standing::Good {
        return None;
    }
    let tone = if standing == Standing::Suspended {
        Tone::Danger
    } else {
        Tone::Warning
    };
    Some(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(banner(tone, glyph(standing), headline(standing), l))
            .child(
                div().flex().child(
                    button("standing-what", "What this means")
                        .ghost()
                        .small()
                        .on_click(|_, window, cx| open(window, cx)),
                ),
            )
            .into_any_element(),
    )
}

struct StandingPage {
    model: Entity<AppModel>,
    message: Entity<TextareaState>,
    sending: bool,
    sent: bool,
    _subscriptions: Vec<Subscription>,
}

/// Opens Account status.
pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = model(cx);
        let message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Tell us why this is a mistake")
                .auto_grow(4, 10)
        });
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &message,
                window,
                |_: &mut StandingPage, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                },
            ),
        ];
        StandingPage {
            model,
            message,
            sending: false,
            sent: false,
            _subscriptions: subscriptions,
        }
    });
    // The standing comes with the plan: read it again, so the page never shows an old one.
    send(
        cx,
        |core| async move { core.refresh_plan().await },
        |_, _| {},
    );
    nav::push(KEY, view, cx);
}

impl StandingPage {
    /// The appeal goes as a sealed support request that names the account, so a moderator
    /// can review it. Said only once the server has it (D-0184).
    fn appeal(&mut self, cx: &mut Context<Self>) {
        let written = self.message.read(cx).value().trim().to_owned();
        let length = written.chars().count();
        if self.sending || self.sent || !(10..=LONGEST).contains(&length) {
            return;
        }
        self.sending = true;
        cx.notify();
        run(
            cx,
            move |core| async move {
                core.open_ticket(TicketKind::Appeal, written, None, true)
                    .await
            },
            |this, sent: Result<Ticket, CoreError>, cx| {
                this.sending = false;
                match sent {
                    Ok(_) => {
                        this.sent = true;
                        toast::show("Appeal sent. A moderator will review it.", cx);
                    }
                    Err(e) => toast::show(
                        unsent(
                            &e,
                            "Your appeal couldn't be sent. Check your connection and try again.",
                        ),
                        cx,
                    ),
                }
                cx.notify();
            },
        );
    }
}

impl Render for StandingPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let standing = self.model.read(cx).plan.standing;
        let ink = if standing == Standing::Suspended {
            l.p.destructive
        } else {
            l.p.primary
        };
        let plate = if standing == Standing::Suspended {
            l.p.danger_bg
        } else {
            l.p.accent
        };
        let summary = card(l)
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .size(px(36.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(l.r.control))
                    .bg(c(plate))
                    .child(icon(glyph(standing), 18., ink)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(card_heading(
                        "standing-title",
                        title(standing),
                        dt::font::TITLE,
                        FontWeight::SEMIBOLD,
                        l,
                    ))
                    .child(small(headline(standing), l)),
            );
        let mut page_body = div()
            .flex()
            .flex_col()
            .child(div().px_4().pt_4().child(summary))
            .child(section_title("What it means", l))
            .child(div().px_4().child(body(meaning(standing), l)));
        if standing != Standing::Good {
            page_body = page_body
                .child(div().px_4().pt_4().child(banner(
                    Tone::Info,
                    Icon::ShieldCheck,
                    "Songbird can't read your messages. This decision came from how the account was used (reports and blocks from people you messaged), never from what you wrote.",
                    l,
                )))
                .child(section_title("Appeal", l));
            if self.sent {
                page_body = page_body.child(div().px_4().child(banner(
                    Tone::Secure,
                    Icon::Check,
                    "Appeal sent. A moderator will review it, and you'll find the reply in Help.",
                    l,
                )));
            } else {
                let length = self.message.read(cx).value().trim().chars().count();
                let ready = (10..=LONGEST).contains(&length) && !self.sending;
                page_body = page_body
                    .child(div().px_4().child(text_area(&self.message, "What happened", l)))
                    .child(footnote(
                        if length > LONGEST {
                            "That's longer than an appeal can be. Keep it under 2,000 characters."
                        } else {
                            "Your appeal names your account so a moderator can review it. It's end-to-end encrypted to support."
                        },
                        l,
                    ))
                    .child(
                        div().px_4().pt_2().flex().child(
                            button(
                                "standing-appeal",
                                if self.sending { "Sending…" } else { "Send appeal" },
                            )
                            .primary()
                            .large()
                            .disabled(!ready)
                            .on_click(cx.listener(|this, _, _, cx| this.appeal(cx))),
                        ),
                    );
            }
        }
        page_body = page_body
            .child(section_title("Always available", l))
            .child(group(
                [
                    row("standing-account", "Account")
                        .tile(Icon::User)
                        .subtitle("Log out, or delete your account")
                        .chevron()
                        .on_click(|_, window, cx| crate::you::open(Setting::Account, window, cx))
                        .into_any_element(),
                    row("standing-help", "Help")
                        .tile(Icon::HelpCircle)
                        .chevron()
                        .on_click(|_, window, cx| crate::help::open(window, cx))
                        .into_any_element(),
                ],
                INSET_TILE,
                l,
            ));
        page(KEY, KEY, Vec::new(), page_body, window, cx)
    }
}
