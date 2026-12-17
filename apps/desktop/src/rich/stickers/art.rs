//! A sticker, drawn: the one element every screen draws a sticker with (the tray, the bubbles,
//! the pack sheet, the pack cards and My stickers), so what a sticker can be grows in one
//! place: its artwork, still or animated ([`super::motion`]), or its emoji while there is none
//! (or the core refused the file), and a speaker badge for a sound sticker.

use gpui_kit::{
    AnyElement, App, AsyncApp, ImageSource, MouseButton, ObjectFit, canvas, div, img, prelude::*,
    px,
};
use songbird_design_tokens as dt;
use songbird_session::{DraftSticker, PackItem, SavedSticker};

use super::motion::{Sticker, rests};
use crate::design::{Icon, c, icon, text};

/// A sticker's artwork, as far as it has come.
#[derive(Clone)]
pub enum Art {
    /// Checked and decoded.
    Ready(Sticker),
    /// None yet, none at all (a built-in sticker is its emoji), or refused.
    Missing,
}

impl From<Option<Sticker>> for Art {
    fn from(art: Option<Sticker>) -> Self {
        art.map_or(Self::Missing, Self::Ready)
    }
}

/// What a sticker does besides showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    /// It only shows.
    Silent,
    /// A sound sticker: it plays a sound (the badge says so).
    Sound,
}

impl Voice {
    const fn heard(sound: bool) -> Self {
        if sound { Self::Sound } else { Self::Silent }
    }

    /// A pack's sticker: one with a sound object, or an older pack's sound itself.
    pub fn of_item(item: &PackItem) -> Self {
        Self::heard(item.sound != 0 || item.content_type.starts_with("audio/"))
    }

    /// A favorite or recent sticker.
    pub fn of_saved(saved: &SavedSticker) -> Self {
        Self::heard(saved.has_sound || saved.content_type.starts_with("audio/"))
    }

    /// A sticker of a pack being made.
    pub const fn of_draft(sticker: &DraftSticker) -> Self {
        Self::heard(sticker.has_sound)
    }
}

/// The sticker: `art` filling the box it is put in, else `emoji` drawn `side` points tall in
/// `ink`; a sound sticker carries a small speaker in its corner. An animation plays as
/// [`super::motion`] says, and a hover or a click on it plays it again.
pub fn sticker(
    art: Art,
    emoji: &str,
    side: f32,
    voice: Voice,
    ink: dt::Rgba,
    cx: &App,
) -> AnyElement {
    let body: AnyElement = match art {
        Art::Ready(sticker) => moving(sticker, cx),
        Art::Missing => text(emoji.to_owned(), side * 0.62, side * 0.74, ink).into_any_element(),
    };
    div()
        .size_full()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .child(body)
        .when(voice == Voice::Sound, |el| el.child(badge(ink)))
        .into_any_element()
}

/// The speaker that marks a sound sticker.
pub fn badge(ink: dt::Rgba) -> AnyElement {
    div()
        .absolute()
        .right(px(2.))
        .bottom(px(2.))
        .size(px(18.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(c(ink.opacity(0.12)))
        .child(icon(Icon::Volume, 12., ink))
        .into_any_element()
}

/// The frame of `sticker` due now; while it plays, a redraw of the view that drew it comes
/// when the next frame is due (only while it is on screen: off-screen nothing asks).
fn moving(sticker: Sticker, cx: &App) -> AnyElement {
    let now = sticker.now(rests(cx));
    let picture = img(ImageSource::Render(now.frame))
        .size_full()
        .object_fit(ObjectFit::Contain);
    if !sticker.animated() {
        return picture.into_any_element();
    }
    let drawn = sticker.clone();
    let hovered = sticker.clone();
    let pressed = sticker.clone();
    let next = now.next;
    div()
        .size_full()
        .relative()
        .child(picture)
        .child(
            canvas(
                move |_, window, cx| {
                    let view = window.current_view();
                    drawn.drawn_in(view);
                    if let Some(wait) = next
                        && drawn.wake()
                    {
                        let woken = drawn.clone();
                        cx.spawn(async move |cx: &mut AsyncApp| {
                            cx.background_executor().timer(wait).await;
                            woken.woken();
                            cx.update(|cx| cx.notify(view));
                        })
                        .detach();
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_0(),
        )
        .on_mouse_move(move |_, _, cx| {
            if hovered.hovered() {
                hovered.redraw(cx);
            }
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            if pressed.replay() {
                pressed.redraw(cx);
            }
        })
        .into_any_element()
}
