//! Every emoji, its name and its search words in the phone's language (D-0338): one list for
//! every app, so the pickers show the same emoji in the same order and find the same ones.
//!
//! - The emoji, their order, groups and skin tones come from the `emojis` crate (Unicode's own
//!   lists, Emoji 18).
//! - Names and search words come from Unicode CLDR, built in for 44 languages
//!   (`data/cldr-words.pack`, made by `scripts/emoji-words.py`). Nothing is fetched, so no
//!   server learns the phone's language or what was searched.
//! - Search folds case and accents (`inima` finds `inimă`) and looks in the phone's language
//!   and in English.

use std::collections::HashMap;
use std::io::Read as _;
use std::sync::{Arc, Mutex, OnceLock};

/// The words, as built.
static WORDS: &[u8] = include_bytes!("../data/cldr-words.pack");

/// The longest language text unpacked, in bytes (the largest is under 0.7 MiB).
const MOST_TEXT: usize = 4 * 1024 * 1024;

/// The most results [`search`] gives.
pub const MOST_FOUND: usize = 60;

/// The picker's groups, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Smileys,
    People,
    Animals,
    Food,
    Travel,
    Activities,
    Objects,
    Symbols,
    Flags,
}

impl Group {
    /// Every group, in the picker's order.
    pub const ALL: [Self; 9] = [
        Self::Smileys,
        Self::People,
        Self::Animals,
        Self::Food,
        Self::Travel,
        Self::Activities,
        Self::Objects,
        Self::Symbols,
        Self::Flags,
    ];

    const fn of(g: emojis::Group) -> Self {
        match g {
            emojis::Group::SmileysAndEmotion => Self::Smileys,
            emojis::Group::PeopleAndBody => Self::People,
            emojis::Group::AnimalsAndNature => Self::Animals,
            emojis::Group::FoodAndDrink => Self::Food,
            emojis::Group::TravelAndPlaces => Self::Travel,
            emojis::Group::Activities => Self::Activities,
            emojis::Group::Objects => Self::Objects,
            emojis::Group::Symbols => Self::Symbols,
            emojis::Group::Flags => Self::Flags,
        }
    }
}

/// A skin tone for emoji that take one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Tone {
    /// The yellow default.
    #[default]
    Default,
    Light,
    MediumLight,
    Medium,
    MediumDark,
    Dark,
}

impl Tone {
    /// Its number as kept (0 to 5).
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::Default => 0,
            Self::Light => 1,
            Self::MediumLight => 2,
            Self::Medium => 3,
            Self::MediumDark => 4,
            Self::Dark => 5,
        }
    }

    /// The tone numbered `n`, the default for any other number.
    #[must_use]
    pub const fn from_number(n: u8) -> Self {
        match n {
            1 => Self::Light,
            2 => Self::MediumLight,
            3 => Self::Medium,
            4 => Self::MediumDark,
            5 => Self::Dark,
            _ => Self::Default,
        }
    }

    const fn of(self) -> emojis::SkinTone {
        match self {
            Self::Default => emojis::SkinTone::Default,
            Self::Light => emojis::SkinTone::Light,
            Self::MediumLight => emojis::SkinTone::MediumLight,
            Self::Medium => emojis::SkinTone::Medium,
            Self::MediumDark => emojis::SkinTone::MediumDark,
            Self::Dark => emojis::SkinTone::Dark,
        }
    }
}

/// One emoji of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The emoji, fully qualified, in its default tone.
    pub emoji: &'static str,
    /// Its name in the asked language (English when that language has none).
    pub name: String,
    /// Its group.
    pub group: Group,
    /// It takes a skin tone ([`with_tone`]).
    pub tones: bool,
    /// The Unicode emoji version it came in (`(15, 1)`): a system older than that may not draw
    /// it, so a picker may hide it when the font can't.
    pub version: (u32, u32),
}

/// `emoji` in `tone`: itself for an emoji that takes none, or for [`Tone::Default`].
#[must_use]
pub fn with_tone(emoji: &str, tone: Tone) -> String {
    emojis::get(emoji)
        .and_then(|e| e.with_skin_tone(tone.of()))
        .map_or_else(|| emoji.to_owned(), |e| e.as_str().to_owned())
}

