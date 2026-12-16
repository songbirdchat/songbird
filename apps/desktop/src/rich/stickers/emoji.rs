//! A sticker's 1 to 3 emoji, typed into a field (D-0328): the system's emoji panel or the
//! keyboard puts them in, each becomes a chip, and anything that isn't an emoji is dropped.

/// The most emoji a sticker stands for.
pub const MOST: usize = 3;

/// The longest emoji looked for, in characters (a family joined by joiners, with tones).
const LONGEST: usize = 12;

/// The emoji in `text`, in order, each whole (joiners, tones and flags kept together);
/// whatever isn't an emoji is left out.
#[must_use]
pub fn emoji_in(text: &str) -> Vec<String> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let start = chars[at].0;
        // The longest run of characters from here that is one emoji.
        let found = (1..=LONGEST.min(chars.len() - at)).rev().find_map(|n| {
            let end = chars.get(at + n).map_or(text.len(), |(i, _)| *i);
            let piece = &text[start..end];
            emojis::get(piece).map(|_| (n, piece))
        });
        match found {
            Some((n, piece)) => {
                out.push(piece.to_owned());
                at += n;
            }
            None => at += 1,
        }
    }
    out
}

/// `kept` with the emoji of `typed` added after them, at most [`MOST`], none twice.
#[must_use]
pub fn add(kept: &[String], typed: &str) -> Vec<String> {
    let mut out = kept.to_vec();
    for e in emoji_in(typed) {
        if out.len() >= MOST {
            break;
        }
        if !out.contains(&e) {
            out.push(e);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_emoji_are_kept_and_whole() {
        assert_eq!(emoji_in("a🦉 b"), vec!["🦉"]);
        assert_eq!(emoji_in("👍🏽❤️"), vec!["👍🏽", "❤️"]);
        assert_eq!(emoji_in("👩‍👩‍👧"), vec!["👩‍👩‍👧"]);
        assert_eq!(emoji_in("🇪🇺!"), vec!["🇪🇺"]);
        assert!(emoji_in("hello, world").is_empty());
    }

    #[test]
    fn at_most_three_and_none_twice() {
        let kept = vec!["🙂".to_owned()];
        assert_eq!(add(&kept, "🙂🎉"), vec!["🙂", "🎉"]);
        assert_eq!(add(&kept, "🎉🦊🐻🐼"), vec!["🙂", "🎉", "🦊"]);
        assert_eq!(add(&kept, "abc"), vec!["🙂"]);
    }
}
