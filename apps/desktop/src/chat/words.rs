//! A text message's words as they are drawn: `*bold*` and `_italic_` by WhatsApp's rules,
//! links that open, and mentions in a heavier weight. The markers themselves aren't shown.

use std::ops::Range;

use gpui_kit::{
    AnyElement, FontStyle, FontWeight, HighlightStyle, InteractiveText, SharedString, StyledText,
    UnderlineStyle, prelude::*, px,
};
use songbird_design_tokens as dt;

use crate::design::h;

/// One stretch of a message's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Piece {
    pub(super) text: String,
    pub(super) bold: bool,
    pub(super) italic: bool,
}

/// `text` split at its emphasis: a marker opens at the start of a word, before a non-space,
/// and closes after a non-space that isn't followed by a letter or a digit.
pub(super) fn emphasis(text: &str) -> Vec<Piece> {
    let chars: Vec<char> = text.chars().collect();
    let closing = |open: usize, marker: char| -> Option<usize> {
        let starts_word = open == 0 || chars.get(open - 1).is_some_and(|c| c.is_whitespace());
        let next = *chars.get(open + 1)?;
        if !starts_word || next.is_whitespace() || next == marker {
            return None;
        }
        (open + 2..chars.len()).find(|&j| {
            chars.get(j) == Some(&marker)
                && chars.get(j - 1).is_some_and(|c| !c.is_whitespace())
                && chars.get(j + 1).is_none_or(|c| !c.is_alphanumeric())
        })
    };
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut i = 0;
    while let Some(&ch) = chars.get(i) {
        if matches!(ch, '*' | '_')
            && let Some(j) = closing(i, ch)
        {
            if !plain.is_empty() {
                out.push(Piece {
                    text: std::mem::take(&mut plain),
                    bold: false,
                    italic: false,
                });
            }
            out.push(Piece {
                text: chars.get(i + 1..j).unwrap_or_default().iter().collect(),
                bold: ch == '*',
                italic: ch == '_',
            });
            i = j + 1;
            continue;
        }
        plain.push(ch);
        i += 1;
    }
    if !plain.is_empty() {
        out.push(Piece {
            text: plain,
            bold: false,
            italic: false,
        });
    }
    out
}

/// `text` as it reads, without the emphasis markers.
pub(super) fn plain(text: &str) -> String {
    emphasis(text).into_iter().map(|p| p.text).collect()
}

/// The web addresses in `text`, as byte ranges: `http://`, `https://`, `www.` and the app's
/// own pack links (`songbird://pack#`, D-0328) up to the next space, without the sentence's
/// own punctuation at the end.
pub(super) fn links(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        let start = at;
        at += word.len();
        let bare = word.trim_end();
        let lower = bare.to_ascii_lowercase();
        let is_link = (lower.starts_with("songbird://pack#") && bare.len() > 16)
            || (lower.starts_with("http://") && bare.len() > 10)
            || (lower.starts_with("https://") && bare.len() > 11)
            || (lower.starts_with("www.") && bare.len() > 7 && bare.contains('.'));
        if !is_link {
            continue;
        }
        let trimmed = bare.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '"', '\'']);
        out.push(start..start + trimmed.len());
    }
    out
}

/// The mentions in `text`, as byte ranges: `@` and at least three letters, digits, dots or
/// underscores.
pub(super) fn mentions(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        if ch != '@' {
            continue;
        }
        let (mut end, mut count) = (start + 1, 0);
        while let Some(&(i, next)) = chars.peek() {
            if !(next.is_alphanumeric() || next == '.' || next == '_') {
                break;
            }
            end = i + next.len_utf8();
            count += 1;
            chars.next();
        }
        if count >= 3 {
            out.push(start..end);
        }
    }
    out
}

/// How large a message of only emoji is drawn (D-0332, the core's count, the same in every
/// app): one at about three times text size, two at 2.4 times, three at 1.9 times, each with
/// no bubble round it; four or more, or anything else, at text size (`None`). As (size, line).
pub(super) fn big_emoji(text: &str) -> Option<(f32, f32)> {
    let times = match songbird_session::emoji::only_emoji(text)? {
        1 => 3.,
        2 => 2.4,
        3 => 1.9,
        _ => return None,
    };
    let size = dt::font::BODY_DESKTOP * times;
    Some((size, (size * 1.2).round()))
}

/// The address a link's words open: `www.` gets its scheme.
pub(super) fn address(link: &str) -> String {
    if link.to_ascii_lowercase().starts_with("www.") {
        format!("https://{link}")
    } else {
        link.to_owned()
    }
}

