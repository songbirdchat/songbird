//! The maker's pixels: masks from a lasso, a square, a circle or a magic wand; the cut-out
//! fitted on a sticker's canvas; its outline. Plain loops over RGBA, run off the main thread.

use super::text::{self, Layer, Rgb, Thickness};

/// A sticker's side.
pub const SIDE: u32 = 512;
/// The room left round a cut-out, for its outline.
const MARGIN: u32 = 28;
/// How alike a colour must be to join a magic-wand region (0–441, RGB distance).
const WAND_TOLERANCE: f32 = 48.;

/// A 0–1 value as a byte.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0–255 first"
)]
#[must_use]
pub fn byte(v: f32) -> u8 {
    (v.clamp(0., 1.) * 255.).round() as u8
}

/// A picture, straight RGBA.
#[derive(Clone)]
pub struct Picture {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picture")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

/// A box on the picture, in its units (0–1 of each side).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The shape a box cuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Square,
    Circle,
}

/// The mask of `shape` in `area` on a `width × height` picture, its edge smoothed.
#[must_use]
pub fn shape_mask(area: Area, shape: Shape, width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    #[expect(clippy::cast_precision_loss, reason = "a picture's side")]
    let (fw, fh) = (width as f32, height as f32);
    let (x0, y0) = (area.x * fw, area.y * fh);
    let (bw, bh) = (area.w * fw, area.h * fh);
    let (cx, cy) = (x0 + bw / 2., y0 + bh / 2.);
    let r = bw.min(bh) / 2.;
    let mut mask = vec![0_u8; w * h];
    for y in 0..h {
        #[expect(clippy::cast_precision_loss, reason = "a pixel's place")]
        let py = y as f32 + 0.5;
        for x in 0..w {
            #[expect(clippy::cast_precision_loss, reason = "a pixel's place")]
            let px = x as f32 + 0.5;
            let inside = match shape {
                Shape::Square => {
                    let dx = (px - x0).min(x0 + bw - px);
                    let dy = (py - y0).min(y0 + bh - py);
                    dx.min(dy) + 0.5
                }
                Shape::Circle => r - ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() + 0.5,
            };
            mask[y * w + x] = byte(inside);
        }
    }
    mask
}

/// The mask inside a closed lasso of `points` (picture units, 0–1), by the even-odd rule.
#[must_use]
pub fn lasso_mask(points: &[(f32, f32)], width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut mask = vec![0_u8; w * h];
    if points.len() < 3 {
        return mask;
    }
    #[expect(clippy::cast_precision_loss, reason = "a picture's side")]
    let pts: Vec<(f32, f32)> = points
        .iter()
        .map(|(x, y)| (x * width as f32, y * height as f32))
        .collect();
    let mut crossings = Vec::new();
    for y in 0..h {
        #[expect(clippy::cast_precision_loss, reason = "a pixel's place")]
        let py = y as f32 + 0.5;
        crossings.clear();
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            if (a.1 <= py) != (b.1 <= py) {
                crossings.push(a.0 + (py - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
        }
        crossings.sort_by(f32::total_cmp);
        for pair in crossings.as_chunks::<2>().0 {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped to the row first"
            )]
            let (from, to) = (
                pair[0].round().clamp(0., w as f32) as usize,
                pair[1].round().clamp(0., w as f32) as usize,
            );
            mask[y * w + from..y * w + to].fill(255);
        }
    }
    mask
}

/// The region a magic wand takes from pixel (`x`, `y`): the connected pixels of a colour like
/// it.
#[must_use]
pub fn wand_mask(picture: &Picture, x: u32, y: u32) -> Vec<u8> {
    let (w, h) = (picture.width as usize, picture.height as usize);
    let mut mask = vec![0_u8; w * h];
    let (x, y) = (x as usize, y as usize);
    if x >= w || y >= h {
        return mask;
    }
    let colour = |i: usize| {
        let p = &picture.rgba[i * 4..i * 4 + 3];
        [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])]
    };
    let seed = colour(y * w + x);
    let mut stack = vec![y * w + x];
    mask[y * w + x] = 255;
    while let Some(i) = stack.pop() {
        let (px, py) = (i % w, i / w);
        let near = [
            (px > 0).then(|| i - 1),
            (px + 1 < w).then(|| i + 1),
            (py > 0).then(|| i - w),
            (py + 1 < h).then(|| i + w),
        ];
        for j in near.into_iter().flatten() {
            if mask[j] == 0 {
                let c = colour(j);
                let d = ((c[0] - seed[0]).powi(2)
                    + (c[1] - seed[1]).powi(2)
                    + (c[2] - seed[2]).powi(2))
                .sqrt();
                if d <= WAND_TOLERANCE {
                    mask[j] = 255;
                    stack.push(j);
                }
            }
        }
    }
    mask
}

