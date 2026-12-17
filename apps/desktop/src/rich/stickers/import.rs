//! What the pack maker takes from this computer (D-0345): pictures and animations (PNG,
//! WebP, JPEG, GIF, APNG), a sticker pack archive (`.wastickers` or `.zip`), and a sound
//! (`.m4a`). Everything is read bounded, off the main thread, and goes to the core whole: the
//! core decides what is a sticker (and makes it again, keeping nothing of the file but its
//! pictures). An archive is read in memory and never written out.

use std::io::{Cursor, Read};
use std::path::Path;

/// The largest picture or animation file read (the core bounds what it decodes again).
const MAX_PICTURE_BYTES: u64 = 30 * 1024 * 1024;
/// The largest archive read.
const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
/// The largest sticker taken out of an archive.
const MAX_ENTRY_BYTES: u64 = 5 * 1024 * 1024;
/// The most entries of an archive looked at.
const MAX_ENTRIES: usize = 400;
/// The largest sound file read (the core keeps at most ten seconds).
const MAX_SOUND_BYTES: u64 = 4 * 1024 * 1024;
/// A pack's name or author in an archive, at most.
const MAX_WORDS_BYTES: u64 = 512;

/// The picture and animation files taken.
const PICTURE_TYPES: [&str; 6] = ["png", "apng", "webp", "jpg", "jpeg", "gif"];
/// The archives taken.
const ARCHIVE_TYPES: [&str; 2] = ["wastickers", "zip"];
/// The sound files taken.
pub const SOUND_TYPES: [&str; 1] = ["m4a"];

/// What a file is, by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Picture,
    Archive,
    Sound,
    Other,
}

/// What `path` is, by its extension.
pub fn kind_of(path: &Path) -> FileKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if PICTURE_TYPES.contains(&ext.as_str()) {
        FileKind::Picture
    } else if ARCHIVE_TYPES.contains(&ext.as_str()) {
        FileKind::Archive
    } else if SOUND_TYPES.contains(&ext.as_str()) {
        FileKind::Sound
    } else {
        FileKind::Other
    }
}

/// One file to make a sticker of.
pub struct Source {
    /// What the person sees it called (the file's name, or its name in the archive).
    pub name: String,
    pub bytes: Vec<u8>,
}

/// An archive's stickers, and the pack name and author it carries (empty when it has none).
pub struct Archive {
    pub title: String,
    pub author: String,
    pub stickers: Vec<Source>,
}

/// Why a file wasn't read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Unreadable,
    TooLarge,
    NotAnArchive,
}

impl Refused {
    pub const fn words(self) -> &'static str {
        match self {
            Self::Unreadable => "It couldn't be read.",
            Self::TooLarge => "It's too large.",
            Self::NotAnArchive => "It isn't a sticker pack archive.",
        }
    }
}

/// A file's bytes, at most `most`.
fn read_bounded(path: &Path, most: u64) -> Result<Vec<u8>, Refused> {
    let size = std::fs::metadata(path)
        .map_err(|_| Refused::Unreadable)?
        .len();
    if size > most {
        return Err(Refused::TooLarge);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| Refused::Unreadable)?
        .take(most + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Refused::Unreadable)?;
    if bytes.len() as u64 > most {
        return Err(Refused::TooLarge);
    }
    Ok(bytes)
}

/// A picture or animation file.
pub fn picture(path: &Path) -> Result<Source, Refused> {
    Ok(Source {
        name: file_name(path),
        bytes: read_bounded(path, MAX_PICTURE_BYTES)?,
    })
}

/// A sound file.
pub fn sound(path: &Path) -> Result<Vec<u8>, Refused> {
    read_bounded(path, MAX_SOUND_BYTES)
}

