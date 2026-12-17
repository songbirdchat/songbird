//! Favorites, recents, pack previews and packs made on the device (D-0344).
//!
//! - **The shelf** ([`StickerShelf`]) is everything the sticker tray shows: favorites, recents,
//!   the installed packs and the packs being made. It is an observable the screens follow, so a
//!   favorite added on another device or a pack added from a link shows at once.
//! - **A pack's sheet** fetches the pack with no account and keeps nothing until **Add**
//!   ([`Core::preview_pack`], [`Core::add_previewed_pack`]); fetching runs off the messenger, so
//!   messages keep going meanwhile.
//! - **Across devices** (PROTOCOL §10): an added pack is the record `p/<pack>` (its key, its
//!   place, and for one's own pack the delete token); a favorite pack sticker is
//!   `f/<pack>.<object>` (its key, emoji and description). Another device adds the pack or
//!   fetches that one sticker in the background. A sticker of no pack stays on the device that
//!   saved it: the record store isn't for files.
//! - **Making a pack**: pictures are made into stickers off the async threads
//!   ([`songbird_app_core::sticker_art::normalize`]), kept in a draft, and published with a new
//!   pack key and delete token ([`songbird_app_core::messenger::Messenger::publish_draft`]).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use songbird_app_core::packs::{self, Fetched, InstallProgress};
use songbird_app_core::stickers::{
    self as saved, CheckStickerError, Draft, DraftItem, MAX_DRAFT_STICKERS, MAX_DRAFTS,
    MAX_FAVORITES, MAX_RECENT, Origin, Saved, SavedList, StickerKey,
};
use songbird_app_core::{sticker_art, sticker_sound};
use songbird_content::pack::Kind;
use zeroize::Zeroizing;

use crate::actor::Actor;
use crate::core::{Core, CoreError};
use crate::records::Records;
use crate::sticker_making::{MadeSticker, clean_sound};
use crate::stickers::{BUILTIN_STICKERS, PackInfo};
use crate::wire;

/// How many fetched packs the sheets keep while open: the one shown and the one it was opened
/// over (a pack may reach 300 MiB, so no more).
const PREVIEWS_KEPT: usize = 2;
/// How long deleting a pack from the server may take.
const DELETE_DEADLINE: Duration = Duration::from_secs(20);
/// The record of an added pack.
const PACK_RECORD: &str = "p/";
/// The record of a favorite pack sticker.
const FAVORITE_RECORD: &str = "f/";

/// A sticker in favorites or recents, as the tray shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedSticker {
    /// Which sticker (pass it back to send, unsave or add it to a pack).
    pub key: StickerKey,
    /// Where it comes from.
    pub origin: StickerOrigin,
    /// The emoji it stands for.
    pub emoji: String,
    /// What it shows, for screen readers.
    pub description: String,
    /// Its artwork's media type (empty for a built-in sticker, which is its emoji).
    pub content_type: String,
    /// Its artwork is on this device ([`Core::saved_sticker_art`] fetches it otherwise).
    pub has_art: bool,
    /// It has a sound ([`Core::saved_sticker_sound`]) (D-0345).
    pub has_sound: bool,
}

impl SavedSticker {
    fn of(s: &Saved) -> Self {
        Self {
            key: s.key,
            origin: s.key.origin().into(),
            emoji: s.emoji.clone(),
            description: s.description.clone(),
            content_type: s.content_type.clone(),
            has_art: s.has_art,
            has_sound: s.has_sound,
        }
    }
}

/// A sticker in a pack being made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftSticker {
    /// Its id in the draft.
    pub id: [u8; 16],
    /// The emoji it stands for (1 to 3).
    pub emoji: Vec<String>,
    /// What it shows, for screen readers.
    pub description: String,
    /// An animated sticker's loop, in milliseconds; 0 for a still one (D-0345).
    pub duration_ms: u32,
    /// It has a sound ([`Core::draft_sticker_sound`]).
    pub has_sound: bool,
    /// An emoticon's shortcodes, as `:name:` (D-0347).
    pub shortcodes: Vec<String>,
    /// A scene's pixels (0 for stickers and emoticons, which are square).
    pub width: u32,
    /// A scene's pixels.
    pub height: u32,
}

/// A pack being made, as its screen shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftInfo {
    /// Its id on this device.
    pub id: [u8; 16],
    /// What it is: stickers, a chat scene or emoticons (D-0347).
    pub kind: crate::stickers::PackKind,
    /// Its title.
    pub title: String,
    /// Who made it, as they wish to be named (empty: nobody named).
    pub author: String,
    /// The sticker shown for it.
    pub cover: Option<[u8; 16]>,
    /// Its stickers, in order.
    pub stickers: Vec<DraftSticker>,
    /// Its newest published version's pack and link, if any.
    pub published: Option<([u8; 16], String)>,
    /// Changed since it was last published (or never published).
    pub unpublished_changes: bool,
}

impl DraftInfo {
    fn of(d: &Draft) -> Self {
        let published_at = d.published.as_ref().map(|p| p.at_ms);
        Self {
            id: d.id,
            kind: crate::stickers::PackKind::of(d.kind)
                .unwrap_or(crate::stickers::PackKind::Stickers),
            title: d.title.clone(),
            author: d.author.clone(),
            cover: d.cover,
            stickers: d
                .items
                .iter()
                .map(|i| DraftSticker {
                    id: i.id,
                    emoji: i.emoji.clone(),
                    description: i.description.clone(),
                    duration_ms: i.duration_ms,
                    has_sound: i.has_sound,
                    shortcodes: i.shortcodes.clone(),
                    width: i.width,
                    height: i.height,
                })
                .collect(),
            published: d
                .published
                .as_ref()
                .map(|p| (p.pack, packs::link_of(&p.pack, &p.key))),
            unpublished_changes: published_at.is_none_or(|at| d.updated_ms > at),
        }
    }
}

/// Everything the sticker tray shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StickerShelf {
    /// Favorites, newest first.
    pub favorites: Vec<SavedSticker>,
    /// Sent lately, newest first.
    pub recent: Vec<SavedSticker>,
    /// The installed packs, in the tray's order.
    pub packs: Vec<PackInfo>,
    /// The packs being made, last changed first.
    pub drafts: Vec<DraftInfo>,
}

/// A pack as its sheet shows it before it's added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackPreview {
    /// The pack.
    pub pack: PackInfo,
    /// Its link, to share.
    pub link: String,
    /// It is installed on this device already.
    pub added: bool,
}

/// A pack card: what a chat shows for a text that is only a pack's link, before anyone opens it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackCard {
    /// The pack as its manifest says (its stickers' artwork isn't fetched).
    pub pack: PackInfo,
    /// Its cover's artwork, when it has one.
    pub cover: Option<Vec<u8>>,
    /// It is installed on this device already.
    pub added: bool,
}

/// The sticker a message holds, as its menu needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageSticker {
    /// Which sticker.
    pub key: StickerKey,
    /// Where it comes from: a pack it can open, the built-in pack, or no pack.
    pub origin: StickerOrigin,
    /// It is in favorites.
    pub favorite: bool,
    /// It has a sound: the message's file 1 ([`Core::message_sticker_sound`]) (D-0345).
    pub has_sound: bool,
}

