//! Songbird's own tones (NSH's `sounds.rs`): the sounds the settings name, carried in the
//! app and played through the computer's default output. The tone pages preview them; a
//! notification or a ringing call plays the one the core names.

use std::cell::RefCell;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// Each tone: its name in the settings and its sound (16-bit PCM in a WAV file).
const TONES: [(&str, &[u8]); 10] = [
    ("Chirp", include_bytes!("../../assets/sounds/chirp.wav")),
    ("Tweet", include_bytes!("../../assets/sounds/tweet.wav")),
    ("Flutter", include_bytes!("../../assets/sounds/flutter.wav")),
    ("Pip", include_bytes!("../../assets/sounds/pip.wav")),
    (
        "Songbird",
        include_bytes!("../../assets/sounds/songbird.wav"),
    ),
    (
        "Dawn chorus",
        include_bytes!("../../assets/sounds/dawn_chorus.wav"),
    ),
    ("Robin", include_bytes!("../../assets/sounds/robin.wav")),
    ("Wren", include_bytes!("../../assets/sounds/wren.wav")),
    ("Skylark", include_bytes!("../../assets/sounds/skylark.wav")),
    (
        "Nightingale",
        include_bytes!("../../assets/sounds/nightingale.wav"),
    ),
];

thread_local! {
    /// The tone playing now: the stream lives on the main thread, and a new tone ends it.
    static PLAYING: RefCell<Option<cpal::Stream>> = const { RefCell::new(None) };
}

/// A tone's samples and how many there are a second.
struct Pcm {
    rate: u32,
    samples: Vec<f32>,
}

/// Reads a WAV file of 16-bit PCM; with more than one channel, the first.
fn decode(wav: &[u8]) -> Option<Pcm> {
    if wav.get(..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut format, mut data) = (12usize, None, None);
    while let Some(head) = wav.get(at..at + 8) {
        let size = usize::try_from(u32::from_le_bytes(head.get(4..8)?.try_into().ok()?)).ok()?;
        let body = wav.get(at + 8..(at + 8).checked_add(size)?.min(wav.len()))?;
        match head.get(..4)? {
            b"fmt " => format = Some(body),
            b"data" => data = Some(body),
            _ => {}
        }
        // Chunks are padded to an even length.
        at = at.checked_add(8 + size + (size & 1))?;
    }
    let (format, data) = (format?, data?);
    let pcm = u16::from_le_bytes(format.get(..2)?.try_into().ok()?);
    let channels = usize::from(u16::from_le_bytes(format.get(2..4)?.try_into().ok()?));
    let rate = u32::from_le_bytes(format.get(4..8)?.try_into().ok()?);
    let bits = u16::from_le_bytes(format.get(14..16)?.try_into().ok()?);
    if pcm != 1 || bits != 16 || channels == 0 || rate == 0 {
        return None;
    }
    let samples = data
        .chunks_exact(2 * channels)
        .filter_map(|frame| {
            Some(f32::from(i16::from_le_bytes(frame.get(..2)?.try_into().ok()?)) / 32_768.)
        })
        .collect();
    Some(Pcm { rate, samples })
}

/// A tone being played: where it is, and how far each output frame moves it.
struct Voice {
    samples: Vec<f32>,
    at: f64,
    step: f64,
}

impl Voice {
    /// The next output sample: between the two source samples around the place, then silence.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a place in a short sound: far inside every range"
    )]
    fn next(&mut self) -> f32 {
        let i = self.at as usize;
        let part = (self.at - i as f64) as f32;
        self.at += self.step;
        match (self.samples.get(i), self.samples.get(i + 1)) {
            (Some(a), Some(b)) => a + (b - a) * part,
            (Some(a), None) => *a,
            _ => 0.,
        }
    }

    /// Fills `out` (frames of `channels` samples) with the tone, the same on every channel.
    fn fill<T>(&mut self, out: &mut [T], channels: usize, convert: impl Fn(f32) -> T)
    where
        T: Copy,
    {
        for frame in out.chunks_mut(channels.max(1)) {
            let sample = convert(self.next());
            frame.fill(sample);
        }
    }
}

/// The file the tone `name` is carried in, as the macOS bundle's resources hold it
/// ("Dawn chorus" is `dawn_chorus.wav`): the system plays it as a notification's sound.
#[must_use]
pub fn file(name: &str) -> Option<String> {
    let name = if songbird_session::sounds::valid_id(name, false)
        && !songbird_session::sounds::path(&crate::core::config::data_dir(), name)
            .is_some_and(|p| p.is_file())
    {
        "Chirp"
    } else {
        name
    };
    has(name).then(|| format!("{}.wav", name.to_lowercase().replace(' ', "_")))
}

