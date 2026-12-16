//! What the rich bodies keep between frames: pictures decoded for the screen, the core's
//! uploads and open conversation, the voice message that plays, the recording in progress,
//! sticker artwork and map tiles. A body is drawn by a plain function (`rich::body`), so
//! nothing of it lives in a view: it reads this store, and the store draws the windows again
//! when something it holds changes.
//!
//! Nothing here is a second truth: files come from the core each time they are needed and
//! only their decoded pixels are kept, bounded, while the app runs.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, Global, Image, ImageFormat, RenderImage, Window,
};
use image::Frame;
use songbird_session::{
    Conversation, CoreError, CoreEvent, Known, MessageItem, Upload, blurhash_pixels,
};

use crate::core::model::{core, follow, model};

/// The longest side a picture is decoded to for a bubble, and for the viewer.
const BUBBLE_SIDE: u32 = 1024;
const VIEWER_SIDE: u32 = 2880;
/// How many decoded pictures are kept; past it, the ones least recently drawn go, down to
/// three quarters of it.
const KEPT: usize = 96;

/// One file of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileRef {
    pub author: [u8; 16],
    pub id: [u8; 16],
    pub idx: u32,
}

impl FileRef {
    /// File 0 of `message`.
    pub const fn of(message: &MessageItem) -> Self {
        Self {
            author: message.author,
            id: message.id,
            idx: 0,
        }
    }
}

/// A picture ready to draw.
#[derive(Clone)]
pub enum Pic {
    /// One frame, scaled for the screen.
    Still(Arc<RenderImage>),
    /// A GIF or an animated WebP, which GPUI plays.
    Moving(Arc<Image>),
}

/// Where a message's picture is.
#[derive(Clone)]
pub enum Shown {
    /// Here.
    Ready(Pic),
    /// Being fetched or decoded.
    Loading,
    /// The fetch failed, or the bytes aren't a picture.
    Failed,
    /// Not on this device, and nobody asked for it yet.
    Waiting,
}

enum Slot {
    Loading,
    Ready(Pic),
    Failed,
}

/// What a reply from the viewer does (the conversation's own reply bar).
pub type Reply = Rc<dyn Fn(&MessageItem, &mut Window, &mut App)>;

/// What picking an emoji does: the composer of the picker's chat takes it.
pub type Insert = Rc<dyn Fn([u8; 16], &str, &mut Window, &mut App)>;

/// The store.
pub struct Store {
    pics: HashMap<(FileRef, bool), Slot>,
    /// When each picture was last asked for, by [`Store::tick`]: the least recent go first.
    used: HashMap<(FileRef, bool), u64>,
    tick: u64,
    blurs: HashMap<(String, u32, u32), Option<Arc<RenderImage>>>,
    art: HashMap<([u8; 16], u32), Option<Arc<Image>>>,
    names: HashMap<[u8; 16], String>,
    /// The file messages on their way up.
    pub uploads: Vec<Upload>,
    /// The core's open conversation: an album's other items and the next voice message are
    /// found in it.
    pub open: Conversation,
    /// The voice message that plays.
    pub voice: super::voice::Playing,
    /// The recording in progress.
    pub recording: Option<super::voice::Recording>,
    /// The sound sticker that plays.
    pub sticker_sound: Option<super::sound::Player>,
    /// Sound stickers heard this session.
    pub heard: std::collections::HashSet<[u8; 16]>,
    /// Map tiles.
    pub tiles: super::map::Tiles,
    /// Files being fetched for opening or saving, so a second press doesn't fetch twice.
    pub fetching: std::collections::HashSet<FileRef>,
    /// Files written for the system to open; removed when the app next starts.
    pub opened: Vec<PathBuf>,
    /// The conversation's reply, when it gave one.
    pub reply: Option<Reply>,
    /// The conversation's composer, when it gave one.
    pub insert: Option<Insert>,
}

struct Shared(Entity<Store>);

impl Global for Shared {}

/// The store, made on first use.
pub fn store(cx: &mut App) -> Entity<Store> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let store = cx.new(Store::new);
    cx.set_global(Shared(store.clone()));
    store
}

/// Draws every window again: a body is not a view, so nothing else would.
pub fn redraw(cx: &mut App) {
    cx.refresh_windows();
}

