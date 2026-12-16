//! Chat scenes and emoticon packs made on the device (D-0331).
//!
//! A pack being made has a kind ([`crate::stickers::PackKind`]); stickers are made in
//! [`crate::sticker_shelf`] and [`crate::sticker_making`], and this module makes the other
//! two. Both publish as any pack does ([`Core::publish_draft`]) and are shared by link.
//!
//! - **Scenes:** each photo becomes a background ([`songbird_app_core::pack_art::scene`]); the
//!   chat shows the pack's cover, faintly, on this account's devices.
//! - **Emoticons:** each picture becomes a small square named by shortcodes, unique in its
//!   pack. Typed or picked in the composer, an emoticon goes inside the text as a picture of its
//!   own (D-0323), so the other person needs no pack to see it, as a sticker travels alone.

use prost::Message as _;
use songbird_app_core::pack_art;
use songbird_app_core::stickers::{self as saved, DraftItem};
use songbird_app_core::store::ReactionPicture;
use songbird_content::pack::Kind;
use songbird_content::schema::AttachmentPointer;

use crate::core::{Core, CoreError};
use crate::sticker_shelf::{check, now_ms};
use crate::stickers::PackKind;
use crate::wire;

/// The most emoticons [`Core::emoticons`] answers.
pub const MAX_EMOTICON_MATCHES: usize = 24;

/// An installed emoticon a composer can offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Emoticon {
    /// Its pack.
    pub pack: [u8; 16],
    /// Its object in the pack (its artwork: [`Core::pack_item`]).
    pub object: u32,
    /// The shortcode that matched, as `:name:`.
    pub shortcode: String,
    /// What it shows, for screen readers (the shortcode's name when the pack gives none).
    pub description: String,
}

/// The id an emoticon reaction with `art` carries ([`crate::ReactionItem::picture`]): tells
/// whether a reaction is a given installed emoticon (D-0334).
#[must_use]
pub fn reaction_picture_id(art: &[u8]) -> [u8; 32] {
    songbird_app_core::crypto::sha256(&[art])
}

/// Shortcodes as kept, each once, or `None` when one isn't a name.
fn clean_shortcodes(raw: Vec<String>) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::with_capacity(raw.len());
    for r in raw {
        let s = pack_art::shortcode(&r)?;
        if !out.contains(&s) {
            out.push(s);
        }
    }
    Some(out)
}

impl Core {
    /// Adds a photo to a chat scene being made: turned upright, scaled to fit a phone's screen,
    /// every byte of the original dropped. Returns its id in the pack.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a picture that can't be one (too small, unreadable), a pack
    /// that isn't a scene, or past its 10 backgrounds.
    pub async fn add_scene_to_draft(
        &self,
        draft: [u8; 16],
        picture: Vec<u8>,
        description: String,
    ) -> Result<[u8; 16], CoreError> {
        let art = self
            .off_thread(move || pack_art::scene(&picture))
            .await?
            .map_err(|_| {
                CoreError::Invalid(
                    "that picture can't be a scene: use a photo at least 320 pixels wide",
                )
            })?;
        let description = saved::one_line(&description, songbird_content::pack::MAX_DESCRIPTION);
        saved::check_item_of(Kind::Scene, &[], &[], &description).map_err(check)?;
        let item = DraftItem {
            id: wire::random(),
            description,
            width: art.width,
            height: art.height,
            ..DraftItem::default()
        };
        self.add_item_of(Kind::Scene, draft, item, art.webp).await
    }

    /// Adds a picture to an emoticon pack being made, named by `shortcodes` (`wave` or
    /// `:wave:`; 1 to 8, none used by another emoticon of the pack). Returns its id in the pack.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a picture with nothing in it, names that aren't names or are
    /// taken, a pack that isn't an emoticon pack, or past its 150 emoticons.
    pub async fn add_emoticon_to_draft(
        &self,
        draft: [u8; 16],
        picture: Vec<u8>,
        shortcodes: Vec<String>,
        description: String,
    ) -> Result<[u8; 16], CoreError> {
        let shortcodes = clean_shortcodes(shortcodes).unwrap_or_default();
        let description = saved::one_line(&description, songbird_content::pack::MAX_DESCRIPTION);
        saved::check_item_of(Kind::Emoticons, &[], &shortcodes, &description).map_err(check)?;
        let art = self
            .off_thread(move || pack_art::emoticon(&picture))
            .await?
            .map_err(|_| CoreError::Invalid("that picture can't be an emoticon"))?;
        let item = DraftItem {
            id: wire::random(),
            description,
            shortcodes,
            width: pack_art::EMOTICON_SIDE,
            height: pack_art::EMOTICON_SIDE,
            ..DraftItem::default()
        };
        self.add_item_of(Kind::Emoticons, draft, item, art).await
    }