/// The union of `masks`.
#[must_use]
pub fn union<'a>(masks: impl Iterator<Item = &'a Vec<u8>>, len: usize) -> Vec<u8> {
    let mut out = vec![0_u8; len];
    for m in masks {
        for (o, v) in out.iter_mut().zip(m) {
            *o = (*o).max(*v);
        }
    }
    out
}

/// What the cut step shows over the picture: outside the selection darkened, its edge in
/// `glow`.
#[must_use]
pub fn selection_overlay(mask: &[u8], width: u32, height: u32, glow: Rgb) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut out = vec![0_u8; w * h * 4];
    let any = mask.iter().any(|v| *v >= 128);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let on = mask[i] >= 128;
            let edge = on
                && [(-3_isize, 0_isize), (3, 0), (0, -3), (0, 3)]
                    .iter()
                    .any(|(dx, dy)| {
                        let (nx, ny) = (x.checked_add_signed(*dx), y.checked_add_signed(*dy));
                        match (nx, ny) {
                            (Some(nx), Some(ny)) if nx < w && ny < h => mask[ny * w + nx] < 128,
                            _ => true,
                        }
                    });
            let p = &mut out[i * 4..i * 4 + 4];
            if edge {
                p.copy_from_slice(&[glow.0[0], glow.0[1], glow.0[2], 235]);
            } else if any && !on {
                p.copy_from_slice(&[0, 0, 0, 150]);
            }
        }
    }
    out
}

/// The picture where `mask` keeps it, fitted on a sticker's canvas with room for an outline;
/// `None` when the mask keeps nothing.
#[must_use]
pub fn cut_out(picture: &Picture, mask: &[u8]) -> Option<Picture> {
    let (w, h) = (picture.width as usize, picture.height as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if mask[i] > 8 && picture.rgba[i * 4 + 3] > 8 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (bw, bh) = (x1 - x0, y1 - y0);
    let room = (SIDE - 2 * MARGIN) as usize;
    #[expect(clippy::cast_precision_loss, reason = "pictures' sides")]
    let scale = room as f32 / bw.max(bh) as f32;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "sides within the canvas"
    )]
    let (tw, th) = (
        ((bw as f32 * scale).round() as usize).max(1),
        ((bh as f32 * scale).round() as usize).max(1),
    );
    // The kept box, its outside cleared, then scaled.
    let mut kept = image::RgbaImage::new(u32::try_from(bw).ok()?, u32::try_from(bh).ok()?);
    for y in 0..bh {
        for x in 0..bw {
            let i = (y0 + y) * w + x0 + x;
            let s = &picture.rgba[i * 4..i * 4 + 4];
            let a = u16::from(s[3]) * u16::from(mask[i]) / 255;
            kept.put_pixel(
                u32::try_from(x).ok()?,
                u32::try_from(y).ok()?,
                image::Rgba([s[0], s[1], s[2], u8::try_from(a).unwrap_or(u8::MAX)]),
            );
        }
    }
    let scaled = image::imageops::resize(
        &kept,
        u32::try_from(tw).ok()?,
        u32::try_from(th).ok()?,
        image::imageops::FilterType::Lanczos3,
    );
    let mut canvas = image::RgbaImage::new(SIDE, SIDE);
    let (ox, oy) = (
        i64::from(SIDE - u32::try_from(tw).ok()?) / 2,
        i64::from(SIDE - u32::try_from(th).ok()?) / 2,
    );
    image::imageops::overlay(&mut canvas, &scaled, ox, oy);
    Some(Picture {
        rgba: canvas.into_raw(),
        width: SIDE,
        height: SIDE,
    })
}