impl Store {
    fn new(cx: &mut Context<Self>) -> Self {
        let core = core(cx);
        follow(
            cx,
            core.uploads().changes(),
            |this: &mut Self, uploads, cx| {
                if this.uploads != uploads {
                    this.uploads = uploads;
                    redraw(cx);
                }
            },
        );
        follow(
            cx,
            core.conversation().changes(),
            |this: &mut Self, open, _| {
                this.open = open;
            },
        );
        let model = model(cx);
        cx.subscribe(&model, |this, _, event: &CoreEvent, cx| {
            // A name read before the profile came (or before it changed) is read again.
            if let CoreEvent::Received(songbird_session::Received::ProfileChanged {
                account, ..
            }) = event
                && this.names.remove(account).is_some()
            {
                redraw(cx);
            }
            if let CoreEvent::SaveToPhotos {
                author,
                id,
                idx,
                video,
            } = *event
            {
                super::files::keep_received(FileRef { author, id, idx }, video, cx);
            }
        })
        .detach();
        super::files::sweep();
        Self {
            pics: HashMap::new(),
            used: HashMap::new(),
            tick: 0,
            blurs: HashMap::new(),
            art: HashMap::new(),
            names: HashMap::new(),
            uploads: core.uploads().get(),
            open: core.conversation().get(),
            voice: super::voice::Playing::default(),
            recording: None,
            sticker_sound: None,
            heard: std::collections::HashSet::new(),
            tiles: super::map::Tiles::default(),
            fetching: std::collections::HashSet::new(),
            opened: Vec::new(),
            reply: None,
            insert: None,
        }
    }

    /// The upload of message `id`, while it is on its way.
    pub fn upload(&self, id: &[u8; 16]) -> Option<Progress> {
        let u = self.uploads.iter().find(|u| &u.message == id)?;
        #[allow(clippy::cast_precision_loss, reason = "a share of a file, for a ring")]
        let part = if u.size > 0 {
            u.sent as f32 / u.size as f32
        } else {
            0.
        };
        #[allow(clippy::cast_precision_loss, reason = "a handful of files")]
        let fraction = ((u.file as f32 + part) / u.files.max(1) as f32).clamp(0., 1.);
        Some(Progress {
            fraction,
            paused: u.paused,
        })
    }

    /// The picture in file `idx` of `message`, for a bubble or (`big`) for the viewer. One on
    /// this device loads by itself; one that isn't waits for [`Store::fetch`].
    pub fn picture(
        &mut self,
        message: &MessageItem,
        idx: u32,
        big: bool,
        cx: &mut Context<Self>,
    ) -> Shown {
        let file = FileRef {
            author: message.author,
            id: message.id,
            idx,
        };
        self.tick += 1;
        self.used.insert((file, big), self.tick);
        match self.pics.get(&(file, big)) {
            Some(Slot::Ready(pic)) => return Shown::Ready(pic.clone()),
            Some(Slot::Loading) => return Shown::Loading,
            Some(Slot::Failed) => return Shown::Failed,
            None => {}
        }
        // The viewer's larger copy stands in for the bubble's, and the other way round, while
        // the wanted one comes.
        if !message.downloaded && !big {
            return Shown::Waiting;
        }
        self.fetch(file, big, cx);
        match self.pics.get(&(file, !big)) {
            Some(Slot::Ready(pic)) => Shown::Ready(pic.clone()),
            _ => Shown::Loading,
        }
    }

    /// Fetches (downloading if it must) and decodes a picture: Download and Retry press this.
    pub fn fetch(&mut self, file: FileRef, big: bool, cx: &mut Context<Self>) {
        if matches!(
            self.pics.get(&(file, big)),
            Some(Slot::Loading | Slot::Ready(_))
        ) {
            return;
        }
        self.trim(cx);
        self.pics.insert((file, big), Slot::Loading);
        let core = core(cx);
        let work = Arc::clone(&core);
        let task = core.spawn(async move { work.file(file.author, file.id, file.idx).await });
        let side = if big { VIEWER_SIDE } else { BUBBLE_SIDE };
        cx.spawn(async move |this, cx| {
            let pic = match task.await {
                Ok(Ok(bytes)) => {
                    cx.background_executor()
                        .spawn(async move { decode(bytes, side) })
                        .await
                }
                _ => None,
            };
            let _gone = this.update(cx, |this, cx| {
                this.pics
                    .insert((file, big), pic.map_or(Slot::Failed, Slot::Ready));
                redraw(cx);
            });
        })
        .detach();
        redraw(cx);
    }

    /// Forgets a failed fetch, so the next ask tries again.
    pub fn forget(&mut self, file: FileRef, cx: &mut Context<Self>) {
        for big in [false, true] {
            match self.pics.remove(&(file, big)) {
                Some(Slot::Ready(Pic::Still(image))) => cx.drop_image(image, None),
                Some(Slot::Ready(Pic::Moving(gif))) => crate::core::model::release_image(gif, cx),
                _ => {}
            }
        }
    }

