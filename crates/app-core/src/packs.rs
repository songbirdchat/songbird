//! Sticker packs on the device (PROTOCOL §7.4, D-0159).
//!
//! - **Installing** from a link `https://songbird.chat/pack#<pack id, 32 hex>.<pack key,
//!   base64url>`: the manifest (object 0) and every asset are fetched from `GET /v1/packs/…`
//!   (no account), opened with keys derived from the pack key, each asset checked against the
//!   manifest's commitment, and kept in the encrypted store. The pack key never leaves the device
//!   except inside stickers sent (as the protocol has it).
//! - **Sending** a sticker from an installed pack carries its pack ID, key and emoji, and the
//!   asset itself as an attachment, so the receiver needs nothing installed.
//! - **The built-in pack** ("Songbird friends") is emoji drawn by each device's own font: its
//!   stickers carry [`BUILTIN_PACK_ID`], an all-zero key that hides nothing, and no data.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use songbird_content::pack::{Kind, Manifest, object_key};
use songbird_content::schema::{self, StickerRef};
use zeroize::Zeroizing;

use crate::messenger::{Messenger, Net, hex};
use crate::{Error, Result};

const LINK: &str = "https://songbird.chat/pack#";
/// The same link in the app's own scheme (opened by the app wherever it's tapped).
const APP_LINK: &str = "songbird://pack#";

/// The built-in pack's ID: every app ships it; its stickers are emoji.
pub const BUILTIN_PACK_ID: [u8; 16] = *b"songbird-friends";
/// The built-in pack's key: not a secret (the pack is public and has no assets).
pub const BUILTIN_PACK_KEY: [u8; 32] = [0; 32];

/// How far an install has got, and whether it should stop: shared with whoever shows it.
#[derive(Debug, Default)]
pub struct InstallProgress {
    /// Objects fetched and checked (the manifest, then each asset).
    pub done: AtomicU32,
    /// Objects in all (0 until the manifest is read).
    pub total: AtomicU32,
    /// Set to stop: nothing is kept.
    pub cancel: AtomicBool,
}

/// An installed pack, opened.
#[derive(Clone)]
pub struct Pack {
    pub id: [u8; 16],
    pub key: Zeroizing<[u8; 32]>,
    pub kind: Kind,
    pub title: String,
    pub author: String,
    /// Each asset, in the pack's order.
    pub items: Vec<PackSticker>,
    /// The item shown for the pack (its object number).
    pub cover: u32,
    /// This account made it (its delete token is on this device).
    pub own: bool,
}

/// One asset of a pack, as the manifest describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackSticker {
    /// Its object number.
    pub object: u32,
    /// The emoji it stands for, first the main one (may be empty).
    pub emoji: Vec<String>,
    /// Its media type.
    pub content_type: String,
    /// What it shows, for screen readers.
    pub description: String,
    /// An animation's length, in milliseconds (0 for a still sticker).
    pub duration_ms: u32,
    /// A sound sticker's sound: another object of the pack, or 0 (D-0345).
    pub sound: u32,
    /// An emoticon's shortcodes (D-0347).
    pub shortcodes: Vec<String>,
}

impl PackSticker {
    fn of(i: &songbird_content::pack::Item) -> Self {
        Self {
            object: i.object,
            emoji: i.emoji.clone(),
            content_type: i.content_type.clone(),
            description: i.description.clone(),
            duration_ms: i.duration_ms,
            sound: i.sound,
            shortcodes: i.shortcodes.clone(),
        }
    }

    /// Its main emoji (empty when it has none).
    #[must_use]
    pub fn first_emoji(&self) -> &str {
        self.emoji.first().map_or("", String::as_str)
    }
}

/// A pack fetched and checked but not kept: what its sheet shows before **Add**.
#[derive(Clone)]
pub struct Fetched {
    /// The pack, opened.
    pub pack: Pack,
    /// The manifest's encoding (kept as is when added).
    manifest: Vec<u8>,
    /// Every asset, checked against the manifest.
    pub assets: Vec<(u32, Zeroizing<Vec<u8>>)>,
}

impl std::fmt::Debug for Fetched {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fetched")
            .field("pack", &self.pack)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Pack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pack")
            .field("title", &self.title)
            .field("items", &self.items.len())
            .finish_non_exhaustive()
    }
}

fn b64url(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((acc >> bits) & 0xff).ok()?);
        }
    }
    Some(out)
}

