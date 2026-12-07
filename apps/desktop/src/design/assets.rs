//! The drawings the app carries: NSH's glyphs (generated into [`super::icon`]) and its few
//! inline drawings (the spinner's arc, the delivery ticks), served to GPUI by path. Anything
//! else is the component library's own.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

use super::icon::Icon;

/// The spinner's arc.
pub const SPINNER: &str = "parts/spinner.svg";
/// A message on its way: a clock.
pub const TICK_SENDING: &str = "parts/tick-sending.svg";
/// Sent: one tick.
pub const TICK_SENT: &str = "parts/tick-sent.svg";
/// Delivered: two ticks.
pub const TICK_DELIVERED: &str = "parts/tick-delivered.svg";
/// Read: the disc the two ticks sit in.
pub const TICK_READ_DISC: &str = "parts/tick-read-disc.svg";
/// Read: the two ticks on the disc.
pub const TICK_READ_MARKS: &str = "parts/tick-read-marks.svg";
/// Played: the smaller disc and the sound waves beside it.
pub const TICK_PLAYED_DISC: &str = "parts/tick-played-disc.svg";
/// Played: the two ticks on the disc.
pub const TICK_PLAYED_MARKS: &str = "parts/tick-played-marks.svg";
/// Not sent: a warning triangle.
pub const TICK_FAILED: &str = "parts/tick-failed.svg";

const PARTS: [(&str, &[u8]); 9] = [
    (SPINNER, include_bytes!("../../assets/parts/spinner.svg")),
    (
        TICK_SENDING,
        include_bytes!("../../assets/parts/tick-sending.svg"),
    ),
    (
        TICK_SENT,
        include_bytes!("../../assets/parts/tick-sent.svg"),
    ),
    (
        TICK_DELIVERED,
        include_bytes!("../../assets/parts/tick-delivered.svg"),
    ),
    (
        TICK_READ_DISC,
        include_bytes!("../../assets/parts/tick-read-disc.svg"),
    ),
    (
        TICK_READ_MARKS,
        include_bytes!("../../assets/parts/tick-read-marks.svg"),
    ),
    (
        TICK_PLAYED_DISC,
        include_bytes!("../../assets/parts/tick-played-disc.svg"),
    ),
    (
        TICK_PLAYED_MARKS,
        include_bytes!("../../assets/parts/tick-played-marks.svg"),
    ),
    (
        TICK_FAILED,
        include_bytes!("../../assets/parts/tick-failed.svg"),
    ),
];

/// The app's assets: Songbird's own first, then the component library's.
#[derive(Debug, Clone, Copy, Default)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(glyph) = Icon::ALL.iter().find(|glyph| glyph.path() == path) {
            return Ok(Some(Cow::Borrowed(glyph.svg())));
        }
        if let Some((_, bytes)) = PARTS.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_and_part_is_served() {
        for glyph in Icon::ALL {
            let bytes = Assets.load(glyph.path()).unwrap().unwrap();
            assert!(bytes.starts_with(b"<svg"), "{glyph:?}");
        }
        for (name, _) in PARTS {
            assert!(Assets.load(name).unwrap().is_some(), "{name}");
        }
    }
}