/// Whether the settings' tone `name` has a sound (`None` has none).
#[must_use]
pub fn has(name: &str) -> bool {
    TONES.iter().any(|(n, _)| *n == name)
        || songbird_session::sounds::valid_id(name, false)
        || songbird_session::sounds::valid_id(name, true)
}

/// Plays the tone `name` once, in place of the one playing. Answers whether it started: no
/// when the name has no sound or the computer has no output to play it on. Call it on the
/// main thread.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a sample within -1 to 1, scaled to the output's own range"
)]
pub fn play(name: &str) -> bool {
    stop();
    let local = songbird_session::sounds::read(&crate::core::config::data_dir(), name);
    let fallback = if songbird_session::sounds::valid_id(name, false) {
        "Chirp"
    } else if songbird_session::sounds::valid_id(name, true) {
        "Songbird"
    } else {
        name
    };
    let Some(pcm) = local.as_deref().and_then(decode).or_else(|| {
        TONES
            .iter()
            .find(|(n, _)| *n == fallback)
            .and_then(|(_, wav)| decode(wav))
    }) else {
        return false;
    };
    let Some(device) = cpal::default_host().default_output_device() else {
        return false;
    };
    let Ok(supported) = device.default_output_config() else {
        return false;
    };
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let channels = usize::from(config.channels);
    let mut voice = Voice {
        samples: pcm.samples,
        at: 0.,
        step: f64::from(pcm.rate) / f64::from(config.sample_rate.0.max(1)),
    };
    let failed = |e: cpal::StreamError| log::warn!("tone: {e}");
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &config,
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| voice.fill(out, channels, |s| s),
            failed,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            &config,
            move |out: &mut [i16], _: &cpal::OutputCallbackInfo| {
                voice.fill(out, channels, |s| (s.clamp(-1., 1.) * 32_767.) as i16);
            },
            failed,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_output_stream(
            &config,
            move |out: &mut [u16], _: &cpal::OutputCallbackInfo| {
                voice.fill(out, channels, |s| {
                    ((s.clamp(-1., 1.) + 1.) * 32_767.5) as u16
                });
            },
            failed,
            None,
        ),
        other => {
            log::warn!("tone: the output's sample format {other:?} isn't played");
            return false;
        }
    };
    let Ok(stream) = stream else {
        return false;
    };
    if stream.play().is_err() {
        return false;
    }
    PLAYING.with_borrow_mut(|playing| *playing = Some(stream));
    true
}

/// Stops the tone [`play`] started.
pub fn stop() {
    PLAYING.with_borrow_mut(|playing| *playing = None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use songbird_session::{MESSAGE_TONES, RINGTONES};

    #[test]
    fn every_tone_names_the_file_the_bundle_carries() {
        let sounds = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/sounds");
        for (name, wav) in TONES {
            let file = file(name).unwrap();
            assert_eq!(
                std::fs::read(sounds.join(&file)).unwrap(),
                wav,
                "{name}: {file}"
            );
        }
        assert_eq!(file("None"), None);
    }

    #[test]
    fn every_tone_in_the_settings_has_a_sound_that_reads() {
        for tone in MESSAGE_TONES.iter().chain(RINGTONES.iter()) {
            if *tone == "None" {
                assert!(!has(tone));
                continue;
            }
            let (_, wav) = TONES.iter().find(|(n, _)| n == tone).unwrap();
            let pcm = decode(wav).unwrap();
            assert_eq!(pcm.rate, 22_050, "{tone}");
            assert!(pcm.samples.len() > 2_000, "{tone}");
            assert!(
                pcm.samples.iter().any(|s| s.abs() > 0.05),
                "{tone} is silent"
            );
        }
    }

    #[test]
    fn a_voice_plays_through_and_then_is_silent() {
        let mut voice = Voice {
            samples: vec![0., 1.],
            at: 0.,
            step: 0.5,
        };
        let mut out = [9f32; 10];
        voice.fill(&mut out, 2, |s| s);
        assert_eq!(out, [0., 0., 0.5, 0.5, 1., 1., 1., 1., 0., 0.]);
    }

    #[test]
    fn what_is_not_a_wav_file_is_refused() {
        assert!(decode(b"RIFF").is_none());
        assert!(decode(b"not a sound at all, only words").is_none());
    }
}
