//! Media: photos, videos, voice messages and files, sent and fetched without
//! holding the actor while bytes move. Sending stores the message and this device's
//! copy on the actor (no network), then each file is encrypted, uploaded off the actor and
//! recorded, and the message goes; a failure for want of a connection leaves it Sending, paused
//! where it stopped, and it goes on after the next connect with the same id (`uploads.rs`,
//! which also shows how far each upload has gone). Fetching reads the file
//! here, or downloads and verifies it off the actor and keeps it.
//!
//! Several photos and videos sent together go as an album: each its own message,
//! sharing the album's id.

use songbird_app_core::attachments::{AlbumRef, FileMeta};
use songbird_app_core::messenger::{FileAt, attachments_of};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use zeroize::Zeroizing;

use crate::actor::Actor;
use crate::conversation::ensure_not_left;
use crate::core::{Core, CoreError};
use crate::net::CoreNet;
use crate::wire;

type FileKey = ([u8; 16], [u8; 16], u32);

/// Shared by automatic and manual downloads for one account session.
/// A waiter always checks the store again after the first reader finishes.
/// No attachment bytes or error results are cached here.
#[derive(Default)]
pub(crate) struct Downloads(Mutex<HashMap<FileKey, Weak<AsyncMutex<()>>>>);

impl std::fmt::Debug for Downloads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Downloads").finish_non_exhaustive()
    }
}

impl Downloads {
    async fn lock(&self, key: FileKey) -> OwnedMutexGuard<()> {
        let gate = {
            let mut active = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            active.retain(|_, entry| entry.strong_count() > 0);
            let slot = active.entry(key).or_default();
            slot.upgrade().unwrap_or_else(|| {
                let gate = Arc::new(AsyncMutex::new(()));
                *slot = Arc::downgrade(&gate);
                gate
            })
        };
        gate.lock_owned().await
    }
}

/// A file to send.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutgoingFile {
    /// Its bytes (a photo's metadata is stripped before it is stored or sent).
    pub bytes: Vec<u8>,
    /// Its type (`image/jpeg`).
    pub mime: String,
    /// Its name.
    pub name: String,
    /// Pixels, for photos and videos.
    pub width: u32,
    /// Pixels.
    pub height: u32,
    /// Milliseconds, for audio and video.
    pub duration_ms: u32,
    /// A voice message.
    pub voice: bool,
    /// A GIF.
    pub gif: bool,
    /// Voice messages: amplitude samples.
    pub waveform: Vec<u8>,
    /// A photo's blurred stand-in, at most 128 characters.
    pub blurhash: String,
}

/// The most bytes one file may have (the server's object limit, PROTOCOL §7).
pub const MAX_FILE: usize = 100 * 1024 * 1024;
/// The most items an album has.
pub const MAX_ALBUM: usize = 30;

impl OutgoingFile {
    fn meta(&self, caption: &str) -> FileMeta {
        FileMeta {
            content_type: self.mime.clone(),
            file_name: self.name.clone(),
            width: self.width,
            height: self.height,
            duration_ms: self.duration_ms,
            flags: u32::from(self.voice) | (u32::from(self.gif) << 2),
            waveform: self.waveform.clone(),
            caption: caption.to_owned(),
            blurhash: self.blurhash.chars().take(128).collect(),
        }
    }

    fn visual(&self) -> bool {
        !self.voice && (self.mime.starts_with("image/") || self.mime.starts_with("video/"))
    }
}

