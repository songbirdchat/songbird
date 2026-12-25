//! Chat scenes: a picture behind a chat's messages, from a Scene pack.
//!
//! - **Which picture, and how it sits.** A chat's scene names its pack, the picture in it
//!   (`object`) and a [`SceneFrame`]: the point of the picture kept in view, how far it is
//!   zoomed past filling the screen, and how strongly it shows. Synced with the chat's state.
//! - **Packs this account makes.** [`Core::create_scene_pack`] seals the pictures under a fresh
//!   pack key and uploads them through the anonymous pack service, like any pack.
//!   A pack never changes once uploaded, so [`Core::edit_scene_pack`] makes the next one (the
//!   pictures kept, then those added), points every chat that used the old one at the same
//!   picture in the new one, and drops the old one here.
//! - **A photo as a scene.** [`Core::scene_from_photo`] makes a one-picture pack of it, private
//!   (its key goes nowhere but this account's records), and sets it; a photo no chat shows any
//!   more is dropped.
//! - **For both, or for me.** In a 1:1 chat a scene can be set for both people: it goes to
//!   them end-to-end (the pack's id and key, the picture and its frame), their app installs the
//!   pack and shows it, with a line saying who set it and a way back to their own ("Use my
//!   own"). Only someone they accepted can: a message request sets nothing. A group's scene
//!   stays each person's own. (Telegram's choice; iOS 26 Messages always shares, which its
//!   users disliked.)
//! - **On every device.** Every scene pack this account has (made, installed from a link,
//!   a photo, or one that came with a shared scene) is a synced record (`sp/<pack>`, its link),
//!   so this account's other devices install it and show the same scene; removed on one, it
//!   goes from the others.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use songbird_app_core::packs::{self, InstallProgress, NewAsset};
use songbird_content::pack::{Kind, MAX_ITEMS};

use songbird_app_core::messenger::SharedScene;
use zeroize::Zeroizing;

use crate::chats::ChatState;
use crate::core::{Core, CoreError};
use crate::records::Records;
use crate::stickers::{PackInfo, PackKind};
use crate::wire;

/// The most bytes one picture of a scene may have (the app sizes it first).
pub const MAX_SCENE_BYTES: usize = 8 << 20;
/// The most bytes one live scene (a short video, its sound taken out) may have.
pub const MAX_LIVE_SCENE_BYTES: usize = 12 << 20;
/// The longest live scene, in seconds (the app trims it first).
pub const MAX_LIVE_SCENE_SECS: u32 = 15;
/// The longest title of a scene pack, in characters.
pub const MAX_TITLE_CHARS: usize = 64;
/// How strongly a pack's picture shows when the frame doesn't say (as before).
pub const DEFAULT_PACK_STRENGTH: u8 = 14;

/// How a scene's picture sits behind the messages. Whole numbers, so the synced record is the
/// same on every device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneFrame {
    /// The picture's point kept in view, across (0 to 1000: left to right).
    pub x: u16,
    /// The same, down (0 to 1000: top to bottom).
    pub y: u16,
    /// Zoom past filling the screen, in percent (100 to 500).
    pub zoom: u16,
    /// How strongly it shows, in percent (5 to 100); 0 for the app's default for the picture.
    pub strength: u8,
}

impl Default for SceneFrame {
    fn default() -> Self {
        Self {
            x: 500,
            y: 500,
            zoom: 100,
            strength: 0,
        }
    }
}

impl SceneFrame {
    /// Within bounds: the point on the picture, zoom 100 to 500 %, strength 0 or 5 to 100 %.
    #[must_use]
    pub fn bounded(self) -> Self {
        Self {
            x: self.x.min(1000),
            y: self.y.min(1000),
            zoom: self.zoom.clamp(100, 500),
            strength: match self.strength {
                0 => 0,
                s => s.clamp(5, 100),
            },
        }
    }

    /// The record's form: `x,y,zoom,strength`.
    pub(crate) fn encode(self) -> String {
        format!("{},{},{},{}", self.x, self.y, self.zoom, self.strength)
    }

    /// Reads [`Self::encode`]'s form strictly; `None` for anything else.
    pub(crate) fn decode(v: &str) -> Option<Self> {
        let mut parts = v.split(',');
        let mut next = || parts.next()?.parse::<u16>().ok();
        let (x, y, zoom, strength) = (next()?, next()?, next()?, next()?);
        if parts.next().is_some() {
            return None;
        }
        let f = Self {
            x,
            y,
            zoom,
            strength: u8::try_from(strength).ok()?,
        };
        (f.bounded() == f).then_some(f)
    }
}

