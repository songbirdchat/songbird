//! A sticker's sound (D-0329).
//!
//! A sound sticker is a still or animated sticker with a short sound beside it: AAC in an MP4
//! container (`audio/mp4`, what both phones already record voice messages in and every screen
//! plays). The screens record it (at most [`MAX_RECORDED_MS`]) or take it from a video, trim
//! it and encode it; [`clean`] then checks it before it goes into a message or a pack. It
//! reads the container's boxes with every size bounded, takes exactly one AAC audio track of
//! at most [`MAX_SOUND_MS`], and, in place so the sample offsets stay right, blanks what could
//! identify the sender: metadata boxes become `free` space of zeros and the creation and
//! modification times become 0. The audio itself is never decoded here: the screens' players
//! do that, and the desktop's in pure Rust.

/// The largest sound, in bytes (WhatsApp's 256 KB).
pub const MAX_SOUND: usize = 256 * 1024;
/// The longest sound, in milliseconds (WhatsApp's 10 s, for packs made elsewhere).
pub const MAX_SOUND_MS: u32 = 10_000;
/// The longest sound the screens record or keep from a video.
pub const MAX_RECORDED_MS: u32 = 5_000;
/// The media type of every sticker sound.
pub const CONTENT_TYPE: &str = "audio/mp4";
/// Leeway over [`MAX_SOUND_MS`] for encoder priming and padding.
const SLACK_MS: u64 = 250;
/// The most boxes read, and how deep.
const MAX_BOXES: usize = 1_024;
const MAX_DEPTH: usize = 10;

/// Why a sound was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SoundError {
    /// Not an MP4 of one AAC audio track, or outside the bounds.
    #[error("unreadable")]
    Unreadable,
    /// Longer than [`MAX_SOUND_MS`].
    #[error("too long")]
    TooLong,
    /// Larger than [`MAX_SOUND`].
    #[error("too large")]
    TooLarge,
}

impl From<SoundError> for crate::Error {
    fn from(_: SoundError) -> Self {
        Self::Malformed
    }
}

/// A checked sticker sound.
#[derive(Clone, PartialEq, Eq)]
pub struct Sound {
    /// The MP4, metadata blanked.
    pub m4a: Vec<u8>,
    /// How long it plays.
    pub duration_ms: u32,
}

impl std::fmt::Debug for Sound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sound")
            .field("bytes", &self.m4a.len())
            .field("duration_ms", &self.duration_ms)
            .finish()
    }
}

/// Boxes whose children are boxes.
const CONTAINERS: [&[u8; 4]; 7] = [
    b"moov", b"trak", b"mdia", b"minf", b"stbl", b"edts", b"dinf",
];
/// Boxes that carry metadata (titles, the encoder, places, XMP): blanked wherever they are.
const METADATA: [&[u8; 4]; 6] = [b"udta", b"meta", b"uuid", b"XMP_", b"ID32", b"ilst"];
/// Everything else allowed at the top.
const TOP: [&[u8; 4]; 5] = [b"ftyp", b"moov", b"mdat", b"free", b"skip"];

#[derive(Default)]
struct Found {
    boxes: usize,
    moov: usize,
    mdat: usize,
    tracks: usize,
    audio_tracks: usize,
    aac: usize,
    /// The audio track's length, in its own time scale.
    media: Option<(u32, u64)>,
}

/// Checks a sticker's sound and blanks its metadata.
///
/// # Errors
/// [`SoundError::TooLarge`], [`SoundError::TooLong`], or [`SoundError::Unreadable`] for
/// anything but an MP4 holding exactly one AAC audio track and nothing fragmented.
pub fn clean(file: &[u8]) -> Result<Sound, SoundError> {
    if file.len() > MAX_SOUND {
        return Err(SoundError::TooLarge);
    }
    if file.get(4..8) != Some(b"ftyp") {
        return Err(SoundError::Unreadable);
    }
    let mut m4a = file.to_vec();
    let mut found = Found::default();
    let end = m4a.len();
    walk(&mut m4a, 0, end, 0, &mut found)?;
    let one = |n: usize| n == 1;
    if !(one(found.moov)
        && found.mdat >= 1
        && one(found.tracks)
        && one(found.audio_tracks)
        && one(found.aac))
    {
        return Err(SoundError::Unreadable);
    }
    let (scale, length) = found.media.ok_or(SoundError::Unreadable)?;
    if scale == 0 || length == 0 {
        return Err(SoundError::Unreadable);
    }
    let ms = length.saturating_mul(1_000) / u64::from(scale);
    if ms > u64::from(MAX_SOUND_MS) + SLACK_MS {
        return Err(SoundError::TooLong);
    }
    let duration_ms = u32::try_from(ms.min(u64::from(MAX_SOUND_MS))).unwrap_or(MAX_SOUND_MS);
    Ok(Sound { m4a, duration_ms })
}