/// A picture for a pack this device makes: its bytes as they go (a JPEG, PNG or WebP the app
/// already sized) and what the manifest says of it.
#[derive(Clone)]
pub struct NewAsset {
    pub bytes: Vec<u8>,
    pub content_type: String,
    pub width: u32,
    pub height: u32,
}

impl std::fmt::Debug for NewAsset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NewAsset { .. }")
    }
}

/// A pack link's (pack ID, pack key), strictly.
#[must_use]
pub fn parse_link(link: &str) -> Option<([u8; 16], Zeroizing<[u8; 32]>)> {
    let link = link.trim();
    let rest = link
        .strip_prefix(LINK)
        .or_else(|| link.strip_prefix(APP_LINK))?;
    let (id, key) = rest.split_once('.')?;
    let id: [u8; 16] = crate::messenger::unhex(id).ok()?;
    let key: [u8; 32] = b64url(key)?.try_into().ok()?;
    Some((id, Zeroizing::new(key)))
}

fn b64url_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    let mut push = |v: u32| {
        if let Some(c) = usize::try_from(v & 63).ok().and_then(|i| ALPHABET.get(i)) {
            out.push(char::from(*c));
        }
    };
    for b in bytes {
        acc = (acc << 8) | u32::from(*b);
        bits += 8;
        while bits >= 6 {
            bits -= 6;
            push(acc >> bits);
        }
    }
    if bits > 0 {
        push(acc << (6 - bits));
    }
    out
}

/// A pack's link: `https://songbird.chat/pack#<id hex>.<key base64url>`.
#[must_use]
pub fn link_of(id: &[u8; 16], key: &[u8; 32]) -> String {
    format!("{LINK}{}.{}", hex(id), b64url_encode(key))
}

fn opened(id: [u8; 16], key: Zeroizing<[u8; 32]>, manifest: &Manifest, own: bool) -> Pack {
    Pack {
        id,
        key,
        kind: Kind::try_from(manifest.kind).unwrap_or(Kind::Unspecified),
        title: manifest.title.clone(),
        author: manifest.author.clone(),
        // The stickers: an item another names as its sound is not one of them.
        items: shown(manifest).map(PackSticker::of).collect(),
        cover: shown(manifest)
            .find(|i| i.object == manifest.cover)
            .or(shown(manifest).next())
            .map_or(1, |i| i.object),
        own,
    }
}

#[cfg(test)]
impl Pack {
    pub(crate) fn opened_for_tests(manifest: &Manifest) -> Self {
        opened([0; 16], Zeroizing::new([0; 32]), manifest, false)
    }
}

/// The items a pack shows: all but the sounds of sound stickers.
fn shown(manifest: &Manifest) -> impl Iterator<Item = &songbird_content::pack::Item> {
    manifest
        .items
        .iter()
        .filter(|i| !manifest.items.iter().any(|o| o.sound == i.object))
}

/// Opens a pack's manifest object (object 0) with the pack key.
pub(crate) fn open_manifest(key: &[u8; 32], object: &[u8]) -> Result<Manifest> {
    use songbird_content::attachment;
    let k0 = object_key(key, 0).map_err(|_| Error::Malformed)?;
    let header = object.get(..33).ok_or(Error::Malformed)?;
    let d0 = attachment::commitment(&k0, header).map_err(|_| Error::Verify)?;
    let padded = songbird_proto::media::padded_from_ciphertext(
        u64::try_from(object.len()).map_err(|_| Error::Malformed)?,
    )
    .ok_or(Error::Malformed)?;
    let mut plain = Zeroizing::new(Vec::new());
    attachment::decrypt(&k0[..], &d0, padded, &mut &object[..], &mut *plain)
        .map_err(|_| Error::Verify)?;
    Manifest::open(&plain).map_err(|_| Error::Malformed)
}

/// Opens one asset against the commitment its manifest lists.
pub(crate) fn open_asset(
    key: &[u8; 32],
    item: &songbird_content::pack::Item,
    object: &[u8],
) -> Result<Vec<u8>> {
    use songbird_content::attachment;
    let n = u16::try_from(item.object).map_err(|_| Error::Malformed)?;
    let k = object_key(key, n).map_err(|_| Error::Malformed)?;
    let mut out = Vec::new();
    attachment::decrypt(&k[..], &item.digest, item.size, &mut &object[..], &mut out)
        .map_err(|_| Error::Verify)?;
    Ok(out)
}

