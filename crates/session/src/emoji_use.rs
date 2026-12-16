//! The emoji picker's own state on this device (D-0338): the emoji used most and the skin
//! tone, never synced or sent. A reaction or a sent text counts its emoji here by itself, so
//! every picker and the reaction bar agree without the apps keeping lists of their own.

use crate::core::{Core, CoreError};
use crate::emoji::catalogue::Tone;
use crate::sticker_shelf::now_ms;

/// The most emoji a sent text counts (a wall of one emoji counts as a few uses, not hundreds).
const MOST_COUNTED: usize = 8;

impl Core {
    /// The emoji this device used most, recent uses counting more, at most `most`; the
    /// reaction bar and the pickers' "Frequently used".
    ///
    /// # Errors
    /// [`CoreError`] reading the store.
    pub async fn frequent_emoji(&self, most: u32) -> Result<Vec<String>, CoreError> {
        let s = self.session()?;
        let most = usize::try_from(most).unwrap_or(usize::MAX).min(64);
        Ok(s.actor
            .with(move |m| m.store.frequent_emoji(most, now_ms()))
            .await??)
    }

    /// Counts a use of `emoji` picked somewhere the core doesn't see (a sticker's emoji, a
    /// picker that only inserts into the text). Reactions and sent texts count by themselves.
    ///
    /// # Errors
    /// [`CoreError`] writing the store.
    pub async fn note_emoji_used(&self, emoji: String) -> Result<(), CoreError> {
        if !crate::emoji::catalogue::is_emoji(&emoji) {
            return Err(CoreError::Invalid("that isn't one emoji"));
        }
        let s = self.session()?;
        Ok(s.actor
            .with(move |m| m.store.note_emoji_used(&emoji, now_ms()))
            .await??)
    }

    /// Forgets the emoji used on this device.
    ///
    /// # Errors
    /// [`CoreError`] writing the store.
    pub async fn forget_emoji_used(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        Ok(s.actor.with(|m| m.store.forget_emoji_used()).await??)
    }

    /// This device's skin tone for emoji.
    ///
    /// # Errors
    /// [`CoreError`] reading the store.
    pub async fn emoji_tone(&self) -> Result<Tone, CoreError> {
        let s = self.session()?;
        let n = s.actor.with(|m| m.store.emoji_tone()).await??;
        Ok(Tone::from_number(n))
    }

    /// Sets this device's skin tone for emoji.
    ///
    /// # Errors
    /// [`CoreError`] writing the store.
    pub async fn set_emoji_tone(&self, tone: Tone) -> Result<(), CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .with(move |m| m.store.set_emoji_tone(tone.number()))
            .await??)
    }

    /// Counts the emoji of something just sent or reacted with; a failure never fails what was
    /// sent.
    pub(crate) async fn count_emoji(&self, text: &str) {
        let found: Vec<String> = crate::emoji::emoji_in(text)
            .into_iter()
            .take(MOST_COUNTED)
            .map(str::to_owned)
            .collect();
        if found.is_empty() {
            return;
        }
        let Ok(s) = self.session() else {
            return;
        };
        // Best effort: a count that fails is only a missing entry in "Frequently used".
        let _counted = s
            .actor
            .with(move |m| {
                let at = now_ms();
                found
                    .iter()
                    .try_for_each(|e| m.store.note_emoji_used(e, at))
            })
            .await;
    }
}