/// Uploads pending message `id`'s files, telling `views` how far they go, then sends it.
/// Answers `true` when it stopped for want of a connection (the message stays Sending and goes
/// on later).
pub(crate) async fn finish(
    handle: &tokio::runtime::Handle,
    actor: &Actor,
    net: &CoreNet,
    views: &Arc<crate::views::Views>,
    id: [u8; 16],
) -> Result<bool, CoreError> {
    loop {
        let job = actor
            .run(move |m| Box::pin(async move { m.next_upload(&id).await }))
            .await?;
        let job = match job {
            Ok(Some(job)) => job,
            Ok(None) => break,
            Err(songbird_app_core::Error::Network) => return Ok(true),
            Err(e) => return Err(e.into()),
        };
        let tell = crate::uploads::progress(
            views,
            id,
            u32::try_from(job.index()).unwrap_or(u32::MAX),
            u32::try_from(job.files()).unwrap_or(u32::MAX),
            job.size(),
        );
        let net2 = net.clone();
        let h = handle.clone();
        let uploaded = handle
            .spawn_blocking(move || {
                h.block_on(async move { (job.upload_with(&net2, tell).await, job) })
            })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))?;
        match uploaded {
            (Ok(object), job) => actor.with(move |m| m.uploaded(job, object)).await??,
            (Err(songbird_app_core::Error::Network), _) => return Ok(true),
            (Err(e), _) => {
                let _ = actor.with(move |m| m.abandon_media(&id)).await;
                return Err(e.into());
            }
        }
    }
    match actor
        .run(move |m| Box::pin(async move { m.finish_media(&id).await }))
        .await?
    {
        Ok(()) => Ok(false),
        Err(songbird_app_core::Error::Network) => Ok(true),
        Err(e) => {
            let _ = actor.with(move |m| m.abandon_media(&id)).await;
            Err(e.into())
        }
    }
}

/// Reads file `idx` of a message: here, or downloaded off the actor, verified and kept.
pub(crate) async fn fetch(
    handle: &tokio::runtime::Handle,
    actor: &Actor,
    net: &CoreNet,
    author: [u8; 16],
    id: [u8; 16],
    idx: u32,
) -> Result<Zeroizing<Vec<u8>>, CoreError> {
    let gate = net.downloads.lock((author, id, idx)).await;
    let at = actor
        .with(move |m| {
            let at = m.file_here(&author, &id, idx)?;
            // Deleted here to free space: the server let it go once everyone had it.
            let gone = matches!(at, FileAt::Fetch(_))
                && crate::usage::removed(&m.store)
                    .contains(&crate::usage::file_key(&author, &id, idx));
            Ok::<_, songbird_app_core::Error>((!gone).then_some(at))
        })
        .await??;
    match at.ok_or(CoreError::Invalid(
        "this file was deleted from this device to free space",
    ))? {
        FileAt::Here(bytes) => Ok(bytes),
        FileAt::Fetch(pointer) => {
            let net2 = net.clone();
            let h = handle.clone();
            let (bytes, pointer) = handle
                .spawn_blocking(move || {
                    h.block_on(async move {
                        songbird_app_core::attachments::download_unconfirmed(&net2, &pointer)
                            .await
                            .map(|bytes| (bytes, pointer))
                    })
                })
                .await
                .map_err(|_| CoreError::Stopped(crate::actor::Stopped))??;
            let kept = Zeroizing::new(bytes.to_vec());
            actor
                .with(move |m| m.keep_file(&author, &id, idx, &kept))
                .await??;
            drop(gate);
            // The final confirmation may immediately delete the remote object.
            songbird_app_core::attachments::confirm_download(net, &pointer).await;
            Ok(bytes)
        }
    }
}

