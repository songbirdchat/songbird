//! A sticker's pictures, made safe to draw and played as the owner decided (D-0345).
//!
//! - **Checked first.** Every sticker's bytes pass [`sticker_animation`] before anything decodes
//!   them; one it refuses is drawn as its emoji. GPUI sets no bounds of its own, so it never
//!   gets the file: an animated sticker's frames come from the core's pure-Rust decoder
//!   ([`sticker_frames`]), a still one is decoded here within [`LIMITS`], and both are kept as
//!   GPUI textures no larger than [`SIDE`].
//! - **Played about three times, then still.** An animation plays [`LOOPS`] times and rests on
//!   its first frame; hovering or clicking it plays it once more. The system's Reduce Motion
//!   (and Songbird's own Animations setting) show the first frame only.
//! - **Paused off-screen.** Time only counts while the sticker is drawn: one scrolled away
//!   picks up where it stopped when it comes back.

use std::cell::Cell;
use std::io::Cursor;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{App, EntityId, RenderImage};
use image::{Frame, RgbaImage};
use songbird_session::{sticker_animation, sticker_frames};

/// How many times an animation plays before it rests on its first frame.
pub const LOOPS: u64 = 3;
/// The longest side a sticker's frames are kept at: the largest sticker on screen (the pack
/// sheet's, 240 points) on a Retina display, a little over.
const SIDE: u32 = 512;
/// The shortest a frame shows (as browsers do: a smaller delay means "as fast as you can").
const MIN_DELAY_MS: u32 = 20;
/// A gap between two draws longer than this means the sticker was off-screen: the gap does
/// not count as played.
const AWAY: Duration = Duration::from_millis(250);
/// How long a pointer may rest before moving again counts as a new hover.
const HOVER_GAP: Duration = Duration::from_millis(400);
/// What a still sticker's decoder may take: a sticker is 512 pixels a side, an older pack's
/// picture a little more.
const LIMITS: (u32, u64) = (2_048, 64 * 1024 * 1024);

/// A sticker's frames, decoded off the main thread.
#[derive(Clone)]
pub struct Decoded {
    frames: Vec<Arc<RenderImage>>,
    /// How long each frame shows, in milliseconds (empty for a still sticker).
    delays: Vec<u32>,
}

impl Decoded {
    /// Frames drawn elsewhere (straight RGBA, `side × side`), each shown for its delay.
    #[must_use]
    pub fn from_rgba(frames: &[Vec<u8>], delays: Vec<u32>, side: u32) -> Option<Self> {
        let frames = frames
            .iter()
            .map(|f| {
                let mut pixels = RgbaImage::from_raw(side, side, f.clone())?;
                for p in pixels.as_chunks_mut::<4>().0 {
                    p.swap(0, 2);
                }
                Some(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self { frames, delays })
    }
}

/// What a sticker's bytes are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    WebP,
    /// A PNG or JPEG: an older pack's picture.
    Picture,
    Other,
}

fn kind_of(bytes: &[u8]) -> Kind {
    match bytes {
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
        ] => Kind::WebP,
        [0x89, b'P', b'N', b'G', ..] | [0xFF, 0xD8, ..] => Kind::Picture,
        _ => Kind::Other,
    }
}

/// A sticker's bytes as frames to draw, or `None` for anything the core refuses (the screen
/// draws the emoji). Runs off the main thread.
pub fn decode(bytes: &[u8]) -> Option<Decoded> {
    match kind_of(bytes) {
        Kind::WebP => match sticker_animation(bytes) {
            Ok(None) => still(bytes),
            Ok(Some(_)) => moving(bytes),
            Err(_) => None,
        },
        Kind::Picture => still(bytes),
        Kind::Other => None,
    }
}

/// A frame for GPUI, at most [`SIDE`] a side; GPUI's textures are BGRA.
pub(super) fn texture(picture: RgbaImage) -> Arc<RenderImage> {
    let mut pixels = if picture.width().max(picture.height()) > SIDE {
        image::DynamicImage::ImageRgba8(picture)
            .thumbnail(SIDE, SIDE)
            .into_rgba8()
    } else {
        picture
    };
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(pixels)]))
}

/// A chat scene's largest side as drawn, and the largest it may be decoded from (the core
/// keeps scenes within 2560 × 1440).
const SCENE_SIDE: u32 = 1_280;
const SCENE_LIMITS: (u32, u64) = (4_096, 96 * 1024 * 1024);

