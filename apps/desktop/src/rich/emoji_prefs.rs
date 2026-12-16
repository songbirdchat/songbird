//! What this computer knows about emoji.
//!
//! - **Replace text with emoji** (D-0336): whether typed emoticons become emoji, kept in one
//!   small file beside the store. Nothing of it is a record or leaves the computer.
//! - The **skin tone** and the **emoji used most** belong to the core (D-0338), which counts
//!   reactions and sent texts by itself. The app keeps the last answer here so drawing never
//!   waits, and asks again when a picker opens, a message is hovered or a reaction is given.
//! - The **list** of emoji and its search are the core's too, named in the system's language.

use std::sync::OnceLock;

use gpui_kit::{App, Global};
use songbird_session::emoji::catalogue::{self, Entry, Tone};

use crate::core::model::{attempt, send};

/// The file, in the app's data folder.
const FILE: &str = "emoji-prefs";
/// How many emoji "Frequently used" holds.
pub const MOST_FREQUENT: u32 = 24;

/// Every tone, in the picker's order.
pub const TONES: [Tone; 6] = [
    Tone::Default,
    Tone::Light,
    Tone::MediumLight,
    Tone::Medium,
    Tone::MediumDark,
    Tone::Dark,
];

/// A tone's name, for screen readers.
pub const fn tone_name(tone: Tone) -> &'static str {
    match tone {
        Tone::Default => "Default skin tone",
        Tone::Light => "Light skin tone",
        Tone::MediumLight => "Medium-light skin tone",
        Tone::Medium => "Medium skin tone",
        Tone::MediumDark => "Medium-dark skin tone",
        Tone::Dark => "Dark skin tone",
    }
}

/// The hand that shows `tone`.
pub fn swatch(tone: Tone) -> String {
    catalogue::with_tone("✋", tone)
}

/// The system's language as a BCP 47 tag (`ro-RO`), English when it can't be read.
pub fn language() -> String {
    sys_locale::get_locale().unwrap_or_else(|| "en".to_owned())
}

/// Every emoji in picker order, named in the system's language; built once.
pub fn entries() -> &'static [Entry] {
    static LIST: OnceLock<Vec<Entry>> = OnceLock::new();
    LIST.get_or_init(|| catalogue::catalogue(&language()))
}

/// The entry of `emoji` in any tone.
pub fn entry_of(emoji: &str) -> Option<&'static Entry> {
    let base = catalogue::base_of(emoji);
    entries().iter().find(|e| e.emoji == base)
}

/// The emoji matching `query` in the system's language and English, best first.
pub fn search(query: &str, most: usize) -> Vec<Entry> {
    catalogue::search(query, &language(), most)
}

/// The device file: only "Replace text with emoji".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmojiPrefs {
    /// Typed emoticons (`:)`, `<3`) become emoji.
    pub replace_text: bool,
}

impl Default for EmojiPrefs {
    fn default() -> Self {
        Self { replace_text: true }
    }
}

impl Global for EmojiPrefs {}

fn path() -> std::path::PathBuf {
    crate::core::config::data_dir().join(FILE)
}

impl EmojiPrefs {
    /// The preferences in `text`, and whether it held anything else (the tone and the used
    /// emoji an older version kept here, which now live in the core).
    fn parse(text: &str) -> (Self, bool) {
        let mut out = Self::default();
        let mut other = false;
        for line in text.lines() {
            match line.split_once('\t') {
                Some(("replace", v)) => out.replace_text = v != "0",
                _ => other |= !line.trim().is_empty(),
            }
        }
        (out, other)
    }

    fn write(self) -> String {
        format!("replace\t{}\n", u8::from(self.replace_text))
    }

    fn keep(self) {
        if let Err(e) = std::fs::write(path(), self.write()) {
            log::warn!("Couldn't keep the emoji preferences: {e}");
        }
    }
}

/// The preferences, read from their file on first use.
pub fn prefs(cx: &mut App) -> EmojiPrefs {
    if !cx.has_global::<EmojiPrefs>() {
        let (read, other) = std::fs::read_to_string(path())
            .map(|t| EmojiPrefs::parse(&t))
            .unwrap_or_default();
        if other {
            // The tone and the used emoji an older version kept here are the core's now.
            read.keep();
        }
        cx.set_global(read);
    }
    *cx.global::<EmojiPrefs>()
}

/// Turns "Replace text with emoji" on or off, and keeps it.
pub fn set_replace_text(on: ReplaceText, cx: &mut App) {
    prefs(cx);
    let p = cx.global_mut::<EmojiPrefs>();
    p.replace_text = on == ReplaceText::On;
    p.keep();
    cx.refresh_windows();
}

/// Whether typed emoticons become emoji.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplaceText {
    On,
    Off,
}

/// The core's emoji state on this device, as last read.
#[derive(Debug, Clone, Default)]
pub struct EmojiState {
    pub tone: Tone,
    /// The emoji used most, best first.
    pub frequent: Vec<String>,
    asked: bool,
}

impl Global for EmojiState {}

/// The emoji state as last read; the first use asks the core.
pub fn state(cx: &mut App) -> &EmojiState {
    if !cx.has_global::<EmojiState>() {
        cx.set_global(EmojiState::default());
    }
    if !cx.global::<EmojiState>().asked {
        cx.global_mut::<EmojiState>().asked = true;
        refresh(cx);
    }
    cx.global::<EmojiState>()
}

/// Asks the core again for the tone and the emoji used most.
pub fn refresh(cx: &mut App) {
    send(
        cx,
        |core| async move {
            let tone = core.emoji_tone().await;
            let frequent = core.frequent_emoji(MOST_FREQUENT).await;
            (tone, frequent)
        },
        |(tone, frequent), cx| {
            let mut s = cx.try_global::<EmojiState>().cloned().unwrap_or_default();
            s.asked = true;
            // Before the account is open there is nothing to read; what was shown stays.
            if let Ok(tone) = tone {
                s.tone = tone;
            }
            if let Ok(frequent) = frequent {
                s.frequent = frequent;
            }
            let changed = cx
                .try_global::<EmojiState>()
                .is_none_or(|old| old.tone != s.tone || old.frequent != s.frequent);
            cx.set_global(s);
            if changed {
                cx.refresh_windows();
            }
        },
    );
}

/// Sets this device's skin tone.
pub fn set_tone(tone: Tone, cx: &mut App) {
    state(cx);
    cx.global_mut::<EmojiState>().tone = tone;
    cx.refresh_windows();
    attempt(cx, "Couldn't keep the skin tone", move |core| async move {
        core.set_emoji_tone(tone).await
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_replace_setting_stays_in_the_file() {
        let p = EmojiPrefs {
            replace_text: false,
        };
        assert_eq!(EmojiPrefs::parse(&p.write()), (p, false));
        let (old, other) = EmojiPrefs::parse("replace\t1\ntone\t3\nused\t🦉\t2\t100\n");
        assert!(old.replace_text);
        assert!(other);
    }

    #[test]
    fn the_list_names_and_finds_emoji() {
        assert!(entries().len() > 1000);
        assert_eq!(entry_of("👋🏿").map(|e| e.emoji), Some("👋"));
        assert!(search("owl", 10).iter().any(|e| e.emoji == "🦉"));
        assert_eq!(swatch(Tone::Dark), "✋🏿");
    }
}
