//! Files in and out: what a path becomes before the core sends it (a photo scaled and turned
//! upright, a video, a voice message, a document), and where a received file goes when the
//! person opens or saves it.
//!
//! A received file is written out of the encrypted store only when the person asks: to the
//! place they choose (Save), to the Pictures folder (Save to photos), or, to open it with the
//! system's app, to a folder inside the app's own data that is emptied when the app next
//! starts. A file that could run as a program is never opened: it can only be saved.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{App, Window};
use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader};
use songbird_session::{MAX_FILE, MessageBody, MessageItem, OutgoingFile, blurhash_of_pixels};

use super::store::{FileRef, redraw, store};
use crate::core::config::data_dir;
use crate::core::model::core;
use crate::design::time::now_ms;
use crate::design::toast;

/// The longest side of a photo sent at Standard quality.
const STANDARD_SIDE: u32 = 1600;

/// Encoded picture bytes decoded and turned the way the camera was held (EXIF orientation);
/// `None` when they aren't a picture.
pub fn upright(bytes: &[u8]) -> Option<DynamicImage> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    Some(picture)
}

/// A picture's blurhash, from a copy 32 pixels a side.
fn blurhash(picture: &DynamicImage) -> String {
    let small = picture.thumbnail(32, 32).into_rgb8();
    blurhash_of_pixels(small.as_raw(), small.width(), small.height())
}

/// A file's type by its name's ending: enough for the kinds a conversation tells apart.
pub fn mime_of(name: &str) -> &'static str {
    match ending(name).as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "m4a" => "audio/mp4",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "txt" | "md" | "log" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

fn ending(name: &str) -> String {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

/// What a file is, in a word, as its card says it ("PDF · 1.2 MB").
pub fn kind(mime: &str, name: &str) -> String {
    let ending = ending(name);
    let known = match ending.as_str() {
        "pdf" => "PDF",
        "doc" | "docx" | "odt" | "rtf" | "pages" => "Document",
        "xls" | "xlsx" | "ods" | "csv" | "numbers" => "Spreadsheet",
        "ppt" | "pptx" | "odp" | "key" => "Presentation",
        "zip" | "rar" | "7z" | "tar" | "gz" => "Archive",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_owned();
    }
    let m = mime.to_ascii_lowercase();
    if m.starts_with("image/") {
        "Image".to_owned()
    } else if m.starts_with("video/") {
        "Video".to_owned()
    } else if m.starts_with("audio/") {
        "Audio".to_owned()
    } else if m.starts_with("text/") {
        "Text".to_owned()
    } else if ending.is_empty() || ending.len() > 5 {
        "File".to_owned()
    } else {
        ending.to_ascii_uppercase()
    }
}

/// A size as people read it: "640 B", "12 KB", "1.2 MB", "1.04 GB".
#[allow(clippy::cast_precision_loss, reason = "a size for reading")]
pub fn size_label(bytes: u64) -> String {
    const KB: f64 = 1024.;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.0} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else {
        format!("{:.2} GB", b / (KB * KB * KB))
    }
}

/// Whether opening a file of this name could run a program. Such a file is never handed to
/// the system to open; the person can save it and decide for themselves.
pub fn runs(name: &str) -> bool {
    matches!(
        ending(name).as_str(),
        "app"
            | "command"
            | "tool"
            | "sh"
            | "bash"
            | "zsh"
            | "fish"
            | "csh"
            | "scpt"
            | "scptd"
            | "applescript"
            | "workflow"
            | "action"
            | "terminal"
            | "pkg"
            | "mpkg"
            | "dmg"
            | "exe"
            | "msi"
            | "msix"
            | "appx"
            | "bat"
            | "cmd"
            | "com"
            | "scr"
            | "pif"
            | "ps1"
            | "psm1"
            | "vbs"
            | "vbe"
            | "js"
            | "jse"
            | "wsf"
            | "wsh"
            | "hta"
            | "cpl"
            | "lnk"
            | "reg"
            | "url"
            | "jar"
            | "jnlp"
            | "py"
            | "pyc"
            | "pyw"
            | "rb"
            | "pl"
            | "php"
            | "desktop"
            | "appimage"
            | "run"
            | "bin"
            | "deb"
            | "rpm"
            | "flatpakref"
            | "snap"
            | "webloc"
            | "inetloc"
            | "fileloc"
            | "dylib"
            | "so"
            | "dll"
            | "html"
            | "htm"
            | "xhtml"
            | "svg"
            | "mht"
            | "mhtml"
    ) || ending(name).is_empty()
}