impl Core {
    /// Sends `files` to `chat` with `caption`: photos and videos together go as an album (the
    /// caption on the first), anything else as one message. The answer is each message's id.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for no files, too many, or one too large.
    pub async fn send_files(
        &self,
        target: impl Into<crate::SendTarget>,
        files: Vec<OutgoingFile>,
        caption: String,
    ) -> Result<Vec<[u8; 16]>, CoreError> {
        let target = target.into();
        let chat = target.chat();
        if files.is_empty() {
            return Err(CoreError::Invalid("there's nothing to send"));
        }
        if files.len() > MAX_ALBUM {
            return Err(CoreError::Invalid("send up to 30 at once"));
        }
        if files
            .iter()
            .any(|f| f.bytes.is_empty() || f.bytes.len() > MAX_FILE)
        {
            return Err(CoreError::Invalid("a file is empty or larger than 100 MB"));
        }
        let s = self.session()?;
        let caption = caption.trim();
        if caption.len() > songbird_content::validate::MAX_CAPTION {
            return Err(CoreError::Invalid("that caption is too long"));
        }
        let caption = caption.to_owned();
        let album = files.len() > 1 && files.iter().all(OutgoingFile::visual);
        // What each message holds: an album's items one each, else everything in one.
        let batches: Vec<(Vec<OutgoingFile>, Option<AlbumRef>, String)> = if album {
            let id = wire::random::<16>();
            let count = u32::try_from(files.len()).unwrap_or(u32::MAX);
            files
                .into_iter()
                .enumerate()
                .map(|(i, f)| {
                    let index = u32::try_from(i).unwrap_or(u32::MAX);
                    let text = if i == 0 {
                        caption.clone()
                    } else {
                        String::new()
                    };
                    (vec![f], Some(AlbumRef { id, index, count }), text)
                })
                .collect()
        } else {
            vec![(files, None, caption)]
        };
        let mut ids = Vec::with_capacity(batches.len());
        for (batch, album, text) in batches {
            let files: Vec<(Vec<u8>, FileMeta)> = batch
                .iter()
                .map(|f| (f.bytes.clone(), f.meta(&text)))
                .collect();
            let id = s
                .actor
                .with(move |m| {
                    crate::stories::check_target(m, target)?;
                    ensure_not_left(m, chat)?;
                    let prepared = if m.is_group(&chat) {
                        m.prepare_group_files_in(&chat, files, &text, album)
                    } else {
                        m.prepare_files_in(target, files, &text, album)
                    };
                    prepared.map_err(CoreError::from)
                })
                .await??;
            self.shared().views.touch();
            ids.push(id);
        }
        self.upload_and_send(ids.clone())?;
        Ok(ids)
    }

    /// Uploads the files of stored messages `ids` and sends each, on the core's
    /// threads; the screens follow the messages' status.
    pub(crate) fn upload_and_send(&self, ids: Vec<[u8; 16]>) -> Result<(), CoreError> {
        let s = self.session()?;
        let (handle, actor, net, views) = (
            self.handle(),
            s.actor.clone(),
            s.net.clone(),
            Arc::clone(&self.shared().views),
        );
        self.handle().spawn(async move {
            for id in ids {
                if let Err(e) = crate::uploads::run(&handle, &actor, &net, &views, id).await {
                    log::warn!("a file message wasn't sent: {e}");
                }
            }
        });
        Ok(())
    }

    /// Sends a sticker made on this device: a keyboard's sticker made from a photo, or
    /// a Genmoji sent alone. It goes as a sticker of no pack, its artwork (a PNG or WebP up to
    /// 1 MiB) attached and `description` kept for screen readers.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for anything else; [`CoreError`].
    pub async fn send_own_sticker(
        &self,
        chat: impl Into<crate::SendTarget>,
        bytes: Vec<u8>,
        description: String,
    ) -> Result<[u8; 16], CoreError> {
        self.send_made_sticker(chat, bytes, description, String::new(), None)
            .await
    }

    /// Sends a sticker made on this device (still or animated), standing for `emoji`, with a
    /// sound beside it if it has one: `sound` an `audio/mp4` of at most 10 s, checked
    /// and its metadata blanked first.
    ///
    /// # Errors
    /// As [`Core::send_own_sticker`]; [`CoreError::Invalid`] for a sound that isn't one.
    pub async fn send_made_sticker(
        &self,
        chat: impl Into<crate::SendTarget>,
        bytes: Vec<u8>,
        description: String,
        emoji: String,
        sound: Option<Vec<u8>>,
    ) -> Result<[u8; 16], CoreError> {
        let id = self
            .queue_sticker(chat, bytes, description, emoji, sound)
            .await?;
        self.note_recent_sticker(id).await;
        Ok(id)
    }

