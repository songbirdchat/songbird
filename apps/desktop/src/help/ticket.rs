//! One request to support: support's replies, and closing it (the server then deletes it
//! all). What the person wrote shows as sent: it was sealed to support's key, so this
//! computer can't read it back.

use gpui_kit::{AnyElement, App, Context, FontWeight, SharedString, Window, div, prelude::*, px};
use songbird_design_tokens as dt;
use songbird_session::{CoreError, Ticket, TicketMessage};

use super::home::kind_title;
use crate::core::model::run;
use crate::design::overlay;
use crate::design::parts::Spoken as _;
use crate::design::{
    INSET_TILE, Icon, Look, c, footnote, group, icon_btn, look, row, small, text, toast,
};
use crate::plans::parts::{failed, loading, reduced, words};
use crate::shell::nav;
use crate::shell::page::page;

struct TicketPage {
    ticket: Ticket,
    key: SharedString,
    messages: Option<Vec<TicketMessage>>,
    failed: bool,
    loading: bool,
    closing: bool,
}

/// Opens the request `ticket`.
pub fn open(ticket: Ticket, _window: &mut Window, cx: &mut App) {
    let key: SharedString = format!("help-request-{}", ticket.id).into();
    let view = cx.new(|cx| {
        let mut page = TicketPage {
            ticket,
            key: key.clone(),
            messages: None,
            failed: false,
            loading: false,
            closing: false,
        };
        page.load(cx);
        page
    });
    nav::push(key, view, cx);
}

impl TicketPage {
    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.failed = false;
        cx.notify();
        let id = self.ticket.id.clone();
        run(
            cx,
            move |core| async move { core.read_ticket(id).await },
            |this, read: Result<Vec<TicketMessage>, CoreError>, cx| {
                this.loading = false;
                match read {
                    Ok(messages) => this.messages = Some(messages),
                    // What was read before stays; only a first read that fails says so.
                    Err(e) if this.messages.is_some() => toast::show(words(&e), cx),
                    Err(_) => this.failed = true,
                }
                cx.notify();
            },
        );
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.closing = true;
        cx.notify();
        let id = self.ticket.id.clone();
        let key = self.key.clone();
        run(
            cx,
            move |core| async move { core.close_ticket(id).await },
            move |this, closed: Result<(), CoreError>, cx| {
                this.closing = false;
                match closed {
                    Ok(()) => {
                        super::home::reload(cx);
                        if nav::state(cx).read(cx).top() == Some(&key) {
                            nav::pop(cx);
                        }
                        toast::show("Request closed", cx);
                    }
                    Err(e) => toast::show(words(&e), cx),
                }
                cx.notify();
            },
        );
    }
}

/// One message: support's on the card surface at the start, the person's own at the end.
fn bubble(i: usize, message: &TicketMessage, l: Look) -> AnyElement {
    let (who, said, ink, plate) = if message.from_support {
        (
            "Songbird support",
            SharedString::from(message.text.clone().unwrap_or_default()),
            l.p.foreground,
            l.p.card,
        )
    } else {
        (
            "You",
            SharedString::from("Sent, end-to-end encrypted to support."),
            l.p.muted_foreground,
            l.p.muted,
        )
    };
    let bubble = div()
        .id(("request-message", i))
        .spoken(SharedString::from(format!("{who}: {said}")))
        .max_w(px(520.))
        .p_3()
        .rounded(px(l.r.card))
        .bg(c(plate))
        .flex()
        .flex_col()
        .gap_1()
        .child(
            text(
                who,
                dt::font::CAPTION,
                16.,
                if message.from_support {
                    l.p.primary
                } else {
                    l.p.muted_foreground
                },
            )
            .font_weight(FontWeight::SEMIBOLD),
        )
        .child(text(said, dt::font::BODY_DESKTOP, 20., ink));
    div()
        .flex()
        .when(!message.from_support, |el| el.justify_end().pl_12())
        .when(message.from_support, |el| el.pr_12())
        .child(bubble)
        .into_any_element()
}

impl Render for TicketPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let weak = cx.weak_entity();
        let mut body = div().flex().flex_col();
        if let Some(messages) = &self.messages {
            let mut thread = div().px_4().pt_4().flex().flex_col().gap(px(10.)).children(
                messages
                    .iter()
                    .enumerate()
                    .map(|(i, message)| bubble(i, message, l)),
            );
            if !messages.iter().any(|m| m.from_support) {
                thread = thread.child(
                    div()
                        .pt_2()
                        .flex()
                        .justify_center()
                        .child(small("No reply yet. We'll answer here.", l)),
                );
            }
            body = body.child(thread);
        } else if self.failed {
            let weak = weak.clone();
            body = body.child(failed(
                "request-retry",
                "Couldn't load this request",
                move |_, _, cx| {
                    let _gone = weak.update(cx, |this, cx| this.load(cx));
                },
                l,
            ));
        } else {
            body = body.child(loading(l, reduced(cx)));
        }
        body = body
            .child(
                div().pt_6().child(group(
                    [row(
                        "request-close",
                        if self.closing {
                            "Closing…"
                        } else {
                            "Close request"
                        },
                    )
                    .tile(Icon::Trash)
                    .danger()
                    .disabled(self.closing)
                    .on_click(move |_, window, cx| {
                        let weak = weak.clone();
                        overlay::confirm(
                            "Close this request?",
                            "It's deleted with its replies, for you and for support.",
                            "Close request",
                            window,
                            cx,
                            move |_, cx| {
                                let _gone = weak.update(cx, |this, cx| this.close(cx));
                            },
                        );
                    })
                    .into_any_element()],
                    INSET_TILE,
                    l,
                )),
            )
            .child(footnote(
                "Closing deletes the request and its replies from Songbird's servers.",
                l,
            ));
        let actions = vec![
            icon_btn("request-refresh", Icon::Refresh, "Check for replies")
                .disabled(self.loading)
                .on_click(cx.listener(|this, _, _, cx| this.load(cx)))
                .into_any_element(),
        ];
        page(
            self.key.clone(),
            kind_title(self.ticket.kind),
            actions,
            body,
            window,
            cx,
        )
    }
}
