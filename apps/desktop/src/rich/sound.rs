//! Sound a message carries, played: a voice message (AAC in `.m4a` from a phone, WAV from a
//! desktop) or a sound sticker. Symphonia decodes it in Rust, so audio that other people sent
//! never reaches a platform decoder; cpal plays the samples on the default output.
//!
//! Faster playback keeps the voice's pitch: the samples are stretched in time (overlapping
//! windows, each placed where it best continues the last), not played at a higher rate.

use std::io::Cursor;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// The longest sound that is decoded: a voice message is at most ten minutes; twice that is
/// room for a sound someone crafted to be long.
const MAX_SECONDS: usize = 20 * 60;

/// Decoded sound: one channel, samples from -1 to 1.
#[derive(Clone)]
pub struct Clip {
    pub samples: Arc<Vec<f32>>,
    pub rate: u32,
}

impl Clip {
    /// Its length in seconds.
    #[cfg(test)]
    #[allow(clippy::cast_precision_loss, reason = "a length for a clock")]
    pub fn secs(&self) -> f32 {
        self.samples.len() as f32 / self.rate.max(1) as f32
    }
}

/// Decodes encoded sound to one channel; `None` when it isn't sound this app plays.
pub fn decode(bytes: Vec<u8>) -> Option<Clip> {
    let stream = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .ok()?;
    let track = format.default_track(TrackType::Audio)?;
    let id = track.id;
    let params = track.codec_params.as_ref()?.audio()?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .ok()?;
    let mut samples: Vec<f32> = Vec::new();
    let mut rate = 0_u32;
    let mut frame: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) | Err(Error::IoError(_)) => break,
            Err(_) => return None,
        };
        if packet.track_id != id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            // One bad packet is skipped; a broken stream ends the sound there.
            Err(Error::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let channels = decoded.spec().channels().count().max(1);
        rate = decoded.spec().rate();
        frame.clear();
        decoded.copy_to_vec_interleaved(&mut frame);
        #[allow(clippy::cast_precision_loss, reason = "a handful of channels")]
        samples.extend(
            frame
                .chunks_exact(channels)
                .map(|f| f.iter().sum::<f32>() / channels as f32),
        );
        if samples.len() > MAX_SECONDS * rate.max(1) as usize {
            break;
        }
    }
    if samples.is_empty() || rate == 0 {
        return None;
    }
    Some(Clip {
        samples: Arc::new(samples),
        rate,
    })
}

/// The clip `speed` times faster at the same pitch (speed above 1).
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "sample positions"
)]
pub fn stretch(clip: &Clip, speed: f32) -> Clip {
    if (speed - 1.).abs() < 0.01 {
        return clip.clone();
    }
    let source = &clip.samples;
    // A 40 ms window, moved half its length in the output and `speed` times that in the
    // source; each is slid up to 10 ms to where it lines up with what was written.
    let window = (clip.rate as usize * 40 / 1000).max(64) & !1;
    let hop_out = window / 2;
    let hop_in = hop_out as f32 * speed;
    let reach = (clip.rate as usize / 100).max(8);
    if source.len() < window * 3 {
        return clip.clone();
    }
    let hann: Vec<f32> = (0..window)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / window as f32).cos())
        .collect();
    let frames = ((source.len() - window - reach) as f32 / hop_in) as usize;
    let mut out = vec![0_f32; frames * hop_out + window];
    // Where the last window would have gone on naturally: the next one is matched to it.
    let mut natural = 0_usize;
    for frame in 0..frames {
        let ideal = (frame as f32 * hop_in) as usize;
        let mut best = ideal;
        if frame > 0 {
            let lo = ideal.saturating_sub(reach);
            let hi = (ideal + reach).min(source.len() - window);
            let mut best_score = f32::MIN;
            let mut at = lo;
            while at <= hi {
                // Every fourth sample tells well enough where the waves line up.
                let mut score = 0_f32;
                let mut i = 0;
                while i < hop_out {
                    score += source[at + i] * source[natural + i];
                    i += 4;
                }
                if score > best_score {
                    best_score = score;
                    best = at;
                }
                at += 2;
            }
        }
        let to = frame * hop_out;
        for i in 0..window {
            out[to + i] += source[best + i] * hann[i];
        }
        natural = (best + hop_out).min(source.len() - window);
    }
    Clip {
        samples: Arc::new(out),
        rate: clip.rate,
    }
}

struct Shared {
    clip: Clip,
    /// The next sample, in the clip's own rate.
    at: f64,
    /// Source samples per output sample.
    step: f64,
    playing: bool,
    ended: bool,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    /// The next sample for the device, or silence.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "sample positions"
    )]
    fn next(&mut self) -> f32 {
        if !self.playing || self.ended {
            return 0.;
        }
        let samples = &self.clip.samples;
        let i = self.at as usize;
        if i + 1 >= samples.len() {
            self.ended = true;
            self.playing = false;
            return 0.;
        }
        let part = (self.at - i as f64) as f32;
        let value = samples[i] * (1. - part) + samples[i + 1] * part;
        self.at += self.step;
        value
    }
}

/// A clip on the default output. It stays on the thread that made it; dropping it stops the
/// sound.
pub struct Player {
    stream: cpal::Stream,
    shared: Arc<Mutex<Shared>>,
}

