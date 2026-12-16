//! Text on a sticker (the maker's text layers, owner's request after D-0336): words in one of
//! five fonts, a fill colour, and a style — Simple, Outline (its own colour and thickness),
//! Shadow or Label (a rounded background, the ink flipped for contrast).
//!
//! Each layer is written as SVG and drawn by `resvg` with the system's fonts: the preview and
//! the sticker use the same drawing, and an animated sticker gets it on every frame.

use std::sync::{Arc, OnceLock};

use resvg::{tiny_skia, usvg};

/// The side layers are laid out on (a sticker's side): sizes and places are in its units.
pub const CANVAS: f32 = 512.;
/// A layer's type size before its own scale, as a share of the canvas (the phones' 0.11).
const BASE: f32 = 0.11;
/// The smallest and largest scale a layer takes.
pub const MIN_SCALE: f32 = 0.25;
pub const MAX_SCALE: f32 = 6.;
/// The most characters a layer holds.
pub const MAX_CHARS: usize = 80;

/// A colour, without alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    pub const WHITE: Self = Self([255, 255, 255]);
    pub const BLACK: Self = Self([0, 0, 0]);

    /// `#rrggbb`.
    #[must_use]
    pub fn hex(self) -> String {
        let [r, g, b] = self.0;
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// From `rrggbb` or `#rrggbb` (or the three-digit forms).
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let t = text.trim().trim_start_matches('#');
        let digits: Vec<u8> = t
            .chars()
            .map(|ch| ch.to_digit(16).and_then(|d| u8::try_from(d).ok()))
            .collect::<Option<_>>()?;
        match digits.as_slice() {
            [r, g, b] => Some(Self([r * 17, g * 17, b * 17])),
            [r1, r2, g1, g2, b1, b2] => Some(Self([r1 * 16 + r2, g1 * 16 + g2, b1 * 16 + b2])),
            _ => None,
        }
    }

    /// How light it looks, 0 to 1 (the phones' white level).
    #[must_use]
    pub fn lightness(self) -> f32 {
        let [r, g, b] = self.0.map(f32::from);
        (0.299 * r + 0.587 * g + 0.114 * b) / 255.
    }

    /// Black on a light colour, white on a dark one.
    #[must_use]
    pub fn contrast(self) -> Self {
        if self.lightness() > 0.6 {
            Self::BLACK
        } else {
            Self::WHITE
        }
    }

    /// For GPUI.
    #[must_use]
    pub fn gpui(self) -> gpui_kit::Rgba {
        let [r, g, b] = self.0.map(|v| f32::from(v) / 255.);
        gpui_kit::Rgba { r, g, b, a: 1. }
    }

    /// From hue (0–360), saturation and value (0–1).
    #[must_use]
    pub fn from_hsv(h: f32, s: f32, v: f32) -> Self {
        let h = h.rem_euclid(360.) / 60.;
        let c = v * s;
        let x = c * (1. - (h % 2. - 1.).abs());
        let (r, g, b) = match h {
            h if h < 1. => (c, x, 0.),
            h if h < 2. => (x, c, 0.),
            h if h < 3. => (0., c, x),
            h if h < 4. => (0., x, c),
            h if h < 5. => (x, 0., c),
            _ => (c, 0., x),
        };
        let m = v - c;
        Self([r, g, b].map(|ch| channel(ch + m)))
    }

    /// Hue (0–360), saturation and value (0–1).
    #[must_use]
    pub fn hsv(self) -> (f32, f32, f32) {
        let [r, g, b] = self.0.map(|v| f32::from(v) / 255.);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        let h = if d == 0. {
            0.
        } else if (max - r).abs() < f32::EPSILON {
            60. * ((g - b) / d).rem_euclid(6.)
        } else if (max - g).abs() < f32::EPSILON {
            60. * ((b - r) / d + 2.)
        } else {
            60. * ((r - g) / d + 4.)
        };
        let s = if max == 0. { 0. } else { d / max };
        (h, s, max)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0–255 first"
)]
fn channel(v: f32) -> u8 {
    (v.clamp(0., 1.) * 255.).round() as u8
}

/// The fill colours offered first (the phones' eight).
pub const SWATCHES: [Rgb; 8] = [
    Rgb::WHITE,
    Rgb::BLACK,
    Rgb([250, 209, 51]),
    Rgb([255, 107, 107]),
    Rgb([107, 209, 128]),
    Rgb([89, 153, 255]),
    Rgb([158, 122, 242]),
    Rgb([255, 140, 217]),
];

