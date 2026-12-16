//! Lottie drawn on the CPU (D-0337): velato reads the animation and walks its shapes; this
//! sink paints them with tiny-skia into RGBA frames. No GPU device, no shader compiler: the
//! same on every system.

use kurbo::{PathEl, Shape};
use peniko::color::{AlphaColor, Srgb};
use peniko::{Brush, Compose, GradientKind, Mix};
use resvg::tiny_skia::{
    self, BlendMode, Color, FillRule, GradientStop, LineCap, LineJoin, Mask, Paint, Path,
    PathBuilder, Pixmap, PixmapPaint, Point, Shader, SpreadMode, StrokeDash, Transform,
};
use velato::{Composition, RenderSink, Renderer};

/// The most frames a second kept, and the most frames in all.
const MAX_FPS: f64 = 30.;
const MAX_FRAMES: usize = 120;
/// The most layers deep an animation may nest.
const MAX_DEPTH: usize = 64;
/// How finely curves are flattened (pixels).
const TOLERANCE: f64 = 0.1;

/// An animation drawn: straight RGBA frames of `side × side`, and how long each shows (ms).
pub struct Drawn {
    pub frames: Vec<Vec<u8>>,
    pub delays: Vec<u32>,
    pub side: u32,
}

/// The Lottie `json` drawn `side` pixels a side, at most [`MAX_FPS`]; `None` when it can't
/// be read.
#[must_use]
pub fn draw(json: &[u8], side: u32) -> Option<Drawn> {
    let composition = Composition::from_slice(json).ok()?;
    let (w, h) = (composition.width, composition.height);
    if w == 0 || h == 0 || composition.frame_rate <= 0. {
        return None;
    }
    #[expect(clippy::cast_precision_loss, reason = "an animation's size")]
    let scale = f64::from(side) / (w.max(h) as f64);
    let transform = kurbo::Affine::scale(scale);
    let first = composition.frames.start;
    let last = composition.frames.end;
    let step = (composition.frame_rate / MAX_FPS).max(1.);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a frame's length in milliseconds"
    )]
    let delay = (step / composition.frame_rate * 1000.).round() as u32;
    let mut renderer = Renderer::new();
    let mut frames = Vec::new();
    let mut at = first;
    while at < last && frames.len() < MAX_FRAMES {
        let mut sink = Sink::new(side)?;
        renderer
            .try_append(&composition, at, transform, 1., &mut sink)
            .ok()?;
        frames.push(sink.finish()?);
        at += step;
    }
    let delays = vec![delay.max(1); frames.len()];
    (!frames.is_empty()).then_some(Drawn {
        frames,
        delays,
        side,
    })
}

/// A layer being drawn: its own picture, and how it goes onto the one under it.
struct Layer {
    pixmap: Pixmap,
    clip: Option<Mask>,
    alpha: f32,
    blend: BlendMode,
}

struct Sink {
    side: u32,
    layers: Vec<Layer>,
}

impl Sink {
    fn new(side: u32) -> Option<Self> {
        Some(Self {
            side,
            layers: vec![Layer {
                pixmap: Pixmap::new(side, side)?,
                clip: None,
                alpha: 1.,
                blend: BlendMode::SourceOver,
            }],
        })
    }

    /// The picture, straight RGBA.
    fn finish(mut self) -> Option<Vec<u8>> {
        while self.layers.len() > 1 {
            self.pop_layer();
        }
        let mut rgba = self.layers.pop()?.pixmap.take();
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

    fn top(&mut self) -> &mut Layer {
        self.layers
            .last_mut()
            .expect("the base layer is never popped while drawing")
    }

    fn push(&mut self, blend: BlendMode, alpha: f32, transform: kurbo::Affine, shape: &impl Shape) {
        // A runaway nesting stops adding layers; what is drawn goes to the deepest one.
        let pixmap = (self.layers.len() < MAX_DEPTH)
            .then(|| Pixmap::new(self.side, self.side))
            .flatten();
        let Some(pixmap) = pixmap else {
            return;
        };
        let clip = path_of(shape).and_then(|path| {
            let mut mask = Mask::new(self.side, self.side)?;
            mask.fill_path(&path, FillRule::Winding, true, skia(transform));
            Some(mask)
        });
        self.layers.push(Layer {
            pixmap,
            clip,
            alpha,
            blend,
        });
    }
}

/// A kurbo shape as a tiny-skia path.
fn path_of(shape: &impl Shape) -> Option<Path> {
    let mut b = PathBuilder::new();
    #[expect(clippy::cast_possible_truncation, reason = "points on a small canvas")]
    let p = |pt: kurbo::Point| (pt.x as f32, pt.y as f32);
    for el in shape.path_elements(TOLERANCE) {
        match el {
            PathEl::MoveTo(a) => {
                let (x, y) = p(a);
                b.move_to(x, y);
            }
            PathEl::LineTo(a) => {
                let (x, y) = p(a);
                b.line_to(x, y);
            }
            PathEl::QuadTo(a, c) => {
                let ((x1, y1), (x, y)) = (p(a), p(c));
                b.quad_to(x1, y1, x, y);
            }
            PathEl::CurveTo(a, c, d) => {
                let ((x1, y1), (x2, y2), (x, y)) = (p(a), p(c), p(d));
                b.cubic_to(x1, y1, x2, y2, x, y);
            }
            PathEl::ClosePath => b.close(),
        }
    }
    b.finish()
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a transform on a small canvas"
)]
fn skia(a: kurbo::Affine) -> Transform {
    let [sx, ky, kx, sy, tx, ty] = a.as_coeffs();
    Transform::from_row(
        sx as f32, ky as f32, kx as f32, sy as f32, tx as f32, ty as f32,
    )
}

