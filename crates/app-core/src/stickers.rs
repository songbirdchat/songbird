//! Favorites, recents and packs being made (D-0328).
//!
//! - **A sticker's identity** ([`StickerKey`]) is its pack and object number; a sticker of no
//!   pack (made on a phone, D-0323) has the all-zero pack and is told apart by its artwork's
//!   hash, so saving the same picture twice keeps one.
//! - **Favorites and recents** keep the artwork beside the sticker, so they show and send with
//!   nothing installed. Recents keep the newest [`MAX_RECENT`], favorites at most
//!   [`MAX_FAVORITES`].
//! - **A pack being made** ([`Draft`]) holds stickers already made into [`crate::sticker_art`]'s
//!   WebP; publishing it ([`crate::messenger::Messenger::publish_draft`]) encrypts and uploads
//!   every object, and keeps the delete token.

use zeroize::Zeroizing;

use crate::inline::OWN_PACK_ID;
use crate::packs::{BUILTIN_PACK_ID, BUILTIN_PACK_KEY};

/// The most favorites kept.
pub const MAX_FAVORITES: usize = 200;
/// How many recent stickers are kept.
pub const MAX_RECENT: usize = 30;
/// The largest artwork kept with a favorite or recent sticker. A sticker made here is at most
/// 1 MiB and WhatsApp's at most 500 KB, while a hostile pack's objects may reach 16 MiB: 200
/// favorites of those would fill the phone.
pub const MAX_SAVED_ART: usize = 2 << 20;
/// The most stickers in a pack made here (the format allows more; a tray row stays usable).
pub const MAX_DRAFT_STICKERS: usize = 60;
/// The most packs being made at once.
pub const MAX_DRAFTS: usize = 50;
/// The most emoji a sticker made here stands for (WhatsApp's bound).
pub const MAX_STICKER_EMOJI: usize = 3;
/// The longest emoji, in bytes (the format's bound).
pub const MAX_EMOJI_BYTES: usize = 32;
/// The longest pack title or author, in bytes (the format's bound).
pub const MAX_TITLE: usize = 128;
/// The most backgrounds in a chat scene made here (D-0331).
pub const MAX_DRAFT_SCENES: usize = 10;
/// The most emoticons in a pack made here (the format holds 200 objects).
pub const MAX_DRAFT_EMOTICONS: usize = 150;
/// The most shortcodes an emoticon is typed by (the format's bound).
pub const MAX_SHORTCODES: usize = 8;

/// The most items a pack of `kind` made here holds.
#[must_use]
pub fn most_items(kind: songbird_content::pack::Kind) -> usize {
    use songbird_content::pack::Kind;
    match kind {
        Kind::Scene => MAX_DRAFT_SCENES,
        Kind::Emoticons => MAX_DRAFT_EMOTICONS,
        _ => MAX_DRAFT_STICKERS,
    }
}

/// Which list a saved sticker is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SavedList {
    /// Kept on purpose.
    Favorites,
    /// Sent lately.
    Recent,
}

/// A sticker, wherever it comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StickerKey {
    /// Its pack (all zeros for a sticker of no pack).
    pub pack: [u8; 16],
    /// Its object number in the pack (the place in the built-in pack; 0 for no pack).
    pub object: u32,
    /// For a sticker of no pack: the first 16 bytes of its artwork's SHA-256; else zeros.
    pub art: [u8; 16],
}

impl StickerKey {
    /// A pack's sticker.
    #[must_use]
    pub fn in_pack(pack: [u8; 16], object: u32) -> Self {
        Self {
            pack,
            object,
            art: [0; 16],
        }
    }

    /// A sticker of no pack, known by its artwork.
    #[must_use]
    pub fn of_art(art: &[u8]) -> Self {
        let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, art);
        let mut id = [0u8; 16];
        id.copy_from_slice(digest.as_ref().get(..16).unwrap_or(&[0; 16]));
        Self {
            pack: OWN_PACK_ID,
            object: 0,
            art: id,
        }
    }

    /// Where it comes from.
    #[must_use]
    pub fn origin(&self) -> Origin {
        if self.pack == OWN_PACK_ID {
            Origin::NoPack
        } else if self.pack == BUILTIN_PACK_ID {
            Origin::Builtin
        } else {
            Origin::Pack
        }
    }
}

/// Where a sticker comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The built-in pack: an emoji each device draws.
    Builtin,
    /// A pack anyone with its key can open.
    Pack,
    /// Made on a phone and in no pack: its artwork is all there is.
    NoPack,
}

