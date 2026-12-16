//! Emoticons and emoji by name in the composer (D-0331), and typed emoticons made emoji.
//!
//! - **`:` and two or more characters** opens a strip over the composer: this account's
//!   installed emoticons first (`Core::emoticons`, those starting with what was typed first),
//!   then standard emoji by name and shortcode. Arrows move, Enter or Tab puts the one lit in,
//!   Esc closes; a space right after the `:` is no suggestion.
//! - **An emoticon** shows in the composer as its `:shortcode:` and goes inside the text as a
//!   picture of its own (U+FFFC and the pack's artwork, D-0323), as Genmoji go: the other person
//!   needs no pack.
//! - **`:)` and friends** become emoji at the next space or punctuation ([`super::smileys`]);
//!   Backspace right after brings them back.

use gpui_kit::{AnyElement, Context, Role, SharedString, Window, div, prelude::*, px};
use songbird_design_tokens as dt;
use songbird_session::{Emoticon, OutgoingPicture};

use super::smileys::{self, Converted};
use super::view::Conversation;
use crate::core::model::run;
use crate::design::{Look, c, popup, text};

/// The fewest characters after the `:` before anything is suggested.
const MIN_QUERY: usize = 2;
/// The most standard emoji the strip offers after the emoticons.
const MOST_EMOJI: usize = 16;
/// A choice's square in the strip.
const CHOICE: f32 = 36.;
/// The object replacement character, where an inline picture sits.
const PLACE: char = '\u{FFFC}';

/// One choice in the strip.
#[derive(Debug, Clone)]
pub(super) enum Choice {
    Emoticon(Emoticon),
    /// An emoji in this device's tone, and its name.
    Emoji(String, String),
}

impl Choice {
    fn spoken(&self) -> String {
        match self {
            Self::Emoticon(e) => format!("{}, {}", e.description, e.shortcode),
            Self::Emoji(_, name) => name.clone(),
        }
    }
}

/// The strip, while it shows.
pub(super) struct Suggest {
    /// Where the `:` is.
    at: usize,
    query: String,
    lit: usize,
    choices: Vec<Choice>,
}

/// An emoticon put in the composer: its shortcode, as it reads there, and its artwork.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Put {
    shortcode: String,
    pack: [u8; 16],
    object: u32,
}

/// The `:query` being written at `caret` of `text`, if one is: where its `:` is and what
/// follows it, lower-cased.
fn query_at(text: &str, caret: usize) -> Option<(usize, String)> {
    let before = text.get(..caret)?;
    let at = before.rfind(':')?;
    let starts_word = before
        .get(..at)?
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    let query = before.get(at + 1..)?;
    let fits = query
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+'));
    (starts_word && fits && query.chars().count() >= MIN_QUERY)
        .then(|| (at, query.to_ascii_lowercase()))
}

/// `text` with every emoticon `put` names replaced by U+FFFC, and the emoticons in the order
/// they now sit.
fn places(text: &str, put: &[Put]) -> (String, Vec<Put>) {
    let mut out = String::with_capacity(text.len());
    let mut found = Vec::new();
    let mut rest = text;
    'scan: while !rest.is_empty() {
        if rest.starts_with(':') {
            for p in put {
                if rest.starts_with(p.shortcode.as_str()) {
                    out.push(PLACE);
                    found.push(p.clone());
                    rest = &rest[p.shortcode.len()..];
                    continue 'scan;
                }
            }
        }
        let ch = rest.chars().next().expect("rest isn't empty");
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    (out, found)
}