fn colour(c: AlphaColor<Srgb>, alpha: f32) -> Color {
    let [r, g, b, a] = c.components;
    Color::from_rgba(
        r.clamp(0., 1.),
        g.clamp(0., 1.),
        b.clamp(0., 1.),
        (a * alpha).clamp(0., 1.),
    )
    .unwrap_or(Color::TRANSPARENT)
}

#[expect(clippy::cast_possible_truncation, reason = "points on a small canvas")]
fn point(p: kurbo::Point) -> Point {
    Point::from_xy(p.x as f32, p.y as f32)
}

/// A peniko brush as a tiny-skia shader.
fn shader(brush: &Brush) -> Option<Shader<'static>> {
    match brush {
        Brush::Solid(c) => Some(Shader::SolidColor(colour(*c, 1.))),
        Brush::Gradient(g) => {
            let stops: Vec<GradientStop> = g
                .stops
                .iter()
                .map(|s| GradientStop::new(s.offset, colour(s.color.to_alpha_color::<Srgb>(), 1.)))
                .collect();
            if let [only] = g.stops.as_slice() {
                return Some(Shader::SolidColor(colour(
                    only.color.to_alpha_color::<Srgb>(),
                    1.,
                )));
            }
            let mode = match g.extend {
                peniko::Extend::Pad => SpreadMode::Pad,
                peniko::Extend::Repeat => SpreadMode::Repeat,
                peniko::Extend::Reflect => SpreadMode::Reflect,
            };
            match g.kind {
                GradientKind::Linear(l) => tiny_skia::LinearGradient::new(
                    point(l.start),
                    point(l.end),
                    stops,
                    mode,
                    Transform::identity(),
                ),
                GradientKind::Radial(r) => tiny_skia::RadialGradient::new(
                    point(r.start_center),
                    r.start_radius,
                    point(r.end_center),
                    r.end_radius,
                    stops,
                    mode,
                    Transform::identity(),
                ),
                // Not in Lottie's shapes; drawn with its first colour.
                GradientKind::Sweep(_) => g
                    .stops
                    .first()
                    .map(|s| Shader::SolidColor(colour(s.color.to_alpha_color::<Srgb>(), 1.))),
            }
        }
        Brush::Image(_) => None,
    }
}

fn blend_of(mode: peniko::BlendMode) -> BlendMode {
    match (mode.mix, mode.compose) {
        (Mix::Multiply, _) => BlendMode::Multiply,
        (Mix::Screen, _) => BlendMode::Screen,
        (Mix::Overlay, _) => BlendMode::Overlay,
        (Mix::Darken, _) => BlendMode::Darken,
        (Mix::Lighten, _) => BlendMode::Lighten,
        (Mix::ColorDodge, _) => BlendMode::ColorDodge,
        (Mix::ColorBurn, _) => BlendMode::ColorBurn,
        (Mix::HardLight, _) => BlendMode::HardLight,
        (Mix::SoftLight, _) => BlendMode::SoftLight,
        (Mix::Difference, _) => BlendMode::Difference,
        (Mix::Exclusion, _) => BlendMode::Exclusion,
        (Mix::Hue, _) => BlendMode::Hue,
        (Mix::Saturation, _) => BlendMode::Saturation,
        (Mix::Color, _) => BlendMode::Color,
        (Mix::Luminosity, _) => BlendMode::Luminosity,
        (_, Compose::SrcIn) => BlendMode::SourceIn,
        (_, Compose::SrcOut) => BlendMode::SourceOut,
        (_, Compose::DestIn) => BlendMode::DestinationIn,
        (_, Compose::DestOut) => BlendMode::DestinationOut,
        (_, Compose::SrcAtop) => BlendMode::SourceAtop,
        (_, Compose::Xor) => BlendMode::Xor,
        _ => BlendMode::SourceOver,
    }
}

