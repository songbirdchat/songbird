//! Animated stickers (D-0329).
//!
//! Every animated sticker is a [`SIDE`] × [`SIDE`] animated WebP of at most [`MAX_ANIMATED`]
//! bytes, made here from one of three sources:
//! - frames the screens extracted from a video or a Live Photo, the subject already cut out
//!   on the device ([`animate`]);
//! - a GIF, APNG or animated WebP the person picked ([`import`]), decoded with every size
//!   bounded before anything proportional to it is allocated;
//! - a still sticker and a [`Motion`] preset ([`motion`]), whose first frame is the sticker at
//!   rest (apps stop an animation on its first frame).
//!
//! Frames are kept at most [`MAX_FPS`] a second and [`MAX_FRAMES`] in all (a longer clip loses
//! every other frame, so memory stays bounded whatever arrives), trimmed to what is visible in
//! any frame, fitted with the still stickers' [`MARGIN`] and encoded in pure Rust (no libwebp,
//! whose decoder had CVE-2023-4863): lossless when that fits, else lossy at falling quality and
//! frame rate, until the file fits. Nothing of the source (metadata, colour profiles) survives.

use std::f32::consts::{PI, TAU};
use std::io::Cursor;

use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::imageops::{self, FilterType};
use image::{AnimationDecoder, ImageDecoder, ImageEncoder as _, Limits, RgbaImage};
use image_webp::{ColorType, EncoderParams, WebPDecoder, WebPEncoder};

use crate::sticker_art::{self, MARGIN, MAX_INPUT, SIDE, content_bounds, fit};

/// The largest animated sticker, in bytes (WhatsApp's 500 KB, so packs move between the two).
pub const MAX_ANIMATED: usize = 512 * 1024;
/// The longest animation kept, in milliseconds; a longer source keeps its first this much.
pub const MAX_DURATION_MS: u32 = 10_000;
/// The most frames an animated sticker has.
pub const MAX_FRAMES: usize = 60;
/// The most frames a second kept from any source.
pub const MAX_FPS: u32 = 15;
/// The widest or tallest frame the screens may hand over.
pub const MAX_FRAME_SIDE: u32 = 1_024;
/// The widest or tallest GIF, APNG or WebP canvas taken.
const MAX_SOURCE_SIDE: u32 = 2_048;
/// The most frames read from a file before it is refused (a GIF of a thousand 1 ms frames).
const MAX_SOURCE_FRAMES: usize = 1_000;
/// The most memory decoding one frame may take.
const MAX_DECODE_ALLOC: u64 = 256 * 1024 * 1024;
/// Delays outside these are clamped (a 0 or 10 ms delay plays at [`DEFAULT_DELAY_MS`], as
/// browsers do).
const MIN_DELAY_MS: u32 = 20;
const MAX_DELAY_MS: u32 = 5_000;
const DEFAULT_DELAY_MS: u32 = 100;
/// The media type of every animated sticker.
pub const CONTENT_TYPE: &str = "image/webp";

/// Why no animated sticker came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MakeError {
    /// Not a picture or animation of a kind taken, or outside the bounds.
    #[error("unreadable")]
    Unreadable,
    /// Nothing visible in any frame.
    #[error("nothing visible")]
    Empty,
    /// Even at the lowest quality and frame rate it would be larger than [`MAX_ANIMATED`].
    #[error("too large")]
    TooLarge,
}

impl From<MakeError> for crate::Error {
    fn from(_: MakeError) -> Self {
        Self::Malformed
    }
}

type Made<T> = Result<T, MakeError>;

/// One frame the screens hand over: straight (not premultiplied) RGBA, row by row.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    /// `width × height × 4` bytes.
    pub rgba: Vec<u8>,
    /// Pixels, 1 to [`MAX_FRAME_SIDE`].
    pub width: u32,
    /// Pixels, 1 to [`MAX_FRAME_SIDE`].
    pub height: u32,
    /// How long it shows, in milliseconds.
    pub delay_ms: u32,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("delay_ms", &self.delay_ms)
            .finish_non_exhaustive()
    }
}

/// How a clip plays: faster or slower, and forth and back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Playback {
    /// 100 plays as recorded; 25 to 400.
    pub speed_percent: u32,
    /// Plays forward and then backward (a boomerang).
    pub boomerang: bool,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            speed_percent: 100,
            boomerang: false,
        }
    }
}

/// A made animated sticker.
#[derive(Clone, PartialEq, Eq)]
pub struct Animation {
    /// A [`SIDE`] × [`SIDE`] animated WebP of at most [`MAX_ANIMATED`] bytes.
    pub webp: Vec<u8>,
    /// Its frames.
    pub frames: u32,
    /// One loop, in milliseconds.
    pub duration_ms: u32,
}

impl std::fmt::Debug for Animation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Animation")
            .field("bytes", &self.webp.len())
            .field("frames", &self.frames)
            .field("duration_ms", &self.duration_ms)
            .finish()
    }
}

/// What a picked file became: a GIF of one frame is a still sticker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Imported {
    /// A still sticker, as [`sticker_art::normalize`] makes them.
    Still(sticker_art::Sticker),
    /// An animated one.
    Animated(Animation),
}

/// Motion given to a still sticker. Each loops seamlessly and starts at rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    /// Hops once and lands, stretching a little in the air.
    Bounce,
    /// Rocks side to side.
    Wiggle,
    /// Swells and settles, like a heartbeat.
    Pulse,
    /// Turns once around.
    Spin,
    /// Shakes quickly, as if surprised.
    Shake,
    /// Drifts up and down.
    Float,
    /// Springs bigger and wobbles back.
    Pop,
    /// Squashes and stretches on the ground.
    Jelly,
}

impl Motion {
    /// Every preset, in the order screens show them.
    pub const ALL: [Self; 8] = [
        Self::Bounce,
        Self::Wiggle,
        Self::Pulse,
        Self::Spin,
        Self::Shake,
        Self::Float,
        Self::Pop,
        Self::Jelly,
    ];

    /// One loop: its frames and how long it lasts.
    const fn timing(self) -> (u32, u32) {
        match self {
            Self::Bounce | Self::Pop => (18, 1_200),
            Self::Wiggle | Self::Pulse | Self::Jelly => (16, 1_040),
            Self::Spin => (24, 1_600),
            Self::Shake => (12, 800),
            Self::Float => (30, 2_000),
        }
    }

