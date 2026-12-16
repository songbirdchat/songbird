//! Making animated and sound stickers (D-0334).
//!
//! The screens do what needs the platform: they pull frames out of a video or Live Photo and
//! cut the subject out of each on the device, record a sound or take a video's, and trim it.
//! Everything else happens here, the same on every platform:
//! - [`Core::make_animated_sticker`]: those frames into an animated sticker;
//! - [`Core::import_sticker`]: a GIF, APNG, animated WebP or still picture into a sticker;
//! - [`Core::animate_sticker`]: a still sticker given a [`Motion`];
//! - [`Core::check_sticker_sound`]: a sound checked and its metadata blanked;
//! - [`sticker_animation`] and [`sticker_frames`]: a received sticker checked before a screen
//!   plays it, and its frames for screens that can't decode animated WebP themselves.
//!
//! Every making call runs off the async threads: an animation is dozens of frames encoded.

use songbird_app_core::sticker_motion::{self, MakeError};
use songbird_app_core::sticker_sound::{self, SoundError};

pub use songbird_app_core::sticker_motion::{Frame, Motion, Playback};

use crate::core::{Core, CoreError};

/// A sticker made: a 512 × 512 WebP, animated when `duration_ms` isn't 0.
#[derive(Clone, PartialEq, Eq)]
pub struct MadeSticker {
    /// The WebP.
    pub webp: Vec<u8>,
    /// One loop of an animated sticker, in milliseconds; 0 for a still one.
    pub duration_ms: u32,
}

impl std::fmt::Debug for MadeSticker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MadeSticker")
            .field("bytes", &self.webp.len())
            .field("duration_ms", &self.duration_ms)
            .finish()
    }
}

/// A checked sticker sound.
#[derive(Clone, PartialEq, Eq)]
pub struct StickerSound {
    /// `audio/mp4`, its metadata blanked.
    pub m4a: Vec<u8>,
    /// How long it plays.
    pub duration_ms: u32,
}

impl std::fmt::Debug for StickerSound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StickerSound")
            .field("bytes", &self.m4a.len())
            .field("duration_ms", &self.duration_ms)
            .finish()
    }
}

/// What a received animated sticker holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StickerAnimation {
    /// Its frames.
    pub frames: u32,
    /// One loop, in milliseconds.
    pub duration_ms: u32,
}

fn made_error(e: MakeError) -> CoreError {
    CoreError::Invalid(match e {
        MakeError::Unreadable => {
            "that couldn't be made into a sticker: use a video, GIF, PNG, WebP or JPEG"
        }
        MakeError::Empty => "there's nothing to see in it: the cut-out may have taken everything",
        MakeError::TooLarge => "it's too detailed for a sticker: try a shorter or simpler clip",
    })
}

fn sound_error(e: SoundError) -> CoreError {
    CoreError::Invalid(match e {
        SoundError::Unreadable => "that sound can't be used: record it again or pick another",
        SoundError::TooLong => "a sticker's sound lasts at most 10 seconds",
        SoundError::TooLarge => "that sound is too large for a sticker",
    })
}

/// A sound checked and its metadata blanked.
pub(crate) fn clean_sound(sound: &[u8]) -> Result<Vec<u8>, CoreError> {
    sticker_sound::clean(sound)
        .map(|s| s.m4a)
        .map_err(sound_error)
}

/// Checks a received sticker before a screen plays it: `None` for a still sticker, its frames
/// and length for an animated one within the bounds.
///
/// # Errors
/// [`CoreError::Invalid`] for anything else: the screen shows the sticker's emoji instead, and
/// never hands the file to a platform decoder.
pub fn sticker_animation(webp: &[u8]) -> Result<Option<StickerAnimation>, CoreError> {
    sticker_motion::check(webp)
        .map(|info| {
            info.map(|i| StickerAnimation {
                frames: i.frames,
                duration_ms: i.duration_ms,
            })
        })
        .map_err(made_error)
}

/// An animated sticker's frames as RGBA, decoded in pure Rust within
/// [`sticker_animation`]'s bounds, for screens whose platform can't play animated WebP.
///
/// # Errors
/// [`CoreError::Invalid`] for a still sticker or anything [`sticker_animation`] refuses.
pub fn sticker_frames(webp: &[u8]) -> Result<Vec<Frame>, CoreError> {
    sticker_motion::frames(webp).map_err(made_error)
}

impl Core {
    pub(crate) async fn off_thread<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, CoreError> {
        self.shared()
            .handle
            .clone()
            .spawn_blocking(work)
            .await
            .map_err(|_| CoreError::Invalid("making the sticker stopped"))
    }

