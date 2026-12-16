//! Making one sticker from a picture, in two steps (the owner's request after D-0331):
//!
//! 1. **Cut**: the picture, large, with the ways to cut under it. **Smart select** lifts the
//!    subjects (Vision on macOS); a click keeps or drops one, and the kept ones glow. Where
//!    the system has no subject finder, **Magic wand** takes the region of a colour clicked
//!    instead. **Freehand** is a lasso drawn with the mouse; **Square** and **Circle** are a
//!    box to drag and resize (arrows move it too, Shift+arrows resize).
//! 2. **Review**: the cut-out on the transparency checkerboard, its outline drawn. **Add
//!    text** (words placed, dragged, resized and turned; five fonts; any fill colour; Simple,
//!    Outline, Shadow or Label) and **Outline** (on or off, its colour and thickness).
//!    **Try again** goes back to step 1; **Save sticker** adds it to the pack.
//!
//! A sticker already in the pack opens at step 2 for its words and outline, which an animated
//! one gets on every frame. The preview is drawn by the same code as the sticker, off the main
//! thread; Cmd+Z and Cmd+Shift+Z undo and redo in step 2.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, FocusHandle, FontWeight,
    ImageSource, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, PathBuilder,
    Pixels, Point, RenderImage, Role, SharedString, Subscription, Task, Window, canvas, div, img,
    point, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{DEFAULT_EMOJI, DraftSticker, StickerFrame, StickerPlayback};

use super::colour::{self, ColourPicker, Picked};
use super::cut::{self, Area, Outline, Picture, Shape};
use super::motion;
use super::said;
use super::shelf::shelf;
use super::text::{self, Font, Layer, Rgb, SWATCHES, Style, Thickness};
use crate::core::model::run;
use crate::design::{
    Icon, Look, button, c, field, footnote, icon_btn, look, overlay, ring, segmented, spinner,
    text as words, toggle,
};

/// The sheet's width.
const SHEET_W: f32 = 760.;
/// The picture's box in step 1, and the sticker's in step 2.
const STAGE: f32 = 420.;
const REVIEW: f32 = 400.;
/// The largest side a picture is worked on at.
const WORK_SIDE: u32 = 1_600;
/// The most bytes a picture may decode into.
const MAX_DECODE: u64 = 256 * 1024 * 1024;
/// A handle's reach, in points.
const HANDLE: f32 = 12.;
/// Keyboard steps: moving (picture or canvas units), resizing, turning.
const NUDGE: f32 = 0.01;
const BIG_NUDGE: f32 = 0.05;
const GROW: f32 = 1.06;
const TURN: f32 = 5.;
/// The most undo steps kept.
const MOST_UNDO: usize = 100;

/// Where making starts.
pub enum Start {
    /// A still picture to cut.
    Picture(Vec<u8>),
    /// A sticker of the pack, for its words and outline.
    Sticker(DraftSticker),
}

/// What happens once a sticker is saved: the pack page chooses it.
pub type Saved = Rc<dyn Fn([u8; 16], &mut Window, &mut App)>;

/// Whether `bytes` is a still picture the maker can cut (an animation goes straight in).
#[must_use]
pub fn is_still(bytes: &[u8]) -> bool {
    let png = bytes.starts_with(b"\x89PNG");
    let jpeg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    let webp = bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP";
    let window = &bytes[..bytes.len().min(4096)];
    let has = |tag: &[u8]| window.windows(tag.len()).any(|w| w == tag);
    (png && !has(b"acTL")) || jpeg || (webp && !has(b"ANIM"))
}

/// The ways to cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// The system's subject finder (macOS).
    Smart,
    /// Regions of a colour (where the system has no subject finder).
    Wand,
    Freehand,
    Square,
    Circle,
}

impl Mode {
    const fn name(self) -> &'static str {
        match self {
            Self::Smart => "Smart select",
            Self::Wand => "Magic wand",
            Self::Freehand => "Freehand",
            Self::Square => "Square",
            Self::Circle => "Circle",
        }
    }

    const fn hint(self) -> &'static str {
        match self {
            Self::Smart => "Click a subject to keep or drop it.",
            Self::Wand => "Click a part to keep it; click it again to drop it.",
            Self::Freehand => "Draw round what to keep.",
            Self::Square | Self::Circle => {
                "Drag to move, the corner to resize. Arrows move it, Shift+arrows resize."
            }
        }
    }
}

/// The ways this system offers.
fn modes() -> Vec<Mode> {
    let first = if cfg!(target_os = "macos") {
        Mode::Smart
    } else {
        Mode::Wand
    };
    vec![first, Mode::Freehand, Mode::Square, Mode::Circle]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Cut,
    Review,
}

/// What a colour picker is choosing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Fill,
    Ink,
    Label,
    Outline,
}

/// What a drag in step 2 does.
#[derive(Debug, Clone, Copy)]
enum Drag {
    Move {
        from: (f32, f32),
        start: (f32, f32),
    },
    Turn {
        start_scale: f32,
        start_turn: f32,
        from_dist: f32,
        from_angle: f32,
    },
}

/// What a drag in step 1 does.
#[derive(Debug, Clone, Copy)]
enum BoxDrag {
    Move { from: (f32, f32), start: Area },
    Resize { start: Area },
}

/// What step 2 can undo.
#[derive(Debug, Clone, PartialEq)]
struct Look2 {
    outline: Option<Outline>,
    layers: Vec<Layer>,
}

/// What a sticker is made of in step 2: one frame, or every frame of an animation.
#[derive(Clone)]
enum Body {
    Still(Picture),
    Moving(Vec<StickerFrame>),
}

impl Body {
    fn first(&self) -> Option<Picture> {
        match self {
            Self::Still(p) => Some(p.clone()),
            Self::Moving(frames) => frames.first().map(|f| Picture {
                rgba: f.rgba.clone(),
                width: f.width,
                height: f.height,
            }),
        }
    }
}

pub struct Maker {
    draft: [u8; 16],
    /// The sticker being given words, when it isn't a new one.
    sticker: Option<DraftSticker>,
    saved: Saved,
    step: Step,
    focus: FocusHandle,

    picture: Option<Arc<Picture>>,
    picture_shown: Option<Arc<RenderImage>>,
    mode: Mode,
    /// Smart select's subjects, or the magic wand's regions, and which are kept.
    parts: Vec<Vec<u8>>,
    kept: Vec<bool>,
    /// The subject finder is working, or couldn't run.
    finding: bool,
    no_subjects: bool,
    lasso: Vec<(f32, f32)>,
    drawing: bool,
    area: Area,
    box_drag: Option<BoxDrag>,
    selection: Option<Arc<RenderImage>>,
    selection_asked: u64,
    stage_at: Rc<Cell<Bounds<Pixels>>>,