/// Where a sticker comes from, for the screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StickerOrigin {
    /// The built-in pack: an emoji.
    Builtin,
    /// A pack anyone holding the sticker can open.
    Pack,
    /// Made on a phone, in no pack.
    NoPack,
}

impl From<Origin> for StickerOrigin {
    fn from(o: Origin) -> Self {
        match o {
            Origin::Builtin => Self::Builtin,
            Origin::Pack => Self::Pack,
            Origin::NoPack => Self::NoPack,
        }
    }
}

/// A sticker of an added pack as favorites and recents keep it: its entry, artwork and sound.
pub(crate) type PackEntry = (Saved, Vec<u8>, Option<Vec<u8>>);

/// Packs fetched for a sheet, newest last.
#[derive(Default)]
pub(crate) struct Previews(Mutex<Vec<Fetched>>);

impl std::fmt::Debug for Previews {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Previews { .. }")
    }
}

impl Previews {
    fn keep(&self, fetched: Fetched) {
        let mut v = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        v.retain(|f| f.pack.id != fetched.pack.id);
        v.push(fetched);
        let extra = v.len().saturating_sub(PREVIEWS_KEPT);
        v.drain(..extra);
    }

    fn get(&self, pack: &[u8; 16]) -> Option<Fetched> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|f| f.pack.id == *pack)
            .cloned()
    }
}

/// A pack fetch's failure, in words.
fn fetch_error(e: songbird_app_core::Error) -> CoreError {
    match e {
        songbird_app_core::Error::Server(404) => {
            CoreError::Invalid("this pack isn't available any more")
        }
        songbird_app_core::Error::Verify | songbird_app_core::Error::Malformed => {
            CoreError::Invalid("this pack is damaged and can't be opened")
        }
        e => e.into(),
    }
}

pub(crate) fn check(e: CheckStickerError) -> CoreError {
    match e {
        CheckStickerError::Emoji => CoreError::Invalid("a sticker stands for 1 to 3 emoji"),
        CheckStickerError::Description => CoreError::Invalid("that description is too long"),
        CheckStickerError::Title => CoreError::Invalid("that name is too long"),
        CheckStickerError::Shortcodes => {
            CoreError::Invalid("an emoticon has 1 to 8 names, like :wave:")
        }
    }
}

pub(crate) fn now_ms() -> u64 {
    wire::now_ms()
}

/// The emoji of a sticker made here, each bounded, empty ones dropped.
fn clean_emoji(emoji: Vec<String>) -> Vec<String> {
    emoji
        .into_iter()
        .map(|e| e.trim().to_owned())
        .filter(|e| !e.is_empty())
        .collect()
}

fn pack_record(pack: &[u8; 16]) -> String {
    format!("{PACK_RECORD}{}", wire::hex(pack))
}

fn favorite_record(key: &StickerKey) -> String {
    format!("{FAVORITE_RECORD}{}.{}", wire::hex(&key.pack), key.object)
}

fn favorite_key_of(record: &str) -> Option<StickerKey> {
    let rest = record.strip_prefix(FAVORITE_RECORD)?;
    let (pack, object) = rest.split_once('.')?;
    Some(StickerKey::in_pack(
        wire::unhex_array(pack)?,
        object.parse().ok()?,
    ))
}

/// What the record of a favorite holds.
fn favorite_value(s: &Saved) -> String {
    json!({
        "k": wire::hex(&s.pack_key[..]),
        "e": s.emoji,
        "d": s.description,
        "c": s.content_type,
        "a": s.at_ms,
    })
    .to_string()
}

fn favorite_of(key: StickerKey, value: &str) -> Option<Saved> {
    let v: Value = serde_json::from_str(value).ok()?;
    let text = |k: &str, most: usize| {
        v.get(k)
            .and_then(Value::as_str)
            .map(|s| saved::one_line(s, most))
            .unwrap_or_default()
    };
    Some(Saved {
        key,
        pack_key: Zeroizing::new(wire::unhex_array(v.get("k")?.as_str()?)?),
        emoji: text("e", saved::MAX_EMOJI_BYTES),
        description: text("d", songbird_content::pack::MAX_DESCRIPTION),
        content_type: text("c", 64),
        has_art: false,
        has_sound: false,
        at_ms: v.get("a").and_then(Value::as_u64).unwrap_or_default(),
    })
}

/// What the record of an added pack holds.
struct PackRecord {
    /// The pack's key.
    key: Zeroizing<[u8; 32]>,
    /// Its place in the tray (the record of a pack with none goes last).
    place: u64,
    /// Its delete token, when this account made it.
    token: Option<Zeroizing<[u8; 32]>>,
}

impl PackRecord {
    fn value(key: &[u8; 32], place: usize, token: Option<&[u8; 32]>) -> String {
        json!({
            "k": wire::hex(key),
            "o": place,
            "t": token.map(|t| wire::hex(t)),
        })
        .to_string()
    }

    fn read(value: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(value).ok()?;
        Some(Self {
            key: Zeroizing::new(wire::unhex_array(v.get("k")?.as_str()?)?),
            place: v.get("o").and_then(Value::as_u64).unwrap_or(u64::MAX),
            token: v
                .get("t")
                .and_then(Value::as_str)
                .and_then(wire::unhex_array)
                .map(Zeroizing::new),
        })
    }
}

/// Writes every installed pack's record, in the tray's order.
async fn share_packs(actor: &Actor, records: &Records) {
    let Ok(Ok(rows)) = actor
        .with(|m| {
            // Scene packs go by their own records (`sp/`, `scenes.rs`), which know a photo or
            // a borrowed pack from one kept for good.
            m.packs()?
                .into_iter()
                .filter(|p| p.kind != Kind::Scene)
                .map(|p| Ok((p.id, p.key, m.store.pack_token(&p.id)?)))
                .collect::<songbird_app_core::Result<Vec<_>>>()
        })
        .await
    else {
        return;
    };
    let edits = rows
        .iter()
        .enumerate()
        .map(|(place, (id, key, token))| {
            (
                pack_record(id),
                Some(PackRecord::value(key, place, token.as_deref())),
            )
        })
        .collect();
    records.put_many(edits);
}

/// Reads the shelf again.
pub(crate) async fn reload(
    actor: &Actor,
    records: &Records,
    shelf: &crate::observable::Observable<StickerShelf>,
) {
    let kept = crate::scenes::kept(records);
    let Ok(Ok(mut next)) = actor
        .with(|m| -> songbird_app_core::Result<StickerShelf> {
            let favorites = m.store.saved_stickers(SavedList::Favorites)?;
            let recent = m.store.saved_stickers(SavedList::Recent)?;
            let packs = m.packs()?;
            let drafts = m.store.drafts()?;
            Ok(StickerShelf {
                favorites: favorites.iter().map(SavedSticker::of).collect(),
                recent: recent.iter().map(SavedSticker::of).collect(),
                packs: packs.into_iter().filter_map(PackInfo::of).collect(),
                drafts: drafts.iter().map(DraftInfo::of).collect(),
            })
        })
        .await
    else {
        return;
    };
    // A photo set as a chat's scene is a pack only underneath (D-0340).
    next.packs = crate::stickers::with_scenes(std::mem::take(&mut next.packs), &kept)
        .into_iter()
        .filter(|p| !p.photo)
        .collect();
    shelf.set(next);
}

