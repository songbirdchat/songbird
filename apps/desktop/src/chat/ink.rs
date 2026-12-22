//! A conversation's colours: the chat's own theme gives the canvas and this account's
//! bubble; everything drawn on a bubble takes its ink from here, so a theme never leaves text
//! unreadable.

use songbird_design_tokens as dt;
use songbird_session::{Settings, ThemeChoice};

use crate::design::Look;

/// How far a dark chip is lifted from the others' bubble toward white (#18171E to about
/// #24232C).
const CHIP_LIFT: f32 = 0.055;
/// How far this account's dark chip moves from the accent toward the primary.
const CHIP_YOURS_LIFT: f32 = 0.25;
/// How far this account's light chip moves from the accent toward the primary.
const CHIP_YOURS_LIGHT: f32 = 0.12;
/// A chip's ring, in points.
const CHIP_RING: f32 = 1.5;
/// The unread receipt marks' strength in dark.
const UNREAD_MARK_DARK: f32 = 0.55;

/// The colours one conversation is drawn in.
#[derive(Debug, Clone, Copy)]
pub(super) struct Ink {
    /// The conversation's background.
    pub(super) canvas: dt::Rgba,
    /// The wallpaper's tint over the canvas, if the person chose one.
    pub(super) wallpaper: Option<dt::Rgba>,
    /// This account's bubble and the text on it.
    pub(super) out: dt::Rgba,
    pub(super) on_out: dt::Rgba,
    /// The others' bubble and the text on it.
    pub(super) inc: dt::Rgba,
    pub(super) on_inc: dt::Rgba,
    /// Secondary text on the others' bubble.
    quiet_inc: dt::Rgba,
    /// The foreground a wash on the others' bubble is made of.
    wash_inc: dt::Rgba,
    /// Secondary text on the canvas itself (time labels, notices).
    pub(super) meta: dt::Rgba,
}

impl Ink {
    /// The colours of a chat with `theme`, in this window's look.
    pub(super) fn of(theme: u8, bubble: u8, settings: &Settings, l: Look) -> Self {
        let pick = |pair: (dt::Rgba, dt::Rgba)| match l.mode {
            dt::Mode::Light => pair.0,
            dt::Mode::Dark => pair.1,
        };
        let own = dt::CHAT_THEMES
            .get(usize::from(theme))
            .filter(|_| theme != 0 && settings.theme != ThemeChoice::HighContrast);
        let (canvas, out, on_out) = match own {
            Some(theme) => (
                pick(theme.canvas),
                pick(theme.bubble),
                pick(theme.on_bubble),
            ),
            None => (l.p.chat_bg, l.p.bubble_out, l.p.bubble_out_foreground),
        };
        let (out, on_out) = if bubble != 0
            && settings.theme != ThemeChoice::HighContrast
            && let Some((_, day, _, deep)) = dt::TINTS.get(usize::from((bubble - 1) / 2))
        {
            (
                if bubble.is_multiple_of(2) {
                    *deep
                } else {
                    *day
                },
                dt::Rgba(0xFFFF_FFFF),
            )
        } else {
            (out, on_out)
        };
        // A wallpaper tints the default theme only: a chat's own theme has its own canvas.
        let wallpaper = if own.is_none() && settings.theme != ThemeChoice::HighContrast {
            dt::WALLPAPERS
                .get(usize::from(settings.chat_wallpaper))
                .and_then(|w| w.tint(l.p))
        } else {
            None
        };
        Self {
            canvas,
            wallpaper,
            out,
            on_out,
            inc: l.p.bubble_in,
            on_inc: l.p.bubble_in_foreground,
            quiet_inc: l.p.muted_foreground,
            wash_inc: l.p.foreground,
            meta: legible(l.p.muted_foreground, canvas),
        }
    }

    /// A bubble's fill.
    pub(super) fn plate(&self, mine: bool) -> dt::Rgba {
        if mine { self.out } else { self.inc }
    }

    /// The text on a bubble.
    pub(super) fn text(&self, mine: bool) -> dt::Rgba {
        if mine { self.on_out } else { self.on_inc }
    }

    /// Secondary text on a bubble (the time, "edited", a quote's words).
    pub(super) fn quiet(&self, mine: bool) -> dt::Rgba {
        if mine {
            self.on_out.opacity(dt::BUBBLE_QUIET)
        } else {
            self.quiet_inc
        }
    }

    /// The wash an inner surface takes on a bubble (a quote, a link card).
    pub(super) fn wash(&self, mine: bool) -> dt::Rgba {
        if mine {
            self.on_out.opacity(dt::BUBBLE_WASH)
        } else {
            self.wash_inc.opacity(0.06)
        }
    }

