//! WhatsApp chats (SET-22, MSG-99, GAP-1): talking to WhatsApp needs Songbird's bridge, which
//! waits for the EU's interoperability rules and a legal review (D-0184). The page says so, and
//! never shows a link, a switch or an import that isn't there.

use gpui_kit::{AnyView, App, Context, Role, Window, div, prelude::*, px};
use songbird_design_tokens as dt;

use super::parts::column;
use crate::design::{Icon, Look, body, c, card, icon, look, muted, title};
use crate::shell::page::page as frame;

pub(super) fn page(cx: &mut App) -> AnyView {
    cx.new(|_| WhatsApp).into()
}

struct WhatsApp;

/// One line of the plate: a glyph in `tint`, then the sentence.
fn point(glyph: Icon, tint: dt::Rgba, sentence: &'static str, l: Look) -> impl IntoElement {
    div()
        .flex()
        .items_start()
        .gap_3()
        .child(div().pt(px(2.)).flex_none().child(icon(glyph, 17., tint)))
        .child(div().flex_1().min_w_0().child(body(sentence, l)))
}

impl Render for WhatsApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let content = div()
            .px_4()
            .pt_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .size(px(56.))
                    .rounded(px(14.))
                    .bg(c(l.p.accent))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(Icon::Chats, 28., l.p.primary)),
            )
            .child(title("WhatsApp chats aren't available yet", l).role(Role::Heading).aria_level(2))
            .child(muted(
                "Talking to WhatsApp from Songbird needs a bridge between the two services. We're building it to the EU's interoperability rules, and it opens only once a legal review is done.",
                l,
            ))
            .child(
                card(l)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(point(
                        Icon::Shield,
                        l.p.primary,
                        "Nothing is linked: Songbird has no access to your WhatsApp account.",
                        l,
                    ))
                    .child(point(
                        Icon::Info,
                        l.p.muted_foreground,
                        "When it's ready, it will be off until you turn it on here.",
                        l,
                    )),
            );
        frame(
            "whatsapp",
            "WhatsApp chats",
            Vec::new(),
            column().child(content),
            window,
            cx,
        )
    }
}
