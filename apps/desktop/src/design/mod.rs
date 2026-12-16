//! The design system: NSH's tokens, icons and controls, drawn with GPUI.
//!
//! - colours, radii and type sizes are the generated tokens (`songbird-design-tokens`, from
//!   `tools/gen-tokens`); [`look`] picks the palette for this desktop's skin, the person's
//!   theme and the window's appearance;
//! - the glyphs are NSH's own ([`icon`], generated from `design/source/ui/icons.rs`);
//! - the measures are NSH's desktop ones (its `src/ui`, kept in git history at `a8fd6c6`), per skin.
//!
//! A screen never sets a colour, a radius or a control size itself: it composes these.

/// Makes a builder a GPUI element: it is drawn once, by its `RenderOnce`.
macro_rules! component {
    ($name:ident) => {
        impl gpui_kit::IntoElement for $name {
            type Element = gpui_kit::ViewElement<Self>;

            #[track_caller]
            fn into_element(self) -> Self::Element {
                gpui_kit::ViewElement::new(self)
            }
        }
    };
}
pub(crate) use component;

pub mod assets;
pub mod avatar;
pub mod button;
pub mod controls;
pub mod icon;
pub mod look;
pub mod overlay;
pub mod parts;
pub mod qr;
pub mod rows;
pub mod time;
pub mod toast;

pub use avatar::{Presence, avatar, avatar_with_presence};
pub use button::{Button, IconButton, button, hint, icon_btn};
pub use controls::{chip, field, labelled_field, search_field, segmented, toggle, toggle_mark};
pub use icon::Icon;
pub use look::{Look, c, h, look};
pub use parts::*;
pub use rows::{
    INSET_AVATAR, INSET_PLAIN, INSET_TILE, Row, footnote, group, icon_tile, row, section_title,
};

use gpui_kit::Toggled;

/// On or off, as a screen reader hears a switch or a pressed button.
#[must_use]
pub const fn toggled(on: bool) -> Toggled {
    if on { Toggled::True } else { Toggled::False }
}
