//! The sticker shelf on the main thread: the core's [`StickerShelf`] as it changes, the
//! artwork the tray, the bubbles, the sheets and the cards draw (every file checked and
//! decoded by [`motion::decode`] off the main thread), a pack card's fetch (once a session),
//! and a pack being made that waits to be deleted while its Undo shows.

use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, AppContext as _, Context, Entity, Global};
use songbird_session::{Core, CoreError, SavedSticker, StickerKey, StickerShelf};

use super::motion::{self, Decoded, Sticker};
use crate::core::model::{core, follow, run};
use crate::rich::store::redraw;

/// How many chats' stickers are kept decoded; past it, they are all let go (and the ones on
/// screen decoded again).
const MESSAGES_KEPT: usize = 96;
/// How many emoticon reactions' pictures are kept decoded; past it, they are all let go.
const REACTIONS_KEPT: usize = 128;

/// How long a deleted pack being made can be brought back.
pub const UNDO_FOR: Duration = Duration::from_secs(6);

/// Artwork by what it is of: `None` while it comes, or when it couldn't.
type Arts<K> = HashMap<K, Option<Sticker>>;

/// A sticker file checked and decoded off the core's async threads.
async fn decoded(bytes: Result<Vec<u8>, CoreError>) -> Option<Decoded> {
    let bytes = bytes.ok()?;
    tokio::task::spawn_blocking(move || motion::decode(&bytes))
        .await
        .ok()
        .flatten()
}

/// A pack card's pack.
#[derive(Clone)]
pub enum Card {
    /// Being fetched.
    Loading,
    /// Its manifest and cover, fetched (never the whole pack: that waits for its sheet).
    Ready(Box<CardPack>),
    /// Gone, damaged or out of reach: the card shows as the link it is.
    Failed,
}

/// What a pack card shows of its pack.
#[derive(Clone)]
pub struct CardPack {
    pub title: String,
    pub count: usize,
    pub cover: Option<Sticker>,
    /// The cover's emoji, while it has no artwork.
    pub cover_emoji: String,
}

/// A pack being made that was deleted, waiting out its Undo.
#[derive(Clone)]
pub struct Pending {
    pub draft: [u8; 16],
    pub title: String,
    /// Which deletion it is, so an Undo and a later delete of the same pack don't mix.
    generation: u64,
}

/// The shelf.
pub struct Shelf {
    now: StickerShelf,
    saved: Arts<StickerKey>,
    drafts: Arts<([u8; 16], [u8; 16])>,
    previews: Arts<([u8; 16], u32)>,
    packs: Arts<([u8; 16], u32)>,
    messages: Arts<([u8; 16], [u8; 16])>,
    /// Emoticon reactions' pictures, by their hash (D-0334).
    reactions: Arts<[u8; 32]>,
    cards: HashMap<String, Card>,
    pending: Option<Pending>,
    generation: u64,
}

struct Shared(Entity<Shelf>);

impl Global for Shared {}

/// The shelf, made on first use.
pub fn shelf(cx: &mut App) -> Entity<Shelf> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let shelf = cx.new(Shelf::new);
    cx.set_global(Shared(shelf.clone()));
    shelf
}

impl Shelf {
    fn new(cx: &mut Context<Self>) -> Self {
        follow(
            cx,
            core(cx).sticker_shelf().changes(),
            |this: &mut Self, now, cx| {
                if this.now != now {
                    this.now = now;
                    redraw(cx);
                }
            },
        );
        Self {
            now: core(cx).sticker_shelf().get(),
            saved: HashMap::new(),
            drafts: HashMap::new(),
            previews: HashMap::new(),
            packs: HashMap::new(),
            messages: HashMap::new(),
            reactions: HashMap::new(),
            cards: HashMap::new(),
            pending: None,
            generation: 0,
        }
    }

    /// What the tray shows now.
    pub fn now(&self) -> &StickerShelf {
        &self.now
    }

    /// A pack being made waiting out its Undo.
    pub fn pending(&self) -> Option<&Pending> {
        self.pending.as_ref()
    }

    /// Artwork fetched once by `work` and kept under `key` in the map `pick` names.
    fn art<K, Fut>(
        &mut self,
        pick: fn(&mut Self) -> &mut Arts<K>,
        key: K,
        cx: &mut Context<Self>,
        work: impl FnOnce(Arc<Core>) -> Fut + Send + 'static,
    ) -> Option<Sticker>
    where
        K: Copy + Eq + Hash + 'static,
        Fut: Future<Output = Result<Vec<u8>, CoreError>> + Send + 'static,
    {
        if let Some(art) = pick(self).get(&key) {
            return art.clone();
        }
        pick(self).insert(key, None);
        run(
            cx,
            move |core| async move { decoded(work(core).await).await },
            move |this: &mut Self, art, cx| {
                if let Some(art) = art {
                    pick(this).insert(key, Some(Sticker::new(art)));
                    redraw(cx);
                }
            },
        );
        None
    }

    /// A favorite's or recent sticker's artwork; `None` for a built-in one (it is its emoji)
    /// or while it comes.
    pub fn saved_art(&mut self, s: &SavedSticker, cx: &mut Context<Self>) -> Option<Sticker> {
        if !s.content_type.starts_with("image/") {
            return None;
        }
        let key = s.key;
        self.art(
            |this| &mut this.saved,
            key,
            cx,
            move |core| async move { core.saved_sticker_art(key).await },
        )
    }