/// A received name made safe for a folder of this app's: no directories, no leading dots, no
/// control characters, not too long.
pub fn plain_name(name: &str, fallback: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    let clean = clean.trim().trim_start_matches('.').trim();
    if clean.is_empty() {
        return fallback.to_owned();
    }
    let mut short: String = clean.chars().take(120).collect();
    // Keep the ending when the name was cut.
    if short.len() < clean.len() {
        let end = ending(clean);
        if !end.is_empty() && end.len() <= 8 {
            short.push('.');
            short.push_str(&end);
        }
    }
    short
}

/// What a message's file `idx` is called when it is written out.
pub fn name_of(message: &MessageItem, idx: u32) -> String {
    let stamp = message.sent_ms / 1000;
    match &message.body {
        MessageBody::File { name, .. } => plain_name(name, "file"),
        MessageBody::Image { name, gif, .. } => {
            let fallback = if *gif {
                format!("songbird-{stamp}-{idx}.gif")
            } else {
                format!("songbird-{stamp}-{idx}.jpg")
            };
            plain_name(name, &fallback)
        }
        MessageBody::Video { .. } => format!("songbird-{stamp}-{idx}.mp4"),
        MessageBody::Voice { .. } => format!("voice-{stamp}.m4a"),
        _ => format!("songbird-{stamp}-{idx}"),
    }
}

/// The folder files are written to for the system to open.
fn opened_dir() -> PathBuf {
    data_dir().join("opened")
}

/// Writes images pasted into the composer where the send sheet can read them, as the files a
/// drop would bring: in the folder [`sweep`] empties at the next launch, so no pasted picture
/// outlives the run. Returns their paths, in the clipboard's order; an image that couldn't be
/// written is left out.
pub fn write_pasted(images: &[(&'static str, &[u8])]) -> Vec<PathBuf> {
    let dir = opened_dir().join("pasted");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        log::warn!("couldn't make the pasted images' folder: {e}");
        return Vec::new();
    }
    let stamp = now_ms();
    images
        .iter()
        .enumerate()
        .filter_map(|(idx, (ext, bytes))| {
            let path = dir.join(format!("pasted-{stamp}-{idx}.{ext}"));
            match std::fs::write(&path, bytes) {
                Ok(()) => Some(path),
                Err(e) => {
                    log::warn!("couldn't keep a pasted image: {e}");
                    None
                }
            }
        })
        .collect()
}

/// Removes what earlier runs wrote for the system to open.
pub fn sweep() {
    let dir = opened_dir();
    if dir.exists()
        && let Err(e) = std::fs::remove_dir_all(&dir)
    {
        log::warn!("couldn't empty the opened files: {e}");
    }
}

/// Fetches file `idx` of a message (downloading it if it isn't here) and hands its bytes to
/// `then` on the main thread; says `failed` in a toast when it can't.
pub fn fetch(
    file: FileRef,
    failed: &'static str,
    cx: &mut App,
    then: impl FnOnce(Vec<u8>, &mut App) + 'static,
) {
    let store = store(cx);
    if !store.update(cx, |s, _| s.fetching.insert(file)) {
        return;
    }
    redraw(cx);
    let core = core(cx);
    let work = Arc::clone(&core);
    let task = core.spawn(async move { work.file(file.author, file.id, file.idx).await });
    cx.spawn(async move |cx| {
        let answer = task.await;
        cx.update(|cx| {
            store.update(cx, |s, _| s.fetching.remove(&file));
            redraw(cx);
            match answer {
                Ok(Ok(bytes)) => then(bytes, cx),
                Ok(Err(e)) => {
                    log::warn!("{failed}: {e}");
                    toast::show(failed, cx);
                }
                Err(_) => {}
            }
        });
    })
    .detach();
}

/// Opens a message's file with the system's app for it: a document, or a video in the
/// system's player. A file that could run is refused, with the reason.
pub fn open_with_system(message: &MessageItem, idx: u32, cx: &mut App) {
    let name = name_of(message, idx);
    if runs(&name) {
        toast::show(
            "Songbird doesn't open files that can run programs. Save it and open it yourself if you trust it.",
            cx,
        );
        return;
    }
    let file = FileRef {
        author: message.author,
        id: message.id,
        idx,
    };
    let failed = match message.body {
        MessageBody::Video { .. } => "Couldn't download the video. Try again.",
        _ => "Couldn't download the file. Try again.",
    };
    fetch(file, failed, cx, move |bytes, cx| {
        // One folder per message, so two files of one name don't meet.
        let folder = opened_dir()
            .join(crate::shell::nav::hex(&file.id))
            .join(file.idx.to_string());
        let path = folder.join(&name);
        let written = std::fs::create_dir_all(&folder).and_then(|()| write_private(&path, &bytes));
        match written {
            Ok(()) => {
                store(cx).update(cx, |s, _| s.opened.push(path.clone()));
                cx.open_with_system(&path);
            }
            Err(e) => {
                log::warn!("couldn't write a file to open: {e}");
                toast::show("Couldn't open the file.", cx);
            }
        }
    });
}

/// Writes a file only this user can read.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(bytes)
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, bytes)
    }
}

