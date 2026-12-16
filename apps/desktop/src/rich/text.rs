//! A message's words (MSG-27): `*bold*` and `_italic_` by WhatsApp's rules, `http(s)://` links
//! that open, and `@name` styled. The marks are taken out of what is shown; a link is shown
//! as it was typed, so what is pressed is what opens.

use std::ops::Range;

use gpui_kit::{
    AnyElement, App, FontStyle, FontWeight, HighlightStyle, InteractiveText, Role, SharedString,
    StyledText, UnderlineStyle, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;

use crate::design::{Look, c, h, overlay};

/// What a stretch of the shown text is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mark {
    Bold,
    Italic,
    Link,
    Mention,
}

/// A message's words as they are shown, with what each marked stretch is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Words {
    pub shown: String,
    pub marks: Vec<(Range<usize>, Mark)>,
}

impl Words {
    /// Nothing to style and nothing to press: the words as they were typed.
    #[cfg(test)]
    pub fn plain(&self) -> bool {
        self.marks.is_empty()
    }

    /// The links, in order.
    pub fn links(&self) -> Vec<String> {
        self.marks
            .iter()
            .filter(|(_, mark)| *mark == Mark::Link)
            .map(|(range, _)| self.shown[range.clone()].to_owned())
            .collect()
    }
}

/// The app's own form of a sticker pack link, which reads as a link too (D-0333).
const APP_PACK_LINK: &str = "songbird://pack#";

fn is_edge(ch: Option<char>) -> bool {
    ch.is_none_or(|ch| !ch.is_alphanumeric())
}

/// The end of the link that starts at `from` (it runs to the next blank, less the
/// punctuation a sentence ends with).
fn link_end(text: &str, from: usize) -> usize {
    let rest = &text[from..];
    let stop = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let link = rest[..stop].trim_end_matches([
        '.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '"', '*', '_',
    ]);
    from + link.len()
}

/// Reads the marks in `text`.
pub fn read(text: &str) -> Words {
    let mut out = Words::default();
    let mut i = 0;
    let mut before: Option<char> = None;
    while i < text.len() {
        let rest = &text[i..];
        let Some(ch) = rest.chars().next() else { break };
        let app_link = rest.starts_with(APP_PACK_LINK);
        if is_edge(before)
            && (rest.starts_with("https://") || rest.starts_with("http://") || app_link)
        {
            let end = link_end(text, i);
            let scheme = if app_link {
                APP_PACK_LINK.len()
            } else if rest.starts_with("https://") {
                8
            } else {
                7
            };
            if end > i + scheme {
                let start = out.shown.len();
                out.shown.push_str(&text[i..end]);
                out.marks.push((start..out.shown.len(), Mark::Link));
                before = text[..end].chars().next_back();
                i = end;
                continue;
            }
        }
        if (ch == '*' || ch == '_') && is_edge(before) && before != Some(ch) {
            // An opening mark has a letter after it; its closing one has a letter before it
            // and an edge after it, on the same line.
            let inner = &rest[1..];
            if inner
                .chars()
                .next()
                .is_some_and(|next| !next.is_whitespace() && next != ch)
            {
                let line = inner.find('\n').unwrap_or(inner.len());
                let close = inner[..line].char_indices().find(|(at, m)| {
                    *m == ch
                        && *at > 0
                        && inner[..*at]
                            .chars()
                            .next_back()
                            .is_some_and(|p| !p.is_whitespace())
                        && is_edge(inner[at + 1..].chars().next())
                });
                if let Some((at, _)) = close {
                    let start = out.shown.len();
                    out.shown.push_str(&inner[..at]);
                    let mark = if ch == '*' { Mark::Bold } else { Mark::Italic };
                    out.marks.push((start..out.shown.len(), mark));
                    before = Some(ch);
                    i += 1 + at + 1;
                    continue;
                }
            }
        }
        if ch == '@' && is_edge(before) {
            let name: usize = rest[1..]
                .char_indices()
                .find(|(_, n)| !(n.is_alphanumeric() || *n == '_' || *n == '.'))
                .map_or(rest.len() - 1, |(at, _)| at);
            let name = rest[1..=name].trim_end_matches('.').len();
            if name >= 2 {
                let start = out.shown.len();
                out.shown.push_str(&rest[..=name]);
                out.marks.push((start..out.shown.len(), Mark::Mention));
                before = rest[..=name].chars().next_back();
                i += 1 + name;
                continue;
            }
        }
        out.shown.push(ch);
        before = Some(ch);
        i += ch.len_utf8();
    }
    out
}

/// Opens a link a message carries: a call link joins its call after asking, a sticker pack
/// link opens its sheet; anything else goes to the system's browser.
pub fn open_link(url: &str, window: &mut Window, cx: &mut App) {
    if super::stickers::is_pack_link(url) {
        super::stickers::open_link(url, window, cx);
    } else if url.starts_with("https://songbird.chat/call") {
        crate::calls::open_link(url, window, cx);
    } else if url.starts_with("https://") || url.starts_with("http://") {
        cx.open_url(url);
    }
}