impl Conversation {
    /// After every change to the composer: a typed emoticon becomes an emoji, and the strip
    /// follows what is written.
    pub(super) fn follow_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, caret) = {
            let state = self.composer.read(cx);
            (state.value().to_string(), state.cursor())
        };
        // A change that only takes the last conversion's place away forgets it.
        if self
            .converted
            .as_ref()
            .is_some_and(|c| c.text != text || c.caret != caret)
        {
            self.converted = None;
        }
        // Just taken back with Backspace: left as typed.
        let undone = self.converted.as_ref().is_some_and(|c| c.typed.is_empty());
        if self.editing.is_none()
            && !undone
            && crate::rich::replaces_text_with_emoji(cx)
            && let Some(done) = smileys::convert(&text, caret)
        {
            self.set_words(&done.text, done.caret, window, cx);
            self.converted = Some(done);
            return;
        }
        self.follow_suggest(&text, caret, cx);
    }

    /// Writes `text` with the caret at `caret` (a conversion, or taking one back).
    fn set_words(&mut self, text: &str, caret: usize, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.composer.update(cx, |state, cx| {
            state.set_value(text, window, cx);
            state.set_selected_range(caret..caret, cx);
        });
    }

    /// Backspace right after a conversion: the typed text comes back. Says whether it did.
    pub(super) fn undo_smiley(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(done) = self.converted.take() else {
            return false;
        };
        let (text, caret) = {
            let state = self.composer.read(cx);
            (state.value().to_string(), state.cursor())
        };
        if text != done.text || caret != done.caret {
            return false;
        }
        let (back, at) = smileys::undo(&done);
        self.set_words(&back, at, window, cx);
        // Taken back, it isn't converted again until the next space.
        self.converted = Some(Converted {
            text: back,
            caret: at,
            start: done.start,
            typed: String::new(),
        });
        true
    }

    fn follow_suggest(&mut self, text: &str, caret: usize, cx: &mut Context<Self>) {
        let Some((at, query)) = query_at(text, caret) else {
            self.suggest = None;
            return;
        };
        if self
            .suggest
            .as_ref()
            .is_some_and(|s| s.at == at && s.query == query)
        {
            return;
        }
        let emoji: Vec<Choice> = crate::rich::emoji_found(&query, MOST_EMOJI, cx)
            .into_iter()
            .map(|(emoji, name)| Choice::Emoji(emoji, name))
            .collect();
        // The emoji show at once; the emoticons join them when the core answers.
        self.suggest = Some(Suggest {
            at,
            query: query.clone(),
            lit: 0,
            choices: emoji,
        });
        let asked = query.clone();
        run(
            cx,
            move |core| async move { core.emoticons(asked).await },
            move |this: &mut Self, found, cx| {
                let Ok(found) = found else {
                    return;
                };
                if let Some(s) = &mut this.suggest
                    && s.query == query
                {
                    let mut choices: Vec<Choice> =
                        found.into_iter().map(Choice::Emoticon).collect();
                    choices.extend(
                        s.choices
                            .drain(..)
                            .filter(|c| matches!(c, Choice::Emoji(..))),
                    );
                    s.choices = choices;
                    s.lit = 0;
                    cx.notify();
                }
            },
        );
    }

    /// A key while the strip shows. Says whether it was the strip's.
    pub(super) fn suggest_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(s) = &mut self.suggest else {
            return false;
        };
        let count = s.choices.len();
        if count == 0 {
            return false;
        }
        match key {
            "left" | "up" => s.lit = (s.lit + count - 1) % count,
            "right" | "down" => s.lit = (s.lit + 1) % count,
            "escape" => self.suggest = None,
            "enter" | "tab" => {
                let lit = s.lit;
                self.put_choice(lit, window, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Puts choice `i` in place of the `:query` typed.
    fn put_choice(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.suggest.take() else {
            return;
        };
        let Some(choice) = s.choices.get(i).cloned() else {
            return;
        };
        let words = match choice {
            // The core counts it when the message is sent.
            Choice::Emoji(e, _) => e,
            Choice::Emoticon(e) => {
                let words = e.shortcode.clone();
                self.note_emoticon(&e);
                words
            }
        };
        let at = s.at;
        self.composer.update(cx, |state, cx| {
            let caret = state.cursor();
            state.set_selected_range(at..caret.max(at), cx);
            state.replace(words, window, cx);
            state.focus(window, cx);
        });
        self.suggest = None;
    }

    /// An emoticon was put in the composer: its shortcode stands for its picture at Send.
    pub(super) fn note_emoticon(&mut self, e: &Emoticon) {
        let put = Put {
            shortcode: e.shortcode.clone(),
            pack: e.pack,
            object: e.object,
        };
        self.emoticons.retain(|p| p.shortcode != put.shortcode);
        // Longer shortcodes are matched first, so `:cat_wave:` isn't read as `:cat`.
        self.emoticons.push(put);
        self.emoticons
            .sort_by_key(|p| std::cmp::Reverse(p.shortcode.len()));
    }

    /// An emoticon from the tray goes where the caret is.
    pub(super) fn insert_emoticon(
        &mut self,
        e: &Emoticon,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.note_emoticon(e);
        self.insert(&e.shortcode, window, cx);
    }

    /// What Send sends for `written`: the text with its emoticons as places, and their
    /// pictures (fetched from the packs), or `None` when it has no emoticon.
    pub(super) fn with_emoticons(&self, written: &str) -> Option<(String, Vec<Put>)> {
        if self.emoticons.is_empty() {
            return None;
        }
        let (text, found) = places(written, &self.emoticons);
        (!found.is_empty()).then_some((text, found))
    }

    /// The strip over the composer.
    pub(super) fn suggest_strip(&mut self, l: Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.suggest.as_ref()?;
        if s.choices.is_empty() {
            return None;
        }
        let count = s.choices.len();
        let lit = s.lit.min(count - 1);
        let lit_words = s.choices.get(lit).map(Choice::spoken).unwrap_or_default();
        let cells: Vec<AnyElement> = s
            .choices
            .clone()
            .into_iter()
            .enumerate()
            .map(|(i, choice)| {
                let glyph: AnyElement = match &choice {
                    Choice::Emoji(e, _) => {
                        text(e.clone(), 22., 26., l.p.foreground).into_any_element()
                    }
                    Choice::Emoticon(e) => {
                        let art = crate::rich::emoticon_art(e.pack, e.object, cx);
                        div().size(px(26.)).child(art).into_any_element()
                    }
                };
                div()
                    .id(("suggestion", i))
                    .role(Role::ListBoxOption)
                    .aria_label(SharedString::from(choice.spoken()))
                    .aria_selected(i == lit)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .size(px(CHOICE))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(l.r.control))
                    .cursor_pointer()
                    .when(i == lit, |el| el.bg(c(l.p.accent)))
                    .hover(move |st| st.bg(c(l.p.accent)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.put_choice(i, window, cx);
                        cx.notify();
                    }))
                    .child(glyph)
                    .into_any_element()
            })
            .collect();
        Some(
            popup(l, l.r.card)
                .id("suggestions")
                .role(Role::ListBox)
                .aria_label("Emoji and emoticons")
                .p_1()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .id("suggestion-row")
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .overflow_x_scroll()
                        .gap(px(2.))
                        .children(cells),
                )
                .child(
                    text(lit_words, dt::font::SMALL, 18., l.p.muted_foreground)
                        .flex_none()
                        .max_w(px(220.))
                        .truncate()
                        .pr_2(),
                )
                .into_any_element(),
        )
    }

    /// Sends `written` with its emoticons as pictures inside it.
    pub(super) fn send_with_emoticons(
        &mut self,
        text: String,
        put: Vec<Put>,
        reply: Option<([u8; 16], [u8; 16])>,
        cx: &mut Context<Self>,
    ) {
        let chat = self.chat;
        self.act(
            None,
            "Couldn't send the message",
            cx,
            move |core| async move {
                let mut pictures = Vec::with_capacity(put.len());
                for p in put {
                    let bytes = core.pack_item(p.pack, p.object).await?;
                    pictures.push(OutgoingPicture {
                        bytes,
                        description: p.shortcode,
                    });
                }
                let sent = core
                    .send_text_with_pictures(chat, text, pictures, reply)
                    .await;
                let _saved = core.set_draft(chat, String::new()).await;
                sent
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colon_and_two_characters_start_a_suggestion() {
        assert_eq!(query_at("hi :jo", 6), Some((3, "jo".to_owned())));
        assert_eq!(query_at(":Party_P", 8), Some((0, "party_p".to_owned())));
        assert_eq!(query_at("hi :j", 5), None);
        assert_eq!(query_at("hi : jo", 7), None);
        assert_eq!(query_at("a:jo", 4), None);
        assert_eq!(query_at("http://x", 8), None);
    }

    #[test]
    fn emoticons_become_places_in_order() {
        let put = vec![
            Put {
                shortcode: ":cat_wave:".to_owned(),
                pack: [1; 16],
                object: 2,
            },
            Put {
                shortcode: ":cat:".to_owned(),
                pack: [1; 16],
                object: 1,
            },
        ];
        let (text, found) = places("hi :cat: and :cat_wave::cat:!", &put);
        assert_eq!(text, "hi \u{FFFC} and \u{FFFC}\u{FFFC}!");
        let objects: Vec<u32> = found.iter().map(|p| p.object).collect();
        assert_eq!(objects, [1, 2, 1]);
        assert!(places("no emoticons :)", &put).1.is_empty());
    }
}
