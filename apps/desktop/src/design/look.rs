//! What a window looks like now: the generated palette for this desktop's skin, the mode the
//! person chose (or the system's), and the skin's own measures. Nothing in the app picks a
//! colour, a radius or a control height anywhere else.

use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::{App, Global, Hsla, Pixels, Rgba, Window, WindowAppearance, px, rgba};
use songbird_design_tokens as dt;
use songbird_session::ThemeChoice;

/// The skin this desktop gets: Apple on macOS, Fluent on Windows, Adwaita on Linux.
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

/// How a skin shows a press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// The control dims (Apple).
    Highlight,
    /// The fill shifts; nothing moves (Fluent, Adwaita).
    Fill,
}

/// A skin's measures that aren't colours or radii (NSH's `ui/skin.rs`, desktop columns).
#[derive(Debug, Clone, Copy)]
pub struct Metrics {
    /// Button heights: small, medium, large.
    pub button_h: (f32, f32, f32),
    /// A text field's height.
    pub field_h: f32,
    /// A row's least height.
    pub row_h: f32,
    /// A pushed page's header height.
    pub header_h: f32,
    /// A floating capsule's height.
    pub capsule_h: f32,
    /// A page title's size and weight.
    pub page_title: (f32, f32),
    /// Section titles: upper case and muted (Apple), or the skin's own weight.
    pub section_upper: bool,
    /// A section title's size and weight.
    pub section_title: (f32, f32),
    /// How a press shows.
    pub press: Press,
    /// Groups and cards carry a stroke.
    pub card_stroke: bool,
    /// Separators run the full width (else they start after the row's leading element).
    pub full_separators: bool,
    /// The switch: track width and height, thumb, inset.
    pub switch: (f32, f32, f32, f32),
    /// The primary button is a pill even where other buttons aren't (Adwaita).
    pub pill_primary: bool,
    /// Icon tiles are tinted squares (Apple) or bare glyphs.
    pub icon_tile: bool,
    /// The glyph in an icon tile.
    pub tile_glyph: f32,
    /// Floating surfaces carry a soft shadow.
    pub soft_shadow: bool,
    /// Titles of sheets and pushed pages are centred.
    pub centred_titles: bool,
    /// The back glyph is an arrow (else a chevron).
    pub back_arrow: bool,
}

const APPLE: Metrics = Metrics {
    button_h: (24., 30., 38.),
    field_h: 32.,
    row_h: 44.,
    header_h: 52.,
    capsule_h: 44.,
    page_title: (17., 600.),
    section_upper: true,
    section_title: (13., 400.),
    press: Press::Highlight,
    card_stroke: false,
    full_separators: false,
    switch: (51., 31., 27., 2.),
    pill_primary: false,
    icon_tile: true,
    tile_glyph: 17.,
    soft_shadow: true,
    centred_titles: false,
    back_arrow: false,
};

const FLUENT: Metrics = Metrics {
    button_h: (24., 32., 40.),
    field_h: 32.,
    row_h: 40.,
    header_h: 48.,
    capsule_h: 40.,
    page_title: (20., 600.),
    section_upper: false,
    section_title: (14., 600.),
    press: Press::Fill,
    card_stroke: true,
    full_separators: true,
    switch: (40., 20., 12., 4.),
    pill_primary: false,
    icon_tile: false,
    tile_glyph: 20.,
    soft_shadow: false,
    centred_titles: false,
    back_arrow: true,
};

const ADWAITA: Metrics = Metrics {
    button_h: (24., 34., 42.),
    field_h: 34.,
    row_h: 50.,
    header_h: 47.,
    capsule_h: 42.,
    page_title: (15., 700.),
    section_upper: false,
    section_title: (15., 700.),
    press: Press::Fill,
    card_stroke: true,
    full_separators: true,
    switch: (46., 26., 20., 3.),
    pill_primary: true,
    icon_tile: false,
    tile_glyph: 18.,
    soft_shadow: false,
    centred_titles: true,
    back_arrow: false,
};

/// The measures of `skin`.
#[must_use]
pub const fn metrics(skin: dt::Skin) -> &'static Metrics {
    match skin {
        dt::Skin::Fluent => &FLUENT,
        dt::Skin::Adwaita => &ADWAITA,
        dt::Skin::Apple | dt::Skin::Material => &APPLE,
    }
}

/// The look of a window now.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    /// The colours.
    pub p: &'static dt::Palette,
    /// The radii.
    pub r: &'static dt::Radii,
    /// The skin's measures.
    pub m: &'static Metrics,
    /// Light or dark.
    pub mode: dt::Mode,
    /// The skin.
    pub skin: dt::Skin,
}

/// The theme the person chose, kept where every window can read it.
#[derive(Debug, Clone, Copy, Default)]
struct Choice((ThemeChoice, u8));

impl Global for Choice {}

/// The system's mode for `window`.
fn system_mode(window: &Window) -> dt::Mode {
    match window.appearance() {
        WindowAppearance::Dark | WindowAppearance::VibrantDark => dt::Mode::Dark,
        WindowAppearance::Light | WindowAppearance::VibrantLight => dt::Mode::Light,
    }
}

