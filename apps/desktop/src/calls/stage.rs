//! The call's stage (CL-6): one person's picture, name and status for a voice call; their
//! video with this device's in a corner for a video call; a grid of tiles, or the speaker
//! big, for a group. Video is drawn from the frames the media decodes, the newest of each.

use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, Div, FontWeight, ObjectFit, RenderImage, Role, SharedString, Stateful, div,
    img, prelude::*, px, relative,
};
use songbird_design_tokens as dt;
use songbird_session::CallPhase;

use super::parts::on_call;
use super::screen::{Person, Seen};
use super::system;
use crate::design::parts::Spoken as _;
use crate::design::{Icon, Look, avatar, c, icon, text, wash};

/// What a tile shows of someone.
struct Tile<'a> {
    key: SharedString,
    name: &'a str,
    /// The name the stand-in picture's initials come from.
    pictured: &'a str,
    /// Whose picture stands in while there is no video.
    account: [u8; 16],
    /// Their video, and whether it is a screen (shown whole, not cropped).
    video: Option<(Arc<RenderImage>, bool)>,
    muted: bool,
    hand: bool,
    decrypting: bool,
    speaking: bool,
    /// The big tile of a stage.
    big: bool,
}

/// A stable stand-in for an account that isn't known yet: the picture's colour comes from it.
fn stand_in(identity: &str) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (i, b) in identity.bytes().enumerate() {
        out[i % 16] ^= b;
    }
    out
}

fn tile(t: Tile<'_>, l: Look, cx: &mut App) -> Stateful<Div> {
    let mut spoken = t.name.to_owned();
    if t.video.as_ref().is_some_and(|(_, screen)| *screen) {
        spoken.push_str(", sharing their screen");
    } else if t.video.is_some() {
        spoken.push_str(", camera on");
    }
    if t.muted {
        spoken.push_str(", muted");
    }
    if t.hand {
        spoken.push_str(", hand raised");
    }
    if t.speaking {
        spoken.push_str(", speaking");
    }
    if !t.decrypting {
        spoken.push_str(", can't decrypt");
    }
    let cropped = t.decrypting && t.video.as_ref().is_some_and(|(_, screen)| !screen);
    let picture: AnyElement = match t.video {
        Some((frame, screen)) if t.decrypting => img(frame)
            .size_full()
            .rounded(px(l.r.card))
            .object_fit(if screen {
                ObjectFit::Contain
            } else {
                ObjectFit::Cover
            })
            .into_any_element(),
        _ => div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(avatar(
                t.account,
                t.pictured,
                if t.big { 112. } else { 64. },
                l,
                cx,
            ))
            .children((!t.decrypting).then(|| {
                text(
                    "Can't decrypt",
                    dt::font::SMALL,
                    18.,
                    l.p.call_foreground.opacity(0.8),
                )
            }))
            .into_any_element(),
    };
    div()
        .id(t.key)
        .spoken(SharedString::from(spoken))
        .relative()
        .size_full()
        .rounded(px(l.r.card))
        .overflow_hidden()
        .bg(wash(l.p.call_foreground, 0.06))
        .child(picture)
        // GPUI rounds a cropped picture's own bounds, which reach past the tile, and the tile
        // clips square: the stage's colour goes over the corners, a ring whose inner edge is
        // the tile's round edge.
        .children(cropped.then(|| {
            let r = l.r.card;
            div()
                .absolute()
                .top(px(-r))
                .left(px(-r))
                .right(px(-r))
                .bottom(px(-r))
                .rounded(px(2. * r))
                .border(px(r))
                .border_color(c(l.p.call_bg))
        }))
        .children(t.hand.then(|| {
            div()
                .absolute()
                .top(px(8.))
                .left(px(8.))
                .h(px(24.))
                .px_2()
                .flex()
                .items_center()
                .gap_1()
                .rounded_full()
                .bg(wash(l.p.call_bg, 0.6))
                .child(icon(Icon::Hand, 13., l.p.call_foreground))
                .child(text(
                    "Hand raised",
                    dt::font::CAPTION,
                    16.,
                    l.p.call_foreground,
                ))
        }))
        .child(
            div()
                .absolute()
                .left(px(8.))
                .bottom(px(8.))
                .max_w(relative(0.9))
                .h(px(24.))
                .px_2()
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded_full()
                .bg(wash(l.p.call_bg, 0.6))
                .children(
                    t.muted
                        .then(|| icon(Icon::MicOff, 13., l.p.call_foreground)),
                )
                .child(
                    text(
                        t.name.to_owned(),
                        dt::font::CAPTION,
                        16.,
                        l.p.call_foreground,
                    )
                    .font_weight(FontWeight::MEDIUM)
                    .truncate(),
                ),
        )
        // Who is speaking: a ring drawn over everything, inside the tile's edge.
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(l.r.card))
                .border_2()
                .border_color(if t.speaking {
                    c(l.p.primary)
                } else {
                    wash(l.p.call_foreground, 0.)
                }),
        )
}

