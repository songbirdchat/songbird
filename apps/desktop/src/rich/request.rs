//! A location request (D-0323): someone asking the chat where they are, as WhatsApp's. The
//! card says who asked and lists each person's last answer (where they are, their live
//! location, or that they won't share). Someone else in the chat answers in one press with
//! where this computer is, once, or declines; a computer has no live location to share (as
//! WhatsApp's desktop has none), so that answer is the phone's. A request is open for a day.

use gpui_kit::{AnyElement, App, FontWeight, Role, SharedString, Window, div, prelude::*, px};
use songbird_design_tokens as dt;
use songbird_device::location::Failure;
use songbird_session::{ChatKind, LocationAnswer, LocationReply, MessageItem};

use super::here;
use super::live::who;
use crate::core::model::{attempt, model};
use crate::design::time::now_ms;
use crate::design::{Icon, Look, avatar, button, c, icon, text, toast};
use crate::shell::nav::hex;

/// A card's width, as the other cards.
const CARD_W: f32 = 256.;

/// `name`'s answer as a line beside their avatar (the phones' words).
fn answered(name: &str, answer: LocationAnswer) -> String {
    match answer {
        LocationAnswer::Place => format!("{name} sent their location"),
        LocationAnswer::Live => format!("{name} shared their live location"),
        LocationAnswer::Declined => format!("{name} declined"),
    }
}

/// This account's own answer, in place of the buttons once given.
fn own(answer: LocationAnswer) -> &'static str {
    match answer {
        LocationAnswer::Place => "You sent your location",
        LocationAnswer::Live => "You shared your live location",
        LocationAnswer::Declined => "You declined",
    }
}