/// A sticker in favorites or recents.
#[derive(Clone, PartialEq, Eq)]
pub struct Saved {
    /// Which sticker.
    pub key: StickerKey,
    /// Its pack's key (all zeros for the built-in pack and for no pack).
    pub pack_key: Zeroizing<[u8; 32]>,
    /// The emoji it stands for (the built-in sticker's own emoji).
    pub emoji: String,
    /// What it shows, for screen readers.
    pub description: String,
    /// Its artwork's media type (empty for the built-in pack).
    pub content_type: String,
    /// Whether its artwork is on this device (a favorite synced from another device may wait
    /// for its artwork).
    pub has_art: bool,
    /// Whether it has a sound kept on this device (D-0329).
    pub has_sound: bool,
    /// When it was saved or last sent (this device's clock).
    pub at_ms: u64,
}

impl Saved {
    /// A built-in sticker.
    #[must_use]
    pub fn builtin(index: u32, emoji: &str, at_ms: u64) -> Self {
        Self {
            key: StickerKey::in_pack(BUILTIN_PACK_ID, index),
            pack_key: Zeroizing::new(BUILTIN_PACK_KEY),
            emoji: emoji.to_owned(),
            description: String::new(),
            content_type: String::new(),
            has_art: false,
            has_sound: false,
            at_ms,
        }
    }
}

impl std::fmt::Debug for Saved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Saved")
            .field("key", &self.key)
            .field("has_art", &self.has_art)
            .finish_non_exhaustive()
    }
}

/// A sticker (or scene, or emoticon) in a pack being made.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DraftItem {
    /// Its own id in the draft (random).
    pub id: [u8; 16],
    /// The emoji it stands for (1 to [`MAX_STICKER_EMOJI`]).
    pub emoji: Vec<String>,
    /// What it shows, for screen readers.
    pub description: String,
    /// An animated sticker's loop, in milliseconds; 0 for a still one (D-0329).
    pub duration_ms: u32,
    /// It has a sound (D-0329).
    pub has_sound: bool,
    /// An emoticon's shortcodes, as `:name:` (1 to [`MAX_SHORTCODES`]; none for the others).
    pub shortcodes: Vec<String>,
    /// A scene's pixels (stickers and emoticons are square, of their kind's side).
    pub width: u32,
    /// A scene's pixels.
    pub height: u32,
}

/// The version of a pack being made that is on the server.
#[derive(Clone, PartialEq, Eq)]
pub struct Published {
    /// Its pack ID.
    pub pack: [u8; 16],
    /// Its pack key.
    pub key: Zeroizing<[u8; 32]>,
    /// Its delete token.
    pub token: Zeroizing<[u8; 32]>,
    /// The draft's own time ([`Draft::updated_ms`]) when this version was made.
    pub at_ms: u64,
}

impl std::fmt::Debug for Published {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Published { .. }")
    }
}

/// A pack being made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// Its id on this device (not the pack ID it gets when published).
    pub id: [u8; 16],
    /// What it is: stickers, a chat scene or emoticons (D-0331).
    pub kind: songbird_content::pack::Kind,
    /// Its title.
    pub title: String,
    /// Who made it, as they wish to be named (empty: nobody named).
    pub author: String,
    /// The sticker shown for the pack (the first while none is chosen).
    pub cover: Option<[u8; 16]>,
    /// Its stickers, in order.
    pub items: Vec<DraftItem>,
    /// When it last changed (this device's clock).
    pub updated_ms: u64,
    /// Its newest published version, if any.
    pub published: Option<Published>,
}

/// Why a sticker's emoji or a pack's words were refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CheckStickerError {
    /// No emoji, or more than [`MAX_STICKER_EMOJI`], or one empty or too long.
    #[error("a sticker stands for 1 to 3 emoji")]
    Emoji,
    /// A description longer than the format allows.
    #[error("the description is too long")]
    Description,
    /// A title or author longer than [`MAX_TITLE`] bytes.
    #[error("the name is too long")]
    Title,
    /// An emoticon with no shortcode, more than [`MAX_SHORTCODES`], or one that isn't a name.
    #[error("an emoticon has 1 to 8 names, like :wave:")]
    Shortcodes,
}