    body: Option<Body>,
    now: Look2,
    undo: Vec<Look2>,
    redo: Vec<Look2>,
    before_drag: Option<Look2>,
    chosen: Option<usize>,
    drag: Option<Drag>,
    preview: Option<Arc<RenderImage>>,
    frames: Vec<text::Frame>,
    preview_asked: u64,
    review_at: Rc<Cell<Bounds<Pixels>>>,
    canvas_focus: FocusHandle,
    words_field: Entity<InputState>,
    /// The field changed because a layer was chosen, not typed in.
    filling: bool,
    picking: Option<(Target, Entity<ColourPicker>, Subscription)>,

    working: bool,
    problem: Option<SharedString>,
    /// The accent, for the selection's glow.
    glow: Rgb,
    _tasks: Vec<Task<()>>,
}

/// Opens the maker for pack `draft`.
pub fn open(draft: [u8; 16], start: Start, saved: Saved, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let words_field = cx.new(|cx| InputState::new(window, cx).placeholder("Words"));
        cx.subscribe(
            &words_field,
            |this: &mut Maker, field, event: &InputEvent, cx| {
                if let InputEvent::Change = event
                    && !this.filling
                    && let Some(i) = this.chosen
                {
                    let typed: String = field
                        .read(cx)
                        .value()
                        .chars()
                        .take(text::MAX_CHARS)
                        .collect();
                    if this.now.layers.get(i).is_some_and(|l| l.text != typed) {
                        this.remember();
                        this.now.layers[i].text = typed;
                        this.redraw(cx);
                    }
                }
            },
        )
        .detach();
        let mut maker = Maker {
            draft,
            sticker: None,
            saved,
            step: Step::Cut,
            focus: cx.focus_handle(),
            picture: None,
            picture_shown: None,
            mode: modes()[0],
            parts: Vec::new(),
            kept: Vec::new(),
            finding: false,
            no_subjects: false,
            lasso: Vec::new(),
            drawing: false,
            area: Area {
                x: 0.15,
                y: 0.15,
                w: 0.7,
                h: 0.7,
            },
            box_drag: None,
            selection: None,
            selection_asked: 0,
            stage_at: Rc::new(Cell::new(Bounds::default())),
            body: None,
            now: Look2 {
                outline: Some(Outline {
                    colour: Rgb::WHITE,
                    thickness: Thickness::Medium,
                }),
                layers: Vec::new(),
            },
            undo: Vec::new(),
            redo: Vec::new(),
            before_drag: None,
            chosen: None,
            drag: None,
            preview: None,
            frames: Vec::new(),
            preview_asked: 0,
            review_at: Rc::new(Cell::new(Bounds::default())),
            canvas_focus: cx.focus_handle(),
            words_field,
            filling: false,
            picking: None,
            working: true,
            problem: None,
            glow: Rgb([0x59, 0x99, 0xff]),
            _tasks: Vec::new(),
        };
        match start {
            Start::Picture(bytes) => maker.load_picture(bytes, cx),
            Start::Sticker(sticker) => maker.load_sticker(sticker, cx),
        }
        maker
    });
    let focus = view.read(cx).focus.clone();
    overlay::sheet_wide("Make a sticker", view.into(), SHEET_W, window, cx);
    window.focus(&focus, cx);
}

