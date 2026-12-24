//! Stickers and GIFs for the apps: the built-in pack, installed packs (install from a
//! link, artwork, reorder, remove), sending a sticker, and GIF search through the privacy proxy.
#![allow(
    clippy::needless_pass_by_value,
    reason = "BoltFFI's exports take their arguments as owned values from the other side"
)]

use std::sync::Arc;

use boltffi::{EventSubscription, data, export};
use songbird_session as core;

use crate::{CoreFailure, STREAM_BUFFER, SongbirdCore, feed_opened, id16};

/// A picture inside a text, to send.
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

impl From<PackKind> for core::PackKind {
    fn from(k: PackKind) -> Self {
        match k {
            PackKind::Stickers => Self::Stickers,
            PackKind::Scene => Self::Scene,
            PackKind::Sounds => Self::Sounds,
            PackKind::Emoticons => Self::Emoticons,
        }
    }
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
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackInfo {
    /// The pack (16 bytes).
    pub id: Vec<u8>,
    pub kind: PackKind,
    pub title: String,
    pub author: String,
    pub items: Vec<PackItem>,
    /// The item shown for the pack (its object number).
    pub cover: u32,
    /// This account made it: it can be deleted from the server.
    pub own: bool,
    /// A scene pack this account made: pictures can be added to it.
    pub mine: bool,
    /// A photo set as a chat's scene, not a pack to list.
    pub photo: bool,
}

/// How a scene's picture sits behind the messages.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneFrame {
    /// The picture's point kept in view, across (0 to 1000: left to right).
    pub x: u16,
    /// The same, down (0 to 1000: top to bottom).
    pub y: u16,
    /// Zoom past filling the screen, in percent (100 to 500).
    pub zoom: u16,
    /// How strongly it shows, in percent (5 to 100); 0 for the app's default. A `u16` though
    /// it fits a byte: BoltFFI writes a record of plain numbers as its memory, padding
    /// included, but the bindings read it field by field, so a padded `SceneFrame` inside
    /// `ChatEntry` shifted every field after it and crashed the iOS app.
    pub strength: u16,
}

impl From<core::SceneFrame> for SceneFrame {
    fn from(f: core::SceneFrame) -> Self {
        Self {
            x: f.x,
            y: f.y,
            zoom: f.zoom,
            strength: f.strength.into(),
        }
    }
}

impl From<SceneFrame> for core::SceneFrame {
    fn from(f: SceneFrame) -> Self {
        Self {
            x: f.x,
            y: f.y,
            zoom: f.zoom,
            strength: u8::try_from(f.strength.min(100)).unwrap_or(100),
        }
    }
}

/// A picture for a scene: a JPEG, PNG or WebP of at most 8 MiB, or a short MP4 or MOV
/// video without sound of at most 12 MiB (a live scene), with its size in pixels.
#[data]
#[derive(Clone, PartialEq, Eq)]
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

impl From<SceneImage> for core::SceneImage {
    fn from(i: SceneImage) -> Self {
        Self {
            bytes: i.bytes,
            width: i.width,
            height: i.height,
        }
    }
}

impl From<core::PackInfo> for PackInfo {
    fn from(p: core::PackInfo) -> Self {
        Self {
            id: p.id.to_vec(),
            kind: p.kind.into(),
            title: p.title,
            author: p.author,
            cover: p.cover,
            own: p.own,
            items: p
                .items
                .into_iter()
                .map(|i| PackItem {
                    object: i.object,
                    emoji: i.emoji,
                    all_emoji: i.all_emoji,
                    content_type: i.content_type,
                    description: i.description,
                    duration_ms: i.duration_ms,
                    sound: i.sound,
                    shortcodes: i.shortcodes,
                })
                .collect(),
            mine: p.mine,
            photo: p.photo,
        }
    }
}

/// A sticker, wherever it comes from: pass it back to send, unsave or add it to a pack.
#[data]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StickerRef {
    /// Its pack (16 bytes; all zeros for a sticker of no pack).
    pub pack: Vec<u8>,
    /// Its number in the pack.
    pub object: u32,
    /// For a sticker of no pack, what tells its picture apart (16 bytes); else zeros.
    pub art: Vec<u8>,
}

impl From<core::StickerKey> for StickerRef {
    fn from(k: core::StickerKey) -> Self {
        Self {
            pack: k.pack.to_vec(),
            object: k.object,
            art: k.art.to_vec(),
        }
    }
}

impl TryFrom<StickerRef> for core::StickerKey {
    type Error = CoreFailure;

    fn try_from(r: StickerRef) -> Result<Self, CoreFailure> {
        Ok(Self {
            pack: id16(&r.pack, "the pack")?,
            object: r.object,
            art: id16(&r.art, "the sticker")?,
        })
    }
}

/// Where a sticker comes from.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StickerOrigin {
    /// The built-in pack: an emoji the device draws.
    Builtin,
    /// A pack anyone holding the sticker can open.
    Pack,
    /// Made on a phone, in no pack.
    NoPack,
}

impl From<core::StickerOrigin> for StickerOrigin {
    fn from(o: core::StickerOrigin) -> Self {
        match o {
            core::StickerOrigin::Builtin => Self::Builtin,
            core::StickerOrigin::Pack => Self::Pack,
            core::StickerOrigin::NoPack => Self::NoPack,
        }
    }
}

/// A sticker in favorites or recents.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedSticker {
    pub sticker: StickerRef,
    pub origin: StickerOrigin,
    /// The emoji it stands for (a built-in sticker is drawn as this).
    pub emoji: String,
    /// What it shows, for screen readers.
    pub description: String,
    /// Its artwork's media type (empty for a built-in sticker).
    pub content_type: String,
    /// Its artwork is on this device ([`SongbirdCore::saved_sticker_art`] fetches it otherwise).
    pub has_art: bool,
    /// It has a sound ([`SongbirdCore::saved_sticker_sound`]).
    pub has_sound: bool,
}