/// A scene: picture `object` of pack `pack`, framed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneChoice {
    pub pack: [u8; 16],
    pub object: u32,
    pub frame: SceneFrame,
}

impl SceneChoice {
    /// The record's form: `pack/object/frame`.
    pub(crate) fn encode(&self) -> String {
        format!(
            "{}/{}/{}",
            wire::hex(&self.pack),
            self.object,
            self.frame.encode()
        )
    }

    pub(crate) fn decode(v: &str) -> Option<Self> {
        let mut parts = v.split('/');
        let pack = wire::unhex_array::<16>(parts.next()?)?;
        let object = parts.next()?.parse().ok()?;
        let frame = SceneFrame::decode(parts.next()?)?;
        parts.next().is_none().then_some(Self {
            pack,
            object,
            frame,
        })
    }

    fn of(st: &ChatState) -> Option<Self> {
        Some(Self {
            pack: st.scene?,
            object: st.scene_object,
            frame: st.scene_frame,
        })
    }

    fn put(choice: Option<Self>, st: &mut ChatState) {
        st.scene = choice.map(|c| c.pack);
        st.scene_object = choice.map_or(0, |c| c.object);
        st.scene_frame = choice.map_or_else(SceneFrame::default, |c| c.frame);
    }
}

/// A picture for a scene, as the app made it: a JPEG, PNG or WebP of at most
/// [`MAX_SCENE_BYTES`], with its size in pixels.
#[derive(Clone)]
pub struct SceneImage {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl std::fmt::Debug for SceneImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SceneImage { .. }")
    }
}

/// The media type `bytes` start with, among those a scene takes: a picture, or a short video
/// (a live scene: `MP4` or `QuickTime`, played muted in a loop).
fn image_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..] => Some("image/png"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        [
            _,
            _,
            _,
            _,
            b'f',
            b't',
            b'y',
            b'p',
            b'q',
            b't',
            b' ',
            b' ',
            ..,
        ] => Some("video/quicktime"),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some("video/mp4"),
        _ => None,
    }
}

/// Whether a scene's media type is a video (a live scene).
#[must_use]
pub fn is_live(content_type: &str) -> bool {
    content_type.starts_with("video/")
}

fn asset(image: SceneImage) -> Result<NewAsset, CoreError> {
    let content_type = image_type(&image.bytes).ok_or(CoreError::Invalid(
        "a scene is a JPEG, PNG or WebP picture, or an MP4 video",
    ))?;
    let max = if is_live(content_type) {
        MAX_LIVE_SCENE_BYTES
    } else {
        MAX_SCENE_BYTES
    };
    if image.bytes.len() > max {
        return Err(CoreError::Refused("That's too large for a scene.".into()));
    }
    Ok(NewAsset {
        bytes: image.bytes,
        content_type: content_type.to_owned(),
        width: image.width.min(16_384),
        height: image.height.min(16_384),
    })
}

fn title_of(title: &str) -> Result<String, CoreError> {
    let t = title.trim();
    if t.is_empty() {
        return Err(CoreError::Invalid("a scene pack needs a name"));
    }
    if t.chars().count() > MAX_TITLE_CHARS || t.contains(['\n', '\r']) {
        return Err(CoreError::Invalid("that name is too long"));
    }
    Ok(t.to_owned())
}

/// What the synced record says of a scene pack this account has (`sp/<pack>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Kept {
    /// The link that installs it (its key inside: the records are end-to-end encrypted).
    pub(crate) link: String,
    /// Made by this account, so it can add to it.
    #[serde(default)]
    pub(crate) own: bool,
    /// A photo set as one chat's scene: dropped once no chat shows it.
    #[serde(default)]
    pub(crate) photo: bool,
    /// It came with a scene someone set for both: dropped once no chat shows it.
    #[serde(default)]
    pub(crate) borrowed: bool,
}

impl Kept {
    fn of_link(id: &[u8; 16], key: &[u8; 32]) -> Self {
        Self {
            link: packs::link_of(id, key),
            own: false,
            photo: false,
            borrowed: false,
        }
    }

    /// Dropped once no chat shows it.
    fn passing(&self) -> bool {
        self.photo || self.borrowed
    }
}

