//! Pictures from the keyboard (D-0323): a Genmoji or sticker inside the text, and a sticker made
//! on the device sent on its own.
//!
//! A screen hands over its text with U+FFFC (the object replacement character, which every text
//! view puts where an image sits) in each picture's place, and the pictures in that order. Here
//! each place becomes the picture's description in the body, so an app that can't draw it, a
//! notification and search read words, and an [`InlineImage`] says which bytes it covers. The
//! same picture used twice is sent once.

use songbird_content::schema::{InlineImage, Message, Text};
use songbird_content::validate::{
    INLINE_TYPES, MAX_INLINE_FILE, MAX_INLINE_FILES, MAX_INLINE_IMAGES,
};

use crate::attachments::FileMeta;
use crate::{Error, Result};

/// A message's distinct pictures: bytes and what they are.
pub type Files = Vec<(Vec<u8>, FileMeta)>;

/// Where a picture sits in the text the screens send.
pub const PLACEHOLDER: char = '\u{FFFC}';
/// The longest description kept, in bytes (a Genmoji's is a short phrase).
pub const MAX_DESCRIPTION: usize = 128;
/// The largest sticker made on the device (a keyboard's sticker made from a photo).
pub const MAX_OWN_STICKER: usize = 1024 * 1024;
/// A sticker of no pack (D-0323): made on the sender's device, its artwork attached. Its key is
/// all zeros, as it hides nothing.
pub const OWN_PACK_ID: [u8; 16] = [0; 16];
/// What stands for a picture with no description.
const NO_DESCRIPTION: &str = "image";

/// A picture as the screens hand it over.
#[derive(Clone)]
pub struct Picture {
    /// Its bytes: a PNG or WebP.
    pub bytes: Vec<u8>,
    /// Its description (a Genmoji's own words), shown where it can't be drawn.
    pub description: String,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Picture { .. }")
    }
}

/// The media type of a PNG or WebP, from its first bytes; `None` for anything else.
#[must_use]
pub fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

/// A PNG's width and height from its header; `(0, 0)` for anything else.
#[must_use]
pub fn dimensions(bytes: &[u8]) -> (u32, u32) {
    let be = |r: std::ops::Range<usize>| {
        bytes
            .get(r)
            .and_then(|b| <[u8; 4]>::try_from(b).ok())
            .map_or(0, u32::from_be_bytes)
    };
    if image_type(bytes) == Some("image/png") && bytes.get(12..16) == Some(b"IHDR") {
        (be(16..20), be(20..24))
    } else {
        (0, 0)
    }
}

/// A sticker's emoji as it goes into a message (D-0345): trimmed, one line, at most 32 bytes
/// cut on a character.
#[must_use]
pub fn first_emoji(raw: &str) -> String {
    let flat: String = raw.trim().chars().filter(|c| !c.is_control()).collect();
    let mut end = flat.len().min(32);
    while !flat.is_char_boundary(end) {
        end -= 1;
    }
    flat.get(..end).unwrap_or_default().to_owned()
}

/// A description as it goes into the text: one line, trimmed, at most [`MAX_DESCRIPTION`] bytes
/// and never empty.
#[must_use]
pub fn description(raw: &str) -> String {
    let one_line: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| *c != PLACEHOLDER)
        .collect();
    let words = one_line.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut end = words.len().min(MAX_DESCRIPTION);
    while !words.is_char_boundary(end) {
        end -= 1;
    }
    let cut = words.get(..end).unwrap_or_default().trim_end();
    if cut.is_empty() {
        NO_DESCRIPTION.to_owned()
    } else {
        cut.to_owned()
    }
}

/// The message for `text` with `pictures` in its placeholders: the body with each description
/// in place, the places, and the distinct pictures (bytes and what they are), in the order of
/// `Message::inline_files`. With no picture it is a plain text.
///
/// # Errors
/// [`Error::Malformed`] when the placeholders and the pictures don't match one for one, for too
/// many pictures, or for a picture that isn't a PNG or WebP up to [`MAX_INLINE_FILE`] bytes.
pub fn compose(text: &str, pictures: &[Picture]) -> Result<(Message, Files)> {
    let places = text.chars().filter(|c| *c == PLACEHOLDER).count();
    if places != pictures.len() || places > MAX_INLINE_IMAGES {
        return Err(Error::Malformed);
    }
    let mut body = String::with_capacity(text.len());
    let mut images = Vec::with_capacity(places);
    let mut files: Vec<(Vec<u8>, FileMeta)> = Vec::new();
    let mut next = pictures.iter();
    for c in text.chars() {
        if c != PLACEHOLDER {
            body.push(c);
            continue;
        }
        let p = next.next().ok_or(Error::Malformed)?;
        let content_type = image_type(&p.bytes).ok_or(Error::Malformed)?;
        let size = u64::try_from(p.bytes.len()).map_err(|_| Error::Malformed)?;
        if !(1..=MAX_INLINE_FILE).contains(&size) || !INLINE_TYPES.contains(&content_type) {
            return Err(Error::Malformed);
        }
        let file = if let Some(i) = files.iter().position(|(b, _)| *b == p.bytes) {
            i
        } else {
            {
                let (width, height) = dimensions(&p.bytes);
                files.push((
                    p.bytes.clone(),
                    FileMeta {
                        content_type: content_type.to_owned(),
                        width,
                        height,
                        ..FileMeta::default()
                    },
                ));
                files.len() - 1
            }
        };
        if files.len() > MAX_INLINE_FILES {
            return Err(Error::Malformed);
        }
        let words = description(&p.description);
        images.push(InlineImage {
            start: u32::try_from(body.len()).map_err(|_| Error::Malformed)?,
            length: u32::try_from(words.len()).map_err(|_| Error::Malformed)?,
            file: u32::try_from(file).map_err(|_| Error::Malformed)?,
        });
        body.push_str(&words);
    }
    let message = Message {
        text: Some(Text {
            body,
            spans: Vec::new(),
        }),
        inline_images: images,
        ..Message::default()
    };
    Ok((message, files))
}