    /// Where the sticker is at `t` (0 to 1) of a loop; `t = 0` is at rest.
    fn pose(self, t: f32) -> Pose {
        let rest = Pose::default();
        let wave = (TAU * t).sin();
        match self {
            Self::Bounce => {
                let hop = (PI * t).sin();
                Pose {
                    dy: -0.09 * hop,
                    sx: 1.0 - 0.03 * hop,
                    sy: 1.0 + 0.05 * hop,
                    from_bottom: true,
                    ..rest
                }
            }
            Self::Wiggle => Pose {
                turn: 9f32.to_radians() * (2.0 * TAU * t).sin(),
                ..rest
            },
            Self::Pulse => {
                let s = 1.0 + 0.1 * (PI * t).sin().powi(2);
                Pose {
                    sx: s,
                    sy: s,
                    ..rest
                }
            }
            Self::Spin => Pose {
                turn: TAU * t,
                ..rest
            },
            Self::Shake => {
                let w = (3.0 * TAU * t).sin();
                Pose {
                    dx: 0.025 * w,
                    turn: 3f32.to_radians() * w,
                    ..rest
                }
            }
            Self::Float => Pose {
                dy: -0.03 * wave,
                ..rest
            },
            Self::Pop => {
                let s = 1.0 + 0.18 * (-4.0 * t).exp() * (2.0 * TAU * t).sin();
                Pose {
                    sx: s,
                    sy: s,
                    ..rest
                }
            }
            Self::Jelly => {
                let w = (2.0 * TAU * t).sin();
                Pose {
                    sx: 1.0 + 0.08 * w,
                    sy: 1.0 - 0.08 * w,
                    from_bottom: true,
                    ..rest
                }
            }
        }
    }
}

/// A transform of the artwork: scaled about its centre (or the middle of its bottom edge),
/// turned, then moved by a share of the canvas.
#[derive(Debug, Clone, Copy)]
struct Pose {
    sx: f32,
    sy: f32,
    turn: f32,
    dx: f32,
    dy: f32,
    from_bottom: bool,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            sx: 1.0,
            sy: 1.0,
            turn: 0.0,
            dx: 0.0,
            dy: 0.0,
            from_bottom: false,
        }
    }
}

/// Frames kept so far, each fitted in [`SIDE`] on its longer side, with their delays.
#[derive(Default)]
struct Clip {
    frames: Vec<(RgbaImage, u32)>,
    total_ms: u32,
    full: bool,
}

impl Clip {
    /// Keeps a frame: merged into the last one when it comes sooner than [`MAX_FPS`] allows,
    /// cut short at [`MAX_DURATION_MS`], and every other frame dropped when there are more
    /// than [`MAX_FRAMES`].
    fn push(&mut self, image: RgbaImage, delay_ms: u32) {
        if self.full {
            return;
        }
        let mut delay = clamp_delay(delay_ms);
        if self.total_ms.saturating_add(delay) >= MAX_DURATION_MS {
            delay = MAX_DURATION_MS
                .saturating_sub(self.total_ms)
                .max(MIN_DELAY_MS);
            self.full = true;
        }
        self.total_ms = self.total_ms.saturating_add(delay);
        if let Some(last) = self.frames.last_mut()
            && last.1 < 1_000 / MAX_FPS
        {
            last.1 = last.1.saturating_add(delay);
            return;
        }
        self.frames.push((shrink(image, SIDE), delay));
        if self.frames.len() > MAX_FRAMES {
            self.frames = decimate(std::mem::take(&mut self.frames), 2);
        }
    }
}

fn clamp_delay(ms: u32) -> u32 {
    if ms <= 10 {
        DEFAULT_DELAY_MS
    } else {
        ms.clamp(MIN_DELAY_MS, MAX_DELAY_MS)
    }
}

/// The image fitted in `side` on its longer side, if it is larger.
fn shrink(image: RgbaImage, side: u32) -> RgbaImage {
    let (w, h) = image.dimensions();
    if w <= side && h <= side {
        return image;
    }
    let (fw, fh) = fit(w, h, side);
    imageops::resize(&image, fw, fh, FilterType::Triangle)
}

/// Every `n`th frame, each lasting as long as the ones it replaces.
fn decimate<T>(frames: Vec<(T, u32)>, n: usize) -> Vec<(T, u32)> {
    let mut out: Vec<(T, u32)> = Vec::with_capacity(frames.len() / n.max(1) + 1);
    for (i, (frame, delay)) in frames.into_iter().enumerate() {
        match out.last_mut() {
            Some(last) if i % n.max(1) != 0 => last.1 = last.1.saturating_add(delay),
            _ => out.push((frame, delay)),
        }
    }
    out
}

/// Makes the frames the screens extracted (a video's or Live Photo's, cut out on the device)
/// into an animated sticker.
///
/// # Errors
/// [`MakeError::Unreadable`] for no frames, more than [`MAX_FRAMES`], frames of different
/// sizes, a side over [`MAX_FRAME_SIDE`] or a buffer of the wrong length;
/// [`MakeError::Empty`] when no frame shows anything; [`MakeError::TooLarge`].
pub fn animate(frames: Vec<Frame>, playback: Playback) -> Made<Animation> {
    let Some(first) = frames.first() else {
        return Err(MakeError::Unreadable);
    };
    let (width, height) = (first.width, first.height);
    if frames.len() > MAX_FRAMES
        || !(1..=MAX_FRAME_SIDE).contains(&width)
        || !(1..=MAX_FRAME_SIDE).contains(&height)
    {
        return Err(MakeError::Unreadable);
    }
    let mut clip = Clip::default();
    for f in frames {
        if (f.width, f.height) != (width, height) {
            return Err(MakeError::Unreadable);
        }
        let image = RgbaImage::from_raw(width, height, f.rgba).ok_or(MakeError::Unreadable)?;
        clip.push(image, f.delay_ms);
    }
    finish(clip, playback)
}

