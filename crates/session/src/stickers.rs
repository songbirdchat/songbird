//! Stickers and GIFs: the built-in pack, the packs installed on this device,
//! and GIF search through Songbird's privacy proxy.
//!
//! - **The built-in pack** ("Songbird friends") is emoji drawn by each device's own font; its
//!   stickers carry no data.
//! - **Installed packs** come from a link (`https://songbird.chat/pack#…`): fetched without an
//!   account, every object opened and checked against the manifest, and kept in the encrypted
//!   store. Sending one of their stickers attaches the artwork, so the receiver needs nothing
//!   installed.
//! - **GIFs** are searched through `api`, which asks the provider with its own key and nothing of
//!   the person's; the files come through `api` too (`/v1/gifs/media/<token>`), so the provider's
//!   CDN never sees the app either. A GIF is sent as an encrypted photo like any other.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::{Value, json};
use songbird_content::pack::Kind;

use crate::core::{Core, CoreError};

/// The built-in pack's name.
pub const BUILTIN_PACK_NAME: &str = "Songbird friends";

/// The built-in stickers, in order: a sticker's number is its place here.
pub const BUILTIN_STICKERS: [&str; 12] = [
    "🦉", "🐦", "🦊", "🐻", "🐼", "🐸", "🌻", "🍀", "🎈", "🧁", "☕", "🚲",
];

/// The longest GIF search (the proxy's own limit).
pub const MAX_GIF_QUERY: usize = 64;

/// The deepest page of GIF results the proxy serves.
const MAX_GIF_OFFSET: u32 = 4_999;

/// How long a GIF file may take to arrive.
const GIF_DEADLINE: Duration = Duration::from_secs(30);

/// The largest GIF file taken (the proxy sends the provider's downsized renditions).
pub(crate) const MAX_GIF_BYTES: usize = 15 * 1024 * 1024;

/// What a pack is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackKind {
    /// Stickers.
    Stickers,
    /// A chat scene: a background both people see.
    Scene,
    /// Short sounds sent like stickers.
    Sounds,
    /// Inline emoticons, matched by shortcodes.
    Emoticons,
}

impl PackKind {
    /// The format's kind.
    #[must_use]
    pub(crate) const fn wire(self) -> Kind {
        match self {
            Self::Stickers => Kind::Stickers,
            Self::Scene => Kind::Scene,
            Self::Sounds => Kind::Sounds,
            Self::Emoticons => Kind::Emoticons,
        }
    }

    pub(crate) fn of(kind: Kind) -> Option<Self> {
        match kind {
            Kind::Stickers => Some(Self::Stickers),
            Kind::Scene => Some(Self::Scene),
            Kind::Sounds => Some(Self::Sounds),
            Kind::Emoticons => Some(Self::Emoticons),
            Kind::Unspecified => None,
        }
    }
}

/// One sticker (or sound, scene, emoticon) of an installed pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackItem {
    /// Its object number in the pack.
    pub object: u32,
    /// The emoji it stands for (its first; empty for none).
    pub emoji: String,
    /// Every emoji it stands for (search finds it by any).
    pub all_emoji: Vec<String>,
    /// Its media type (`image/webp`, `image/png`, `audio/ogg` …).
    pub content_type: String,
    /// What it shows, for screen readers (empty when the pack gives none).
    pub description: String,
    /// An animated sticker's loop, in milliseconds; 0 for a still one.
    pub duration_ms: u32,
    /// A sound sticker's sound: another object of the pack (fetch it as any item), or 0.
    pub sound: u32,
    /// An emoticon's shortcodes, as `:name:`.
    pub shortcodes: Vec<String>,
}

/// An installed pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackInfo {
    pub id: [u8; 16],
    pub kind: PackKind,
    pub title: String,
    pub author: String,
    pub items: Vec<PackItem>,
    /// The item shown for the pack (its object number).
    pub cover: u32,
    /// This account made it (it can be deleted from the server).
    pub own: bool,
    /// A scene pack this account made: pictures can be added to it.
    pub mine: bool,
    /// A photo set as a chat's scene, not a pack to list.
    pub photo: bool,
}

