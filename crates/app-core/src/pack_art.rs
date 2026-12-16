//! Art for chat scenes and emoticons made on the device (D-0331).
//!
//! As for stickers ([`crate::sticker_art`]), the picture a screen hands over is decoded with
//! every size bounded and encoded again, so nothing of the original file travels:
//!
//! - [`scene`]: a photo made into a chat's background, at most [`SCENE_LONG`] × [`SCENE_SHORT`]
//!   pixels, opaque, as a lossy WebP of at most [`MAX_SCENE`] bytes;
//! - [`emoticon`]: a picture made into an inline emoticon, trimmed and fitted in an
//!   [`EMOTICON_SIDE`] square, as a lossless WebP of at most [`MAX_EMOTICON`] bytes;
//! - [`shortcode`]: the name an emoticon is typed by, as `:name:`.

use image::imageops::{self, FilterType};
use image::{ExtendedColorType, RgbImage, RgbaImage};
use image_webp::{ColorType, EncoderParams, WebPEncoder};

use crate::sticker_art::{content_bounds, decode, fit};
use crate::{Error, Result};

/// A scene's longer side at most, in pixels (a tall phone's screen).
pub const SCENE_LONG: u32 = 2560;
/// A scene's shorter side at most, in pixels.
pub const SCENE_SHORT: u32 = 1440;
/// A scene's shorter side at least, in pixels: anything smaller would be a blur behind a chat.
pub const MIN_SCENE_SIDE: u32 = 320;
/// The largest scene made, in bytes.
pub const MAX_SCENE: usize = 1024 * 1024;
/// An emoticon's side in pixels (drawn at text size, sharp at 3×).
pub const EMOTICON_SIDE: u32 = 128;
/// The transparent border around an emoticon's artwork, in pixels.
const EMOTICON_MARGIN: u32 = 2;
/// The largest emoticon made, in bytes.
pub const MAX_EMOTICON: usize = 64 * 1024;
/// A shortcode's name: 2 to 30 of `a`–`z`, `0`–`9`, `_`, `-`, `+`.
const NAME: std::ops::RangeInclusive<usize> = 2..=30;
/// The qualities tried for a scene, best first.
const SCENE_QUALITY: [u8; 4] = [82, 70, 58, 46];
/// How many times a scene is made smaller (by a quarter) when no quality fits.
const SCENE_SHRINKS: usize = 4;

/// A photo made into a scene.
#[derive(Clone, PartialEq, Eq)]
pub struct SceneArt {
    /// An opaque lossy WebP.
    pub webp: Vec<u8>,
    /// Pixels.
    pub width: u32,
    /// Pixels.
    pub height: u32,
}

impl std::fmt::Debug for SceneArt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneArt")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

/// The size `(w, h)` scaled down (never up) to fit a long side of [`SCENE_LONG`] and a short
/// side of [`SCENE_SHORT`], keeping its shape.
fn scene_size(w: u32, h: u32) -> (u32, u32) {
    let (long, short) = (w.max(h).max(1), w.min(h).max(1));
    // Scale by the tighter of the two bounds, as a fraction num/den kept in integers.
    let (num, den) =
        if u64::from(SCENE_LONG) * u64::from(short) <= u64::from(SCENE_SHORT) * u64::from(long) {
            (SCENE_LONG, long)
        } else {
            (SCENE_SHORT, short)
        };
    if num >= den {
        return (w, h);
    }
    let scale = |n: u32| {
        u32::try_from(u64::from(n) * u64::from(num) / u64::from(den))
            .unwrap_or(1)
            .max(1)
    };
    (scale(w), scale(h))
}