/// The request's card: who asked, everyone else's latest answer, then this account's
/// answer, or the buttons to give one while the request is open.
pub fn card(
    chat: [u8; 16],
    message: &MessageItem,
    open_until_ms: u64,
    replies: &[LocationReply],
    ink: dt::Rgba,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let (me, group, chat_title) = {
        let m = model(cx).read(cx);
        let c = m.chat(chat);
        (
            m.me(),
            c.is_some_and(|c| c.kind != ChatKind::Direct),
            c.map(|c| c.title.clone()).unwrap_or_default(),
        )
    };
    let hexed = hex(&message.id);
    let (author, id) = (message.author, message.id);
    let (asker, asked_by_me) = who(author, cx);
    let open = now_ms() < open_until_ms;
    let mine = replies.iter().find(|r| Some(r.who) == me).map(|r| r.answer);
    let question = match (asked_by_me, group) {
        (true, true) => "You asked where everyone is".to_owned(),
        (true, false) => format!("You asked {chat_title} where they are"),
        (false, true) => format!("{asker} asked where everyone is"),
        (false, false) => format!("{asker} asked where you are"),
    };
    let others: Vec<&LocationReply> = replies.iter().filter(|r| Some(r.who) != me).collect();
    let mut lines: Vec<AnyElement> = Vec::new();
    for r in &others {
        let (name, _) = who(r.who, cx);
        let face = avatar(r.who, &name, 22., l, cx);
        let said = answered(&name, r.answer);
        let (sharer, live) = (r.who, r.answer == LocationAnswer::Live);
        let alpha = if r.answer == LocationAnswer::Declined {
            0.6
        } else {
            0.9
        };
        lines.push(
            div()
                .id(SharedString::from(format!(
                    "request-{hexed}-{}",
                    hex(&r.who)
                )))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(8.))
                .when(live, |el| {
                    el.role(Role::Button)
                        .aria_label(SharedString::from(format!("{said}, opens the live map")))
                        .cursor_pointer()
                        .hover(move |s| s.bg(c(ink.opacity(0.06))))
                        .on_click(move |_, window, cx| {
                            super::live::open(chat, Some(sharer), window, cx);
                        })
                })
                .when(!live, |el| el.aria_label(SharedString::from(said.clone())))
                .child(face)
                .child(
                    div()
                        .flex_1()
                        .child(text(said, dt::font::CAPTION, 16., ink.opacity(alpha))),
                )
                .when(live, |el| {
                    el.child(icon(Icon::ChevronRight, 14., ink.opacity(0.5)))
                })
                .into_any_element(),
        );
    }
    if asked_by_me && others.is_empty() && open {
        lines.push(
            text(
                if group {
                    "No one has answered yet"
                } else {
                    "Waiting for an answer"
                },
                dt::font::CAPTION,
                16.,
                ink.opacity(0.6),
            )
            .into_any_element(),
        );
    }
    let foot: Option<AnyElement> = if asked_by_me {
        (!open && others.is_empty())
            .then(|| text("No answer", dt::font::CAPTION, 16., ink.opacity(0.6)).into_any_element())
    } else if let Some(answer) = mine {
        Some(
            text(own(answer), dt::font::CAPTION, 16., ink.opacity(0.75))
                .font_weight(FontWeight::MEDIUM)
                .into_any_element(),
        )
    } else if !open {
        Some(
            text(
                "This request has expired",
                dt::font::CAPTION,
                16.,
                ink.opacity(0.6),
            )
            .into_any_element(),
        )
    } else {
        let send = button(format!("request-send-{hexed}"), "Send current location")
            .small()
            .full()
            .primary()
            .on_click(move |_, window, cx| answer_here(chat, author, id, window, cx));
        let decline = button(format!("request-decline-{hexed}"), "Decline")
            .small()
            .full()
            .ghost()
            .on_click(move |_, _, cx| {
                attempt(cx, "Couldn't decline the request", move |core| async move {
                    core.decline_location_request(chat, author, id).await
                });
            });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(send)
                .child(decline)
                .child(text(
                    "To share your live location, answer from your phone.",
                    dt::font::CAPTION,
                    16.,
                    ink.opacity(0.6),
                ))
                .into_any_element(),
        )
    };
    div()
        .w(px(CARD_W))
        .p(px(6.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .id(SharedString::from(format!("request-title-{hexed}")))
                .role(Role::Heading)
                .aria_level(3)
                .aria_label(SharedString::from(format!("Location request. {question}")))
                .flex()
                .items_start()
                .gap(px(10.))
                .child(
                    div()
                        .size(px(36.))
                        .flex_none()
                        .rounded_full()
                        .bg(c(l.p.primary))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::MapPin, 18., l.p.primary_foreground)),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            text("Location request", dt::font::SMALL, 18., ink)
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(text(question, dt::font::CAPTION, 16., ink.opacity(0.75))),
                ),
        )
        .when(!lines.is_empty(), |el| {
            el.child(div().flex().flex_col().gap(px(6.)).children(lines))
        })
        .children(foot)
        .into_any_element()
}

/// Answers the request `author`/`id` in `chat` with where this computer is now, under the name
/// the map tiles give the spot; says so when the system won't tell.
fn answer_here(chat: [u8; 16], author: [u8; 16], id: [u8; 16], _: &mut Window, cx: &mut App) {
    toast::show("Finding your location…", cx);
    cx.spawn(async move |cx| {
        let found = here::fix(cx).await;
        cx.update(move |cx| match found {
            Ok(p) => attempt(cx, "Couldn't send your location", move |core| async move {
                let name = core
                    .describe_place(p.latitude, p.longitude)
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                core.answer_location_request(
                    chat,
                    author,
                    id,
                    p.latitude,
                    p.longitude,
                    p.accuracy_m,
                    0,
                    name,
                )
                .await
            }),
            Err(Failure::Denied) => toast::show(
                "Songbird isn't allowed to use this computer's location. Allow it in Settings.",
                cx,
            ),
            Err(Failure::Unavailable) => {
                toast::show("This computer's location isn't available right now.", cx);
            }
        });
    })
    .detach();
}
