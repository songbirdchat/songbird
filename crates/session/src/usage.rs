//! Storage and network usage (SET-15, D-0162), as the NSH app had them, now in the core.
//!
//! - **Manage storage**: every file this device keeps (decrypted, in the `SQLCipher` store), by
//!   chat, with its real size, kind and name; deleting one frees it here and the message stays.
//! - **Network usage**: what crosses the network on this device, by lane, kept in the store
//!   until reset. Every HTTP request and answer (by its path: attachments, packs, GIFs, map
//!   tiles, avatars and the storage URLs they lead to are media; a flat 200 bytes of headers
//!   each way), every delivery frame sent and received (16 bytes of framing), and each call's
//!   bytes as WebRTC counted them on its transports, added when the call ends. Counted here
//!   only: Songbird collects no usage statistics.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use songbird_app_core::messenger::attachments_of;

use crate::actor::Actor;
use crate::core::{Core, CoreError};
use crate::{kv, wire};

/// What traffic was for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lane {
    Messages,
    Media,
    Calls,
}

/// Headers an HTTP request or answer carries, estimated (bodies are exact).
pub(crate) const HTTP_HEADERS: usize = 200;
/// A delivery frame's framing.
pub(crate) const FRAME: usize = 16;

/// The lane of an HTTP request, by its URL: media paths and anything outside the api (the
/// storage URLs downloads are sent to) are media; the rest is messaging.
pub(crate) fn lane_of(url: &str) -> Lane {
    const MEDIA: [&str; 6] = [
        "/v1/attachments",
        "/v1/packs",
        "/v1/gifs",
        "/v1/maps",
        "/v1/profile/avatar",
        "/v1/media",
    ];
    if MEDIA.iter().any(|p| url.contains(p)) || !url.contains("/v1/") {
        Lane::Media
    } else {
        Lane::Messages
    }
}

/// Bytes counted and not yet kept: (sent, received) for messages, media and calls.
#[derive(Debug, Default)]
pub struct Traffic([(AtomicU64, AtomicU64); 3]);

impl Traffic {
    /// Counts `sent` and `received` bytes on `lane`.
    pub(crate) fn count(&self, lane: Lane, sent: usize, received: usize) {
        let [messages, media, calls] = &self.0;
        let (s, r) = match lane {
            Lane::Messages => messages,
            Lane::Media => media,
            Lane::Calls => calls,
        };
        let n = |b: usize| u64::try_from(b).unwrap_or(u64::MAX);
        s.fetch_add(n(sent), Ordering::Relaxed);
        r.fetch_add(n(received), Ordering::Relaxed);
    }

    /// What was counted since the last take, leaving zeros: (sent, received) for each lane in
    /// [`Lane`]'s order.
    fn take(&self) -> [u64; 6] {
        let [(ms, mr), (ds, dr), (cs, cr)] = &self.0;
        [ms, mr, ds, dr, cs, cr].map(|a| a.swap(0, Ordering::Relaxed))
    }
}

/// What the store keeps: the totals and when counting began.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
struct Kept {
    lanes: [u64; 6],
    since_ms: u64,
}

/// Network usage since the last reset, on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NetworkUsage {
    /// Messages, receipts, typing, presence and the api's other calls.
    pub messages_sent: u64,
    pub messages_received: u64,
    /// Attachments, packs, GIFs, map tiles and avatars.
    pub media_sent: u64,
    pub media_received: u64,
    /// Calls' audio and video.
    pub calls_sent: u64,
    pub calls_received: u64,
    /// When counting began (ms since 1970).
    pub since_ms: u64,
}

/// Adds what `traffic` counted to the store's totals; answers the totals.
pub(crate) async fn flush(actor: &Actor, traffic: &Traffic) -> Option<NetworkUsage> {
    let fresh = traffic.take();
    let kept = actor
        .with(move |m| {
            let mut k: Kept = kv::get_or_default(&m.store, kv::key::NETWORK_USAGE);
            if k.since_ms == 0 {
                k.since_ms = wire::now_ms();
            }
            for (t, f) in k.lanes.iter_mut().zip(fresh) {
                *t = t.saturating_add(f);
            }
            if fresh.iter().any(|&f| f > 0) || k.lanes.iter().all(|&t| t == 0) {
                let _ = kv::put(&m.store, kv::key::NETWORK_USAGE, &k);
            }
            k
        })
        .await;
    match kept {
        Ok(k) => Some(NetworkUsage {
            messages_sent: k.lanes[0],
            messages_received: k.lanes[1],
            media_sent: k.lanes[2],
            media_received: k.lanes[3],
            calls_sent: k.lanes[4],
            calls_received: k.lanes[5],
            since_ms: k.since_ms,
        }),
        Err(_) => {
            // The store is gone (signed out): what was taken isn't lost twice, it's dropped
            // with the account it belonged to.
            None
        }
    }
}

/// How a deleted file is remembered: its message's author and id, and its index.
pub(crate) fn file_key(author: &[u8; 16], id: &[u8; 16], idx: u32) -> String {
    format!("{}{}:{idx}", wire::hex(author), wire::hex(id))
}

/// The files deleted from this device to free space.
pub(crate) fn removed(store: &songbird_app_core::store::Store) -> HashSet<String> {
    kv::get_or_default(store, kv::key::REMOVED_FILES)
}

/// The most deleted files remembered; the oldest are forgotten first (a forgotten one only
/// costs a failed download).
const MAX_REMOVED: usize = 20_000;

/// The kind of a kept file, for Manage storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoredKind {
    Photo,
    Video,
    Voice,
    Document,
}