/// Asks where to save file `idx` of a message, in the system's own dialog, and saves it.
pub fn save_as(message: &MessageItem, idx: u32, _window: &mut Window, cx: &mut App) {
    let name = name_of(message, idx);
    let file = FileRef {
        author: message.author,
        id: message.id,
        idx,
    };
    let start = downloads_dir();
    let asked = cx.prompt_for_new_path(&start, Some(&name));
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(path))) = asked.await else {
            return;
        };
        cx.update(|cx| {
            fetch(
                file,
                "Couldn't download the file. Try again.",
                cx,
                move |bytes, cx| match std::fs::write(&path, bytes) {
                    Ok(()) => {
                        let shown = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        toast::show(format!("Saved {shown}"), cx);
                    }
                    Err(e) => {
                        log::warn!("couldn't save a file: {e}");
                        toast::show("Couldn't save the file there.", cx);
                    }
                },
            );
        });
    })
    .detach();
}

/// The person's Downloads folder, or their home.
fn downloads_dir() -> PathBuf {
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    match home {
        Some(home) => {
            let downloads = home.join("Downloads");
            if downloads.is_dir() { downloads } else { home }
        }
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        None => std::env::temp_dir(),
    }
}

/// A received photo or video goes to the Pictures folder (`Songbird` inside it): the core
/// asks for it when "Save to photos" is on, and the viewer's Save does the same.
pub fn keep_received(file: FileRef, video: bool, cx: &mut App) {
    keep(file, video, false, cx);
}

/// Saves a photo or video to the Pictures folder and says so.
pub fn keep_and_say(file: FileRef, video: bool, cx: &mut App) {
    keep(file, video, true, cx);
}

fn keep(file: FileRef, video: bool, say: bool, cx: &mut App) {
    let core = core(cx);
    let work = Arc::clone(&core);
    let task = core.spawn(async move { work.file(file.author, file.id, file.idx).await });
    cx.spawn(async move |cx| {
        let Ok(Ok(bytes)) = task.await else {
            if say {
                cx.update(|cx| toast::show("Couldn't save to Pictures.", cx));
            }
            return;
        };
        let (kind, name, mime) = if video {
            (
                songbird_device::photos::Kind::Video,
                format!("songbird-{}.mp4", crate::shell::nav::hex(&file.id)),
                "video/mp4",
            )
        } else if bytes.starts_with(b"GIF") {
            (
                songbird_device::photos::Kind::Photo,
                format!(
                    "songbird-{}-{}.gif",
                    crate::shell::nav::hex(&file.id),
                    file.idx
                ),
                "image/gif",
            )
        } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
            (
                songbird_device::photos::Kind::Photo,
                format!(
                    "songbird-{}-{}.png",
                    crate::shell::nav::hex(&file.id),
                    file.idx
                ),
                "image/png",
            )
        } else {
            (
                songbird_device::photos::Kind::Photo,
                format!(
                    "songbird-{}-{}.jpg",
                    crate::shell::nav::hex(&file.id),
                    file.idx
                ),
                "image/jpeg",
            )
        };
        let (tell, told) = tokio::sync::oneshot::channel();
        songbird_device::photos::save(
            bytes,
            kind,
            &name,
            mime,
            Box::new(move |saved| {
                let _gone = tell.send(saved);
            }),
        );
        let saved = told.await;
        if say {
            cx.update(|cx| match saved {
                Ok(Ok(())) => toast::show("Saved to Pictures", cx),
                _ => toast::show("Couldn't save to Pictures.", cx),
            });
        }
    })
    .detach();
}