/// `bytes` decoded within bounds, at most [`WORK_SIDE`] a side.
fn decode(bytes: &[u8]) -> Option<Picture> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_DECODE);
    reader.limits(limits);
    let mut picture = reader.decode().ok()?;
    if picture.width().max(picture.height()) > WORK_SIDE {
        picture = picture.thumbnail(WORK_SIDE, WORK_SIDE);
    }
    let rgba = picture.into_rgba8();
    Some(Picture {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

/// Straight RGBA as a GPUI image.
fn shown(rgba: Vec<u8>, width: u32, height: u32) -> Option<Arc<RenderImage>> {
    image::RgbaImage::from_raw(width, height, rgba).map(motion::texture)
}

fn png(picture: &Picture) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    image::write_buffer_with_format(
        &mut std::io::Cursor::new(&mut out),
        &picture.rgba,
        picture.width,
        picture.height,
        image::ExtendedColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .ok()?;
    Some(out)
}

impl Maker {
    fn load_picture(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            let decoded = cx
                .background_spawn(async move {
                    let p = decode(&bytes)?;
                    let image = shown(p.rgba.clone(), p.width, p.height)?;
                    Some((p, image))
                })
                .await;
            let _gone = this.update(cx, |this, cx| {
                this.working = false;
                match decoded {
                    Some((p, image)) => {
                        this.picture = Some(Arc::new(p));
                        this.picture_shown = Some(image);
                        if this.mode == Mode::Smart {
                            this.find_subjects(cx);
                        }
                    }
                    None => {
                        this.problem =
                            Some("That picture can't be opened: use a PNG, JPEG or WebP.".into());
                    }
                }
                cx.notify();
            });
        });
        self._tasks.push(task);
    }

    fn load_sticker(&mut self, sticker: DraftSticker, cx: &mut Context<Self>) {
        self.step = Step::Review;
        self.now.outline = None;
        let (draft, id, animated) = (self.draft, sticker.id, sticker.duration_ms > 0);
        self.sticker = Some(sticker);
        run(
            cx,
            move |core| async move {
                let art = core.draft_sticker_art(draft, id).await?;
                let body = tokio::task::spawn_blocking(move || {
                    if animated {
                        songbird_session::sticker_frames(&art)
                            .ok()
                            .map(Body::Moving)
                    } else {
                        decode(&art).map(Body::Still)
                    }
                })
                .await
                .ok()
                .flatten();
                Ok::<_, songbird_session::CoreError>(body)
            },
            |this: &mut Self, body, cx| {
                this.working = false;
                match body {
                    Ok(Some(body)) => {
                        this.body = Some(body);
                        this.redraw(cx);
                    }
                    Ok(None) => this.problem = Some("This sticker can't be opened.".into()),
                    Err(e) => this.problem = Some(said(&e)),
                }
                cx.notify();
            },
        );
    }

    // ---- Step 1 ----

    fn find_subjects(&mut self, cx: &mut Context<Self>) {
        let Some(picture) = self.picture.clone() else {
            return;
        };
        if !self.parts.is_empty() || self.finding {
            return;
        }
        self.finding = true;
        cx.notify();
        let task = cx.spawn(async move |this, cx| {
            let found = cx.background_spawn(async move { subjects(&picture) }).await;
            let _gone = this.update(cx, |this, cx| {
                this.finding = false;
                match found {
                    Some(parts) if !parts.is_empty() => {
                        this.kept = vec![true; parts.len()];
                        this.parts = parts;
                    }
                    _ => this.no_subjects = true,
                }
                this.show_selection(cx);
            });
        });
        self._tasks.push(task);
    }

    fn choose_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.problem = None;
        if matches!(mode, Mode::Smart | Mode::Wand) {
            self.parts.clear();
            self.kept.clear();
            self.no_subjects = false;
        }
        if mode == Mode::Smart {
            self.find_subjects(cx);
        }
        if mode == Mode::Circle || mode == Mode::Square {
            self.square_area();
        }
        self.show_selection(cx);
    }

    /// The box made square in the picture's pixels (a circle and a square are).
    fn square_area(&mut self) {
        let Some(p) = &self.picture else {
            return;
        };
        #[expect(clippy::cast_precision_loss, reason = "a picture's sides")]
        let (w, h) = (p.width as f32, p.height as f32);
        let side = (self.area.w * w).min(self.area.h * h);
        let (cx, cy) = (
            self.area.x + self.area.w / 2.,
            self.area.y + self.area.h / 2.,
        );
        self.area.w = side / w;
        self.area.h = side / h;
        self.area.x = (cx - self.area.w / 2.).clamp(0., 1. - self.area.w);
        self.area.y = (cy - self.area.h / 2.).clamp(0., 1. - self.area.h);
    }

    /// The mask the cut keeps now, if any.
    fn mask(&self) -> Option<Vec<u8>> {
        let p = self.picture.as_ref()?;
        let len = p.width as usize * p.height as usize;
        let mask = match self.mode {
            Mode::Smart | Mode::Wand => cut::union(
                self.parts
                    .iter()
                    .zip(&self.kept)
                    .filter(|(_, k)| **k)
                    .map(|(m, _)| m),
                len,
            ),
            Mode::Freehand if self.lasso.len() >= 3 && !self.drawing => {
                cut::lasso_mask(&self.lasso, p.width, p.height)
            }
            Mode::Freehand => return None,
            Mode::Square => cut::shape_mask(self.area, Shape::Square, p.width, p.height),
            Mode::Circle => cut::shape_mask(self.area, Shape::Circle, p.width, p.height),
        };
        mask.iter().any(|v| *v >= 128).then_some(mask)
    }

    /// Draws what is selected over the picture, off the main thread.
    fn show_selection(&mut self, cx: &mut Context<Self>) {
        self.selection_asked += 1;
        let asked = self.selection_asked;
        let Some(p) = self.picture.clone() else {
            return;
        };
        let glow = self.glow;
        let mask = self.mask();
        cx.notify();
        let task = cx.spawn(async move |this, cx| {
            let drawn = cx
                .background_spawn(async move {
                    let mask = mask?;
                    let rgba = cut::selection_overlay(&mask, p.width, p.height, glow);
                    shown(rgba, p.width, p.height)
                })
                .await;
            let _gone = this.update(cx, |this, cx| {
                if this.selection_asked == asked {
                    this.selection = drawn;
                    cx.notify();
                }
            });
        });
        self._tasks.push(task);
    }

    /// Where `at` (window) falls on the picture (0–1), if on it.
    fn on_picture(&self, at: Point<Pixels>) -> Option<(f32, f32)> {
        let p = self.picture.as_ref()?;
        let b = fitted(self.stage_at.get(), p.width, p.height);
        let x = f32::from(at.x - b.origin.x) / f32::from(b.size.width).max(1.);
        let y = f32::from(at.y - b.origin.y) / f32::from(b.size.height).max(1.);
        Some((x, y))
    }

    fn stage_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some((x, y)) = self.on_picture(e.position) else {
            return;
        };
        let inside = (0. ..=1.).contains(&x) && (0. ..=1.).contains(&y);
        match self.mode {
            Mode::Smart | Mode::Wand if inside => self.click_part(x, y, cx),
            Mode::Freehand => {
                self.lasso = vec![(x.clamp(0., 1.), y.clamp(0., 1.))];
                self.drawing = true;
                self.selection = None;
                cx.notify();
            }
            Mode::Square | Mode::Circle => {
                let a = self.area;
                let corner = (a.x + a.w, a.y + a.h);
                let b = fitted(self.stage_at.get(), 1, 1);
                let reach = HANDLE / f32::from(b.size.width).max(1.) * 1.5;
                if (x - corner.0).abs() < reach && (y - corner.1).abs() < reach {
                    self.box_drag = Some(BoxDrag::Resize { start: a });
                } else if x >= a.x && x <= a.x + a.w && y >= a.y && y <= a.y + a.h {
                    self.box_drag = Some(BoxDrag::Move {
                        from: (x, y),
                        start: a,
                    });
                }
            }
            Mode::Smart | Mode::Wand => {}
        }
    }

    fn stage_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if e.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let Some((x, y)) = self.on_picture(e.position) else {
            return;
        };
        let (x, y) = (x.clamp(0., 1.), y.clamp(0., 1.));
        if self.mode == Mode::Freehand && self.drawing {
            if self
                .lasso
                .last()
                .is_none_or(|l| (l.0 - x).abs() + (l.1 - y).abs() > 0.004)
            {
                self.lasso.push((x, y));
                cx.notify();
            }
            return;
        }
        match self.box_drag {
            Some(BoxDrag::Move { from, start }) => {
                self.area.x = (start.x + x - from.0).clamp(0., 1. - start.w);
                self.area.y = (start.y + y - from.1).clamp(0., 1. - start.h);
                cx.notify();
            }
            Some(BoxDrag::Resize { start }) => {
                self.area.w = (x - start.x).clamp(0.05, 1. - start.x);
                self.area.h = (y - start.y).clamp(0.05, 1. - start.y);
                self.square_area();
                cx.notify();
            }
            None => {}
        }
    }

    fn stage_up(&mut self, cx: &mut Context<Self>) {
        if self.drawing {
            self.drawing = false;
            if self.lasso.len() < 3 {
                self.lasso.clear();
            }
            self.show_selection(cx);
        }
        if self.box_drag.take().is_some() {
            self.show_selection(cx);
        }
    }

    /// A click in Smart select or Magic wand: a part is kept or dropped.
    fn click_part(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(p) = self.picture.clone() else {
            return;
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "within the picture"
        )]
        let (px_, py_) = (
            ((x * p.width as f32) as u32).min(p.width - 1),
            ((y * p.height as f32) as u32).min(p.height - 1),
        );
        let at = py_ as usize * p.width as usize + px_ as usize;
        if let Some(i) = self.parts.iter().position(|m| m[at] >= 128) {
            self.kept[i] = !self.kept[i];
            if self.mode == Mode::Wand && !self.kept[i] {
                self.parts.remove(i);
                self.kept.remove(i);
            }
            self.show_selection(cx);
        } else if self.mode == Mode::Wand {
            let task = cx.spawn(async move |this, cx| {
                let region = cx
                    .background_spawn(async move { cut::wand_mask(&p, px_, py_) })
                    .await;
                let _gone = this.update(cx, |this, cx| {
                    this.parts.push(region);
                    this.kept.push(true);
                    this.show_selection(cx);
                });
            });
            self._tasks.push(task);
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let secondary = k.modifiers.secondary(cx);
        if self.step == Step::Review && secondary && k.key == "z" {
            if k.modifiers.shift {
                self.step_redo(cx);
            } else {
                self.step_undo(cx);
            }
            cx.stop_propagation();
            return;
        }
        if secondary || k.modifiers.alt {
            return;
        }
        let step = if k.modifiers.shift { BIG_NUDGE } else { NUDGE };
        match self.step {
            Step::Cut if matches!(self.mode, Mode::Square | Mode::Circle) => {
                let (dx, dy) = match k.key.as_str() {
                    "left" => (-1., 0.),
                    "right" => (1., 0.),
                    "up" => (0., -1.),
                    "down" => (0., 1.),
                    "enter" => {
                        self.next(cx);
                        cx.stop_propagation();
                        return;
                    }
                    _ => return,
                };
                if k.modifiers.shift {
                    self.area.w = (self.area.w + dx * NUDGE).clamp(0.05, 1. - self.area.x);
                    self.area.h = (self.area.h + dy * NUDGE).clamp(0.05, 1. - self.area.y);
                    if dx == 0. {
                        self.area.w = self.area.h;
                    }
                    self.square_area();
                } else {
                    self.area.x = (self.area.x + dx * NUDGE).clamp(0., 1. - self.area.w);
                    self.area.y = (self.area.y + dy * NUDGE).clamp(0., 1. - self.area.h);
                }
                self.show_selection(cx);
                cx.stop_propagation();
            }
            Step::Cut => {
                if k.key == "enter" {
                    self.next(cx);
                    cx.stop_propagation();
                }
            }
            Step::Review => {
                if !self.canvas_focus.is_focused(window) {
                    return;
                }
                let Some(i) = self.chosen else {
                    return;
                };
                let before = self.now.clone();
                let Some(layer) = self.now.layers.get_mut(i) else {
                    return;
                };
                match k.key.as_str() {
                    "left" => layer.centre.0 = (layer.centre.0 - step).clamp(0., 1.),
                    "right" => layer.centre.0 = (layer.centre.0 + step).clamp(0., 1.),
                    "up" => layer.centre.1 = (layer.centre.1 - step).clamp(0., 1.),
                    "down" => layer.centre.1 = (layer.centre.1 + step).clamp(0., 1.),
                    "=" | "+" => layer.scale = (layer.scale * GROW).min(text::MAX_SCALE),
                    "-" => layer.scale = (layer.scale / GROW).max(text::MIN_SCALE),
                    "]" => layer.turn += TURN,
                    "[" => layer.turn -= TURN,
                    "backspace" | "delete" => {
                        self.push_undo(before);
                        self.now.layers.remove(i);
                        self.choose_layer(None, window, cx);
                        self.redraw(cx);
                        cx.stop_propagation();
                        return;
                    }
                    _ => return,
                }
                self.push_undo(before);
                self.redraw(cx);
                cx.stop_propagation();
            }
        }
    }

    /// From step 1 to step 2.
    fn next(&mut self, cx: &mut Context<Self>) {
        let (Some(p), Some(mask)) = (self.picture.clone(), self.mask()) else {
            return;
        };
        self.working = true;
        self.problem = None;
        cx.notify();
        let task = cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move { cut::cut_out(&p, &mask) })
                .await;
            let _gone = this.update(cx, |this, cx| {
                this.working = false;
                match made {
                    Some(cut) => {
                        this.body = Some(Body::Still(cut));
                        this.step = Step::Review;
                        this.redraw(cx);
                    }
                    None => this.problem = Some("Nothing is selected to cut.".into()),
                }
                cx.notify();
            });
        });
        self._tasks.push(task);
    }

    // ---- Step 2 ----

    fn remember(&mut self) {
        let now = self.now.clone();
        self.push_undo(now);
    }

    fn push_undo(&mut self, before: Look2) {
        if self.undo.last() != Some(&before) && before != self.now {
            self.undo.push(before);
            if self.undo.len() > MOST_UNDO {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    fn step_undo(&mut self, cx: &mut Context<Self>) {
        if let Some(back) = self.undo.pop() {
            let now = std::mem::replace(&mut self.now, back);
            self.redo.push(now);
            self.after_history(cx);
        }
    }

    fn step_redo(&mut self, cx: &mut Context<Self>) {
        if let Some(again) = self.redo.pop() {
            let now = std::mem::replace(&mut self.now, again);
            self.undo.push(now);
            self.after_history(cx);
        }
    }

    fn after_history(&mut self, cx: &mut Context<Self>) {
        if self.chosen.is_some_and(|i| i >= self.now.layers.len()) {
            self.chosen = None;
        }
        self.picking = None;
        self.redraw(cx);
    }

    /// Draws the preview again, off the main thread, with the sticker's own drawing.
    fn redraw(&mut self, cx: &mut Context<Self>) {
        self.preview_asked += 1;
        let asked = self.preview_asked;
        let Some(first) = self.body.as_ref().and_then(Body::first) else {
            return;
        };
        let now = self.now.clone();
        cx.notify();
        let task = cx.spawn(async move |this, cx| {
            let drawn = cx
                .background_spawn(async move {
                    let rgba = cut::finish(
                        &first.rgba,
                        first.width,
                        first.height,
                        now.outline,
                        &now.layers,
                    );
                    let frames = text::frames(&now.layers);
                    (shown(rgba, first.width, first.height), frames)
                })
                .await;
            let _gone = this.update(cx, |this, cx| {
                if this.preview_asked == asked {
                    (this.preview, this.frames) = drawn;
                    cx.notify();
                }
            });
        });
        self._tasks.push(task);
    }

    fn add_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remember();
        let mut layer = Layer::new();
        // A second layer doesn't land on the first.
        #[expect(clippy::cast_precision_loss, reason = "a few layers")]
        let shift = self.now.layers.len() as f32 * 0.08;
        layer.centre.1 = (layer.centre.1 - shift).max(0.12);
        self.now.layers.push(layer);
        let i = self.now.layers.len() - 1;
        self.choose_layer(Some(i), window, cx);
        self.words_field.update(cx, |s, cx| s.focus(window, cx));
        self.redraw(cx);
    }

    fn choose_layer(&mut self, i: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        // A layer left empty goes.
        if let Some(old) = self.chosen
            && Some(old) != i
            && self
                .now
                .layers
                .get(old)
                .is_some_and(|l| l.text.trim().is_empty())
        {
            self.now.layers.remove(old);
            self.chosen = None;
            self.redraw(cx);
            return self.choose_layer(i.map(|n| if n > old { n - 1 } else { n }), window, cx);
        }
        self.chosen = i;
        self.picking = None;
        let words = i
            .and_then(|i| self.now.layers.get(i))
            .map(|l| l.text.clone())
            .unwrap_or_default();
        self.filling = true;
        self.words_field
            .update(cx, |s, cx| s.set_value(words, window, cx));
        self.filling = false;
        cx.notify();
    }

    fn change(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Look2, Option<usize>)) {
        let before = self.now.clone();
        f(&mut self.now, self.chosen);
        self.push_undo(before);
        self.redraw(cx);
    }

    fn on_canvas(&self, at: Point<Pixels>) -> (f32, f32) {
        let b = self.review_at.get();
        (
            f32::from(at.x - b.origin.x) / f32::from(b.size.width).max(1.),
            f32::from(at.y - b.origin.y) / f32::from(b.size.height).max(1.),
        )
    }

    fn canvas_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.canvas_focus, cx);
        let p = self.on_canvas(e.position);
        let side = f32::from(self.review_at.get().size.width).max(1.);
        // The chosen layer's handle turns and resizes it.
        if let Some(i) = self.chosen
            && let (Some(f), Some(layer)) = (self.frames.get(i), self.now.layers.get(i))
        {
            let corner = f.corners()[2];
            let reach = HANDLE / side * 1.5;
            if (corner.0 - p.0).hypot(corner.1 - p.1) < reach {
                let (dx, dy) = (corner.0 - f.centre.0, corner.1 - f.centre.1);
                self.before_drag = Some(self.now.clone());
                self.drag = Some(Drag::Turn {
                    start_scale: layer.scale,
                    start_turn: layer.turn,
                    from_dist: dx.hypot(dy).max(0.001),
                    from_angle: dy.atan2(dx),
                });
                return;
            }
        }
        let hit = self.frames.iter().rposition(|f| f.holds(p));
        if hit != self.chosen {
            self.choose_layer(hit, window, cx);
        }
        if let Some(i) = hit {
            if e.click_count >= 2 {
                self.words_field.update(cx, |s, cx| s.focus(window, cx));
                return;
            }
            self.before_drag = Some(self.now.clone());
            self.drag = Some(Drag::Move {
                from: p,
                start: self.now.layers[i].centre,
            });
        }
    }

    fn canvas_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if e.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let (Some(drag), Some(i)) = (self.drag, self.chosen) else {
            return;
        };
        let p = self.on_canvas(e.position);
        let Some(layer) = self.now.layers.get_mut(i) else {
            return;
        };
        match drag {
            Drag::Move { from, start } => {
                layer.centre = (
                    (start.0 + p.0 - from.0).clamp(0., 1.),
                    (start.1 + p.1 - from.1).clamp(0., 1.),
                );
            }
            Drag::Turn {
                start_scale,
                start_turn,
                from_dist,
                from_angle,
            } => {
                let (dx, dy) = (p.0 - layer.centre.0, p.1 - layer.centre.1);
                layer.scale = (start_scale * dx.hypot(dy) / from_dist)
                    .clamp(text::MIN_SCALE, text::MAX_SCALE);
                layer.turn = start_turn + (dy.atan2(dx) - from_angle).to_degrees();
            }
        }
        self.redraw(cx);
    }

    fn canvas_up(&mut self) {
        self.drag = None;
        if let Some(before) = self.before_drag.take() {
            self.push_undo(before);
        }
    }

    fn pick_colour(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        if self.picking.as_ref().is_some_and(|(t, _, _)| *t == target) {
            self.picking = None;
            cx.notify();
            return;
        }
        let start = colour::last(cx).unwrap_or(self.colour_of(target).unwrap_or(Rgb::WHITE));
        let picker = cx.new(|cx| ColourPicker::new(start, window, cx));
        let sub = cx.subscribe(&picker, move |this: &mut Self, _, Picked(rgb), cx| {
            colour::remember(*rgb, cx);
            this.set_colour(target, Some(*rgb), cx);
        });
        self.picking = Some((target, picker, sub));
        self.set_colour(target, Some(start), cx);
    }

    fn colour_of(&self, target: Target) -> Option<Rgb> {
        let layer = self.chosen.and_then(|i| self.now.layers.get(i));
        match target {
            Target::Fill => layer.map(|l| l.fill),
            Target::Ink => match layer?.style {
                Style::Outline { ink, .. } => ink,
                _ => None,
            },
            Target::Label => match layer?.style {
                Style::Label { colour } => Some(colour),
                _ => None,
            },
            Target::Outline => self.now.outline.map(|o| o.colour),
        }
    }

    /// Sets a colour; `None` is automatic (an outline's ink only).
    fn set_colour(&mut self, target: Target, rgb: Option<Rgb>, cx: &mut Context<Self>) {
        self.change(cx, |now, chosen| {
            let layer = chosen.and_then(|i| now.layers.get_mut(i));
            match (target, layer) {
                (Target::Fill, Some(l)) => l.fill = rgb.unwrap_or(Rgb::WHITE),
                (Target::Ink, Some(l)) => {
                    if let Style::Outline { ink, .. } = &mut l.style {
                        *ink = rgb;
                    }
                }
                (Target::Label, Some(l)) => {
                    if let Style::Label { colour } = &mut l.style {
                        *colour = rgb.unwrap_or(Rgb::WHITE);
                    }
                }
                (Target::Outline, _) => {
                    if let Some(o) = &mut now.outline {
                        o.colour = rgb.unwrap_or(Rgb::WHITE);
                    }
                }
                _ => {}
            }
        });
    }

    fn try_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step = Step::Cut;
        self.body = None;
        self.preview = None;
        self.choose_layer(None, window, cx);
        self.now.layers.clear();
        self.undo.clear();
        self.redo.clear();
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(body) = self.body.clone() else {
            return;
        };
        if self.working {
            return;
        }
        self.working = true;
        self.problem = None;
        cx.notify();
        let now = self.now.clone();
        let draft = self.draft;
        let old = self.sticker.clone();
        let info = shelf(cx)
            .read(cx)
            .now()
            .drafts
            .iter()
            .find(|d| d.id == draft)
            .cloned();
        let saved = Rc::clone(&self.saved);
        let handle = window.window_handle();
        run(
            cx,
            move |core| async move {
                let made = tokio::task::spawn_blocking(move || finish_body(body, &now))
                    .await
                    .map_err(|_| {
                        songbird_session::CoreError::Invalid("making the sticker stopped")
                    })??;
                let webp = match made {
                    Made::Still(png) => {
                        core.import_sticker(png, StickerPlayback::default())
                            .await?
                            .webp
                    }
                    Made::Moving(frames) => {
                        core.make_animated_sticker(frames, StickerPlayback::default())
                            .await?
                            .webp
                    }
                };
                match (old, info) {
                    (Some(old), Some(info)) => {
                        super::draft::replace(&core, &info, &old, webp).await
                    }
                    _ => {
                        core.add_made_to_draft(
                            draft,
                            webp,
                            None,
                            vec![DEFAULT_EMOJI.to_owned()],
                            String::new(),
                        )
                        .await
                    }
                }
            },
            move |this: &mut Self, done, cx| {
                this.working = false;
                match done {
                    Ok(new) => {
                        if let Some(old) = &this.sticker {
                            let old = old.id;
                            shelf(cx).update(cx, |s, cx| s.forget_draft_art(draft, old, cx));
                        }
                        let _closed = handle.update(cx, |_, window, cx| {
                            overlay::close_sheet(window, cx);
                            saved(new, window, cx);
                        });
                    }
                    Err(e) => this.problem = Some(said(&e)),
                }
                cx.notify();
            },
        );
    }

    // ---- Drawing ----

    fn cut_step(&mut self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let stage_at = Rc::clone(&self.stage_at);
        let (pw, ph) = self
            .picture
            .as_ref()
            .map_or((1, 1), |p| (p.width, p.height));
        let lasso = self.lasso.clone();
        let drawing = self.drawing;
        let area =
            matches!(self.mode, Mode::Square | Mode::Circle).then_some((self.area, self.mode));
        let accent_rgb = accent(l);
        let mode_list = modes();
        let labels: Vec<SharedString> = mode_list.iter().map(|m| m.name().into()).collect();
        let chosen = mode_list.iter().position(|m| *m == self.mode).unwrap_or(0);
        let this = cx.entity().downgrade();
        let bar = segmented(
            "maker-modes",
            "How to cut",
            &labels,
            chosen,
            l,
            move |i, _, cx| {
                let mode = mode_list[i];
                let _gone = this.update(cx, |this, cx| this.choose_mode(mode, cx));
            },
        );
        let status: AnyElement = if self.finding {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(spinner(16., l, crate::rich::bubbles::reduced(cx)))
                .child(footnote("Finding the subjects…", l))
                .into_any_element()
        } else if self.mode == Mode::Smart && self.no_subjects {
            footnote(
                "No subject stands out here. Try Freehand, Square or Circle.",
                l,
            )
            .into_any_element()
        } else {
            footnote(self.mode.hint(), l).into_any_element()
        };
        let stage = div()
            .id("maker-stage")
            .role(Role::Image)
            .aria_label("The picture")
            .relative()
            .w_full()
            .h(px(STAGE))
            .rounded(px(l.r.card))
            .bg(c(l.p.secondary))
            .overflow_hidden()
            .cursor(if matches!(self.mode, Mode::Freehand) {
                gpui_kit::CursorStyle::Crosshair
            } else {
                gpui_kit::CursorStyle::PointingHand
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::stage_down))
            .on_mouse_move(cx.listener(|this, e, _, cx| this.stage_move(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.stage_up(cx)),
            )
            .children(self.picture_shown.clone().map(|p| {
                img(ImageSource::Render(p))
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Contain)
            }))
            .children(self.selection.clone().map(|s| {
                img(ImageSource::Render(s))
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Contain)
            }))
            .child(
                canvas(
                    move |b, _, _| stage_at.set(b),
                    move |b, (), window, _| {
                        let fit = fitted(b, pw, ph);
                        let at = |(x, y): (f32, f32)| {
                            point(
                                fit.origin.x + fit.size.width * x,
                                fit.origin.y + fit.size.height * y,
                            )
                        };
                        let ink = accent_rgb.gpui();
                        if lasso.len() >= 2 {
                            let mut path = PathBuilder::stroke(px(2.));
                            path.move_to(at(lasso[0]));
                            for p in &lasso[1..] {
                                path.line_to(at(*p));
                            }
                            if !drawing {
                                path.line_to(at(lasso[0]));
                            }
                            if let Ok(path) = path.build() {
                                window.paint_path(path, ink);
                            }
                        }
                        if let Some((a, mode)) = area {
                            let mut path = PathBuilder::stroke(px(2.));
                            match mode {
                                Mode::Circle => {
                                    let (cx_, cy_) = (a.x + a.w / 2., a.y + a.h / 2.);
                                    for i in 0..=64_u8 {
                                        let t = f32::from(i) / 64. * std::f32::consts::TAU;
                                        let p = at((
                                            cx_ + a.w / 2. * t.cos(),
                                            cy_ + a.h / 2. * t.sin(),
                                        ));
                                        if i == 0 {
                                            path.move_to(p);
                                        } else {
                                            path.line_to(p);
                                        }
                                    }
                                }
                                _ => {
                                    path.move_to(at((a.x, a.y)));
                                    path.line_to(at((a.x + a.w, a.y)));
                                    path.line_to(at((a.x + a.w, a.y + a.h)));
                                    path.line_to(at((a.x, a.y + a.h)));
                                    path.line_to(at((a.x, a.y)));
                                }
                            }
                            if let Ok(path) = path.build() {
                                window.paint_path(path, ink);
                            }
                            dot(window, at((a.x + a.w, a.y + a.h)), ink);
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .when(
                self.picture_shown.is_none() && self.problem.is_none(),
                |el| {
                    el.flex().items_center().justify_center().child(spinner(
                        24.,
                        l,
                        crate::rich::bubbles::reduced(cx),
                    ))
                },
            );
        let can_cut = self.mask().is_some() && !self.working;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(stage)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(bar)
                    .child(status),
            )
            .child(self.problem_line(l))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        button("maker-cancel", "Cancel")
                            .ghost()
                            .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
                    )
                    .child(
                        button("maker-next", "Next")
                            .primary()
                            .disabled(!can_cut)
                            .on_click(cx.listener(|this, _, _, cx| this.next(cx))),
                    ),
            )
            .into_any_element()
    }

    fn problem_line(&self, l: Look) -> AnyElement {
        match self.problem.clone() {
            Some(p) => div()
                .id("maker-problem")
                .role(Role::Alert)
                .aria_label(p.clone())
                .child(words(p, dt::font::SMALL, 18., l.p.destructive))
                .into_any_element(),
            None => div().into_any_element(),
        }
    }

    fn swatches(
        &self,
        id: &'static str,
        target: Target,
        automatic: bool,
        l: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = self.colour_of(target);
        let custom = colour::last(cx);
        let picking = self.picking.as_ref().is_some_and(|(t, _, _)| *t == target);
        let mut cells: Vec<AnyElement> = Vec::new();
        if automatic {
            cells.push(
                swatch((id, 100_usize), None, now.is_none(), "Automatic", l)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.picking = None;
                        this.set_colour(target, None, cx);
                    }))
                    .into_any_element(),
            );
        }
        for (i, rgb) in SWATCHES.iter().enumerate() {
            let rgb = *rgb;
            cells.push(
                swatch(
                    (id, i),
                    Some(rgb),
                    now == Some(rgb) && !picking,
                    "Colour",
                    l,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.picking = None;
                    this.set_colour(target, Some(rgb), cx);
                }))
                .into_any_element(),
            );
        }
        if let Some(rgb) = custom.filter(|c| !SWATCHES.contains(c)) {
            cells.push(
                swatch(
                    (id, 200_usize),
                    Some(rgb),
                    now == Some(rgb) && !picking,
                    "Last custom colour",
                    l,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.picking = None;
                    this.set_colour(target, Some(rgb), cx);
                }))
                .into_any_element(),
            );
        }
        cells.push(
            icon_btn((id, 300_usize), Icon::Palette, "Any colour")
                .sized(28., 16.)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.pick_colour(target, window, cx);
                }))
                .into_any_element(),
        );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().flex_wrap().gap(px(6.)).children(cells))
            .children(
                self.picking
                    .as_ref()
                    .filter(|(t, _, _)| *t == target)
                    .map(|(_, p, _)| p.clone()),
            )
            .into_any_element()
    }

    fn side_panel(&mut self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let heading = |t: &'static str| {
            words(t, dt::font::SMALL, 18., l.p.muted_foreground).font_weight(FontWeight::SEMIBOLD)
        };
        let outline_on = self.now.outline.is_some();
        let thickness = self.now.outline.map_or(Thickness::Medium, |o| o.thickness);
        let thick_labels: Vec<SharedString> =
            Thickness::ALL.iter().map(|t| t.name().into()).collect();
        let thick_at = Thickness::ALL
            .iter()
            .position(|t| *t == thickness)
            .unwrap_or(1);
        let this = cx.entity().downgrade();
        let outline = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(toggle("maker-outline", "Outline", outline_on, l, {
                let this = this.clone();
                move |on, _, cx| {
                    let _gone = this.update(cx, |this, cx| {
                        this.change(cx, |now, _| {
                            now.outline = on.then_some(Outline {
                                colour: Rgb::WHITE,
                                thickness: Thickness::Medium,
                            });
                        });
                    });
                }
            }))
            .when(outline_on, |el| {
                el.child(self.swatches("maker-outline-colour", Target::Outline, false, l, cx))
                    .child(segmented(
                        "maker-outline-thickness",
                        "Outline thickness",
                        &thick_labels,
                        thick_at,
                        l,
                        {
                            let this = this.clone();
                            move |i, _, cx| {
                                let t = Thickness::ALL[i];
                                let _gone = this.update(cx, |this, cx| {
                                    this.change(cx, |now, _| {
                                        if let Some(o) = &mut now.outline {
                                            o.thickness = t;
                                        }
                                    });
                                });
                            }
                        },
                    ))
            });

        let layer = self.chosen.and_then(|i| self.now.layers.get(i)).cloned();
        let text_part = layer.map(|layer| {
            let fonts: Vec<SharedString> = Font::ALL.iter().map(|f| f.name().into()).collect();
            let font_at = Font::ALL.iter().position(|f| *f == layer.font).unwrap_or(0);
            let styles = [
                Style::Simple,
                Style::DEFAULT,
                Style::Shadow,
                Style::Label {
                    colour: Rgb::WHITE,
                },
            ];
            let style_labels: Vec<SharedString> = styles.iter().map(|s| s.name().into()).collect();
            let style_at = styles
                .iter()
                .position(|s| s.name() == layer.style.name())
                .unwrap_or(1);
            let ink_thickness = match layer.style {
                Style::Outline { thickness, .. } => Some(thickness),
                _ => None,
            };
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(heading("Text"))
                .child(field(&self.words_field, "Words", l))
                .child(segmented("maker-font", "Font", &fonts, font_at, l, {
                    let this = this.clone();
                    move |i, _, cx| {
                        let f = Font::ALL[i];
                        let _gone = this.update(cx, |this, cx| {
                            this.change(cx, |now, chosen| {
                                if let Some(l) = chosen.and_then(|i| now.layers.get_mut(i)) {
                                    l.font = f;
                                }
                            });
                        });
                    }
                }))
                .child(heading("Fill"))
                .child(self.swatches(
                    "maker-fill",
                    if matches!(layer.style, Style::Label { .. }) {
                        Target::Label
                    } else {
                        Target::Fill
                    },
                    false,
                    l,
                    cx,
                ))
                .child(heading("Style"))
                .child(segmented("maker-style", "Text style", &style_labels, style_at, l, {
                    let this = this.clone();
                    move |i, _, cx| {
                        let _gone = this.update(cx, |this, cx| {
                            this.picking = None;
                            this.change(cx, |now, chosen| {
                                if let Some(l) = chosen.and_then(|i| now.layers.get_mut(i)) {
                                    l.style = match styles[i] {
                                        // A label takes the fill colour as its own.
                                        Style::Label { .. } => Style::Label { colour: l.fill },
                                        s => s,
                                    };
                                }
                            });
                        });
                    }
                }))
                .children(ink_thickness.map(|t| {
                    let at = Thickness::ALL.iter().position(|x| *x == t).unwrap_or(1);
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(heading("Outline colour"))
                        .child(self.swatches("maker-ink", Target::Ink, true, l, cx))
                        .child(segmented(
                            "maker-ink-thickness",
                            "Text outline thickness",
                            &thick_labels,
                            at,
                            l,
                            {
                                let this = this.clone();
                                move |i, _, cx| {
                                    let t = Thickness::ALL[i];
                                    let _gone = this.update(cx, |this, cx| {
                                        this.change(cx, |now, chosen| {
                                            if let Some(Style::Outline { thickness, .. }) = chosen
                                                .and_then(|i| now.layers.get_mut(i))
                                                .map(|l| &mut l.style)
                                            {
                                                *thickness = t;
                                            }
                                        });
                                    });
                                }
                            },
                        ))
                }))
                .child(footnote(
                    "Drag to move, the corner to resize and turn. Arrows move, + and − resize, [ and ] turn, Delete removes.",
                    l,
                ))
        });

        div()
            .id("maker-side")
            .flex_1()
            .min_w_0()
            .h(px(REVIEW + 40.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        button("maker-add-text", "Add text")
                            .small()
                            .icon(Icon::Edit)
                            .disabled(self.body.is_none())
                            .on_click(cx.listener(|this, _, window, cx| this.add_text(window, cx))),
                    )
                    .child(
                        icon_btn("maker-undo", Icon::Back, "Undo")
                            .disabled(self.undo.is_empty())
                            .on_click(cx.listener(|this, _, _, cx| this.step_undo(cx))),
                    )
                    .child(
                        icon_btn("maker-redo", Icon::Forward, "Redo")
                            .disabled(self.redo.is_empty())
                            .on_click(cx.listener(|this, _, _, cx| this.step_redo(cx))),
                    ),
            )
            .child(outline)
            .children(text_part)
            .into_any_element()
    }

    fn review_step(&mut self, l: Look, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let review_at = Rc::clone(&self.review_at);
        let frame = self.chosen.and_then(|i| self.frames.get(i)).copied();
        let ink = accent(l).gpui();
        let focused = self.canvas_focus.is_focused(window);
        let board = div()
            .id("maker-review")
            .role(Role::Image)
            .aria_label(if self.now.layers.is_empty() {
                "The sticker".to_owned()
            } else {
                format!(
                    "The sticker, with {}",
                    self.now
                        .layers
                        .iter()
                        .map(|l| format!("“{}”", l.text))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
            .track_focus(&self.canvas_focus)
            .relative()
            .size(px(REVIEW))
            .flex_none()
            .rounded(px(l.r.card))
            .overflow_hidden()
            .when(focused, |el| el.shadow(ring(l)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::canvas_down))
            .on_mouse_move(cx.listener(|this, e, _, cx| this.canvas_move(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.canvas_up()),
            )
            .child(checkerboard(l))
            .children(self.preview.clone().map(|p| {
                img(ImageSource::Render(p))
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Contain)
            }))
            .child(
                canvas(
                    move |b, _, _| review_at.set(b),
                    move |b, (), window, _| {
                        let Some(f) = frame else {
                            return;
                        };
                        let at = |(x, y): (f32, f32)| {
                            point(
                                b.origin.x + b.size.width * x,
                                b.origin.y + b.size.height * y,
                            )
                        };
                        let corners = f.corners();
                        let mut path = PathBuilder::stroke(px(1.5));
                        path.move_to(at(corners[0]));
                        for p in &corners[1..] {
                            path.line_to(at(*p));
                        }
                        path.line_to(at(corners[0]));
                        if let Ok(path) = path.build() {
                            window.paint_path(path, ink);
                        }
                        dot(window, at(corners[2]), ink);
                    },
                )
                .absolute()
                .size_full(),
            )
            .when(self.preview.is_none(), |el| {
                el.flex().items_center().justify_center().child(spinner(
                    24.,
                    l,
                    crate::rich::bubbles::reduced(cx),
                ))
            });
        let from_picture = self.sticker.is_none();
        let saving = self.working;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(board)
                    .child(self.side_panel(l, cx)),
            )
            .child(self.problem_line(l))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .when(from_picture, |el| {
                        el.child(
                            button("maker-try-again", "Try again")
                                .ghost()
                                .icon(Icon::Refresh)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.try_again(window, cx);
                                })),
                        )
                    })
                    .when(!from_picture, |el| {
                        el.child(
                            button("maker-cancel-review", "Cancel")
                                .ghost()
                                .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
                        )
                    })
                    .child(
                        button(
                            "maker-save",
                            if saving { "Saving…" } else { "Save sticker" },
                        )
                        .primary()
                        .disabled(saving || self.body.is_none())
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
            .into_any_element()
    }
}