/// Makes a GIF, APNG or animated WebP into an animated sticker, or a still picture (PNG,
/// WebP, JPEG, a GIF of one frame) into a still one.
///
/// # Errors
/// [`MakeError::Unreadable`] for anything else or outside the bounds; [`MakeError::Empty`];
/// [`MakeError::TooLarge`].
pub fn import(file: &[u8], playback: Playback) -> Made<Imported> {
    if file.is_empty() || file.len() > MAX_INPUT {
        return Err(MakeError::Unreadable);
    }
    let clip = if file.starts_with(b"GIF87a") || file.starts_with(b"GIF89a") {
        gif_clip(file)?
    } else if file.starts_with(b"\x89PNG\r\n\x1a\n") {
        apng_clip(file)?
    } else if file.starts_with(b"RIFF") && file.get(8..12) == Some(b"WEBP") {
        webp_clip(file)?
    } else {
        None
    };
    match clip {
        Some(clip) if clip.frames.len() > 1 => finish(clip, playback).map(Imported::Animated),
        Some(clip) => {
            let (image, _) = clip
                .frames
                .into_iter()
                .next()
                .ok_or(MakeError::Unreadable)?;
            still(&image).map(Imported::Still)
        }
        None => sticker_art::normalize(file)
            .map(Imported::Still)
            .map_err(|_| MakeError::Unreadable),
    }
}

/// A still frame made into a still sticker, through the same PNG path as any picture.
fn still(image: &RgbaImage) -> Made<sticker_art::Sticker> {
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| MakeError::Unreadable)?;
    sticker_art::normalize(&png).map_err(|_| MakeError::Empty)
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_SIDE);
    limits.max_image_height = Some(MAX_SOURCE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    limits
}

fn within(dimensions: (u32, u32)) -> Made<()> {
    let (w, h) = dimensions;
    if (1..=MAX_SOURCE_SIDE).contains(&w) && (1..=MAX_SOURCE_SIDE).contains(&h) {
        Ok(())
    } else {
        Err(MakeError::Unreadable)
    }
}

/// Reads an animation's frames lazily, at most [`MAX_SOURCE_FRAMES`].
fn read_frames(frames: image::Frames<'_>) -> Made<Clip> {
    let mut clip = Clip::default();
    for (n, frame) in frames.enumerate() {
        if n >= MAX_SOURCE_FRAMES {
            return Err(MakeError::Unreadable);
        }
        let frame = frame.map_err(|_| MakeError::Unreadable)?;
        let (num, den) = frame.delay().numer_denom_ms();
        let delay = num.checked_div(den.max(1)).unwrap_or(0);
        clip.push(frame.into_buffer(), delay);
        if clip.full {
            break;
        }
    }
    if clip.frames.is_empty() {
        return Err(MakeError::Unreadable);
    }
    Ok(clip)
}

fn gif_clip(file: &[u8]) -> Made<Option<Clip>> {
    let mut decoder = GifDecoder::new(Cursor::new(file)).map_err(|_| MakeError::Unreadable)?;
    within(decoder.dimensions())?;
    decoder
        .set_limits(limits())
        .map_err(|_| MakeError::Unreadable)?;
    read_frames(decoder.into_frames()).map(Some)
}

fn apng_clip(file: &[u8]) -> Made<Option<Clip>> {
    let mut decoder = PngDecoder::new(Cursor::new(file)).map_err(|_| MakeError::Unreadable)?;
    within(decoder.dimensions())?;
    decoder
        .set_limits(limits())
        .map_err(|_| MakeError::Unreadable)?;
    if !decoder.is_apng().map_err(|_| MakeError::Unreadable)? {
        return Ok(None);
    }
    let apng = decoder.apng().map_err(|_| MakeError::Unreadable)?;
    read_frames(apng.into_frames()).map(Some)
}

fn webp_clip(file: &[u8]) -> Made<Option<Clip>> {
    let mut decoder = WebPDecoder::new(Cursor::new(file)).map_err(|_| MakeError::Unreadable)?;
    if !decoder.is_animated() {
        return Ok(None);
    }
    let (w, h) = decoder.dimensions();
    within((w, h))?;
    let frames = usize::try_from(decoder.num_frames()).map_err(|_| MakeError::Unreadable)?;
    if frames == 0 || frames > MAX_SOURCE_FRAMES {
        return Err(MakeError::Unreadable);
    }
    decoder.set_memory_limit(usize::try_from(MAX_DECODE_ALLOC).unwrap_or(usize::MAX));
    let alpha = decoder.has_alpha();
    let size = decoder.output_buffer_size().ok_or(MakeError::Unreadable)?;
    let mut buf = vec![0; size];
    let mut clip = Clip::default();
    for _ in 0..frames {
        let delay = decoder
            .read_frame(&mut buf)
            .map_err(|_| MakeError::Unreadable)?;
        let image = if alpha {
            RgbaImage::from_raw(w, h, buf.clone())
        } else {
            image::RgbImage::from_raw(w, h, buf.clone())
                .map(|rgb| image::DynamicImage::ImageRgb8(rgb).into_rgba8())
        }
        .ok_or(MakeError::Unreadable)?;
        clip.push(image, delay);
        if clip.full {
            break;
        }
    }
    Ok(Some(clip))
}

/// Gives a still sticker (or any picture) motion.
///
/// # Errors
/// [`MakeError::Unreadable`] for a picture [`sticker_art::normalize`] refuses;
/// [`MakeError::TooLarge`].
pub fn motion(picture: &[u8], preset: Motion) -> Made<Animation> {
    let art = sticker_art::square(picture).map_err(|_| MakeError::Unreadable)?;
    let (x, y, w, h) = content_bounds(&art).ok_or(MakeError::Empty)?;
    let content = Rect::of(x, y, w, h);
    let (count, duration) = preset.timing();
    let poses: Vec<Pose> = (0..count)
        .map(|k| preset.pose(f32_of(k) / f32_of(count)))
        .collect();
    let shrink = poses
        .iter()
        .map(|p| content.room(*p))
        .fold(1.0f32, f32::min);
    let premultiplied = premultiply(&art);
    let mut clip = Clip::default();
    let delay = duration / count;
    for pose in &poses {
        clip.push(render(&premultiplied, content, *pose, shrink), delay);
    }
    finish(clip, Playback::default())
}

