//! Photo operations run off the UI thread. The desktop shares a regular JPEG so
//! the sticker also appears on clients without an editor. Always start with the
//! original to avoid compounding JPEG artifacts as the sticker moves.
use crate::design::Icon;
use gpui_kit::RenderImage;
use image::{DynamicImage, Frame, ImageFormat, RgbaImage};
use resvg::{tiny_skia, usvg};
use std::sync::Arc;

pub(super) const STAMPS: [(Icon, &str, &str, &str); 5] = [
    (
        Icon::Heart,
        "Heart",
        include_str!("../../../assets/icons/heart.svg"),
        "#de2364",
    ),
    (
        Icon::Sun,
        "Sun",
        include_str!("../../../assets/icons/sun.svg"),
        "#c45c05",
    ),
    (
        Icon::Sparkles,
        "Sparkles",
        include_str!("../../../assets/icons/sparkles.svg"),
        "#683ae2",
    ),
    (
        Icon::Smile,
        "Smile",
        include_str!("../../../assets/icons/smile.svg"),
        "#008b6d",
    ),
    (
        Icon::Zap,
        "Lightning",
        include_str!("../../../assets/icons/zap.svg"),
        "#116dce",
    ),
];

/// Decode the actual JPEG before displaying it or counting it as a view.
pub(super) fn decode(data: &[u8]) -> Option<DynamicImage> {
    // The decoder can return a partial image for a truncated scan. A story
    // must contain the final JPEG marker before it can count as viewed.
    if !data.ends_with(&[0xff, 0xd9]) {
        return None;
    }
    let source = image::ImageReader::with_format(std::io::Cursor::new(data), ImageFormat::Jpeg);
    let (w, h) = source.into_dimensions().ok()?;
    if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
        return None;
    }
    image::load_from_memory_with_format(data, ImageFormat::Jpeg).ok()
}

pub(super) fn texture(data: &[u8]) -> Option<Arc<RenderImage>> {
    let mut pixels = decode(data)?.into_rgba8();
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Framing {
    #[default]
    Fit,
    Portrait,
    Captioned,
}

impl Framing {
    pub(super) fn fill(caption: &str) -> Self {
        if caption.trim().is_empty() {
            Self::Portrait
        } else {
            Self::Captioned
        }
    }

    /// Keep a full-size centre crop, never enlarge a small photo. The caption
    /// leaves 60% of the portrait frame for the picture (9:9.6 = 15:16).
    fn crop(self, img: DynamicImage) -> image::RgbImage {
        let ratio = match self {
            Self::Fit => return img.into_rgb8(),
            Self::Portrait => 9,
            Self::Captioned => 15,
        };
        let (w, h) = (img.width(), img.height());
        let cw = w.min((h * ratio / 16).max(1));
        let ch = h.min((w * 16 / ratio).max(1));
        img.crop_imm((w - cw) / 2, (h - ch) / 2, cw, ch).into_rgb8()
    }
}

pub(super) fn compose(
    source: &[u8],
    framing: Framing,
    stamp: Option<(usize, usize)>,
) -> Option<Vec<u8>> {
    let mut photo = framing.crop(decode(source)?);
    if let Some((index, corner)) = stamp {
        sticker(&mut photo, index, corner)?;
    }
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&photo)
        .ok()?;
    Some(out)
}

fn sticker(photo: &mut image::RgbImage, stamp: usize, corner: usize) -> Option<()> {
    let (_, _, svg, ink) = STAMPS.get(stamp)?;
    let (width, height) = photo.dimensions();
    let edge = width.min(height);
    let side = (edge / 5).max(1);
    let gap = edge / 24;
    let x = if corner.is_multiple_of(2) {
        gap
    } else {
        width - side - gap
    };
    let y = if corner < 2 { gap } else { height - side - gap };
    let art = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="36" height="36">
        <circle cx="18" cy="18" r="18" fill="white"/><g transform="translate(6 6)">{}</g></svg>"#,
        svg.replace("currentColor", ink)
    );
    let tree = usvg::Tree::from_str(&art, &usvg::Options::default()).ok()?;
    let scale = side as f32 / tree.size().width();
    let mut tile = tiny_skia::Pixmap::new(side, side)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut tile.as_mut(),
    );
    // tiny-skia stores premultiplied RGBA. Composite directly onto opaque RGB.
    for (u, v, rgba) in RgbaImage::from_raw(side, side, tile.take())?.enumerate_pixels() {
        let p = photo.get_pixel_mut(x + u, y + v);
        let bg = 255 - u16::from(rgba[3]);
        for (c, a) in p.0.iter_mut().zip(rgba.0) {
            *c = a.saturating_add(((u16::from(*c) * bg + 127) / 255) as u8);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crop_matches_the_preview_across_tall_wide_and_small_images() {
        for (w, h) in [(180, 1600), (1440, 320), (1, 1), (90, 160)] {
            let input = DynamicImage::new_rgb8(w, h);
            assert_eq!(Framing::Fit.crop(input.clone()).dimensions(), (w, h));
            for (text, ratio) in [("", 9), (" ", 9), ("Photo", 15)] {
                let (cw, ch) = Framing::fill(text).crop(input.clone()).dimensions();
                assert!(cw <= w && ch <= h && cw > 0 && ch > 0);
                assert!((cw * 16).abs_diff(ch * ratio) < 16);
            }
        }
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode_image(&image::RgbImage::new(360, 1280))
            .unwrap();
        let cropped = compose(&bytes, Framing::Captioned, Some((1, 1))).unwrap();
        assert_eq!(decode(&cropped).unwrap().to_rgb8().dimensions(), (360, 384));
        assert_eq!(decode(&bytes).unwrap().to_rgb8().dimensions(), (360, 1280));
    }

    #[test]
    fn every_sticker_is_in_the_shared_picture_at_the_chosen_corner() {
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode_image(&image::RgbImage::new(240, 320))
            .unwrap();
        for stamp in 0..STAMPS.len() {
            for corner in 0..4 {
                let data = compose(&bytes, Framing::Fit, Some((stamp, corner))).unwrap();
                let img = decode(&data).unwrap().to_rgb8();
                assert_eq!(img.dimensions(), (240, 320));
                for (i, (x, y)) in [(34, 34), (206, 34), (34, 286), (206, 286)]
                    .into_iter()
                    .enumerate()
                {
                    assert_eq!(img.get_pixel(x, y).0.iter().any(|c| *c > 90), i == corner);
                }
            }
        }
        assert!(texture(&bytes[..bytes.len() / 2]).is_none());
        assert!(compose(&[], Framing::Fit, Some((0, 1))).is_none());
    }
}