impl From<core::SavedSticker> for SavedSticker {
    fn from(s: core::SavedSticker) -> Self {
        Self {
            origin: s.origin.into(),
            sticker: s.key.into(),
            emoji: s.emoji,
            description: s.description,
            content_type: s.content_type,
            has_art: s.has_art,
            has_sound: s.has_sound,
        }
    }
}

/// A sticker in a pack being made.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftSticker {
    /// Its id in the pack (16 bytes).
    pub id: Vec<u8>,
    /// The emoji it stands for (1 to 3).
    pub emoji: Vec<String>,
    /// What it shows, for screen readers.
    pub description: String,
    /// An animated sticker's loop, in milliseconds; 0 for a still one.
    pub duration_ms: u32,
    /// It has a sound ([`SongbirdCore::draft_sticker_sound`]).
    pub has_sound: bool,
    /// An emoticon's shortcodes, as `:name:`.
    pub shortcodes: Vec<String>,
    /// A scene's pixels (0 for stickers and emoticons).
    pub width: u32,
    /// A scene's pixels.
    pub height: u32,
}

/// A pack being made.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftPack {
    /// Its id on this device (16 bytes).
    pub id: Vec<u8>,
    /// Stickers, a chat scene or emoticons.
    pub kind: PackKind,
    pub title: String,
    /// Who made it, as they wish to be named (empty: nobody named).
    pub author: String,
    /// The sticker shown for it (16 bytes), if it has any.
    pub cover: Option<Vec<u8>>,
    pub stickers: Vec<DraftSticker>,
    /// The pack its newest shared version is (16 bytes), if shared.
    pub published_pack: Option<Vec<u8>>,
    /// Its newest shared version's link, if shared.
    pub published_link: Option<String>,
    /// Changed since it was last shared (or never shared).
    pub unpublished_changes: bool,
}

impl From<core::DraftInfo> for DraftPack {
    fn from(d: core::DraftInfo) -> Self {
        let (published_pack, published_link) = d
            .published
            .map_or((None, None), |(p, l)| (Some(p.to_vec()), Some(l)));
        Self {
            id: d.id.to_vec(),
            kind: d.kind.into(),
            title: d.title,
            author: d.author,
            cover: d.cover.map(|c| c.to_vec()),
            stickers: d
                .stickers
                .into_iter()
                .map(|x| DraftSticker {
                    id: x.id.to_vec(),
                    emoji: x.emoji,
                    description: x.description,
                    duration_ms: x.duration_ms,
                    has_sound: x.has_sound,
                    shortcodes: x.shortcodes,
                    width: x.width,
                    height: x.height,
                })
                .collect(),
            published_pack,
            published_link,
            unpublished_changes: d.unpublished_changes,
        }
    }
}

/// Everything the sticker tray shows.
#[data]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StickerShelf {
    /// Favorites, newest first.
    pub favorites: Vec<SavedSticker>,
    /// Sent lately, newest first.
    pub recent: Vec<SavedSticker>,
    /// The installed packs, in the tray's order.
    pub packs: Vec<PackInfo>,
    /// The packs being made, last changed first.
    pub drafts: Vec<DraftPack>,
}

impl From<core::StickerShelf> for StickerShelf {
    fn from(s: core::StickerShelf) -> Self {
        Self {
            favorites: s.favorites.into_iter().map(SavedSticker::from).collect(),
            recent: s.recent.into_iter().map(SavedSticker::from).collect(),
            packs: s.packs.into_iter().map(PackInfo::from).collect(),
            drafts: s.drafts.into_iter().map(DraftPack::from).collect(),
        }
    }
}

/// A pack as its sheet shows it.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackPreview {
    pub pack: PackInfo,
    /// Its link, to share.
    pub link: String,
    /// It is added on this device already.
    pub added: bool,
}

impl From<core::PackPreview> for PackPreview {
    fn from(p: core::PackPreview) -> Self {
        Self {
            pack: p.pack.into(),
            link: p.link,
            added: p.added,
        }
    }
}

/// What a pack card shows before the pack is opened.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackCard {
    /// The pack as its manifest says (its stickers' artwork isn't fetched).
    pub pack: PackInfo,
    /// Its cover's artwork, when it has one.
    pub cover: Option<Vec<u8>>,
    /// It is added on this device already.
    pub added: bool,
}

/// The sticker a message holds, for its menu.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageStickerInfo {
    pub sticker: StickerRef,
    pub origin: StickerOrigin,
    /// It is in favorites.
    pub favorite: bool,
    /// It has a sound ([`SongbirdCore::message_sticker_sound`]).
    pub has_sound: bool,
}

/// One frame the maker extracted from a video or Live Photo, cut out on the device.
#[data]
#[derive(Clone, PartialEq, Eq)]
pub struct StickerFrame {
    /// Straight (not premultiplied) RGBA, row by row: `width × height × 4` bytes.
    pub rgba: Vec<u8>,
    /// Pixels, 1 to 1024.
    pub width: u32,
    /// Pixels, 1 to 1024.
    pub height: u32,
    /// How long it shows, in milliseconds.
    pub delay_ms: u32,
}

impl std::fmt::Debug for StickerFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StickerFrame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("delay_ms", &self.delay_ms)
            .finish_non_exhaustive()
    }
}

impl From<StickerFrame> for core::StickerFrame {
    fn from(f: StickerFrame) -> Self {
        Self {
            rgba: f.rgba,
            width: f.width,
            height: f.height,
            delay_ms: f.delay_ms,
        }
    }
}

impl From<core::StickerFrame> for StickerFrame {
    fn from(f: core::StickerFrame) -> Self {
        Self {
            rgba: f.rgba,
            width: f.width,
            height: f.height,
            delay_ms: f.delay_ms,
        }
    }
}

/// How a clip plays: faster or slower (25 to 400; 100 as recorded), and forth and back.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StickerPlayback {
    pub speed_percent: u32,
    pub boomerang: bool,
}