fn be32(b: &[u8], at: usize) -> Result<u32, SoundError> {
    let bytes = b.get(at..at + 4).ok_or(SoundError::Unreadable)?;
    Ok(u32::from_be_bytes(
        bytes.try_into().map_err(|_| SoundError::Unreadable)?,
    ))
}

fn be64(b: &[u8], at: usize) -> Result<u64, SoundError> {
    let bytes = b.get(at..at + 8).ok_or(SoundError::Unreadable)?;
    Ok(u64::from_be_bytes(
        bytes.try_into().map_err(|_| SoundError::Unreadable)?,
    ))
}

fn zero(b: &mut [u8], from: usize, to: usize) -> Result<(), SoundError> {
    b.get_mut(from..to).ok_or(SoundError::Unreadable)?.fill(0);
    Ok(())
}

/// Reads the boxes in `from..to`, `depth` levels down.
fn walk(
    b: &mut [u8],
    mut at: usize,
    to: usize,
    depth: usize,
    found: &mut Found,
) -> Result<(), SoundError> {
    if depth > MAX_DEPTH {
        return Err(SoundError::Unreadable);
    }
    while at < to {
        found.boxes += 1;
        if found.boxes > MAX_BOXES || to - at < 8 {
            return Err(SoundError::Unreadable);
        }
        let size = be32(b, at)?;
        let kind: [u8; 4] = b
            .get(at + 4..at + 8)
            .and_then(|k| k.try_into().ok())
            .ok_or(SoundError::Unreadable)?;
        let (len, header) = match size {
            0 if depth == 0 => (to - at, 8),
            0 => return Err(SoundError::Unreadable),
            1 => (
                usize::try_from(be64(b, at + 8)?).map_err(|_| SoundError::Unreadable)?,
                16,
            ),
            n => (usize::try_from(n).map_err(|_| SoundError::Unreadable)?, 8),
        };
        let end = at.checked_add(len).ok_or(SoundError::Unreadable)?;
        if len < header || end > to {
            return Err(SoundError::Unreadable);
        }
        let body = at + header;
        if METADATA.contains(&&kind) {
            // Blanked where it stands: offsets elsewhere stay right.
            if header != 8 {
                return Err(SoundError::Unreadable);
            }
            b.get_mut(at + 4..at + 8)
                .ok_or(SoundError::Unreadable)?
                .copy_from_slice(b"free");
            zero(b, body, end)?;
        } else if depth == 0 && !TOP.contains(&&kind) {
            return Err(SoundError::Unreadable);
        } else if CONTAINERS.contains(&&kind) {
            match &kind {
                b"moov" => found.moov += 1,
                b"trak" => found.tracks += 1,
                _ => {}
            }
            walk(b, body, end, depth + 1, found)?;
        } else {
            leaf(b, kind, body, end, depth, found)?;
        }
        at = end;
    }
    Ok(())
}