/// `emoji` without its skin tone (as the list has it), or itself.
#[must_use]
pub fn base_of(emoji: &str) -> String {
    emojis::get(emoji)
        .and_then(|e| e.with_skin_tone(emojis::SkinTone::Default))
        .map_or_else(|| emoji.to_owned(), |e| e.as_str().to_owned())
}

/// Whether `text` is exactly one emoji.
#[must_use]
pub fn is_emoji(text: &str) -> bool {
    emojis::get(text.trim()).is_some()
}

/// Every emoji in picker order, named in `language` (a BCP 47 tag such as `ro-RO`, `pt_BR`
/// or `zh-Hant-TW`; English when it isn't built in).
#[must_use]
pub fn catalogue(language: &str) -> Vec<Entry> {
    let words = words_for(language);
    let english = words_for("en");
    bases().map(|e| entry(e, &words, &english)).collect()
}

/// The emoji whose name, words or shortcodes hold `query`, in `language` and in English, best
/// first: a name or word that is the query, then one that starts with it, then one that holds
/// it; at most `most` (up to [`MOST_FOUND`]).
#[must_use]
pub fn search(query: &str, language: &str, most: usize) -> Vec<Entry> {
    let q = fold(query.trim().trim_matches(':'));
    if q.is_empty() {
        return Vec::new();
    }
    let words = words_for(language);
    let english = words_for("en");
    let mut found: Vec<(u8, usize, &'static emojis::Emoji)> = Vec::new();
    for (order, e) in bases().enumerate() {
        let mut best = u8::MAX;
        let mut look = |text: &str, weight: u8| {
            let score = if text == q {
                0
            } else if text.starts_with(&q) || text.split(' ').any(|w| w.starts_with(&q)) {
                1
            } else if text.contains(&q) {
                2
            } else {
                return;
            };
            best = best.min(score * 3 + weight);
        };
        for w in [&words, &english] {
            if let Some(found) = w.get(e.as_str()) {
                look(&found.name_folded, 0);
                for k in &found.words_folded {
                    look(k, 1);
                }
            }
        }
        for code in e.shortcodes() {
            look(&fold(&code.replace('_', " ")), 2);
        }
        if best != u8::MAX {
            found.push((best, order, e));
        }
    }
    found.sort_by_key(|(score, order, _)| (*score, *order));
    found
        .into_iter()
        .take(most.min(MOST_FOUND))
        .map(|(_, _, e)| entry(e, &words, &english))
        .collect()
}

/// The emoji a picker lists: each once, in its default tone, components left out.
fn bases() -> impl Iterator<Item = &'static emojis::Emoji> {
    emojis::iter().filter(|e| matches!(e.skin_tone(), None | Some(emojis::SkinTone::Default)))
}

fn entry(e: &'static emojis::Emoji, words: &Words, english: &Words) -> Entry {
    let name = words
        .get(e.as_str())
        .or_else(|| english.get(e.as_str()))
        .map_or_else(|| e.name().to_owned(), |w| w.name.clone());
    let v = e.unicode_version();
    Entry {
        emoji: e.as_str(),
        name,
        group: Group::of(e.group()),
        tones: e.skin_tones().is_some(),
        version: (v.major(), v.minor()),
    }
}

/// One emoji's words in one language.
#[derive(Debug)]
struct Said {
    name: String,
    name_folded: String,
    words_folded: Vec<String>,
}

/// One language's words, by emoji as the `emojis` crate writes it.
type Words = HashMap<&'static str, Said>;

/// The words of the built-in language `language` matches, read once each.
fn words_for(language: &str) -> Arc<Words> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Words>>>> = OnceLock::new();
    let tag = resolve(language, &tags());
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(w) = cache.lock().ok().and_then(|c| c.get(&tag).cloned()) {
        return w;
    }
    let words = Arc::new(read_language(WORDS, &tag).unwrap_or_default());
    if let Ok(mut c) = cache.lock() {
        c.insert(tag, Arc::clone(&words));
    }
    words
}

/// The built-in tags.
fn tags() -> Vec<String> {
    index(WORDS)
        .map(|i| i.into_iter().map(|(t, ..)| t).collect())
        .unwrap_or_default()
}