/// The words of a message, `size` points on a `line`-point line in `ink`. Links open on a
/// press; with the keyboard on the text, Enter opens the link (or a menu of them).
pub fn words(text: &str, size: f32, line: f32, ink: dt::Rgba, l: Look) -> AnyElement {
    let words = read(text);
    let links = words.links();
    let link_ink = if ink == l.p.bubble_out_foreground {
        ink
    } else {
        l.p.link
    };
    let highlights: Vec<(Range<usize>, HighlightStyle)> = words
        .marks
        .iter()
        .map(|(range, mark)| {
            let style = match mark {
                Mark::Bold => HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..HighlightStyle::default()
                },
                Mark::Italic => HighlightStyle {
                    font_style: Some(FontStyle::Italic),
                    ..HighlightStyle::default()
                },
                Mark::Link => HighlightStyle {
                    color: Some(h(link_ink)),
                    underline: Some(UnderlineStyle {
                        thickness: px(1.),
                        color: Some(h(link_ink)),
                        wavy: false,
                    }),
                    ..HighlightStyle::default()
                },
                Mark::Mention => HighlightStyle {
                    color: Some(h(if ink == l.p.bubble_out_foreground {
                        ink
                    } else {
                        l.p.mention
                    })),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..HighlightStyle::default()
                },
            };
            (range.clone(), style)
        })
        .collect();
    let ranges: Vec<Range<usize>> = words
        .marks
        .iter()
        .filter(|(_, mark)| *mark == Mark::Link)
        .map(|(range, _)| range.clone())
        .collect();
    let styled = StyledText::new(SharedString::from(words.shown)).with_highlights(highlights);
    let block = div()
        .text_size(px(size))
        .line_height(px(line))
        .text_color(c(ink));
    if links.is_empty() {
        return block.child(styled).into_any_element();
    }
    let pressed = links.clone();
    let pressable =
        InteractiveText::new("words", styled).on_click(ranges, move |index, window, cx| {
            if let Some(url) = pressed.get(index) {
                open_link(url, window, cx);
            }
        });
    let spoken = if links.len() == 1 {
        format!("Open link {}", links[0])
    } else {
        format!("Open one of {} links", links.len())
    };
    block
        .id("links")
        .role(Role::Link)
        .aria_label(SharedString::from(spoken))
        .focusable()
        .tab_stop(true)
        .rounded(px(4.))
        .focus_visible(move |s| s.shadow(crate::design::ring(l)))
        .on_click(move |event, window, cx| {
            // A pointer's press on a link is the text's own; this is the keyboard's.
            if !event.is_keyboard() {
                return;
            }
            if let [only] = links.as_slice() {
                open_link(only, window, cx);
            } else {
                let items = links
                    .iter()
                    .map(|url| {
                        let open = url.clone();
                        overlay::item(url.clone(), move |window, cx| open_link(&open, window, cx))
                    })
                    .collect();
                overlay::menu(event.position(), items, window, cx);
            }
        })
        .child(pressable)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(text: &str) -> Vec<(String, Mark)> {
        let words = read(text);
        words
            .marks
            .iter()
            .map(|(r, m)| (words.shown[r.clone()].to_owned(), m.clone()))
            .collect()
    }

    #[test]
    fn plain_words_stay_as_typed() {
        for text in [
            "hello there",
            "2 * 3 * 4",
            "snake_case_name",
            "a*b*c",
            "* not bold *",
            "email me at a@b.co",
            "_",
            "**",
        ] {
            let words = read(text);
            assert!(words.plain(), "{text}: {:?}", words.marks);
            assert_eq!(words.shown, text);
        }
    }

    #[test]
    fn bold_and_italic_lose_their_marks() {
        let words = read("this is *really* _very_ good");
        assert_eq!(words.shown, "this is really very good");
        assert_eq!(
            marks("this is *really* _very_ good"),
            vec![
                ("really".to_owned(), Mark::Bold),
                ("very".to_owned(), Mark::Italic)
            ]
        );
        assert_eq!(
            marks("*two words*, then"),
            vec![("two words".to_owned(), Mark::Bold)]
        );
        // Not across lines.
        assert!(read("*one\ntwo*").plain());
    }

    #[test]
    fn links_are_found_whole() {
        assert_eq!(
            marks("see https://songbird.chat/a_b_c?x=1."),
            vec![("https://songbird.chat/a_b_c?x=1".to_owned(), Mark::Link)]
        );
        assert_eq!(
            marks("(http://example.org)"),
            vec![("http://example.org".to_owned(), Mark::Link)]
        );
        assert!(read("https://").plain());
        assert!(read("xhttps://example.org").plain());
        assert_eq!(
            read("a https://a.example b https://b.example").links(),
            vec!["https://a.example", "https://b.example"]
        );
    }

    #[test]
    fn mentions_are_marked() {
        assert_eq!(
            marks("hi @mara.rich, and @ion"),
            vec![
                ("@mara.rich".to_owned(), Mark::Mention),
                ("@ion".to_owned(), Mark::Mention)
            ]
        );
        assert!(read("@ alone, @a").plain());
    }

    #[test]
    fn other_scripts_and_emoji_pass_through() {
        let words = read("Bună *ziua* 👋 și _mulțumesc_");
        assert_eq!(words.shown, "Bună ziua 👋 și mulțumesc");
        assert_eq!(words.marks.len(), 2);
    }
}