impl From<StickerPlayback> for core::StickerPlayback {
    fn from(p: StickerPlayback) -> Self {
        Self {
            speed_percent: p.speed_percent,
            boomerang: p.boomerang,
        }
    }
}

/// Motion given to a still sticker: each loops and starts at rest.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StickerMotion {
    Bounce,
    Wiggle,
    Pulse,
    Spin,
    Shake,
    Float,
    Pop,
    Jelly,
}

impl From<StickerMotion> for core::StickerMotion {
    fn from(m: StickerMotion) -> Self {
        match m {
            StickerMotion::Bounce => Self::Bounce,
            StickerMotion::Wiggle => Self::Wiggle,
            StickerMotion::Pulse => Self::Pulse,
            StickerMotion::Spin => Self::Spin,
            StickerMotion::Shake => Self::Shake,
            StickerMotion::Float => Self::Float,
            StickerMotion::Pop => Self::Pop,
            StickerMotion::Jelly => Self::Jelly,
        }
    }
}

/// A sticker made: a 512 × 512 WebP, animated when `duration_ms` isn't 0.
#[data]
#[derive(Clone, PartialEq, Eq)]
pub struct MadeSticker {
    pub webp: Vec<u8>,
    pub duration_ms: u32,
}

impl std::fmt::Debug for MadeSticker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MadeSticker")
            .field("duration_ms", &self.duration_ms)
            .finish_non_exhaustive()
    }
}

impl From<core::MadeSticker> for MadeSticker {
    fn from(m: core::MadeSticker) -> Self {
        Self {
            webp: m.webp,
            duration_ms: m.duration_ms,
        }
    }
}

/// A checked sticker sound: `audio/mp4`, its metadata blanked.
#[data]
#[derive(Clone, PartialEq, Eq)]
pub struct StickerSound {
    pub m4a: Vec<u8>,
    pub duration_ms: u32,
}

impl std::fmt::Debug for StickerSound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StickerSound")
            .field("duration_ms", &self.duration_ms)
            .finish_non_exhaustive()
    }
}

/// A picker group, in order.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmojiGroup {
    Smileys,
    People,
    Animals,
    Food,
    Travel,
    Activities,
    Objects,
    Symbols,
    Flags,
}

impl From<core::emoji::catalogue::Group> for EmojiGroup {
    fn from(g: core::emoji::catalogue::Group) -> Self {
        use core::emoji::catalogue::Group as G;
        match g {
            G::Smileys => Self::Smileys,
            G::People => Self::People,
            G::Animals => Self::Animals,
            G::Food => Self::Food,
            G::Travel => Self::Travel,
            G::Activities => Self::Activities,
            G::Objects => Self::Objects,
            G::Symbols => Self::Symbols,
            G::Flags => Self::Flags,
        }
    }
}

/// A skin tone.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmojiTone {
    Default,
    Light,
    MediumLight,
    Medium,
    MediumDark,
    Dark,
}

impl From<EmojiTone> for core::emoji::catalogue::Tone {
    fn from(t: EmojiTone) -> Self {
        match t {
            EmojiTone::Default => Self::Default,
            EmojiTone::Light => Self::Light,
            EmojiTone::MediumLight => Self::MediumLight,
            EmojiTone::Medium => Self::Medium,
            EmojiTone::MediumDark => Self::MediumDark,
            EmojiTone::Dark => Self::Dark,
        }
    }
}

impl From<core::emoji::catalogue::Tone> for EmojiTone {
    fn from(t: core::emoji::catalogue::Tone) -> Self {
        use core::emoji::catalogue::Tone as T;
        match t {
            T::Default => Self::Default,
            T::Light => Self::Light,
            T::MediumLight => Self::MediumLight,
            T::Medium => Self::Medium,
            T::MediumDark => Self::MediumDark,
            T::Dark => Self::Dark,
        }
    }
}

/// One emoji of the picker's list.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiEntry {
    /// The emoji in its default tone.
    pub emoji: String,
    /// Its name in the asked language.
    pub name: String,
    pub group: EmojiGroup,
    /// It takes a skin tone ([`SongbirdCore::emoji_with_tone`]).
    pub tones: bool,
    /// The Unicode version it came in: hide it when the system's font can't draw it.
    pub version_major: u32,
    pub version_minor: u32,
}

impl From<core::emoji::catalogue::Entry> for EmojiEntry {
    fn from(e: core::emoji::catalogue::Entry) -> Self {
        Self {
            emoji: e.emoji.to_owned(),
            name: e.name,
            group: e.group.into(),
            tones: e.tones,
            version_major: e.version.0,
            version_minor: e.version.1,
        }
    }
}

/// An installed emoticon a composer can offer.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Emoticon {
    /// Its pack (16 bytes).
    pub pack: Vec<u8>,
    /// Its object in the pack.
    pub object: u32,
    /// The shortcode that matched, as `:name:`.
    pub shortcode: String,
    /// What it shows, for screen readers and wherever the picture can't show.
    pub description: String,
}

/// What a received animated sticker holds, checked before it plays.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StickerAnimation {
    pub frames: u32,
    pub duration_ms: u32,
}

/// The sticker tray's stream.
pub(crate) struct Streams {
    shelf: Arc<EventSubscription<StickerShelf>>,
}

impl Streams {
    pub(crate) fn new() -> Self {
        Self {
            shelf: Arc::new(EventSubscription::new(STREAM_BUFFER)),
        }
    }

    pub(crate) fn feed(&self, core: &core::Core) {
        feed_opened(
            core,
            core.sticker_shelf().changes(),
            &self.shelf,
            StickerShelf::from,
        );
    }
}