/// One pack object, by its signed media URL.
async fn pack_object(net: &impl Net, id: &[u8; 16], n: usize) -> Result<Vec<u8>> {
    let (status, body, location) = net.fetch(&format!("/v1/packs/{}/{n}", hex(id))).await?;
    match (status, location) {
        (200, _) => Ok(body),
        (301..=308, Some(loc)) => match net.fetch(&loc).await? {
            (200, b, _) => Ok(b),
            (s, ..) => Err(Error::Server(s)),
        },
        (s, _) => Err(Error::Server(s)),
    }
}

/// Fetches a pack with no account and checks every object against its manifest, keeping
/// nothing, counting objects into `progress` and checking its `cancel` between them. `None`
/// when cancelled. The pack is marked as nobody's own here; see
/// [`Messenger::fetch_pack`].
///
/// # Errors
/// [`Error::Server`] (404: the pack is gone), [`Error::Verify`] for an object that isn't the
/// pack's, [`Error::Malformed`], network errors.
pub async fn fetch(
    net: &impl Net,
    id: &[u8; 16],
    key: Zeroizing<[u8; 32]>,
    progress: &InstallProgress,
) -> Result<Option<Fetched>> {
    let stop = || progress.cancel.load(Ordering::Relaxed);
    let manifest = open_manifest(&key, &pack_object(net, id, 0).await?)?;
    let total = u32::try_from(manifest.items.len()).map_or(u32::MAX, |n| n.saturating_add(1));
    progress.total.store(total, Ordering::Relaxed);
    progress.done.store(1, Ordering::Relaxed);
    let mut assets = Vec::with_capacity(manifest.items.len());
    for item in &manifest.items {
        if stop() {
            return Ok(None);
        }
        let n = usize::try_from(item.object).map_err(|_| Error::Malformed)?;
        let ct = pack_object(net, id, n).await?;
        assets.push((item.object, Zeroizing::new(open_asset(&key, item, &ct)?)));
        progress.done.fetch_add(1, Ordering::Relaxed);
    }
    if stop() {
        return Ok(None);
    }
    Ok(Some(Fetched {
        pack: opened(*id, key, &manifest, false),
        manifest: prost::Message::encode_to_vec(&manifest),
        assets,
    }))
}

/// One asset of a pack that isn't installed (a favorite synced from another device): the
/// manifest, then that object, both checked. `None` when the pack has no such object.
///
/// # Errors
/// As [`fetch`].
pub async fn fetch_item(
    net: &impl Net,
    id: &[u8; 16],
    key: &[u8; 32],
    object: u32,
) -> Result<Option<(PackSticker, Vec<u8>)>> {
    let manifest = open_manifest(key, &pack_object(net, id, 0).await?)?;
    let Some(item) = manifest.items.iter().find(|i| i.object == object) else {
        return Ok(None);
    };
    let n = usize::try_from(object).map_err(|_| Error::Malformed)?;
    let bytes = open_asset(key, item, &pack_object(net, id, n).await?)?;
    Ok(Some((PackSticker::of(item), bytes)))
}

/// What a pack card needs: the pack as its manifest says, and its cover's artwork. Two objects
/// at most, so a link someone sends can't make the phone fetch a whole pack (up to 300 MiB)
/// before it is opened; [`fetch`] runs only when the person opens the sheet.
///
/// # Errors
/// As [`fetch`].
pub async fn fetch_card(
    net: &impl Net,
    id: &[u8; 16],
    key: Zeroizing<[u8; 32]>,
) -> Result<(Pack, Option<Vec<u8>>)> {
    let manifest = open_manifest(&key, &pack_object(net, id, 0).await?)?;
    let pack = opened(*id, key, &manifest, false);
    let Some(item) = manifest.items.iter().find(|i| i.object == pack.cover) else {
        return Ok((pack, None));
    };
    let n = usize::try_from(item.object).map_err(|_| Error::Malformed)?;
    let cover = open_asset(&pack.key, item, &pack_object(net, id, n).await?)?;
    Ok((pack, Some(cover)))
}

impl<N: Net> Messenger<N> {
    /// Installs a pack from its link: fetched, every object opened and checked, and kept.
    pub async fn install_pack(&mut self, link: &str) -> Result<Pack> {
        self.install_pack_with(link, &InstallProgress::default())
            .await?
            .ok_or(Error::Malformed)
    }

