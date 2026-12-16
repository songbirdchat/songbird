//! Auto-download (GAP-3; the NSH app's D-0188): what Settings → Storage and data allows, by
//! kind (photos, voice notes and audio, videos, documents) and by the link in use (Wi-Fi, or
//! mobile and metered, which the platform tells the core). A message's files are fetched off
//! the actor as it arrives, so the screen shows them without a tap.

use std::sync::atomic::{AtomicBool, Ordering};

use songbird_app_core::messenger::attachments_of;
use songbird_app_core::store::MessageRow;

use crate::conversation::{MessageBody, body_of};
use crate::core::Core;
use crate::settings::Settings;

/// What kind of file a message carries, for the auto-download settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Photo,
    Audio,
    Video,
    Document,
}

/// The kind of `body`'s files; `None` for a message without files to fetch by themselves
/// (a view-once photo waits for its tap, a sticker comes with its pack).
pub(crate) fn kind_of(body: &MessageBody) -> Option<Kind> {
    match body {
        MessageBody::Image { .. } => Some(Kind::Photo),
        MessageBody::Voice { .. } => Some(Kind::Audio),
        MessageBody::Video { .. } => Some(Kind::Video),
        MessageBody::File { mime, .. } if mime.starts_with("audio/") => Some(Kind::Audio),
        MessageBody::File { mime, .. } if mime.starts_with("video/") => Some(Kind::Video),
        MessageBody::File { mime, .. } if mime.starts_with("image/") => Some(Kind::Photo),
        MessageBody::File { .. } => Some(Kind::Document),
        _ => None,
    }
}

/// Whether `kind` downloads by itself on this link.
pub(crate) fn allowed(s: &Settings, kind: Kind, metered: bool) -> bool {
    let (wifi, mobile) = match kind {
        Kind::Photo => s.auto_photos,
        Kind::Audio => s.auto_audio,
        Kind::Video => s.auto_video,
        Kind::Document => s.auto_docs,
    };
    if metered { mobile } else { wifi }
}

/// Whether the link in use is mobile or metered (the platform says; Wi-Fi until it does).
#[derive(Debug, Default)]
pub(crate) struct Metered(AtomicBool);

impl Metered {
    pub(crate) fn get(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The files of `row` to fetch now, by the settings: their indexes.
pub(crate) fn to_fetch(row: &MessageRow, me: &[u8; 16], s: &Settings, metered: bool) -> Vec<u32> {
    if row.author == *me {
        return Vec::new();
    }
    let n = attachments_of(&row.content).len();
    if n == 0 {
        return Vec::new();
    }
    match kind_of(&body_of(row, false)) {
        Some(kind) if allowed(s, kind, metered) => (0..u32::try_from(n).unwrap_or(0)).collect(),
        _ => Vec::new(),
    }
}

impl Core {
    /// Tells the core whether the link in use is mobile or metered (`false`: Wi-Fi or
    /// unmetered), for the auto-download settings. The platform calls it as the link changes.
    pub fn set_metered(&self, metered: bool) {
        self.shared()
            .views
            .metered
            .0
            .store(metered, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_follows_its_setting_for_the_link_in_use() {
        let s = Settings::default();
        // Defaults: photos and audio everywhere, videos and documents on Wi-Fi only.
        assert!(allowed(&s, Kind::Photo, true) && allowed(&s, Kind::Audio, true));
        assert!(allowed(&s, Kind::Video, false) && !allowed(&s, Kind::Video, true));
        assert!(allowed(&s, Kind::Document, false) && !allowed(&s, Kind::Document, true));
        let file = |mime: &str| MessageBody::File {
            name: "x".into(),
            size: 1,
            mime: mime.into(),
        };
        assert_eq!(kind_of(&file("audio/ogg")), Some(Kind::Audio));
        assert_eq!(kind_of(&file("video/mp4")), Some(Kind::Video));
        assert_eq!(kind_of(&file("application/pdf")), Some(Kind::Document));
        assert_eq!(
            kind_of(&MessageBody::ViewOnce {
                photo: true,
                opened: false
            }),
            None
        );
    }
}
