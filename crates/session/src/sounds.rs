//! Device-local personal audio. Settings contain only random, strictly parsed handles.
use crate::{Core, CoreError, wire};
use std::{
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
};
use symphonia::core::{
    codecs::audio::AudioDecoderOptions,
    formats::{FormatOptions, TrackType, probe::Hint},
    io::{MediaSourceStream, MediaSourceStreamOptions},
    meta::MetadataOptions,
};
const MAX: usize = 12 * 1024 * 1024;
const INVALID: CoreError = CoreError::Invalid("choose a WAV, MP3 or M4A audio file up to 12 MB");
const STORAGE: CoreError = CoreError::Invalid("could not save the sound on this device");
fn prefix(ring: bool) -> &'static str {
    if ring { "sbring-" } else { "sbmsg-" }
}

/// Accept no user-chosen filenames in the settings or filesystem paths.
#[must_use]
pub fn valid_id(id: &str, ring: bool) -> bool {
    id.strip_prefix(prefix(ring)).is_some_and(|s| {
        s.len() == 32
            && s.bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
    })
}
fn directory(root: &Path) -> PathBuf {
    // iOS also resolves notification sounds under the shared app group.
    if cfg!(target_os = "ios")
        && root.ends_with("Songbird")
        && let Some(base) = root.parent()
    {
        return base.join("Library/Sounds");
    }
    root.join("sounds")
}
/// Resolve a local sound only when its key has the correct shape.
#[must_use]
pub fn path(root: &Path, id: &str) -> Option<PathBuf> {
    if !valid_id(id, false) && !valid_id(id, true) {
        return None;
    }
    // macOS resolves background alerts from the user's Library/Sounds. Keep titles
    // and ringtones private, and never redirect portable/test data directories.
    if cfg!(target_os = "macos")
        && valid_id(id, false)
        && root.ends_with("Library/Application Support/chat.songbird.app")
    {
        return Some(
            root.parent()?
                .parent()?
                .join("Sounds")
                .join(format!("{id}.wav")),
        );
    }
    Some(directory(root).join(format!("{id}.wav")))
}
/// Return a bounded, ordinary file for playback.
#[must_use]
pub fn read(root: &Path, id: &str) -> Option<Vec<u8>> {
    let path = path(root, id)?;
    let st = fs::symlink_metadata(&path).ok()?;
    if !st.is_file() || st.len() > 3_000_000 {
        return None;
    }
    fs::read(path).ok()
}
/// The local name of an imported sound. Missing files use the platform fallback.
#[must_use]
pub fn display_title(root: &Path, id: &str) -> Option<String> {
    if !path(root, id)?.is_file() {
        return None;
    }
    let file = directory(root).join(format!("{id}.label"));
    let meta = fs::symlink_metadata(&file).ok()?;
    if !meta.is_file() || meta.len() > 160 {
        return None;
    }
    fs::read_to_string(file).ok().map(|name| label(&name))
}
fn list(root: &Path, ring: bool) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    if let Ok(files) = fs::read_dir(directory(root)) {
        for entry in files.flatten() {
            let p = entry.path();
            let Some(id) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if p.extension().is_none_or(|e| e != "label")
                || !valid_id(id, ring)
                || !entry.file_type().is_ok_and(|t| t.is_file())
            {
                continue;
            }
            if let Some(title) = display_title(root, id) {
                entries.push((id.to_owned(), title));
            }
        }
    }
    entries.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    entries
}
fn label(title: &str) -> String {
    let name: String = title
        .trim()
        .chars()
        .filter(|c| c.is_alphanumeric() || " ._()-".contains(*c))
        .take(40)
        .collect();
    if name.trim().is_empty() {
        "My sound".into()
    } else {
        name
    }
}
fn write_new(file: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut f = options.open(file).map_err(|_| STORAGE)?;
    if f.write_all(bytes).is_err() {
        let _ignored = fs::remove_file(file);
        return Err(STORAGE);
    }
    Ok(())
}
fn install(root: &Path, ring: bool, title: &str, bytes: Vec<u8>) -> Result<String, CoreError> {
    static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = WRITE.lock().map_err(|_| STORAGE)?;
    if list(root, ring).len() >= 24 {
        return Err(CoreError::Invalid(
            "remove an imported sound first (24 per category)",
        ));
    }
    let wav = convert(bytes, if ring { 25 } else { 5 }).ok_or(INVALID)?;
    let id = format!("{}{}", prefix(ring), wire::hex(&wire::random::<16>()));
    let file = path(root, &id).ok_or(STORAGE)?;
    fs::create_dir_all(directory(root)).map_err(|_| STORAGE)?;
    fs::create_dir_all(file.parent().ok_or(STORAGE)?).map_err(|_| STORAGE)?;
    let meta = directory(root).join(format!("{id}.label"));
    write_new(&meta, label(title).as_bytes())?;
    if let Err(e) = write_new(&file, &wav) {
        let _ignored = fs::remove_file(meta);
        return Err(e);
    }
    Ok(id)
}
fn remove(root: &Path, id: &str) -> Result<(), CoreError> {
    let p = path(root, id).ok_or(STORAGE)?;
    let meta = directory(root).join(format!("{id}.label"));
    if !meta.is_file() {
        return Err(STORAGE);
    }
    fs::remove_file(&p).map_err(|_| STORAGE)?;
    let _ignored = fs::remove_file(meta);
    Ok(())
}
impl Core {
    /// This installation's library, sorted by local display label.
    #[must_use]
    pub fn personal_sounds(&self, ring: bool) -> Vec<(String, String)> {
        list(self.shared().data_dir(), ring)
    }
    /// Decode off the core and UI threads. Only locally selected files enter here.
    ///
    /// # Errors
    /// Invalid audio, device storage failure or full library.
    pub async fn import_sound(
        &self,
        ring: bool,
        title: String,
        bytes: Vec<u8>,
    ) -> Result<String, CoreError> {
        let dir = self.shared().data_dir().to_owned();
        tokio::task::spawn_blocking(move || install(&dir, ring, &title, bytes))
            .await
            .map_err(|_| INVALID)?
    }
    /// Removes only the private copy.
    ///
    /// # Errors
    /// Invalid identifier or inaccessible file.
    pub fn remove_sound(&self, id: &str) -> Result<(), CoreError> {
        remove(self.shared().data_dir(), id)
    }
}