/// The built-in tag for a BCP 47 `language`: the language with its script (`zh_Hant`), then the
/// language alone, then English. Norwegian Bokmål and Nynorsk share CLDR's `no`.
fn resolve(language: &str, tags: &[String]) -> String {
    let parts: Vec<String> = language
        .split(['-', '_', '.', '@'])
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect();
    let Some(first) = parts.first() else {
        return "en".to_owned();
    };
    let lang = match first.to_lowercase().as_str() {
        "nb" | "nn" => "no".to_owned(),
        "iw" => "he".to_owned(),
        "in" => "id".to_owned(),
        "tl" => "fil".to_owned(),
        l => l.to_owned(),
    };
    let script = parts.get(1).filter(|p| p.len() == 4).map(|s| {
        let mut c = s.to_lowercase();
        if let Some(f) = c.get_mut(..1) {
            f.make_ascii_uppercase();
        }
        c
    });
    // Chinese written in Taiwan, Hong Kong or Macau is Traditional unless it says otherwise.
    let script = script.or_else(|| {
        (lang == "zh"
            && parts
                .iter()
                .skip(1)
                .any(|p| matches!(p.to_uppercase().as_str(), "TW" | "HK" | "MO")))
        .then(|| "Hant".to_owned())
    });
    if let Some(s) = script {
        let with = format!("{lang}_{s}");
        if tags.contains(&with) {
            return with;
        }
    }
    if tags.contains(&lang) {
        lang
    } else {
        "en".to_owned()
    }
}

/// One language's place in the file.
type Place = (String, usize, usize, usize);

/// The file's index, or `None` for one that isn't whole.
fn index(pack: &[u8]) -> Option<Vec<Place>> {
    let mut at = 0usize;
    let mut take = |n: usize| -> Option<&[u8]> {
        let end = at.checked_add(n)?;
        let out = pack.get(at..end)?;
        at = end;
        Some(out)
    };
    if take(4)? != b"SBEK" {
        return None;
    }
    if u16::from_le_bytes(take(2)?.try_into().ok()?) != 1 {
        return None;
    }
    let count = usize::from(u16::from_le_bytes(take(2)?.try_into().ok()?));
    let mut out: Vec<Place> = Vec::with_capacity(count);
    for _ in 0..count {
        let len = usize::from(*take(1)?.first()?);
        let tag = std::str::from_utf8(take(len)?).ok()?;
        if !tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        let mut n = || -> Option<usize> {
            usize::try_from(u32::from_le_bytes(take(4)?.try_into().ok()?)).ok()
        };
        let (offset, packed, text) = (n()?, n()?, n()?);
        if text > MOST_TEXT || offset.checked_add(packed)? > pack.len() {
            return None;
        }
        if out.last().is_some_and(|(last, ..)| last.as_str() >= tag) {
            return None;
        }
        out.push((tag.to_owned(), offset, packed, text));
    }
    Some(out)
}

/// The words of `tag` in `pack`, or `None` for a language that isn't there or isn't whole.
fn read_language(pack: &[u8], tag: &str) -> Option<Words> {
    let (_, offset, packed, len) = index(pack)?.into_iter().find(|(t, ..)| t == tag)?;
    let mut text = Vec::with_capacity(len);
    flate2::read::DeflateDecoder::new(pack.get(offset..offset.checked_add(packed)?)?)
        .take(u64::try_from(len).ok()? + 1)
        .read_to_end(&mut text)
        .ok()?;
    if text.len() != len {
        return None;
    }
    let text = String::from_utf8(text).ok()?;
    let mut out = Words::new();
    for line in text.lines() {
        let mut cols = line.split('\t');
        let (Some(emoji), Some(name), Some(words)) = (cols.next(), cols.next(), cols.next()) else {
            continue;
        };
        let Some(e) = emojis::get(emoji) else {
            continue;
        };
        out.insert(
            e.as_str(),
            Said {
                name: name.to_owned(),
                name_folded: fold(name),
                words_folded: words
                    .split('\u{1F}')
                    .filter(|w| !w.is_empty())
                    .map(fold)
                    .collect(),
            },
        );
    }
    Some(out)
}