    /// A reaction chip's fill: in light, the quiet secondary (for this account's, the accent a
    /// little toward the primary, apart from its own bubble, which is accent-coloured);
    /// in dark, a lifted fill a step lighter than the others' bubble, and for this account's
    /// the accent lifted toward the primary so it reads on its own bubble too.
    pub(super) fn chip(&self, yours: bool, l: Look) -> dt::Rgba {
        match (l.mode, yours) {
            (dt::Mode::Light, false) => l.p.secondary,
            (dt::Mode::Light, true) => mix(l.p.accent, l.p.primary, CHIP_YOURS_LIGHT),
            (dt::Mode::Dark, false) => mix(self.inc, dt::Rgba(0xFFFF_FFFF), CHIP_LIFT),
            (dt::Mode::Dark, true) => mix(l.p.accent, l.p.primary, CHIP_YOURS_LIFT),
        }
    }

    /// A chip's ring: 1.5 px of the canvas, cutting it from the bubble it sits on; none over a
    /// wallpaper, where the canvas colour isn't what shows behind it.
    pub(super) fn chip_ring<E: gpui_kit::Styled>(&self, mut el: E) -> E {
        if self.wallpaper.is_some() {
            return el;
        }
        let width: gpui_kit::AbsoluteLength = gpui_kit::px(CHIP_RING).into();
        let style = el.style();
        style.border_widths.top = Some(width);
        style.border_widths.right = Some(width);
        style.border_widths.bottom = Some(width);
        style.border_widths.left = Some(width);
        el.border_color(crate::design::c(self.canvas))
    }

    /// The receipt marks of a message not read yet: in dark, the muted foreground at 55%, so
    /// they don't glare; in light, the canvas's legible quiet ink.
    pub(super) fn unread_mark(&self, l: Look) -> dt::Rgba {
        match l.mode {
            dt::Mode::Light => self.meta,
            dt::Mode::Dark => l.p.muted_foreground.opacity(UNREAD_MARK_DARK),
        }
    }

    /// The colour a sender's name is written in over the canvas: their avatar's hue, quieter,
    /// and stepped until it reads.
    pub(super) fn sender(&self, hue: dt::Rgba, l: Look) -> dt::Rgba {
        legible(mix(hue, l.p.muted_foreground, 0.35), self.canvas)
    }
}

fn parts(color: dt::Rgba) -> [f32; 3] {
    let [r, g, b, _] = color.channels();
    [
        f32::from(r) / 255.,
        f32::from(g) / 255.,
        f32::from(b) / 255.,
    ]
}

fn solid(parts: [f32; 3]) -> dt::Rgba {
    let byte = |v: f32| u32::from((v.clamp(0., 1.) * 255.).round() as u8);
    let [r, g, b] = parts;
    dt::Rgba((byte(r) << 24) | (byte(g) << 16) | (byte(b) << 8) | 0xFF)
}

/// `a` moved `t` of the way to `b`.
fn mix(a: dt::Rgba, b: dt::Rgba, t: f32) -> dt::Rgba {
    let (a, b) = (parts(a), parts(b));
    solid([
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ])
}

/// WCAG's relative luminance.
fn luminance(color: dt::Rgba) -> f32 {
    let linear = |v: f32| {
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let [r, g, b] = parts(color);
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// WCAG's contrast ratio of two solid colours.
fn contrast(a: dt::Rgba, b: dt::Rgba) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `ink`, stepped towards white or black until it reads on `under` (4.6:1, a hair over AA so
/// rounding never lands under it).
fn legible(ink: dt::Rgba, under: dt::Rgba) -> dt::Rgba {
    let towards = if luminance(under) < 0.5 {
        dt::Rgba(0xFFFF_FFFF)
    } else {
        dt::Rgba(0x0000_00FF)
    };
    let mut out = ink;
    for _ in 0..50 {
        if contrast(out, under) >= 4.6 {
            break;
        }
        out = mix(out, towards, 0.06);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_weak_ink_is_stepped_until_it_reads() {
        let paper = dt::Rgba(0xF3F2_F8FF);
        let weak = dt::Rgba(0xC0C0_C8FF);
        assert!(contrast(weak, paper) < 4.6);
        assert!(contrast(legible(weak, paper), paper) >= 4.6);
        let night = dt::Rgba(0x0D0C_12FF);
        assert!(contrast(legible(dt::Rgba(0x3030_38FF), night), night) >= 4.6);
    }
}

#[cfg(test)]
mod chip_tests {
    use super::*;

    #[test]
    fn a_dark_chip_is_lifted_to_about_24232c() {
        let lifted = mix(dt::Rgba(0x1817_1EFF), dt::Rgba(0xFFFF_FFFF), CHIP_LIFT);
        let [r, g, b, _] = lifted.channels();
        assert!(
            (0x22..=0x26).contains(&r) && (0x21..=0x25).contains(&g),
            "{lifted:?}"
        );
        assert!((0x29..=0x2D).contains(&b), "{lifted:?}");
    }
}