/// How far each pixel is from the solid part of `alpha` (two-pass chamfer distance, in
/// pixels).
fn distances(alpha: &[u8], w: usize, h: usize) -> Vec<f32> {
    const FAR: f32 = 1e6;
    const STRAIGHT: f32 = 1.;
    const DIAGONAL: f32 = std::f32::consts::SQRT_2;
    let mut d: Vec<f32> = alpha
        .iter()
        .map(|a| if *a >= 128 { 0. } else { FAR })
        .collect();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let mut v = d[i];
            if x > 0 {
                v = v.min(d[i - 1] + STRAIGHT);
            }
            if y > 0 {
                v = v.min(d[i - w] + STRAIGHT);
                if x > 0 {
                    v = v.min(d[i - w - 1] + DIAGONAL);
                }
                if x + 1 < w {
                    v = v.min(d[i - w + 1] + DIAGONAL);
                }
            }
            d[i] = v;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let mut v = d[i];
            if x + 1 < w {
                v = v.min(d[i + 1] + STRAIGHT);
            }
            if y + 1 < h {
                v = v.min(d[i + w] + STRAIGHT);
                if x + 1 < w {
                    v = v.min(d[i + w + 1] + DIAGONAL);
                }
                if x > 0 {
                    v = v.min(d[i + w - 1] + DIAGONAL);
                }
            }
            d[i] = v;
        }
    }
    d
}

/// The outline round a cut-out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outline {
    pub colour: Rgb,
    pub thickness: Thickness,
}

impl Outline {
    /// Its width on a sticker's canvas, in pixels.
    const fn width(self) -> f32 {
        match self.thickness {
            Thickness::Thin => 6.,
            Thickness::Medium => 12.,
            Thickness::Thick => 20.,
        }
    }
}

/// `frame` (straight RGBA, `width × height`) with `outline` round what it shows and `layers`
/// over it: what a sticker is made of, the same for every frame.
#[must_use]
pub fn finish(
    frame: &[u8],
    width: u32,
    height: u32,
    outline: Option<Outline>,
    layers: &[Layer],
) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut out = match outline {
        Some(o) => {
            let alpha: Vec<u8> = frame.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
            let d = distances(&alpha, w, h);
            #[expect(clippy::cast_precision_loss, reason = "a sticker's side")]
            let r = o.width() * width as f32 / SIDE as f32;
            let mut under = vec![0_u8; w * h * 4];
            for (i, p) in under.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let a = byte(r + 0.5 - d[i]);
                if a > 0 {
                    *p = [o.colour.0[0], o.colour.0[1], o.colour.0[2], a];
                }
            }
            text::lay_over(&mut under, frame);
            under
        }
        None => frame.to_vec(),
    };
    if layers.iter().any(|l| !l.text.trim().is_empty())
        && let Some(words) = text::draw(layers, width, height)
    {
        text::lay_over(&mut out, &words);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(side: u32) -> Picture {
        Picture {
            rgba: vec![200; (side * side * 4) as usize],
            width: side,
            height: side,
        }
    }

    #[test]
    fn shapes_and_lassos_keep_what_is_inside() {
        let area = Area {
            x: 0.25,
            y: 0.25,
            w: 0.5,
            h: 0.5,
        };
        let square = shape_mask(area, Shape::Square, 40, 40);
        assert_eq!(square[20 * 40 + 20], 255);
        assert_eq!(square[2 * 40 + 2], 0);
        let circle = shape_mask(area, Shape::Circle, 40, 40);
        assert_eq!(circle[11 * 40 + 11], 0, "a circle leaves the box's corners");
        let lasso = lasso_mask(&[(0.1, 0.1), (0.9, 0.1), (0.9, 0.9), (0.1, 0.9)], 40, 40);
        assert_eq!(lasso[20 * 40 + 20], 255);
        assert_eq!(lasso[0], 0);
    }

    #[test]
    fn a_wand_takes_the_connected_colour() {
        let mut p = picture(10);
        for y in 0..10 {
            let i = (y * 10 + 5) * 4;
            p.rgba[i..i + 3].copy_from_slice(&[0, 0, 0]);
        }
        let m = wand_mask(&p, 1, 1);
        assert_eq!(m[3], 255);
        assert_eq!(m[5], 0, "the dark line stops it");
        assert_eq!(m[8], 0, "what is past the line isn't connected");
    }

    #[test]
    fn a_cut_out_fits_the_canvas_and_gets_an_outline() {
        let p = picture(64);
        let mask = shape_mask(
            Area {
                x: 0.,
                y: 0.,
                w: 0.5,
                h: 1.,
            },
            Shape::Square,
            64,
            64,
        );
        let cut = cut_out(&p, &mask).expect("something is kept");
        assert_eq!((cut.width, cut.height), (SIDE, SIDE));
        assert!(cut_out(&p, &vec![0; 64 * 64]).is_none());
        let done = finish(
            &cut.rgba,
            SIDE,
            SIDE,
            Some(Outline {
                colour: Rgb::WHITE,
                thickness: Thickness::Medium,
            }),
            &[],
        );
        let solid = |rgba: &[u8]| rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
        assert!(solid(&done) > solid(&cut.rgba));
    }
}
