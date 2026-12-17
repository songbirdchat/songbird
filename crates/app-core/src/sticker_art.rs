//! Turning a picture into a sticker (D-0344).
//!
//! A sticker is made on the device that chose the picture: the screens hand over what their
//! editor drew (a PNG, a WebP or a JPEG), and [`normalize`] decodes it with every size bounded
//! before anything proportional to it is allocated, trims the fully transparent margin, fits
//! what is left in a [`SIDE`] × [`SIDE`] transparent square with a [`MARGIN`] around it and
//! encodes it again as a lossless WebP. Nothing of the original file (metadata, colour
//! profiles, trailing bytes) survives, and what goes into a pack is always the same kind of
//! file.

use std::io::Cursor;

use image::codecs::webp::WebPEncoder;
use image::imageops::{self, FilterType};
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder as _, ImageFormat, ImageReader, Limits, RgbaImage,
};

use crate::{Error, Result};

/// A sticker's side in pixels (WhatsApp's, so packs move between the two easily).
pub const SIDE: u32 = 512;
/// The transparent border kept around the artwork, in pixels, so outlines never touch the edge.
pub const MARGIN: u32 = 8;
/// The largest picture taken, in bytes.
pub const MAX_INPUT: usize = 20 * 1024 * 1024;
/// The widest or tallest picture taken, in pixels.
pub const MAX_INPUT_SIDE: u32 = 8_192;
/// The most memory decoding may take.
const MAX_DECODE_ALLOC: u64 = 512 * 1024 * 1024;
/// The largest sticker made, in bytes (a sticker of no pack has the same bound, D-0323).
pub const MAX_STICKER: usize = crate::inline::MAX_OWN_STICKER;
/// The media type every sticker made here has.
pub const CONTENT_TYPE: &str = "image/webp";
/// An alpha at or below this counts as transparent when trimming (antialiasing dust).
const CLEAR_ALPHA: u8 = 2;

/// A picture made into a sticker.
#[derive(Clone, PartialEq, Eq)]
pub struct Sticker {
    /// A [`SIDE`] × [`SIDE`] lossless WebP.
    pub webp: Vec<u8>,
}

impl std::fmt::Debug for Sticker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sticker")
            .field("bytes", &self.webp.len())
            .finish()
    }
}

/// The formats a picture may arrive in, from its first bytes.
fn format_of(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(ImageFormat::WebP)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else {
        None
    }
}

/// Decodes a PNG, WebP or JPEG with every size bounded first.
pub(crate) fn decode(bytes: &[u8]) -> Result<RgbaImage> {
    if bytes.is_empty() || bytes.len() > MAX_INPUT {
        return Err(Error::Malformed);
    }
    let format = format_of(bytes).ok_or(Error::Malformed)?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_INPUT_SIDE);
    limits.max_image_height = Some(MAX_INPUT_SIDE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    reader.limits(limits);
    // A phone's photo is stored as the sensor saw it, with its turn in EXIF: applied here, as
    // every screen shows it, since the metadata itself is dropped.
    let mut decoder = reader.into_decoder().map_err(|_| Error::Malformed)?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| Error::Malformed)?;
    image.apply_orientation(orientation);
    Ok(image.into_rgba8())
}

/// The smallest rectangle holding every pixel that isn't transparent: (x, y, width, height).
pub(crate) fn content_bounds(image: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, pixel) in image.enumerate_pixels() {
        if pixel.0[3] > CLEAR_ALPHA {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
    }
    (left <= right).then(|| (left, top, right - left + 1, bottom - top + 1))
}

/// The size `(w, h)` scaled to fit in `side` × `side`, keeping its shape (at least 1 × 1).
pub(crate) fn fit(w: u32, h: u32, side: u32) -> (u32, u32) {
    let longest = w.max(h).max(1);
    let scale = |n: u32| {
        let scaled = u64::from(n) * u64::from(side) / u64::from(longest);
        u32::try_from(scaled).unwrap_or(side).clamp(1, side)
    };
    (scale(w), scale(h))
}