/// Integer pixels as `f32` (all are at most a few thousand, so exact).
fn f32_of(n: u32) -> f32 {
    u16::try_from(n).map_or(f32::from(u16::MAX), f32::from)
}

/// The content's bounds, in pixels, and the canvas centre.
#[derive(Debug, Clone, Copy)]
struct Rect {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Rect {
    fn of(x: u32, y: u32, w: u32, h: u32) -> Self {
        Self {
            left: f32_of(x),
            top: f32_of(y),
            right: f32_of(x + w),
            bottom: f32_of(y + h),
        }
    }

    fn pivot(self, pose: Pose) -> (f32, f32) {
        let cx = f32::midpoint(self.left, self.right);
        let cy = if pose.from_bottom {
            self.bottom
        } else {
            f32::midpoint(self.top, self.bottom)
        };
        (cx, cy)
    }

    /// How much the artwork must shrink about the canvas centre so that, in this pose, every
    /// corner of its bounds stays inside the canvas less the [`MARGIN`].
    fn room(self, pose: Pose) -> f32 {
        let centre = f32_of(SIDE) / 2.0;
        let reach = centre - f32_of(MARGIN);
        let corners = [
            (self.left, self.top),
            (self.right, self.top),
            (self.left, self.bottom),
            (self.right, self.bottom),
        ];
        let far = corners
            .iter()
            .map(|&(x, y)| {
                let (px, py) = forward(self, pose, x, y);
                (px - centre).abs().max((py - centre).abs())
            })
            .fold(0.0f32, f32::max);
        if far <= reach { 1.0 } else { reach / far }
    }
}

/// Where the pose takes a point of the artwork.
fn forward(content: Rect, pose: Pose, x: f32, y: f32) -> (f32, f32) {
    let (px, py) = content.pivot(pose);
    let (sin, cos) = pose.turn.sin_cos();
    let (ux, uy) = ((x - px) * pose.sx, (y - py) * pose.sy);
    let side = f32_of(SIDE);
    (
        px + ux * cos - uy * sin + pose.dx * side,
        py + ux * sin + uy * cos + pose.dy * side,
    )
}

/// The artwork's pixels with colour multiplied by alpha, so blending at edges never darkens.
fn premultiply(image: &RgbaImage) -> Vec<[f32; 4]> {
    image
        .pixels()
        .map(|p| {
            let [r, g, b, a] = p.0;
            let alpha = f32::from(a) / 255.0;
            [
                f32::from(r) * alpha,
                f32::from(g) * alpha,
                f32::from(b) * alpha,
                f32::from(a),
            ]
        })
        .collect()
}

/// A channel value back to a byte.
#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0..=255 first"
)]
fn byte(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// One frame of the artwork in a pose, shrunk by `shrink` about the canvas centre; bilinear.
fn render(art: &[[f32; 4]], content: Rect, pose: Pose, shrink: f32) -> RgbaImage {
    let side = f32_of(SIDE);
    let centre = side / 2.0;
    let (px, py) = content.pivot(pose);
    let (sin, cos) = pose.turn.sin_cos();
    let mut out = RgbaImage::new(SIDE, SIDE);
    let sample = |x: i64, y: i64| -> [f32; 4] {
        if x < 0 || y < 0 {
            return [0.0; 4];
        }
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return [0.0; 4];
        };
        let w = usize::try_from(SIDE).unwrap_or(0);
        if x >= w {
            return [0.0; 4];
        }
        art.get(y * w + x).copied().unwrap_or([0.0; 4])
    };
    // Only the pixels the artwork can reach in this pose.
    let corners = [
        (content.left, content.top),
        (content.right, content.top),
        (content.left, content.bottom),
        (content.right, content.bottom),
    ]
    .map(|(x, y)| {
        let (fx, fy) = forward(content, pose, x, y);
        (
            centre + (fx - centre) * shrink,
            centre + (fy - centre) * shrink,
        )
    });
    let span = |pick: fn(&(f32, f32)) -> f32| {
        let lo = corners.iter().map(pick).fold(f32::MAX, f32::min);
        let hi = corners.iter().map(pick).fold(f32::MIN, f32::max);
        let clamp = |v: f32| u32::try_from(whole(v.clamp(0.0, side)).max(0)).unwrap_or(0);
        clamp(lo - 2.0)..clamp(hi + 2.0).min(SIDE)
    };
    let (columns, rows) = (span(|c| c.0), span(|c| c.1));
    for oy in rows {
        for ox in columns.clone() {
            // Back through the shrink, the move, the turn and the scale.
            let qx = centre + (f32_of(ox) + 0.5 - centre) / shrink - pose.dx * side - px;
            let qy = centre + (f32_of(oy) + 0.5 - centre) / shrink - pose.dy * side - py;
            let ux = (qx * cos + qy * sin) / pose.sx;
            let uy = (-qx * sin + qy * cos) / pose.sy;
            let (sx, sy) = (px + ux - 0.5, py + uy - 0.5);
            if sx < -1.0 || sy < -1.0 || sx > side || sy > side {
                continue;
            }
            let (fx, fy) = (sx.floor(), sy.floor());
            let (tx, ty) = (sx - fx, sy - fy);
            let (x0, y0) = (whole(fx), whole(fy));
            let corners = [
                (sample(x0, y0), (1.0 - tx) * (1.0 - ty)),
                (sample(x0 + 1, y0), tx * (1.0 - ty)),
                (sample(x0, y0 + 1), (1.0 - tx) * ty),
                (sample(x0 + 1, y0 + 1), tx * ty),
            ];
            let mut acc = [0.0f32; 4];
            for (c, weight) in corners {
                for (a, v) in acc.iter_mut().zip(c) {
                    *a += v * weight;
                }
            }
            let [r, g, b, a] = acc;
            if a <= 0.5 {
                continue;
            }
            let unmul = 255.0 / a;
            out.put_pixel(
                ox,
                oy,
                image::Rgba([byte(r * unmul), byte(g * unmul), byte(b * unmul), byte(a)]),
            );
        }
    }
    out
}

