//! Real QR codes (D-0110, NSH's `ui/qr.rs`): `qrcode` encodes, the modules are painted as
//! quads. Always dark modules on a light plate in every theme (many scanners cannot read an
//! inverted code), a 4-module quiet zone, and a whole number of points per module so no
//! module's edge falls between pixels. Error correction M.

use gpui_kit::{
    Bounds, Div, Role, SharedString, Stateful, canvas, div, fill, point, prelude::*, px, rgb, size,
};
use qrcode::{Color, EcLevel, QrCode};

use super::look::Look;

/// The quiet zone around a code, in modules (the standard's minimum).
pub const QUIET: usize = 4;

/// A QR code's modules, row by row (`true` dark).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matrix {
    /// Modules per side.
    pub width: usize,
    /// `width * width` modules.
    pub dark: Vec<bool>,
}

impl Matrix {
    /// Whether the module at column `x`, row `y` is dark.
    #[must_use]
    pub fn at(&self, x: usize, y: usize) -> bool {
        self.dark.get(y * self.width + x).copied().unwrap_or(false)
    }
}

/// `text` encoded with error correction M, in the smallest version that holds it. `None`
/// when it is too long for any version.
#[must_use]
pub fn encode(text: &str) -> Option<Matrix> {
    let code = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M).ok()?;
    let width = code.width();
    let dark = code
        .to_colors()
        .into_iter()
        .map(|c| c == Color::Dark)
        .collect();
    Some(Matrix { width, dark })
}

/// Points per module for a code about `size` points wide: whole, at least 2.
#[must_use]
pub fn module_points(size: f32, width: usize) -> f32 {
    #[allow(
        clippy::cast_precision_loss,
        reason = "a code has at most 177 modules a side"
    )]
    let side = (width + 2 * QUIET) as f32;
    (size / side).floor().max(2.)
}

/// The code for `text`, about `size` points wide, on its light plate; `label` is what a
/// screen reader says for it (never the code's content). `None` when `text` doesn't fit a
/// code.
#[must_use]
pub fn qr_code(
    text: &str,
    points: f32,
    label: impl Into<SharedString>,
    l: Look,
) -> Option<Stateful<Div>> {
    let matrix = encode(text)?;
    let module = module_points(points, matrix.width);
    #[allow(
        clippy::cast_precision_loss,
        reason = "a code has at most 177 modules a side"
    )]
    let side = module * (matrix.width + 2 * QUIET) as f32;
    let painted = canvas(
        |_, _, _| {},
        move |bounds: Bounds<gpui_kit::Pixels>, (), window, _| {
            for y in 0..matrix.width {
                let mut x = 0;
                while x < matrix.width {
                    if !matrix.at(x, y) {
                        x += 1;
                        continue;
                    }
                    let start = x;
                    while x < matrix.width && matrix.at(x, y) {
                        x += 1;
                    }
                    #[allow(
                        clippy::cast_precision_loss,
                        reason = "a code has at most 177 modules a side"
                    )]
                    let run = Bounds::new(
                        bounds.origin
                            + point(
                                px(module * (start + QUIET) as f32),
                                px(module * (y + QUIET) as f32),
                            ),
                        size(px(module * (x - start) as f32), px(module)),
                    );
                    window.paint_quad(fill(run, rgb(0x00_00_00)));
                }
            }
        },
    )
    .size(px(side));
    Some(
        div()
            .id("qr-code")
            .role(Role::Image)
            .aria_label(label.into())
            .flex_none()
            .size(px(side))
            .rounded(px(l.r.control))
            .overflow_hidden()
            .bg(rgb(0xFF_FF_FF))
            .child(painted),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_code_fits_a_small_code() {
        let m = encode("SONGBIRD:LINK:0123456789ABCDEF0123456789ABCDEF:0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF")
            .unwrap();
        assert!(m.width <= 45, "{}", m.width);
        assert_eq!(m.dark.len(), m.width * m.width);
        // The finder pattern's corner module is dark.
        assert!(m.at(0, 0));
    }

    #[test]
    fn modules_are_whole_points() {
        assert_eq!(module_points(240., 37), 5.);
        assert_eq!(module_points(40., 37), 2.);
    }
}