#[allow(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "bounded channels and clamped 16-bit samples"
)]
fn convert(bytes: Vec<u8>, seconds: usize) -> Option<Vec<u8>> {
    if bytes.is_empty() || bytes.len() > MAX {
        return None;
    }
    let stream = MediaSourceStream::new(
        Box::new(Cursor::new(bytes)),
        MediaSourceStreamOptions::default(),
    );
    let mut format = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .ok()?;
    if format.default_track(TrackType::Video).is_some() {
        return None;
    }
    let track = format.default_track(TrackType::Audio)?;
    let id = track.id;
    let params = track.codec_params.as_ref()?.audio()?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .ok()?;
    let mut samples = Vec::new();
    let mut frame: Vec<f32> = Vec::new();
    let mut rate = 0u32;
    while let Some(packet) = format.next_packet().ok()? {
        if packet.track_id != id {
            continue;
        }
        let audio = decoder.decode(&packet).ok()?;
        let n = audio.spec().channels().count();
        let hz = audio.spec().rate();
        if !(1..=2).contains(&n) || !(8000..=48_000).contains(&hz) || (rate != 0 && rate != hz) {
            return None;
        }
        rate = hz;
        frame.clear();
        audio.copy_to_vec_interleaved(&mut frame);
        let limit = seconds * rate as usize;
        samples.extend(
            frame
                .chunks_exact(n)
                .take(limit - samples.len())
                .map(|f| f.iter().sum::<f32>() / (n as f32)),
        );
        if samples.len() >= limit {
            break;
        }
    }
    if rate == 0
        || samples.len() < rate as usize / 20
        || !samples.iter().all(|v| v.is_finite())
        || !samples.iter().any(|v| v.abs() > 0.0001)
    {
        return None;
    }
    // Re-encode just the samples. No source path, tags, embedded art or arbitrary chunks.
    let len = u32::try_from(samples.len() * 2).ok()?;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + len).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(b"\x02\0\x10\0data");
    out.extend(len.to_le_bytes());
    let end = samples.len();
    for (i, s) in samples.into_iter().enumerate() {
        let gain = ((end - i) as f32 / (rate as f32 * 0.012)).min(1.0);
        out.extend(((s.clamp(-1., 1.) * gain * 32767.) as i16).to_le_bytes());
    }
    Some(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    const WAV: &[u8] = include_bytes!("../../../design/sounds/chirp.wav");
    #[test]
    fn long_audio_is_trimmed_at_the_selected_limit() {
        let mut wav = WAV[..44].to_vec();
        let size = 26 * 22050 * 2u32;
        wav[4..8].copy_from_slice(&(36 + size).to_le_bytes());
        wav[40..44].copy_from_slice(&size.to_le_bytes());
        wav.extend(WAV[44..].iter().copied().cycle().take(26 * 22050 * 2));
        for limit in [5, 25] {
            let audio = convert(wav.clone(), limit).unwrap();
            assert_eq!(audio.len(), 44 + 22050 * limit * 2);
            assert!(audio.len() < wav.len());
        }
    }

    #[test]
    fn imports_are_bounded_and_paths_cannot_be_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for value in [
            "../bad",
            "sbmsg-../../etc/passwd",
            "sbring-abcdef",
            "Songbird",
            "",
        ] {
            assert!(path(root, value).is_none());
        }
        assert!(convert(vec![0; 123], 5).is_none());
        assert!(convert(vec![0; MAX + 1], 5).is_none());
        let id = install(root, false, "  My ♥ clip! ", WAV.to_vec()).unwrap();
        assert!(valid_id(&id, false));
        assert!(!valid_id(&id, true));
        assert_eq!(list(root, false), vec![(id.clone(), "My  clip".to_owned())]);
        assert_eq!(list(root, true).len(), 0);
        assert_eq!(read(root, &id).unwrap().len(), WAV.len());
        remove(root, &id).unwrap();
        assert_eq!(list(root, false).len(), 0);
    }
}