/// One picture inside a received text, in the body's UTF-8 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Where its description starts.
    pub start: usize,
    /// Its description's length.
    pub len: usize,
    /// Its picture: the message's file number.
    pub file: u32,
}

/// The pictures inside a message's text, for its body as sent (an edit's new words have none).
#[must_use]
pub fn places(images: &[InlineImage]) -> Vec<Place> {
    images
        .iter()
        .filter_map(|i| {
            Some(Place {
                start: usize::try_from(i.start).ok()?,
                len: usize::try_from(i.length).ok()?,
                file: i.file,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]
    use super::*;

    fn png(seed: u8) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x60\0\0\0\x40".to_vec();
        b.extend([seed; 20]);
        b
    }

    fn pic(seed: u8, d: &str) -> Picture {
        Picture {
            bytes: png(seed),
            description: d.into(),
        }
    }

    #[test]
    fn each_place_takes_its_description_and_a_picture_used_twice_goes_once() {
        let text = "hi \u{FFFC} and \u{FFFC}\u{FFFC}!";
        let (m, files) = compose(
            text,
            &[
                pic(1, "cat in sunglasses"),
                pic(2, "  a\ttaco \n"),
                pic(1, "cat"),
            ],
        )
        .unwrap();
        let body = &m.text.as_ref().unwrap().body;
        assert_eq!(body, "hi cat in sunglasses and a tacocat!");
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].1.content_type, "image/png");
        assert_eq!((files[0].1.width, files[0].1.height), (96, 64));
        let got: Vec<_> = places(&m.inline_images)
            .into_iter()
            .map(|p| (&body[p.start..p.start + p.len], p.file))
            .collect();
        assert_eq!(
            got,
            vec![("cat in sunglasses", 0), ("a taco", 1), ("cat", 0)]
        );
        // What goes is what a reader accepts (pointers filled in as an upload would).
        let mut m = m;
        m.inline_files = files
            .iter()
            .map(|(b, meta)| crate::attachments::encrypt(b, meta).unwrap().0)
            .map(|mut p| {
                p.object_id = vec![7; 32];
                p
            })
            .collect();
        let content = songbird_content::schema::Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: vec![1; 16],
            sent_at_ms: 1,
            body: Some(songbird_content::schema::content::Body::Data(
                songbird_content::schema::DataMessage {
                    kind: Some(songbird_content::schema::data_message::Kind::Message(m)),
                    ..Default::default()
                },
            )),
        };
        songbird_content::validate::content(&content).unwrap();
    }

    #[test]
    fn placeholders_and_pictures_must_match() {
        assert!(compose("a \u{FFFC}", &[]).is_err());
        assert!(compose("a", &[pic(1, "x")]).is_err());
        // Not a PNG or WebP, too large, too many distinct, too many places.
        let svg = Picture {
            bytes: b"<svg/>".to_vec(),
            description: "x".into(),
        };
        assert!(compose("\u{FFFC}", &[svg]).is_err());
        let mut big = png(1);
        big.resize(usize::try_from(MAX_INLINE_FILE).unwrap() + 1, 0);
        let big = Picture {
            bytes: big,
            description: "x".into(),
        };
        assert!(compose("\u{FFFC}", &[big]).is_err());
        let distinct: Vec<_> = (0..=u8::try_from(MAX_INLINE_FILES).unwrap())
            .map(|i| pic(i, "x"))
            .collect();
        assert!(compose(&"\u{FFFC}".repeat(distinct.len()), &distinct).is_err());
        let same: Vec<_> = (0..=MAX_INLINE_IMAGES).map(|_| pic(1, "x")).collect();
        assert!(compose(&"\u{FFFC}".repeat(same.len()), &same).is_err());
        // Plain text stays plain.
        let (m, files) = compose("just words", &[]).unwrap();
        assert!(files.is_empty() && m.inline_images.is_empty());
    }

    #[test]
    fn descriptions_are_one_bounded_line_and_never_empty() {
        assert_eq!(description(""), "image");
        assert_eq!(description(" \u{FFFC}\n"), "image");
        assert_eq!(description("two\nlines"), "two lines");
        let long = description(&"é".repeat(100));
        assert!(long.len() <= MAX_DESCRIPTION && long.chars().all(|c| c == 'é'));
    }

    #[test]
    fn only_png_and_webp_are_pictures() {
        assert_eq!(image_type(&png(0)), Some("image/png"));
        assert_eq!(image_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(image_type(b"GIF89a"), None);
        assert_eq!(dimensions(b"RIFF\0\0\0\0WEBPVP8 "), (0, 0));
    }
}