    /// As [`Self::install_pack`], counting objects into `progress` and checking its `cancel`
    /// between them. `None` when cancelled: the pack is kept only once every object is in.
    pub async fn install_pack_with(
        &mut self,
        link: &str,
        progress: &InstallProgress,
    ) -> Result<Option<Pack>> {
        let (id, key) = parse_link(link).ok_or(Error::Malformed)?;
        let Some(fetched) = self.fetch_pack(&id, key, progress).await? else {
            return Ok(None);
        };
        self.keep_pack(&fetched).map(Some)
    }

    /// Fetches a pack and checks every object, keeping nothing: what its sheet shows before
    /// **Add**. `None` when cancelled.
    pub async fn fetch_pack(
        &self,
        id: &[u8; 16],
        key: Zeroizing<[u8; 32]>,
        progress: &InstallProgress,
    ) -> Result<Option<Fetched>> {
        let Some(mut fetched) = fetch(&self.net, id, key, progress).await? else {
            return Ok(None);
        };
        fetched.pack.own = self.store.pack_token(id)?.is_some();
        Ok(Some(fetched))
    }

    /// Keeps a fetched pack (adding it again replaces it, keeping its place).
    pub fn keep_pack(&mut self, fetched: &Fetched) -> Result<Pack> {
        let items: Vec<(u32, Vec<u8>)> = fetched
            .assets
            .iter()
            .map(|(n, b)| (*n, b.to_vec()))
            .collect();
        self.store.put_pack(
            &fetched.pack.id,
            &fetched.pack.key,
            &fetched.manifest,
            &items,
        )?;
        Ok(fetched.pack.clone())
    }

