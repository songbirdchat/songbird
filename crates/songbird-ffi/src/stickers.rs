//! Stickers and GIFs for the apps (MSG-57): the built-in pack, installed packs (install from a
//! link, artwork, reorder, remove), sending a sticker, and GIF search through the privacy proxy.
#![allow(
    clippy::needless_pass_by_value,
    reason = "BoltFFI's exports take their arguments as owned values from the other side"
)]

use boltffi::{data, export};
use songbird_session as core;

use crate::{CoreFailure, SongbirdCore, id16};

/// A picture inside a text, to send (D-0323).
#[data]
#[derive(Clone, PartialEq, Eq)]
pub struct PictureToSend {
    /// A PNG or WebP, up to 256 KiB.
    pub bytes: Vec<u8>,
    /// What it shows (a Genmoji's own words): the text where it can't be drawn.
    pub description: String,
}

impl std::fmt::Debug for PictureToSend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PictureToSend { .. }")
    }
}

/// How far a pack's install has got: objects fetched and checked, of `total`.
#[data]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PackProgress {
    pub done: u32,
    pub total: u32,
}

/// What a pack is for.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackKind {
    Stickers,
    /// A chat scene: a background both people see.
    Scene,
    /// Short sounds sent like stickers.
    Sounds,
    /// Inline emoticons, matched by shortcodes.
    Emoticons,
}

impl From<core::PackKind> for PackKind {
    fn from(k: core::PackKind) -> Self {
        match k {
            core::PackKind::Stickers => Self::Stickers,
            core::PackKind::Scene => Self::Scene,
            core::PackKind::Sounds => Self::Sounds,
            core::PackKind::Emoticons => Self::Emoticons,
        }
    }
}

/// One sticker (or sound, scene, emoticon) of an installed pack.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackItem {
    /// Its object number in the pack.
    pub object: u32,
    /// The emoji it stands for.
    pub emoji: String,
    /// Its media type (`image/webp`, `image/png`, `audio/ogg` …).
    pub content_type: String,
}

/// An installed pack.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackInfo {
    /// The pack (16 bytes).
    pub id: Vec<u8>,
    pub kind: PackKind,
    pub title: String,
    pub author: String,
    pub items: Vec<PackItem>,
}

impl From<core::PackInfo> for PackInfo {
    fn from(p: core::PackInfo) -> Self {
        Self {
            id: p.id.to_vec(),
            kind: p.kind.into(),
            title: p.title,
            author: p.author,
            items: p
                .items
                .into_iter()
                .map(|i| PackItem {
                    object: i.object,
                    emoji: i.emoji,
                    content_type: i.content_type,
                })
                .collect(),
        }
    }
}

/// One GIF of a search: its size, and the proxy paths of a still frame and the file (fetch
/// them with [`SongbirdCore::gif_file`]).
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifInfo {
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub still: String,
    pub gif: String,
}

/// A page of GIFs, and where the next one starts (`None`: no more).
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifPage {
    pub gifs: Vec<GifInfo>,
    pub next: Option<u32>,
}

#[export]
impl SongbirdCore {
    /// The built-in pack's name ("Songbird friends").
    pub fn builtin_pack_name(&self) -> String {
        core::BUILTIN_PACK_NAME.to_owned()
    }

    /// The built-in stickers, in order: a sticker's number is its place in this list.
    pub fn builtin_stickers(&self) -> Vec<String> {
        core::BUILTIN_STICKERS
            .iter()
            .map(|e| (*e).to_owned())
            .collect()
    }

    /// The packs installed on this device, in the picker's order.
    pub async fn packs(&self) -> Result<Vec<PackInfo>, CoreFailure> {
        self.on_core(|core| async move { core.packs().await })
            .await
            .map(|v| v.into_iter().map(PackInfo::from).collect())
    }

    /// Installs a pack from its link (`https://songbird.chat/pack#…`).
    pub async fn install_pack(&self, link: String) -> Result<PackInfo, CoreFailure> {
        self.on_core(|core| async move { core.install_pack(link).await })
            .await
            .map(PackInfo::from)
    }

    /// The pack being installed (MSG-94): objects done, of `total` (0 until known); both 0 when
    /// none is.
    pub fn pack_install_progress(&self) -> PackProgress {
        self.core()
            .ok()
            .and_then(|c| c.pack_install_progress())
            .map_or_else(PackProgress::default, |(done, total)| PackProgress {
                done,
                total,
            })
    }