/// Why a path can't be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// It can't be read (or it is a folder).
    Unreadable,
    /// It is empty.
    Empty,
    /// It is larger than the core sends.
    TooLarge,
}

impl Refused {
    /// The reason, as the staging sheet says it under the file's name.
    pub fn words(&self) -> String {
        match self {
            Self::Unreadable => "It couldn't be read.".to_owned(),
            Self::Empty => "It is empty.".to_owned(),
            Self::TooLarge => format!(
                "It is larger than {} MB, the most Songbird sends.",
                MAX_FILE / (1024 * 1024)
            ),
        }
    }
}

/// What a file on disk is, before it is read: its name, size and kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub mime: &'static str,
    pub refused: Option<Refused>,
}

impl Picked {
    /// Looks at `path` without reading it.
    pub fn of(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mime = mime_of(&name);
        let meta = std::fs::metadata(&path)
            .ok()
            .filter(std::fs::Metadata::is_file);
        let size = meta.as_ref().map_or(0, std::fs::Metadata::len);
        let refused = match meta {
            None => Some(Refused::Unreadable),
            Some(_) if size == 0 => Some(Refused::Empty),
            Some(_) if usize::try_from(size).map_or(true, |s| s > MAX_FILE) => {
                Some(Refused::TooLarge)
            }
            Some(_) => None,
        };
        Self {
            path,
            name,
            size,
            mime,
            refused,
        }
    }

    /// A picture (it goes as a photo, or with others as an album).
    pub fn is_picture(&self) -> bool {
        self.mime.starts_with("image/")
    }

    /// A video.
    pub fn is_video(&self) -> bool {
        self.mime.starts_with("video/")
    }
}

/// Reads a picked file and makes it what the core sends. A picture is turned upright, scaled
/// to 1600 pixels unless `hd`, and written again as a JPEG (a PNG with transparency stays a
/// PNG, a GIF stays a GIF), so nothing of the camera's metadata is in it; `as_document` sends
/// the bytes as they are. Runs off the main thread.
pub fn outgoing(picked: &Picked, hd: bool, as_document: bool) -> Option<OutgoingFile> {
    let bytes = std::fs::read(&picked.path).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_FILE {
        return None;
    }
    if picked.is_picture() && !as_document {
        // Never send the original bytes as a fallback for a failed photo conversion.
        return photo(&bytes, &picked.name, hd);
    }
    if picked.is_video() && !as_document {
        let (width, height, duration_ms) = video_facts(&bytes).unwrap_or((0, 0, 0));
        return Some(OutgoingFile {
            bytes,
            mime: picked.mime.to_owned(),
            name: picked.name.clone(),
            width,
            height,
            duration_ms,
            ..OutgoingFile::default()
        });
    }
    // A document keeps its bytes as they are; a picture or video sent as one isn't shown as a
    // photo or a video, so its type says only that it is a file.
    let mime = if as_document && (picked.is_picture() || picked.is_video()) {
        "application/octet-stream"
    } else {
        picked.mime
    };
    Some(OutgoingFile {
        bytes,
        mime: mime.to_owned(),
        name: picked.name.clone(),
        ..OutgoingFile::default()
    })
}