/// Checks a sticker's emoji and description against the pack format's bounds.
///
/// # Errors
/// [`CheckStickerError`] naming what is out of bounds.
pub fn check_item(emoji: &[String], description: &str) -> Result<(), CheckStickerError> {
    let emoji_ok = (1..=MAX_STICKER_EMOJI).contains(&emoji.len())
        && emoji
            .iter()
            .all(|e| !e.trim().is_empty() && e.len() <= MAX_EMOJI_BYTES);
    if !emoji_ok {
        return Err(CheckStickerError::Emoji);
    }
    if description.len() > songbird_content::pack::MAX_DESCRIPTION {
        return Err(CheckStickerError::Description);
    }
    Ok(())
}

/// Checks an item's words for a pack of `kind`: a sticker stands for 1 to 3 emoji; an emoticon
/// has 1 to [`MAX_SHORTCODES`] shortcodes (already as [`crate::pack_art::shortcode`] keeps them)
/// and up to 3 emoji; a scene has up to 3 emoji. Each has a description in bounds.
///
/// # Errors
/// [`CheckStickerError`] naming what is out of bounds.
pub fn check_item_of(
    kind: songbird_content::pack::Kind,
    emoji: &[String],
    shortcodes: &[String],
    description: &str,
) -> Result<(), CheckStickerError> {
    use songbird_content::pack::Kind;
    match kind {
        Kind::Emoticons | Kind::Scene => {
            let emoji_ok = emoji.len() <= MAX_STICKER_EMOJI
                && emoji
                    .iter()
                    .all(|e| !e.trim().is_empty() && e.len() <= MAX_EMOJI_BYTES);
            if !emoji_ok {
                return Err(CheckStickerError::Emoji);
            }
            if description.len() > songbird_content::pack::MAX_DESCRIPTION {
                return Err(CheckStickerError::Description);
            }
        }
        _ => check_item(emoji, description)?,
    }
    let names_ok = if kind == Kind::Emoticons {
        (1..=MAX_SHORTCODES).contains(&shortcodes.len())
            && shortcodes
                .iter()
                .all(|s| crate::pack_art::shortcode(s).as_deref() == Some(s.as_str()))
    } else {
        shortcodes.is_empty()
    };
    if names_ok {
        Ok(())
    } else {
        Err(CheckStickerError::Shortcodes)
    }
}

/// Checks a pack's title and author.
///
/// # Errors
/// [`CheckStickerError::Title`].
pub fn check_words(title: &str, author: &str) -> Result<(), CheckStickerError> {
    if title.len() > MAX_TITLE || author.len() > MAX_TITLE {
        return Err(CheckStickerError::Title);
    }
    Ok(())
}

/// A line of words as kept: one line, trimmed, cut at a character boundary to `most` bytes.
#[must_use]
pub fn one_line(raw: &str, most: usize) -> String {
    let flat: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut out = String::new();
    for c in flat.trim().chars() {
        if out.len() + c.len_utf8() > most {
            break;
        }
        out.push(c);
    }
    out.trim_end().to_owned()
}

/// 32 random bytes.
fn random32() -> Result<Zeroizing<[u8; 32]>, crate::Error> {
    let mut b = Zeroizing::new([0u8; 32]);
    aws_lc_rs::rand::fill(&mut b[..]).map_err(|_| crate::Error::Random)?;
    Ok(b)
}

/// Encrypts one pack object (its plaintext exactly as given) under its object key.
fn seal_object(
    pack_key: &[u8; 32],
    n: u16,
    plain: &[u8],
) -> Result<(Vec<u8>, [u8; songbird_content::attachment::DIGEST_LEN]), crate::Error> {
    use songbird_content::attachment::{self, Suite};
    let key =
        songbird_content::pack::object_key(pack_key, n).map_err(|_| crate::Error::Malformed)?;
    let (_, salt) = attachment::fresh().map_err(|_| crate::Error::Random)?;
    let len = u64::try_from(plain.len()).map_err(|_| crate::Error::Malformed)?;
    let mut out = Vec::new();
    let digest = attachment::encrypt(Suite::DEFAULT, &key, &salt, len, &mut &plain[..], &mut out)
        .map_err(|_| crate::Error::Malformed)?;
    Ok((out, digest))
}

/// A pack made ready to upload: its objects (the manifest first) and its manifest's encoding.
struct Sealed {
    objects: Vec<Vec<u8>>,
    manifest: Vec<u8>,
    assets: Vec<(u32, Vec<u8>)>,
}

impl std::fmt::Debug for Sealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sealed")
            .field("objects", &self.objects.len())
            .finish_non_exhaustive()
    }
}