fn record_key(pack: &[u8; 16]) -> String {
    format!("sp/{}", wire::hex(pack))
}

/// This account's scene packs, by pack.
pub(crate) fn kept(records: &Records) -> HashMap<[u8; 16], Kept> {
    records
        .under("sp/")
        .into_iter()
        .filter_map(|(k, v)| {
            let id = wire::unhex_array::<16>(k.strip_prefix("sp/")?)?;
            Some((id, serde_json::from_str(&v).ok()?))
        })
        .collect()
}

fn keep(records: &Records, pack: &[u8; 16], kept: Option<&Kept>) {
    records.put(
        &record_key(pack),
        kept.and_then(|k| serde_json::to_string(k).ok()),
    );
}

/// Per account, shared by startup and the records loop. Only the installer
/// waits for another installer. Chat refreshes never wait for the network.
#[derive(Default)]
pub(crate) struct Pending {
    installer: tokio::sync::Mutex<()>,
    missing: Mutex<HashSet<[u8; 16]>>,
}

impl Pending {
    fn replace(&self, ids: HashSet<[u8; 16]>) {
        *self.missing.lock().unwrap_or_else(PoisonError::into_inner) = ids;
    }

    pub(crate) fn needs_retry(&self) -> bool {
        !self
            .missing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    }

    /// Mask only the display snapshot. When a retry succeeds, observers must
    /// see a change even if their first attempt to load the artwork timed out.
    pub(crate) fn mask(&self, states: &mut HashMap<[u8; 16], ChatState>) {
        let missing = self.missing.lock().unwrap_or_else(PoisonError::into_inner);
        if missing.is_empty() {
            return;
        }
        for state in states.values_mut() {
            if state.scene.is_some_and(|id| missing.contains(&id)) {
                state.scene = None;
            }
        }
    }
}

fn retryable(error: &songbird_app_core::Error) -> bool {
    use songbird_app_core::Error;
    matches!(
        error,
        Error::Network | Error::Server(408 | 425 | 429 | 500..=599)
    )
}

/// Installs the scene packs this account's records name and this device lacks, and drops
/// those the records no longer name (after a sync, and at start). The first time, the scene
/// packs this device installed before go into the records instead. One failure doesn't
/// stop the rest; the next sync tries again.
pub(crate) async fn adopt(
    actor: &crate::actor::Actor,
    records: &Records,
    net: &crate::net::CoreNet,
) {
    let _one = records.pending_scenes.installer.lock().await;
    let Ok(Ok(have)) = actor.with(|m| m.packs()).await else {
        return;
    };
    let first = actor
        .with(|m| crate::kv::get::<bool>(&m.store, crate::kv::key::SCENES_RECORDED).is_none())
        .await
        .unwrap_or(false);
    if first {
        let wanted = kept(records);
        for p in have.iter().filter(|p| p.kind == Kind::Scene) {
            if !wanted.contains_key(&p.id) {
                keep(records, &p.id, Some(&Kept::of_link(&p.id, &p.key)));
            }
        }
        let _ = actor
            .with(|m| crate::kv::put(&m.store, crate::kv::key::SCENES_RECORDED, &true))
            .await;
    }
    let wanted = kept(records);
    let mut retry = HashSet::new();
    for (id, k) in &wanted {
        if have.iter().any(|p| p.id == *id) {
            continue;
        }
        let Some((pack, key)) = packs::parse_link(&k.link) else {
            continue;
        };
        if pack != *id {
            continue;
        }
        // Fetch away from the session actor, as for synced sticker packs. A
        // live wallpaper can take seconds while chat reads must keep working.
        match packs::fetch(net, id, key, &InstallProgress::default()).await {
            Ok(Some(fetched)) if fetched.pack.kind == Kind::Scene => {
                if records.get(&record_key(id)).is_some()
                    && !matches!(actor.with(move |m| m.keep_pack(&fetched)).await, Ok(Ok(_)))
                {
                    retry.insert(*id);
                }
            }
            Err(error) if retryable(&error) => {
                retry.insert(*id);
            }
            _ => log::info!("a scene pack of this account couldn't be installed"),
        }
    }
    records.pending_scenes.replace(retry);
    // Removed on another device (a photo no chat shows, an older version of a pack, one
    // taken away).
    for p in have {
        if p.kind == Kind::Scene
            && !wanted.contains_key(&p.id)
            && records.get(&record_key(&p.id)).is_none()
        {
            let id = p.id;
            let _ = actor.with(move |m| m.remove_pack(&id)).await;
        }
    }
}