/// A layer's font: a few with character (the phones' five), from the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Bold,
    Classic,
    Marker,
    Typewriter,
    Chalk,
}

impl Font {
    pub const ALL: [Self; 5] = [
        Self::Bold,
        Self::Classic,
        Self::Marker,
        Self::Typewriter,
        Self::Chalk,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bold => "Bold",
            Self::Classic => "Classic",
            Self::Marker => "Marker",
            Self::Typewriter => "Typewriter",
            Self::Chalk => "Chalk",
        }
    }

    /// The SVG `font-family`: the family on macOS first, then near ones elsewhere.
    const fn families(self) -> &'static str {
        match self {
            Self::Bold => {
                "'Arial Rounded MT Bold', 'Nunito', 'Varela Round', 'Arial Black', sans-serif"
            }
            Self::Classic => "'New York', 'Georgia', 'Times New Roman', 'DejaVu Serif', serif",
            Self::Marker => {
                "'Marker Felt', 'Permanent Marker', 'Comic Sans MS', 'Segoe Print', cursive"
            }
            Self::Typewriter => {
                "'American Typewriter', 'Courier New', 'Courier Prime', 'DejaVu Sans Mono', monospace"
            }
            Self::Chalk => "'Chalkboard SE', 'Chalkboard', 'Segoe Print', 'Comic Sans MS', cursive",
        }
    }

    const fn weight(self) -> u16 {
        match self {
            Self::Bold => 900,
            Self::Marker | Self::Classic | Self::Typewriter | Self::Chalk => 700,
        }
    }
}

/// How thick an outline is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Thickness {
    Thin,
    Medium,
    Thick,
}

impl Thickness {
    pub const ALL: [Self; 3] = [Self::Thin, Self::Medium, Self::Thick];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Thin => "Thin",
            Self::Medium => "Medium",
            Self::Thick => "Thick",
        }
    }

    /// The stroke's width as a share of the type size (Medium is the phones' 0.06 each side).
    const fn share(self) -> f32 {
        match self {
            Self::Thin => 0.07,
            Self::Medium => 0.12,
            Self::Thick => 0.2,
        }
    }
}

/// How the words are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Simple,
    /// `ink` `None` is automatic: black round light words, white round dark.
    Outline {
        ink: Option<Rgb>,
        thickness: Thickness,
    },
    Shadow,
    /// A rounded background of `colour`; the words take black or white, whichever reads.
    Label {
        colour: Rgb,
    },
}

impl Style {
    /// Today's look: an automatic outline of medium thickness.
    pub const DEFAULT: Self = Self::Outline {
        ink: None,
        thickness: Thickness::Medium,
    };

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Simple => "Simple",
            Self::Outline { .. } => "Outline",
            Self::Shadow => "Shadow",
            Self::Label { .. } => "Label",
        }
    }
}

/// One text layer. Its centre is in the canvas's units (0–1), its turn in degrees.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub text: String,
    pub font: Font,
    pub fill: Rgb,
    pub style: Style,
    pub centre: (f32, f32),
    pub scale: f32,
    pub turn: f32,
}

impl Layer {
    /// A new layer, where the phones put one: low in the middle, white with an outline.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            text: String::new(),
            font: Font::Bold,
            fill: Rgb::WHITE,
            style: Style::DEFAULT,
            centre: (0.5, 0.78),
            scale: 1.,
            turn: 0.,
        }
    }

    /// Its type size on a canvas `side` wide.
    #[must_use]
    pub fn size(&self, side: f32) -> f32 {
        side * BASE * self.scale
    }
}

impl Default for Layer {
    fn default() -> Self {
        Self::new()
    }
}

/// `text` safe inside SVG.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// A layer's words as SVG `<text>`, at the origin, with the attributes `paint`.
fn words(layer: &Layer, side: f32, id: &str, paint: &str) -> String {
    let size = layer.size(side);
    format!(
        "<text id=\"{id}\" x=\"0\" y=\"0\" text-anchor=\"middle\" dominant-baseline=\"central\" \
         font-family=\"{}\" font-weight=\"{}\" font-size=\"{size:.2}\" {paint}>{}</text>",
        layer.font.families(),
        layer.font.weight(),
        escaped(&layer.text),
    )
}

/// The fonts, loaded once (it takes a moment).
fn fonts() -> Arc<usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    Arc::clone(FONTS.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    }))
}