/// Builds and encrypts a pack from a draft and its artwork (in the draft's order).
/// A sticker of a pack being made, ready to seal: its artwork and its sound.
type DraftArt = (Zeroizing<Vec<u8>>, Option<Zeroizing<Vec<u8>>>);

fn seal_pack(
    draft: &Draft,
    art: Vec<DraftArt>,
    pack_key: &[u8; 32],
) -> Result<Sealed, crate::Error> {
    use songbird_content::pack::{Item, Kind, Manifest};
    let mut objects = Vec::with_capacity(art.len() + 1);
    let mut items = Vec::with_capacity(art.len());
    let mut assets = Vec::with_capacity(art.len());
    let mut cover = 1;
    // Stickers are objects 1 to n, in order; their sounds follow (D-0329).
    let mut next_sound = draft.items.len() + 1;
    let mut sounds = Vec::new();
    for (i, (item, (bytes, sound))) in draft.items.iter().zip(art).enumerate() {
        let n = u16::try_from(i + 1).map_err(|_| crate::Error::Malformed)?;
        let (ct, digest) = seal_object(pack_key, n, &bytes)?;
        objects.push(ct);
        if draft.cover == Some(item.id) {
            cover = u32::from(n);
        }
        let sound_object = match sound {
            None => 0,
            Some(s) => {
                let m = u16::try_from(next_sound).map_err(|_| crate::Error::Malformed)?;
                next_sound += 1;
                let checked = crate::sticker_sound::clean(&s)?;
                sounds.push((m, checked));
                u32::from(m)
            }
        };
        let (width, height) = match draft.kind {
            Kind::Scene => (item.width, item.height),
            Kind::Emoticons => (
                crate::pack_art::EMOTICON_SIDE,
                crate::pack_art::EMOTICON_SIDE,
            ),
            _ => (crate::sticker_art::SIDE, crate::sticker_art::SIDE),
        };
        items.push(Item {
            duration_ms: item.duration_ms,
            sound: sound_object,
            object: u32::from(n),
            content_type: crate::sticker_art::CONTENT_TYPE.to_owned(),
            size: u64::try_from(bytes.len()).map_err(|_| crate::Error::Malformed)?,
            digest: digest.to_vec(),
            emoji: item.emoji.clone(),
            shortcodes: item.shortcodes.clone(),
            width,
            height,
            description: item.description.clone(),
        });
        assets.push((u32::from(n), bytes.to_vec()));
    }
    for (m, sound) in sounds {
        let (ct, digest) = seal_object(pack_key, m, &sound.m4a)?;
        objects.push(ct);
        items.push(Item {
            object: u32::from(m),
            content_type: crate::sticker_sound::CONTENT_TYPE.to_owned(),
            size: u64::try_from(sound.m4a.len()).map_err(|_| crate::Error::Malformed)?,
            digest: digest.to_vec(),
            duration_ms: sound.duration_ms,
            ..Item::default()
        });
        assets.push((u32::from(m), sound.m4a));
    }
    let manifest = Manifest {
        version: 1,
        kind: draft.kind.into(),
        title: draft.title.clone(),
        author: draft.author.clone(),
        cover,
        items,
    };
    let mut plain = manifest.seal().map_err(|_| crate::Error::Malformed)?;
    // Padded like any attachment (PROTOCOL §7.1), so a manifest's size says little about its
    // words; readers check the padding is zeros.
    let padded = songbird_proto::media::padme(
        u64::try_from(plain.len()).map_err(|_| crate::Error::Malformed)?,
    );
    plain.resize(
        usize::try_from(padded).map_err(|_| crate::Error::Malformed)?,
        0,
    );
    let (manifest_ct, _) = seal_object(pack_key, 0, &plain)?;
    objects.insert(0, manifest_ct);
    Ok(Sealed {
        objects,
        manifest: prost::Message::encode_to_vec(&manifest),
        assets,
    })
}