/// Keep the same static palette lifetime as the generated base colors.
fn tinted(mode: dt::Mode, tint: u8, high_contrast: bool) -> &'static dt::Palette {
    let base = dt::palette(skin(), mode, high_contrast);
    if high_contrast || tint == 0 {
        return base;
    }
    static PALETTES: std::sync::LazyLock<[(dt::Palette, dt::Palette); 20]> =
        std::sync::LazyLock::new(|| {
            dt::TINTS.map(|(_, day, night, _)| {
                (
                    dt::Palette {
                        primary: day,
                        primary_foreground: dt::Rgba(0xFFFF_FFFF),
                        ..*dt::palette(skin(), dt::Mode::Light, false)
                    },
                    dt::Palette {
                        primary: night,
                        primary_foreground: dt::Rgba(0x0000_00FF),
                        ..*dt::palette(skin(), dt::Mode::Dark, false)
                    },
                )
            })
        });
    PALETTES.get(usize::from(tint - 1)).map_or(base, |pair| {
        if mode == dt::Mode::Dark {
            &pair.1
        } else {
            &pair.0
        }
    })
}

/// The look of `window`: the person's theme choice over the system's appearance, with high
/// contrast applied last.
#[must_use]
pub fn look(window: &Window, cx: &App) -> Look {
    let (choice, tint) = cx.try_global::<Choice>().map(|c| c.0).unwrap_or_default();
    let mode = match choice {
        ThemeChoice::Light => dt::Mode::Light,
        ThemeChoice::Dark => dt::Mode::Dark,
        ThemeChoice::System | ThemeChoice::HighContrast => system_mode(window),
    };
    let skin = skin();
    Look {
        p: tinted(mode, tint, choice == ThemeChoice::HighContrast),
        r: dt::radii(skin),
        m: metrics(skin),
        mode,
        skin,
    }
}

/// Takes the person's theme choice and gives the component library the same colours, so its
/// text fields, scrollbars and tooltips are drawn in Songbird's palette. Call when the choice
/// or the system's appearance changes, never while drawing.
pub fn apply(choice: (ThemeChoice, u8), window: &Window, cx: &mut App) {
    cx.set_global(Choice(choice));
    let l = look(window, cx);
    let p = l.p;
    Theme::update(cx, |t| {
        t.mode = match l.mode {
            dt::Mode::Dark => ThemeMode::Dark,
            dt::Mode::Light => ThemeMode::Light,
        };
        let c = &mut t.colors;
        c.background = h(p.background);
        c.foreground = h(p.foreground);
        c.accent = h(p.accent);
        c.accent_foreground = h(p.accent_foreground);
        c.border = h(p.border);
        c.input = h(p.input);
        c.ring = h(p.ring);
        c.caret = h(p.primary);
        c.selection = h(p.accent);
        c.muted = h(p.muted);
        c.muted_foreground = h(p.muted_foreground);
        c.popover = h(p.popover);
        c.popover_foreground = h(p.popover_foreground);
        c.primary = h(p.primary);
        c.primary_hover = h(p.primary.opacity(0.92));
        c.primary_active = h(p.primary.opacity(0.8));
        c.primary_foreground = h(p.primary_foreground);
        c.secondary = h(p.secondary);
        c.secondary_hover = h(p.accent);
        c.secondary_active = h(p.muted);
        c.secondary_foreground = h(p.secondary_foreground);
        c.danger = h(p.destructive);
        c.danger_hover = h(p.destructive.opacity(0.92));
        c.danger_active = h(p.destructive.opacity(0.8));
        c.danger_foreground = h(p.destructive_foreground);
        c.success = h(p.success);
        c.success_foreground = h(p.success_foreground);
        c.warning = h(p.warning);
        c.link = h(p.link);
        c.link_hover = h(p.link);
        c.link_active = h(p.link);
        c.list = h(p.background);
        c.list_hover = h(p.muted);
        c.list_active = h(p.accent);
        c.sidebar = h(p.sidebar);
        c.sidebar_foreground = h(p.sidebar_foreground);
        c.sidebar_accent = h(p.sidebar_accent);
        c.sidebar_accent_foreground = h(p.sidebar_accent_foreground);
        c.sidebar_border = h(p.sidebar_border);
        c.switch = h(p.switch_track);
        c.switch_thumb = h(p.switch_thumb);
        c.scrollbar = h(p.background.opacity(0.0));
        c.scrollbar_thumb = h(p.muted_foreground.opacity(0.45));
        c.scrollbar_thumb_hover = h(p.muted_foreground.opacity(0.7));
        c.overlay = h(p.overlay);
        c.skeleton = h(p.muted);
        c.title_bar = h(p.canvas);
        c.title_bar_border = h(p.pane_border);
        c.window_border = h(p.pane_border);
        t.radius = px(l.r.control);
        t.radius_lg = px(l.r.card);
        t.font_size = px(dt::font::BODY_DESKTOP);
    });
}

/// A token as a GPUI colour.
#[must_use]
pub fn c(token: dt::Rgba) -> Rgba {
    rgba(token.0)
}

/// A token as the component library's colour.
#[must_use]
pub fn h(token: dt::Rgba) -> Hsla {
    Hsla::from(rgba(token.0))
}

/// Points as GPUI's pixels.
#[must_use]
pub fn pt(points: f32) -> Pixels {
    px(points)
}