    /// Makes a pack of `assets` (D-0340): each sealed under a key from a fresh pack key, the
    /// manifest with them, uploaded through the anonymous pack service, then installed here
    /// from what was sealed. Answers the pack and its link. The management token stays on this
    /// device: it marks the pack as this account's to extend, and can take it off the server.
    pub async fn create_pack(
        &mut self,
        kind: Kind,
        title: &str,
        author: &str,
        assets: &[NewAsset],
    ) -> Result<(Pack, Zeroizing<String>)> {
        use songbird_content::attachment::{self, Suite};
        use songbird_content::pack::{Item, MAX_ITEMS};
        if assets.is_empty() || assets.len() > MAX_ITEMS {
            return Err(Error::Malformed);
        }
        let key = Zeroizing::new(*crate::crypto::random::<32>()?);
        let token = Zeroizing::new(*crate::crypto::random::<32>()?);
        let mut objects = Vec::with_capacity(assets.len() + 1);
        let mut items = Vec::with_capacity(assets.len());
        let mut kept = Vec::with_capacity(assets.len());
        for (i, a) in assets.iter().enumerate() {
            let n = u16::try_from(i + 1).map_err(|_| Error::Malformed)?;
            let size = u64::try_from(a.bytes.len()).map_err(|_| Error::Malformed)?;
            let (_, salt) = attachment::fresh().map_err(|_| Error::Malformed)?;
            let mut ct = Vec::new();
            let digest = attachment::encrypt(
                Suite::DEFAULT,
                &*object_key(&key, n).map_err(|_| Error::Malformed)?,
                &salt,
                size,
                &mut a.bytes.as_slice(),
                &mut ct,
            )
            .map_err(|_| Error::Malformed)?;
            objects.push(ct);
            items.push(Item {
                object: u32::from(n),
                content_type: a.content_type.clone(),
                size,
                digest: digest.to_vec(),
                width: a.width,
                height: a.height,
                ..Item::default()
            });
            kept.push((u32::from(n), a.bytes.clone()));
        }
        let manifest = Manifest {
            version: 1,
            kind: kind.into(),
            title: title.to_owned(),
            author: author.to_owned(),
            cover: 1,
            items,
        };
        let sealed = manifest.seal().map_err(|_| Error::Malformed)?;
        let (_, salt) = attachment::fresh().map_err(|_| Error::Malformed)?;
        let mut mct = Vec::new();
        attachment::encrypt(
            Suite::DEFAULT,
            &*object_key(&key, 0).map_err(|_| Error::Malformed)?,
            &salt,
            u64::try_from(sealed.len()).map_err(|_| Error::Malformed)?,
            &mut sealed.as_slice(),
            &mut mct,
        )
        .map_err(|_| Error::Malformed)?;
        objects.insert(0, mct);

        let hash = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, &token[..]);
        let sizes: Vec<usize> = objects.iter().map(Vec::len).collect();
        let body = serde_json::json!({ "sizes": sizes, "token": hex(hash.as_ref()) })
            .to_string()
            .into_bytes();
        let (status, answer) = self.net.api("POST", "/v1/packs", body).await?;
        if status != 201 {
            return Err(Error::Server(status));
        }
        let id: [u8; 16] = serde_json::from_slice::<serde_json::Value>(&answer)
            .ok()
            .and_then(|v| v.get("pack")?.as_str().map(str::to_owned))
            .and_then(|h| crate::messenger::unhex(&h).ok())
            .ok_or(Error::Malformed)?;
        for (n, o) in objects.into_iter().enumerate() {
            let (status, _) = self
                .net
                .upload("PUT", &format!("/v1/packs/{}/{n}", hex(&id)), o)
                .await?;
            if status != 201 && status != 200 {
                return Err(Error::Server(status));
            }
        }
        let (status, _) = self
            .net
            .api(
                "POST",
                &format!("/v1/packs/{}/complete", hex(&id)),
                Vec::new(),
            )
            .await?;
        if status != 201 && status != 200 {
            return Err(Error::Server(status));
        }
        let encoded = prost::Message::encode_to_vec(&manifest);
        self.store.put_pack(&id, &key, &encoded, &kept)?;
        self.store.set_pack_token(&id, &token)?;
        Ok((
            opened(id, Zeroizing::new(*key), &manifest, true),
            Zeroizing::new(link_of(&id, &key)),
        ))
    }

    /// Whether this device made pack `id` (it holds its management token).
    pub fn made_pack(&self, id: &[u8; 16]) -> Result<bool> {
        Ok(self.store.pack_token(id)?.is_some())
    }

    /// The installed packs, in order.
    pub fn packs(&self) -> Result<Vec<Pack>> {
        Ok(self
            .store
            .packs()?
            .into_iter()
            .filter_map(|(id, key, m)| {
                let manifest: Manifest = prost::Message::decode(m.as_slice()).ok()?;
                let own = self.store.pack_token(&id).ok().flatten().is_some();
                Some(opened(id, key, &manifest, own))
            })
            .collect())
    }

    /// An installed pack's asset.
    pub fn pack_item(&self, id: &[u8; 16], object: u32) -> Result<Option<Zeroizing<Vec<u8>>>> {
        self.store.pack_item(id, object)
    }

    /// Removes an installed pack.
    pub fn remove_pack(&self, id: &[u8; 16]) -> Result<()> {
        self.store.remove_pack(id)
    }

    /// Moves an installed pack up or down the picker.
    pub fn move_pack(&mut self, id: &[u8; 16], up: bool) -> Result<()> {
        self.store.move_pack(id, up)
    }

    /// Sends a sticker: from the built-in pack (`pack` `None`: its `index`-th emoji `emoji`),
    /// or an installed pack's asset `object` (uploaded as an attachment, so the receiver needs
    /// nothing installed).
    pub async fn send_sticker(
        &mut self,
        chat: &[u8; 16],
        pack: Option<&[u8; 16]>,
        object: u32,
        emoji: &str,
    ) -> Result<[u8; 16]> {
        let Some(id) = pack else {
            let sticker = StickerRef {
                pack_id: BUILTIN_PACK_ID.to_vec(),
                pack_key: BUILTIN_PACK_KEY.to_vec(),
                sticker_id: object,
                emoji: emoji.to_owned(),
                data: None,
                description: String::new(),
                sound: None,
            };
            return self.send_sticker_ref(chat, sticker, emoji).await;
        };
        let p = self
            .packs()?
            .into_iter()
            .find(|p| p.id == *id)
            .ok_or(Error::Malformed)?;
        let bytes = self.store.pack_item(id, object)?.ok_or(Error::Malformed)?;
        let item = p.items.iter().find(|i| i.object == object);
        let sound = match item.map_or(0, |i| i.sound) {
            0 => None,
            s => self.store.pack_item(id, s)?,
        };
        let art = StickerArt {
            content_type: item.map_or("image/webp", |i| i.content_type.as_str()),
            description: item.map_or("", |i| i.description.as_str()),
            bytes: &bytes,
            sound: sound.as_ref().map(|s| s.as_slice()),
        };
        self.send_sticker_alone(chat, emoji, art).await
    }

    /// Sends a sticker on its own: its artwork attached, its emoji and description, and no
    /// pack (D-0344, owner, 2026-12-15). Whoever gets it can keep it in favorites but can't open
    /// the pack it came from: one sticker never hands over the rest of a pack, some of which
    /// its owner may never send that person. A pack reaches people only through its link.
    pub async fn send_sticker_alone(
        &mut self,
        chat: &[u8; 16],
        emoji: &str,
        art: StickerArt<'_>,
    ) -> Result<[u8; 16]> {
        let meta = crate::attachments::FileMeta {
            content_type: art.content_type.to_owned(),
            file_name: "sticker".to_owned(),
            flags: 2, // FLAG_BORDERLESS
            ..Default::default()
        };
        let fetches = if self.is_group(chat) {
            self.group_devices(chat)?.len().saturating_sub(1).max(1)
        } else {
            let me = self.local.account;
            self.devices_of(chat, false).await?.len()
                + self.store.devices(&me)?.len().saturating_sub(1)
        };
        let (mut ptr, ct) = crate::attachments::encrypt(art.bytes, &meta)?;
        let up = crate::attachments::upload(&self.net, &ct, fetches).await?;
        ptr.object_id = up.to_vec();
        ptr.uploaded_at_ms = crate::messenger::now_ms();
        let mut sound_plain = None;
        let sound = match art.sound {
            None => None,
            Some(bytes) => {
                let checked = crate::sticker_sound::clean(bytes)?;
                let meta = crate::attachments::FileMeta {
                    content_type: crate::sticker_sound::CONTENT_TYPE.to_owned(),
                    file_name: "sound".to_owned(),
                    duration_ms: checked.duration_ms,
                    ..Default::default()
                };
                let (mut p, ct) = crate::attachments::encrypt(&checked.m4a, &meta)?;
                let up = crate::attachments::upload(&self.net, &ct, fetches).await?;
                p.object_id = up.to_vec();
                p.uploaded_at_ms = crate::messenger::now_ms();
                sound_plain = Some(checked.m4a);
                Some(p)
            }
        };
        let sticker = StickerRef {
            pack_id: crate::inline::OWN_PACK_ID.to_vec(),
            pack_key: BUILTIN_PACK_KEY.to_vec(),
            sticker_id: 0,
            emoji: emoji.chars().take(8).collect(),
            data: Some(ptr),
            description: art.description.to_owned(),
            sound,
        };
        let id = self.send_sticker_ref(chat, sticker, emoji).await?;
        // The sender keeps its copy: drawing its own message must never spend one of the
        // server's fetches, which are counted for the other devices alone.
        let me = self.local.account;
        self.keep_file(&me, &id, 0, art.bytes)?;
        if let Some(sound) = sound_plain {
            self.keep_file(&me, &id, 1, &sound)?;
        }
        Ok(id)
    }

    async fn send_sticker_ref(
        &mut self,
        chat: &[u8; 16],
        sticker: StickerRef,
        emoji: &str,
    ) -> Result<[u8; 16]> {
        let message = schema::Message {
            sticker: Some(sticker),
            ..Default::default()
        };
        let preview = format!("{emoji} Sticker");
        self.send_message(chat, message, preview.trim_start()).await
    }
}