/// A floored coordinate as an integer (always within a few thousand).
#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "floored and within the canvas's few thousand pixels"
)]
fn whole(v: f32) -> i64 {
    v.clamp(-4_096.0, 4_096.0) as i64
}

/// The clip made into the sticker: playback applied, trimmed to what any frame shows, fitted
/// in the square, encoded until it fits.
fn finish(clip: Clip, playback: Playback) -> Made<Animation> {
    let mut frames = clip.frames;
    if frames.len() < 2 {
        return Err(MakeError::Unreadable);
    }
    let speed = playback.speed_percent.clamp(25, 400);
    for f in &mut frames {
        f.1 = clamp_delay(f.1.saturating_mul(100) / speed);
    }
    if playback.boomerang {
        let back: Vec<_> = frames
            .iter()
            .rev()
            .skip(1)
            .take(frames.len().saturating_sub(2))
            .cloned()
            .collect();
        frames.extend(back);
    }
    while frames.len() > MAX_FRAMES {
        frames = decimate(frames, 2);
    }
    let canvases = square_frames(&frames)?;
    let mut timed: Vec<(RgbaImage, u32)> = Vec::with_capacity(canvases.len());
    for (canvas, (_, delay)) in canvases.into_iter().zip(&frames) {
        match timed.last_mut() {
            Some(last) if last.0 == canvas => last.1 = last.1.saturating_add(*delay),
            _ => timed.push((canvas, *delay)),
        }
    }
    if timed.len() < 2 {
        return Err(MakeError::Unreadable);
    }
    encode(&timed)
}

/// Every frame trimmed to the union of what each shows, fitted in the square with a margin.
fn square_frames(frames: &[(RgbaImage, u32)]) -> Made<Vec<RgbaImage>> {
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    let first = frames.first().ok_or(MakeError::Unreadable)?;
    let size = first.0.dimensions();
    for (image, _) in frames {
        if image.dimensions() != size {
            return Err(MakeError::Unreadable);
        }
        if let Some((x, y, w, h)) = content_bounds(image) {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + w);
            bottom = bottom.max(y + h);
        }
    }
    if left >= right || top >= bottom {
        return Err(MakeError::Empty);
    }
    let (w, h) = (right - left, bottom - top);
    let (fw, fh) = fit(w, h, SIDE - 2 * MARGIN);
    let (ox, oy) = (i64::from((SIDE - fw) / 2), i64::from((SIDE - fh) / 2));
    Ok(frames
        .iter()
        .map(|(image, _)| {
            let cropped = imageops::crop_imm(image, left, top, w, h).to_image();
            let scaled = if (fw, fh) == (w, h) {
                cropped
            } else {
                imageops::resize(&cropped, fw, fh, FilterType::CatmullRom)
            };
            let mut canvas = RgbaImage::new(SIDE, SIDE);
            imageops::overlay(&mut canvas, &scaled, ox, oy);
            canvas
        })
        .collect())
}

/// The encodings tried in turn: lossless, then lossy at falling quality and frame rate.
const LADDER: [(Option<u8>, usize); 7] = [
    (None, 1),
    (Some(82), 1),
    (Some(70), 1),
    (Some(70), 2),
    (Some(55), 2),
    (Some(45), 3),
    (Some(35), 4),
];

fn encode(frames: &[(RgbaImage, u32)]) -> Made<Animation> {
    for (quality, every) in LADDER {
        let picked: Vec<(&RgbaImage, u32)> =
            decimate(frames.iter().map(|(i, d)| (i, *d)).collect(), every);
        if picked.len() < 2 {
            continue;
        }
        if let Some(webp) = mux(&picked, quality)? {
            let duration_ms = picked.iter().map(|f| f.1).sum();
            return Ok(Animation {
                webp,
                frames: u32::try_from(picked.len()).map_err(|_| MakeError::TooLarge)?,
                duration_ms,
            });
        }
    }
    Err(MakeError::TooLarge)
}

/// The frame chunks (`ALPH`, `VP8 `, `VP8L`) of one frame encoded as a WebP.
fn frame_chunks(image: &RgbaImage, quality: Option<u8>) -> Made<Vec<u8>> {
    let mut file = Vec::new();
    let mut encoder = WebPEncoder::new(&mut file);
    let mut params = EncoderParams::default();
    if let Some(q) = quality {
        params.use_lossy = true;
        params.lossy_quality = q;
    }
    encoder.set_params(params);
    encoder
        .encode(image.as_raw(), SIDE, SIDE, ColorType::Rgba8)
        .map_err(|_| MakeError::Unreadable)?;
    let mut kept = Vec::new();
    let mut at = 12;
    while let Some(head) = file.get(at..at + 8) {
        let (id, len) = head.split_at(4);
        let len = usize::try_from(u32::from_le_bytes(
            len.try_into().map_err(|_| MakeError::Unreadable)?,
        ))
        .map_err(|_| MakeError::Unreadable)?;
        let end = at + 8 + len + (len & 1);
        let chunk = file.get(at..end).ok_or(MakeError::Unreadable)?;
        if matches!(id, b"ALPH" | b"VP8 " | b"VP8L") {
            kept.extend_from_slice(chunk);
        }
        at = end;
    }
    Ok(kept)
}

fn chunk(out: &mut Vec<u8>, id: [u8; 4], data: &[u8]) -> Made<()> {
    out.extend_from_slice(&id);
    let len = u32::try_from(data.len()).map_err(|_| MakeError::TooLarge)?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
    Ok(())
}

fn u24(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(v.to_le_bytes().get(..3).unwrap_or_default());
}