impl<N: crate::messenger::Net> crate::messenger::Messenger<N> {
    /// Publishes a pack being made (PROTOCOL §7.4): a new pack key and delete token, every
    /// object encrypted and uploaded, the pack completed (from then on the server links it to no
    /// account), then kept here as an added pack of this account's, in the place of the
    /// version before it. The version before stays on the server for the stickers already sent.
    ///
    /// # Errors
    /// [`crate::Error::Malformed`] for a draft that is gone, empty or untitled;
    /// [`crate::Error::Server`] (429: past the plan's packs this month); network errors.
    pub async fn publish_draft(
        &mut self,
        draft: &[u8; 16],
    ) -> Result<crate::packs::Pack, crate::Error> {
        use crate::Error;
        let d = self.store.draft(draft)?.ok_or(Error::Malformed)?;
        if d.items.is_empty() || d.title.trim().is_empty() {
            return Err(Error::Malformed);
        }
        let art = d
            .items
            .iter()
            .map(|i| {
                let art = self
                    .store
                    .draft_item_art(draft, &i.id)?
                    .ok_or(Error::Malformed)?;
                Ok((art, self.store.draft_item_sound(draft, &i.id)?))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let key = random32()?;
        let token = random32()?;
        let sealed = seal_pack(&d, art, &key)?;
        let sizes: Vec<usize> = sealed.objects.iter().map(Vec::len).collect();
        let token_hash = crate::messenger::hex(
            aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, &token[..]).as_ref(),
        );
        let body = serde_json::json!({ "sizes": sizes, "token": token_hash });
        let (status, answer) = self
            .net
            .api("POST", "/v1/packs", body.to_string().into_bytes())
            .await?;
        if status != 201 {
            return Err(Error::Server(status));
        }
        let id: [u8; 16] = serde_json::from_slice::<serde_json::Value>(&answer)
            .ok()
            .and_then(|v| v.get("pack")?.as_str().map(str::to_owned))
            .and_then(|h| crate::messenger::unhex(&h).ok())
            .ok_or(Error::Malformed)?;
        let hex_id = crate::messenger::hex(&id);
        for (n, object) in sealed.objects.into_iter().enumerate() {
            let (status, _) = self
                .net
                .upload("PUT", &format!("/v1/packs/{hex_id}/{n}"), object)
                .await?;
            if status != 201 {
                return Err(Error::Server(status));
            }
        }
        let (status, _) = self
            .net
            .api("POST", &format!("/v1/packs/{hex_id}/complete"), Vec::new())
            .await?;
        if status != 201 {
            return Err(Error::Server(status));
        }
        let before = d.published.as_ref().map(|p| p.pack);
        let order: Vec<[u8; 16]> = self
            .store
            .packs()?
            .into_iter()
            .map(|(p, ..)| if Some(p) == before { id } else { p })
            .collect();
        self.store
            .put_pack(&id, &key, &sealed.manifest, &sealed.assets)?;
        self.store.set_pack_token(&id, &token)?;
        if let Some(old) = before {
            self.store.remove_pack(&old)?;
            self.store.order_packs(&order)?;
        }
        self.store
            .publish_draft(draft, &id, &key, &token, d.updated_ms)?;
        self.packs()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or(Error::Storage)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]
    use super::*;

    #[test]
    fn keys_tell_where_a_sticker_comes_from() {
        assert_eq!(
            StickerKey::in_pack(BUILTIN_PACK_ID, 3).origin(),
            Origin::Builtin
        );
        assert_eq!(StickerKey::in_pack([7; 16], 3).origin(), Origin::Pack);
        let a = StickerKey::of_art(b"one picture");
        assert_eq!(a.origin(), Origin::NoPack);
        assert_eq!(
            a,
            StickerKey::of_art(b"one picture"),
            "the same art, the same sticker"
        );
        assert_ne!(a, StickerKey::of_art(b"another picture"));
    }

    #[test]
    fn items_and_words_are_bounded() {
        let one = vec!["🙂".to_owned()];
        assert_eq!(check_item(&one, ""), Ok(()));
        assert_eq!(check_item(&[], ""), Err(CheckStickerError::Emoji));
        assert_eq!(
            check_item(&vec!["🙂".to_owned(); 4], ""),
            Err(CheckStickerError::Emoji)
        );
        assert_eq!(
            check_item(&[" ".to_owned()], ""),
            Err(CheckStickerError::Emoji)
        );
        assert_eq!(
            check_item(&one, &"d".repeat(257)),
            Err(CheckStickerError::Description)
        );
        assert_eq!(
            check_words(&"t".repeat(129), ""),
            Err(CheckStickerError::Title)
        );
        assert_eq!(check_words("Birds", "me"), Ok(()));
    }

    #[test]
    fn each_kind_checks_its_own_words() {
        use songbird_content::pack::Kind;
        let wave = vec![":wave:".to_owned()];
        assert_eq!(check_item_of(Kind::Emoticons, &[], &wave, ""), Ok(()));
        assert_eq!(
            check_item_of(Kind::Emoticons, &[], &[], ""),
            Err(CheckStickerError::Shortcodes)
        );
        assert_eq!(
            check_item_of(Kind::Emoticons, &[], &["wave".into()], ""),
            Err(CheckStickerError::Shortcodes),
            "kept as :name: only"
        );
        assert_eq!(
            check_item_of(Kind::Emoticons, &[], &vec![":a1:".into(); 9], ""),
            Err(CheckStickerError::Shortcodes)
        );
        assert_eq!(check_item_of(Kind::Scene, &[], &[], ""), Ok(()));
        assert_eq!(
            check_item_of(Kind::Scene, &[], &wave, ""),
            Err(CheckStickerError::Shortcodes)
        );
        assert_eq!(
            check_item_of(Kind::Stickers, &[], &[], ""),
            Err(CheckStickerError::Emoji)
        );
        assert_eq!(most_items(Kind::Scene), MAX_DRAFT_SCENES);
    }

    #[test]
    fn a_sealed_pack_opens_with_its_key_alone() {
        let draft = Draft {
            id: [1; 16],
            kind: songbird_content::pack::Kind::Stickers,
            title: "Birds".into(),
            author: String::new(),
            cover: Some([2; 16]),
            items: vec![
                DraftItem {
                    id: [1; 16],
                    emoji: vec!["🐦".into()],
                    description: "a bird".into(),
                    duration_ms: 0,
                    has_sound: false,
                    ..DraftItem::default()
                },
                DraftItem {
                    id: [2; 16],
                    emoji: vec!["🦉".into(), "🌙".into()],
                    description: String::new(),
                    duration_ms: 1_200,
                    has_sound: true,
                    ..DraftItem::default()
                },
            ],
            updated_ms: 0,
            published: None,
        };
        let tone = include_bytes!("testdata/tone.m4a");
        let art = vec![
            (Zeroizing::new(vec![1u8; 700]), None),
            (
                Zeroizing::new(vec![2u8; 900]),
                Some(Zeroizing::new(tone.to_vec())),
            ),
        ];
        let key = [0x42; 32];
        let sealed = seal_pack(&draft, art, &key).unwrap();
        assert_eq!(sealed.objects.len(), 4);
        let manifest = crate::packs::open_manifest(&key, &sealed.objects[0]).unwrap();
        assert_eq!(
            (
                manifest.title.as_str(),
                manifest.cover,
                manifest.items.len()
            ),
            ("Birds", 2, 3)
        );
        // The second sticker is animated with a sound: object 3, after the stickers, cleaned.
        assert_eq!(
            (manifest.items[1].duration_ms, manifest.items[1].sound),
            (1_200, 3)
        );
        assert_eq!(manifest.items[2].content_type, "audio/mp4");
        assert!(sealed.assets[2].1 != tone.to_vec(), "metadata blanked");
        let opened = crate::packs::Pack::opened_for_tests(&manifest);
        assert_eq!(opened.items.len(), 2, "a sound is no sticker of its own");
        assert_eq!(opened.items[1].sound, 3);
        assert_eq!(
            manifest.items[1].emoji,
            vec!["🦉".to_owned(), "🌙".to_owned()]
        );
        assert_eq!(manifest.items[0].description, "a bird");
        for (i, item) in manifest.items.iter().enumerate() {
            let bytes = crate::packs::open_asset(&key, item, &sealed.objects[i + 1]).unwrap();
            assert_eq!(bytes, sealed.assets[i].1);
        }
        // Another key opens nothing; an asset can't stand in for another.
        assert!(crate::packs::open_manifest(&[0x43; 32], &sealed.objects[0]).is_err());
        assert!(crate::packs::open_asset(&key, &manifest.items[0], &sealed.objects[2]).is_err());
        // The manifest is padded, so its size hides the words' length.
        let padded = songbird_proto::media::padded_from_ciphertext(
            u64::try_from(sealed.objects[0].len()).unwrap(),
        )
        .unwrap();
        assert_eq!(padded, songbird_proto::media::padme(padded));
    }

    #[test]
    fn one_line_trims_flattens_and_cuts_on_characters() {
        assert_eq!(
            one_line("  Birds\nof\ta feather  ", 64),
            "Birds of a feather"
        );
        assert_eq!(one_line("ééé", 5), "éé", "never inside a character");
        assert_eq!(one_line("   ", 10), "");
    }
}