/// A file this device keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredFile {
    pub chat: [u8; 16],
    pub author: [u8; 16],
    pub id: [u8; 16],
    pub idx: u32,
    pub kind: StoredKind,
    /// Its name as sent, or what it is ("Photo") when it came without one.
    pub name: String,
    pub bytes: u64,
    /// When its message arrived (ms since 1970).
    pub stored_ms: u64,
    /// Whether its chat is locked on this device (the screens keep its name out of the list).
    pub locked: bool,
}

fn kind_and_name(content: &[u8], idx: u32) -> (StoredKind, String) {
    let pointer = usize::try_from(idx)
        .ok()
        .and_then(|i| attachments_of(content).into_iter().nth(i));
    let (mime, name) = pointer
        .map(|p| (p.content_type, p.file_name))
        .unwrap_or_default();
    let kind = if mime.starts_with("image/") {
        StoredKind::Photo
    } else if mime.starts_with("video/") {
        StoredKind::Video
    } else if mime.starts_with("audio/") {
        StoredKind::Voice
    } else {
        StoredKind::Document
    };
    let name = if name.trim().is_empty() {
        match kind {
            StoredKind::Photo => "Photo",
            StoredKind::Video => "Video",
            StoredKind::Voice => "Voice message",
            StoredKind::Document => "Document",
        }
        .to_owned()
    } else {
        name
    };
    (kind, name)
}

impl Core {
    /// Every file this device keeps, largest first (Manage storage).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn stored_files(&self) -> Result<Vec<StoredFile>, CoreError> {
        let s = self.session()?;
        let mut files = s
            .actor
            .with(|m| {
                let locked: Vec<String> = kv::get_or_default(&m.store, kv::key::LOCKED);
                Ok::<_, songbird_app_core::Error>(
                    m.store
                        .file_index()?
                        .into_iter()
                        .map(|f| {
                            let (kind, name) = kind_and_name(&f.content, f.idx);
                            StoredFile {
                                locked: locked.contains(&wire::hex(&f.chat)),
                                chat: f.chat,
                                author: f.author,
                                id: f.id,
                                idx: f.idx,
                                kind,
                                name,
                                bytes: f.bytes,
                                stored_ms: f.stored_ms,
                            }
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .await??;
        files.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(b.stored_ms.cmp(&a.stored_ms)));
        Ok(files)
    }

    /// Deletes kept files, each named by (author, message id, index); their messages stay and
    /// say so. The server keeps a file only until everyone it was sent to has it, so a deleted
    /// file can't be downloaded again. A locked chat's files are left alone (they're managed
    /// only once it's open). Answers the bytes freed.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn delete_stored_files(
        &self,
        files: Vec<([u8; 16], [u8; 16], u32)>,
    ) -> Result<u64, CoreError> {
        let s = self.session()?;
        let freed = s
            .actor
            .with(move |m| {
                let locked: Vec<String> = kv::get_or_default(&m.store, kv::key::LOCKED);
                let mut removed: Vec<String> = kv::get_or_default(&m.store, kv::key::REMOVED_FILES);
                let mut freed = 0u64;
                for (author, id, idx) in files {
                    let chat = m.store.message(&author, &id)?.map(|r| r.chat);
                    if chat.is_some_and(|c| locked.contains(&wire::hex(&c))) {
                        continue;
                    }
                    let n = m.store.drop_file(&author, &id, idx)?;
                    if n > 0 {
                        freed = freed.saturating_add(n);
                        removed.push(file_key(&author, &id, idx));
                    }
                }
                if removed.len() > MAX_REMOVED {
                    removed.drain(..removed.len() - MAX_REMOVED);
                }
                kv::put(&m.store, kv::key::REMOVED_FILES, &removed)?;
                Ok::<_, songbird_app_core::Error>(freed)
            })
            .await??;
        self.shared().views.touch();
        Ok(freed)
    }

    /// Network usage on this device since the last reset.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn network_usage(&self) -> Result<NetworkUsage, CoreError> {
        let s = self.session()?;
        flush(&s.actor, &self.shared().traffic)
            .await
            .ok_or(CoreError::Stopped(crate::actor::Stopped))
    }

    /// Starts network usage again from zero, from now.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn reset_network_usage(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        let traffic = Arc::clone(&self.shared().traffic);
        s.actor
            .with(move |m| {
                traffic.take();
                kv::put(
                    &m.store,
                    kv::key::NETWORK_USAGE,
                    &Kept {
                        lanes: [0; 6],
                        since_ms: wire::now_ms(),
                    },
                )
            })
            .await??;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_paths_and_storage_urls_are_media() {
        assert_eq!(lane_of("https://api.example/v1/attachments/x"), Lane::Media);
        assert_eq!(lane_of("https://bucket.example/obj?sig=1"), Lane::Media);
        assert_eq!(lane_of("https://api.example/v1/gifs/search"), Lane::Media);
        assert_eq!(lane_of("https://api.example/v1/keys/fetch"), Lane::Messages);
    }

    #[test]
    fn traffic_is_taken_once_by_lane() {
        let t = Traffic::default();
        t.count(Lane::Messages, 10, 20);
        t.count(Lane::Calls, 1, 2);
        t.count(Lane::Messages, 5, 0);
        assert_eq!(t.take(), [15, 20, 0, 0, 1, 2]);
        assert_eq!(t.take(), [0; 6]);
    }

    #[test]
    fn a_file_without_a_name_says_what_it_is() {
        assert_eq!(
            kind_and_name(&[], 0),
            (StoredKind::Document, "Document".into())
        );
    }
}
