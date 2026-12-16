//! A pack being made (D-0328, D-0329): its name and author, its stickers, and Share.
//!
//! - **Add**: pictures and animations (PNG, WebP, JPEG, GIF, APNG), many at once, from the
//!   file dialog, dropped on the page, or pasted; or a `.wastickers` or zip pack, whose name
//!   and author fill in an unnamed pack. As many as there is room for (60 a pack). The core
//!   makes each into a 512 × 512 sticker (an animation at the speed, and boomerang, chosen
//!   above the grid), and the grid shows exactly what it made.
//! - **A sticker**, chosen in the grid: its 1 to 3 emoji, typed or from the system's emoji
//!   panel, as chips; its description for screen readers; motion for a still one (eight
//!   presets); a sound (an m4a file, or one of Songbird's built-in sounds), played on a
//!   click; its place; Use as cover; Remove.
//! - **Share pack** publishes it with a link (and **Update pack** with a new link once it
//!   changed: the version before keeps working for stickers already sent).
//! - **Delete** goes back to My stickers, with Undo for a moment.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardEntry, Context, Entity, ExternalPaths, FocusHandle,
    Focusable as _, FontWeight, ImageFormat, KeyDownEvent, PathPromptOptions, Pixels, Point, Role,
    SharedString, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{
    Core, CoreError, DEFAULT_EMOJI, DraftInfo, DraftSticker, PackKind, StickerMotion,
    StickerPlayback,
};

use super::art::{self, Voice};
use super::emoji::{self, MOST};
use super::hear::{self, BUILT_IN_SOUNDS, Heard};
use super::import::{self, FileKind, Source};
use super::maker;
use super::shelf::shelf;
use super::{act, copy_link, said, spoken};
use crate::core::model::{run, send};
use crate::design::overlay::{self, item};
use crate::design::{
    Icon, Look, button, c, empty_state, field, footnote, hint, icon, icon_btn, labelled_field,
    look, section_title, segmented, text, toast, toggle,
};
use crate::rich::bubbles::pressable;
use crate::shell::{nav, page};

mod kinds;

/// The most stickers a pack holds.
const MAX_STICKERS: usize = 60;
/// The speeds an imported animation plays at, in percent of its own, and their names.
const SPEEDS: [(u32, &str); 3] = [(50, "0.5×"), (100, "1×"), (200, "2×")];
/// The pause after typing before words are kept.
const PAUSE: Duration = Duration::from_millis(500);
/// A sticker's cell, and its artwork.
const CELL: f32 = 88.;
const ART: f32 = 72.;
/// The chosen sticker, large.
const BIG: f32 = 144.;
/// The most packs being made Add to my pack… lists.
const MOST_LISTED: usize = 12;

/// What a pack being made is called on screen.
pub fn title_of(title: &str) -> String {
    if title.trim().is_empty() {
        "Untitled pack".to_owned()
    } else {
        title.to_owned()
    }
}

/// Create a pack: a menu of the kinds made here, stickers, a chat scene or emoticons (D-0331).
pub fn create_menu(at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let kinds = [
        ("Stickers", Icon::Sticker, PackKind::Stickers),
        ("Chat scene", Icon::Image, PackKind::Scene),
        ("Emoticons", Icon::Smile, PackKind::Emoticons),
    ];
    let items = kinds
        .into_iter()
        .map(|(label, glyph, kind)| {
            item(label, move |window, cx| create_of(kind, None, window, cx)).icon(glyph)
        })
        .collect();
    overlay::menu(at, items, window, cx);
}

/// Makes a sticker pack, puts the sticker of message (author, id) in it when one is given, and
/// opens it.
pub fn create(message: Option<([u8; 16], [u8; 16])>, window: &mut Window, cx: &mut App) {
    create_of(PackKind::Stickers, message, window, cx);
}

/// Makes a pack of `kind` and opens it.
fn create_of(
    kind: PackKind,
    message: Option<([u8; 16], [u8; 16])>,
    window: &mut Window,
    cx: &mut App,
) {
    let handle = window.window_handle();
    send(
        cx,
        move |core| async move {
            let draft = core
                .create_draft_of(kind, String::new(), String::new())
                .await?;
            if let Some((author, id)) = message {
                core.add_message_sticker_to_draft(draft, author, id).await?;
            }
            Ok(draft)
        },
        move |made: Result<[u8; 16], songbird_session::CoreError>, cx| match made {
            Ok(draft) => {
                let _closed = handle.update(cx, |_, window, cx| open(draft, window, cx));
            }
            Err(e) => toast::show(said(&e), cx),
        },
    );
}

/// The menu of Add to my pack… for the sticker of message (author, id), at `at`.
pub fn add_message_menu(
    author: [u8; 16],
    id: [u8; 16],
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let s = shelf(cx);
    let (drafts, pending) = {
        let s = s.read(cx);
        (s.now().drafts.clone(), s.pending().map(|p| p.draft))
    };
    let mut items: Vec<_> = drafts
        .into_iter()
        .filter(|d| Some(d.id) != pending && d.stickers.len() < MAX_STICKERS)
        .take(MOST_LISTED)
        .map(|d| {
            let (draft, title) = (d.id, title_of(&d.title));
            item(title.clone(), move |_, cx| {
                let title = title.clone();
                send(
                    cx,
                    move |core| async move {
                        core.add_message_sticker_to_draft(draft, author, id).await
                    },
                    move |added, cx| match added {
                        Ok(_) => toast::show(format!("Added to “{title}”"), cx),
                        Err(e) => toast::show(said(&e), cx),
                    },
                );
            })
            .icon(Icon::Sticker)
        })
        .collect();
    let first = items.is_empty();
    let mut new = item("New pack…", move |window, cx| {
        create(Some((author, id)), window, cx)
    })
    .icon(Icon::Plus);
    if !first {
        new = new.rule();
    }
    items.push(new);
    overlay::menu(at, items, window, cx);
}