    /// Changes an emoticon's names and description in a pack being made.
    ///
    /// # Errors
    /// As [`Core::add_emoticon_to_draft`].
    pub async fn update_draft_emoticon(
        &self,
        draft: [u8; 16],
        emoticon: [u8; 16],
        shortcodes: Vec<String>,
        description: String,
    ) -> Result<(), CoreError> {
        let shortcodes = clean_shortcodes(shortcodes).unwrap_or_default();
        let description = saved::one_line(&description, songbird_content::pack::MAX_DESCRIPTION);
        saved::check_item_of(Kind::Emoticons, &[], &shortcodes, &description).map_err(check)?;
        let s = self.session()?;
        s.actor
            .with(move |m| -> Result<(), CoreError> {
                let d = m
                    .store
                    .draft(&draft)?
                    .ok_or(CoreError::Invalid("that pack is gone"))?;
                if d.kind != Kind::Emoticons {
                    return Err(CoreError::Invalid("that pack isn't an emoticon pack"));
                }
                let mut item = d
                    .items
                    .iter()
                    .find(|i| i.id == emoticon)
                    .cloned()
                    .ok_or(CoreError::Invalid("that emoticon is gone"))?;
                if taken(&d.items, &shortcodes, Some(emoticon)) {
                    return Err(CoreError::Invalid(
                        "another emoticon in this pack has that name",
                    ));
                }
                item.shortcodes = shortcodes;
                item.description = description;
                m.store.update_draft_item(&draft, &item, now_ms())?;
                Ok(())
            })
            .await??;
        self.reload_shelf().await
    }

    /// Changes a scene's description in a pack being made.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a description too long or a pack that isn't a scene.
    pub async fn update_draft_scene(
        &self,
        draft: [u8; 16],
        scene: [u8; 16],
        description: String,
    ) -> Result<(), CoreError> {
        let description = saved::one_line(&description, songbird_content::pack::MAX_DESCRIPTION);
        saved::check_item_of(Kind::Scene, &[], &[], &description).map_err(check)?;
        let s = self.session()?;
        s.actor
            .with(move |m| -> Result<(), CoreError> {
                let d = m
                    .store
                    .draft(&draft)?
                    .ok_or(CoreError::Invalid("that pack is gone"))?;
                if d.kind != Kind::Scene {
                    return Err(CoreError::Invalid("that pack isn't a scene"));
                }
                let mut item = d
                    .items
                    .iter()
                    .find(|i| i.id == scene)
                    .cloned()
                    .ok_or(CoreError::Invalid("that scene is gone"))?;
                item.description = description;
                m.store.update_draft_item(&draft, &item, now_ms())?;
                Ok(())
            })
            .await??;
        self.reload_shelf().await
    }

    /// Installed emoticons whose shortcode holds `query` (typed after a `:`, colons optional),
    /// those that start with it first, then by pack and order; at most
    /// [`MAX_EMOTICON_MATCHES`]. An empty query lists them all, up to the bound.
    ///
    /// # Errors
    /// [`CoreError`] reading the packs.
    pub async fn emoticons(&self, query: String) -> Result<Vec<Emoticon>, CoreError> {
        let q = query.trim().trim_matches(':').to_lowercase();
        let mut starts = Vec::new();
        let mut holds = Vec::new();
        for pack in self.packs().await? {
            if pack.kind != PackKind::Emoticons {
                continue;
            }
            for item in &pack.items {
                let found = item
                    .shortcodes
                    .iter()
                    .map(|s| (s, s.trim_matches(':')))
                    .find(|(_, name)| name.starts_with(&q))
                    .map(|(s, _)| (s, true))
                    .or_else(|| {
                        item.shortcodes
                            .iter()
                            .find(|s| s.trim_matches(':').contains(&q))
                            .map(|s| (s, false))
                    });
                let Some((code, first)) = found else {
                    continue;
                };
                let e = Emoticon {
                    pack: pack.id,
                    object: item.object,
                    shortcode: code.clone(),
                    description: if item.description.is_empty() {
                        code.trim_matches(':').replace('_', " ")
                    } else {
                        item.description.clone()
                    },
                };
                if first { starts.push(e) } else { holds.push(e) }
            }
        }
        starts.extend(holds);
        starts.truncate(MAX_EMOTICON_MATCHES);
        Ok(starts)
    }