fn ids(v: Vec<Vec<u8>>, what: &str) -> Result<Vec<[u8; 16]>, CoreFailure> {
    v.iter().map(|x| id16(x, what)).collect()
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

/// A compressed, device-local animation.
#[data]
#[derive(Clone, PartialEq, Eq)]
pub struct LocalGif {
    pub id: String,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for LocalGif {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LocalGif { .. }")
    }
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
    /// Every emoji in the picker's order, named in `language` (the system's BCP 47 tag, like
    /// `ro-RO`; English when it isn't built in). Built in: nothing is fetched.
    pub fn emoji_catalogue(&self, language: String) -> Vec<EmojiEntry> {
        core::emoji::catalogue::catalogue(&language)
            .into_iter()
            .map(EmojiEntry::from)
            .collect()
    }

    /// Emoji whose name or words hold `query`, in `language` and in English, accents and case
    /// ignored, best first; at most `most` (up to 60).
    pub fn search_emoji(&self, query: String, language: String, most: u32) -> Vec<EmojiEntry> {
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        core::emoji::catalogue::search(&query, &language, most)
            .into_iter()
            .map(EmojiEntry::from)
            .collect()
    }

    /// `emoji` in `tone` (itself when it takes none).
    pub fn emoji_with_tone(&self, emoji: String, tone: EmojiTone) -> String {
        core::emoji::catalogue::with_tone(&emoji, tone.into())
    }

    /// The emoji this device used most, recent uses counting more: the reaction bar's and the
    /// pickers' "Frequently used". Reactions and sent texts count by themselves.
    pub async fn frequent_emoji(&self, most: u32) -> Result<Vec<String>, CoreFailure> {
        self.on_core(move |core| async move { core.frequent_emoji(most).await })
            .await
    }

    /// Counts a use of an emoji the core doesn't see used (one only inserted into a field).
    pub async fn note_emoji_used(&self, emoji: String) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.note_emoji_used(emoji).await })
            .await
    }

    /// Forgets the emoji used on this device.
    pub async fn forget_emoji_used(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.forget_emoji_used().await })
            .await
    }

    /// This device's skin tone.
    pub async fn emoji_tone(&self) -> Result<EmojiTone, CoreFailure> {
        self.on_core(|core| async move { core.emoji_tone().await })
            .await
            .map(EmojiTone::from)
    }

    /// Sets this device's skin tone.
    pub async fn set_emoji_tone(&self, tone: EmojiTone) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.set_emoji_tone(tone.into()).await })
            .await
    }

    /// The animation for a message that is exactly `text`, one emoji, as Lottie JSON
    /// (Google's Animated Noto Emoji, inside the app: nothing is fetched). Play it once
    /// when it arrives or is sent and again on a tap; rest, and with Reduce Motion or Low Power
    /// stay, on its first frame. `None`: draw the emoji still.
    pub fn animated_emoji(&self, text: String) -> Option<Vec<u8>> {
        core::emoji::animation(&text)
    }

    /// Whether [`SongbirdCore::animated_emoji`] has one for `text` (cheap, for lists).
    pub fn has_animated_emoji(&self, text: String) -> bool {
        core::emoji::has_animation(&text)
    }

    /// How many emoji `text` holds when it holds nothing else (0: it holds something else).
    /// Draw 1 to 3 of them larger than text: 1 largest, a step smaller each.
    pub fn only_emoji(&self, text: String) -> u32 {
        core::emoji::only_emoji(&text)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(0)
    }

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

    /// The pack being installed: objects done, of `total` (0 until known); both 0 when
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

    /// A frame that shows the whole picture as it always did.
    pub fn default_scene_frame(&self) -> SceneFrame {
        core::SceneFrame::default().into()
    }

    /// How strongly a scene shows when its frame says 0, in percent.
    pub fn default_scene_strength(&self) -> u8 {
        core::DEFAULT_PACK_STRENGTH
    }

    /// The most bytes one picture of a scene may have.
    pub fn max_scene_bytes(&self) -> u32 {
        u32::try_from(core::MAX_SCENE_BYTES).unwrap_or(u32::MAX)
    }

    /// The most bytes one live scene (a short muted video) may have.
    pub fn max_live_scene_bytes(&self) -> u32 {
        u32::try_from(core::MAX_LIVE_SCENE_BYTES).unwrap_or(u32::MAX)
    }

    /// The longest live scene, in seconds.
    pub fn max_live_scene_secs(&self) -> u32 {
        core::MAX_LIVE_SCENE_SECS
    }

    /// Makes a scene pack of `images` named `title` and installs it on this account's devices.
    pub async fn create_scene_pack(
        &self,
        title: String,
        images: Vec<SceneImage>,
    ) -> Result<PackInfo, CoreFailure> {
        let images = images.into_iter().map(Into::into).collect();
        self.on_core(|core| async move { core.create_scene_pack(title, images).await })
            .await
            .map(PackInfo::from)
    }

    /// Changes a scene pack this account made: `remove` (objects) go, `add` come after the
    /// rest, `title` renames it. The chats showing it move to the new version.
    pub async fn edit_scene_pack(
        &self,
        pack: Vec<u8>,
        title: Option<String>,
        remove: Vec<u32>,
        add: Vec<SceneImage>,
    ) -> Result<PackInfo, CoreFailure> {
        let pack = id16(&pack, "the pack")?;
        let add = add.into_iter().map(Into::into).collect();
        self.on_core(|core| async move { core.edit_scene_pack(pack, title, remove, add).await })
            .await
            .map(PackInfo::from)
    }

    /// Sets a photo (or a short video) as a chat's scene, framed by `frame`; with `for_both`
    /// the other person of a 1:1 chat sees it too.
    pub async fn scene_from_photo(
        &self,
        chat: Vec<u8>,
        image: SceneImage,
        frame: SceneFrame,
        for_both: bool,
    ) -> Result<PackInfo, CoreFailure> {
        let chat = id16(&chat, "the chat")?;
        self.on_core(move |core| async move {
            core.scene_from_photo(chat, image.into(), frame.into(), for_both)
                .await
        })
        .await
        .map(PackInfo::from)
    }

    /// Moves an installed pack up or down the picker.
    pub async fn move_pack(&self, pack: Vec<u8>, up: bool) -> Result<(), CoreFailure> {
        let pack = id16(&pack, "the pack")?;
        self.on_core(|core| async move { core.move_pack(pack, up).await })
            .await
    }

    /// Sends a text with pictures inside it: a keyboard's Genmoji or stickers among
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
        let chat = crate::send_target(&chat)?;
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

    /// Sends a sticker made on this device: a keyboard's sticker made from a photo, a
    /// Genmoji alone, or a keyboard's image on Android. `bytes` is a PNG or WebP up to 1 MiB;
    /// `description` says what it shows. Returns the message's id.
    pub async fn send_own_sticker(
        &self,
        chat: Vec<u8>,
        bytes: Vec<u8>,
        description: String,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = crate::send_target(&chat)?;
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
        let chat = crate::send_target(&chat)?;
        let pack = pack.map(|p| id16(&p, "the pack")).transpose()?;
        self.on_core(|core| async move { core.send_sticker(chat, pack, object).await })
            .await
            .map(|id| id.to_vec())
    }

    /// What the sticker tray shows now.
    pub fn sticker_shelf(&self) -> StickerShelf {
        self.core()
            .map(|c| StickerShelf::from(c.sticker_shelf().get()))
            .unwrap_or_default()
    }

    /// What the sticker tray shows, from now on.
    #[ffi_stream(item = StickerShelf)]
    pub fn sticker_shelf_states(&self) -> Arc<EventSubscription<StickerShelf>> {
        Arc::clone(&self.stickers.shelf)
    }

    /// Opens a pack from its link for its sheet, keeping nothing until
    /// [`SongbirdCore::add_previewed_pack`]. [`SongbirdCore::pack_install_progress`] follows it.
    pub async fn preview_pack(&self, link: String) -> Result<PackPreview, CoreFailure> {
        self.on_core(|core| async move { core.preview_pack(link).await })
            .await
            .map(PackPreview::from)
    }

    /// What a pack card shows: title, author, count and cover, two objects fetched at most.
    /// Use this for cards in a chat; [`SongbirdCore::preview_pack`] (the whole pack) only once
    /// the person opens it.
    pub async fn pack_card(&self, link: String) -> Result<PackCard, CoreFailure> {
        self.on_core(|core| async move { core.pack_card(link).await })
            .await
            .map(|c| PackCard {
                pack: c.pack.into(),
                cover: c.cover,
                added: c.added,
            })
    }

    /// Opens the pack a message's sticker comes from, for its sheet.
    pub async fn preview_pack_of_message(
        &self,
        author: Vec<u8>,
        id: Vec<u8>,
    ) -> Result<PackPreview, CoreFailure> {
        let author = id16(&author, "the author")?;
        let id = id16(&id, "the message")?;
        self.on_core(|core| async move { core.preview_pack_of_message(author, id).await })
            .await
            .map(PackPreview::from)
    }

    /// A sticker's artwork in a pack its sheet shows (opened or added).
    pub async fn preview_item(&self, pack: Vec<u8>, object: u32) -> Result<Vec<u8>, CoreFailure> {
        let pack = id16(&pack, "the pack")?;
        self.on_core(|core| async move { core.preview_item(pack, object).await })
            .await
    }

    /// Adds the pack a sheet shows, here and on the account's other devices.
    pub async fn add_previewed_pack(&self, pack: Vec<u8>) -> Result<PackInfo, CoreFailure> {
        let pack = id16(&pack, "the pack")?;
        self.on_core(|core| async move { core.add_previewed_pack(pack).await })
            .await
            .map(PackInfo::from)
    }

    /// An added pack's link, to share.
    pub async fn pack_link(&self, pack: Vec<u8>) -> Result<String, CoreFailure> {
        let pack = id16(&pack, "the pack")?;
        self.on_core(|core| async move { core.pack_link(pack).await })
            .await
    }

    /// Puts the added packs in this order (the tray's drag), on every device.
    pub async fn order_packs(&self, order: Vec<Vec<u8>>) -> Result<(), CoreFailure> {
        let order = ids(order, "the pack")?;
        self.on_core(|core| async move { core.order_packs(order).await })
            .await
    }

    /// The sticker a message holds: which one, where from, and whether it's a favorite.
    pub async fn message_sticker(
        &self,
        author: Vec<u8>,
        id: Vec<u8>,
    ) -> Result<MessageStickerInfo, CoreFailure> {
        let author = id16(&author, "the author")?;
        let id = id16(&id, "the message")?;
        self.on_core(|core| async move { core.message_sticker(author, id).await })
            .await
            .map(|m| MessageStickerInfo {
                sticker: m.key.into(),
                origin: m.origin.into(),
                favorite: m.favorite,
                has_sound: m.has_sound,
            })
    }

    /// Adds a message's sticker to favorites.
    pub async fn favorite_message_sticker(
        &self,
        author: Vec<u8>,
        id: Vec<u8>,
    ) -> Result<(), CoreFailure> {
        let author = id16(&author, "the author")?;
        let id = id16(&id, "the message")?;
        self.on_core(|core| async move { core.favorite_message_sticker(author, id).await })
            .await
    }

    /// Adds an added pack's sticker (or a built-in one, `pack` `None`) to favorites.
    pub async fn favorite_pack_sticker(
        &self,
        pack: Option<Vec<u8>>,
        object: u32,
    ) -> Result<(), CoreFailure> {
        let pack = pack.map(|p| id16(&p, "the pack")).transpose()?;
        self.on_core(|core| async move { core.favorite_pack_sticker(pack, object).await })
            .await
    }

    /// Takes a sticker out of favorites, on every device.
    pub async fn unfavorite_sticker(&self, sticker: StickerRef) -> Result<(), CoreFailure> {
        let key = core::StickerKey::try_from(sticker)?;
        self.on_core(|core| async move { core.unfavorite_sticker(key).await })
            .await
    }

    /// Takes a sticker out of recents.
    pub async fn remove_recent_sticker(&self, sticker: StickerRef) -> Result<(), CoreFailure> {
        let key = core::StickerKey::try_from(sticker)?;
        self.on_core(|core| async move { core.remove_recent_sticker(key).await })
            .await
    }

    /// Forgets every recent sticker.
    pub async fn clear_recent_stickers(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.clear_recent_stickers().await })
            .await
    }

    /// A saved sticker's artwork (fetched once when only its record synced here).
    pub async fn saved_sticker_art(&self, sticker: StickerRef) -> Result<Vec<u8>, CoreFailure> {
        let key = core::StickerKey::try_from(sticker)?;
        self.on_core(|core| async move { core.saved_sticker_art(key).await })
            .await
    }

    /// Sends a saved sticker (a favorite, a recent one). Returns the message's id.
    pub async fn send_saved_sticker(
        &self,
        chat: Vec<u8>,
        sticker: StickerRef,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = crate::send_target(&chat)?;
        let key = core::StickerKey::try_from(sticker)?;
        self.on_core(|core| async move { core.send_saved_sticker(chat, key).await })
            .await
            .map(|id| id.to_vec())
    }

    /// Makes frames the maker extracted from a video or Live Photo (each cut out on the device)
    /// into an animated sticker: at most 60 frames of one size up to 1024 pixels a
    /// side; the core trims, fits, keeps at most 15 frames a second and 10 s, and encodes a
    /// 512 × 512 animated WebP of at most 512 KiB.
    pub async fn make_animated_sticker(
        &self,
        frames: Vec<StickerFrame>,
        playback: StickerPlayback,
    ) -> Result<MadeSticker, CoreFailure> {
        let frames = frames.into_iter().map(Into::into).collect();
        self.on_core(
            |core| async move { core.make_animated_sticker(frames, playback.into()).await },
        )
        .await
        .map(Into::into)
    }

    /// Makes a picked file into a sticker: a GIF, APNG or animated WebP into an animated one,
    /// a PNG, WebP or JPEG into a still one (`duration_ms` 0).
    pub async fn import_sticker(
        &self,
        file: Vec<u8>,
        playback: StickerPlayback,
    ) -> Result<MadeSticker, CoreFailure> {
        self.on_core(|core| async move { core.import_sticker(file, playback.into()).await })
            .await
            .map(Into::into)
    }

    /// Gives a still sticker (or any picture) motion: a loop that starts at rest.
    pub async fn animate_sticker(
        &self,
        picture: Vec<u8>,
        motion: StickerMotion,
    ) -> Result<MadeSticker, CoreFailure> {
        self.on_core(|core| async move { core.animate_sticker(picture, motion.into()).await })
            .await
            .map(Into::into)
    }

    /// Checks a sound the maker recorded or took from a video (`audio/mp4`, AAC, at most 10 s;
    /// the maker records at most 5 s) and blanks its metadata.
    pub async fn check_sticker_sound(&self, sound: Vec<u8>) -> Result<StickerSound, CoreFailure> {
        self.on_core(|core| async move { core.check_sticker_sound(sound).await })
            .await
            .map(|s| StickerSound {
                m4a: s.m4a,
                duration_ms: s.duration_ms,
            })
    }

    /// Checks a sticker before it plays: `None` for a still one, its frames and loop for an
    /// animated one. An error means: show its emoji, never hand the file to a decoder.
    pub fn sticker_animation(
        &self,
        webp: Vec<u8>,
    ) -> Result<Option<StickerAnimation>, CoreFailure> {
        core::sticker_animation(&webp)
            .map(|a| {
                a.map(|a| StickerAnimation {
                    frames: a.frames,
                    duration_ms: a.duration_ms,
                })
            })
            .map_err(Into::into)
    }

    /// An animated sticker's frames as RGBA, for platforms that can't play animated WebP
    /// (Android 8): decoded in pure Rust within [`SongbirdCore::sticker_animation`]'s bounds.
    pub fn sticker_frames(&self, webp: Vec<u8>) -> Result<Vec<StickerFrame>, CoreFailure> {
        core::sticker_frames(&webp)
            .map(|f| f.into_iter().map(Into::into).collect())
            .map_err(Into::into)
    }

    /// Sends a sticker made on this device (still or animated) standing for `emoji`, with a
    /// sound beside it if it has one. Returns the message's id.
    pub async fn send_made_sticker(
        &self,
        chat: Vec<u8>,
        webp: Vec<u8>,
        description: String,
        emoji: String,
        sound: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = crate::send_target(&chat)?;
        self.on_core(move |core| async move {
            core.send_made_sticker(chat, webp, description, emoji, sound)
                .await
        })
        .await
        .map(|id| id.to_vec())
    }

    /// Adds a sticker made by the calls above (or [`SongbirdCore::make_sticker`]) to a pack
    /// being made, with a sound if it has one. Returns its id in the pack.
    pub async fn add_made_to_draft(
        &self,
        draft: Vec<u8>,
        webp: Vec<u8>,
        sound: Option<Vec<u8>>,
        emoji: Vec<String>,
        description: String,
    ) -> Result<Vec<u8>, CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        self.on_core(move |core| async move {
            core.add_made_to_draft(draft, webp, sound, emoji, description)
                .await
        })
        .await
        .map(|id| id.to_vec())
    }

    /// Gives a sticker in a pack being made a sound, or takes it away (`None`).
    pub async fn set_draft_sticker_sound(
        &self,
        draft: Vec<u8>,
        sticker: Vec<u8>,
        sound: Option<Vec<u8>>,
    ) -> Result<(), CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        let sticker = id16(&sticker, "the sticker")?;
        self.on_core(move |core| async move {
            core.set_draft_sticker_sound(draft, sticker, sound).await
        })
        .await
    }

    /// The sound of a sticker in a pack being made.
    pub async fn draft_sticker_sound(
        &self,
        draft: Vec<u8>,
        sticker: Vec<u8>,
    ) -> Result<Vec<u8>, CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        let sticker = id16(&sticker, "the sticker")?;
        self.on_core(move |core| async move { core.draft_sticker_sound(draft, sticker).await })
            .await
    }

    /// A saved sticker's sound.
    pub async fn saved_sticker_sound(&self, sticker: StickerRef) -> Result<Vec<u8>, CoreFailure> {
        let key = core::StickerKey::try_from(sticker)?;
        self.on_core(move |core| async move { core.saved_sticker_sound(key).await })
            .await
    }

    /// A sticker message's sound, checked before it plays.
    pub async fn message_sticker_sound(
        &self,
        author: Vec<u8>,
        id: Vec<u8>,
    ) -> Result<Vec<u8>, CoreFailure> {
        let author = id16(&author, "the author")?;
        let id = id16(&id, "the message")?;
        self.on_core(move |core| async move { core.message_sticker_sound(author, id).await })
            .await
    }

    /// The sound of a sticker in an added pack.
    pub async fn pack_sticker_sound(
        &self,
        pack: Vec<u8>,
        object: u32,
    ) -> Result<Vec<u8>, CoreFailure> {
        let pack = id16(&pack, "the pack")?;
        self.on_core(move |core| async move { core.pack_sticker_sound(pack, object).await })
            .await
    }

    /// Adds a recent sticker to favorites, its artwork and sound kept.
    pub async fn favorite_saved_sticker(&self, sticker: StickerRef) -> Result<(), CoreFailure> {
        let key = core::StickerKey::try_from(sticker)?;
        self.on_core(move |core| async move { core.favorite_saved_sticker(key).await })
            .await
    }

    /// Makes a picture (PNG, WebP or JPEG, as the editor drew it) into a sticker exactly as it
    /// would go into a pack: a 512 × 512 WebP, trimmed and centred, nothing of the file kept.
    pub async fn make_sticker(&self, picture: Vec<u8>) -> Result<Vec<u8>, CoreFailure> {
        self.on_core(|core| async move { core.make_sticker(picture).await })
            .await
    }

    /// Starts a pack of `kind`: stickers, a chat scene or emoticons. Returns its id.
    pub async fn create_draft_of(
        &self,
        kind: PackKind,
        title: String,
        author: String,
    ) -> Result<Vec<u8>, CoreFailure> {
        self.on_core(|core| async move { core.create_draft_of(kind.into(), title, author).await })
            .await
            .map(|id| id.to_vec())
    }

    /// Adds a photo to a chat scene being made (turned upright, fitted to a phone's screen,
    /// nothing of the file kept). Returns its id in the pack.
    pub async fn add_scene_to_draft(
        &self,
        draft: Vec<u8>,
        picture: Vec<u8>,
        description: String,
    ) -> Result<Vec<u8>, CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        self.on_core(move |core| async move {
            core.add_scene_to_draft(draft, picture, description).await
        })
        .await
        .map(|id| id.to_vec())
    }

    /// Adds a picture to an emoticon pack being made, named by `shortcodes` (`wave` or
    /// `:wave:`; 1 to 8, unique in the pack). Returns its id in the pack.
    pub async fn add_emoticon_to_draft(
        &self,
        draft: Vec<u8>,
        picture: Vec<u8>,
        shortcodes: Vec<String>,
        description: String,
    ) -> Result<Vec<u8>, CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        self.on_core(move |core| async move {
            core.add_emoticon_to_draft(draft, picture, shortcodes, description)
                .await
        })
        .await
        .map(|id| id.to_vec())
    }

    /// Changes an emoticon's names and description in a pack being made.
    pub async fn update_draft_emoticon(
        &self,
        draft: Vec<u8>,
        emoticon: Vec<u8>,
        shortcodes: Vec<String>,
        description: String,
    ) -> Result<(), CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        let emoticon = id16(&emoticon, "the emoticon")?;
        self.on_core(move |core| async move {
            core.update_draft_emoticon(draft, emoticon, shortcodes, description)
                .await
        })
        .await
    }

    /// Changes a scene's description in a pack being made.
    pub async fn update_draft_scene(
        &self,
        draft: Vec<u8>,
        scene: Vec<u8>,
        description: String,
    ) -> Result<(), CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        let scene = id16(&scene, "the scene")?;
        self.on_core(
            move |core| async move { core.update_draft_scene(draft, scene, description).await },
        )
        .await
    }

    /// Installed emoticons whose shortcode holds `query` (what follows a typed `:`), those
    /// starting with it first; at most 24. Insert one into the text as a picture
    /// ([`SongbirdCore::pack_item`] for its art, its description for its words).
    pub async fn emoticons(&self, query: String) -> Result<Vec<Emoticon>, CoreFailure> {
        self.on_core(move |core| async move { core.emoticons(query).await })
            .await
            .map(|all| {
                all.into_iter()
                    .map(|e| Emoticon {
                        pack: e.pack.to_vec(),
                        object: e.object,
                        shortcode: e.shortcode,
                        description: e.description,
                    })
                    .collect()
            })
    }

    /// Starts a pack. Returns its id.
    pub async fn create_draft(
        &self,
        title: String,
        author: String,
    ) -> Result<Vec<u8>, CoreFailure> {
        self.on_core(|core| async move { core.create_draft(title, author).await })
            .await
            .map(|id| id.to_vec())
    }

    /// A pack being made.
    pub async fn draft(&self, draft: Vec<u8>) -> Result<DraftPack, CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        self.on_core(|core| async move { core.draft(draft).await })
            .await
            .map(DraftPack::from)
    }

    /// Renames a pack being made, names its author and picks its cover.
    pub async fn describe_draft(
        &self,
        draft: Vec<u8>,
        title: String,
        author: String,
        cover: Option<Vec<u8>>,
    ) -> Result<(), CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        let cover = cover.map(|c| id16(&c, "the sticker")).transpose()?;
        self.on_core(|core| async move { core.describe_draft(draft, title, author, cover).await })
            .await
    }

    /// Adds a picture to a pack being made (made into a sticker first). Returns its id.
    pub async fn add_picture_to_draft(
        &self,
        draft: Vec<u8>,
        picture: Vec<u8>,
        emoji: Vec<String>,
        description: String,
    ) -> Result<Vec<u8>, CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        self.on_core(|core| async move {
            core.add_picture_to_draft(draft, picture, emoji, description)
                .await
        })
        .await
        .map(|id| id.to_vec())
    }

    /// Adds a saved sticker to a pack being made. Returns its id.
    pub async fn add_saved_to_draft(
        &self,
        draft: Vec<u8>,
        sticker: StickerRef,
    ) -> Result<Vec<u8>, CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        let key = core::StickerKey::try_from(sticker)?;
        self.on_core(|core| async move { core.add_saved_to_draft(draft, key).await })
            .await
            .map(|id| id.to_vec())
    }

    /// Adds a message's sticker to a pack being made. Returns its id.
    pub async fn add_message_sticker_to_draft(
        &self,
        draft: Vec<u8>,
        author: Vec<u8>,
        id: Vec<u8>,
    ) -> Result<Vec<u8>, CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        let author = id16(&author, "the author")?;
        let id = id16(&id, "the message")?;
        self.on_core(
            |core| async move { core.add_message_sticker_to_draft(draft, author, id).await },
        )
        .await
        .map(|id| id.to_vec())
    }

    /// Changes a sticker's emoji and description in a pack being made.
    pub async fn update_draft_sticker(
        &self,
        draft: Vec<u8>,
        sticker: Vec<u8>,
        emoji: Vec<String>,
        description: String,
    ) -> Result<(), CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        let sticker = id16(&sticker, "the sticker")?;
        self.on_core(|core| async move {
            core.update_draft_sticker(draft, sticker, emoji, description)
                .await
        })
        .await
    }

    /// Takes a sticker out of a pack being made.
    pub async fn remove_draft_sticker(
        &self,
        draft: Vec<u8>,
        sticker: Vec<u8>,
    ) -> Result<(), CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        let sticker = id16(&sticker, "the sticker")?;
        self.on_core(|core| async move { core.remove_draft_sticker(draft, sticker).await })
            .await
    }

    /// Puts a pack being made's stickers in this order (each named once).
    pub async fn order_draft_stickers(
        &self,
        draft: Vec<u8>,
        order: Vec<Vec<u8>>,
    ) -> Result<(), CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        let order = ids(order, "the sticker")?;
        self.on_core(|core| async move { core.order_draft_stickers(draft, order).await })
            .await
    }

    /// A sticker's artwork in a pack being made.
    pub async fn draft_sticker_art(
        &self,
        draft: Vec<u8>,
        sticker: Vec<u8>,
    ) -> Result<Vec<u8>, CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        let sticker = id16(&sticker, "the sticker")?;
        self.on_core(|core| async move { core.draft_sticker_art(draft, sticker).await })
            .await
    }

    /// Forgets a pack being made (a shared version stays added and on the server).
    pub async fn delete_draft(&self, draft: Vec<u8>) -> Result<(), CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        self.on_core(|core| async move { core.delete_draft(draft).await })
            .await
    }

    /// Sends a sticker of a pack being made, before it's shared. Returns the message's id.
    pub async fn send_draft_sticker(
        &self,
        chat: Vec<u8>,
        draft: Vec<u8>,
        sticker: Vec<u8>,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = crate::send_target(&chat)?;
        let draft = id16(&draft, "the pack")?;
        let sticker = id16(&sticker, "the sticker")?;
        self.on_core(|core| async move { core.send_draft_sticker(chat, draft, sticker).await })
            .await
            .map(|id| id.to_vec())
    }

    /// Shares a pack being made: published with a new link, added on every device. Returns
    /// the link.
    pub async fn publish_draft(&self, draft: Vec<u8>) -> Result<String, CoreFailure> {
        let draft = id16(&draft, "the pack")?;
        self.on_core(|core| async move { core.publish_draft(draft).await })
            .await
    }

    /// Deletes a pack this account made from the server: nobody can add it from then on.
    pub async fn delete_pack_from_server(&self, pack: Vec<u8>) -> Result<(), CoreFailure> {
        let pack = id16(&pack, "the pack")?;
        self.on_core(|core| async move { core.delete_pack_from_server(pack).await })
            .await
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

    /// Read a shelf (no id), remove a GIF (empty bytes), clear (both empty),
    /// or move an animation to the front. Bound to the initiating account.
    pub async fn gif_shelf(
        &self,
        account: Vec<u8>,
        favorites: bool,
        id: Option<String>,
        bytes: Vec<u8>,
    ) -> Result<Vec<LocalGif>, CoreFailure> {
        let owner = id16(&account, "the account")?;
        self.on_core(|core| async move {
            core.gif_shelf(owner, favorites, id.map(|id| (id, bytes)))
                .await
        })
        .await
        .map(|items| {
            items
                .into_iter()
                .map(|g| LocalGif {
                    id: g.id,
                    bytes: g.bytes,
                })
                .collect()
        })
    }

    /// A GIF file or still frame, from a path [`SongbirdCore::gifs`] gave.
    pub async fn gif_file(&self, path: String) -> Result<Vec<u8>, CoreFailure> {
        self.on_core(|core| async move { core.gif_file(path).await })
            .await
    }
}

#[cfg(test)]
mod tests {
    use boltffi::__private::wire::WireEncode;

    use super::SceneFrame;

    /// The bindings read a `SceneFrame` field by field; BoltFFI writes its memory. They agree
    /// only while the record has no padding, which this keeps true.
    #[test]
    fn a_scene_frame_is_written_as_the_bindings_read_it() {
        let frame = SceneFrame {
            x: 0x0102,
            y: 0x0304,
            zoom: 0x0506,
            strength: 0x0708,
        };
        let mut buf = [0_u8; 16];
        let written = frame.encode_to(&mut buf);
        assert_eq!(written, frame.wire_size());
        assert_eq!(
            buf.get(..written),
            Some(&[2, 1, 4, 3, 6, 5, 8, 7][..]),
            "x, y, zoom and strength, little-endian, nothing between"
        );
    }
}
