//! Avatars (NSH's `ui/parts.rs`): a person's or a group's photo in a circle, or their
//! initials on a colour that comes from their id, the same on every device (D-0226).

use gpui_kit::{App, Div, FontWeight, ObjectFit, SharedString, Stateful, div, img, prelude::*, px};
use songbird_design_tokens as dt;
use songbird_session::Seen;

use super::look::{Look, c};
use super::parts::wash;
use crate::core::model::model;

/// The hue of account or group `id`: of the theme's eight, the one at the id's first eight
/// bytes as a big-endian number, modulo 8.
#[must_use]
pub fn hue(id: &[u8; 16], l: Look) -> dt::Rgba {
    let mut first = [0u8; 8];
    first.copy_from_slice(&id[..8]);
    match u64::from_be_bytes(first) % 8 {
        0 => l.p.avatar_1,
        1 => l.p.avatar_2,
        2 => l.p.avatar_3,
        3 => l.p.avatar_4,
        4 => l.p.avatar_5,
        5 => l.p.avatar_6,
        6 => l.p.avatar_7,
        _ => l.p.avatar_8,
    }
}

/// The initials of `name`: the first letters of its first two words, upper case; "?" when it
/// has none.
#[must_use]
pub fn initials(name: &str) -> String {
    let letters: String = name
        .split_whitespace()
        .filter_map(|word| word.chars().find(|ch| ch.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    if letters.is_empty() {
        "?".to_owned()
    } else {
        letters
    }
}

/// The avatar of account or group `id`, named `name`, `size` points across. Decorative: the
/// row or header beside it says the name.
pub fn avatar(id: [u8; 16], name: &str, size: f32, l: Look, cx: &mut App) -> Div {
    let photo = model(cx).update(cx, |m, cx| m.photo(id, cx));
    let circle = div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .border_1()
        .border_color(wash(l.p.foreground, 0.10));
    match photo {
        Some(image) => circle.child(
            img(image)
                .size_full()
                .rounded_full()
                .object_fit(ObjectFit::Cover),
        ),
        None => circle
            .bg(c(hue(&id, l)))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px((size * 0.4).max(11.)))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(l.p.avatar_foreground))
            .child(SharedString::from(initials(name))),
    }
}

/// How someone is, as the badge on their avatar shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// Online now: a filled dot.
    Online,
    /// Away: a ring.
    Away,
    /// Busy: a dot with a bar.
    Busy,
}

impl Presence {
    /// What the badge says for `seen`, if anything.
    #[must_use]
    pub fn of(seen: &Seen) -> Option<Self> {
        match seen {
            Seen::Online => Some(Self::Online),
            Seen::Away => Some(Self::Away),
            Seen::Busy => Some(Self::Busy),
            Seen::LastSeen(_) | Seen::Recently => None,
        }
    }

    /// The word a screen reader gets.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Online => "Online",
            Self::Away => "Away",
            Self::Busy => "Busy",
        }
    }
}

/// An avatar with its presence badge at the bottom right, cut out of `surface` by a 2pt
/// ring. The three states differ in shape, not only colour (CO-10).
pub fn avatar_with_presence(
    id: [u8; 16],
    name: &str,
    size: f32,
    presence: Option<Presence>,
    surface: dt::Rgba,
    l: Look,
    cx: &mut App,
) -> Stateful<Div> {
    let dot = (size * 0.28).round().max(10.);
    let mut el = div()
        .id(("avatar", u64::from_be_bytes(first8(&id))))
        .relative()
        .size(px(size))
        .flex_none()
        .child(avatar(id, name, size, l, cx));
    if let Some(presence) = presence {
        let badge = div()
            .absolute()
            .right(px(-1.))
            .bottom(px(-1.))
            .size(px(dot + 4.))
            .rounded_full()
            .bg(c(surface))
            .flex()
            .items_center()
            .justify_center();
        let mark = div().size(px(dot)).rounded_full();
        let mark = match presence {
            Presence::Online => mark.bg(c(l.p.online)),
            Presence::Away => mark.border_2().border_color(c(l.p.warning)),
            Presence::Busy => mark
                .bg(c(l.p.destructive))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(dot * 0.55))
                        .h(px(2.))
                        .rounded_full()
                        .bg(c(l.p.destructive_foreground)),
                ),
        };
        el = el.child(badge.child(mark));
    }
    el
}

fn first8(id: &[u8; 16]) -> [u8; 8] {
    let mut first = [0u8; 8];
    first.copy_from_slice(&id[..8]);
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_take_two_words() {
        assert_eq!(initials("Elena Rădulescu"), "ER");
        assert_eq!(initials("ana"), "A");
        assert_eq!(initials("  "), "?");
        assert_eq!(initials("Climbing club 2026"), "CC");
    }

    #[test]
    fn the_hue_follows_the_first_eight_bytes() {
        let l = Look {
            p: dt::palette(dt::Skin::Apple, dt::Mode::Light, false),
            r: dt::radii(dt::Skin::Apple),
            m: super::super::look::metrics(dt::Skin::Apple),
            mode: dt::Mode::Light,
            skin: dt::Skin::Apple,
        };
        let mut id = [0u8; 16];
        id[7] = 9;
        assert_eq!(hue(&id, l), l.p.avatar_2);
        id[15] = 200;
        assert_eq!(hue(&id, l), l.p.avatar_2);
    }
}