/// The boxes of an MP4 or QuickTime file between `from` and `to`: (kind, body start, end).
fn boxes(bytes: &[u8], from: usize, to: usize) -> Vec<([u8; 4], usize, usize)> {
    let mut out = Vec::new();
    let mut at = from;
    while at + 8 <= to {
        let small =
            u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
        let kind = [bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]];
        let (size, head) = match small {
            0 => (to - at, 8),
            1 if at + 16 <= to => {
                let mut big = [0_u8; 8];
                big.copy_from_slice(&bytes[at + 8..at + 16]);
                (
                    usize::try_from(u64::from_be_bytes(big)).unwrap_or(usize::MAX),
                    16,
                )
            }
            n => (n, 8),
        };
        if size < head || at.checked_add(size).is_none_or(|end| end > to) {
            break;
        }
        out.push((kind, at + head, at + size));
        at += size;
    }
    out
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn be64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

/// A video's width, height and length in milliseconds, read from its MP4 or QuickTime boxes
/// (`mvhd` for the length, the first video track's `tkhd` for the size); `None` when it
/// isn't one. Nothing of the video itself is decoded.
pub fn video_facts(bytes: &[u8]) -> Option<(u32, u32, u32)> {
    let moov = boxes(bytes, 0, bytes.len())
        .into_iter()
        .find(|b| &b.0 == b"moov")?;
    let mut duration_ms = 0_u32;
    let (mut width, mut height) = (0_u32, 0_u32);
    for (kind, start, end) in boxes(bytes, moov.1, moov.2) {
        if &kind == b"mvhd" {
            let version = *bytes.get(start)?;
            let (scale, length) = if version == 1 {
                (be32(bytes, start + 20)?, be64(bytes, start + 24)?)
            } else {
                (
                    be32(bytes, start + 12)?,
                    u64::from(be32(bytes, start + 16)?),
                )
            };
            if scale > 0 {
                duration_ms = u32::try_from(length.saturating_mul(1000) / u64::from(scale))
                    .unwrap_or(u32::MAX);
            }
        }
        if &kind == b"trak" && width == 0 {
            for (inner, s, _) in boxes(bytes, start, end) {
                if &inner == b"tkhd" {
                    let version = *bytes.get(s)?;
                    // The size is the box's last eight bytes, in 16.16 fixed point.
                    let at = if version == 1 { s + 88 } else { s + 76 };
                    let (w, h) = (be32(bytes, at)? >> 16, be32(bytes, at + 4)? >> 16);
                    if w > 0 && h > 0 {
                        (width, height) = (w, h);
                    }
                }
            }
        }
    }
    Some((width, height, duration_ms))
}