/// An animated WebP of the frames (each a whole canvas, replacing the last: no blending, no
/// disposal), or `None` as soon as it grows past [`MAX_ANIMATED`].
fn mux(frames: &[(&RgbaImage, u32)], quality: Option<u8>) -> Made<Option<Vec<u8>>> {
    let mut body = Vec::new();
    let mut vp8x = vec![0x10 | 0x02, 0, 0, 0]; // alpha, animation
    u24(&mut vp8x, SIDE - 1);
    u24(&mut vp8x, SIDE - 1);
    chunk(&mut body, *b"VP8X", &vp8x)?;
    chunk(&mut body, *b"ANIM", &[0, 0, 0, 0, 0, 0])?; // clear background, loop forever
    for (image, delay) in frames {
        let mut anmf = Vec::new();
        u24(&mut anmf, 0);
        u24(&mut anmf, 0);
        u24(&mut anmf, SIDE - 1);
        u24(&mut anmf, SIDE - 1);
        u24(&mut anmf, (*delay).min(0x00ff_ffff));
        anmf.push(0b10); // do not blend, do not dispose
        anmf.extend(frame_chunks(image, quality)?);
        chunk(&mut body, *b"ANMF", &anmf)?;
        if body.len() + 12 > MAX_ANIMATED {
            return Ok(None);
        }
    }
    let mut webp = Vec::with_capacity(body.len() + 12);
    webp.extend_from_slice(b"RIFF");
    let len = u32::try_from(body.len() + 4).map_err(|_| MakeError::TooLarge)?;
    webp.extend_from_slice(&len.to_le_bytes());
    webp.extend_from_slice(b"WEBP");
    webp.extend(body);
    Ok(Some(webp))
}

/// What an animated sticker received holds, checked before anything plays it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimationInfo {
    /// Its frames.
    pub frames: u32,
    /// One loop, in milliseconds.
    pub duration_ms: u32,
}

/// Checks a received sticker before a screen plays it: `Ok(None)` for a still WebP, the
/// animation's frames and length for one within the bounds (side at most
/// [`MAX_FRAME_SIDE`], at most 4 × [`MAX_FRAMES`] frames, at most 2 × [`MAX_DURATION_MS`]),
/// so a hostile file never reaches a platform decoder that sets no limits.
///
/// # Errors
/// [`MakeError::Unreadable`] for anything else.
pub fn check(webp: &[u8]) -> Made<Option<AnimationInfo>> {
    if webp.is_empty() || webp.len() > MAX_INPUT {
        return Err(MakeError::Unreadable);
    }
    let decoder = WebPDecoder::new(Cursor::new(webp)).map_err(|_| MakeError::Unreadable)?;
    let (w, h) = decoder.dimensions();
    if !(1..=MAX_FRAME_SIDE).contains(&w) || !(1..=MAX_FRAME_SIDE).contains(&h) {
        return Err(MakeError::Unreadable);
    }
    if !decoder.is_animated() {
        return Ok(None);
    }
    let frames = decoder.num_frames();
    let duration = decoder.loop_duration();
    let most_frames = u32::try_from(MAX_FRAMES * 4).unwrap_or(u32::MAX);
    if frames == 0 || frames > most_frames || duration > u64::from(MAX_DURATION_MS) * 2 {
        return Err(MakeError::Unreadable);
    }
    Ok(Some(AnimationInfo {
        frames,
        duration_ms: u32::try_from(duration).map_err(|_| MakeError::Unreadable)?,
    }))
}