    /// Past [`KEPT`] pictures, drops the least recently drawn (never one on its way) down to
    /// three quarters of it; their textures go too. What is on screen was drawn last, so it
    /// stays.
    fn trim(&mut self, cx: &mut Context<Self>) {
        if self.pics.len() < KEPT {
            return;
        }
        let mut done: Vec<((FileRef, bool), u64)> = self
            .pics
            .iter()
            .filter(|(_, slot)| !matches!(slot, Slot::Loading))
            .map(|(key, _)| (*key, self.used.get(key).copied().unwrap_or(0)))
            .collect();
        done.sort_unstable_by_key(|(_, at)| *at);
        let over = self.pics.len().saturating_sub(KEPT * 3 / 4);
        for (key, _) in done.into_iter().take(over) {
            self.used.remove(&key);
            match self.pics.remove(&key) {
                Some(Slot::Ready(Pic::Still(image))) => cx.drop_image(image, None),
                Some(Slot::Ready(Pic::Moving(gif))) => crate::core::model::release_image(gif, cx),
                _ => {}
            }
        }
        let pics = &self.pics;
        self.used.retain(|key, _| pics.contains_key(key));
    }

    /// A photo's blurred stand-in, drawn small (the bubble scales it up); `None` without one.
    pub fn blur(&mut self, hash: &str, aspect: f32) -> Option<Arc<RenderImage>> {
        if hash.is_empty() {
            return None;
        }
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "4 to 32 pixels"
        )]
        let (w, h) = if aspect >= 1. {
            (32, (32. / aspect).max(4.) as u32)
        } else {
            ((32. * aspect).max(4.) as u32, 32)
        };
        if self.blurs.len() > 240 {
            self.blurs.clear();
        }
        self.blurs
            .entry((hash.to_owned(), w, h))
            .or_insert_with(|| {
                let mut pixels = blurhash_pixels(hash, w, h)?;
                for p in pixels.as_chunks_mut::<4>().0 {
                    p.swap(0, 2);
                }
                let buffer = image::RgbaImage::from_raw(w, h, pixels)?;
                Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
            })
            .clone()
    }

    /// The artwork of object `object` of installed pack `pack`, for the picker; the first ask
    /// fetches it.
    pub fn art(
        &mut self,
        pack: [u8; 16],
        object: u32,
        cx: &mut Context<Self>,
    ) -> Option<Arc<Image>> {
        if let Some(art) = self.art.get(&(pack, object)) {
            return art.clone();
        }
        self.art.insert((pack, object), None);
        let core = core(cx);
        let work = Arc::clone(&core);
        let task = core.spawn(async move { work.pack_item(pack, object).await });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(bytes)) = task.await {
                let _gone = this.update(cx, |this, cx| {
                    this.art
                        .insert((pack, object), crate::core::model::image_of(bytes));
                    redraw(cx);
                });
            }
        })
        .detach();
        None
    }

    /// What account `id` is called; the first ask looks it up.
    pub fn name(&mut self, id: [u8; 16], cx: &mut Context<Self>) -> String {
        if let Some(name) = self.names.get(&id) {
            return name.clone();
        }
        self.names.insert(id, String::new());
        let core = core(cx);
        let work = Arc::clone(&core);
        let task = core.spawn(async move { work.known(id).await });
        cx.spawn(async move |this, cx| {
            let known: Result<Known, CoreError> = match task.await {
                Ok(known) => known,
                Err(_) => return,
            };
            if let Ok(known) = known {
                let name = if known.name.is_empty() {
                    known.username
                } else {
                    known.name
                };
                let _gone = this.update(cx, |this, cx| {
                    this.names.insert(id, name);
                    redraw(cx);
                });
            }
        })
        .detach();
        String::new()
    }
}

/// How far a message's files have gone up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    /// 0 to 1, over all its files.
    pub fraction: f32,
    /// The connection dropped: it goes on when it is back, or on Resume.
    pub paused: bool,
}

impl Progress {
    /// Whole percent, rounded down.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "0 to 100"
    )]
    pub fn percent(self) -> u32 {
        (self.fraction * 100.).floor() as u32
    }

    /// What a screen reader hears.
    pub fn spoken(self) -> String {
        if self.paused {
            format!("Paused at {}%. Waiting for a connection", self.percent())
        } else {
            format!("Sending, {}%", self.percent())
        }
    }
}

/// Encoded picture bytes decoded for the viewer, off the main thread.
pub fn decode_for_viewer(bytes: Vec<u8>) -> Option<Pic> {
    decode(bytes, VIEWER_SIDE)
}

/// Encoded picture bytes as something GPUI draws, at most `side` pixels a side: a GIF as it
/// is (GPUI plays it), anything else decoded, turned the way its camera held it, scaled.
fn decode(bytes: Vec<u8>, side: u32) -> Option<Pic> {
    if bytes.starts_with(b"GIF") {
        return Some(Pic::Moving(Arc::new(Image::from_bytes(
            ImageFormat::Gif,
            bytes,
        ))));
    }
    let picture = super::files::upright(&bytes)?;
    let small = if picture.width().max(picture.height()) > side {
        picture.thumbnail(side, side)
    } else {
        picture
    };
    let mut pixels = small.into_rgba8();
    // GPUI's textures are BGRA.
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Some(Pic::Still(Arc::new(RenderImage::new(vec![Frame::new(
        pixels,
    )]))))
}