/// Opens the pack being made `draft`.
pub fn open(draft: [u8; 16], window: &mut Window, cx: &mut App) {
    let info = shelf(cx)
        .read(cx)
        .now()
        .drafts
        .iter()
        .find(|d| d.id == draft)
        .cloned();
    let view = cx.new(|cx| {
        let mut field_of =
            |placeholder: &'static str, value: String, cx: &mut Context<DraftPage>| {
                cx.new(|cx| {
                    let mut state = InputState::new(window, cx).placeholder(placeholder);
                    state.set_value(value, window, cx);
                    state
                })
            };
        let title = field_of(
            "Name the pack",
            info.as_ref().map(|d| d.title.clone()).unwrap_or_default(),
            cx,
        );
        let author = field_of(
            "Nobody named",
            info.as_ref().map(|d| d.author.clone()).unwrap_or_default(),
            cx,
        );
        let emoji_field = field_of("Type or pick an emoji", String::new(), cx);
        let description = field_of("What it shows", String::new(), cx);
        let name_field = field_of("Add a name", String::new(), cx);
        cx.subscribe_in(
            &name_field,
            window,
            |this: &mut DraftPage, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.name_entered(window, cx);
                }
            },
        )
        .detach();
        for words in [&title, &author] {
            cx.subscribe(words, |this: &mut DraftPage, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    this.words_changed(cx);
                }
            })
            .detach();
        }
        cx.subscribe_in(
            &emoji_field,
            window,
            |this: &mut DraftPage, _, event: &InputEvent, window, cx| {
                if let InputEvent::Change = event {
                    this.emoji_typed(window, cx);
                }
            },
        )
        .detach();
        cx.subscribe(
            &description,
            |this: &mut DraftPage, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    this.description_changed(cx);
                }
            },
        )
        .detach();
        let s = shelf(cx);
        cx.observe(&s, |_, _, cx| cx.notify()).detach();
        DraftPage {
            id: draft,
            window: window.window_handle(),
            focus: cx.focus_handle(),
            playback: StickerPlayback::default(),
            working: false,
            fill_words: None,
            title,
            author,
            words_asked: 0,
            words_problem: None,
            chosen: None,
            emoji_field,
            name_field,
            description,
            scenes: kinds::Scenes::new(),
            item_asked: 0,
            item_problem: None,
            sync_item: false,
            adding: None,
            add_problems: Vec::new(),
            publishing: false,
            publish_problem: None,
        }
    });
    let focus = view.read(cx).focus.clone();
    nav::push(format!("draft-{}", nav::hex(&draft)), view, cx);
    // Pasting needs the page to hold the focus.
    window.focus(&focus, cx);
}

/// What is waiting to become stickers.
enum Queued {
    /// A file: a picture, an animation or an archive.
    File(PathBuf),
    /// A picture pasted.
    Pasted(Source),
}

/// What one queued thing made.
struct Made {
    stickers: Vec<[u8; 16]>,
    problems: Vec<String>,
    /// An archive's pack name and author.
    words: Option<(String, String)>,
}

struct DraftPage {
    id: [u8; 16],
    /// The page's window, where the sticker maker opens.
    window: gpui_kit::AnyWindowHandle,
    /// The page's focus, for pasting.
    focus: FocusHandle,
    /// How an imported animation plays.
    playback: StickerPlayback,
    /// Motion or a sound is being given to the chosen sticker.
    working: bool,
    /// An archive's name and author, for the fields at the next draw (filling needs the
    /// window).
    fill_words: Option<(String, String)>,
    title: Entity<InputState>,
    author: Entity<InputState>,
    /// Counts the edits of the name, so only the last one is kept after the pause.
    words_asked: u64,
    words_problem: Option<SharedString>,
    /// The sticker being edited.
    chosen: Option<[u8; 16]>,
    emoji_field: Entity<InputState>,
    /// A name being typed for the chosen emoticon.
    name_field: Entity<InputState>,
    description: Entity<InputState>,
    /// Scene artwork, decoded at a scene's size.
    scenes: kinds::Scenes,
    item_asked: u64,
    item_problem: Option<SharedString>,
    /// The chosen sticker changed: its description goes into the field at the next draw
    /// (filling it needs the window).
    sync_item: bool,
    /// Pictures made so far, and in all.
    adding: Option<(usize, usize)>,
    add_problems: Vec<SharedString>,
    publishing: bool,
    publish_problem: Option<SharedString>,
}