    /// Puts a sticker with its artwork (and sound) in the media queue, as photos go: kept on
    /// this device, uploaded and sent by the queue, again after a failure or offline.
    pub(crate) async fn queue_sticker(
        &self,
        target: impl Into<crate::SendTarget>,
        bytes: Vec<u8>,
        description: String,
        emoji: String,
        sound: Option<Vec<u8>>,
    ) -> Result<[u8; 16], CoreError> {
        let target = target.into();
        let chat = target.chat();
        if let Some(s) = &sound {
            crate::sticker_making::clean_sound(s)?;
        }
        if songbird_app_core::inline::image_type(&bytes).is_none()
            || bytes.len() > songbird_app_core::inline::MAX_OWN_STICKER
        {
            return Err(CoreError::Invalid(
                "a sticker is a PNG or WebP image up to 1 MB",
            ));
        }
        let s = self.session()?;
        let id = s
            .actor
            .with(move |m| {
                crate::stories::check_target(m, target)?;
                ensure_not_left(m, chat)?;
                m.prepare_own_sticker(target, &bytes, &description, &emoji, sound.as_deref())
                    .map_err(CoreError::from)
            })
            .await??;
        self.shared().views.touch();
        self.upload_and_send(vec![id])?;
        Ok(id)
    }

    /// Sends one photo or video to be viewed once: each receiving device shows it
    /// once, then deletes it, and this device keeps no copy. A photo's metadata is stripped
    /// first, as other photos' are.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for anything but one photo or video up to [`MAX_FILE`]; the
    /// upload's or the send's failure.
    pub async fn send_view_once(
        &self,
        target: impl Into<crate::SendTarget>,
        file: OutgoingFile,
    ) -> Result<[u8; 16], CoreError> {
        let target = target.into();
        let chat = target.chat();
        if !file.visual() || file.gif {
            return Err(CoreError::Invalid(
                "only a photo or a video can be sent to view once",
            ));
        }
        if file.bytes.is_empty() || file.bytes.len() > MAX_FILE {
            return Err(CoreError::Invalid("a file is empty or larger than 100 MB"));
        }
        let s = self.session()?;
        let meta = file.meta("");
        let bytes = if file.mime.starts_with("image/") {
            songbird_app_core::metadata::strip(&file.bytes)
        } else {
            file.bytes
        };
        let id = s
            .actor
            .run(move |m| {
                Box::pin(async move {
                    crate::stories::check_target(m, target)?;
                    ensure_not_left(m, chat)?;
                    m.send_view_once(target, &bytes, &meta)
                        .await
                        .map_err(CoreError::from)
                })
            })
            .await??;
        self.shared().views.touch();
        Ok(id)
    }

