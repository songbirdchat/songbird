//! Typed emoticons become emoji on the desktop (D-0331): `:)` turns into 🙂 when the next space
//! or punctuation is typed, as WhatsApp for Windows and Slack do. Never inside a word, a code
//! span, a code block or a link; Backspace right after brings the typed text back. Phones leave
//! this to the system keyboard. Preferences → Chats → "Replace text with emoji" turns it off.

/// What is typed, and the emoji it becomes.
const SMILEYS: [(&str, &str); 30] = [
    (":-)", "🙂"),
    (":)", "🙂"),
    (";-)", "😉"),
    (";)", "😉"),
    (":-D", "😃"),
    (":D", "😃"),
    (":-(", "🙁"),
    (":(", "🙁"),
    (":-P", "😛"),
    (":P", "😛"),
    (":-p", "😛"),
    (":p", "😛"),
    (":-O", "😮"),
    (":O", "😮"),
    (":-o", "😮"),
    (":o", "😮"),
    (":-*", "😘"),
    (":*", "😘"),
    (":'(", "😢"),
    ("<3", "❤️"),
    ("</3", "💔"),
    (":-|", "😐"),
    (":|", "😐"),
    (":/", "😕"),
    (":-/", "😕"),
    ("B-)", "😎"),
    ("8-)", "😎"),
    (":-$", "😳"),
    (":$", "😳"),
    ("XD", "😆"),
];

/// A conversion just made, so Backspace can take it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    /// The text after it.
    pub text: String,
    /// The caret after it.
    pub caret: usize,
    /// Where the emoji and the character typed after it now are.
    pub start: usize,
    /// What was typed: the emoticon and the character after it.
    pub typed: String,
}

/// Whether `ch`, just typed, ends an emoticon.
fn ends(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '.' | ',' | '!' | '?')
}

/// Whether byte `at` of `text` is inside a code span or a code block.
fn in_code(text: &str, at: usize) -> bool {
    let before = text.get(..at).unwrap_or_default();
    let fences = before.matches("```").count();
    if fences % 2 == 1 {
        return true;
    }
    let after_fence = before.rfind("```").map_or(before, |i| &before[i + 3..]);
    after_fence.matches('`').count() % 2 == 1
}

/// The emoticon that ends right before the character just typed at `caret`, made an emoji;
/// `None` when there is none to convert there.
pub fn convert(text: &str, caret: usize) -> Option<Converted> {
    let before = text.get(..caret)?;
    let trigger = before.chars().next_back()?;
    if !ends(trigger) {
        return None;
    }
    let token_end = caret - trigger.len_utf8();
    let head = &text[..token_end];
    let start = head
        .char_indices()
        .rev()
        .find(|(_, ch)| ch.is_whitespace())
        .map_or(0, |(i, ch)| i + ch.len_utf8());
    let token = &text[start..token_end];
    let (_, emoji) = SMILEYS.iter().find(|(typed, _)| *typed == token)?;
    if in_code(text, start) {
        return None;
    }
    let mut out = String::with_capacity(text.len() + 8);
    out.push_str(&text[..start]);
    out.push_str(emoji);
    out.push(trigger);
    out.push_str(&text[caret..]);
    Some(Converted {
        caret: start + emoji.len() + trigger.len_utf8(),
        text: out,
        start,
        typed: format!("{token}{trigger}"),
    })
}

/// The text with conversion `c` taken back, and the caret after what was typed.
pub fn undo(c: &Converted) -> (String, usize) {
    let mut out = String::with_capacity(c.text.len());
    out.push_str(&c.text[..c.start]);
    out.push_str(&c.typed);
    out.push_str(&c.text[c.caret..]);
    (out, c.start + c.typed.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Option<String> {
        convert(text, text.len()).map(|c| c.text)
    }

    #[test]
    fn emoticons_turn_into_emoji_at_the_next_space_or_punctuation() {
        assert_eq!(typed("hi :) "), Some("hi 🙂 ".to_owned()));
        assert_eq!(typed(":D!"), Some("😃!".to_owned()));
        assert_eq!(typed("love <3."), Some("love ❤️.".to_owned()));
        assert_eq!(typed("ok :'( "), Some("ok 😢 ".to_owned()));
        assert_eq!(typed("hi :)"), None);
    }

    #[test]
    fn words_code_and_links_are_left_alone() {
        assert_eq!(typed("a:) "), None);
        assert_eq!(typed("see http://x.org/ "), None);
        assert_eq!(typed("a:b "), None);
        assert_eq!(typed("`x :) "), None);
        assert_eq!(typed("```\n:) "), None);
        assert_eq!(typed("`x` :) "), Some("`x` 🙂 ".to_owned()));
    }

    #[test]
    fn backspace_brings_back_what_was_typed() {
        let c = convert("hi :) there", 6).expect("a conversion");
        assert_eq!(c.text, "hi 🙂 there");
        assert_eq!(undo(&c), ("hi :) there".to_owned(), 6));
    }
}