/// Makes one queued thing into stickers of `draft`, at most `room` of them: a file or a paste
/// is imported (an animation at `playback`), an archive's stickers one after another.
async fn make(
    core: &Arc<Core>,
    draft: [u8; 16],
    next: Queued,
    room: usize,
    playback: StickerPlayback,
    kind: PackKind,
) -> Made {
    let mut made = Made {
        stickers: Vec::new(),
        problems: Vec::new(),
        words: None,
    };
    let sources = match next {
        Queued::Pasted(source) => vec![source],
        Queued::File(path) => {
            let name = import::file_name(&path);
            let read = tokio::task::spawn_blocking(move || match import::kind_of(&path) {
                FileKind::Archive => {
                    import::archive(&path).map(|a| (a.stickers, Some((a.title, a.author))))
                }
                _ => import::picture(&path).map(|s| (vec![s], None)),
            })
            .await;
            match read {
                Ok(Ok((sources, words))) => {
                    made.words = words.filter(|(t, a)| !t.is_empty() || !a.is_empty());
                    if sources.is_empty() {
                        made.problems
                            .push(format!("{name}: there are no stickers in it."));
                    }
                    sources
                }
                Ok(Err(why)) => {
                    made.problems.push(format!("{name}: {}", why.words()));
                    return made;
                }
                Err(_) => return made,
            }
        }
    };
    let over = sources.len().saturating_sub(room);
    for source in sources.into_iter().take(room) {
        let added = async {
            match kind {
                PackKind::Scene => {
                    core.add_scene_to_draft(draft, source.bytes, String::new())
                        .await
                }
                PackKind::Emoticons => {
                    let name = kinds::name_from(&source.name);
                    core.add_emoticon_to_draft(draft, source.bytes, vec![name], String::new())
                        .await
                }
                PackKind::Stickers | PackKind::Sounds => {
                    let sticker = core.import_sticker(source.bytes, playback).await?;
                    core.add_made_to_draft(
                        draft,
                        sticker.webp,
                        None,
                        vec![DEFAULT_EMOJI.to_owned()],
                        String::new(),
                    )
                    .await
                }
            }
        };
        match added.await {
            Ok(id) => made.stickers.push(id),
            Err(e) => made.problems.push(format!("{}: {}", source.name, said(&e))),
        }
    }
    if over > 0 {
        made.problems.push(format!(
            "{over} left out: a pack holds up to {} {}s.",
            kinds::room(kind),
            kinds::words(kind).0
        ));
    }
    made
}

/// Puts `webp` in the place of sticker `old` of the pack `info`, with its emoji, description,
/// sound and cover; returns the new sticker's id.
pub(super) async fn replace(
    core: &Arc<Core>,
    info: &DraftInfo,
    old: &DraftSticker,
    webp: Vec<u8>,
) -> Result<[u8; 16], CoreError> {
    let draft = info.id;
    let sound = if old.has_sound {
        Some(core.draft_sticker_sound(draft, old.id).await?)
    } else {
        None
    };
    let new = core
        .add_made_to_draft(
            draft,
            webp,
            sound,
            old.emoji.clone(),
            old.description.clone(),
        )
        .await?;
    core.remove_draft_sticker(draft, old.id).await?;
    let order = info
        .stickers
        .iter()
        .map(|s| if s.id == old.id { new } else { s.id })
        .collect();
    core.order_draft_stickers(draft, order).await?;
    if info.cover == Some(old.id) {
        core.describe_draft(draft, info.title.clone(), info.author.clone(), Some(new))
            .await?;
    }
    Ok(new)
}

impl DraftPage {
    fn info(&self, cx: &mut App) -> Option<DraftInfo> {
        shelf(cx)
            .read(cx)
            .now()
            .drafts
            .iter()
            .find(|d| d.id == self.id)
            .cloned()
    }

    fn sticker(&self, cx: &mut App) -> Option<DraftSticker> {
        let chosen = self.chosen?;
        self.info(cx)?.stickers.into_iter().find(|s| s.id == chosen)
    }

