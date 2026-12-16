//! The emoji this device has used, and its skin tone (D-0338): the pickers' and reaction
//! bar's "frequently used", kept on this device only, never synced or sent.

use rusqlite::params;

use super::{Store, db};
use crate::Result;

/// The most emoji remembered; the least used beyond it are forgotten.
pub(super) const MOST_REMEMBERED: usize = 200;

/// How fast a use counts for less, in milliseconds: it halves every 14 days.
const HALF_LIFE_MS: f64 = 14.0 * 24.0 * 3600.0 * 1000.0;

/// Longest emoji kept, in bytes (a family with tones is about 35).
const MOST_BYTES: usize = 64;

pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS emoji_use (emoji TEXT PRIMARY KEY,
    uses INTEGER NOT NULL, last_ms INTEGER NOT NULL);";

impl Store {
    /// Counts one use of `emoji` (sent, reacted with) at `at_ms`. Text that is empty or too
    /// long to be one emoji is ignored.
    ///
    /// # Errors
    /// Storage.
    pub fn note_emoji_used(&self, emoji: &str, at_ms: u64) -> Result<()> {
        let emoji = emoji.trim();
        if emoji.is_empty() || emoji.len() > MOST_BYTES {
            return Ok(());
        }
        let at = i64::try_from(at_ms).unwrap_or(i64::MAX);
        db(self.db.execute(
            "INSERT INTO emoji_use (emoji, uses, last_ms) VALUES (?1, 1, ?2)
             ON CONFLICT (emoji) DO UPDATE SET uses = uses + 1, last_ms = max(last_ms, ?2)",
            params![emoji, at],
        ))?;
        db(self.db.execute(
            "DELETE FROM emoji_use WHERE emoji NOT IN
               (SELECT emoji FROM emoji_use ORDER BY last_ms DESC, uses DESC LIMIT ?1)",
            [i64::try_from(MOST_REMEMBERED).unwrap_or(i64::MAX)],
        ))
        .map(|_| ())
    }

    /// The emoji used most, recent uses counting more (a use halves in weight every 14 days),
    /// at most `most`.
    ///
    /// # Errors
    /// Storage.
    pub fn frequent_emoji(&self, most: usize, now_ms: u64) -> Result<Vec<String>> {
        let mut stmt = db(self
            .db
            .prepare("SELECT emoji, uses, last_ms FROM emoji_use"))?;
        let rows = db(stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        }))?;
        let now = i64::try_from(now_ms).unwrap_or(i64::MAX);
        let mut scored: Vec<(f64, i64, String)> = Vec::new();
        for row in rows {
            let (emoji, uses, last) = db(row)?;
            #[allow(
                clippy::cast_precision_loss,
                clippy::as_conversions,
                reason = "a weight"
            )]
            let age = now.saturating_sub(last).max(0) as f64;
            #[allow(
                clippy::cast_precision_loss,
                clippy::as_conversions,
                reason = "a weight"
            )]
            let score = uses as f64 * 0.5_f64.powf(age / HALF_LIFE_MS);
            scored.push((score, last, emoji));
        }
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)));
        Ok(scored.into_iter().take(most).map(|(.., e)| e).collect())
    }

    /// Forgets every emoji used.
    ///
    /// # Errors
    /// Storage.
    pub fn forget_emoji_used(&self) -> Result<()> {
        db(self.db.execute("DELETE FROM emoji_use", [])).map(|_| ())
    }

    /// This device's skin tone for emoji (0: the default yellow, 1 to 5: light to dark).
    ///
    /// # Errors
    /// Storage.
    pub fn emoji_tone(&self) -> Result<u8> {
        Ok(self
            .meta("emoji_tone")?
            .and_then(|v| v.first().copied())
            .filter(|t| *t <= 5)
            .unwrap_or(0))
    }

    /// Sets this device's skin tone for emoji (above 5: the default).
    ///
    /// # Errors
    /// Storage.
    pub fn set_emoji_tone(&self, tone: u8) -> Result<()> {
        self.put_meta("emoji_tone", &[if tone <= 5 { tone } else { 0 }])
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    const DAY: u64 = 24 * 3600 * 1000;

    #[test]
    fn used_emoji_rank_by_how_often_and_how_lately() {
        let s = Store::memory(&[1; 32]).unwrap();
        assert_eq!(s.frequent_emoji(10, 0).unwrap(), Vec::<String>::new());
        for _ in 0..5 {
            s.note_emoji_used("😂", 0).unwrap();
        }
        s.note_emoji_used("🔥", 60 * DAY).unwrap();
        s.note_emoji_used("🔥", 60 * DAY).unwrap();
        s.note_emoji_used("", 0).unwrap();
        s.note_emoji_used(&"x".repeat(100), 0).unwrap();
        // Five uses two months ago count for less than two today.
        assert_eq!(s.frequent_emoji(10, 60 * DAY).unwrap(), vec!["🔥", "😂"]);
        assert_eq!(s.frequent_emoji(10, DAY).unwrap()[0], "😂");
        assert_eq!(s.frequent_emoji(1, DAY).unwrap().len(), 1);
        s.forget_emoji_used().unwrap();
        assert_eq!(s.frequent_emoji(10, DAY).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn only_so_many_are_remembered() {
        let s = Store::memory(&[1; 32]).unwrap();
        for i in 0..u64::try_from(MOST_REMEMBERED).unwrap() + 20 {
            s.note_emoji_used(&format!("e{i}"), i).unwrap();
        }
        let all = s.frequent_emoji(1000, 1000).unwrap();
        assert_eq!(all.len(), MOST_REMEMBERED);
        assert!(!all.contains(&"e0".to_owned()), "the oldest is forgotten");
    }

    #[test]
    fn the_tone_is_kept() {
        let s = Store::memory(&[1; 32]).unwrap();
        assert_eq!(s.emoji_tone().unwrap(), 0);
        s.set_emoji_tone(3).unwrap();
        assert_eq!(s.emoji_tone().unwrap(), 3);
        s.set_emoji_tone(9).unwrap();
        assert_eq!(s.emoji_tone().unwrap(), 0);
    }
}