/// A sticker's artwork, to send.
#[derive(Clone, Copy)]
pub struct StickerArt<'a> {
    /// Its media type.
    pub content_type: &'a str,
    /// What it shows, for screen readers.
    pub description: &'a str,
    /// The file.
    pub bytes: &'a [u8],
    /// A sound sticker's sound (`audio/mp4`, checked by [`crate::sticker_sound::clean`]).
    pub sound: Option<&'a [u8]>,
}

impl std::fmt::Debug for StickerArt<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StickerArt")
            .field("content_type", &self.content_type)
            .finish_non_exhaustive()
    }
}

/// The sticker a message holds: its pack's ID and key, its object number, emoji and
/// description, and whether its artwork is attached (file 0).
#[derive(Clone, PartialEq, Eq)]
pub struct HeldSticker {
    /// Its pack.
    pub pack: [u8; 16],
    /// The pack's key.
    pub key: Zeroizing<[u8; 32]>,
    /// Its object number.
    pub object: u32,
    /// Its emoji.
    pub emoji: String,
    /// What it shows.
    pub description: String,
    /// Its artwork is the message's file 0.
    pub has_art: bool,
    /// Its artwork's media type (empty with none).
    pub content_type: String,
    /// It has a sound: the message's file 1 (D-0345).
    pub has_sound: bool,
}