/// Records a scene pack installed here (from a link, or with a shared scene), so this
/// account's other devices install it too.
pub(crate) fn record_installed(records: &Records, id: &[u8; 16], key: &[u8; 32], borrowed: bool) {
    let known = kept(records);
    match known.get(id) {
        // A pack kept for good stays so when a shared scene uses it.
        Some(k) if !k.borrowed || borrowed => {}
        Some(k) => {
            let k = Kept {
                borrowed: false,
                ..k.clone()
            };
            keep(records, id, Some(&k));
        }
        None => {
            let k = Kept {
                borrowed,
                ..Kept::of_link(id, key)
            };
            keep(records, id, Some(&k));
        }
    }
}

/// Takes a removed scene pack out of the records (the other devices drop it too).
pub(crate) fn record_removed(records: &Records, id: &[u8; 16]) {
    if kept(records).contains_key(id) {
        keep(records, id, None);
    }
}

/// Applies the scene the other person of `chat` set for both (`None`: they took it away),
/// installs its pack, shows it (keeping this account's own to go back to) and leaves a
/// line in the chat.
pub(crate) async fn take_shared(
    actor: &crate::actor::Actor,
    records: &Records,
    chat: [u8; 16],
    by: [u8; 16],
    scene: Option<SharedScene>,
) {
    let choice = match &scene {
        Some(sc) => {
            let (id, key) = (sc.pack, Zeroizing::new(*sc.key));
            let have = actor
                .with(move |m| m.packs().map(|ps| ps.iter().any(|p| p.id == id)))
                .await;
            if !matches!(have, Ok(Ok(true))) {
                let link = packs::link_of(&id, &key);
                let got = actor
                    .run(move |m| Box::pin(async move { m.install_pack(&link).await }))
                    .await;
                match got {
                    Ok(Ok(p))
                        if p.kind == Kind::Scene
                            && p.items.iter().any(|i| i.object == sc.object) => {}
                    Ok(Ok(_)) => {
                        // Not a scene, or no such picture: nothing is shown, and the pack goes.
                        let _ = actor.with(move |m| m.remove_pack(&id)).await;
                        return;
                    }
                    _ => {
                        log::info!("a scene set for both couldn't be installed");
                        return;
                    }
                }
            }
            record_installed(records, &id, &key, true);
            Some(SceneChoice {
                pack: id,
                object: sc.object,
                frame: SceneFrame {
                    x: sc.x,
                    y: sc.y,
                    zoom: sc.zoom,
                    strength: sc.strength,
                }
                .bounded(),
            })
        }
        None => None,
    };
    crate::chats::edit_wallpaper(records, &chat, |st| {
        match choice {
            Some(c) => {
                if !st.scene_by_them {
                    st.scene_before = SceneChoice::of(st);
                }
                SceneChoice::put(Some(c), st);
                st.scene_by_them = true;
                st.scene_shared = true;
            }
            // Taken away: back to this account's own, if they had set theirs over it.
            None if st.scene_by_them => {
                let before = st.scene_before.take();
                SceneChoice::put(before, st);
                st.scene_by_them = false;
                st.scene_shared = false;
            }
            // Theirs was already put aside, or it was one this account set for both: it
            // stays this account's own.
            None => st.scene_shared = false,
        }
    });
    let set = choice.is_some();
    let _ = actor
        .with(move |m| crate::security::keep_scene(m, &chat, &by, set))
        .await;
    for id in sweep_photos(records) {
        let _ = actor.with(move |m| m.remove_pack(&id)).await;
    }
}

/// Points every chat whose scene is picture `o` of `from` at picture `map(o)` of `to` (no
/// picture left: the chat's scene goes).
fn repoint(records: &Records, from: &[u8; 16], to: &[u8; 16], map: &HashMap<u32, u32>) {
    let mut edits = Vec::new();
    for (chat, mut st) in crate::chats::states(records) {
        let before_moves = st.scene_before.is_some_and(|b| b.pack == *from);
        if before_moves && let Some(b) = st.scene_before.as_mut() {
            let object = if b.object == 0 { 1 } else { b.object };
            if let Some(n) = map.get(&object) {
                b.pack = *to;
                b.object = *n;
            } else {
                st.scene_before = None;
            }
        }
        if st.scene != Some(*from) {
            if before_moves {
                edits.push((crate::chats::wallpaper_key(&chat), Some(st.wallpaper())));
            }
            continue;
        }
        let object = if st.scene_object == 0 {
            1
        } else {
            st.scene_object
        };
        if let Some(n) = map.get(&object) {
            st.scene = Some(*to);
            st.scene_object = *n;
        } else {
            SceneChoice::put(None, &mut st);
        }
        edits.push((crate::chats::wallpaper_key(&chat), Some(st.wallpaper())));
    }
    if !edits.is_empty() {
        records.put_many(edits);
    }
}