    /// Keeps the name and author after a pause.
    fn words_changed(&mut self, cx: &mut Context<Self>) {
        self.words_asked += 1;
        let asked = self.words_asked;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _gone = this.update(cx, |this, cx| {
                if this.words_asked == asked {
                    this.describe(None, cx);
                }
            });
        })
        .detach();
    }

    /// Writes the name, the author and the cover (`cover`, else the one it has).
    fn describe(&mut self, cover: Option<[u8; 16]>, cx: &mut Context<Self>) {
        let draft = self.id;
        let title = self.title.read(cx).value().to_string();
        let author = self.author.read(cx).value().to_string();
        let cover = cover.or_else(|| self.info(cx).and_then(|d| d.cover));
        run(
            cx,
            move |core| async move { core.describe_draft(draft, title, author, cover).await },
            |this: &mut Self, done, cx| {
                this.words_problem = done.err().map(|e| said(&e));
                cx.notify();
            },
        );
    }

    fn choose(&mut self, sticker: [u8; 16], cx: &mut Context<Self>) {
        self.chosen = (self.chosen != Some(sticker)).then_some(sticker);
        self.item_problem = None;
        self.sync_item = true;
        cx.notify();
    }

    /// Writes the chosen sticker's emoji and description.
    fn update_item(&mut self, emoji: Vec<String>, cx: &mut Context<Self>) {
        let Some(sticker) = self.chosen else {
            return;
        };
        if emoji.is_empty() {
            self.item_problem = Some("A sticker stands for 1 to 3 emoji.".into());
            cx.notify();
            return;
        }
        let draft = self.id;
        let description = self.description.read(cx).value().to_string();
        run(
            cx,
            move |core| async move {
                core.update_draft_sticker(draft, sticker, emoji, description)
                    .await
            },
            |this: &mut Self, done, cx| {
                this.item_problem = done.err().map(|e| said(&e));
                cx.notify();
            },
        );
    }

    /// What was typed into the emoji field becomes chips; anything else is dropped.
    fn emoji_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.emoji_field.read(cx).value().to_string();
        if typed.is_empty() {
            return;
        }
        self.emoji_field
            .update(cx, |s, cx| s.set_value("", window, cx));
        let Some(sticker) = self.sticker(cx) else {
            return;
        };
        let kept = emoji::add(&sticker.emoji, &typed);
        if kept.len() == MOST && emoji::emoji_in(&typed).len() + sticker.emoji.len() > MOST {
            self.item_problem = Some("A sticker stands for at most 3 emoji.".into());
        }
        if kept != sticker.emoji {
            self.update_item(kept, cx);
        }
        cx.notify();
    }

    fn drop_emoji(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(sticker) = self.sticker(cx) else {
            return;
        };
        let mut kept = sticker.emoji;
        if kept.len() <= 1 {
            self.item_problem = Some("A sticker stands for at least one emoji.".into());
            cx.notify();
            return;
        }
        kept.remove(at);
        self.update_item(kept, cx);
    }

    fn description_changed(&mut self, cx: &mut Context<Self>) {
        // Filling the field for the chosen sticker is no change to keep.
        let typed = self.description.read(cx).value().to_string();
        if self.sticker(cx).is_none_or(|s| s.description == typed) {
            return;
        }
        self.item_asked += 1;
        let asked = self.item_asked;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _gone = this.update(cx, |this, cx| {
                if this.item_asked == asked
                    && let Some(sticker) = this.sticker(cx)
                {
                    match this.kind(cx) {
                        PackKind::Stickers | PackKind::Sounds => {
                            this.update_item(sticker.emoji, cx);
                        }
                        kind => this.update_kind_item(&sticker, kind, cx),
                    }
                }
            });
        })
        .detach();
    }

    /// Moves the chosen sticker one place earlier or later.
    fn shift(&mut self, by: isize, cx: &mut Context<Self>) {
        let (Some(chosen), Some(info)) = (self.chosen, self.info(cx)) else {
            return;
        };
        let mut order: Vec<[u8; 16]> = info.stickers.iter().map(|s| s.id).collect();
        let Some(at) = order.iter().position(|s| *s == chosen) else {
            return;
        };
        let Some(to) = at.checked_add_signed(by).filter(|t| *t < order.len()) else {
            return;
        };
        order.swap(at, to);
        let draft = self.id;
        act(cx, move |core| async move {
            core.order_draft_stickers(draft, order).await
        });
    }

    fn remove_item(&mut self, cx: &mut Context<Self>) {
        let Some(sticker) = self.chosen.take() else {
            return;
        };
        let draft = self.id;
        shelf(cx).update(cx, |s, cx| s.forget_draft_art(draft, sticker, cx));
        act(cx, move |core| async move {
            core.remove_draft_sticker(draft, sticker).await
        });
        cx.notify();
    }

    /// Asks for pictures, animations or packs, as many as there is room for.
    fn pick(&mut self, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else {
                return;
            };
            let _gone = this.update(cx, |this, cx| this.add_files(paths, cx));
        })
        .detach();
    }

    /// Files picked or dropped: pictures, animations and archives become stickers.
    fn add_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.add_problems.clear();
        let (taken, others): (Vec<PathBuf>, Vec<PathBuf>) = paths
            .into_iter()
            .partition(|p| matches!(import::kind_of(p), FileKind::Picture | FileKind::Archive));
        let sounds = others
            .iter()
            .filter(|p| import::kind_of(p) == FileKind::Sound)
            .count();
        if sounds > 0 {
            self.add_problems.push(
                format!("{sounds} left out: choose a sticker, then give it a sound under Sound.")
                    .into(),
            );
        }
        if others.len() > sounds {
            self.add_problems.push(
                format!(
                    "{} left out: stickers are made from PNG, WebP, JPEG, GIF and APNG files, or .wastickers and zip packs.",
                    others.len() - sounds
                )
                .into(),
            );
        }
        self.queue(taken.into_iter().map(Queued::File).collect(), cx);
    }

    /// Cmd+V (Ctrl+V) on the page: a copied picture or file becomes a sticker. In a field,
    /// the field takes the paste.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        if k.key != "v" || !k.modifiers.secondary(cx) {
            return;
        }
        let fields = [
            &self.title,
            &self.author,
            &self.emoji_field,
            &self.name_field,
            &self.description,
        ];
        if fields
            .iter()
            .any(|f| f.read(cx).focus_handle(cx).is_focused(window))
        {
            return;
        }
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let mut queued = Vec::new();
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(image) => {
                    if matches!(
                        image.format,
                        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Webp | ImageFormat::Gif
                    ) {
                        queued.push(Queued::Pasted(Source {
                            name: "The pasted picture".to_owned(),
                            bytes: image.bytes.clone(),
                        }));
                    }
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    queued.extend(
                        paths
                            .paths()
                            .iter()
                            .filter(|p| {
                                matches!(import::kind_of(p), FileKind::Picture | FileKind::Archive)
                            })
                            .cloned()
                            .map(Queued::File),
                    );
                }
                ClipboardEntry::String(_) => {}
            }
        }
        if queued.is_empty() {
            return;
        }
        cx.stop_propagation();
        self.add_problems.clear();
        self.queue(queued, cx);
    }

    fn queue(&mut self, mut queued: Vec<Queued>, cx: &mut Context<Self>) {
        if queued.is_empty() {
            cx.notify();
            return;
        }
        // One still picture is cut in the maker; many, animations and packs go straight in.
        if queued.len() == 1 && self.adding.is_none() && self.kind(cx) == PackKind::Stickers {
            let one = match &queued[0] {
                Queued::Pasted(source) => Some(source.bytes.clone()),
                Queued::File(path) if import::kind_of(path) == FileKind::Picture => {
                    import::picture(path).ok().map(|s| s.bytes)
                }
                Queued::File(_) => None,
            };
            if let Some(bytes) = one.filter(|b| maker::is_still(b)) {
                queued.clear();
                self.make(maker::Start::Picture(bytes), cx);
                return;
            }
        }
        if self.adding.is_some() {
            self.add_problems
                .push("Wait for the stickers being made, then add more.".into());
            cx.notify();
            return;
        }
        self.adding = Some((0, queued.len()));
        cx.notify();
        self.add_next(queued.into(), cx);
    }

    /// Makes the next queued thing into stickers of the pack.
    fn add_next(&mut self, mut queue: VecDeque<Queued>, cx: &mut Context<Self>) {
        let Some(next) = queue.pop_front() else {
            self.adding = None;
            cx.notify();
            return;
        };
        let draft = self.id;
        let have = self.info(cx).map_or(0, |d| d.stickers.len());
        let kind = self.kind(cx);
        let room = kinds::room(kind).saturating_sub(have);
        let playback = self.playback;
        run(
            cx,
            move |core| async move { make(&core, draft, next, room, playback, kind).await },
            move |this: &mut Self, made: Made, cx| {
                // The first one made is chosen, for its emoji.
                if this.chosen.is_none()
                    && let Some(first) = made.stickers.first()
                {
                    this.chosen = Some(*first);
                    this.sync_item = true;
                }
                this.add_problems
                    .extend(made.problems.into_iter().map(SharedString::from));
                if let Some(words) = made.words {
                    this.fill_words = Some(words);
                }
                if let Some((done, _)) = &mut this.adding {
                    *done += 1;
                }
                this.add_next(queue, cx);
            },
        );
    }

    /// Opens the sticker maker from `start`; the sticker it saves is chosen.
    fn make(&mut self, start: maker::Start, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        let saved: maker::Saved = std::rc::Rc::new(move |id, _, cx| {
            let _gone = page.update(cx, |page, cx| page.choose(id, cx));
        });
        let draft = self.id;
        let _opened = self.window.update(cx, |_, window, cx| {
            maker::open(draft, start, saved, window, cx);
        });
    }

    /// Gives the chosen still sticker `motion`: the core makes it again as a loop, which
    /// takes its place (and its emoji, description, sound and cover).
    fn give_motion(&mut self, motion: StickerMotion, cx: &mut Context<Self>) {
        let (Some(info), Some(old)) = (self.info(cx), self.sticker(cx)) else {
            return;
        };
        if self.working {
            return;
        }
        self.working = true;
        self.item_problem = None;
        cx.notify();
        let draft = self.id;
        let (gone, old) = (old.clone(), old.id);
        run(
            cx,
            move |core| async move {
                let old = gone;
                let art = core.draft_sticker_art(draft, old.id).await?;
                let made = core.animate_sticker(art, motion).await?;
                replace(&core, &info, &old, made.webp).await
            },
            move |this: &mut Self, done, cx| {
                this.working = false;
                match done {
                    Ok(new) => {
                        shelf(cx).update(cx, |s, cx| s.forget_draft_art(draft, old, cx));
                        this.chosen = Some(new);
                    }
                    Err(e) => this.item_problem = Some(said(&e)),
                }
                cx.notify();
            },
        );
    }

    /// Gives the chosen sticker the sound `sound` (the core checks it), or takes its sound
    /// away (`None`).
    fn set_sound(&mut self, sound: Option<Vec<u8>>, cx: &mut Context<Self>) {
        let Some(sticker) = self.chosen else {
            return;
        };
        if self.working {
            return;
        }
        self.working = true;
        self.item_problem = None;
        cx.notify();
        let draft = self.id;
        run(
            cx,
            move |core| async move { core.set_draft_sticker_sound(draft, sticker, sound).await },
            |this: &mut Self, done, cx| {
                this.working = false;
                this.item_problem = done.err().map(|e| said(&e));
                cx.notify();
            },
        );
    }

    /// Asks for an m4a file for the chosen sticker's sound.
    fn pick_sound(&mut self, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = if import::kind_of(&path) == FileKind::Sound {
                cx.background_executor()
                    .spawn(async move { import::sound(&path).map_err(|r| r.words()) })
                    .await
            } else {
                Err("A sticker's sound is an m4a file of at most 10 seconds.")
            };
            let _gone = this.update(cx, |this, cx| match read {
                Ok(bytes) => this.set_sound(Some(bytes), cx),
                Err(why) => {
                    this.item_problem = Some(why.into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        if self.publishing {
            return;
        }
        self.publishing = true;
        self.publish_problem = None;
        cx.notify();
        let draft = self.id;
        run(
            cx,
            move |core| async move { core.publish_draft(draft).await },
            |this: &mut Self, link, cx| {
                this.publishing = false;
                match link {
                    Ok(_) => toast::show("Pack shared", cx),
                    Err(e) => this.publish_problem = Some(said(&e)),
                }
                cx.notify();
            },
        );
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        let title = self.info(cx).map(|d| d.title).unwrap_or_default();
        let draft = self.id;
        shelf(cx).update(cx, |s, cx| s.delete_later(draft, title, cx));
        nav::pop(cx);
    }
}

impl DraftPage {
    fn art(&self, sticker: &DraftSticker, side: f32, l: Look, cx: &mut App) -> AnyElement {
        let (draft, id) = (self.id, sticker.id);
        let art = shelf(cx).update(cx, |s, cx| s.draft_art(draft, id, cx));
        let first = sticker.emoji.first().cloned().unwrap_or_default();
        div()
            .size(px(side))
            .child(art::sticker(
                art.into(),
                &first,
                side,
                Voice::of_draft(sticker),
                l.p.muted_foreground,
                cx,
            ))
            .into_any_element()
    }

    /// How an imported animation plays: its speed, and boomerang.
    fn playback_row(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let labels: Vec<SharedString> = SPEEDS.iter().map(|(_, n)| (*n).into()).collect();
        let chosen = SPEEDS
            .iter()
            .position(|(p, _)| *p == self.playback.speed_percent)
            .unwrap_or(1);
        let this = cx.entity().downgrade();
        let speed = segmented(
            "draft-speed",
            "Animation speed",
            &labels,
            chosen,
            l,
            move |i, _, cx| {
                if let Some((percent, _)) = SPEEDS.get(i) {
                    let _gone = this.update(cx, |this, cx| {
                        this.playback.speed_percent = *percent;
                        cx.notify();
                    });
                }
            },
        );
        let this = cx.entity().downgrade();
        let boomerang = toggle(
            "draft-boomerang",
            "Boomerang",
            self.playback.boomerang,
            l,
            move |on, _, cx| {
                let _gone = this.update(cx, |this, cx| {
                    this.playback.boomerang = on;
                    cx.notify();
                });
            },
        );
        div()
            .px_4()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(text(
                "Animations added play at",
                dt::font::SMALL,
                18.,
                l.p.muted_foreground,
            ))
            .child(speed)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(boomerang)
                    .child(text("Boomerang", dt::font::SMALL, 18., l.p.foreground)),
            )
            .into_any_element()
    }

    fn grid(&mut self, info: &DraftInfo, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let count = info.stickers.len();
        let mut cells: Vec<AnyElement> = info
            .stickers
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let id = s.id;
                let on = self.chosen == Some(id);
                let first = s.emoji.first().cloned().unwrap_or_default();
                let tip: SharedString = if s.description.trim().is_empty() {
                    s.emoji.join(" ").into()
                } else {
                    s.description.clone().into()
                };
                pressable(
                    SharedString::from(format!("draft-item-{i}")),
                    Role::Button,
                    spoken(&first, &s.description),
                    l,
                )
                .aria_selected(on)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .size(px(CELL))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .relative()
                .rounded(px(l.r.small))
                .border_2()
                .border_color(c(if on {
                    l.p.primary
                } else {
                    l.p.background.opacity(0.)
                }))
                .when(on, |el| el.bg(c(l.p.accent)))
                .hover(move |s| s.bg(c(l.p.accent)))
                .tooltip(move |_, cx| hint(tip.clone(), cx))
                .on_click(cx.listener(move |this, _, _, cx| this.choose(id, cx)))
                .child(if info.kind == PackKind::Scene {
                    self.scene_cell(id, ART, cx)
                } else {
                    self.art(s, ART, l, cx)
                })
                .when(info.cover == Some(id), |el| {
                    el.child(div().absolute().top(px(4.)).right(px(4.)).child(icon(
                        Icon::Star,
                        12.,
                        l.p.primary,
                    )))
                })
                .into_any_element()
            })
            .collect();
        let (one, many) = kinds::words(info.kind);
        if count < kinds::room(info.kind) && self.adding.is_none() {
            cells.push(
                pressable(
                    "draft-add",
                    Role::Button,
                    format!("Add {}", many.to_lowercase()),
                    l,
                )
                .size(px(CELL))
                .flex()
                .flex_none()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .rounded(px(l.r.small))
                .border_1()
                .border_dashed()
                .border_color(c(l.p.border))
                .hover(move |s| s.bg(c(l.p.accent)))
                .on_click(cx.listener(|this, _, _, cx| this.pick(cx)))
                .child(icon(Icon::Plus, 20., l.p.muted_foreground))
                .child(text("Add", dt::font::SMALL, 16., l.p.muted_foreground))
                .into_any_element(),
            );
        }
        let status = self.adding.map(|(done, all)| {
            let words = format!("Adding {}s… {done} of {all}", one);
            div()
                .id("draft-adding")
                .role(Role::Status)
                .aria_label(SharedString::from(words.clone()))
                .px_4()
                .flex()
                .items_center()
                .gap_2()
                .child(crate::design::spinner(
                    16.,
                    l,
                    crate::rich::bubbles::reduced(cx),
                ))
                .child(text(words, dt::font::SMALL, 18., l.p.muted_foreground))
        });
        let problems = self.add_problems.iter().enumerate().map(|(i, p)| {
            div()
                .id(("draft-add-problem", i))
                .role(Role::Alert)
                .aria_label(p.clone())
                .px_4()
                .child(text(p.clone(), dt::font::SMALL, 18., l.p.destructive))
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .id("draft-grid")
                    .role(Role::Grid)
                    .aria_label(format!("{many} in the pack"))
                    .px_4()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(cells),
            )
            .children(status)
            .children(problems)
            .when(count == 0 && self.adding.is_none(), |el| {
                el.child(footnote(
                    "Add pictures and animations from this computer (PNG, WebP, JPEG, GIF or APNG), or a .wastickers or zip pack: choose them, drop them here, or paste one. Each becomes a 512 × 512 sticker, with nothing of the original file kept.",
                    l,
                ))
            })
            .into_any_element()
    }

    fn editor(&mut self, info: &DraftInfo, l: Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chosen = self.chosen?;
        let at = info.stickers.iter().position(|s| s.id == chosen)?;
        let sticker = info.stickers.get(at)?.clone();
        let count = info.stickers.len();
        let chips = sticker.emoji.iter().enumerate().map(|(i, e)| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .pl_2()
                .pr_1()
                .h(px(32.))
                .rounded_full()
                .bg(c(l.p.secondary))
                .child(text(e.clone(), 18., 22., l.p.foreground))
                .child(
                    icon_btn(("draft-emoji-drop", i), Icon::Close, format!("Remove {e}"))
                        .sized(24., 12.)
                        .on_click(cx.listener(move |this, _, _, cx| this.drop_emoji(i, cx))),
                )
                .into_any_element()
        });
        let full = sticker.emoji.len() >= MOST;
        let emoji_row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .children(chips)
            .when(!full, |el| {
                el.child(field(&self.emoji_field, "Add an emoji", l).w(px(180.)))
                    .when(cfg!(target_os = "macos"), |el| {
                        el.child(
                            icon_btn("draft-emoji-panel", Icon::Smile, "Emoji and symbols")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.emoji_field.update(cx, |s, cx| s.focus(window, cx));
                                    window.show_character_palette();
                                })),
                        )
                    })
            });
        let cover = info.cover == Some(chosen);
        let stickers = matches!(info.kind, PackKind::Stickers | PackKind::Sounds);
        let (left, fields): (AnyElement, AnyElement) = if stickers {
            let left = div()
                .size(px(BIG))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(l.r.card))
                .bg(c(l.p.secondary))
                .child(self.art(&sticker, BIG - 12., l, cx))
                .into_any_element();
            let fields = div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            text("Emoji", dt::font::SMALL, 18., l.p.muted_foreground)
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(emoji_row)
                        .child(text(
                            "1 to 3 emoji. Search finds the sticker by them.",
                            dt::font::SMALL,
                            18.,
                            l.p.muted_foreground,
                        )),
                )
                .child(labelled_field(
                    &self.description,
                    "Description",
                    Some("Read by screen readers, and found by search.".into()),
                    None,
                    l,
                ))
                .child(self.motion(&sticker, l, cx))
                .child(self.sound(&sticker, l, cx))
                .into_any_element();
            (left, fields)
        } else {
            self.kind_editor(info, &sticker, l, cx)
        };
        let problem = self.item_problem.clone().map(|p| {
            div()
                .id("draft-item-problem")
                .role(Role::Alert)
                .aria_label(p.clone())
                .child(text(p, dt::font::SMALL, 18., l.p.destructive))
        });
        Some(
            crate::design::card(l)
                .mx_4()
                .flex()
                .gap_4()
                .child(left)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(fields)
                        .children(problem)
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .child(
                                    button("draft-earlier", "Earlier")
                                        .small()
                                        .icon(Icon::ArrowLeft)
                                        .disabled(at == 0)
                                        .on_click(cx.listener(|this, _, _, cx| this.shift(-1, cx))),
                                )
                                .child(
                                    button("draft-later", "Later")
                                        .small()
                                        .icon(Icon::ChevronRight)
                                        .disabled(at + 1 == count)
                                        .on_click(cx.listener(|this, _, _, cx| this.shift(1, cx))),
                                )
                                .child(
                                    button(
                                        "draft-cover",
                                        if cover { "The cover" } else { "Use as cover" },
                                    )
                                    .small()
                                    .icon(Icon::Star)
                                    .disabled(cover)
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.describe(Some(chosen), cx);
                                        },
                                    )),
                                )
                                .when(stickers, |el| {
                                    el.child(
                                        button("draft-words", "Text and outline")
                                            .small()
                                            .icon(Icon::Edit)
                                            .disabled(self.working)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(s) = this.sticker(cx) {
                                                    this.make(maker::Start::Sticker(s), cx);
                                                }
                                            })),
                                    )
                                })
                                .child(
                                    button("draft-remove-item", "Remove")
                                        .small()
                                        .outline()
                                        .icon(Icon::Trash)
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.remove_item(cx)),
                                        ),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The chosen sticker's motion: presets for a still one; an animated one says so.
    fn motion(&self, sticker: &DraftSticker, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let heading = text("Motion", dt::font::SMALL, 18., l.p.muted_foreground)
            .font_weight(FontWeight::SEMIBOLD);
        let column = div().flex().flex_col().gap(px(6.)).child(heading);
        if sticker.duration_ms > 0 {
            let secs = f64::from(sticker.duration_ms) / 1000.;
            return column
                .child(text(
                    format!("Animated, a {secs:.1} s loop."),
                    dt::font::SMALL,
                    18.,
                    l.p.foreground,
                ))
                .into_any_element();
        }
        let presets = StickerMotion::ALL.iter().enumerate().map(|(i, m)| {
            let motion = *m;
            button(("draft-motion", i), motion_name(motion))
                .small()
                .ghost()
                .disabled(self.working)
                .on_click(cx.listener(move |this, _, _, cx| this.give_motion(motion, cx)))
                .into_any_element()
        });
        column
            .child(div().flex().flex_wrap().gap_1().children(presets))
            .child(text(
                "Makes it a short loop that starts at rest.",
                dt::font::SMALL,
                18.,
                l.p.muted_foreground,
            ))
            .into_any_element()
    }

    /// The chosen sticker's sound: Play and Remove, or a file and the built-in sounds.
    fn sound(&self, sticker: &DraftSticker, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let heading = text("Sound", dt::font::SMALL, 18., l.p.muted_foreground)
            .font_weight(FontWeight::SEMIBOLD);
        let (draft, id) = (self.id, sticker.id);
        let buttons = div().flex().flex_wrap().gap_2();
        let buttons = if sticker.has_sound {
            buttons
                .child(
                    button("draft-sound-play", "Play")
                        .small()
                        .icon(Icon::Volume)
                        .on_click(move |_, _, cx| {
                            hear::play(Heard::Draft { draft, sticker: id }, cx);
                        }),
                )
                .child(
                    button("draft-sound-remove", "Remove sound")
                        .small()
                        .outline()
                        .disabled(self.working)
                        .on_click(cx.listener(|this, _, _, cx| this.set_sound(None, cx))),
                )
        } else {
            let this = cx.entity().downgrade();
            buttons
                .child(
                    button("draft-sound-file", "Choose a file…")
                        .small()
                        .icon(Icon::Volume)
                        .disabled(self.working)
                        .on_click(cx.listener(|this, _, _, cx| this.pick_sound(cx))),
                )
                .child(
                    button("draft-sound-built-in", "Built-in sounds")
                        .small()
                        .ghost()
                        .disabled(self.working)
                        .on_click(move |event, window, cx| {
                            let items = BUILT_IN_SOUNDS
                                .iter()
                                .map(|(name, bytes)| {
                                    let this = this.clone();
                                    item(*name, move |_, cx| {
                                        let _gone = this.update(cx, |this, cx| {
                                            this.set_sound(Some(bytes.to_vec()), cx);
                                        });
                                    })
                                })
                                .collect();
                            overlay::menu(event.position(), items, window, cx);
                        }),
                )
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(heading)
            .child(buttons)
            .child(text(
                "Plays when someone clicks the sticker. An m4a file, at most 10 seconds.",
                dt::font::SMALL,
                18.,
                l.p.muted_foreground,
            ))
            .into_any_element()
    }

    fn share(&self, info: &DraftInfo, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let (label, note) = match (&info.published, info.unpublished_changes) {
            (None, _) => (
                Some("Share pack"),
                "Sharing makes a link. Anyone with the link, or with one of its stickers, can add the whole pack. Your name is on it only if you typed one above.",
            ),
            (Some(_), true) => (
                Some("Update pack"),
                "Updating makes a new link with your changes. The link before keeps working for the stickers already sent.",
            ),
            (Some(_), false) => (None, "Shared. Send the link to anyone you like."),
        };
        let link = info.published.as_ref().map(|(_, link)| link.clone());
        let problem = self.publish_problem.clone().map(|p| {
            div()
                .id("draft-publish-problem")
                .role(Role::Alert)
                .aria_label(p.clone())
                .child(text(p, dt::font::SMALL, 18., l.p.destructive))
        });
        let can = !info.stickers.is_empty() && !self.title.read(cx).value().trim().is_empty();
        div()
            .px_4()
            .flex()
            .flex_col()
            .gap_2()
            .children(link.map(|link| {
                let copied = link.clone();
                let opened = link.clone();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded(px(l.r.control))
                    .bg(c(l.p.secondary))
                    .child(icon(Icon::Link, 16., l.p.muted_foreground))
                    .child(
                        text(link, dt::font::SMALL, 18., l.p.foreground)
                            .flex_1()
                            .min_w_0()
                            .text_ellipsis()
                            .whitespace_nowrap(),
                    )
                    .child(
                        button("draft-copy-link", "Copy")
                            .small()
                            .on_click(move |_, _, cx| copy_link(&copied, cx)),
                    )
                    .child(
                        button("draft-open-link", "View")
                            .small()
                            .ghost()
                            .on_click(move |_, window, cx| super::open_link(&opened, window, cx)),
                    )
            }))
            .child(text(note, dt::font::SMALL, 18., l.p.muted_foreground))
            .children(problem)
            .children(label.map(|label| {
                div().child(
                    button(
                        "draft-publish",
                        if self.publishing { "Sharing…" } else { label },
                    )
                    .primary()
                    .icon(Icon::Share)
                    .disabled(self.publishing || !can)
                    .on_click(cx.listener(|this, _, _, cx| this.publish(cx))),
                )
            }))
            .children(self.scene_actions(info, cx))
            .when(!can && label.is_some(), |el| {
                el.child(text(
                    format!(
                        "Name the pack and add a {} to share it.",
                        kinds::words(info.kind).0
                    ),
                    dt::font::SMALL,
                    18.,
                    l.p.muted_foreground,
                ))
            })
            .into_any_element()
    }
}