/// The tiles of a group's stage: every shared screen, then everyone's own tile, then this
/// device's.
fn tiles<'a>(seen: &'a Seen) -> Vec<Tile<'a>> {
    let mut out = Vec::new();
    for p in &seen.people {
        if let Some(frame) = seen.feeds.get(&(p.identity.clone(), true)) {
            out.push(Tile {
                key: format!("tile-screen-{}", p.identity).into(),
                name: &p.name,
                pictured: &p.name,
                account: p.account.unwrap_or_else(|| stand_in(&p.identity)),
                video: Some((Arc::clone(frame), true)),
                muted: false,
                hand: false,
                decrypting: p.decrypting,
                speaking: false,
                big: false,
            });
        }
    }
    for p in &seen.people {
        out.push(person_tile(seen, p, false));
    }
    out.push(Tile {
        key: "tile-you".into(),
        name: "You",
        pictured: if seen.me.1.is_empty() {
            "You"
        } else {
            &seen.me.1
        },
        account: seen.me.0,
        video: seen
            .own
            .clone()
            .filter(|_| seen.camera_on)
            .map(|f| (f, false)),
        muted: seen.call.muted,
        hand: seen.call.hand,
        decrypting: true,
        speaking: seen.level > 8 && !seen.call.muted,
        big: false,
    });
    out
}

fn person_tile<'a>(seen: &'a Seen, p: &'a Person, big: bool) -> Tile<'a> {
    Tile {
        key: format!("tile-{}", p.identity).into(),
        name: &p.name,
        pictured: &p.name,
        account: p.account.unwrap_or_else(|| stand_in(&p.identity)),
        video: seen
            .feeds
            .get(&(p.identity.clone(), false))
            .map(|f| (Arc::clone(f), false)),
        muted: p.muted,
        hand: p.hand,
        decrypting: p.decrypting,
        speaking: seen.speaking.contains(&p.identity),
        big,
    }
}

/// A group's grid: as many columns as fit the window (three at most on a wide one, two on a
/// narrow one), every row sharing the stage's height, so everyone shows without scrolling; a
/// short last row centres, its tiles as wide as the others.
fn grid(seen: &Seen, l: Look, cx: &mut App) -> AnyElement {
    let all = tiles(seen);
    let count = all.len();
    let columns: usize = match (seen.wide, count) {
        (_, 0 | 1) => 1,
        (true, 2..=4) | (false, _) => 2,
        (true, _) => 3,
    };
    #[allow(
        clippy::cast_precision_loss,
        clippy::as_conversions,
        reason = "a share of the stage's width among at most three columns"
    )]
    let share = 1. / columns as f32;
    let mut rows = Vec::new();
    let mut tiles = all.into_iter().peekable();
    while tiles.peek().is_some() {
        let row: Vec<AnyElement> = tiles
            .by_ref()
            .take(columns)
            .map(|t| {
                div()
                    .w(relative(share))
                    .h_full()
                    .p_1()
                    .child(tile(t, l, cx))
                    .into_any_element()
            })
            .collect();
        rows.push(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .justify_center()
                .children(row),
        );
    }
    div()
        .id("call-grid")
        .role(Role::List)
        .aria_label("In this call")
        .size_full()
        .flex()
        .flex_col()
        .p_1()
        .children(rows)
        .into_any_element()
}

/// A group's speaker view: whoever shares a screen or speaks, big, over a strip of everyone.
fn speaker(seen: &Seen, l: Look, cx: &mut App) -> AnyElement {
    let mut all = tiles(seen);
    let lead = all
        .iter()
        .position(|t| t.video.as_ref().is_some_and(|(_, screen)| *screen))
        .or_else(|| {
            seen.speaking.iter().find_map(|who| {
                all.iter()
                    .position(|t| t.key.as_ref() == format!("tile-{who}"))
            })
        })
        .unwrap_or(0);
    let mut big = all.remove(lead);
    big.big = true;
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap_2()
        .p_2()
        .child(div().flex_1().min_h_0().child(tile(big, l, cx)))
        .child(
            div()
                .id("call-strip")
                .role(Role::List)
                .aria_label("In this call")
                .h(px(132.))
                .flex()
                .flex_none()
                .justify_center()
                .gap_2()
                .overflow_x_scroll()
                .children(
                    all.into_iter()
                        .map(|t| div().w(px(160.)).h_full().flex_none().child(tile(t, l, cx))),
                ),
        )
        .into_any_element()
}