/// `text` lowercased, with the accents of Latin, Greek and Cyrillic letters taken off, so a
/// search needn't type them.
#[must_use]
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' | 'ǎ' => 'a',
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
            'ď' | 'đ' => 'd',
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
            'ĥ' | 'ħ' => 'h',
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
            'ĵ' => 'j',
            'ķ' => 'k',
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l',
            'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
            'ŕ' | 'ŗ' | 'ř' => 'r',
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => 's',
            'ţ' | 'ť' | 'ŧ' | 'ț' => 't',
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
            'ŵ' => 'w',
            'ý' | 'ÿ' | 'ŷ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            'ά' => 'α',
            'έ' => 'ε',
            'ή' => 'η',
            'ί' | 'ϊ' | 'ΐ' => 'ι',
            'ό' => 'ο',
            'ύ' | 'ϋ' | 'ΰ' => 'υ',
            'ώ' => 'ω',
            'ё' => 'е',
            'й' => 'и',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]
    use super::*;

    #[test]
    fn every_language_is_whole_and_read() {
        let tags = tags();
        assert_eq!(tags.len(), 44, "{tags:?}");
        for t in &tags {
            let w = read_language(WORDS, t).unwrap();
            assert!(w.len() > 1500, "{t}: {}", w.len());
        }
    }

    #[test]
    fn the_list_is_every_emoji_once_in_order_with_names() {
        let all = catalogue("en");
        assert!(all.len() > 1900, "{}", all.len());
        assert_eq!(all[0].emoji, "😀");
        assert_eq!(all[0].group, Group::Smileys);
        assert_eq!(all.last().unwrap().group, Group::Flags);
        let thumbs = all.iter().find(|e| e.emoji == "👍").unwrap();
        assert!(thumbs.tones);
        assert_eq!(thumbs.name, "thumbs up");
        assert!(
            !all.iter().any(|e| e.emoji.contains('\u{1F3FD}')),
            "no toned forms"
        );
        let mut seen = std::collections::HashSet::new();
        assert!(all.iter().all(|e| seen.insert(e.emoji)));
        let ro = catalogue("ro-RO");
        assert_eq!(ro.len(), all.len());
        assert_ne!(
            ro.iter().find(|e| e.emoji == "👍").unwrap().name,
            "thumbs up"
        );
    }

    #[test]
    fn search_finds_by_words_in_the_language_and_in_english() {
        let first = |q: &str, l: &str| search(q, l, 10).first().map(|e| e.emoji);
        assert!(search("cry", "en", 10).iter().any(|e| e.emoji == "😭"));
        assert_eq!(first("thumbs up", "en"), Some("👍"));
        assert_eq!(first(":fire:", "en"), Some("🔥"));
        assert!(search("romania", "en", 10).iter().any(|e| e.emoji == "🇷🇴"));
        // Romanian, with and without its accents, and English still works there.
        assert!(search("inimă", "ro", 20).iter().any(|e| e.emoji == "❤️"));
        assert!(search("inima", "ro", 20).iter().any(|e| e.emoji == "❤️"));
        assert!(search("heart", "ro", 20).iter().any(|e| e.emoji == "❤️"));
        assert!(search("корова", "ru", 10).iter().any(|e| e.emoji == "🐄"));
        assert_eq!(search("", "en", 10), Vec::new());
        assert_eq!(search("qqqqzzz", "en", 10), Vec::new());
        assert!(search("a", "en", 500).len() <= MOST_FOUND);
    }

    #[test]
    fn languages_resolve_to_what_is_built_in() {
        let t = tags();
        assert_eq!(resolve("ro-RO", &t), "ro");
        assert_eq!(resolve("pt_BR", &t), "pt");
        assert_eq!(resolve("zh-Hant-TW", &t), "zh_Hant");
        assert_eq!(resolve("zh-TW", &t), "zh_Hant");
        assert_eq!(resolve("zh-Hans-CN", &t), "zh");
        assert_eq!(resolve("nb-NO", &t), "no");
        assert_eq!(resolve("xx", &t), "en");
        assert_eq!(resolve("", &t), "en");
    }

    #[test]
    fn tones_are_put_on_and_taken_off() {
        assert_eq!(with_tone("👍", Tone::Medium), "👍🏽");
        assert_eq!(with_tone("👍", Tone::Default), "👍");
        assert_eq!(with_tone("🔥", Tone::Dark), "🔥");
        assert_eq!(base_of("👍🏽"), "👍");
        assert_eq!(base_of("🔥"), "🔥");
        assert_eq!(
            Tone::from_number(Tone::MediumDark.number()),
            Tone::MediumDark
        );
        assert_eq!(Tone::from_number(9), Tone::Default);
    }

    #[test]
    fn a_damaged_file_is_refused() {
        assert!(index(b"SBEK").is_none());
        assert!(index(&WORDS[..100]).is_none());
        let mut bad = WORDS.to_vec();
        bad[0] = b'X';
        assert!(index(&bad).is_none());
    }
}