impl Render for DraftPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let key = format!("draft-{}", nav::hex(&self.id));
        let Some(info) = self.info(cx) else {
            let body = empty_state(
                Icon::Sticker,
                "This pack is gone",
                "It was deleted.",
                None,
                l,
            );
            return page::page(key, "Pack", Vec::new(), body, window, cx);
        };
        if self
            .chosen
            .is_some_and(|c| !info.stickers.iter().any(|s| s.id == c))
        {
            self.chosen = None;
        }
        if self.sync_item {
            self.sync_item = false;
            let words = self
                .chosen
                .and_then(|c| info.stickers.iter().find(|s| s.id == c))
                .map(|s| s.description.clone())
                .unwrap_or_default();
            self.description
                .update(cx, |s, cx| s.set_value(words, window, cx));
        }
        if let Some((title, author)) = self.fill_words.take()
            && info.title.trim().is_empty()
        {
            self.title
                .update(cx, |s, cx| s.set_value(title, window, cx));
            if info.author.trim().is_empty() {
                self.author
                    .update(cx, |s, cx| s.set_value(author, window, cx));
            }
            self.describe(None, cx);
        }
        let count = info.stickers.len();
        let words_problem = self.words_problem.clone();
        let editor = self.editor(&info, l, cx);
        let body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(section_title("Pack", l))
            .child(
                div()
                    .px_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(labelled_field(&self.title, "Name", None, words_problem, l))
                    .child(labelled_field(
                        &self.author,
                        "Made by",
                        Some("Optional. Leave it empty and no name goes with the pack.".into()),
                        None,
                        l,
                    )),
            )
            .child(section_title(kinds::count_title(info.kind, count), l))
            .when(matches!(info.kind, PackKind::Stickers | PackKind::Sounds), |el| {
                el.child(self.playback_row(l, cx))
            })
            .child(self.grid(&info, l, cx))
            .children(editor)
            .child(section_title("Share", l))
            .child(self.share(&info, l, cx))
            .child(div().pt_4().px_4().child(
                button("draft-delete", "Delete pack")
                    .outline()
                    .icon(Icon::Trash)
                    .on_click(cx.listener(|this, _, _, cx| this.delete(cx))),
            ))
            .child(footnote(
                "Deleting forgets it on this computer. A version you shared stays in your added packs until you remove it.",
                l,
            ));
        page::page(key, title_of(&info.title), Vec::new(), body, window, cx)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(c(l.p.accent)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.add_files(paths.paths().to_vec(), cx);
            }))
    }
}

/// What a motion preset is called on its button.
const fn motion_name(motion: StickerMotion) -> &'static str {
    match motion {
        StickerMotion::Bounce => "Bounce",
        StickerMotion::Wiggle => "Wiggle",
        StickerMotion::Pulse => "Pulse",
        StickerMotion::Spin => "Spin",
        StickerMotion::Shake => "Shake",
        StickerMotion::Float => "Float",
        StickerMotion::Pop => "Pop",
        StickerMotion::Jelly => "Jelly",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_title_reads_untitled() {
        assert_eq!(title_of("  "), "Untitled pack");
        assert_eq!(title_of("Owls"), "Owls");
    }
}
