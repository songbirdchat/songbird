//! A location request (D-0323): someone asking the chat where they are, as WhatsApp's. The
//! card says who asked and lists each person's last answer (where they are, their live
//! location, or that they won't share). Someone else in the chat answers in one press with
//! where this computer is, once, or declines; a computer has no live location to share (as
//! WhatsApp's desktop has none), so that answer is the phone's. A request is open for a day.

use gpui_kit::{AnyElement, App, FontWeight, Role, SharedString, Window, div, prelude::*, px};
use songbird_design_tokens as dt;
use songbird_device::location::Failure;
use songbird_session::{LocationAnswer, LocationReply, MessageItem};

use super::here;
use super::live::who;
use crate::core::model::{attempt, model};
use crate::design::time::now_ms;
use crate::design::{Icon, Look, avatar, button, icon, text, toast};
use crate::shell::nav::hex;

/// A card's width, as the other cards.
const CARD_W: f32 = 256.;

/// What `who` answered, as a line under their name.
fn answered(answer: LocationAnswer) -> &'static str {
    match answer {
        LocationAnswer::Place => "Sent their location",
        LocationAnswer::Live => "Shared their live location",
        LocationAnswer::Declined => "Won't share their location",
    }
}

/// The request's card.
pub fn card(
    chat: [u8; 16],
    message: &MessageItem,
    open_until_ms: u64,
    replies: &[LocationReply],
    ink: dt::Rgba,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let me = model(cx).read(cx).me();
    let hexed = hex(&message.id);
    let (author, id) = (message.author, message.id);
    let (asker, asked_by_me) = who(author, cx);
    let open = now_ms() < open_until_ms;
    let mine = replies.iter().find(|r| Some(r.who) == me).map(|r| r.answer);
    let question = if asked_by_me {
        "You asked for everyone's location".to_owned()
    } else {
        format!("{asker} asked for your location")
    };
    let lines = replies.iter().map(|r| {
        let (name, _) = who(r.who, cx);
        let face = avatar(r.who, &name, 24., l, cx);
        let shown = if Some(r.who) == me {
            "You".to_owned()
        } else {
            name
        };
        let (sharer, live) = (r.who, r.answer == LocationAnswer::Live);
        div()
            .id(SharedString::from(format!(
                "request-{hexed}-{}",
                hex(&r.who)
            )))
            .flex()
            .items_center()
            .gap(px(8.))
            .when(live, |el| {
                el.role(Role::Button)
                    .aria_label(SharedString::from(format!(
                        "{shown}, {}, opens the live map",
                        answered(r.answer)
                    )))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        super::live::open(chat, Some(sharer), window, cx);
                    })
            })
            .child(face)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(text(shown, dt::font::SMALL, 18., ink).font_weight(FontWeight::MEDIUM))
                    .child(text(
                        answered(r.answer),
                        dt::font::CAPTION,
                        16.,
                        ink.opacity(0.7),
                    )),
            )
            .into_any_element()
    });
    let lines: Vec<AnyElement> = lines.collect();
    let none = lines.is_empty();
    let foot: Option<AnyElement> = if asked_by_me {
        (none && open).then(|| {
            text("No answer yet", dt::font::CAPTION, 16., ink.opacity(0.7)).into_any_element()
        })
    } else if !open {
        Some(
            text(
                "This request has expired",
                dt::font::CAPTION,
                16.,
                ink.opacity(0.7),
            )
            .into_any_element(),
        )
    } else {
        let send = button(format!("request-send-{hexed}"), "Send current location")
            .small()
            .full()
            .primary()
            .icon(Icon::MapPin)
            .on_click(move |_, window, cx| answer_here(chat, author, id, window, cx));
        let decline = (mine != Some(LocationAnswer::Declined)).then(|| {
            button(format!("request-decline-{hexed}"), "Decline")
                .small()
                .full()
                .ghost()
                .on_click(move |_, _, cx| {
                    attempt(cx, "Couldn't decline the request", move |core| async move {
                        core.decline_location_request(chat, author, id).await
                    });
                })
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(send)
                .children(decline)
                .child(text(
                    "Live location is shared from your phone.",
                    dt::font::CAPTION,
                    16.,
                    ink.opacity(0.6),
                ))
                .into_any_element(),
        )
    };
    div()
        .w(px(CARD_W))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(icon(Icon::PlaceNavigation, 14., ink.opacity(0.7)))
                .child(text(
                    "Location request",
                    dt::font::CAPTION,
                    16.,
                    ink.opacity(0.7),
                )),
        )
        .child(
            div()
                .id(SharedString::from(format!("request-title-{hexed}")))
                .role(Role::Heading)
                .aria_level(3)
                .aria_label(SharedString::from(question.clone()))
                .child(
                    text(question, dt::font::BODY_DESKTOP, 20., ink)
                        .font_weight(FontWeight::SEMIBOLD),
                ),
        )
        .children(lines)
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