impl Player {
    /// Starts `clip` at `from` seconds; `None` when this computer has no sound output.
    pub fn start(clip: Clip, from: f32) -> Option<Self> {
        let device = cpal::default_host().default_output_device()?;
        let supported = device.default_output_config().ok()?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let channels = usize::from(config.channels).max(1);
        let shared = Arc::new(Mutex::new(Shared {
            at: f64::from(from.max(0.)) * f64::from(clip.rate),
            step: f64::from(clip.rate) / f64::from(config.sample_rate.0.max(1)),
            clip,
            playing: true,
            ended: false,
        }));
        let failed = |e: cpal::StreamError| log::warn!("sound output: {e}");
        let s = Arc::clone(&shared);
        let stream = match format {
            cpal::SampleFormat::F32 => device.build_output_stream(
                &config,
                move |out: &mut [f32], _| {
                    let mut g = lock(&s);
                    for frame in out.chunks_mut(channels) {
                        frame.fill(g.next());
                    }
                },
                failed,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_output_stream(
                &config,
                move |out: &mut [i16], _| {
                    let mut g = lock(&s);
                    for frame in out.chunks_mut(channels) {
                        #[allow(
                            clippy::cast_possible_truncation,
                            reason = "clamped to the sample's range"
                        )]
                        frame.fill((g.next().clamp(-1., 1.) * 32_767.) as i16);
                    }
                },
                failed,
                None,
            ),
            cpal::SampleFormat::U16 => device.build_output_stream(
                &config,
                move |out: &mut [u16], _| {
                    let mut g = lock(&s);
                    for frame in out.chunks_mut(channels) {
                        #[allow(
                            clippy::cast_possible_truncation,
                            clippy::cast_sign_loss,
                            reason = "clamped to the sample's range"
                        )]
                        frame.fill(((g.next().clamp(-1., 1.) + 1.) * 32_767.5) as u16);
                    }
                },
                failed,
                None,
            ),
            other => {
                log::warn!("sound output: sample format {other:?}");
                return None;
            }
        }
        .map_err(|e| log::warn!("sound output: {e}"))
        .ok()?;
        stream
            .play()
            .map_err(|e| log::warn!("sound output: {e}"))
            .ok()?;
        Some(Self { stream, shared })
    }

    /// Pauses, keeping the place.
    pub fn pause(&self) {
        lock(&self.shared).playing = false;
        let _paused = self.stream.pause();
    }

    /// Goes on from the place.
    pub fn resume(&self) {
        let mut g = lock(&self.shared);
        if !g.ended {
            g.playing = true;
            drop(g);
            let _playing = self.stream.play();
        }
    }

    /// Whether sound is coming out now.
    pub fn playing(&self) -> bool {
        lock(&self.shared).playing
    }

    /// Whether the clip played to its end.
    pub fn ended(&self) -> bool {
        lock(&self.shared).ended
    }

    /// The place, in seconds of this clip.
    #[allow(clippy::cast_possible_truncation, reason = "seconds for a clock")]
    pub fn at(&self) -> f32 {
        let g = lock(&self.shared);
        (g.at / f64::from(g.clip.rate.max(1))) as f32
    }

    /// Swaps in another clip (the same sound at another speed), at `from` seconds of it.
    pub fn swap(&self, clip: Clip, from: f32) {
        let mut g = lock(&self.shared);
        let device_rate = f64::from(g.clip.rate) / g.step;
        g.step = f64::from(clip.rate) / device_rate;
        g.at = f64::from(from.max(0.)) * f64::from(clip.rate);
        g.clip = clip;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, secs: f32, hz: f32) -> Clip {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "a test tone"
        )]
        let samples = (0..(rate as f32 * secs) as usize)
            .map(|i| (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin() * 0.5)
            .collect();
        Clip {
            samples: Arc::new(samples),
            rate,
        }
    }

    #[test]
    fn a_wav_decodes_to_its_samples() {
        let pcm: Vec<i16> = (0..16_000).map(|i| ((i % 100) * 300) as i16).collect();
        let wav = songbird_recorder::wav(&pcm);
        let clip = decode(wav).expect("a WAV decodes");
        assert_eq!(clip.rate, 16_000);
        assert_eq!(clip.samples.len(), 16_000);
        assert!((clip.secs() - 1.).abs() < 0.01);
        assert!(decode(b"not sound at all".to_vec()).is_none());
    }

    #[test]
    fn stretching_shortens_and_keeps_the_pitch() {
        let clip = tone(16_000, 2., 220.);
        let fast = stretch(&clip, 2.);
        let ratio = fast.secs() / clip.secs();
        assert!((0.45..0.55).contains(&ratio), "half as long, got {ratio}");
        // The pitch holds: the tone still crosses zero 440 times a second.
        let crossings = fast
            .samples
            .windows(2)
            .filter(|w| w[0] <= 0. && w[1] > 0.)
            .count();
        #[allow(clippy::cast_precision_loss, reason = "a count")]
        let hz = crossings as f32 / fast.secs();
        assert!((200.0..240.0).contains(&hz), "220 Hz, got {hz}");
        assert_eq!(stretch(&clip, 1.).samples.len(), clip.samples.len());
    }
}