/// A chat scene's artwork, a still WebP, PNG or JPEG decoded within bounds and kept at most
/// [`SCENE_SIDE`] a side (drawn behind the messages, or as a preview).
#[must_use]
pub fn decode_scene(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    if !matches!(kind_of(bytes), Kind::WebP | Kind::Picture) {
        return None;
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let (side, alloc) = SCENE_LIMITS;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(alloc);
    reader.limits(limits);
    let mut picture = reader.decode().ok()?;
    if picture.width().max(picture.height()) > SCENE_SIDE {
        picture = picture.thumbnail(SCENE_SIDE, SCENE_SIDE);
    }
    let mut pixels = picture.into_rgba8();
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

fn still(bytes: &[u8]) -> Option<Decoded> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let (side, alloc) = LIMITS;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(alloc);
    reader.limits(limits);
    let picture = reader.decode().ok()?.into_rgba8();
    Some(Decoded {
        frames: vec![texture(picture)],
        delays: Vec::new(),
    })
}

fn moving(bytes: &[u8]) -> Option<Decoded> {
    let mut frames = Vec::new();
    let mut delays = Vec::new();
    for f in sticker_frames(bytes).ok()? {
        frames.push(texture(RgbaImage::from_raw(f.width, f.height, f.rgba)?));
        delays.push(f.delay_ms.max(MIN_DELAY_MS));
    }
    if frames.is_empty() {
        return None;
    }
    Some(Decoded { frames, delays })
}

/// How far an animation has played.
#[derive(Debug, Clone, Copy)]
struct Clock {
    /// Milliseconds played since it last started.
    played: u64,
    /// Where it rests: [`LOOPS`] loops at first, one after a replay.
    until: u64,
    /// When it was last drawn.
    seen: Option<Instant>,
    /// When a pointer last moved over it.
    hovered: Option<Instant>,
    /// A redraw is on its way.
    waking: bool,
}

struct Playing {
    frames: Vec<Arc<RenderImage>>,
    delays: Vec<u32>,
    /// One loop, in milliseconds.
    length: u64,
    clock: Cell<Clock>,
    /// The view that last drew it, redrawn when a hover or click replays it.
    view: Cell<Option<EntityId>>,
}

/// A sticker ready to draw, on the main thread; clones share one playback.
#[derive(Clone)]
pub struct Sticker(Rc<Playing>);

/// The frame to draw now, and how long until the next one (`None`: it stays).
pub struct Now {
    pub frame: Arc<RenderImage>,
    pub next: Option<Duration>,
}

impl Sticker {
    pub fn new(decoded: Decoded) -> Self {
        let length = decoded.delays.iter().map(|d| u64::from(*d)).sum::<u64>();
        Self(Rc::new(Playing {
            frames: decoded.frames,
            delays: decoded.delays,
            length,
            clock: Cell::new(Clock {
                played: 0,
                until: length * LOOPS,
                seen: None,
                hovered: None,
                waking: false,
            }),
            view: Cell::new(None),
        }))
    }

    /// A single emoji's animation (D-0348): it plays once when `plays` (a message sent or just
    /// arrived), else it starts at rest; a click plays it again. It never loops on its own.
    pub fn once(decoded: Decoded, plays: bool) -> Self {
        let sticker = Self::new(decoded);
        let mut clock = sticker.0.clock.get();
        clock.until = sticker.0.length;
        clock.played = if plays { 0 } else { clock.until };
        sticker.0.clock.set(clock);
        sticker
    }

    /// Whether it moves at all.
    pub fn animated(&self) -> bool {
        self.0.frames.len() > 1 && self.0.length > 0
    }

    /// What it shows now, counting the time since it was last drawn as played unless it was
    /// off-screen; `rests` (Reduce Motion) keeps it on its first frame.
    pub fn now(&self, rests: bool) -> Now {
        let first = Arc::clone(
            self.0
                .frames
                .first()
                .expect("a decoded sticker has a frame"),
        );
        if rests || !self.animated() {
            return Now {
                frame: first,
                next: None,
            };
        }
        let mut clock = self.0.clock.get();
        let at = Instant::now();
        if let Some(seen) = clock.seen {
            let gap = at.saturating_duration_since(seen);
            if gap < AWAY {
                clock.played += u64::try_from(gap.as_millis()).unwrap_or(u64::MAX);
            }
        }
        clock.seen = Some(at);
        self.0.clock.set(clock);
        if clock.played >= clock.until {
            return Now {
                frame: first,
                next: None,
            };
        }
        let mut into = clock.played % self.0.length;
        for (i, delay) in self.0.delays.iter().enumerate() {
            let delay = u64::from(*delay);
            if into < delay {
                return Now {
                    frame: Arc::clone(&self.0.frames[i]),
                    next: Some(Duration::from_millis(delay - into)),
                };
            }
            into -= delay;
        }
        Now {
            frame: first,
            next: Some(Duration::from_millis(u64::from(MIN_DELAY_MS))),
        }
    }

    /// Plays it once more if it rests; `true` when it did.
    pub fn replay(&self) -> bool {
        let mut clock = self.0.clock.get();
        if !self.animated() || clock.played < clock.until {
            return false;
        }
        clock.played = 0;
        clock.until = self.0.length;
        clock.seen = None;
        self.0.clock.set(clock);
        true
    }

    /// A pointer moved over it: a new hover replays it.
    pub fn hovered(&self) -> bool {
        let mut clock = self.0.clock.get();
        let at = Instant::now();
        let new = clock
            .hovered
            .is_none_or(|h| at.saturating_duration_since(h) > HOVER_GAP);
        clock.hovered = Some(at);
        self.0.clock.set(clock);
        new && self.replay()
    }

    /// Takes the redraw on its way, if none is: `true` when the caller should schedule one.
    pub fn wake(&self) -> bool {
        let mut clock = self.0.clock.get();
        if clock.waking {
            return false;
        }
        clock.waking = true;
        self.0.clock.set(clock);
        true
    }

    /// The redraw came.
    pub fn woken(&self) {
        let mut clock = self.0.clock.get();
        clock.waking = false;
        self.0.clock.set(clock);
    }

    pub fn drawn_in(&self, view: EntityId) {
        self.0.view.set(Some(view));
    }

    /// Redraws the view that last drew it.
    pub fn redraw(&self, cx: &mut App) {
        if let Some(view) = self.0.view.get() {
            cx.notify(view);
        }
    }

    /// Gives its textures back (when a cache lets it go).
    pub fn release(&self, cx: &mut App) {
        if Rc::strong_count(&self.0) > 1 {
            return;
        }
        for frame in &self.0.frames {
            cx.drop_image(Arc::clone(frame), None);
        }
    }
}

/// Whether animations rest on their first frame: Songbird's Animations setting is off, or the
/// system asks for reduced motion.
pub fn rests(cx: &App) -> bool {
    crate::rich::bubbles::reduced(cx) || system_reduces_motion()
}

/// The system's Reduce Motion, read at most once a second.
fn system_reduces_motion() -> bool {
    thread_local! {
        static READ: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    READ.with(|read| {
        let at = Instant::now();
        if let Some((when, value)) = read.get()
            && at.saturating_duration_since(when) < Duration::from_secs(1)
        {
            return value;
        }
        let value = platform_reduces_motion();
        read.set(Some((at, value)));
        value
    })
}

#[cfg(target_os = "macos")]
fn platform_reduces_motion() -> bool {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    // SAFETY: `sharedWorkspace` always returns the process's workspace object, and
    // `accessibilityDisplayShouldReduceMotion` is a BOOL getter on it (macOS 10.12+).
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        if workspace.is_null() {
            return false;
        }
        msg_send![workspace, accessibilityDisplayShouldReduceMotion]
    }
}

#[cfg(not(target_os = "macos"))]
fn platform_reduces_motion() -> bool {
    // Windows and Linux: Songbird's own Animations setting stands for it.
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_webp_png_and_jpeg_reach_a_decoder() {
        assert_eq!(kind_of(b"RIFF\0\0\0\0WEBPVP8 "), Kind::WebP);
        assert_eq!(kind_of(&[0x89, b'P', b'N', b'G', 0, 0]), Kind::Picture);
        assert_eq!(kind_of(&[0xFF, 0xD8, 0xFF]), Kind::Picture);
        assert_eq!(kind_of(b"GIF89a"), Kind::Other);
        assert!(decode(b"RIFF\0\0\0\0WEBPjunk").is_none());
        assert!(decode(b"nothing").is_none());
    }
}