/// What a finished body becomes before the core makes it a sticker.
enum Made {
    Still(Vec<u8>),
    Moving(Vec<StickerFrame>),
}

/// The outline and words put on the body: its one frame as a PNG, or every frame.
fn finish_body(body: Body, now: &Look2) -> Result<Made, songbird_session::CoreError> {
    let refused = || songbird_session::CoreError::Invalid("that sticker couldn't be made");
    match body {
        Body::Still(p) => {
            let rgba = cut::finish(&p.rgba, p.width, p.height, now.outline, &now.layers);
            png(&Picture {
                rgba,
                width: p.width,
                height: p.height,
            })
            .map(Made::Still)
            .ok_or_else(refused)
        }
        Body::Moving(frames) => Ok(Made::Moving(
            frames
                .into_iter()
                .map(|f| StickerFrame {
                    rgba: cut::finish(&f.rgba, f.width, f.height, now.outline, &now.layers),
                    ..f
                })
                .collect(),
        )),
    }
}

/// The subjects of `picture`: Vision's on macOS.
#[cfg(target_os = "macos")]
fn subjects(picture: &Picture) -> Option<Vec<Vec<u8>>> {
    let png = png(picture)?;
    super::vision::subjects(&png, picture.width, picture.height)
}

/// No subject finder here: the magic wand stands in, and Smart select isn't offered.
#[cfg(not(target_os = "macos"))]
fn subjects(_picture: &Picture) -> Option<Vec<Vec<u8>>> {
    None
}