fn options() -> usvg::Options<'static> {
    usvg::Options {
        fontdb: fonts(),
        ..usvg::Options::default()
    }
}

/// The SVG document of `layers` on a `side × height` canvas (sizes follow the width).
fn document(layers: &[Layer], side: f32, height: f32) -> String {
    let opt = options();
    let mut body = String::new();
    let mut defs = String::new();
    for (i, layer) in layers.iter().enumerate() {
        if layer.text.trim().is_empty() {
            continue;
        }
        let size = layer.size(side);
        let (x, y) = (layer.centre.0 * side, layer.centre.1 * height);
        let open = format!(
            "<g transform=\"translate({x:.2} {y:.2}) rotate({:.2})\">",
            layer.turn
        );
        let fill = layer.fill.hex();
        let inner = match layer.style {
            Style::Simple => words(layer, side, "w", &format!("fill=\"{fill}\"")),
            Style::Outline { ink, thickness } => {
                let ink = ink.unwrap_or_else(|| layer.fill.contrast()).hex();
                let width = size * thickness.share();
                words(
                    layer,
                    side,
                    "w",
                    &format!(
                        "fill=\"{fill}\" stroke=\"{ink}\" stroke-width=\"{width:.2}\" \
                         stroke-linejoin=\"round\" paint-order=\"stroke fill\""
                    ),
                )
            }
            Style::Shadow => {
                let off = size * 0.05;
                let blur = size * 0.06;
                defs.push_str(&format!(
                    "<filter id=\"s{i}\" x=\"-50%\" y=\"-50%\" width=\"200%\" height=\"200%\">\
                     <feDropShadow dx=\"0\" dy=\"{off:.2}\" stdDeviation=\"{blur:.2}\" \
                     flood-color=\"#000\" flood-opacity=\"0.55\"/></filter>"
                ));
                words(
                    layer,
                    side,
                    "w",
                    &format!("fill=\"{fill}\" filter=\"url(#s{i})\""),
                )
            }
            Style::Label { colour } => {
                let ink = colour.contrast().hex();
                let text = words(layer, side, "w", &format!("fill=\"{ink}\""));
                // The label fits the words: measured from the words alone first.
                let (w, h) = measure(&text, side, &opt).unwrap_or((size, size));
                let (pad_x, pad_y) = (size * 0.35, size * 0.18);
                let (rw, rh) = (w + 2. * pad_x, h + 2. * pad_y);
                format!(
                    "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{rw:.2}\" height=\"{rh:.2}\" \
                     rx=\"{:.2}\" fill=\"{}\"/>{text}",
                    -rw / 2.,
                    -rh / 2.,
                    (size * 0.3).min(rh / 2.),
                    colour.hex(),
                )
            }
        };
        body.push_str(&open);
        body.push_str(&inner);
        body.push_str("</g>");
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{side}\" height=\"{height}\" \
         viewBox=\"0 0 {side} {height}\"><defs>{defs}</defs>{body}</svg>"
    )
}

/// The width and height of SVG `text` alone.
fn measure(text: &str, side: f32, opt: &usvg::Options) -> Option<(f32, f32)> {
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{side}\" height=\"{side}\">\
         <g transform=\"translate({h} {h})\">{text}</g></svg>",
        h = side / 2.
    );
    let tree = usvg::Tree::from_str(&svg, opt).ok()?;
    let node = tree.node_by_id("w")?;
    let b = node.abs_bounding_box();
    Some((b.width(), b.height()))
}

/// A layer's box on the canvas (its units, 0–1): its centre, half its size, its turn. For
/// picking a layer by pointer and drawing its frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub centre: (f32, f32),
    pub half: (f32, f32),
    pub turn: f32,
}

impl Frame {
    /// Whether point `p` (canvas units) is inside.
    #[must_use]
    pub fn holds(&self, p: (f32, f32)) -> bool {
        let (dx, dy) = (p.0 - self.centre.0, p.1 - self.centre.1);
        let (s, c) = (-self.turn).to_radians().sin_cos();
        let (lx, ly) = (dx * c - dy * s, dx * s + dy * c);
        lx.abs() <= self.half.0 && ly.abs() <= self.half.1
    }