impl PackInfo {
    pub(crate) fn of(p: songbird_app_core::packs::Pack) -> Option<Self> {
        Some(Self {
            id: p.id,
            kind: PackKind::of(p.kind)?,
            title: p.title,
            author: p.author,
            cover: p.cover,
            own: p.own,
            items: p
                .items
                .into_iter()
                .map(|i| PackItem {
                    object: i.object,
                    emoji: i.first_emoji().to_owned(),
                    all_emoji: i.emoji,
                    content_type: i.content_type,
                    description: i.description,
                    duration_ms: i.duration_ms,
                    sound: i.sound,
                    shortcodes: i.shortcodes,
                })
                .collect(),
            mine: false,
            photo: false,
        })
    }
}

/// `packs` marked as their scene records (`sp/`) say: whether this account made one and
/// whether it is only a photo set as a chat's scene.
pub(crate) fn with_scenes(
    packs: Vec<PackInfo>,
    kept: &std::collections::HashMap<[u8; 16], crate::scenes::Kept>,
) -> Vec<PackInfo> {
    packs
        .into_iter()
        .map(|mut p| {
            if let Some(k) = kept.get(&p.id) {
                p.mine = k.own && !k.photo;
                p.photo = k.photo;
            }
            p
        })
        .collect()
}

/// One GIF of a search: its size, and the proxy paths of a still frame and the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gif {
    pub id: String,
    pub width: u32,
    pub height: u32,
    /// `/v1/gifs/media/<token>`: a still frame.
    pub still: String,
    /// `/v1/gifs/media/<token>`: the GIF.
    pub gif: String,
}

/// A page of GIFs, and where the next one starts (`None`: no more).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifPage {
    pub gifs: Vec<Gif>,
    pub next: Option<u32>,
}

/// The only paths a GIF file is fetched from: the proxy's own tokens, never a URL an answer
/// could point anywhere.
fn is_gif_media(path: &str) -> bool {
    path.strip_prefix("/v1/gifs/media/").is_some_and(|token| {
        !token.is_empty()
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    })
}

/// The GIFs in the proxy's answer; a GIF whose paths aren't the proxy's is left out.
fn gif_page(v: &Value) -> GifPage {
    let gifs = v
        .get("gifs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|g| {
            let still = g.get("still")?.as_str()?;
            let gif = g.get("gif")?.as_str()?;
            if !is_gif_media(still) || !is_gif_media(gif) {
                return None;
            }
            let side = |k: &str| {
                g.get(k)
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|n| *n > 0)
                    .unwrap_or(1)
            };
            Some(Gif {
                id: g.get("id")?.as_str()?.to_owned(),
                width: side("width"),
                height: side("height"),
                still: still.to_owned(),
                gif: gif.to_owned(),
            })
        })
        .collect();
    let next = v
        .get("next")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n <= MAX_GIF_OFFSET);
    GifPage { gifs, next }
}