/// Makes a picture into a sticker: decoded with bounds, its transparent margin trimmed, fitted
/// in a [`SIDE`] square with a [`MARGIN`], encoded as a lossless WebP.
///
/// # Errors
/// [`Error::Malformed`] for anything but a PNG, WebP or JPEG within the bounds, for a picture
/// with nothing visible in it, or for a sticker larger than [`MAX_STICKER`].
pub fn normalize(picture: &[u8]) -> Result<Sticker> {
    let square = square(picture)?;
    let mut webp = Vec::new();
    WebPEncoder::new_lossless(&mut webp)
        .encode(square.as_raw(), SIDE, SIDE, ExtendedColorType::Rgba8)
        .map_err(|_| Error::Malformed)?;
    if webp.len() > MAX_STICKER {
        return Err(Error::Malformed);
    }
    Ok(Sticker { webp })
}

/// A picture decoded with bounds, its transparent margin trimmed and fitted in a [`SIDE`]
/// square with a [`MARGIN`]: what [`normalize`] encodes, and what motion starts from.
pub(crate) fn square(picture: &[u8]) -> Result<RgbaImage> {
    let image = decode(picture)?;
    let (x, y, w, h) = content_bounds(&image).ok_or(Error::Malformed)?;
    let content = imageops::crop_imm(&image, x, y, w, h).to_image();
    let inner = SIDE - 2 * MARGIN;
    let (fw, fh) = fit(w, h, inner);
    let scaled = if (fw, fh) == (w, h) {
        content
    } else {
        imageops::resize(&content, fw, fh, FilterType::Lanczos3)
    };
    let mut square = RgbaImage::new(SIDE, SIDE);
    let left = i64::from((SIDE - fw) / 2);
    let top = i64::from((SIDE - fh) / 2);
    imageops::overlay(&mut square, &scaled, left, top);
    Ok(square)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]
    use super::*;
    use image::{ImageEncoder, Rgba};

    fn png(image: &RgbaImage) -> Vec<u8> {
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(
                image.as_raw(),
                image.width(),
                image.height(),
                ExtendedColorType::Rgba8,
            )
            .unwrap();
        out
    }

    /// A PNG chunk: length, type and data, CRC.
    fn chunk(kind_and_data: &[u8]) -> Vec<u8> {
        let mut c = 0xffff_ffffu32;
        for b in kind_and_data {
            c ^= u32::from(*b);
            for _ in 0..8 {
                c = if c & 1 == 1 {
                    (c >> 1) ^ 0xedb8_8320
                } else {
                    c >> 1
                };
            }
        }
        let mut out = u32::try_from(kind_and_data.len() - 4)
            .unwrap()
            .to_be_bytes()
            .to_vec();
        out.extend_from_slice(kind_and_data);
        out.extend_from_slice(&(!c).to_be_bytes());
        out
    }

    fn opened(sticker: &Sticker) -> RgbaImage {
        image::load_from_memory_with_format(&sticker.webp, ImageFormat::WebP)
            .unwrap()
            .into_rgba8()
    }

    #[test]
    fn a_picture_becomes_a_square_webp_centred_with_its_margin() {
        // A 100 × 50 red bar in the corner of a 1000 × 1000 transparent picture.
        let mut picture = RgbaImage::new(1000, 1000);
        for x in 0..100 {
            for y in 0..50 {
                picture.put_pixel(x, y, Rgba([255, 0, 0, 255]));
            }
        }
        let sticker = normalize(&png(&picture)).unwrap();
        assert!(sticker.webp.starts_with(b"RIFF"), "a WebP");
        let out = opened(&sticker);
        assert_eq!(out.dimensions(), (SIDE, SIDE));
        // Trimmed and scaled to the inner square: 496 × 248, centred.
        let (x, y, w, h) = content_bounds(&out).unwrap();
        assert_eq!((w, h), (SIDE - 2 * MARGIN, (SIDE - 2 * MARGIN) / 2));
        assert_eq!((x, y), (MARGIN, (SIDE - h) / 2));
        assert_eq!(out.get_pixel(SIDE / 2, SIDE / 2).0, [255, 0, 0, 255]);
        assert_eq!(out.get_pixel(0, 0).0[3], 0, "the corner stays transparent");
    }

    #[test]
    fn small_pictures_are_scaled_up_and_shapes_kept() {
        assert_eq!(fit(10, 40, 496), (124, 496));
        assert_eq!(fit(1, 1, 496), (496, 496));
        assert_eq!(fit(9000, 1, 496), (496, 1));
    }

    #[test]
    fn nothing_of_the_original_file_survives() {
        let mut picture = RgbaImage::new(64, 64);
        for p in picture.pixels_mut() {
            *p = Rgba([0, 128, 255, 255]);
        }
        let mut file = png(&picture);
        // A text chunk can't survive: the output is encoded from pixels alone.
        let at = file.len() - 12; // before IEND
        file.splice(at..at, chunk(b"tEXtComment\0GPS 48.85,2.35"));
        let sticker = normalize(&file).unwrap();
        assert!(
            !sticker.webp.windows(3).any(|w| w == b"GPS"),
            "no metadata is carried over"
        );
    }

    #[test]
    fn what_isnt_a_bounded_picture_is_refused() {
        assert_eq!(normalize(&[]), Err(Error::Malformed));
        assert_eq!(normalize(b"GIF89a....."), Err(Error::Malformed));
        assert_eq!(normalize(b"\x89PNG\r\n\x1a\nbroken"), Err(Error::Malformed));
        // Fully transparent: nothing to make a sticker of.
        assert_eq!(
            normalize(&png(&RgbaImage::new(20, 20))),
            Err(Error::Malformed)
        );
        // Too large before decoding.
        let mut big = b"\x89PNG\r\n\x1a\n".to_vec();
        big.resize(MAX_INPUT + 1, 0);
        assert_eq!(normalize(&big), Err(Error::Malformed));
    }

    #[test]
    fn a_header_claiming_a_huge_picture_is_refused_before_allocating() {
        // A valid PNG header announcing 100,000 × 100,000 pixels.
        let mut ihdr = b"IHDR".to_vec();
        ihdr.extend_from_slice(&100_000u32.to_be_bytes());
        ihdr.extend_from_slice(&100_000u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
        file.extend_from_slice(&chunk(&ihdr));
        assert_eq!(normalize(&file), Err(Error::Malformed));
    }

    /// Corrupted pictures of every format: flipped bytes, cut short, lengths rewritten. Each is
    /// refused or made into a sticker within the bounds, never a panic (the decoder parses
    /// what strangers send, through favorites and "add to my pack").
    #[test]
    fn corrupted_pictures_never_panic() {
        let mut picture = RgbaImage::new(40, 30);
        for (x, y, p) in picture.enumerate_pixels_mut() {
            *p = Rgba([
                u8::try_from(x * 6).unwrap(),
                u8::try_from(y * 8).unwrap(),
                90,
                255,
            ]);
        }
        let as_png = png(&picture);
        let mut as_webp = Vec::new();
        WebPEncoder::new_lossless(&mut as_webp)
            .encode(&picture, 40, 30, ExtendedColorType::Rgba8)
            .unwrap();
        let mut as_jpeg = Vec::new();
        DynamicImage::ImageRgba8(picture.clone())
            .to_rgb8()
            .write_to(&mut Cursor::new(&mut as_jpeg), ImageFormat::Jpeg)
            .unwrap();
        // xorshift: the same cases every run.
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for original in [&as_png, &as_webp, &as_jpeg] {
            assert!(normalize(original).is_ok(), "the untouched picture works");
            let len = u64::try_from(original.len()).unwrap();
            for case in 0..200 {
                let mut bytes = original.clone();
                match case % 3 {
                    0 => {
                        for _ in 0..=(next() % 8) {
                            let at = usize::try_from(next() % len).unwrap();
                            bytes[at] ^= u8::try_from(next() % 255 + 1).unwrap();
                        }
                    }
                    1 => bytes.truncate(usize::try_from(next() % len).unwrap()),
                    _ => {
                        // A big-endian length or dimension somewhere made huge.
                        let at = usize::try_from(next() % (len - 4)).unwrap();
                        bytes[at..at + 4].copy_from_slice(&[0x7f, 0xff, 0xff, 0xff]);
                    }
                }
                if let Ok(s) = normalize(&bytes) {
                    assert!(s.webp.len() <= MAX_STICKER);
                }
            }
        }
    }
}