/// The frames of an animated sticker received, as straight RGBA, for screens whose platform
/// cannot play animated WebP (Android 8): decoded in pure Rust within [`check`]'s bounds.
///
/// # Errors
/// [`MakeError::Unreadable`] for anything [`check`] refuses, or a still sticker.
pub fn frames(webp: &[u8]) -> Made<Vec<Frame>> {
    check(webp)?.ok_or(MakeError::Unreadable)?;
    let mut decoder = WebPDecoder::new(Cursor::new(webp)).map_err(|_| MakeError::Unreadable)?;
    decoder.set_memory_limit(usize::try_from(MAX_DECODE_ALLOC).unwrap_or(usize::MAX));
    let (width, height) = decoder.dimensions();
    let alpha = decoder.has_alpha();
    let size = decoder.output_buffer_size().ok_or(MakeError::Unreadable)?;
    let mut buf = vec![0; size];
    let mut out = Vec::new();
    for _ in 0..decoder.num_frames() {
        let delay_ms = decoder
            .read_frame(&mut buf)
            .map_err(|_| MakeError::Unreadable)?;
        let rgba = if alpha {
            buf.clone()
        } else {
            buf.as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| {
                    [p.first(), p.get(1), p.get(2)]
                        .map(|c| c.copied().unwrap_or(0))
                        .into_iter()
                        .chain([255])
                })
                .collect()
        };
        out.push(Frame {
            rgba,
            width,
            height,
            delay_ms: clamp_delay(delay_ms),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::indexing_slicing,
        clippy::many_single_char_names,
        reason = "tests"
    )]
    use super::*;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Rgba};

    /// A cartoon: a disc with an outline moving across a transparent canvas.
    fn disc(w: u32, h: u32, k: u32, n: u32) -> RgbaImage {
        let mut image = RgbaImage::new(w, h);
        let cx = f32_of(w) * (0.25 + 0.5 * f32_of(k) / f32_of(n.max(1)));
        let cy = f32_of(h) / 2.0;
        let r = f32_of(h.min(w)) / 4.0;
        for (x, y, p) in image.enumerate_pixels_mut() {
            let d = ((f32_of(x) - cx).powi(2) + (f32_of(y) - cy).powi(2)).sqrt();
            if d < r - 4.0 {
                *p = Rgba([250, 190, 40, 255]);
            } else if d < r {
                *p = Rgba([30, 30, 30, 255]);
            }
        }
        image
    }

    fn frames(n: u32, w: u32, h: u32, delay_ms: u32) -> Vec<Frame> {
        (0..n)
            .map(|k| Frame {
                rgba: disc(w, h, k, n).into_raw(),
                width: w,
                height: h,
                delay_ms,
            })
            .collect()
    }

    fn info(a: &Animation) -> AnimationInfo {
        check(&a.webp).unwrap().unwrap()
    }

    #[test]
    fn video_frames_become_an_animated_sticker() {
        let a = animate(frames(20, 320, 240, 80), Playback::default()).unwrap();
        assert!(a.webp.len() <= MAX_ANIMATED);
        assert_eq!(info(&a).frames, a.frames);
        assert_eq!(a.frames, 20);
        assert_eq!(a.duration_ms, 1_600);
        let decoded = super::frames(&a.webp).unwrap();
        assert_eq!(decoded.len(), 20);
        assert!(
            decoded
                .iter()
                .all(|f| (f.width, f.height) == (SIDE, SIDE) && f.rgba.len() == 512 * 512 * 4)
        );
        // Trimmed to the union of what moves, with the margin: the disc's path spans the width.
        let first = RgbaImage::from_raw(SIDE, SIDE, decoded[0].rgba.clone()).unwrap();
        let (x, _, _, _) = content_bounds(&first).unwrap();
        assert!((MARGIN..MARGIN + 3).contains(&x));
        assert!(!format!("{a:?}").contains('['));
    }

    #[test]
    fn frames_out_of_bounds_are_refused() {
        let ok = || frames(3, 64, 64, 100);
        assert_eq!(
            animate(Vec::new(), Playback::default()),
            Err(MakeError::Unreadable)
        );
        assert_eq!(
            animate(frames(61, 16, 16, 100), Playback::default()),
            Err(MakeError::Unreadable)
        );
        let mut mixed = ok();
        mixed[1] = frames(1, 32, 64, 100).remove(0);
        assert_eq!(
            animate(mixed, Playback::default()),
            Err(MakeError::Unreadable)
        );
        let mut short = ok();
        short[2].rgba.pop();
        assert_eq!(
            animate(short, Playback::default()),
            Err(MakeError::Unreadable)
        );
        let huge = vec![Frame {
            rgba: vec![0; 4],
            width: MAX_FRAME_SIDE + 1,
            height: 1,
            delay_ms: 100,
        }];
        assert_eq!(
            animate(huge, Playback::default()),
            Err(MakeError::Unreadable)
        );
        let clear: Vec<Frame> = (0..3)
            .map(|_| Frame {
                rgba: vec![0; 64 * 64 * 4],
                width: 64,
                height: 64,
                delay_ms: 100,
            })
            .collect();
        assert_eq!(animate(clear, Playback::default()), Err(MakeError::Empty));
        // One frame, or frames that never change, are no animation.
        assert_eq!(
            animate(frames(1, 64, 64, 100), Playback::default()),
            Err(MakeError::Unreadable)
        );
    }

    #[test]
    fn clips_keep_the_frame_rate_length_and_count_bounded() {
        // 50 fps for 0.6 s: merged to at most 15 a second; 16 ms is raised to the 20 ms floor.
        let fast = animate(frames(30, 96, 96, 20), Playback::default()).unwrap();
        assert!(fast.frames <= 10, "{}", fast.frames);
        assert_eq!(fast.duration_ms, 600);
        assert_eq!(clamp_delay(16), MIN_DELAY_MS);
        assert_eq!(clamp_delay(60_000), MAX_DELAY_MS);
        // Delays of 0 play at 100 ms, as browsers do; huge ones are clamped.
        let zero = animate(frames(4, 64, 64, 0), Playback::default()).unwrap();
        assert_eq!(zero.duration_ms, 400);
        // Longer than ten seconds: its first ten kept.
        let long = animate(frames(30, 64, 64, 900), Playback::default()).unwrap();
        assert_eq!(long.duration_ms, MAX_DURATION_MS);
        assert!(long.frames <= 12);
        // More frames than kept: every other one goes, and the length stays.
        let mut clip = Clip::default();
        for k in 0..200 {
            clip.push(disc(32, 32, k, 200), 70);
        }
        assert!(clip.frames.len() <= MAX_FRAMES);
        assert_eq!(
            clip.frames.iter().map(|f| f.1).sum::<u32>(),
            MAX_DURATION_MS
        );
    }

    #[test]
    fn playback_speed_and_boomerang() {
        let normal = animate(frames(10, 64, 64, 100), Playback::default()).unwrap();
        let fast = animate(
            frames(10, 64, 64, 100),
            Playback {
                speed_percent: 200,
                boomerang: false,
            },
        )
        .unwrap();
        assert_eq!(fast.duration_ms * 2, normal.duration_ms);
        let back = animate(
            frames(10, 64, 64, 100),
            Playback {
                speed_percent: 100,
                boomerang: true,
            },
        )
        .unwrap();
        assert_eq!(back.frames, 18);
        assert_eq!(back.duration_ms, 1_800);
        // Out-of-range speeds are clamped, never zero.
        let slow = animate(
            frames(4, 64, 64, 100),
            Playback {
                speed_percent: 0,
                boomerang: false,
            },
        )
        .unwrap();
        assert_eq!(slow.duration_ms, 1_600);
    }

    #[test]
    fn photographic_clips_fall_back_to_lossy_and_fit() {
        // Noise is the worst case: lossless cannot fit, so the ladder must take over.
        let mut seed = 0x2545_f491_u32;
        let noisy: Vec<Frame> = (0..24)
            .map(|_| {
                let rgba = (0..256 * 256 * 4)
                    .map(|i| {
                        seed ^= seed << 13;
                        seed ^= seed >> 17;
                        seed ^= seed << 5;
                        if i % 4 == 3 {
                            255
                        } else {
                            seed.to_le_bytes()[0]
                        }
                    })
                    .collect();
                Frame {
                    rgba,
                    width: 256,
                    height: 256,
                    delay_ms: 80,
                }
            })
            .collect();
        match animate(noisy, Playback::default()) {
            Ok(a) => {
                assert!(a.webp.len() <= MAX_ANIMATED);
                assert!(a.frames < 24, "lossless noise cannot fit");
            }
            Err(e) => assert_eq!(e, MakeError::TooLarge),
        }
    }

    fn gif(n: u32) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut out);
            encoder
                .encode_frames((0..n).map(|k| {
                    image::Frame::from_parts(
                        disc(120, 90, k, n),
                        0,
                        0,
                        Delay::from_numer_denom_ms(70, 1),
                    )
                }))
                .unwrap();
        }
        out
    }

    #[test]
    fn gifs_and_animated_webp_are_imported() {
        let Imported::Animated(a) = import(&gif(8), Playback::default()).unwrap() else {
            panic!("an animated GIF")
        };
        assert_eq!(a.frames, 8);
        assert_eq!(a.duration_ms, 560);
        // An animated WebP (here, our own) comes back the same.
        let Imported::Animated(again) = import(&a.webp, Playback::default()).unwrap() else {
            panic!("an animated WebP")
        };
        assert_eq!(again.frames, 8);
        // A GIF of one frame, and a still PNG, are still stickers.
        assert!(matches!(
            import(&gif(1), Playback::default()),
            Ok(Imported::Still(_))
        ));
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(
                disc(40, 40, 0, 1).as_raw(),
                40,
                40,
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        assert!(matches!(
            import(&png, Playback::default()),
            Ok(Imported::Still(_))
        ));
        assert_eq!(
            import(b"not a picture", Playback::default()),
            Err(MakeError::Unreadable)
        );
        assert_eq!(import(&[], Playback::default()), Err(MakeError::Unreadable));
    }

    #[test]
    fn every_motion_starts_at_rest_and_stays_inside() {
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(
                disc(200, 160, 0, 1).as_raw(),
                200,
                160,
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        let still = sticker_art::square(&png).unwrap();
        let (x, y, w, h) = content_bounds(&still).unwrap();
        let content = Rect::of(x, y, w, h);
        // Every preset: at rest at t = 0, and, once shrunk to its room, inside at every t.
        for preset in Motion::ALL {
            let (count, _) = preset.timing();
            let rest = preset.pose(0.0);
            assert!(
                rest.dx.abs() + rest.dy.abs() + rest.turn.abs() < 1e-6
                    && (rest.sx - 1.0).abs() < 1e-6
                    && (rest.sy - 1.0).abs() < 1e-6,
                "{preset:?}"
            );
            let poses: Vec<Pose> = (0..count)
                .map(|k| preset.pose(f32_of(k) / f32_of(count)))
                .collect();
            let shrink = poses
                .iter()
                .map(|p| content.room(*p))
                .fold(1.0f32, f32::min);
            assert!(shrink > 0.5, "{preset:?}");
            let centre = f32_of(SIDE) / 2.0;
            for pose in &poses {
                for (cx, cy) in [(content.left, content.top), (content.right, content.bottom)] {
                    let (fx, fy) = forward(content, *pose, cx, cy);
                    let (fx, fy) = (
                        centre + (fx - centre) * shrink,
                        centre + (fy - centre) * shrink,
                    );
                    let edge = f32_of(MARGIN) - 0.01;
                    assert!(fx >= edge && fy >= edge, "{preset:?}");
                    assert!(
                        fx <= f32_of(SIDE) - edge && fy <= f32_of(SIDE) - edge,
                        "{preset:?}"
                    );
                }
            }
        }
        // Two made in full (rendering is the slow part in unoptimised test builds).
        for preset in [Motion::Bounce, Motion::Spin] {
            let a = motion(&png, preset).unwrap();
            let (_, duration) = preset.timing();
            assert!(a.webp.len() <= MAX_ANIMATED, "{preset:?}");
            assert!(a.frames >= 2, "{preset:?}");
            assert!(a.duration_ms.abs_diff(duration) < 40, "{preset:?}");
            let decoded = super::frames(&a.webp).unwrap();
            // Nothing touches the edge in any frame.
            for f in &decoded {
                let image = RgbaImage::from_raw(SIDE, SIDE, f.rgba.clone()).unwrap();
                let (x, y, w, h) = content_bounds(&image).unwrap();
                assert!(x >= MARGIN - 1 && y >= MARGIN - 1, "{preset:?}");
                assert!(
                    x + w <= SIDE - MARGIN + 1 && y + h <= SIDE - MARGIN + 1,
                    "{preset:?}"
                );
            }
            // The first frame is the sticker at rest: the same shape in the same place, give
            // or take the fitting of the whole motion inside the square.
            let first = RgbaImage::from_raw(SIDE, SIDE, decoded[0].rgba.clone()).unwrap();
            let (_, _, w, h) = content_bounds(&first).unwrap();
            let (_, _, sw, sh) = content_bounds(&still).unwrap();
            let ratio = f32_of(w) / f32_of(h);
            let still_ratio = f32_of(sw) / f32_of(sh);
            assert!((ratio - still_ratio).abs() < 0.03, "{preset:?}");
        }
        assert_eq!(motion(b"nope", Motion::Spin), Err(MakeError::Unreadable));
    }

    #[test]
    fn received_animations_are_checked_before_playing() {
        let a = animate(frames(6, 64, 64, 100), Playback::default()).unwrap();
        assert_eq!(
            check(&a.webp),
            Ok(Some(AnimationInfo {
                frames: 6,
                duration_ms: 600
            }))
        );
        let still = sticker_art::normalize(&{
            let mut png = Vec::new();
            image::codecs::png::PngEncoder::new(&mut png)
                .write_image(
                    disc(40, 40, 0, 1).as_raw(),
                    40,
                    40,
                    image::ExtendedColorType::Rgba8,
                )
                .unwrap();
            png
        })
        .unwrap();
        assert_eq!(check(&still.webp), Ok(None));
        assert_eq!(super::frames(&still.webp), Err(MakeError::Unreadable));
        // A canvas larger than any sticker is refused before a frame is read.
        let mut wide = a.webp.clone();
        wide[24..27].copy_from_slice(&[0xff, 0xff, 0x00]);
        assert_eq!(check(&wide), Err(MakeError::Unreadable));
        assert_eq!(check(&[]), Err(MakeError::Unreadable));
    }

    #[test]
    fn corrupted_animations_never_panic() {
        let webp = animate(frames(4, 48, 48, 100), Playback::default())
            .unwrap()
            .webp;
        let gif = gif(4);
        let mut seed = 0x9e37_79b9_u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for source in [&webp, &gif] {
            for _ in 0..150 {
                let mut bytes = source.clone();
                match next() % 3 {
                    0 => {
                        for _ in 0..=(next() % 8) {
                            let at = usize::try_from(next()).unwrap() % bytes.len();
                            bytes[at] = next().to_le_bytes()[0];
                        }
                    }
                    1 => bytes.truncate(usize::try_from(next()).unwrap() % bytes.len()),
                    _ => {
                        let at = usize::try_from(next()).unwrap() % bytes.len().saturating_sub(4);
                        bytes[at..at + 4].copy_from_slice(&0x7fff_ffff_u32.to_le_bytes());
                    }
                }
                let _ = import(&bytes, Playback::default());
                let _ = check(&bytes);
                let _ = super::frames(&bytes);
            }
        }
    }
}