    /// Makes frames the screen extracted from a video or Live Photo (each cut out on the
    /// device: transparent where the subject isn't) into an animated sticker.
    ///
    /// # Errors
    /// [`CoreError::Invalid`]: no frames, more than 60, frames of different sizes or over
    /// 1024 pixels a side, nothing visible, or too detailed to fit.
    pub async fn make_animated_sticker(
        &self,
        frames: Vec<Frame>,
        playback: Playback,
    ) -> Result<MadeSticker, CoreError> {
        self.off_thread(move || sticker_motion::animate(frames, playback))
            .await?
            .map(|a| MadeSticker {
                webp: a.webp,
                duration_ms: a.duration_ms,
            })
            .map_err(made_error)
    }

    /// Makes a picked file into a sticker: a GIF, APNG or animated WebP into an animated one
    /// (`playback` applied), a PNG, WebP, JPEG or one-frame GIF into a still one.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for anything else, outside the bounds, or too detailed.
    pub async fn import_sticker(
        &self,
        file: Vec<u8>,
        playback: Playback,
    ) -> Result<MadeSticker, CoreError> {
        self.off_thread(move || sticker_motion::import(&file, playback))
            .await?
            .map(|i| match i {
                sticker_motion::Imported::Still(s) => MadeSticker {
                    webp: s.webp,
                    duration_ms: 0,
                },
                sticker_motion::Imported::Animated(a) => MadeSticker {
                    webp: a.webp,
                    duration_ms: a.duration_ms,
                },
            })
            .map_err(made_error)
    }

    /// Gives a still sticker (or any picture) motion: a loop that starts at rest.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a picture that can't be made into a sticker.
    pub async fn animate_sticker(
        &self,
        picture: Vec<u8>,
        motion: Motion,
    ) -> Result<MadeSticker, CoreError> {
        self.off_thread(move || sticker_motion::motion(&picture, motion))
            .await?
            .map(|a| MadeSticker {
                webp: a.webp,
                duration_ms: a.duration_ms,
            })
            .map_err(made_error)
    }

    /// Checks a sound the screen recorded or took from a video (`audio/mp4`, at most 10 s) and
    /// blanks its metadata, before it is played back in the maker or kept.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for anything but one AAC track within the bounds.
    pub async fn check_sticker_sound(&self, sound: Vec<u8>) -> Result<StickerSound, CoreError> {
        self.off_thread(move || sticker_sound::clean(&sound))
            .await?
            .map(|s| StickerSound {
                m4a: s.m4a,
                duration_ms: s.duration_ms,
            })
            .map_err(sound_error)
    }

    /// A sticker someone sent (or a saved one) made again as this device would make it: an
    /// animation stays animated, and nothing of the file but its pictures survives.
    pub(crate) async fn remake_sticker(&self, picture: Vec<u8>) -> Result<MadeSticker, CoreError> {
        self.import_sticker(picture, Playback::default()).await
    }

    /// Adds a sticker made by [`Core::make_animated_sticker`], [`Core::import_sticker`],
    /// [`Core::animate_sticker`] or [`Core::make_sticker`] to a pack being made, with a sound
    /// if it has one. Returns its id in the pack.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a WebP that isn't a sticker, emoji or words out of bounds,
    /// a sound that isn't one, or past 60 stickers.
    pub async fn add_made_to_draft(
        &self,
        draft: [u8; 16],
        webp: Vec<u8>,
        sound: Option<Vec<u8>>,
        emoji: Vec<String>,
        description: String,
    ) -> Result<[u8; 16], CoreError> {
        let animation = sticker_animation(&webp)?;
        let most = if animation.is_some() {
            sticker_motion::MAX_ANIMATED
        } else {
            songbird_app_core::sticker_art::MAX_STICKER
        };
        if webp.len() > most {
            return Err(CoreError::Invalid("that sticker is too large"));
        }
        let made = MadeSticker {
            webp,
            duration_ms: animation.map_or(0, |a| a.duration_ms),
        };
        self.add_art_to_draft(draft, made, sound, emoji, description)
            .await
    }

    /// Gives a sticker in a pack being made a sound, or takes it away (`None`).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a sound that isn't one.
    pub async fn set_draft_sticker_sound(
        &self,
        draft: [u8; 16],
        sticker: [u8; 16],
        sound: Option<Vec<u8>>,
    ) -> Result<(), CoreError> {
        let sound = sound.map(|b| clean_sound(&b)).transpose()?;
        let s = self.session()?;
        s.actor
            .with(move |m| {
                m.store.set_draft_item_sound(
                    &draft,
                    &sticker,
                    sound.as_deref(),
                    crate::sticker_shelf::now_ms(),
                )
            })
            .await??;
        self.reload_shelf().await
    }

    /// The sound of a sticker in a pack being made.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a sticker with no sound.
    pub async fn draft_sticker_sound(
        &self,
        draft: [u8; 16],
        sticker: [u8; 16],
    ) -> Result<Vec<u8>, CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| m.store.draft_item_sound(&draft, &sticker))
            .await??
            .map(|b| b.to_vec())
            .ok_or(CoreError::Invalid("that sticker has no sound"))
    }
}