/// The accent colour, for what is selected.
fn accent(l: Look) -> Rgb {
    let [r, g, b, _] = l.p.primary.channels();
    Rgb([r, g, b])
}

/// Where a `w × h` picture sits when contained in `b`.
fn fitted(b: Bounds<Pixels>, w: u32, h: u32) -> Bounds<Pixels> {
    let (bw, bh) = (f32::from(b.size.width), f32::from(b.size.height));
    #[expect(clippy::cast_precision_loss, reason = "a picture's sides")]
    let (w, h) = (w as f32, h as f32);
    let scale = (bw / w).min(bh / h);
    let (fw, fh) = (w * scale, h * scale);
    Bounds::new(
        point(
            b.origin.x + px((bw - fw) / 2.),
            b.origin.y + px((bh - fh) / 2.),
        ),
        gpui_kit::size(px(fw), px(fh)),
    )
}

/// A handle: a filled dot.
fn dot(window: &mut Window, at: Point<Pixels>, ink: gpui_kit::Rgba) {
    let mut path = PathBuilder::fill();
    for i in 0..=24_u8 {
        let t = f32::from(i) / 24. * std::f32::consts::TAU;
        let p = point(
            at.x + px(HANDLE / 2. * t.cos()),
            at.y + px(HANDLE / 2. * t.sin()),
        );
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

/// The transparency checkerboard.
fn checkerboard(l: Look) -> impl IntoElement {
    let (light, dark) = (c(l.p.background), c(l.p.secondary));
    canvas(
        |_, _, _| (),
        move |b, (), window, _| {
            let cell = 16.;
            window.paint_quad(gpui_kit::fill(b, light));
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let mut y = 0.;
            let mut row = 0_u32;
            while y < h {
                let mut x = if row.is_multiple_of(2) { 0. } else { cell };
                while x < w {
                    window.paint_quad(gpui_kit::fill(
                        Bounds::new(
                            point(b.origin.x + px(x), b.origin.y + px(y)),
                            gpui_kit::size(px(cell), px(cell)),
                        ),
                        dark,
                    ));
                    x += cell * 2.;
                }
                y += cell;
                row += 1;
            }
        },
    )
    .absolute()
    .size_full()
}

/// A colour swatch: a filled circle, or the automatic one (half black, half white).
fn swatch(
    id: (&'static str, usize),
    rgb: Option<Rgb>,
    on: bool,
    label: &'static str,
    l: Look,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let name = rgb.map_or_else(|| label.to_owned(), |c| format!("{label} {}", c.hex()));
    div()
        .id(id)
        .role(Role::RadioButton)
        .aria_label(name)
        .aria_selected(on)
        .focusable()
        .tab_stop(true)
        .size(px(28.))
        .flex_none()
        .rounded_full()
        .cursor_pointer()
        .border_2()
        .border_color(if on { c(l.p.primary) } else { c(l.p.border) })
        .focus_visible(move |s| s.shadow(ring(l)))
        .p(px(3.))
        .child(match rgb {
            Some(rgb) => div()
                .size_full()
                .rounded_full()
                .bg(rgb.gpui())
                .into_any_element(),
            None => div()
                .size_full()
                .rounded_full()
                .overflow_hidden()
                .flex()
                .child(div().flex_1().h_full().bg(gpui_kit::black()))
                .child(div().flex_1().h_full().bg(gpui_kit::white()))
                .into_any_element(),
        })
}

impl Render for Maker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        self.glow = accent(l);
        let body = match self.step {
            Step::Cut => self.cut_step(l, cx),
            Step::Review => self.review_step(l, window, cx),
        };
        div()
            .id("maker")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .px_4()
            .pb_4()
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stills_are_told_from_animations() {
        assert!(is_still(b"\x89PNG\r\n\x1a\n....IHDR"));
        assert!(!is_still(b"\x89PNG\r\n\x1a\n....acTL"));
        assert!(is_still(b"RIFF\0\0\0\0WEBPVP8 "));
        assert!(!is_still(b"RIFF\0\0\0\0WEBPVP8XANIM"));
        assert!(!is_still(b"GIF89a"));
    }
}
