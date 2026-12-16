//! Pictures before they go to the core: a profile or group photo made small, a photo's size
//! and blurhash. The core strips a photo's metadata itself; what it asks of the app is the
//! pixels' facts (`OutgoingFile`) and, for avatars, a JPEG of at most 640 pixels a side.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};
use songbird_session::blurhash_of_pixels;

/// The longest side of a profile or group photo.
pub const AVATAR_SIDE: u32 = 640;

/// What the core wants to know about a photo it sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// Its blurhash, shown until the photo arrives.
    pub blurhash: String,
}

/// Decodes a picture (JPEG, PNG, GIF's first frame, WebP); `None` when it isn't one.
#[must_use]
pub fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    image::load_from_memory(bytes).ok()
}

/// A profile or group photo from any picture: cropped to its centre square, at most
/// [`AVATAR_SIDE`] a side, as a JPEG.
#[must_use]
pub fn avatar_jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    let picture = decode(bytes)?;
    let side = picture.width().min(picture.height());
    if side == 0 {
        return None;
    }
    let square = picture.crop_imm(
        (picture.width() - side) / 2,
        (picture.height() - side) / 2,
        side,
        side,
    );
    let small = if side > AVATAR_SIDE {
        square.resize_exact(AVATAR_SIDE, AVATAR_SIDE, FilterType::Lanczos3)
    } else {
        square
    };
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(small.to_rgb8())
        .write_to(&mut out, ImageFormat::Jpeg)
        .ok()?;
    Some(out.into_inner())
}

/// A photo's size and blurhash.
#[must_use]
pub fn facts(bytes: &[u8]) -> Option<Facts> {
    let picture = decode(bytes)?;
    let thumb = picture.thumbnail(32, 32).to_rgb8();
    Some(Facts {
        width: picture.width(),
        height: picture.height(),
        blurhash: blurhash_of_pixels(thumb.as_raw(), thumb.width(), thumb.height()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let picture = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 120])
        });
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(picture)
            .write_to(&mut out, ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn an_avatar_is_a_small_square_jpeg() {
        let jpeg = avatar_jpeg(&png(1600, 900)).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
        let back = decode(&jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (AVATAR_SIDE, AVATAR_SIDE));
        let kept = decode(&avatar_jpeg(&png(200, 300)).unwrap()).unwrap();
        assert_eq!((kept.width(), kept.height()), (200, 200));
        assert!(avatar_jpeg(b"not a picture").is_none());
    }

    #[test]
    fn a_photo_has_its_size_and_a_blurhash() {
        let facts = facts(&png(320, 200)).unwrap();
        assert_eq!((facts.width, facts.height), (320, 200));
        assert!(!facts.blurhash.is_empty());
    }
}