    /// File `idx` of a message: from this device, else downloaded, verified and kept.
    ///
    /// # Errors
    /// [`CoreError`] (a view-once file already shown is gone for good).
    pub async fn file(
        &self,
        author: [u8; 16],
        id: [u8; 16],
        idx: u32,
    ) -> Result<Vec<u8>, CoreError> {
        let s = self.session()?;
        let (handle, actor, net) = (self.handle(), s.actor.clone(), s.net.clone());
        let bytes = self
            .handle()
            .spawn(async move { fetch(&handle, &actor, &net, author, id, idx).await })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))??;
        Ok(bytes.to_vec())
    }

    /// Forwards a message's files (and its caption) to each of `to`, read from this device or
    /// downloaded first; each goes as a new upload.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn forward_files(
        &self,
        author: [u8; 16],
        id: [u8; 16],
        to: Vec<[u8; 16]>,
    ) -> Result<Vec<[u8; 16]>, CoreError> {
        let s = self.session()?;
        let row = s
            .actor
            .with(move |m| m.store.message(&author, &id))
            .await??
            .ok_or(CoreError::Invalid("that message is gone"))?;
        if songbird_app_core::messenger::view_once_in(&row.content) {
            return Err(CoreError::Invalid("a view once message can't be forwarded"));
        }
        let pointers = attachments_of(&row.content);
        let mut files = Vec::with_capacity(pointers.len());
        for (i, p) in pointers.iter().enumerate() {
            let bytes = self
                .file(author, id, u32::try_from(i).unwrap_or(u32::MAX))
                .await?;
            files.push(OutgoingFile {
                bytes,
                mime: p.content_type.clone(),
                name: p.file_name.clone(),
                width: p.width,
                height: p.height,
                duration_ms: p.duration_ms,
                voice: p.flags & 1 != 0,
                gif: p.flags & 4 != 0,
                waveform: Vec::new(),
                blurhash: String::new(),
            });
        }
        let caption = pointers
            .first()
            .map(|file| crate::conversation::caption_of(&row, file))
            .unwrap_or_default();
        let mut ids = Vec::new();
        for chat in to {
            ids.extend(
                self.send_files(chat, files.clone(), caption.clone())
                    .await?,
            );
        }
        Ok(ids)
    }
}

/// A photo's blurred stand-in from the photo drawn small: `rgb` is 3 bytes a pixel,
/// rows top to bottom, at most 64 pixels a side (32 suits). Empty when it can't be made; the
/// photo is still sent without one. The apps draw the photo small with their own decoders.
#[must_use]
pub fn blurhash_of_pixels(rgb: &[u8], width: u32, height: u32) -> String {
    if width == 0 || height == 0 || width > 64 || height > 64 {
        return String::new();
    }
    let (x, y) = if width >= height { (4, 3) } else { (3, 4) };
    songbird_app_core::blurhash::encode(x, y, width, height, rgb).unwrap_or_default()
}

/// The picture a stand-in describes: `width` × `height` pixels of opaque RGBA, at most 64 a
/// side. `None` for a hash that isn't one.
#[must_use]
pub fn blurhash_pixels(hash: &str, width: u32, height: u32) -> Option<Vec<u8>> {
    songbird_app_core::blurhash::decode(hash, width, height)
}

#[cfg(test)]
mod blurhash_tests {
    use super::{blurhash_of_pixels, blurhash_pixels};

    #[test]
    fn a_photo_drawn_small_round_trips() {
        let (w, h) = (32u32, 24u32);
        let rgb: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let x = u8::try_from(i % w * 8).unwrap_or(255);
                [x, 128, 255 - x]
            })
            .collect();
        let hash = blurhash_of_pixels(&rgb, w, h);
        assert!(!hash.is_empty() && hash.len() <= 128);
        let px = blurhash_pixels(&hash, 8, 6).expect("decodes");
        assert_eq!(px.len(), 8 * 6 * 4);
    }

    #[test]
    fn nonsense_makes_none() {
        assert_eq!(blurhash_of_pixels(&[], 0, 0), "");
        assert_eq!(blurhash_of_pixels(&[0; 3], 100, 1), "");
        assert!(blurhash_pixels("nope", 8, 8).is_none());
    }
}

#[test]
fn same_file_waits_while_other_downloads_and_sessions_continue() {
    use futures_util::FutureExt as _;

    let first = Downloads::default();
    let second = Downloads::default();
    let key = ([1; 16], [2; 16], 0);
    let held = first.lock(key).now_or_never().expect("uncontended");
    assert!(first.lock(key).now_or_never().is_none());
    assert!(first.lock((key.0, key.1, 1)).now_or_never().is_some());
    assert!(second.lock(key).now_or_never().is_some());
    drop(held);
    assert!(first.lock(key).now_or_never().is_some());
}