/// What a file is called on screen.
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// An archive's stickers: its WebP, PNG and GIF entries in name order (a `.wastickers`
/// numbers them), leaving out its tray icon; its `title.txt` and `author.txt`.
pub fn archive(path: &Path) -> Result<Archive, Refused> {
    let bytes = read_bounded(path, MAX_ARCHIVE_BYTES)?;
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| Refused::NotAnArchive)?;
    let mut out = Archive {
        title: String::new(),
        author: String::new(),
        stickers: Vec::new(),
    };
    for i in 0..zip.len().min(MAX_ENTRIES) {
        let Ok(mut entry) = zip.by_index(i) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let Ok(name) = entry.name().map(std::borrow::Cow::into_owned) else {
            continue;
        };
        let base = name.rsplit('/').next().unwrap_or_default().to_owned();
        let lower = base.to_ascii_lowercase();
        let words = match lower.as_str() {
            "title.txt" => Some(&mut out.title),
            "author.txt" => Some(&mut out.author),
            _ => None,
        };
        if let Some(words) = words {
            let mut read = Vec::new();
            if (&mut entry)
                .take(MAX_WORDS_BYTES)
                .read_to_end(&mut read)
                .is_ok()
            {
                *words = String::from_utf8_lossy(&read).trim().to_owned();
            }
            continue;
        }
        if !is_sticker_entry(&lower) || entry.size() > MAX_ENTRY_BYTES {
            continue;
        }
        let mut bytes = Vec::new();
        if (&mut entry)
            .take(MAX_ENTRY_BYTES + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.len() as u64 > MAX_ENTRY_BYTES
        {
            continue;
        }
        out.stickers.push(Source { name: base, bytes });
    }
    out.stickers.sort_by_key(|s| natural(&s.name));
    Ok(out)
}

/// Whether an archive's entry (its lower-case file name) is a sticker: a picture that isn't
/// the pack's tray icon or a hidden file.
fn is_sticker_entry(lower: &str) -> bool {
    let picture = [".webp", ".png", ".gif"]
        .iter()
        .any(|ext| lower.ends_with(ext));
    picture && !lower.starts_with('.') && !lower.contains("tray") && !lower.contains("icon")
}

/// A name ordered as a person would: `2.webp` before `10.webp`.
fn natural(name: &str) -> (u64, String) {
    let digits: String = name.chars().take_while(char::is_ascii_digit).collect();
    (digits.parse().unwrap_or(u64::MAX), name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_told_apart_by_name() {
        assert_eq!(kind_of(Path::new("a/cat.GIF")), FileKind::Picture);
        assert_eq!(kind_of(Path::new("dance.apng")), FileKind::Picture);
        assert_eq!(kind_of(Path::new("pack.wastickers")), FileKind::Archive);
        assert_eq!(kind_of(Path::new("pack.zip")), FileKind::Archive);
        assert_eq!(kind_of(Path::new("meow.m4a")), FileKind::Sound);
        assert_eq!(kind_of(Path::new("notes.txt")), FileKind::Other);
    }

    #[test]
    fn an_archive_keeps_its_stickers_in_order_and_leaves_its_icon() {
        assert!(is_sticker_entry("1.webp"));
        assert!(is_sticker_entry("cat.png"));
        assert!(!is_sticker_entry("tray_icon.png"));
        assert!(!is_sticker_entry("title.txt"));
        assert!(!is_sticker_entry("._1.webp"));
        let mut names = ["10.webp", "2.webp", "1.webp"];
        names.sort_by_key(|n| natural(n));
        assert_eq!(names, ["1.webp", "2.webp", "10.webp"]);
    }

    #[test]
    fn a_wastickers_archive_is_read() {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, body) in [
            ("title.txt", b"Cats".as_slice()),
            ("author.txt", b"Mia".as_slice()),
            ("tray.png", b"\x89PNG".as_slice()),
            ("2.webp", b"RIFF2".as_slice()),
            ("1.webp", b"RIFF1".as_slice()),
        ] {
            zip.start_file(name, stored)
                .expect("a test archive's entry");
            zip.write_all(body).expect("a test archive's bytes");
        }
        let bytes = zip.finish().expect("a test archive").into_inner();
        // A test's own folder, named for its process and removed after.
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let dir = std::env::temp_dir().join(format!("songbird-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a test folder");
        let path = dir.join("cats.wastickers");
        std::fs::write(&path, bytes).expect("a test archive written");
        let read = archive(&path).expect("the archive reads");
        let _gone = std::fs::remove_dir_all(&dir);
        assert_eq!(read.title, "Cats");
        assert_eq!(read.author, "Mia");
        let names: Vec<&str> = read.stickers.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["1.webp", "2.webp"]);
    }
}
