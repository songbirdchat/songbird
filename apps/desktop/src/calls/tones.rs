//! The ringing of an incoming call: the chosen ringtone, one of the six bundled tones
//! the phones carry, played over and over on the default output until the call is answered,
//! declined or stops ringing. The core says which tone and whether to stay silent
//! (`Notice::tone`, `Notice::silent`); this only plays it.

use std::sync::Arc;

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};

/// The bundled ringtones, by the name the settings keep.
const TONES: [(&str, &[u8]); 6] = [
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

/// A WAV file's rate and its samples (16-bit mono, as the bundled tones are).
fn decode(wav: &[u8]) -> Option<(u32, Vec<i16>)> {
    if wav.get(..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut rate = 0u32;
    let mut at = 12;
    while let Some(head) = wav.get(at..at + 8) {
        let size =
            usize::try_from(u32::from_le_bytes([head[4], head[5], head[6], head[7]])).ok()?;
        let body = wav.get(at + 8..(at + 8 + size).min(wav.len()))?;
        match &head[..4] {
            b"fmt " => {
                rate = u32::from_le_bytes([
                    *body.get(4)?,
                    *body.get(5)?,
                    *body.get(6)?,
                    *body.get(7)?,
                ]);
            }
            b"data" => {
                let samples = body
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&pair| i16::from_le_bytes(pair))
                    .collect();
                return (rate > 0).then_some((rate, samples));
            }
            _ => {}
        }
        at += 8 + size + (size & 1);
    }
    None
}

/// The ringtone playing. Dropping it stops the sound.
pub struct Ring {
    _stream: cpal::Stream,
}

/// Plays the ringtone named `tone` in a loop, with a short rest between two rings. `None` when
/// the tone isn't one of the bundled ones or the system has no output to play it on.
pub fn ring(tone: &str) -> Option<Ring> {
    play(tone, 1.)
}

/// Plays the ringtone named `tone` in a loop at a third of its loudness: a call this account
/// asks this device to carry on ("Continue the call from …") rings softly.
pub fn soft(tone: &str) -> Option<Ring> {
    play(tone, 0.3)
}

fn play(tone: &str, gain: f32) -> Option<Ring> {
    let custom = songbird_session::sounds::valid_id(tone, true);
    let imported = custom
        .then(|| songbird_session::sounds::read(&crate::core::config::data_dir(), tone))
        .flatten();
    let fallback = if custom { "Songbird" } else { tone };
    let (rate, mut samples) = imported
        .as_deref()
        .and_then(decode)
        .or_else(|| decode(TONES.iter().find(|(name, _)| *name == fallback)?.1))?;
    // A rest of 1.2 s before the tone starts over.
    let rest = usize::try_from(rate).ok()? * 6 / 5;
    samples.extend(std::iter::repeat_n(0, rest));
    let samples: Arc<[i16]> = samples.into();

    let device = cpal::default_host().default_output_device()?;
    let config = device.default_output_config().ok()?;
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    let channels = usize::from(config.channels).max(1);
    // How far the tone moves for each frame the device plays.
    let step = f64::from(rate) / f64::from(config.sample_rate.0.max(1));
    let mut at = 0f64;
    // The tone's next frame as a float in -1..1, between two samples by a straight line.
    #[allow(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "an index into the tone and a fraction between two samples"
    )]
    let mut next = move || {
        let i = at as usize % samples.len();
        let j = (i + 1) % samples.len();
        let t = (at - at.floor()) as f32;
        at += step;
        if at >= samples.len() as f64 {
            at -= samples.len() as f64;
        }
        let (a, b) = (
            f32::from(samples[i]) / 32768.,
            f32::from(samples[j]) / 32768.,
        );
        (a + (b - a) * t) * gain
    };
    let failed = |e: cpal::StreamError| log::warn!("the ringtone's output: {e}");
    #[allow(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a sample in -1..1 scaled to the device's format"
    )]
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &config,
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                for frame in out.chunks_mut(channels) {
                    frame.fill(next());
                }
            },
            failed,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            &config,
            move |out: &mut [i16], _: &cpal::OutputCallbackInfo| {
                for frame in out.chunks_mut(channels) {
                    frame.fill((next() * 32767.) as i16);
                }
            },
            failed,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_output_stream(
            &config,
            move |out: &mut [u16], _: &cpal::OutputCallbackInfo| {
                for frame in out.chunks_mut(channels) {
                    frame.fill(((next() + 1.) * 32767.5) as u16);
                }
            },
            failed,
            None,
        ),
        other => {
            log::warn!("the ringtone can't be played as {other:?}");
            return None;
        }
    }
    .map_err(|e| log::warn!("the ringtone couldn't start: {e}"))
    .ok()?;
    stream
        .play()
        .map_err(|e| log::warn!("the ringtone couldn't play: {e}"))
        .ok()?;
    Some(Ring { _stream: stream })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bundled_ringtone_decodes() {
        for (name, wav) in TONES {
            let (rate, samples) = decode(wav).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(rate, 22_050, "{name}");
            assert!(samples.len() > 22_050, "{name}");
            assert!(samples.iter().any(|s| s.unsigned_abs() > 1000), "{name}");
        }
    }

    #[test]
    fn the_settings_name_every_bundled_tone() {
        for tone in songbird_session::RINGTONES {
            assert!(
                tone == "None" || TONES.iter().any(|(name, _)| *name == tone),
                "{tone}"
            );
        }
    }
}