/// Makes local what another device changed: packs added or removed, favorites added or
/// removed. Packs and artwork are fetched in the background, off the messenger.
pub(crate) async fn apply_synced(
    actor: &Actor,
    records: &Records,
    net: &crate::net::CoreNet,
    shelf: &crate::observable::Observable<StickerShelf>,
    keys: &[String],
) {
    let mut changed = false;
    for key in keys {
        if let Some(hex) = key.strip_prefix(PACK_RECORD) {
            let Some(id) = wire::unhex_array::<16>(hex) else {
                continue;
            };
            changed |= apply_pack(actor, net, &id, records.get(key).as_deref()).await;
        } else if let Some(fav) = favorite_key_of(key) {
            changed |= apply_favorite(actor, net, fav, records.get(key).as_deref()).await;
        }
    }
    if keys.iter().any(|k| k.starts_with(PACK_RECORD)) {
        let order = synced_order(records);
        let _ = actor.with(move |m| m.store.order_packs(&order)).await;
        changed = true;
    }
    if changed {
        reload(actor, records, shelf).await;
    }
}

/// The packs' order the records give.
fn synced_order(records: &Records) -> Vec<[u8; 16]> {
    let mut v: Vec<(u64, [u8; 16])> = records
        .under(PACK_RECORD)
        .into_iter()
        .filter_map(|(k, v)| {
            let id = wire::unhex_array::<16>(k.strip_prefix(PACK_RECORD)?)?;
            Some((PackRecord::read(&v)?.place, id))
        })
        .collect();
    v.sort_unstable();
    v.into_iter().map(|(_, id)| id).collect()
}

async fn apply_pack(
    actor: &Actor,
    net: &crate::net::CoreNet,
    id: &[u8; 16],
    value: Option<&str>,
) -> bool {
    let id = *id;
    let Some(value) = value else {
        return actor
            .with(move |m| m.remove_pack(&id))
            .await
            .is_ok_and(|r| r.is_ok());
    };
    let Some(PackRecord { key, token, .. }) = PackRecord::read(value) else {
        return false;
    };
    let installed = actor
        .with(move |m| m.store.pack_item(&id, 1).map(|i| i.is_some()))
        .await
        .is_ok_and(|r| r.unwrap_or(false));
    if !installed {
        let Ok(Some(fetched)) = packs::fetch(net, &id, key, &InstallProgress::default()).await
        else {
            return false;
        };
        if actor.with(move |m| m.keep_pack(&fetched)).await.is_err() {
            return false;
        }
    }
    if let Some(token) = token {
        let _ = actor
            .with(move |m| m.store.set_pack_token(&id, &token))
            .await;
    }
    true
}

async fn apply_favorite(
    actor: &Actor,
    net: &crate::net::CoreNet,
    key: StickerKey,
    value: Option<&str>,
) -> bool {
    let Some(value) = value else {
        return actor
            .with(move |m| m.store.unsave_sticker(SavedList::Favorites, &key))
            .await
            .is_ok();
    };
    let Some(fav) = favorite_of(key, value) else {
        return false;
    };
    let pack_key = fav.pack_key.clone();
    let kept = fav.clone();
    // Bounded as on the device that saved it, whatever the records hold.
    let saved = actor
        .with(move |m| -> songbird_app_core::Result<bool> {
            let already = m.store.is_saved_sticker(SavedList::Favorites, &kept.key)?;
            if !already && m.store.saved_stickers(SavedList::Favorites)?.len() >= MAX_FAVORITES {
                return Ok(false);
            }
            m.store.save_sticker(SavedList::Favorites, &kept, None)?;
            Ok(true)
        })
        .await;
    if !matches!(saved, Ok(Ok(true))) {
        return false;
    }
    if key.origin() == Origin::Pack {
        fill_art(actor, net, key, &pack_key).await;
    }
    true
}

/// Fetches a favorite's artwork when this device has none: from an installed pack, else from
/// the pack service.
async fn fill_art(actor: &Actor, net: &crate::net::CoreNet, key: StickerKey, pack_key: &[u8; 32]) {
    let local = actor
        .with(move |m| {
            if m.store.saved_sticker_art(&key)?.is_some() {
                return Ok(Some(None));
            }
            m.store
                .pack_item(&key.pack, key.object)
                .map(|b| b.map(Some))
        })
        .await;
    let art = match local {
        Ok(Ok(Some(None))) => return,
        Ok(Ok(Some(Some(b)))) => b.to_vec(),
        _ => match packs::fetch_item(net, &key.pack, pack_key, key.object).await {
            Ok(Some((_, bytes))) => bytes,
            _ => return,
        },
    };
    let _ = actor
        .with(move |m| m.store.set_saved_sticker_art(&key, &art))
        .await;
}

/// Writes the record of every installed pack that has none (a device from before packs
/// synced), so the account's other devices get them.
pub(crate) async fn adopt(actor: &Actor, records: &Records) {
    let have: Vec<String> = records
        .under(PACK_RECORD)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    let Ok(Ok(ids)) = actor
        .with(|m| {
            m.packs().map(|p| {
                p.into_iter()
                    .filter(|x| x.kind != Kind::Scene)
                    .map(|x| x.id)
                    .collect::<Vec<_>>()
            })
        })
        .await
    else {
        return;
    };
    if ids.iter().any(|id| !have.contains(&pack_record(id))) {
        share_packs(actor, records).await;
    }
}

impl Core {
    /// The sticker tray's contents, now and from now on.
    #[must_use]
    pub fn sticker_shelf(&self) -> &crate::observable::Observable<StickerShelf> {
        &self.shared().views.stickers
    }

    pub(crate) async fn reload_shelf(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        reload(&s.actor, &s.records, &self.shared().views.stickers).await;
        Ok(())
    }

    /// Fetches a pack for its sheet from its link, keeping nothing until
    /// [`Core::add_previewed_pack`]. [`Core::pack_install_progress`] follows it.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a link that isn't a pack's, a pack that's gone or a kind
    /// of pack this app doesn't know; network errors.
    pub async fn preview_pack(&self, link: String) -> Result<PackPreview, CoreError> {
        let (id, key) = packs::parse_link(link.trim())
            .ok_or(CoreError::Invalid("that isn't a sticker pack link"))?;
        self.preview(id, key).await
    }

    /// What a pack card shows: the pack's title, author, count and cover, fetching two objects
    /// at most (never the whole pack, which waits for [`Core::preview_pack`] when the card is
    /// opened). An installed pack is read here, with no fetch.
    ///
    /// # Errors
    /// As [`Core::preview_pack`].
    pub async fn pack_card(&self, link: String) -> Result<PackCard, CoreError> {
        let s = self.session()?;
        let (id, key) = packs::parse_link(link.trim())
            .ok_or(CoreError::Invalid("that isn't a sticker pack link"))?;
        if let Some(pack) = self.packs().await?.into_iter().find(|p| p.id == id) {
            let cover = self.pack_item(id, pack.cover).await.ok();
            return Ok(PackCard {
                pack,
                cover,
                added: true,
            });
        }
        let (pack, cover) = packs::fetch_card(&s.net, &id, key)
            .await
            .map_err(fetch_error)?;
        let pack = PackInfo::of(pack).ok_or(CoreError::Invalid("this kind of pack isn't known"))?;
        Ok(PackCard {
            pack,
            cover,
            added: false,
        })
    }