    /// Its four corners, clockwise from the top left.
    #[must_use]
    pub fn corners(&self) -> [(f32, f32); 4] {
        let (s, c) = self.turn.to_radians().sin_cos();
        [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(sx, sy): (f32, f32)| {
            let (x, y) = (sx * self.half.0, sy * self.half.1);
            (self.centre.0 + x * c - y * s, self.centre.1 + x * s + y * c)
        })
    }
}

/// Each layer's box (canvas units), in order; an empty layer gets a box of its type size.
#[must_use]
pub fn frames(layers: &[Layer]) -> Vec<Frame> {
    let opt = options();
    layers
        .iter()
        .map(|layer| {
            let size = layer.size(CANVAS);
            let (w, h) = if layer.text.trim().is_empty() {
                (size * 2., size)
            } else {
                measure(&words(layer, CANVAS, "w", ""), CANVAS, &opt).unwrap_or((size, size))
            };
            let pad = match layer.style {
                Style::Label { .. } => (size * 0.35, size * 0.18),
                _ => (size * 0.12, size * 0.08),
            };
            Frame {
                centre: layer.centre,
                half: ((w / 2. + pad.0) / CANVAS, (h / 2. + pad.1) / CANVAS),
                turn: layer.turn,
            }
        })
        .collect()
}

/// The layers drawn on a transparent `width × height` picture, as straight-alpha RGBA.
#[must_use]
pub fn draw(layers: &[Layer], width: u32, height: u32) -> Option<Vec<u8>> {
    #[expect(clippy::cast_precision_loss, reason = "a picture's side")]
    let svg = document(layers, width as f32, height as f32);
    let tree = usvg::Tree::from_str(&svg, &options()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(&tree, tiny_skia::Transform::default(), &mut pixmap.as_mut());
    // tiny-skia keeps premultiplied alpha.
    let mut rgba = pixmap.take();
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        if a > 0 && a < 255 {
            for ch in &mut p[..3] {
                *ch = u8::try_from(u16::from(*ch) * 255 / a).unwrap_or(u8::MAX);
            }
        }
    }
    Some(rgba)
}

/// `over` (straight RGBA, `side × side`) laid over `under` (straight RGBA of the same size).
pub fn lay_over(under: &mut [u8], over: &[u8]) {
    for (u, o) in under
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(over.as_chunks::<4>().0)
    {
        let oa = u32::from(o[3]);
        if oa == 0 {
            continue;
        }
        let ua = u32::from(u[3]);
        let out_a = oa * 255 + ua * (255 - oa);
        if out_a == 0 {
            continue;
        }
        for ch in 0..3 {
            let v = (u32::from(o[ch]) * oa * 255 + u32::from(u[ch]) * ua * (255 - oa)) / out_a;
            u[ch] = u8::try_from(v).unwrap_or(u8::MAX);
        }
        u[3] = u8::try_from(out_a / 255).unwrap_or(u8::MAX);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_read_and_turn() {
        assert_eq!(Rgb::parse("#FA0"), Some(Rgb([255, 170, 0])));
        assert_eq!(Rgb::parse("59a6ff"), Some(Rgb([0x59, 0xa6, 0xff])));
        assert_eq!(Rgb::parse("#12345"), None);
        assert_eq!(Rgb::parse("zzzzzz"), None);
        let c = Rgb([200, 40, 120]);
        let (h, s, v) = c.hsv();
        assert_eq!(Rgb::from_hsv(h, s, v), c);
        assert_eq!(Rgb::WHITE.contrast(), Rgb::BLACK);
        assert_eq!(Rgb([30, 30, 90]).contrast(), Rgb::WHITE);
    }

    #[test]
    fn a_turned_frame_holds_what_is_inside() {
        let f = Frame {
            centre: (0.5, 0.5),
            half: (0.2, 0.05),
            turn: 90.,
        };
        assert!(f.holds((0.5, 0.65)));
        assert!(!f.holds((0.65, 0.5)));
    }

    #[test]
    fn words_are_escaped_and_laid_over() {
        let mut layer = Layer::new();
        layer.text = "<b>&\u{7}".to_owned();
        let svg = document(&[layer], CANVAS, CANVAS);
        assert!(svg.contains("&lt;b&gt;&amp;</text>"));
        let mut under = vec![0, 0, 255, 255];
        lay_over(&mut under, &[255, 0, 0, 255]);
        assert_eq!(under, [255, 0, 0, 255]);
        let mut under = vec![0, 0, 255, 255];
        lay_over(&mut under, &[255, 0, 0, 0]);
        assert_eq!(under, [0, 0, 255, 255]);
    }
}