impl std::fmt::Debug for HeldSticker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeldSticker")
            .field("object", &self.object)
            .finish_non_exhaustive()
    }
}

/// The sticker an encoded `Content` holds, with its pack key.
#[must_use]
pub fn held_sticker(content: &[u8]) -> Option<HeldSticker> {
    use prost::Message as _;
    use songbird_content::schema::{Content, content::Body, data_message};
    let c = Content::decode(content).ok()?;
    let Body::Data(d) = c.body? else { return None };
    let data_message::Kind::Message(m) = d.kind? else {
        return None;
    };
    let s = m.sticker?;
    Some(HeldSticker {
        pack: s.pack_id.as_slice().try_into().ok()?,
        key: Zeroizing::new(s.pack_key.as_slice().try_into().ok()?),
        object: s.sticker_id,
        emoji: s.emoji,
        description: s.description,
        content_type: s
            .data
            .as_ref()
            .map(|d| d.content_type.clone())
            .unwrap_or_default(),
        has_art: s.data.is_some(),
        has_sound: s.data.is_some() && s.sound.is_some(),
    })
}

/// The sticker an encoded `Content` holds: (pack ID, emoji, has an image).
#[must_use]
pub fn sticker_in(content: &[u8]) -> Option<([u8; 16], String, bool)> {
    use prost::Message as _;
    use songbird_content::schema::{Content, content::Body, data_message};
    let c = Content::decode(content).ok()?;
    match c.body? {
        Body::Data(d) => match d.kind? {
            data_message::Kind::Message(m) => {
                let s = m.sticker?;
                Some((
                    s.pack_id.as_slice().try_into().ok()?,
                    s.emoji,
                    s.data.is_some(),
                ))
            }
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    #[test]
    fn a_made_link_installs_the_same_pack() {
        let (id, key) = ([0x3c; 16], [0xa7; 32]);
        let link = link_of(&id, &key);
        let (i, k) = parse_link(&link).unwrap();
        assert_eq!((i, *k), (id, key));
    }

    #[test]
    fn links_parse_strictly() {
        let key = [9u8; 32];
        let enc = {
            const A: &[u8; 64] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
            let mut s = String::new();
            let (mut acc, mut bits) = (0u32, 0u32);
            for b in key {
                acc = (acc << 8) | u32::from(b);
                bits += 8;
                while bits >= 6 {
                    bits -= 6;
                    s.push(char::from(A[usize::try_from((acc >> bits) & 63).unwrap()]));
                }
            }
            if bits > 0 {
                s.push(char::from(
                    A[usize::try_from((acc << (6 - bits)) & 63).unwrap()],
                ));
            }
            s
        };
        let link = format!("{LINK}{}.{enc}", "ab".repeat(16));
        let (id, k) = parse_link(&link).unwrap();
        assert_eq!((id, *k), ([0xab; 16], key));
        assert!(parse_link("https://songbird.chat/pack#zz.AAAA").is_none());
        assert!(parse_link(&link.replace("pack#", "g#")).is_none());
        assert_eq!(link_of(&[0xab; 16], &key), link, "made links read back");
        let app = link.replace("https://songbird.chat/", "songbird://");
        assert_eq!(parse_link(&app).map(|(i, _)| i), Some([0xab; 16]));
        assert!(parse_link(&link.replace("songbird.chat", "songbird.chat.evil.example")).is_none());
        assert!(
            parse_link(&format!("{link}x")).is_none(),
            "nothing after the key"
        );
    }

    #[test]
    fn links_round_trip_for_any_key() {
        for seed in 0u8..=255 {
            let key: [u8; 32] = core::array::from_fn(|i| {
                seed.wrapping_mul(31).wrapping_add(u8::try_from(i).unwrap())
            });
            let id = [seed; 16];
            let (got_id, got_key) = parse_link(&link_of(&id, &key)).unwrap();
            assert_eq!((got_id, *got_key), (id, key), "seed {seed}");
        }
    }
}