    /// Fetches the pack a message's sticker comes from, for its sheet.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a message with no pack sticker; as [`Core::preview_pack`].
    pub async fn preview_pack_of_message(
        &self,
        author: [u8; 16],
        id: [u8; 16],
    ) -> Result<PackPreview, CoreError> {
        let held = self.held_sticker(author, id).await?;
        if StickerKey::in_pack(held.pack, held.object).origin() != Origin::Pack {
            return Err(CoreError::Invalid("this sticker isn't from a pack"));
        }
        self.preview(held.pack, held.key).await
    }

    async fn preview(
        &self,
        id: [u8; 16],
        key: Zeroizing<[u8; 32]>,
    ) -> Result<PackPreview, CoreError> {
        let s = self.session()?;
        let link = packs::link_of(&id, &key);
        let installed = self.packs().await?.into_iter().find(|p| p.id == id);
        if let Some(pack) = installed {
            return Ok(PackPreview {
                pack,
                link,
                added: true,
            });
        }
        let progress = Arc::new(InstallProgress::default());
        *self.pack_slot() = Some(Arc::clone(&progress));
        let got = packs::fetch(&s.net, &id, key, &progress).await;
        self.clear_pack_slot(&progress);
        let fetched = got
            .map_err(fetch_error)?
            .ok_or(CoreError::Invalid("opening the pack was cancelled"))?;
        let pack = PackInfo::of(fetched.pack.clone())
            .ok_or(CoreError::Invalid("this kind of pack isn't known"))?;
        self.shared().pack_previews.keep(fetched);
        Ok(PackPreview {
            pack,
            link,
            added: false,
        })
    }

    /// A sticker's artwork in a pack shown on its sheet: from the pack fetched for it, else
    /// from the installed pack.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] when neither has it.
    pub async fn preview_item(&self, pack: [u8; 16], object: u32) -> Result<Vec<u8>, CoreError> {
        if let Some(b) = self
            .shared()
            .pack_previews
            .get(&pack)
            .and_then(|f| f.assets.into_iter().find(|(n, _)| *n == object))
        {
            return Ok(b.1.to_vec());
        }
        self.pack_item(pack, object).await
    }

    /// Adds the pack a sheet shows (fetched by [`Core::preview_pack`]), at the end of the tray,
    /// and on the account's other devices.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] when it isn't fetched any more (the sheet fetches it again).
    pub async fn add_previewed_pack(&self, pack: [u8; 16]) -> Result<PackInfo, CoreError> {
        let s = self.session()?;
        let fetched = self
            .shared()
            .pack_previews
            .get(&pack)
            .ok_or(CoreError::Invalid("open the pack again to add it"))?;
        let kept = s.actor.with(move |m| m.keep_pack(&fetched)).await??;
        if kept.kind == Kind::Scene {
            crate::scenes::record_installed(&s.records, &kept.id, &kept.key, false);
        }
        share_packs(&s.actor, &s.records).await;
        self.reload_shelf().await?;
        PackInfo::of(kept).ok_or(CoreError::Invalid("this kind of pack isn't known"))
    }

    /// An installed pack's link, to share.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] when it isn't installed.
    pub async fn pack_link(&self, pack: [u8; 16]) -> Result<String, CoreError> {
        let s = self.session()?;
        let key = s
            .actor
            .with(move |m| {
                m.store
                    .packs()
                    .map(|v| v.into_iter().find(|p| p.0 == pack).map(|p| p.1))
            })
            .await??
            .ok_or(CoreError::Invalid("that pack isn't added"))?;
        Ok(packs::link_of(&pack, &key))
    }