/// Drops the photos and borrowed packs no chat shows (or keeps to go back to) any more.
fn sweep_photos(records: &Records) -> Vec<[u8; 16]> {
    let used: Vec<[u8; 16]> = crate::chats::states(records)
        .values()
        .flat_map(|s: &ChatState| [s.scene, s.scene_before.map(|b| b.pack)])
        .flatten()
        .collect();
    let mut gone = Vec::new();
    for (id, k) in kept(records) {
        if k.passing() && !used.contains(&id) {
            keep(records, &id, None);
            gone.push(id);
        }
    }
    gone
}

impl Core {
    /// Sets `chat`'s scene: picture `object` of an installed Scene pack (0
    /// for its first), framed by `frame`, or none. Synced to this account's devices; with
    /// `for_both`, in a 1:1 chat, sent to the other person too, whose app shows it.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a pack that isn't an installed Scene pack, a picture it
    /// doesn't have, or `for_both` in a group; the send's.
    pub async fn set_chat_scene(
        &self,
        chat: [u8; 16],
        pack: Option<[u8; 16]>,
        object: u32,
        frame: SceneFrame,
        for_both: bool,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        let mut object = object;
        if let Some(id) = pack {
            let packs = self.packs().await?;
            let Some(p) = packs
                .iter()
                .find(|p| p.id == id && p.kind == PackKind::Scene)
            else {
                return Err(CoreError::Invalid("that scene isn't installed"));
            };
            if object == 0 {
                object = p.items.first().map_or(0, |i| i.object);
            }
            if !p.items.iter().any(|i| i.object == object) {
                return Err(CoreError::Invalid("that scene isn't in its pack"));
            }
        }
        let choice = pack.map(|pack| SceneChoice {
            pack,
            object,
            frame: frame.bounded(),
        });
        if for_both {
            let group = s.actor.with(move |m| m.is_group(&chat)).await?;
            if group {
                return Err(CoreError::Invalid("a group's scene is each person's own"));
            }
            let shared = match choice {
                Some(c) => {
                    let key = s
                        .actor
                        .with(move |m| m.pack_key(&c.pack))
                        .await??
                        .ok_or(CoreError::Invalid("that scene isn't installed"))?;
                    Some(SharedScene {
                        pack: c.pack,
                        key,
                        object: c.object,
                        x: c.frame.x,
                        y: c.frame.y,
                        zoom: c.frame.zoom,
                        strength: c.frame.strength,
                    })
                }
                None => None,
            };
            s.actor
                .run(move |m| Box::pin(async move { m.send_scene(&chat, shared.as_ref()).await }))
                .await??;
            let me = s.actor.with(|m| m.local().account).await?;
            let set = choice.is_some();
            s.actor
                .with(move |m| crate::security::keep_scene(m, &chat, &me, set))
                .await??;
        }
        if crate::chats::edit_wallpaper(&s.records, &chat, |st| {
            SceneChoice::put(choice, st);
            st.scene_by_them = false;
            st.scene_before = None;
            st.scene_shared = for_both && choice.is_some();
        }) {
            self.shared().views.touch();
        }
        self.sweep_scene_photos().await;
        Ok(())
    }

