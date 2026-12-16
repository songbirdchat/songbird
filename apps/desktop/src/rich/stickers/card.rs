//! A pack card (D-0333): a message whose text is only a pack link draws as its pack's cover,
//! title and count, with View. Only the manifest and the cover are fetched, once a session
//! ([`songbird_session::Core::pack_card`]); the whole pack waits for its sheet. While they
//! come, a quiet skeleton; when they can't, the message shows as the link it is.

use gpui_kit::{AnyElement, App, FontWeight, Role, SharedString, div, prelude::*, px};
use songbird_design_tokens as dt;
use songbird_session::MessageItem;

use super::art::{Voice, sticker};
use super::sheet::{self, Source};
use super::shelf::{Card, shelf};
use crate::design::{Look, c, text};
use crate::rich::bubbles::{INNER_R, pressable};
use crate::shell::nav::hex;

/// The card's width.
const WIDTH: f32 = 264.;
/// The cover's square.
const COVER: f32 = 56.;

/// The card for `message`, whose text is the pack link `link`; `None` when the pack can't be
/// fetched (the message then shows as its text).
pub fn card(
    message: &MessageItem,
    link: &str,
    ink: dt::Rgba,
    l: Look,
    cx: &mut App,
) -> Option<AnyElement> {
    let card = shelf(cx).update(cx, |s, cx| s.card(link, cx));
    let id = SharedString::from(format!("pack-card-{}", hex(&message.id)));
    let plate = |el: gpui_kit::Div| {
        el.w(px(WIDTH))
            .flex()
            .items_center()
            .gap_3()
            .p(px(8.))
            .rounded(px(INNER_R - 4.))
            .bg(c(ink.opacity(0.08)))
    };
    match card {
        Card::Failed => None,
        Card::Loading => Some(
            plate(div())
                .child(
                    div()
                        .size(px(COVER))
                        .flex_none()
                        .rounded(px(l.r.small))
                        .bg(c(ink.opacity(0.1))),
                )
                .child(
                    div()
                        .id(id)
                        .role(Role::ProgressIndicator)
                        .aria_label("Loading sticker pack")
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .h(px(12.))
                                .w(px(120.))
                                .rounded_full()
                                .bg(c(ink.opacity(0.12))),
                        )
                        .child(
                            div()
                                .h(px(10.))
                                .w(px(72.))
                                .rounded_full()
                                .bg(c(ink.opacity(0.08))),
                        ),
                )
                .into_any_element(),
        ),
        Card::Ready(pack) => {
            let count = if pack.count == 1 {
                "1 sticker".to_owned()
            } else {
                format!("{} stickers", pack.count)
            };
            let spoken = SharedString::from(format!("Sticker pack {}, {count}. View", pack.title));
            let cover = div().size(px(COVER - 6.)).child(sticker(
                pack.cover.clone().into(),
                &pack.cover_emoji,
                COVER - 6.,
                Voice::Silent,
                ink,
                cx,
            ));
            let link = link.to_owned();
            Some(
                plate(div())
                    .child(
                        div()
                            .size(px(COVER))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(cover),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                text(pack.title.clone(), dt::font::BODY_DESKTOP, 20., ink)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_ellipsis()
                                    .whitespace_nowrap(),
                            )
                            .child(text(count, dt::font::SMALL, 18., ink.opacity(0.7))),
                    )
                    .child(
                        pressable(id, Role::Button, spoken, l)
                            .flex_none()
                            .h(px(28.))
                            .px_3()
                            .flex()
                            .items_center()
                            .rounded_full()
                            .bg(c(ink.opacity(0.12)))
                            .hover(move |s| s.bg(c(ink.opacity(0.2))))
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                sheet::open(Source::Link(link.clone()), window, cx);
                            })
                            .child(
                                text("View", dt::font::SMALL, 18., ink)
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .into_any_element(),
            )
        }
    }
}
