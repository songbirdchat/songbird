//! Today's colours in GPUI: the generated palettes, in this desktop's skin and the window's
//! appearance. Nothing here picks a colour of its own.

use gpui_kit::{Rgba, Window, WindowAppearance, rgba};
use songbird_design_tokens as dt;

/// The skin this desktop gets (CO-2).
#[must_use]
pub const fn skin() -> dt::Skin {
    if cfg!(target_os = "windows") {
        dt::Skin::Fluent
    } else if cfg!(target_os = "linux") {
        dt::Skin::Adwaita
    } else {
        dt::Skin::Apple
    }
}

/// The palette for `window`'s appearance; `high_contrast` applies last (CO-3, CO-4).
#[must_use]
pub fn palette(window: &Window, high_contrast: bool) -> &'static dt::Palette {
    let mode = match window.appearance() {
        WindowAppearance::Dark | WindowAppearance::VibrantDark => dt::Mode::Dark,
        WindowAppearance::Light | WindowAppearance::VibrantLight => dt::Mode::Light,
    };
    dt::palette(skin(), mode, high_contrast)
}

/// A token as a GPUI colour.
#[must_use]
pub fn c(token: dt::Rgba) -> Rgba {
    rgba(token.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_cross_unchanged() {
        let p = dt::palette(dt::Skin::Apple, dt::Mode::Light, false);
        let primary = c(p.primary);
        // 0x4B3FA8FF, the brand violet.
        assert!((primary.r - 75.0 / 255.0).abs() < 1e-6);
        assert!((primary.g - 63.0 / 255.0).abs() < 1e-6);
        assert!((primary.b - 168.0 / 255.0).abs() < 1e-6);
        assert!((primary.a - 1.0).abs() < 1e-6);
        let overlay = c(p.overlay);
        assert!((overlay.a - 128.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn each_desktop_gets_its_skin() {
        #[cfg(target_os = "macos")]
        assert_eq!(skin(), dt::Skin::Apple);
        #[cfg(target_os = "windows")]
        assert_eq!(skin(), dt::Skin::Fluent);
        #[cfg(target_os = "linux")]
        assert_eq!(skin(), dt::Skin::Adwaita);
    }
}