    /// Puts the installed packs in this order (the tray's drag), here and on the account's
    /// other devices.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn order_packs(&self, order: Vec<[u8; 16]>) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor.with(move |m| m.store.order_packs(&order)).await??;
        share_packs(&s.actor, &s.records).await;
        self.reload_shelf().await
    }

    /// Records that a pack was removed or moved, for the account's other devices.
    pub(crate) async fn packs_changed(&self, removed: Option<[u8; 16]>) -> Result<(), CoreError> {
        let s = self.session()?;
        if let Some(id) = removed {
            s.records.put(&pack_record(&id), None);
        }
        share_packs(&s.actor, &s.records).await;
        self.reload_shelf().await
    }

    async fn held_sticker(
        &self,
        author: [u8; 16],
        id: [u8; 16],
    ) -> Result<packs::HeldSticker, CoreError> {
        let s = self.session()?;
        let row = s
            .actor
            .with(move |m| m.store.message(&author, &id))
            .await??
            .ok_or(CoreError::Invalid("that message is gone"))?;
        packs::held_sticker(&row.content).ok_or(CoreError::Invalid("that message isn't a sticker"))
    }

    /// The sticker a message holds: which one, where it comes from and whether it's a
    /// favorite (for its menu).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a message that isn't a sticker.
    pub async fn message_sticker(
        &self,
        author: [u8; 16],
        id: [u8; 16],
    ) -> Result<MessageSticker, CoreError> {
        let s = self.session()?;
        let held = self.held_sticker(author, id).await?;
        let key = if StickerKey::in_pack(held.pack, 0).origin() == Origin::NoPack {
            let art = self.file(author, id, 0).await?;
            StickerKey::of_art(&art)
        } else {
            StickerKey::in_pack(held.pack, held.object)
        };
        let favorite = s
            .actor
            .with(move |m| m.store.is_saved_sticker(SavedList::Favorites, &key))
            .await??;
        Ok(MessageSticker {
            key,
            origin: key.origin().into(),
            favorite,
            has_sound: held.has_sound,
        })
    }

    /// Adds a message's sticker to favorites (its artwork kept, so it shows and sends with
    /// nothing installed), on every device for a pack sticker.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a message that isn't a sticker; past [`MAX_FAVORITES`].
    pub async fn favorite_message_sticker(
        &self,
        author: [u8; 16],
        id: [u8; 16],
    ) -> Result<(), CoreError> {
        let held = self.held_sticker(author, id).await?;
        let art = if held.has_art {
            Some(self.file(author, id, 0).await?)
        } else {
            None
        };
        let content_type = held.content_type.clone();
        let key = match &art {
            Some(a) if held.pack == songbird_app_core::inline::OWN_PACK_ID => StickerKey::of_art(a),
            _ => StickerKey::in_pack(held.pack, held.object),
        };
        let entry = Saved {
            key,
            pack_key: held.key,
            emoji: held.emoji,
            description: held.description,
            content_type,
            has_art: art.is_some(),
            has_sound: false,
            at_ms: now_ms(),
        };
        let sound = if held.has_sound {
            self.message_sticker_sound(author, id).await.ok()
        } else {
            None
        };
        self.save_favorite(entry, art, sound).await
    }

    /// Adds an installed pack's sticker (or a built-in one, `pack` `None`) to favorites.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a sticker that isn't installed; past [`MAX_FAVORITES`].
    pub async fn favorite_pack_sticker(
        &self,
        pack: Option<[u8; 16]>,
        object: u32,
    ) -> Result<(), CoreError> {
        let Some(pack) = pack else {
            let emoji = usize::try_from(object)
                .ok()
                .and_then(|i| BUILTIN_STICKERS.get(i))
                .ok_or(CoreError::Invalid("there's no such sticker"))?;
            return self
                .save_favorite(Saved::builtin(object, emoji, now_ms()), None, None)
                .await;
        };
        let (entry, art, sound) = self.pack_sticker_entry(pack, object).await?;
        self.save_favorite(entry, Some(art), sound).await
    }

    /// Adds a recent sticker to favorites, as it is kept in recents (its artwork and sound),
    /// on every device for a pack sticker.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a sticker not in recents; past [`MAX_FAVORITES`].
    pub async fn favorite_saved_sticker(&self, key: StickerKey) -> Result<(), CoreError> {
        let s = self.session()?;
        let kept = s
            .actor
            .with(move |m| -> songbird_app_core::Result<_> {
                let Some(entry) = m
                    .store
                    .saved_stickers(SavedList::Recent)?
                    .into_iter()
                    .find(|x| x.key == key)
                else {
                    return Ok(None);
                };
                let art = m.store.saved_sticker_art(&key)?.map(|a| a.to_vec());
                let sound = m.store.saved_sticker_sound(&key)?.map(|a| a.to_vec());
                Ok(Some((entry, art, sound)))
            })
            .await??;
        let (mut entry, art, sound) =
            kept.ok_or(CoreError::Invalid("that sticker isn't in recents"))?;
        entry.at_ms = now_ms();
        self.save_favorite(entry, art, sound).await
    }

    async fn save_favorite(
        &self,
        entry: Saved,
        art: Option<Vec<u8>>,
        sound: Option<Vec<u8>>,
    ) -> Result<(), CoreError> {
        if art.as_ref().is_some_and(|a| a.len() > saved::MAX_SAVED_ART) {
            return Err(CoreError::Invalid(
                "this sticker is too large to keep in favorites",
            ));
        }
        let s = self.session()?;
        let key = entry.key;
        let record = (key.origin() != Origin::NoPack).then(|| favorite_value(&entry));
        s.actor
            .with(move |m| -> Result<(), CoreError> {
                let already = m.store.is_saved_sticker(SavedList::Favorites, &key)?;
                if !already && m.store.saved_stickers(SavedList::Favorites)?.len() >= MAX_FAVORITES
                {
                    return Err(CoreError::Invalid(
                        "favorites are full: remove one to add another",
                    ));
                }
                m.store
                    .save_sticker(SavedList::Favorites, &entry, art.as_deref())?;
                if let Some(sound) = &sound {
                    m.store.set_saved_sticker_sound(&key, sound)?;
                }
                Ok(())
            })
            .await??;
        if let Some(value) = record {
            s.records.put(&favorite_record(&key), Some(value));
        }
        self.reload_shelf().await
    }

    /// Takes a sticker out of favorites, on every device.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn unfavorite_sticker(&self, key: StickerKey) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| m.store.unsave_sticker(SavedList::Favorites, &key))
            .await??;
        if key.origin() != Origin::NoPack {
            s.records.put(&favorite_record(&key), None);
        }
        self.reload_shelf().await
    }

    /// Takes a sticker out of recents.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn remove_recent_sticker(&self, key: StickerKey) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| m.store.unsave_sticker(SavedList::Recent, &key))
            .await??;
        self.reload_shelf().await
    }

    /// Forgets every recent sticker.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn clear_recent_stickers(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(|m| m.store.trim_saved_stickers(SavedList::Recent, 0))
            .await??;
        self.reload_shelf().await
    }

    /// A saved sticker's artwork: kept here, else from its installed pack, else fetched from
    /// the pack service (and then kept).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a built-in sticker (an emoji) or one that can't be found.
    pub async fn saved_sticker_art(&self, key: StickerKey) -> Result<Vec<u8>, CoreError> {
        let s = self.session()?;
        if let Some(b) = s
            .actor
            .with(move |m| m.store.saved_sticker_art(&key))
            .await??
        {
            return Ok(b.to_vec());
        }
        if key.origin() != Origin::Pack {
            return Err(CoreError::Invalid("that sticker has no picture here"));
        }
        let pack_key = s
            .actor
            .with(move |m| {
                let lists = [SavedList::Favorites, SavedList::Recent];
                lists.iter().find_map(|l| {
                    m.store
                        .saved_stickers(*l)
                        .ok()?
                        .into_iter()
                        .find(|x| x.key == key)
                        .map(|x| x.pack_key)
                })
            })
            .await?
            .ok_or(CoreError::Invalid("that sticker isn't saved"))?;
        fill_art(&s.actor, &s.net, key, &pack_key).await;
        s.actor
            .with(move |m| m.store.saved_sticker_art(&key))
            .await??
            .map(|b| b.to_vec())
            .ok_or(CoreError::Invalid(
                "that sticker's pack isn't available any more",
            ))
    }

    /// A saved sticker's sound (D-0345), when it has one: kept here, else from its installed
    /// pack.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a sticker with no sound here.
    pub async fn saved_sticker_sound(&self, key: StickerKey) -> Result<Vec<u8>, CoreError> {
        let s = self.session()?;
        if let Some(b) = s
            .actor
            .with(move |m| m.store.saved_sticker_sound(&key))
            .await??
        {
            return Ok(b.to_vec());
        }
        if key.origin() == Origin::Pack
            && let Ok((_, _, Some(sound))) = self.pack_sticker_entry(key.pack, key.object).await
        {
            return Ok(sound);
        }
        Err(CoreError::Invalid("that sticker has no sound"))
    }

    /// The sound of a sticker message (D-0345), checked before anything plays it.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a message with no sticker sound, or one that isn't sound.
    pub async fn message_sticker_sound(
        &self,
        author: [u8; 16],
        id: [u8; 16],
    ) -> Result<Vec<u8>, CoreError> {
        let held = self.held_sticker(author, id).await?;
        if !held.has_sound {
            return Err(CoreError::Invalid("that sticker has no sound"));
        }
        let file = self.file(author, id, 1).await?;
        sticker_sound::clean(&file)
            .map(|s| s.m4a)
            .map_err(|_| CoreError::Invalid("that sticker's sound can't be played"))
    }

    /// The sound of a sticker in an added pack (D-0345).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a sticker with no sound, or a pack not added.
    pub async fn pack_sticker_sound(
        &self,
        pack: [u8; 16],
        object: u32,
    ) -> Result<Vec<u8>, CoreError> {
        match self.pack_sticker_entry(pack, object).await? {
            (_, _, Some(sound)) => Ok(sound),
            _ => Err(CoreError::Invalid("that sticker has no sound")),
        }
    }

    /// Sends a saved sticker (from favorites or recents) to `chat`.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a sticker that isn't saved; as sending.
    pub async fn send_saved_sticker(
        &self,
        chat: [u8; 16],
        key: StickerKey,
    ) -> Result<[u8; 16], CoreError> {
        let s = self.session()?;
        let entry = s
            .actor
            .with(move |m| {
                [SavedList::Favorites, SavedList::Recent]
                    .iter()
                    .find_map(|l| {
                        m.store
                            .saved_stickers(*l)
                            .ok()?
                            .into_iter()
                            .find(|x| x.key == key)
                    })
            })
            .await?
            .ok_or(CoreError::Invalid("that sticker isn't saved"))?;
        match key.origin() {
            Origin::Builtin => self.send_sticker(chat, None, key.object).await,
            Origin::NoPack => {
                let art = self.saved_sticker_art(key).await?;
                let sound = self.saved_sticker_sound(key).await.ok();
                self.send_made_sticker(chat, art, entry.description, entry.emoji, sound)
                    .await
            }
            Origin::Pack => {
                // It goes alone (D-0344), through the media queue like any sticker made here.
                let art = self.saved_sticker_art(key).await?;
                let sound = self.saved_sticker_sound(key).await.ok();
                let id = self
                    .queue_sticker(
                        chat,
                        art.clone(),
                        entry.description.clone(),
                        entry.emoji.clone(),
                        sound.clone(),
                    )
                    .await?;
                self.remember_recent(entry, Some(art), sound).await;
                Ok(id)
            }
        }
    }

    /// Puts the sticker of a message just sent first in recents.
    pub(crate) async fn note_recent_sticker(&self, message: [u8; 16]) {
        let Some(me) = self.account().get().map(|a| a.id) else {
            return;
        };
        let Ok(held) = self.held_sticker(me, message).await else {
            return;
        };
        let art = if held.has_art {
            self.file(me, message, 0).await.ok()
        } else {
            None
        };
        let content_type = held.content_type.clone();
        let key = match &art {
            Some(a) if held.pack == songbird_app_core::inline::OWN_PACK_ID => StickerKey::of_art(a),
            _ => StickerKey::in_pack(held.pack, held.object),
        };
        let entry = Saved {
            key,
            pack_key: held.key,
            emoji: held.emoji,
            description: held.description,
            content_type,
            has_art: art.is_some(),
            has_sound: false,
            at_ms: now_ms(),
        };
        let sound = if held.has_sound {
            self.message_sticker_sound(me, message).await.ok()
        } else {
            None
        };
        self.remember_recent(entry, art, sound).await;
    }

    /// Puts a sticker first in recents, as the sender knows it (a pack sticker by its pack,
    /// though it went alone).
    pub(crate) async fn remember_recent(
        &self,
        mut entry: Saved,
        art: Option<Vec<u8>>,
        sound: Option<Vec<u8>>,
    ) {
        let Ok(s) = self.session() else { return };
        entry.has_art = art.is_some();
        entry.at_ms = now_ms();
        let _ = s
            .actor
            .with(move |m| -> songbird_app_core::Result<()> {
                m.store
                    .save_sticker(SavedList::Recent, &entry, art.as_deref())?;
                if let Some(sound) = &sound {
                    m.store.set_saved_sticker_sound(&entry.key, sound)?;
                }
                m.store.trim_saved_stickers(SavedList::Recent, MAX_RECENT)
            })
            .await;
        let _ = self.reload_shelf().await;
    }

    /// A sticker of an installed pack, as recents and favorites keep it: its artwork and its
    /// sound, if it has one.
    pub(crate) async fn pack_sticker_entry(
        &self,
        pack: [u8; 16],
        object: u32,
    ) -> Result<PackEntry, CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| -> songbird_app_core::Result<Option<PackEntry>> {
                let Some(p) = m.packs()?.into_iter().find(|p| p.id == pack) else {
                    return Ok(None);
                };
                let Some(item) = p.items.iter().find(|i| i.object == object) else {
                    return Ok(None);
                };
                let Some(art) = m.store.pack_item(&pack, object)? else {
                    return Ok(None);
                };
                let sound = match item.sound {
                    0 => None,
                    s => m.store.pack_item(&pack, s)?.map(|b| b.to_vec()),
                };
                Ok(Some((
                    Saved {
                        key: StickerKey::in_pack(pack, object),
                        pack_key: p.key.clone(),
                        emoji: item.first_emoji().to_owned(),
                        description: item.description.clone(),
                        content_type: item.content_type.clone(),
                        has_art: true,
                        has_sound: sound.is_some(),
                        at_ms: now_ms(),
                    },
                    art.to_vec(),
                    sound,
                )))
            })
            .await??
            .ok_or(CoreError::Invalid("that sticker isn't added"))
    }

    /// Makes a picture into a sticker as it would go into a pack (a 512 × 512 WebP), for the
    /// editor to show before adding it. Runs off the async threads.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for anything but a PNG, WebP or JPEG within the bounds, or a
    /// picture with nothing visible in it.
    pub async fn make_sticker(&self, picture: Vec<u8>) -> Result<Vec<u8>, CoreError> {
        let handle = self.shared().handle.clone();
        handle
            .spawn_blocking(move || sticker_art::normalize(&picture))
            .await
            .map_err(|_| CoreError::Invalid("that picture couldn't be made into a sticker"))?
            .map(|s| s.webp)
            .map_err(|_| {
                CoreError::Invalid(
                    "that picture couldn't be made into a sticker: use a PNG, WebP or JPEG with something in it",
                )
            })
    }

    /// Starts a pack. Its title may be changed until it's shared.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a title too long, or past [`MAX_DRAFTS`] packs being made.
    pub async fn create_draft(&self, title: String, author: String) -> Result<[u8; 16], CoreError> {
        self.create_draft_of(crate::stickers::PackKind::Stickers, title, author)
            .await
    }

    /// Starts a pack of `kind`: stickers, a chat scene or emoticons (D-0347).
    ///
    /// # Errors
    /// As [`Core::create_draft`]; [`CoreError::Invalid`] for a kind not made here (sounds go
    /// with stickers, D-0345).
    pub async fn create_draft_of(
        &self,
        kind: crate::stickers::PackKind,
        title: String,
        author: String,
    ) -> Result<[u8; 16], CoreError> {
        if kind == crate::stickers::PackKind::Sounds {
            return Err(CoreError::Invalid("sounds go with stickers"));
        }
        let s = self.session()?;
        let title = saved::one_line(&title, saved::MAX_TITLE);
        let author = saved::one_line(&author, saved::MAX_TITLE);
        let id: [u8; 16] = wire::random();
        s.actor
            .with(move |m| -> Result<(), CoreError> {
                if m.store.drafts()?.len() >= MAX_DRAFTS {
                    return Err(CoreError::Invalid("you're making too many packs at once"));
                }
                m.store
                    .create_draft(&id, kind.wire(), &title, &author, now_ms())?;
                Ok(())
            })
            .await??;
        self.reload_shelf().await?;
        Ok(id)
    }

    /// A pack being made.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] when it's gone.
    pub async fn draft(&self, draft: [u8; 16]) -> Result<DraftInfo, CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| -> Result<DraftInfo, CoreError> {
                let d = m
                    .store
                    .draft(&draft)?
                    .ok_or(CoreError::Invalid("that pack is gone"))?;
                Ok(DraftInfo::of(&d))
            })
            .await?
    }

    /// Renames a pack being made, names its author and picks its cover.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for words too long or a cover that isn't in the pack.
    pub async fn describe_draft(
        &self,
        draft: [u8; 16],
        title: String,
        author: String,
        cover: Option<[u8; 16]>,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        let title = saved::one_line(&title, saved::MAX_TITLE);
        let author = saved::one_line(&author, saved::MAX_TITLE);
        saved::check_words(&title, &author).map_err(check)?;
        s.actor
            .with(move |m| -> Result<(), CoreError> {
                let d = m
                    .store
                    .draft(&draft)?
                    .ok_or(CoreError::Invalid("that pack is gone"))?;
                if cover.is_some_and(|c| !d.items.iter().any(|i| i.id == c)) {
                    return Err(CoreError::Invalid("that sticker isn't in the pack"));
                }
                m.store
                    .describe_draft(&draft, &title, &author, cover.as_ref(), now_ms())?;
                Ok(())
            })
            .await??;
        self.reload_shelf().await
    }

    /// Adds a picture to a pack being made: made into a sticker first (as
    /// [`Core::make_sticker`]), standing for `emoji` (1 to 3) and described by `description`.
    /// Returns the sticker's id in the pack.
    ///
    /// # Errors
    /// As [`Core::make_sticker`]; [`CoreError::Invalid`] past [`MAX_DRAFT_STICKERS`].
    pub async fn add_picture_to_draft(
        &self,
        draft: [u8; 16],
        picture: Vec<u8>,
        emoji: Vec<String>,
        description: String,
    ) -> Result<[u8; 16], CoreError> {
        let art = self.make_sticker(picture).await?;
        let made = MadeSticker {
            webp: art,
            duration_ms: 0,
        };
        self.add_art_to_draft(draft, made, None, emoji, description)
            .await
    }

    /// Adds a saved sticker (a favorite, a recent one) to a pack being made.
    ///
    /// # Errors
    /// As [`Core::add_picture_to_draft`]; a built-in sticker can't be added (it's an emoji).
    pub async fn add_saved_to_draft(
        &self,
        draft: [u8; 16],
        key: StickerKey,
    ) -> Result<[u8; 16], CoreError> {
        if key.origin() == Origin::Builtin {
            return Err(CoreError::Invalid("built-in stickers can't go into a pack"));
        }
        let s = self.session()?;
        let entry = s
            .actor
            .with(move |m| {
                [SavedList::Favorites, SavedList::Recent]
                    .iter()
                    .find_map(|l| {
                        m.store
                            .saved_stickers(*l)
                            .ok()?
                            .into_iter()
                            .find(|x| x.key == key)
                    })
            })
            .await?
            .ok_or(CoreError::Invalid("that sticker isn't saved"))?;
        let picture = self.saved_sticker_art(key).await?;
        let made = self.remake_sticker(picture).await?;
        let sound = self.saved_sticker_sound(key).await.ok();
        let emoji = if entry.emoji.is_empty() {
            vec![DEFAULT_EMOJI.to_owned()]
        } else {
            vec![entry.emoji]
        };
        self.add_art_to_draft(draft, made, sound, emoji, entry.description)
            .await
    }

    /// Adds a message's sticker to a pack being made.
    ///
    /// # Errors
    /// As [`Core::add_picture_to_draft`]; a built-in sticker can't be added.
    pub async fn add_message_sticker_to_draft(
        &self,
        draft: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
    ) -> Result<[u8; 16], CoreError> {
        let held = self.held_sticker(author, id).await?;
        if !held.has_art {
            return Err(CoreError::Invalid("built-in stickers can't go into a pack"));
        }
        let picture = self.file(author, id, 0).await?;
        let made = self.remake_sticker(picture).await?;
        let sound = if held.has_sound {
            self.message_sticker_sound(author, id).await.ok()
        } else {
            None
        };
        let emoji = if held.emoji.is_empty() {
            vec![DEFAULT_EMOJI.to_owned()]
        } else {
            vec![held.emoji]
        };
        self.add_art_to_draft(draft, made, sound, emoji, held.description)
            .await
    }

    pub(crate) async fn add_art_to_draft(
        &self,
        draft: [u8; 16],
        made: MadeSticker,
        sound: Option<Vec<u8>>,
        emoji: Vec<String>,
        description: String,
    ) -> Result<[u8; 16], CoreError> {
        let s = self.session()?;
        let emoji = clean_emoji(emoji);
        let description = saved::one_line(&description, songbird_content::pack::MAX_DESCRIPTION);
        saved::check_item(&emoji, &description).map_err(check)?;
        let sound = sound.map(|b| clean_sound(&b)).transpose()?;
        let item = DraftItem {
            id: wire::random(),
            emoji,
            description,
            duration_ms: made.duration_ms,
            has_sound: sound.is_some(),
            ..DraftItem::default()
        };
        let art = made.webp;
        let id = item.id;
        s.actor
            .with(move |m| -> Result<(), CoreError> {
                let d = m
                    .store
                    .draft(&draft)?
                    .ok_or(CoreError::Invalid("that pack is gone"))?;
                if d.kind != Kind::Stickers {
                    return Err(CoreError::Invalid("that pack isn't a sticker pack"));
                }
                if d.items.len() >= MAX_DRAFT_STICKERS {
                    return Err(CoreError::Invalid("a pack holds at most 60 stickers"));
                }
                m.store.add_draft_item(&draft, &item, &art, now_ms())?;
                if let Some(sound) = &sound {
                    m.store
                        .set_draft_item_sound(&draft, &item.id, Some(sound), now_ms())?;
                }
                Ok(())
            })
            .await??;
        self.reload_shelf().await?;
        Ok(id)
    }

    /// Changes a sticker's emoji and description in a pack being made.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for emoji or words out of bounds.
    pub async fn update_draft_sticker(
        &self,
        draft: [u8; 16],
        sticker: [u8; 16],
        emoji: Vec<String>,
        description: String,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        let emoji = clean_emoji(emoji);
        let description = saved::one_line(&description, songbird_content::pack::MAX_DESCRIPTION);
        saved::check_item(&emoji, &description).map_err(check)?;
        let item = DraftItem {
            id: sticker,
            emoji,
            description,
            ..DraftItem::default()
        };
        s.actor
            .with(move |m| -> Result<(), CoreError> {
                let d = m
                    .store
                    .draft(&draft)?
                    .ok_or(CoreError::Invalid("that pack is gone"))?;
                if d.kind != Kind::Stickers {
                    return Err(CoreError::Invalid("that pack isn't a sticker pack"));
                }
                m.store.update_draft_item(&draft, &item, now_ms())?;
                Ok(())
            })
            .await??;
        self.reload_shelf().await
    }

    /// Takes a sticker out of a pack being made.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn remove_draft_sticker(
        &self,
        draft: [u8; 16],
        sticker: [u8; 16],
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| m.store.remove_draft_item(&draft, &sticker, now_ms()))
            .await??;
        self.reload_shelf().await
    }

    /// Puts a pack being made's stickers in this order (each named once).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] when the order doesn't name every sticker exactly once.
    pub async fn order_draft_stickers(
        &self,
        draft: [u8; 16],
        order: Vec<[u8; 16]>,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| m.store.order_draft_items(&draft, &order, now_ms()))
            .await?
            .map_err(|_| CoreError::Invalid("that order doesn't match the pack"))?;
        self.reload_shelf().await
    }

    /// A sticker's artwork in a pack being made.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] when it's gone.
    pub async fn draft_sticker_art(
        &self,
        draft: [u8; 16],
        sticker: [u8; 16],
    ) -> Result<Vec<u8>, CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| m.store.draft_item_art(&draft, &sticker))
            .await??
            .map(|b| b.to_vec())
            .ok_or(CoreError::Invalid("that sticker is gone"))
    }

    /// Forgets a pack being made. A version already shared stays added and on the server.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn delete_draft(&self, draft: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| m.store.delete_draft(&draft))
            .await??;
        self.reload_shelf().await
    }

    /// Sends a sticker of a pack being made, before the pack is shared: it goes as a sticker of
    /// no pack, its artwork attached.
    ///
    /// # Errors
    /// As [`Core::draft_sticker_art`] and sending.
    pub async fn send_draft_sticker(
        &self,
        chat: [u8; 16],
        draft: [u8; 16],
        sticker: [u8; 16],
    ) -> Result<[u8; 16], CoreError> {
        let d = self.draft(draft).await?;
        if d.kind != crate::stickers::PackKind::Stickers {
            return Err(CoreError::Invalid("only stickers are sent like this"));
        }
        let description = d
            .stickers
            .iter()
            .find(|x| x.id == sticker)
            .map(|x| x.description.clone())
            .unwrap_or_default();
        let art = self.draft_sticker_art(draft, sticker).await?;
        let sound = self.draft_sticker_sound(draft, sticker).await.ok();
        let emoji = d
            .stickers
            .iter()
            .find(|x| x.id == sticker)
            .and_then(|x| x.emoji.first().cloned())
            .unwrap_or_default();
        self.send_made_sticker(chat, art, description, emoji, sound)
            .await
    }

    /// Shares a pack being made: published with a new link (the version before stays for the
    /// stickers already sent), added here and on the account's other devices. Returns its
    /// link.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a pack with no title or no stickers; the plan's monthly
    /// packs used up; network errors.
    pub async fn publish_draft(&self, draft: [u8; 16]) -> Result<String, CoreError> {
        let s = self.session()?;
        let d = self.draft(draft).await?;
        if d.title.trim().is_empty() {
            return Err(CoreError::Invalid("give the pack a name first"));
        }
        if d.stickers.is_empty() {
            return Err(CoreError::Invalid("add a sticker to the pack first"));
        }
        let before = d.published.as_ref().map(|p| p.0);
        let pack = s
            .actor
            .run(move |m| Box::pin(async move { m.publish_draft(&draft).await }))
            .await?
            .map_err(|e| match e {
                songbird_app_core::Error::Server(429) => {
                    CoreError::Invalid("you've shared all the packs your plan allows this month")
                }
                e => e.into(),
            })?;
        if let Some(old) = before {
            s.records.put(&pack_record(&old), None);
            crate::scenes::record_removed(&s.records, &old);
        }
        if pack.kind == Kind::Scene {
            crate::scenes::record_installed(&s.records, &pack.id, &pack.key, false);
        }
        share_packs(&s.actor, &s.records).await;
        self.reload_shelf().await?;
        Ok(packs::link_of(&pack.id, &pack.key))
    }

    /// Deletes a pack this account made from the server, with its delete token: nobody can
    /// add it from then on (stickers already sent keep their pictures). It stays added here
    /// until removed.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a pack this account didn't make; network errors.
    pub async fn delete_pack_from_server(&self, pack: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        let token = s
            .actor
            .with(move |m| m.store.pack_token(&pack))
            .await??
            .ok_or(CoreError::Invalid(
                "only the person who made a pack can delete it",
            ))?;
        let header = wire::hex(&token[..]);
        let r = s
            .net
            .api()
            .unsigned_with(
                "DELETE",
                &format!("/v1/packs/{}", wire::hex(&pack)),
                None,
                &[("x-songbird-pack-token", &header)],
                DELETE_DEADLINE,
            )
            .await
            .map_err(|_| CoreError::Messenger(songbird_app_core::Error::Network))?;
        match r.status {
            // 404: gone already (deleted from another device, or a year unused).
            204 | 404 => Ok(()),
            status => Err(crate::answers::explain(status, &r.body)),
        }
    }
}