    /// Goes back to this account's own scene in `chat` after the other person set one for
    /// both: theirs stays theirs, and nobody is told.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn use_own_scene(&self, chat: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        if crate::chats::edit_wallpaper(&s.records, &chat, |st| {
            if st.scene_by_them {
                let before = st.scene_before.take();
                SceneChoice::put(before, st);
                st.scene_by_them = false;
                st.scene_shared = false;
            }
        }) {
            self.shared().views.touch();
        }
        self.sweep_scene_photos().await;
        Ok(())
    }

    /// Makes a scene pack of `images` named `title`, installs it here and on this account's
    /// other devices.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for no pictures, more than 200, a name missing or too long, or
    /// a picture that isn't a JPEG, PNG or WebP; [`CoreError::Refused`] for one too large;
    /// the upload's.
    pub async fn create_scene_pack(
        &self,
        title: String,
        images: Vec<SceneImage>,
    ) -> Result<PackInfo, CoreError> {
        let title = title_of(&title)?;
        if images.is_empty() || images.len() > MAX_ITEMS {
            return Err(CoreError::Invalid("a scene pack has 1 to 200 pictures"));
        }
        let assets = images
            .into_iter()
            .map(asset)
            .collect::<Result<Vec<_>, _>>()?;
        self.make_scene_pack(title, assets, false).await
    }

    /// Changes a scene pack this account made: the pictures `remove` names go, `add` come
    /// after the rest. A pack never changes once uploaded, so this makes the next version;
    /// every chat showing a picture of the old one shows the same picture of the new one (a
    /// removed picture's chats show no scene), and the old one goes from this account's
    /// devices.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a pack this account didn't make, nothing left in it, or as
    /// [`Self::create_scene_pack`].
    pub async fn edit_scene_pack(
        &self,
        pack: [u8; 16],
        title: Option<String>,
        remove: Vec<u32>,
        add: Vec<SceneImage>,
    ) -> Result<PackInfo, CoreError> {
        let s = self.session()?;
        let mine = kept(&s.records).get(&pack).is_some_and(|k| k.own)
            || s.actor.with(move |m| m.made_pack(&pack)).await??;
        if !mine {
            return Err(CoreError::Invalid("only a scene pack you made can change"));
        }
        let old = self
            .packs()
            .await?
            .into_iter()
            .find(|p| p.id == pack && p.kind == PackKind::Scene)
            .ok_or(CoreError::Invalid("that scene isn't installed"))?;
        let title = match title {
            Some(t) => title_of(&t)?,
            None => old.title.clone(),
        };
        let mut assets = Vec::new();
        let mut map = HashMap::new();
        for item in old.items.iter().filter(|i| !remove.contains(&i.object)) {
            let object = item.object;
            let bytes = s
                .actor
                .with(move |m| m.pack_item(&pack, object))
                .await??
                .ok_or(CoreError::Invalid("that scene isn't installed"))?;
            assets.push(NewAsset {
                bytes: bytes.to_vec(),
                content_type: item.content_type.clone(),
                width: 0,
                height: 0,
            });
            map.insert(object, u32::try_from(assets.len()).unwrap_or(u32::MAX));
        }
        for image in add {
            assets.push(asset(image)?);
        }
        if assets.is_empty() || assets.len() > MAX_ITEMS {
            return Err(CoreError::Invalid("a scene pack has 1 to 200 pictures"));
        }
        let made = self.make_scene_pack(title, assets, false).await?;
        repoint(&s.records, &pack, &made.id, &map);
        keep(&s.records, &pack, None);
        s.actor.with(move |m| m.remove_pack(&pack)).await??;
        self.shared().views.touch();
        Ok(made)
    }

    /// Sets a photo (or a short video) as `chat`'s scene, framed by `frame`: a
    /// one-picture pack, synced to this account's devices, and with `for_both` sent to the
    /// other person of a 1:1 chat. The photo it replaces goes once no chat shows it.
    ///
    /// # Errors
    /// As [`Self::create_scene_pack`].
    pub async fn scene_from_photo(
        &self,
        chat: [u8; 16],
        image: SceneImage,
        frame: SceneFrame,
        for_both: bool,
    ) -> Result<PackInfo, CoreError> {
        let made = self
            .make_scene_pack("Photo".to_owned(), vec![asset(image)?], true)
            .await?;
        self.set_chat_scene(chat, Some(made.id), 1, frame, for_both)
            .await?;
        Ok(made)
    }

    /// Uploads and installs a scene pack, and keeps its record.
    async fn make_scene_pack(
        &self,
        title: String,
        assets: Vec<NewAsset>,
        photo: bool,
    ) -> Result<PackInfo, CoreError> {
        let s = self.session()?;
        let (pack, link) = s
            .actor
            .run(move |m| {
                Box::pin(async move { m.create_pack(Kind::Scene, &title, "", &assets).await })
            })
            .await??;
        keep(
            &s.records,
            &pack.id,
            Some(&Kept {
                link: link.to_string(),
                own: true,
                photo,
                borrowed: false,
            }),
        );
        self.shared().views.touch();
        let mut info =
            PackInfo::of(pack).ok_or(CoreError::Invalid("this kind of pack isn't known"))?;
        info.mine = !photo;
        info.photo = photo;
        Ok(info)
    }

    /// After a chat's scene changed: the photos no chat shows go, here and elsewhere.
    pub(crate) async fn sweep_scene_photos(&self) {
        let Ok(s) = self.session() else { return };
        for id in sweep_photos(&s.records) {
            let _ = s.actor.with(move |m| m.remove_pack(&id)).await;
        }
    }

    /// Whether this account made scene pack `pack` (so it can add to it).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn made_scene_pack(&self, pack: [u8; 16]) -> Result<bool, CoreError> {
        let s = self.session()?;
        if kept(&s.records)
            .get(&pack)
            .is_some_and(|k| k.own && !k.photo)
        {
            return Ok(true);
        }
        Ok(s.actor.with(move |m| m.made_pack(&pack)).await??
            && !kept(&s.records).get(&pack).is_some_and(|k| k.photo))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_scene_installs_wait_for_sync_and_reappear_when_ready() {
        let pending = Pending::default();
        let wanted = ChatState {
            scene: Some([1; 16]),
            favourite: true,
            ..Default::default()
        };
        let other = ChatState {
            scene: Some([2; 16]),
            ..Default::default()
        };
        let states = HashMap::from([([3; 16], wanted), ([4; 16], other)]);
        assert!(!pending.needs_retry());
        pending.replace(HashSet::from([[1; 16]]));
        assert!(pending.needs_retry());
        let mut displayed = states.clone();
        pending.mask(&mut displayed);
        assert!(displayed[&[3; 16]].favourite);
        assert_eq!(displayed[&[3; 16]].scene, None);
        assert_eq!(displayed[&[4; 16]], states[&[4; 16]]);
        pending.replace(HashSet::new());
        assert!(!pending.needs_retry());
        let mut ready = states.clone();
        pending.mask(&mut ready);
        assert_eq!(ready, states);
        assert_ne!(
            displayed, ready,
            "the native chat watchers get a new snapshot"
        );
    }

    #[test]
    fn only_transient_pack_failures_retry() {
        use songbird_app_core::Error;
        for error in [Error::Network, Error::Server(503), Error::Server(429)] {
            assert!(retryable(&error));
        }
        for error in [Error::Malformed, Error::Verify, Error::Server(404)] {
            assert!(!retryable(&error));
        }
    }

    #[test]
    fn a_frame_reads_back_and_out_of_bounds_is_refused() {
        let f = SceneFrame {
            x: 120,
            y: 980,
            zoom: 240,
            strength: 60,
        };
        assert_eq!(SceneFrame::decode(&f.encode()), Some(f));
        assert_eq!(
            SceneFrame::decode("500,500,100,0"),
            Some(SceneFrame::default())
        );
        for bad in [
            "1001,0,100,0",
            "0,0,99,0",
            "0,0,501,0",
            "0,0,100,3",
            "0,0,100,101",
            "1,2,3",
            "1,2,300,50,9",
            "a,b,c,d",
            "-1,0,100,0",
        ] {
            assert_eq!(SceneFrame::decode(bad), None, "{bad}");
        }
        let wild = SceneFrame {
            x: 9999,
            y: 0,
            zoom: 50,
            strength: 1,
        };
        assert_eq!(
            wild.bounded(),
            SceneFrame {
                x: 1000,
                y: 0,
                zoom: 100,
                strength: 5
            }
        );
    }

    #[test]
    fn only_pictures_make_scenes() {
        assert_eq!(image_type(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(image_type(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(image_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(image_type(b"GIF89a"), None);
        assert!(
            asset(SceneImage {
                bytes: b"<svg/>".to_vec(),
                width: 1,
                height: 1
            })
            .is_err()
        );
        let mut big = vec![0xff, 0xd8, 0xff];
        big.resize(MAX_SCENE_BYTES + 1, 0);
        assert!(matches!(
            asset(SceneImage {
                bytes: big,
                width: 1,
                height: 1
            }),
            Err(CoreError::Refused(_))
        ));
    }

    #[test]
    fn a_pack_needs_a_short_name() {
        assert_eq!(title_of("  Beach  ").unwrap(), "Beach");
        assert!(title_of("   ").is_err());
        assert!(title_of(&"x".repeat(MAX_TITLE_CHARS + 1)).is_err());
        assert!(title_of("two\nlines").is_err());
    }
}