    /// Reacts to a message with an installed emoticon (D-0334): its picture goes with the
    /// reaction, so the other side needs no pack; its first shortcode stands in where the
    /// picture can't show. It replaces this account's reaction, as an emoji does.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for an emoticon that isn't installed; [`CoreError`] sending.
    pub async fn react_with_emoticon(
        &self,
        chat: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
        pack: [u8; 16],
        object: u32,
    ) -> Result<(), CoreError> {
        let packs = self.packs().await?;
        let shortcode = packs
            .iter()
            .find(|p| p.id == pack && p.kind == PackKind::Emoticons)
            .and_then(|p| p.items.iter().find(|i| i.object == object))
            .and_then(|i| i.shortcodes.first().cloned())
            .ok_or(CoreError::Invalid("that emoticon isn't installed"))?;
        let art = self.pack_item(pack, object).await?;
        let s = self.session()?;
        s.actor
            .run(move |m| {
                Box::pin(async move {
                    m.react_emoticon(&chat, &author, &id, &shortcode, &art)
                        .await
                })
            })
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// An emoticon reaction's picture ([`crate::ReactionItem::picture`]): kept here, or
    /// downloaded once, checked against its hash, and kept.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a picture no reaction here has, or one that isn't what its
    /// hash says; [`CoreError`] downloading.
    pub async fn reaction_picture(&self, sha: [u8; 32]) -> Result<Vec<u8>, CoreError> {
        let s = self.session()?;
        let at = s
            .actor
            .with(move |m| m.store.reaction_picture(&sha))
            .await??
            .ok_or(CoreError::Invalid("that reaction's picture isn't here"))?;
        let pointer = match at {
            ReactionPicture::Here(bytes) => return Ok(bytes),
            ReactionPicture::Fetch(p) => AttachmentPointer::decode(p.as_slice())
                .map_err(|_| CoreError::Invalid("that reaction's picture is damaged"))?,
        };
        let net = s.net.clone();
        let bytes = self
            .handle()
            .spawn(async move { songbird_app_core::attachments::download(&net, &pointer).await })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))??;
        let fits = u64::try_from(bytes.len())
            .is_ok_and(|n| n <= songbird_content::validate::MAX_REACTION_PICTURE);
        let sized = pack_art::picture_size(&bytes).is_some_and(|(w, h)| w <= 512 && h <= 512);
        if !fits || !sized || songbird_app_core::crypto::sha256(&[&bytes]) != sha {
            return Err(CoreError::Invalid("that reaction's picture is damaged"));
        }
        let kept = bytes.to_vec();
        let keep = kept.clone();
        s.actor
            .with(move |m| m.store.keep_reaction_picture(&sha, &keep))
            .await??;
        Ok(kept)
    }

    /// Adds `item` with `art` to a pack being made of `kind`, within its bounds.
    async fn add_item_of(
        &self,
        kind: Kind,
        draft: [u8; 16],
        item: DraftItem,
        art: Vec<u8>,
    ) -> Result<[u8; 16], CoreError> {
        let s = self.session()?;
        let id = item.id;
        s.actor
            .with(move |m| -> Result<(), CoreError> {
                let d = m
                    .store
                    .draft(&draft)?
                    .ok_or(CoreError::Invalid("that pack is gone"))?;
                if d.kind != kind {
                    return Err(CoreError::Invalid(match kind {
                        Kind::Scene => "that pack isn't a scene",
                        _ => "that pack isn't an emoticon pack",
                    }));
                }
                if d.items.len() >= saved::most_items(kind) {
                    return Err(CoreError::Invalid(match kind {
                        Kind::Scene => "a scene holds at most 10 backgrounds",
                        _ => "a pack holds at most 150 emoticons",
                    }));
                }
                if taken(&d.items, &item.shortcodes, None) {
                    return Err(CoreError::Invalid(
                        "another emoticon in this pack has that name",
                    ));
                }
                m.store.add_draft_item(&draft, &item, &art, now_ms())?;
                Ok(())
            })
            .await??;
        self.reload_shelf().await?;
        Ok(id)
    }
}

/// Whether another item than `except` already has one of `shortcodes`.
fn taken(items: &[DraftItem], shortcodes: &[String], except: Option<[u8; 16]>) -> bool {
    items
        .iter()
        .filter(|i| Some(i.id) != except)
        .any(|i| i.shortcodes.iter().any(|s| shortcodes.contains(s)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    #[test]
    fn shortcodes_are_cleaned_and_kept_once() {
        assert_eq!(
            clean_shortcodes(vec!["Wave".into(), ":wave:".into(), "hi".into()]),
            Some(vec![":wave:".into(), ":hi:".into()])
        );
        assert_eq!(clean_shortcodes(vec!["no way".into()]), None);
    }

    #[test]
    fn a_name_is_taken_by_another_emoticon_only() {
        let items = vec![DraftItem {
            id: [1; 16],
            shortcodes: vec![":wave:".into()],
            ..DraftItem::default()
        }];
        assert!(taken(&items, &[":wave:".into()], None));
        assert!(!taken(&items, &[":wave:".into()], Some([1; 16])));
        assert!(!taken(&items, &[":hi:".into()], None));
    }
}