/// A call that isn't in its room yet, or one person's voice call: a picture, a name, where
/// the call is.
fn waiting(seen: &Seen, size: f32, l: Look, cx: &mut App) -> AnyElement {
    let rings = matches!(
        seen.call.phase,
        CallPhase::Calling | CallPhase::Ringing | CallPhase::Connecting | CallPhase::Lobby
    );
    let other = seen.people.first();
    let picture = avatar(seen.chat, &seen.title, size, l, cx);
    let picture = super::screen::pulsing(picture, size, rings, seen.still, l);
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px_6()
        .child(picture)
        .children((!seen.group).then(|| {
            on_call(
                "call-name",
                seen.title.clone(),
                dt::font::DISPLAY,
                34.,
                1.,
                l,
            )
            .font_weight(FontWeight::SEMIBOLD)
            .text_center()
            .mt_2()
        }))
        .child(on_call("call-status", seen.status(), dt::font::TITLE, 22., 0.8, l).mt_2())
        .children((seen.call.phase == CallPhase::Lobby).then(|| {
            on_call(
                "call-lobby",
                "An admin of this call link lets people in. You'll join as soon as they do.",
                dt::font::BODY_DESKTOP,
                20.,
                0.8,
                l,
            )
            .max_w(px(320.))
            .text_center()
            .mt_3()
        }))
        .children(
            other
                .filter(|p| seen.connected() && !seen.group && (p.muted || !p.decrypting))
                .map(|p| {
                    let (glyph, words) = if p.decrypting {
                        (Icon::MicOff, format!("{} is muted", p.name))
                    } else {
                        (Icon::Lock, "Can't decrypt".to_owned())
                    };
                    div()
                        .mt_3()
                        .h(px(28.))
                        .px_3()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .rounded_full()
                        .bg(wash(l.p.call_foreground, 0.1))
                        .child(icon(glyph, 14., l.p.call_foreground))
                        .child(on_call("call-other", words, dt::font::SMALL, 18., 1., l))
                }),
        )
        .into_any_element()
}

/// One person's video call: their video fills the stage, the call's status floats over it,
/// and this device's camera sits in a corner.
fn face_to_face(seen: &Seen, l: Look, cx: &mut App) -> AnyElement {
    let them: Option<Tile<'_>> = seen.people.first().map(|p| {
        let screen = seen
            .feeds
            .get(&(p.identity.clone(), true))
            .map(|f| (Arc::clone(f), true));
        let mut t = person_tile(seen, p, true);
        t.speaking = false;
        if screen.is_some() {
            t.video = screen;
        }
        t
    });
    let label = if seen.camera_on {
        "Your camera"
    } else {
        "Your camera is off"
    };
    div()
        .relative()
        .size_full()
        .p_2()
        .children(them.map(|t| tile(t, l, cx)))
        .child(
            div()
                .absolute()
                .top(px(16.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .h(px(28.))
                        .px_3()
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(wash(l.p.call_bg, 0.6))
                        .child(on_call(
                            "call-status",
                            seen.status(),
                            dt::font::SMALL,
                            18.,
                            1.,
                            l,
                        )),
                ),
        )
        .children(system::CAMERA.then(|| {
            div()
                .id("self-view")
                .spoken(label)
                .absolute()
                .right(px(20.))
                .bottom(px(20.))
                .w(px(180.))
                .h(px(112.))
                .rounded(px(l.r.card))
                .overflow_hidden()
                .border_2()
                .border_color(wash(l.p.call_foreground, 0.3))
                .bg(c(l.p.call_bg))
                .flex()
                .items_center()
                .justify_center()
                .child(match seen.own.clone().filter(|_| seen.camera_on) {
                    Some(frame) => img(frame)
                        .size_full()
                        .rounded(px(l.r.card))
                        .object_fit(ObjectFit::Cover)
                        .into_any_element(),
                    None => icon(Icon::VideoOff, 22., l.p.call_foreground.opacity(0.7))
                        .into_any_element(),
                })
        }))
        .into_any_element()
}

/// The stage of the call `seen`.
pub fn stage(seen: &Seen, l: Look, cx: &mut App) -> AnyElement {
    let in_room = seen.connected() || (seen.ended() && !seen.people.is_empty());
    if seen.group {
        if !in_room {
            return waiting(seen, 96., l, cx);
        }
        if seen.speaker_view && seen.wide {
            return speaker(seen, l, cx);
        }
        return grid(seen, l, cx);
    }
    if in_room && seen.any_video() {
        return face_to_face(seen, l, cx);
    }
    waiting(seen, 112., l, cx)
}