/// Makes a photo into a chat scene: decoded with bounds and turned upright, scaled down to fit
/// the scene's bounds, made opaque (transparency over white) and encoded as a lossy WebP.
///
/// # Errors
/// [`Error::Malformed`] for anything but a PNG, WebP or JPEG within the bounds, for a picture
/// whose shorter side is under [`MIN_SCENE_SIDE`], or one too detailed to fit [`MAX_SCENE`].
pub fn scene(picture: &[u8]) -> Result<SceneArt> {
    let image = decode(picture)?;
    let (w, h) = image.dimensions();
    if w.min(h) < MIN_SCENE_SIDE {
        return Err(Error::Malformed);
    }
    let (mut sw, mut sh) = scene_size(w, h);
    // Lower quality first, then a smaller picture, until it fits.
    for _ in 0..SCENE_SHRINKS {
        let scaled = imageops::resize(&image, sw, sh, FilterType::Lanczos3);
        let opaque = over_white(&scaled);
        for quality in SCENE_QUALITY {
            let webp = lossy(&opaque, quality)?;
            if webp.len() <= MAX_SCENE {
                return Ok(SceneArt {
                    webp,
                    width: sw,
                    height: sh,
                });
            }
        }
        (sw, sh) = (sw * 3 / 4, sh * 3 / 4);
        if sw.min(sh) < MIN_SCENE_SIDE {
            break;
        }
    }
    Err(Error::Malformed)
}

/// `image` as a lossy WebP at `quality`.
fn lossy(image: &RgbImage, quality: u8) -> Result<Vec<u8>> {
    let mut webp = Vec::new();
    let mut encoder = WebPEncoder::new(&mut webp);
    let mut params = EncoderParams::default();
    params.use_lossy = true;
    params.lossy_quality = quality;
    encoder.set_params(params);
    encoder
        .encode(
            image.as_raw(),
            image.width(),
            image.height(),
            ColorType::Rgb8,
        )
        .map_err(|_| Error::Malformed)?;
    Ok(webp)
}

/// The image with any transparency laid over white.
fn over_white(image: &RgbaImage) -> RgbImage {
    let mut out = RgbImage::new(image.width(), image.height());
    for (o, p) in out.pixels_mut().zip(image.pixels()) {
        let [red, green, blue, alpha] = p.0;
        let blend = |channel: u8| {
            let mixed = u32::from(channel) * u32::from(alpha) + 255 * (255 - u32::from(alpha));
            u8::try_from((mixed + 127) / 255).unwrap_or(u8::MAX)
        };
        o.0 = [blend(red), blend(green), blend(blue)];
    }
    out
}

/// Makes a picture into an emoticon: decoded with bounds, its transparent margin trimmed,
/// fitted in an [`EMOTICON_SIDE`] square, encoded as a lossless WebP.
///
/// # Errors
/// [`Error::Malformed`] for anything but a PNG, WebP or JPEG within the bounds, nothing
/// visible, or an emoticon larger than [`MAX_EMOTICON`].
pub fn emoticon(picture: &[u8]) -> Result<Vec<u8>> {
    let image = decode(picture)?;
    let (x, y, w, h) = content_bounds(&image).ok_or(Error::Malformed)?;
    let content = imageops::crop_imm(&image, x, y, w, h).to_image();
    let inner = EMOTICON_SIDE - 2 * EMOTICON_MARGIN;
    let (fw, fh) = fit(w, h, inner);
    let scaled = imageops::resize(&content, fw, fh, FilterType::Lanczos3);
    let mut square = RgbaImage::new(EMOTICON_SIDE, EMOTICON_SIDE);
    let left = i64::from((EMOTICON_SIDE - fw) / 2);
    let top = i64::from((EMOTICON_SIDE - fh) / 2);
    imageops::overlay(&mut square, &scaled, left, top);
    let mut webp = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut webp)
        .encode(
            square.as_raw(),
            EMOTICON_SIDE,
            EMOTICON_SIDE,
            ExtendedColorType::Rgba8,
        )
        .map_err(|_| Error::Malformed)?;
    if webp.len() > MAX_EMOTICON {
        return Err(Error::Malformed);
    }
    Ok(webp)
}

/// A shortcode as kept: `raw` with its colons and spaces taken off and lower-cased, as
/// `:name:`, or `None` unless the name is 2 to 30 of `a`–`z`, `0`–`9`, `_`, `-`, `+`.
#[must_use]
pub fn shortcode(raw: &str) -> Option<String> {
    let name = raw.trim().trim_matches(':').to_lowercase();
    let ok = NAME.contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-+".contains(&b));
    ok.then(|| format!(":{name}:"))
}