/// A message's words, drawn in `ink` at `size` on a `line` high line. `key` names the element
/// (one per message), so a link remembers which press it is under.
pub(super) fn rich(
    key: SharedString,
    text: &str,
    ink: dt::Rgba,
    size: f32,
    line: f32,
) -> AnyElement {
    let pieces = emphasis(text);
    let mut shown = String::with_capacity(text.len());
    let mut marks: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for piece in &pieces {
        let start = shown.len();
        shown.push_str(&piece.text);
        if piece.bold || piece.italic {
            marks.push((
                start..shown.len(),
                HighlightStyle {
                    font_weight: piece.bold.then_some(FontWeight::BOLD),
                    font_style: piece.italic.then_some(FontStyle::Italic),
                    ..HighlightStyle::default()
                },
            ));
        }
    }
    let links = links(&shown);
    for range in &links {
        marks.push((
            range.clone(),
            HighlightStyle {
                underline: Some(UnderlineStyle {
                    thickness: px(1.),
                    color: Some(h(ink)),
                    wavy: false,
                }),
                ..HighlightStyle::default()
            },
        ));
    }
    for range in mentions(&shown) {
        marks.push((
            range,
            HighlightStyle {
                font_weight: Some(FontWeight::SEMIBOLD),
                ..HighlightStyle::default()
            },
        ));
    }
    let marks = flatten(marks, shown.len());
    let urls: Vec<String> = links
        .iter()
        .filter_map(|r| shown.get(r.clone()).map(address))
        .collect();
    let styled = StyledText::new(SharedString::from(shown)).with_highlights(marks);
    let body = gpui_kit::div()
        .text_size(px(size))
        .line_height(px(line))
        .text_color(h(ink));
    if links.is_empty() {
        body.child(styled).into_any_element()
    } else {
        body.child(
            InteractiveText::new(key, styled).on_click(links, move |index, window, cx| {
                if let Some(url) = urls.get(index) {
                    super::links::open(url, window, cx);
                }
            }),
        )
        .into_any_element()
    }
}

/// Highlights as GPUI takes them: in order and never overlapping. Where two cover the same
/// words (a bold link), the later one's set fields win.
fn flatten(
    marks: Vec<(Range<usize>, HighlightStyle)>,
    len: usize,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut cuts: Vec<usize> = marks.iter().flat_map(|(r, _)| [r.start, r.end]).collect();
    cuts.push(0);
    cuts.push(len);
    cuts.sort_unstable();
    cuts.dedup();
    let mut out = Vec::new();
    for pair in cuts.windows(2) {
        let [start, end] = *pair else { continue };
        let mut style: Option<HighlightStyle> = None;
        for (range, mark) in &marks {
            if range.start <= start && end <= range.end {
                let mut merged = style.unwrap_or_default();
                merged.font_weight = mark.font_weight.or(merged.font_weight);
                merged.font_style = mark.font_style.or(merged.font_style);
                merged.underline = mark.underline.or(merged.underline);
                style = Some(merged);
            }
        }
        if let Some(style) = style {
            out.push((start..end, style));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(text: &str, bold: bool, italic: bool) -> Piece {
        Piece {
            text: text.to_owned(),
            bold,
            italic,
        }
    }

    #[test]
    fn stars_are_bold_and_underscores_italic() {
        assert_eq!(
            emphasis("see *this* and _that_ now"),
            vec![
                piece("see ", false, false),
                piece("this", true, false),
                piece(" and ", false, false),
                piece("that", false, true),
                piece(" now", false, false),
            ]
        );
    }

    #[test]
    fn a_marker_inside_a_word_is_kept() {
        assert_eq!(emphasis("2*3*4"), vec![piece("2*3*4", false, false)]);
        assert_eq!(
            emphasis("snake_case_name"),
            vec![piece("snake_case_name", false, false)]
        );
        assert_eq!(
            emphasis("* not bold *"),
            vec![piece("* not bold *", false, false)]
        );
    }

    #[test]
    fn links_lose_the_sentences_punctuation() {
        let text = "Look at https://songbird.chat/a?b=1, then www.example.org.";
        let found: Vec<&str> = links(text)
            .into_iter()
            .filter_map(|r| text.get(r))
            .collect();
        assert_eq!(
            found,
            vec!["https://songbird.chat/a?b=1", "www.example.org"]
        );
        assert_eq!(address("www.example.org"), "https://www.example.org");
    }

    #[test]
    fn mentions_need_three_letters() {
        let text = "hi @ana.pop and @ab and mail@x";
        let found: Vec<&str> = mentions(text)
            .into_iter()
            .filter_map(|r| text.get(r))
            .collect();
        assert_eq!(found, vec!["@ana.pop"]);
    }

    #[test]
    fn a_few_emoji_alone_are_large() {
        let one = big_emoji("🎉").expect("one emoji is large").0;
        let two = big_emoji("👍🏽❤️").expect("two are large").0;
        let three = big_emoji("👩‍👩‍👧 🇪🇺 🦉").expect("three are large").0;
        assert!(one > two && two > three && three > dt::font::BODY_DESKTOP);
        assert_eq!(big_emoji("🦉🦉🦉🦉"), None);
        assert_eq!(big_emoji("ok 👍"), None);
        assert_eq!(big_emoji("1"), None);
        assert_eq!(big_emoji(""), None);
    }

    #[test]
    fn overlapping_highlights_are_cut_apart() {
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..HighlightStyle::default()
        };
        let italic = HighlightStyle {
            font_style: Some(FontStyle::Italic),
            ..HighlightStyle::default()
        };
        let out = flatten(vec![(0..6, bold), (3..9, italic)], 12);
        let ranges: Vec<Range<usize>> = out.iter().map(|(r, _)| r.clone()).collect();
        assert_eq!(ranges, vec![0..3, 3..6, 6..9]);
    }
}
