//! Emoji the apps draw alike (D-0348).
//!
//! - [`animation`]: a message that is one emoji plays it once, from Google's Animated Noto Emoji
//!   (CC BY 4.0). The whole set is inside this crate, so showing one asks no server anything and
//!   nobody learns which emoji arrived. Emoji the set lacks stay still.
//! - [`only_emoji`]: how many emoji a message of nothing else holds, so every app draws 1 to 3
//!   of them large alike.
//!
//! The set is built by `scripts/emoji-motion.py`; its layout is described there. It is read
//! with every bound checked, as if it came from anywhere.

pub mod catalogue;

use std::io::Read as _;
use std::sync::OnceLock;

/// The set, as built.
static PACK: &[u8] = include_bytes!("../data/noto-animated.pack");

/// The largest animation unpacked, in bytes (the set's largest is about 0.7 MiB).
const MOST_JSON: usize = 2 * 1024 * 1024;

/// The most emoji in a message drawn larger than text.
pub const MOST_LARGE: usize = 3;

/// One animation's place in the set.
#[derive(Debug, Clone, Copy)]
struct Entry {
    key: (usize, usize),
    at: usize,
    packed: usize,
    json: usize,
}

/// The set's index, read once.
fn index() -> &'static [Entry] {
    static INDEX: OnceLock<Vec<Entry>> = OnceLock::new();
    INDEX.get_or_init(|| read_index(PACK).unwrap_or_default())
}

/// The index of `pack`, or `None` for one that isn't whole.
fn read_index(pack: &[u8]) -> Option<Vec<Entry>> {
    let mut r = Reader { b: pack, at: 0 };
    if r.take(4)? != b"SBEM" || r.u16()? != 1 {
        return None;
    }
    let count = usize::from(r.u16()?);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let len = usize::from(*r.take(1)?.first()?);
        let start = r.at;
        let key = r.take(len)?;
        if !key.iter().all(|c| c.is_ascii_hexdigit() || *c == b'_') {
            return None;
        }
        let at = usize::try_from(r.u32()?).ok()?;
        let packed = usize::try_from(r.u32()?).ok()?;
        let json = usize::try_from(r.u32()?).ok()?;
        if json > MOST_JSON || at.checked_add(packed)? > pack.len() {
            return None;
        }
        if let Some(last) = out.last().and_then(|e: &Entry| pack.get(e.key.0..e.key.1))
            && last >= key
        {
            return None;
        }
        out.push(Entry {
            key: (start, start + len),
            at,
            packed,
            json,
        });
    }
    Some(out)
}

/// A cursor over the set.
struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let out = self.b.get(self.at..end)?;
        self.at = end;
        Some(out)
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
}

/// `text`'s key in the set: its code points in hex, joined by `_`, without U+FE0F; `None` for
/// empty text or text too long to be one emoji.
fn key_of(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 16 {
        return None;
    }
    let parts: Vec<String> = text
        .chars()
        .filter(|c| *c != '\u{FE0F}')
        .map(|c| format!("{:x}", u32::from(c)))
        .collect();
    Some(parts.join("_"))
}

/// The entry for `text` in `pack`'s index.
fn find<'a>(pack: &[u8], index: &'a [Entry], text: &str) -> Option<&'a Entry> {
    let key = key_of(text)?;
    index
        .binary_search_by(|e| {
            pack.get(e.key.0..e.key.1)
                .unwrap_or_default()
                .cmp(key.as_bytes())
        })
        .ok()
        .and_then(|i| index.get(i))
}

/// Unpacks `e`, checking it is the length the index says.
fn unpack(pack: &[u8], e: &Entry) -> Option<Vec<u8>> {
    let packed = pack.get(e.at..e.at.checked_add(e.packed)?)?;
    let mut out = Vec::with_capacity(e.json);
    flate2::read::DeflateDecoder::new(packed)
        .take(u64::try_from(e.json).ok()? + 1)
        .read_to_end(&mut out)
        .ok()?;
    (out.len() == e.json).then_some(out)
}

/// Whether a message of exactly `text` (one emoji, spaces around it ignored) has an animation.
#[must_use]
pub fn has_animation(text: &str) -> bool {
    find(PACK, index(), text).is_some()
}

/// The animation for a message of exactly `text`, as Lottie JSON: play it once when it
/// arrives or is sent, and again when tapped; at rest, and with Reduce Motion or Low Power,
/// show its first frame (or the emoji itself). `None` when the set has none for it.
#[must_use]
pub fn animation(text: &str) -> Option<Vec<u8>> {
    find(PACK, index(), text).and_then(|e| unpack(PACK, e))
}

