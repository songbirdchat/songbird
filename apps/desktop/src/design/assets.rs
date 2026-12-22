//! The drawings the app carries: NSH's glyphs (generated into [`super::icon`]) and its few
//! inline drawings (the spinner's arc, the delivery ticks), served to GPUI by path. Anything
//! else is the component library's own.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

use super::icon::Icon;

/// The spinner's arc.
pub const SPINNER: &str = "parts/spinner.svg";
/// Outgoing message marks use the phone's 12-point rings.
pub const RING: &str = "parts/receipt-ring.svg";
/// Two overlapping outlines separated by a transparent gap.
pub const DELIVERED: &str = "parts/receipt-delivered.svg";
/// The filled pair, for read and played.
pub const READ: &str = "parts/receipt-read.svg";
/// The check on the front circle.
pub const CHECK: &str = "parts/receipt-check.svg";

const PARTS: [(&str, &[u8]); 5] = [
    (SPINNER, include_bytes!("../../assets/parts/spinner.svg")),
    (RING, include_bytes!("../../assets/parts/receipt-ring.svg")),
    (
        DELIVERED,
        include_bytes!("../../assets/parts/receipt-delivered.svg"),
    ),
    (READ, include_bytes!("../../assets/parts/receipt-read.svg")),
    (
        CHECK,
        include_bytes!("../../assets/parts/receipt-check.svg"),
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