    /// Stops the pack being installed; nothing of it is kept, and its install fails.
    pub fn cancel_pack_install(&self) {
        if let Ok(c) = self.core() {
            c.cancel_pack_install();
        }
    }

    /// One object of an installed pack (a sticker's artwork, a sound).
    pub async fn pack_item(&self, pack: Vec<u8>, object: u32) -> Result<Vec<u8>, CoreFailure> {
        let pack = id16(&pack, "the pack")?;
        self.on_core(|core| async move { core.pack_item(pack, object).await })
            .await
    }

    /// Removes an installed pack (stickers already sent stay in their chats).
    pub async fn remove_pack(&self, pack: Vec<u8>) -> Result<(), CoreFailure> {
        let pack = id16(&pack, "the pack")?;
        self.on_core(|core| async move { core.remove_pack(pack).await })
            .await
    }

    /// Moves an installed pack up or down the picker.
    pub async fn move_pack(&self, pack: Vec<u8>, up: bool) -> Result<(), CoreFailure> {
        let pack = id16(&pack, "the pack")?;
        self.on_core(|core| async move { core.move_pack(pack, up).await })
            .await
    }

    /// Sends a text with pictures inside it (D-0323): a keyboard's Genmoji or stickers among
    /// the words. `text` has U+FFFC where each picture sits, `pictures` are those pictures in
    /// order (each a PNG or WebP up to 256 KiB, with its description); replying to a message
    /// when `reply_author` and `reply_id` are set. Returns the message's id.
    pub async fn send_text_with_pictures(
        &self,
        chat: Vec<u8>,
        text: String,
        pictures: Vec<PictureToSend>,
        reply_author: Option<Vec<u8>>,
        reply_id: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        let reply = match (reply_author, reply_id) {
            (Some(a), Some(i)) => Some((id16(&a, "the author")?, id16(&i, "the message")?)),
            _ => None,
        };
        let pictures = pictures
            .into_iter()
            .map(|p| core::OutgoingPicture {
                bytes: p.bytes,
                description: p.description,
            })
            .collect();
        self.on_core(move |core| async move {
            core.send_text_with_pictures(chat, text, pictures, reply)
                .await
        })
        .await
        .map(|id| id.to_vec())
    }

    /// Sends a sticker made on this device (D-0323): a keyboard's sticker made from a photo, a
    /// Genmoji alone, or a keyboard's image on Android. `bytes` is a PNG or WebP up to 1 MiB;
    /// `description` says what it shows. Returns the message's id.
    pub async fn send_own_sticker(
        &self,
        chat: Vec<u8>,
        bytes: Vec<u8>,
        description: String,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(
            move |core| async move { core.send_own_sticker(chat, bytes, description).await },
        )
        .await
        .map(|id| id.to_vec())
    }

    /// Sends a sticker: the built-in pack's `object`-th (`pack` `None`), or an installed
    /// pack's object with its artwork attached. Returns the message's id.
    pub async fn send_sticker(
        &self,
        chat: Vec<u8>,
        pack: Option<Vec<u8>>,
        object: u32,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        let pack = pack.map(|p| id16(&p, "the pack")).transpose()?;
        self.on_core(|core| async move { core.send_sticker(chat, pack, object).await })
            .await
            .map(|id| id.to_vec())
    }

    /// GIFs for `query` (trending when it's empty), from `offset`, through the privacy proxy.
    pub async fn gifs(&self, query: String, offset: u32) -> Result<GifPage, CoreFailure> {
        self.on_core(|core| async move { core.gifs(query, offset).await })
            .await
            .map(|p| GifPage {
                gifs: p
                    .gifs
                    .into_iter()
                    .map(|g| GifInfo {
                        id: g.id,
                        width: g.width,
                        height: g.height,
                        still: g.still,
                        gif: g.gif,
                    })
                    .collect(),
                next: p.next,
            })
    }

    /// A GIF file or still frame, from a path [`SongbirdCore::gifs`] gave.
    pub async fn gif_file(&self, path: String) -> Result<Vec<u8>, CoreFailure> {
        self.on_core(|core| async move { core.gif_file(path).await })
            .await
    }
}