/// How many animations the set holds.
#[must_use]
pub fn animations() -> usize {
    index().len()
}

/// The longest emoji looked for, in characters (a family joined by joiners, with tones).
const LONGEST: usize = 12;

/// The emoji in `text`, each whole (joiners, tones and flags kept together), in order; whatever
/// isn't an emoji is left out.
#[must_use]
pub fn emoji_in(text: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(&(start, _)) = chars.get(at) {
        let found = (1..=LONGEST.min(chars.len() - at)).rev().find_map(|n| {
            let end = chars.get(at + n).map_or(text.len(), |(i, _)| *i);
            text.get(start..end)
                .filter(|piece| emojis::get(piece).is_some())
                .map(|piece| (n, piece))
        });
        match found {
            Some((n, piece)) => {
                out.push(piece);
                at += n;
            }
            None => at += 1,
        }
    }
    out
}

/// How many emoji `text` holds when it holds nothing else (spaces aside), or `None`. Draw a
/// message of 1 to [`MOST_LARGE`] of them larger than text: 1 largest, then a step smaller each.
#[must_use]
pub fn only_emoji(text: &str) -> Option<usize> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut count = 0;
    let mut at = 0;
    while let Some(&(start, c)) = chars.get(at) {
        if c.is_whitespace() {
            at += 1;
            continue;
        }
        let n = (1..=LONGEST.min(chars.len() - at)).rev().find(|n| {
            let end = chars.get(at + n).map_or(text.len(), |(i, _)| *i);
            text.get(start..end).and_then(emojis::get).is_some()
        })?;
        count += 1;
        at += n;
    }
    (count > 0).then_some(count)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]
    use super::*;

    #[test]
    fn the_set_is_whole_and_every_animation_unpacks() {
        let index = read_index(PACK).unwrap();
        assert!(index.len() >= 879, "{}", index.len());
        assert_eq!(animations(), index.len());
        for e in &index {
            let json = unpack(PACK, e).unwrap();
            assert_eq!(json.first(), Some(&b'{'));
        }
    }

    #[test]
    fn one_emoji_finds_its_animation_with_or_without_its_variation() {
        let joy = animation("😂").unwrap();
        assert!(joy.starts_with(b"{"));
        assert!(has_animation(" ❤️ "));
        assert!(has_animation("❤"), "the text form of the heart");
        assert!(has_animation("👍🏽"), "a skin tone");
        assert!(!has_animation("😂😂"));
        assert!(!has_animation("hi 😂"));
        assert!(!has_animation(""));
        assert!(!has_animation("a"));
    }

    #[test]
    fn a_damaged_set_is_refused() {
        assert!(read_index(b"SBEM").is_none());
        assert!(read_index(b"XXXX\x01\x00\x00\x00").is_none());
        let mut cut = PACK[..200].to_vec();
        assert!(read_index(&cut).is_none());
        cut = PACK.to_vec();
        cut[4] = 9;
        assert!(read_index(&cut).is_none());
        let index = read_index(PACK).unwrap();
        let mut bad = PACK.to_vec();
        let e = index[0];
        bad[e.at] ^= 0xff;
        bad[e.at + 1] ^= 0xff;
        assert!(unpack(&bad, &e).is_none_or(|j| j != unpack(PACK, &e).unwrap()));
    }

    #[test]
    fn emoji_are_found_whole_among_words() {
        assert_eq!(emoji_in("hi 👍🏽 and ❤️!"), vec!["👍🏽", "❤️"]);
        assert_eq!(emoji_in("👩‍👩‍👧🇪🇺"), vec!["👩‍👩‍👧", "🇪🇺"]);
        assert_eq!(emoji_in("no emoji here"), Vec::<&str>::new());
    }

    #[test]
    fn only_emoji_are_counted() {
        assert_eq!(only_emoji("😂"), Some(1));
        assert_eq!(only_emoji(" 👍🏽 ❤️ "), Some(2));
        assert_eq!(only_emoji("👩‍👩‍👧🇪🇺🎉"), Some(3));
        assert_eq!(only_emoji("🎉🎉🎉🎉"), Some(4));
        assert_eq!(only_emoji("hi 😂"), None);
        assert_eq!(only_emoji(""), None);
        assert_eq!(only_emoji("   "), None);
        assert_eq!(only_emoji("1"), None, "a digit alone isn't an emoji here");
    }
}