/// A photo as the core sends it; `None` when the bytes aren't a picture.
pub fn photo(bytes: &[u8], name: &str, hd: bool) -> Option<OutgoingFile> {
    if bytes.starts_with(b"GIF") {
        let first = image::load_from_memory_with_format(bytes, ImageFormat::Gif).ok()?;
        return Some(OutgoingFile {
            bytes: bytes.to_vec(),
            mime: "image/gif".to_owned(),
            name: name.to_owned(),
            width: first.width(),
            height: first.height(),
            gif: true,
            blurhash: blurhash(&first),
            ..OutgoingFile::default()
        });
    }
    let picture = upright(bytes)?;
    let picture = if !hd && picture.width().max(picture.height()) > STANDARD_SIDE {
        picture.resize(
            STANDARD_SIDE,
            STANDARD_SIDE,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        picture
    };
    let transparent =
        picture.color().has_alpha() && picture.to_rgba8().pixels().any(|p| p.0[3] < 255);
    let mut out = Cursor::new(Vec::new());
    let (mime, end) = if transparent {
        picture.write_to(&mut out, ImageFormat::Png).ok()?;
        ("image/png", "png")
    } else {
        let rgb = DynamicImage::ImageRgb8(picture.to_rgb8());
        let quality = if hd { 92 } else { 85 };
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
            .encode_image(&rgb)
            .ok()?;
        ("image/jpeg", "jpg")
    };
    let stem = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("photo");
    Some(OutgoingFile {
        bytes: out.into_inner(),
        mime: mime.to_owned(),
        name: format!("{stem}.{end}"),
        width: picture.width(),
        height: picture.height(),
        blurhash: blurhash(&picture),
        ..OutgoingFile::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_tells_its_size_and_length() {
        fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
            let mut out = u32::try_from(body.len() + 8)
                .unwrap()
                .to_be_bytes()
                .to_vec();
            out.extend_from_slice(kind);
            out.extend_from_slice(body);
            out
        }
        let mut mvhd = vec![0_u8; 100];
        mvhd[12..16].copy_from_slice(&600_u32.to_be_bytes());
        mvhd[16..20].copy_from_slice(&4500_u32.to_be_bytes());
        let mut tkhd = vec![0_u8; 84];
        tkhd[76..80].copy_from_slice(&(1280_u32 << 16).to_be_bytes());
        tkhd[80..84].copy_from_slice(&(720_u32 << 16).to_be_bytes());
        let trak = boxed(b"trak", &boxed(b"tkhd", &tkhd));
        let mut moov_body = boxed(b"mvhd", &mvhd);
        moov_body.extend(trak);
        let mut file = boxed(b"ftyp", b"isom0000");
        file.extend(boxed(b"moov", &moov_body));
        assert_eq!(video_facts(&file), Some((1280, 720, 7500)));
        assert_eq!(video_facts(b"not a video at all"), None);
    }

    #[test]
    fn names_are_made_plain() {
        assert_eq!(plain_name("../../etc/passwd", "file"), "passwd");
        assert_eq!(plain_name("..\\..\\boot.ini", "file"), "boot.ini");
        assert_eq!(plain_name(".hidden", "file"), "hidden");
        assert_eq!(plain_name("   ", "file"), "file");
        assert_eq!(plain_name("a:b*c?.pdf", "file"), "abc.pdf");
        let long = format!("{}.pdf", "x".repeat(300));
        let short = plain_name(&long, "file");
        assert!(short.len() <= 124 && short.ends_with(".pdf"));
    }

    #[test]
    fn files_that_run_are_told_apart() {
        for name in [
            "setup.exe",
            "Run.command",
            "a.SH",
            "page.html",
            "noending",
            "x.app",
            "macro.vbs",
        ] {
            assert!(runs(name), "{name}");
        }
        for name in [
            "report.pdf",
            "photo.JPG",
            "notes.txt",
            "song.m4a",
            "clip.mp4",
            "book.docx",
        ] {
            assert!(!runs(name), "{name}");
        }
    }

    #[test]
    fn kinds_and_sizes_read_well() {
        assert_eq!(kind("application/pdf", "a.pdf"), "PDF");
        assert_eq!(kind("application/octet-stream", "a.xyz"), "XYZ");
        assert_eq!(kind("video/mp4", "a.mp4"), "Video");
        assert_eq!(kind("", "a"), "File");
        assert_eq!(size_label(640), "640 B");
        assert_eq!(size_label(12 * 1024), "12 KB");
        assert_eq!(size_label(1_258_291), "1.2 MB");
    }

    #[test]
    fn failed_photo_conversion_does_not_send_raw_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.jpg");
        std::fs::write(&path, b"not a photo").unwrap();
        let file = Picked::of(path);
        assert!(outgoing(&file, false, false).is_none());
        assert!(outgoing(&file, true, false).is_none());
        let explicit = outgoing(&file, false, true).unwrap();
        assert_eq!(explicit.mime, "application/octet-stream");
        assert_eq!(explicit.bytes, b"not a photo");
    }

    #[test]
    fn a_photo_is_scaled_and_keeps_no_metadata() {
        let big = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            3200,
            1600,
            image::Rgb([200, 80, 40]),
        ));
        let mut png = Cursor::new(Vec::new());
        big.write_to(&mut png, ImageFormat::Png).unwrap();
        let standard = photo(png.get_ref(), "IMG_1.png", false).unwrap();
        assert_eq!((standard.width, standard.height), (1600, 800));
        assert_eq!(standard.mime, "image/jpeg");
        assert_eq!(standard.name, "IMG_1.jpg");
        assert!(!standard.blurhash.is_empty());
        let hd = photo(png.get_ref(), "IMG_1.png", true).unwrap();
        assert_eq!((hd.width, hd.height), (3200, 1600));
        assert!(photo(b"not a picture", "x.jpg", false).is_none());
    }
}