/// What a box that holds no boxes says, and its times blanked.
fn leaf(
    b: &mut [u8],
    kind: [u8; 4],
    body: usize,
    end: usize,
    depth: usize,
    found: &mut Found,
) -> Result<(), SoundError> {
    let version = *b.get(body).ok_or(SoundError::Unreadable)?;
    // The creation and modification times of mvhd, tkhd and mdhd: when it was recorded.
    let times = if version == 1 { 16 } else { 8 };
    match &kind {
        b"mdat" if depth == 0 => found.mdat += 1,
        b"mvhd" | b"tkhd" => zero(b, body + 4, body + 4 + times)?,
        b"mdhd" => {
            zero(b, body + 4, body + 4 + times)?;
            let at = body + 4 + times;
            let scale = be32(b, at)?;
            let length = if version == 1 {
                be64(b, at + 4)?
            } else {
                u64::from(be32(b, at + 4)?)
            };
            found.media = Some((scale, length));
        }
        b"hdlr" => {
            if b.get(body + 8..body + 12) == Some(b"soun") {
                found.audio_tracks += 1;
            }
        }
        b"stsd" => {
            // The first sample entry's format: AAC is `mp4a`.
            if be32(b, body + 4)? != 1 {
                return Err(SoundError::Unreadable);
            }
            if b.get(body + 12..body + 16) == Some(b"mp4a") {
                found.aac += 1;
            }
        }
        _ => {}
    }
    if body > end {
        return Err(SoundError::Unreadable);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::indexing_slicing,
        clippy::many_single_char_names,
        reason = "tests"
    )]
    use super::*;

    /// 1.5 s of a 660 Hz tone, AAC at 48 kb/s, by macOS `afconvert` (which writes `udta`).
    const TONE: &[u8] = include_bytes!("testdata/tone.m4a");

    fn find(b: &[u8], kind: [u8; 4]) -> Option<usize> {
        b.windows(4).position(|w| w == kind).map(|p| p - 4)
    }

    #[test]
    fn a_recording_is_checked_and_blanked() {
        let sound = clean(TONE).unwrap();
        assert_eq!(sound.m4a.len(), TONE.len());
        assert!(
            (1_450..=1_600).contains(&sound.duration_ms),
            "{}",
            sound.duration_ms
        );
        // The metadata is free space of zeros, and nothing else moved.
        assert!(find(&sound.m4a, *b"udta").is_none());
        let at = find(TONE, *b"udta").unwrap();
        let len = usize::try_from(be32(TONE, at).unwrap()).unwrap();
        assert_eq!(&sound.m4a[at + 4..at + 8], b"free");
        assert!(sound.m4a[at + 8..at + len].iter().all(|&b| b == 0));
        let mdat = find(TONE, *b"mdat").unwrap();
        assert_eq!(sound.m4a[mdat..], TONE[mdat..]);
        // The times are gone.
        for kind in [*b"mvhd", *b"tkhd", *b"mdhd"] {
            let at = find(&sound.m4a, kind).unwrap() + 8;
            assert!(sound.m4a[at + 4..at + 12].iter().all(|&b| b == 0));
        }
        // Clean again: the same.
        assert_eq!(clean(&sound.m4a).unwrap(), sound);
        assert!(!format!("{sound:?}").contains('['));
    }

    /// The tone with the `mdhd` length set to `length` in its own time scale.
    fn with_length(length: u32) -> Vec<u8> {
        let mut b = TONE.to_vec();
        let at = find(&b, *b"mdhd").unwrap() + 8;
        assert_eq!(b[at], 0, "version 0");
        b[at + 16..at + 20].copy_from_slice(&length.to_be_bytes());
        b
    }

    #[test]
    fn bounds_are_enforced() {
        assert_eq!(clean(&[]), Err(SoundError::Unreadable));
        assert_eq!(clean(b"RIFF....WAVE"), Err(SoundError::Unreadable));
        assert_eq!(clean(&vec![0; MAX_SOUND + 1]), Err(SoundError::TooLarge));
        let at = find(TONE, *b"mdhd").unwrap() + 8;
        let scale = be32(TONE, at + 12).unwrap();
        assert_eq!(clean(&with_length(scale * 11)), Err(SoundError::TooLong));
        assert!(clean(&with_length(scale * 10)).is_ok());
        assert_eq!(clean(&with_length(0)), Err(SoundError::Unreadable));
        // A video track instead of audio.
        let mut video = TONE.to_vec();
        let h = find(&video, *b"hdlr").unwrap() + 8;
        video[h + 8..h + 12].copy_from_slice(b"vide");
        assert_eq!(clean(&video), Err(SoundError::Unreadable));
        // Another codec.
        let mut opus = TONE.to_vec();
        let s = find(&opus, *b"mp4a").unwrap() + 4;
        opus[s..s + 4].copy_from_slice(b"Opus");
        assert_eq!(clean(&opus), Err(SoundError::Unreadable));
        // A fragmented file (an unknown box at the top).
        let mut fragmented = TONE.to_vec();
        let f = find(&fragmented, *b"free").unwrap();
        fragmented[f + 4..f + 8].copy_from_slice(b"moof");
        assert_eq!(clean(&fragmented), Err(SoundError::Unreadable));
        // Two tracks.
        let mut two = TONE.to_vec();
        let t = find(&two, *b"trak").unwrap();
        let len = usize::try_from(be32(&two, t).unwrap()).unwrap();
        let track = two[t..t + len].to_vec();
        two.splice(t..t, track);
        let moov = find(&two, *b"moov").unwrap();
        let grown = be32(&two, moov).unwrap() + u32::try_from(len).unwrap();
        two[moov..moov + 4].copy_from_slice(&grown.to_be_bytes());
        assert_eq!(clean(&two), Err(SoundError::Unreadable));
        // A box longer than its parent.
        let mut long = TONE.to_vec();
        let m = find(&long, *b"mvhd").unwrap();
        long[m..m + 4].copy_from_slice(&0x00ff_ffff_u32.to_be_bytes());
        assert_eq!(clean(&long), Err(SoundError::Unreadable));
    }

    #[test]
    fn corrupted_sounds_never_panic() {
        let mut seed = 0x1234_5678_u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for _ in 0..2_000 {
            let mut b = TONE.to_vec();
            match next() % 3 {
                0 => {
                    for _ in 0..=(next() % 6) {
                        let at = usize::try_from(next()).unwrap() % 1_200;
                        b[at] = next().to_le_bytes()[0];
                    }
                }
                1 => b.truncate(usize::try_from(next()).unwrap() % b.len()),
                _ => {
                    let at = usize::try_from(next()).unwrap() % 1_200;
                    let v = [0, 1, 7, 8, 16, 0x7fff_ffff, u32::MAX]
                        [usize::try_from(next()).unwrap() % 7];
                    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
                }
            }
            if let Ok(sound) = clean(&b) {
                assert!(sound.duration_ms <= MAX_SOUND_MS);
                assert_eq!(sound.m4a.len(), b.len());
            }
        }
    }
}