impl Core {
    /// The packs installed on this device, in the picker's order.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn packs(&self) -> Result<Vec<PackInfo>, CoreError> {
        let s = self.session()?;
        let packs = s.actor.with(|m| m.packs()).await??;
        Ok(with_scenes(
            packs.into_iter().filter_map(PackInfo::of).collect(),
            &crate::scenes::kept(&s.records),
        ))
    }

    /// Installs a pack from its link (`https://songbird.chat/pack#…`): every object fetched,
    /// opened and checked, then kept on this device. [`Core::pack_install_progress`] follows
    /// it and [`Core::cancel_pack_install`] stops it, keeping nothing.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a link that isn't a pack's, or when cancelled;
    /// [`CoreError`] otherwise.
    pub async fn install_pack(&self, link: String) -> Result<PackInfo, CoreError> {
        let s = self.session()?;
        let link = link.trim().to_owned();
        if songbird_app_core::packs::parse_link(&link).is_none() {
            return Err(CoreError::Invalid("that isn't a sticker pack link"));
        }
        let preview = self.preview_pack(link).await?;
        if !preview.added {
            self.add_previewed_pack(preview.pack.id).await?;
        }
        let _ = s;
        Ok(preview.pack)
    }

    /// The pack being installed: objects done and in all (0 until its manifest is read), or
    /// `None` when none is.
    #[must_use]
    pub fn pack_install_progress(&self) -> Option<(u32, u32)> {
        self.pack_slot().as_ref().map(|p| {
            (
                p.done.load(Ordering::Relaxed),
                p.total.load(Ordering::Relaxed),
            )
        })
    }

    /// Stops the pack being installed: nothing of it is kept.
    pub fn cancel_pack_install(&self) {
        if let Some(p) = self.pack_slot().as_ref() {
            p.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn pack_slot(
        &self,
    ) -> std::sync::MutexGuard<'_, Option<Arc<songbird_app_core::packs::InstallProgress>>> {
        self.shared()
            .pack_install
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Clears the install progress if it's still `progress`'s.
    pub(crate) fn clear_pack_slot(
        &self,
        progress: &Arc<songbird_app_core::packs::InstallProgress>,
    ) {
        let mut slot = self.pack_slot();
        if slot.as_ref().is_some_and(|x| Arc::ptr_eq(x, progress)) {
            *slot = None;
        }
    }

    /// One object of an installed pack (a sticker's artwork, a sound).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] when the pack or the object isn't here.
    pub async fn pack_item(&self, pack: [u8; 16], object: u32) -> Result<Vec<u8>, CoreError> {
        let s = self.session()?;
        let bytes = s.actor.with(move |m| m.pack_item(&pack, object)).await??;
        bytes
            .map(|b| b.to_vec())
            .ok_or(CoreError::Invalid("that sticker isn't installed"))
    }

    /// Removes an installed pack (stickers already sent stay in their chats).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn remove_pack(&self, pack: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor.with(move |m| m.remove_pack(&pack)).await??;
        crate::scenes::record_removed(&s.records, &pack);
        self.packs_changed(Some(pack)).await
    }

    /// Moves an installed pack up or down the picker.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn move_pack(&self, pack: [u8; 16], up: bool) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor.with(move |m| m.move_pack(&pack, up)).await??;
        self.packs_changed(None).await
    }

    /// Sends a sticker to `chat`: the built-in pack's `object`-th sticker (`pack` `None`), or an
    /// installed pack's object, its artwork attached.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a built-in sticker that doesn't exist; [`CoreError`].
    pub async fn send_sticker(
        &self,
        target: impl Into<crate::SendTarget>,
        pack: Option<[u8; 16]>,
        object: u32,
    ) -> Result<[u8; 16], CoreError> {
        let target = target.into();
        let s = self.session()?;
        let emoji = match pack {
            None => usize::try_from(object)
                .ok()
                .and_then(|i| BUILTIN_STICKERS.get(i))
                .map(|e| (*e).to_owned())
                .ok_or(CoreError::Invalid("there's no such sticker"))?,
            Some(id) => self
                .packs()
                .await?
                .into_iter()
                .find(|p| p.id == id)
                .and_then(|p| p.items.into_iter().find(|i| i.object == object))
                .map(|i| i.emoji)
                .ok_or(CoreError::Invalid("that sticker isn't installed"))?,
        };
        if let Some(p) = pack {
            // It goes alone, through the media queue like any sticker made here: kept
            // on this device, sent again after a failure.
            let (entry, art, sound) = self.pack_sticker_entry(p, object).await?;
            let id = self
                .queue_sticker(
                    target,
                    art.clone(),
                    entry.description.clone(),
                    emoji,
                    sound.clone(),
                )
                .await?;
            self.remember_recent(entry, Some(art), sound).await;
            return Ok(id);
        }
        let id = s
            .actor
            .run(move |m| {
                Box::pin(async move {
                    crate::stories::check_target(m, target)?;
                    Ok::<_, CoreError>(
                        Box::pin(m.send_sticker(target, None, object, &emoji)).await?,
                    )
                })
            })
            .await??;
        self.shared().views.touch();
        self.note_recent_sticker(id).await;
        Ok(id)
    }

    /// GIFs for `query` (trending when it's empty), from `offset`, through the privacy proxy.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a search longer than [`MAX_GIF_QUERY`]; the server's answer,
    /// in words.
    pub async fn gifs(&self, query: String, offset: u32) -> Result<GifPage, CoreError> {
        let s = self.session()?;
        let q = query.trim();
        if q.chars().count() > MAX_GIF_QUERY {
            return Err(CoreError::Invalid("that search is too long"));
        }
        let offset = offset.min(MAX_GIF_OFFSET);
        let v = if q.is_empty() {
            crate::answers::json(
                &s.net,
                "POST",
                "/v1/gifs/trending",
                Some(json!({ "offset": offset })),
            )
            .await?
        } else {
            crate::answers::json(
                &s.net,
                "POST",
                "/v1/gifs/search",
                Some(json!({ "q": q, "offset": offset })),
            )
            .await?
        };
        Ok(gif_page(&v))
    }

    /// A GIF file (or its still frame) from a path [`Core::gifs`] gave, through the proxy.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for any other path; a network failure when it doesn't arrive.
    pub async fn gif_file(&self, path: String) -> Result<Vec<u8>, CoreError> {
        let s = self.session()?;
        if !is_gif_media(&path) {
            return Err(CoreError::Invalid("that isn't a GIF from the search"));
        }
        let r = s
            .net
            .api()
            .unsigned("GET", &path, None, GIF_DEADLINE)
            .await
            .map_err(|_| CoreError::Messenger(songbird_app_core::Error::Network))?;
        if r.status != 200 {
            return Err(crate::answers::explain(r.status, &r.body));
        }
        if r.body.len() > MAX_GIF_BYTES {
            return Err(CoreError::Invalid("that GIF is too large"));
        }
        Ok(r.body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gif_files_come_only_from_the_proxy() {
        assert!(is_gif_media("/v1/gifs/media/abc-DEF_1.2"));
        for bad in [
            "/v1/gifs/media/",
            "https://media.giphy.com/x.gif",
            "/v1/gifs/media/../../v1/account",
            "/v1/gifs/media/a?b=c",
            "//evil.example/v1/gifs/media/a",
            "/v1/account",
        ] {
            assert!(!is_gif_media(bad), "{bad}");
        }
    }

    #[test]
    fn a_page_keeps_only_proxied_gifs() {
        let v = json!({
            "gifs": [
                { "id": "1", "width": 200, "height": 100, "still": "/v1/gifs/media/s1", "gif": "/v1/gifs/media/g1" },
                { "id": "2", "width": 0, "still": "/v1/gifs/media/s2", "gif": "/v1/gifs/media/g2" },
                { "id": "3", "width": 10, "height": 10, "still": "https://cdn.example/s", "gif": "/v1/gifs/media/g3" },
                { "width": 10, "height": 10, "still": "/v1/gifs/media/s4", "gif": "/v1/gifs/media/g4" }
            ],
            "next": 25
        });
        let page = gif_page(&v);
        assert_eq!(page.gifs.len(), 2);
        assert_eq!((page.gifs[0].width, page.gifs[0].height), (200, 100));
        assert_eq!((page.gifs[1].width, page.gifs[1].height), (1, 1));
        assert_eq!(page.next, Some(25));
        assert_eq!(gif_page(&json!({ "next": 9_999 })).next, None);
    }
}