impl RenderSink for Sink {
    fn push_layer(
        &mut self,
        blend: impl Into<peniko::BlendMode>,
        alpha: f32,
        transform: kurbo::Affine,
        shape: &impl Shape,
    ) {
        self.push(blend_of(blend.into()), alpha, transform, shape);
    }

    fn push_clip_layer(&mut self, transform: kurbo::Affine, shape: &impl Shape) {
        self.push(BlendMode::SourceOver, 1., transform, shape);
    }

    fn pop_layer(&mut self) {
        if self.layers.len() < 2 {
            return;
        }
        let Some(layer) = self.layers.pop() else {
            return;
        };
        let paint = PixmapPaint {
            opacity: layer.alpha.clamp(0., 1.),
            blend_mode: layer.blend,
            quality: tiny_skia::FilterQuality::Nearest,
        };
        self.top().pixmap.draw_pixmap(
            0,
            0,
            layer.pixmap.as_ref(),
            &paint,
            Transform::identity(),
            layer.clip.as_ref(),
        );
    }

    fn draw(
        &mut self,
        stroke: Option<&kurbo::Stroke>,
        transform: kurbo::Affine,
        brush: &Brush,
        shape: &impl Shape,
    ) {
        let (Some(path), Some(shader)) = (path_of(shape), shader(brush)) else {
            return;
        };
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        let t = skia(transform);
        match stroke {
            None => self
                .top()
                .pixmap
                .fill_path(&path, &paint, FillRule::Winding, t, None),
            Some(s) => {
                #[expect(clippy::cast_possible_truncation, reason = "widths on a small canvas")]
                let dash = (!s.dash_pattern.is_empty())
                    .then(|| {
                        StrokeDash::new(
                            s.dash_pattern.iter().map(|d| *d as f32).collect(),
                            s.dash_offset as f32,
                        )
                    })
                    .flatten();
                #[expect(clippy::cast_possible_truncation, reason = "widths on a small canvas")]
                let stroke = tiny_skia::Stroke {
                    width: s.width as f32,
                    miter_limit: s.miter_limit as f32,
                    line_cap: match s.start_cap {
                        kurbo::Cap::Butt => LineCap::Butt,
                        kurbo::Cap::Square => LineCap::Square,
                        kurbo::Cap::Round => LineCap::Round,
                    },
                    line_join: match s.join {
                        kurbo::Join::Bevel => LineJoin::Bevel,
                        kurbo::Join::Miter => LineJoin::Miter,
                        kurbo::Join::Round => LineJoin::Round,
                    },
                    dash,
                };
                self.top()
                    .pixmap
                    .stroke_path(&path, &paint, &stroke, t, None);
            }
        }
    }

    fn draw_image(
        &mut self,
        _image: &velato::model::ImageAsset,
        _transform: kurbo::Affine,
        _alpha: f64,
    ) {
        // Noto's animations hold no pictures; one that did is drawn without them.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_core_animations_draw() {
        let json = songbird_session::emoji::animation("😂").expect("😂 animates");
        let drawn = draw(&json, 64).expect("it draws");
        assert!(drawn.frames.len() > 10, "it moves");
        let seen = drawn.frames[drawn.frames.len() / 2]
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 0)
            .count();
        assert!(
            seen > 64 * 64 / 4,
            "a face fills much of its square: {seen}"
        );
        assert!(draw(b"{}", 64).is_none());
    }
}

#[cfg(test)]
mod look {
    /// Writes frames of `SONGBIRD_EMOJI` (😂 by default) as PNGs into `SONGBIRD_EMOJI_OUT`,
    /// to look at by hand.
    #[test]
    #[ignore = "writes pictures to look at"]
    fn frames_to_look_at() {
        let emoji = std::env::var("SONGBIRD_EMOJI").unwrap_or_else(|_| "😂".to_owned());
        let out = std::env::var("SONGBIRD_EMOJI_OUT").expect("a folder");
        let json = songbird_session::emoji::animation(&emoji).expect("it animates");
        let drawn = super::draw(&json, 224).expect("it draws");
        for i in [0, drawn.frames.len() / 3, drawn.frames.len() * 2 / 3] {
            image::save_buffer(
                format!("{out}/frame-{i}.png"),
                &drawn.frames[i],
                drawn.side,
                drawn.side,
                image::ExtendedColorType::Rgba8,
            )
            .expect("written");
        }
        println!("{} frames, {} ms each", drawn.frames.len(), drawn.delays[0]);
    }
}