/// The emoji a sticker stands for when nothing better is known.
pub const DEFAULT_EMOJI: &str = "🙂";

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    #[test]
    fn favorite_records_round_trip() {
        let key = StickerKey::in_pack([0xab; 16], 7);
        let record = favorite_record(&key);
        assert_eq!(record, format!("f/{}.7", "ab".repeat(16)));
        assert_eq!(favorite_key_of(&record), Some(key));
        let s = Saved {
            key,
            pack_key: Zeroizing::new([3; 32]),
            emoji: "🐦".into(),
            description: "a bird\nwaving".into(),
            content_type: "image/webp".into(),
            has_art: true,
            has_sound: false,
            at_ms: 42,
        };
        let back = favorite_of(key, &favorite_value(&s)).unwrap();
        assert_eq!(*back.pack_key, [3; 32]);
        assert_eq!(back.emoji, "🐦");
        assert_eq!(back.description, "a bird waving", "kept on one line");
        assert!(!back.has_art, "the art comes separately");
        assert_eq!(back.at_ms, 42);
    }

    #[test]
    fn hostile_records_are_ignored_or_bounded() {
        let key = StickerKey::in_pack([1; 16], 1);
        for bad in ["", "{}", "[]", r#"{"k":"zz"}"#, r#"{"k":"00"}"#] {
            assert!(favorite_of(key, bad).is_none(), "{bad}");
        }
        let long = json!({ "k": "00".repeat(32), "e": "🐦".repeat(100), "d": "x".repeat(10_000) });
        let f = favorite_of(key, &long.to_string()).unwrap();
        assert!(f.emoji.len() <= saved::MAX_EMOJI_BYTES);
        assert!(f.description.len() <= songbird_content::pack::MAX_DESCRIPTION);
        for bad in [
            "f/",
            "f/zz.1",
            "f/abababababababababababababababab",
            "f/abababababababababababababababab.x",
            "p/ab",
        ] {
            assert!(favorite_key_of(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn pack_records_round_trip_with_and_without_tokens() {
        let r = PackRecord::read(&PackRecord::value(&[9; 32], 3, Some(&[8; 32]))).unwrap();
        assert_eq!(
            (*r.key, r.place, r.token.map(|t| *t)),
            ([9; 32], 3, Some([8; 32]))
        );
        let r = PackRecord::read(&PackRecord::value(&[9; 32], 0, None)).unwrap();
        assert!(r.token.is_none());
        assert!(PackRecord::read(r#"{"k":"short"}"#).is_none());
        let no_place = format!(r#"{{"k":"{}"}}"#, "00".repeat(32));
        assert_eq!(
            PackRecord::read(&no_place).unwrap().place,
            u64::MAX,
            "a pack with no place goes last"
        );
    }

    #[test]
    fn emoji_are_cleaned() {
        assert_eq!(
            clean_emoji(vec![" 🐦 ".into(), String::new(), "🎉".into()]),
            vec!["🐦".to_owned(), "🎉".to_owned()]
        );
    }
}