    /// A sticker's artwork in a pack being made.
    pub fn draft_art(
        &mut self,
        draft: [u8; 16],
        sticker: [u8; 16],
        cx: &mut Context<Self>,
    ) -> Option<Sticker> {
        self.art(
            |this| &mut this.drafts,
            (draft, sticker),
            cx,
            move |core| async move { core.draft_sticker_art(draft, sticker).await },
        )
    }

    /// An emoticon reaction's picture (D-0334), kept or fetched once by the core and checked
    /// against `sha`; `None` while it comes, or when it couldn't.
    pub fn reaction_art(&mut self, sha: [u8; 32], cx: &mut Context<Self>) -> Option<Sticker> {
        if self.reactions.len() >= REACTIONS_KEPT && !self.reactions.contains_key(&sha) {
            self.reactions.clear();
        }
        self.art(
            |this| &mut this.reactions,
            sha,
            cx,
            move |core| async move { core.reaction_picture(sha).await },
        )
    }

    /// A sticker's artwork in a pack on its sheet (fetched or added).
    pub fn preview_art(
        &mut self,
        pack: [u8; 16],
        object: u32,
        cx: &mut Context<Self>,
    ) -> Option<Sticker> {
        self.art(
            |this| &mut this.previews,
            (pack, object),
            cx,
            move |core| async move { core.preview_item(pack, object).await },
        )
    }

    /// A sticker's artwork in an added pack.
    pub fn pack_art(
        &mut self,
        pack: [u8; 16],
        object: u32,
        cx: &mut Context<Self>,
    ) -> Option<Sticker> {
        self.art(
            |this| &mut this.packs,
            (pack, object),
            cx,
            move |core| async move { core.pack_item(pack, object).await },
        )
    }

    /// The artwork of a sticker in a chat (its message's first file, downloaded if it must).
    pub fn message_art(
        &mut self,
        author: [u8; 16],
        id: [u8; 16],
        cx: &mut Context<Self>,
    ) -> Option<Sticker> {
        if self.messages.len() >= MESSAGES_KEPT && !self.messages.contains_key(&(author, id)) {
            for art in std::mem::take(&mut self.messages).into_values().flatten() {
                art.release(cx);
            }
        }
        self.art(
            |this| &mut this.messages,
            (author, id),
            cx,
            move |core| async move { core.file(author, id, 0).await },
        )
    }

    /// The pack a card's link names: its manifest and cover only, fetched the first time it
    /// is asked for and kept for the session.
    pub fn card(&mut self, link: &str, cx: &mut Context<Self>) -> Card {
        if let Some(card) = self.cards.get(link) {
            return card.clone();
        }
        self.cards.insert(link.to_owned(), Card::Loading);
        let key = link.to_owned();
        let asked = link.to_owned();
        run(
            cx,
            move |core| async move {
                match core.pack_card(asked).await {
                    Ok(mut card) => {
                        let cover = match card.cover.take() {
                            Some(bytes) => decoded(Ok(bytes)).await,
                            None => None,
                        };
                        Ok((card, cover))
                    }
                    Err(e) => Err(e),
                }
            },
            move |this: &mut Self, card, cx| {
                let card = match card {
                    Ok((card, cover)) => Card::Ready(Box::new(CardPack {
                        title: card.pack.title.clone(),
                        count: card.pack.items.len(),
                        cover_emoji: card
                            .pack
                            .items
                            .iter()
                            .find(|i| i.object == card.pack.cover)
                            .or_else(|| card.pack.items.first())
                            .map(|i| i.emoji.clone())
                            .unwrap_or_default(),
                        cover: cover.map(Sticker::new),
                    })),
                    Err(_) => Card::Failed,
                };
                this.cards.insert(key, card);
                redraw(cx);
            },
        );
        Card::Loading
    }

    /// Deletes a pack being made once its Undo has had its time; until then it is hidden.
    pub fn delete_later(&mut self, draft: [u8; 16], title: String, cx: &mut Context<Self>) {
        // A deletion already waiting goes through now.
        self.flush(cx);
        self.generation += 1;
        let generation = self.generation;
        self.pending = Some(Pending {
            draft,
            title,
            generation,
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO_FOR).await;
            let _gone = this.update(cx, |this, cx| {
                if this
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.generation == generation)
                {
                    this.flush(cx);
                }
            });
        })
        .detach();
    }

    /// Brings back the pack being made that waits to be deleted.
    pub fn undo_delete(&mut self, cx: &mut Context<Self>) {
        if self.pending.take().is_some() {
            cx.notify();
            redraw(cx);
        }
    }

    /// Deletes the pack being made that waits, now.
    fn flush(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        let draft = pending.draft;
        self.drafts.retain(|(d, _), _| *d != draft);
        cx.notify();
        crate::core::model::attempt(cx, "Couldn't delete the pack.", move |core| async move {
            core.delete_draft(draft).await
        });
    }

    /// Forgets a sticker's artwork in a pack being made (it was taken out).
    pub fn forget_draft_art(&mut self, draft: [u8; 16], sticker: [u8; 16], cx: &mut App) {
        if let Some(Some(art)) = self.drafts.remove(&(draft, sticker)) {
            art.release(cx);
        }
    }
}