/// A PNG's or WebP's width and height from its header, without decoding it; `None` for
/// anything else or a header that can't be read.
#[must_use]
pub fn picture_size(bytes: &[u8]) -> Option<(u32, u32)> {
    crate::inline::image_type(bytes)?;
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]

    use image::{ImageEncoder as _, Rgba};

    use super::*;

    fn png(w: u32, h: u32, fill: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut image = RgbaImage::new(w, h);
        for (x, y, p) in image.enumerate_pixels_mut() {
            *p = Rgba(fill(x, y));
        }
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(image.as_raw(), w, h, ExtendedColorType::Rgba8)
            .unwrap();
        out
    }

    fn noise(x: u32, y: u32) -> [u8; 4] {
        let v = x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503);
        let b = v.to_le_bytes();
        [b[0], b[1], b[2], 255]
    }

    #[test]
    fn a_photo_becomes_a_scene_within_bounds() {
        let tall = scene(&png(1600, 3200, |x, y| {
            [
                (x % 251).to_le_bytes()[0],
                (y % 241).to_le_bytes()[0],
                90,
                255,
            ]
        }))
        .unwrap();
        assert_eq!((tall.width, tall.height), (1280, 2560));
        assert!(tall.webp.starts_with(b"RIFF") && tall.webp.len() <= MAX_SCENE);
        let wide = scene(&png(3000, 1000, |_, _| [10, 20, 30, 128])).unwrap();
        assert_eq!((wide.width, wide.height), (2560, 853));
        // Small ones aren't scaled up; too small ones are refused.
        let small = scene(&png(400, 700, |_, _| [1, 2, 3, 255])).unwrap();
        assert_eq!((small.width, small.height), (400, 700));
        assert!(scene(&png(300, 900, |_, _| [1, 2, 3, 255])).is_err());
        // Noise at the largest size still fits, smaller and at a lower quality.
        let busy = scene(&png(1440, 2560, noise)).unwrap();
        assert!(busy.webp.len() <= MAX_SCENE);
        assert!(scene(b"not a picture").is_err());
    }

    #[test]
    fn transparency_lies_over_white() {
        let image = RgbaImage::from_pixel(1, 1, Rgba([0, 0, 0, 0]));
        assert_eq!(over_white(&image).get_pixel(0, 0).0, [255, 255, 255]);
        let image = RgbaImage::from_pixel(1, 1, Rgba([10, 20, 30, 255]));
        assert_eq!(over_white(&image).get_pixel(0, 0).0, [10, 20, 30]);
    }

    #[test]
    fn a_picture_becomes_an_emoticon() {
        let art = emoticon(&png(600, 300, |x, _| {
            if x < 300 { [200, 40, 40, 255] } else { [0; 4] }
        }))
        .unwrap();
        assert!(art.len() <= MAX_EMOTICON);
        let decoded = image::load_from_memory(&art).unwrap().into_rgba8();
        assert_eq!(decoded.dimensions(), (EMOTICON_SIDE, EMOTICON_SIDE));
        // Trimmed: the red half fills the square's width less its margin.
        assert_eq!(decoded.get_pixel(EMOTICON_MARGIN, 64).0[3], 255);
        assert!(
            emoticon(&png(50, 50, |_, _| [0; 4])).is_err(),
            "nothing visible"
        );
    }

    #[test]
    fn a_pictures_size_is_read_from_its_header() {
        let e = emoticon(&png(300, 200, |_, _| [9, 9, 9, 255])).unwrap();
        assert_eq!(picture_size(&e), Some((EMOTICON_SIDE, EMOTICON_SIDE)));
        assert_eq!(picture_size(b"not a picture"), None);
    }

    #[test]
    fn shortcodes_are_kept_plain() {
        assert_eq!(shortcode("PartyParrot").as_deref(), Some(":partyparrot:"));
        assert_eq!(shortcode(" :thumbs_up: ").as_deref(), Some(":thumbs_up:"));
        assert_eq!(shortcode(":+1:").as_deref(), Some(":+1:"));
        for bad in [
            "",
            "a",
            ":é:",
            "two words",
            &"x".repeat(31),
            ":a:b:",
            "<script>",
        ] {
            assert_eq!(shortcode(bad), None, "{bad}");
        }
    }
}
