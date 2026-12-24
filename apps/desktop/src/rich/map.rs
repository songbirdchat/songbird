//! Maps: OpenStreetMap vector tiles from Songbird's own
//! server, decoded and styled by the core (`Core::map_tile`) and painted here. No map company
//! is asked anything; the server sees which tiles an address asks for, never which account.
//!
//! - [`still`]: a place's map in its bubble, zoom 15, its pin at the centre;
//! - [`open_place`]: a place's map over the window, to pan and zoom around its pin;
//! - [`moving_map`]: the map a person moves, which the location sheet (`locate.rs`) and the
//!   live map (`live.rs`) hold, with their own marks over it ([`spot`] says where).

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, Context, FocusHandle, Font, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, PinchEvent, Pixels,
    Point, Role, ScrollEvent, SharedString, TextAlign, TextRun, Window, canvas, div, fill, point,
    prelude::*, px, rgb,
};
use songbird_design_tokens as dt;
use songbird_session::{MAP_MAX_ZOOM, MapClass, MapShape};

use super::store::{Store, redraw, store};
use crate::core::model::core;
use crate::design::{Icon, Look, button, c, icon, icon_btn, look, overlay, small};

/// A tile's side in points at its own zoom.
const TILE: f64 = 256.;
/// The zooms a person can reach.
const MIN_ZOOM: f64 = 2.;
const MAX_ZOOM: f64 = 18.;
/// How long a failed tile waits before it is asked again.
const RETRY: Duration = Duration::from_secs(15);

/// A place on Earth, in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geo {
    pub lat: f64,
    pub lon: f64,
}

/// Web Mercator, as `crates/app-core/src/maps.rs` has it: tile coordinates at zoom `z`.
fn project(p: Geo, z: f64) -> (f64, f64) {
    let n = 2_f64.powf(z);
    let lat = p.lat.clamp(-85.051_128, 85.051_128).to_radians();
    let x = (p.lon + 180.) / 360. * n;
    let y = (1. - (lat.tan() + 1. / lat.cos()).ln() / std::f64::consts::PI) / 2. * n;
    (x, y)
}

/// The inverse of [`project`].
fn unproject(x: f64, y: f64, z: f64) -> Geo {
    let n = 2_f64.powf(z);
    let lon = x / n * 360. - 180.;
    let lat = (std::f64::consts::PI * (1. - 2. * y / n))
        .sinh()
        .atan()
        .to_degrees();
    Geo {
        lat,
        lon: lon.clamp(-180., 180.),
    }
}

/// Where the centre is once the map has been dragged by `(dx, dy)` points at `zoom`.
fn moved(center: Geo, dx: f64, dy: f64, zoom: f64) -> Geo {
    let fz = zoom.floor();
    let scale = TILE * 2_f64.powf(zoom - fz);
    let (x, y) = project(center, fz);
    let n = 2_f64.powf(fz);
    unproject(
        (x - dx / scale).clamp(0., n),
        (y - dy / scale).clamp(0., n),
        fz,
    )
}

/// Keep the same world point under the pointer. The picker uses the fixed pin at (0, 0).
fn pinch(center: Geo, zoom: f64, factor: f64, anchor: (f64, f64)) -> (Geo, f64) {
    if !factor.is_finite() || factor <= 0. {
        return (center, zoom);
    }
    let level = (zoom + factor.log2()).clamp(MIN_ZOOM, MAX_ZOOM);
    let shift = 1. - (level - zoom).exp2();
    if shift == 0. || anchor == (0., 0.) {
        return (center, level);
    }
    (
        moved(center, anchor.0 * shift, anchor.1 * shift, level),
        level,
    )
}

type Key = (u8, u32, u32);

enum Slot {
    Loading,
    Ready(Arc<Vec<MapShape>>),
    /// The server has no such tile: nothing to draw, not asked again.
    Unknown,
    /// The ask failed (offline, a server error): asked again once a while has passed.
    Failed(Instant),
}

/// Decoded tiles, kept in memory (bounded) and asked of the core once each.
#[derive(Default)]
pub struct Tiles {
    slots: HashMap<Key, Slot>,
    /// When each tile was last drawn (a counter), so the least recently used go first.
    used: HashMap<Key, u64>,
    clock: u64,
    /// Where the location sheet was last left, this session.
    pub(super) last: Option<(Geo, f64)>,
    /// This computer's last fix this session, with its accuracy in metres and when it came:
    /// the live map measures how far people are from it.
    pub(super) fix: Option<(Geo, f64, Instant)>,
}

impl Tiles {
    /// A tile's shapes if they are here; else asks for them (once) and answers `None` for now.
    fn shapes(&mut self, key: Key, cx: &mut Context<Store>) -> Option<Arc<Vec<MapShape>>> {
        self.clock += 1;
        self.used.insert(key, self.clock);
        match self.slots.get(&key) {
            Some(Slot::Ready(shapes)) => return Some(Arc::clone(shapes)),
            Some(Slot::Loading | Slot::Unknown) => return None,
            Some(Slot::Failed(at)) if at.elapsed() < RETRY => return None,
            Some(Slot::Failed(_)) | None => {}
        }
        self.slots.insert(key, Slot::Loading);
        let core = core(cx);
        let work = Arc::clone(&core);
        let task = core.spawn(async move { work.map_tile(key.0, key.1, key.2).await });
        cx.spawn(async move |this, cx| {
            let slot = match task.await {
                Ok(Ok(Some(shapes))) => Slot::Ready(Arc::new(shapes)),
                Ok(Ok(None)) => Slot::Unknown,
                _ => Slot::Failed(Instant::now()),
            };
            let failed = matches!(slot, Slot::Failed(_));
            let _gone = this.update(cx, |s, cx| {
                s.tiles.slots.insert(key, slot);
                s.tiles.trim();
                redraw(cx);
            });
            // A failed tile is asked again once the wait is over: draw again then, so a map
            // that opened offline fills in without being touched.
            if failed {
                cx.background_executor().timer(RETRY).await;
                cx.update(redraw);
            }
        })
        .detach();
        None
    }

    /// Past [`KEEP_TILES`], forgets the least recently drawn down to three quarters of it (not
    /// those on their way).
    fn trim(&mut self) {
        if self.slots.len() <= KEEP_TILES {
            return;
        }
        let mut old: Vec<(u64, Key)> = self
            .slots
            .iter()
            .filter(|(_, slot)| !matches!(slot, Slot::Loading))
            .map(|(k, _)| (self.used.get(k).copied().unwrap_or(0), *k))
            .collect();
        old.sort_unstable();
        let over = self.slots.len() - KEEP_TILES * 3 / 4;
        for (_, key) in old.into_iter().take(over) {
            self.slots.remove(&key);
            self.used.remove(&key);
        }
    }

    /// A tile's shapes if they are here, without asking for them.
    fn ready(&mut self, key: Key) -> Option<Arc<Vec<MapShape>>> {
        if let Some(Slot::Ready(shapes)) = self.slots.get(&key) {
            self.clock += 1;
            self.used.insert(key, self.clock);
            return Some(Arc::clone(shapes));
        }
        None
    }

    /// What stands in for a tile still on its way (as `MapLibre` does): its four children when
    /// all are here (zooming out), else the nearest ancestor here, up to five zooms up (zooming
    /// in), drawn only over the missing tile.
    fn stand_ins(&mut self, (z, x, y): Key) -> Vec<SceneTile> {
        let children: Vec<SceneTile> = (0..4u32)
            .filter_map(|i| {
                let k = (z + 1, x * 2 + (i & 1), y * 2 + (i >> 1));
                self.ready(k).map(|shapes| SceneTile::of(k, shapes, None))
            })
            .collect();
        if children.len() == 4 {
            return children;
        }
        for up in 1..=z.min(5) {
            let k = (z - up, x >> up, y >> up);
            if let Some(shapes) = self.ready(k) {
                return vec![SceneTile::of(k, shapes, Some((x, y)))];
            }
        }
        Vec::new()
    }
}

/// Decoded tiles kept at most: a window's tiles at a few zooms (`MapLibre` keeps five), so
/// panning back and zooming out draw at once; the core keeps more on disk.
const KEEP_TILES: usize = 384;

/// A tile in a scene: the scene's zoom, or a stand-in's above or below it.
struct SceneTile {
    z: f64,
    x: f64,
    y: f64,
    shapes: Arc<Vec<MapShape>>,
    /// For an ancestor standing in: the scene-zoom tile it's drawn over, and only there.
    over: Option<(f64, f64)>,
}

impl SceneTile {
    fn of((z, x, y): Key, shapes: Arc<Vec<MapShape>>, over: Option<(u32, u32)>) -> Self {
        Self {
            z: f64::from(z),
            x: f64::from(x),
            y: f64::from(y),
            shapes,
            over: over.map(|(x, y)| (f64::from(x), f64::from(y))),
        }
    }
}

/// One frame of a map, ready to paint.
struct Scene {
    dark: bool,
    /// Drawn without colour (a live location that ended).
    muted: bool,
    zoom: f64,
    /// How many points a tile spans at the shown zoom.
    scale: f64,
    /// The tiles' integer zoom, and the centre in tile coordinates at it.
    iz: f64,
    cx: f64,
    cy: f64,
    tiles: Vec<SceneTile>,
}

/// What a map at `center` and `zoom`, `w` by `h` points, draws now: the tiles at the integer
/// zoom below `zoom` (at most the server's deepest) that are here.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "tile numbers, clamped to the grid"
)]
fn scene(center: Geo, zoom: f64, w: f64, h: f64, dark: bool, muted: bool, cx: &mut App) -> Scene {
    let iz = zoom.floor().clamp(0., f64::from(MAP_MAX_ZOOM));
    let scale = TILE * 2_f64.powf(zoom - iz);
    let (x, y) = project(center, iz);
    let n = 2_f64.powf(iz);
    let x0 = (x - w / 2. / scale).floor().max(0.);
    let x1 = (x + w / 2. / scale).floor().min(n - 1.);
    let y0 = (y - h / 2. / scale).floor().max(0.);
    let y1 = (y + h / 2. / scale).floor().min(n - 1.);
    let mut tiles = Vec::new();
    if w >= 1. && h >= 1. && x0 <= x1 && y0 <= y1 && (x1 - x0) * (y1 - y0) < 64. {
        let store = store(cx);
        // The centre's tiles are asked for first (`MapLibre`'s order).
        let mut keys = Vec::new();
        let mut ty = y0;
        while ty <= y1 {
            let mut tx = x0;
            while tx <= x1 {
                keys.push((tx, ty));
                tx += 1.;
            }
            ty += 1.;
        }
        keys.sort_by(|a, b| {
            let d = |(tx, ty): &(f64, f64)| (tx + 0.5 - x).powi(2) + (ty + 0.5 - y).powi(2);
            d(a).total_cmp(&d(b))
        });
        let mut standing = Vec::new();
        store.update(cx, |s, cx| {
            for (tx, ty) in keys {
                let key = (iz as u8, tx as u32, ty as u32);
                if let Some(shapes) = s.tiles.shapes(key, cx) {
                    tiles.push(SceneTile::of(key, shapes, None));
                } else {
                    standing.extend(s.tiles.stand_ins(key));
                }
            }
        });
        // Stand-ins first, so the real tiles' names are placed over theirs.
        standing.append(&mut tiles);
        tiles = standing;
    }
    Scene {
        dark,
        muted,
        zoom,
        scale,
        iz,
        cx: x,
        cy: y,
        tiles,
    }
}

/// A class's colour, by day and by night (the phones' table).
fn colour(class: MapClass, dark: bool) -> gpui_kit::Rgba {
    let (light, night) = match class {
        MapClass::Water | MapClass::Waterway => (0x00A9_C8E8, 0x0022_374D),
        MapClass::Green => (0x00CF_E5C2, 0x001F_3324),
        MapClass::Urban => (0x00ED_E7DF, 0x002A_2A2E),
        MapClass::Building => (0x00DC_D5CC, 0x0034_343A),
        MapClass::Motorway => (0x00F2_B36B, 0x009C_6B2E),
        MapClass::Primary => (0x00F7_D58C, 0x008A_7440),
        MapClass::Secondary | MapClass::Minor | MapClass::Path => (0x00FF_FFFF, 0x0055_555D),
        MapClass::Rail => (0x00B4_B0AA, 0x006C_6C72),
        MapClass::Boundary => (0x00A5_8FB5, 0x007E_6A8E),
        MapClass::Place => (0x003A_3540, 0x00E6_E1EA),
    };
    rgb(if dark { night } else { light })
}

/// `colour` without its hue: its luminance as grey.
fn grey(colour: gpui_kit::Rgba) -> gpui_kit::Rgba {
    let y = 0.299 * colour.r + 0.587 * colour.g + 0.114 * colour.b;
    gpui_kit::Rgba {
        r: y,
        g: y,
        b: y,
        a: colour.a,
    }
}

/// Where `p` falls, in points from the top left, in a map `w` by `h` points centred on
/// `center` at `zoom`.
pub(super) fn spot(center: Geo, zoom: f64, w: f64, h: f64, p: Geo) -> (f64, f64) {
    let iz = zoom.floor().clamp(0., f64::from(MAP_MAX_ZOOM));
    let scale = TILE * 2_f64.powf(zoom - iz);
    let (cx, cy) = project(center, iz);
    let (x, y) = project(p, iz);
    ((x - cx) * scale + w / 2., (y - cy) * scale + h / 2.)
}

/// How many metres one point spans at latitude `lat` and `zoom`.
pub(super) fn metres_per_point(lat: f64, zoom: f64) -> f64 {
    40_075_016.686 * lat.clamp(-85., 85.).to_radians().cos() / (TILE * 2_f64.powf(zoom))
}

/// The centre and zoom that show every one of `points` in a map `w` by `h` points, with
/// `margin` points to spare at each side; zoom 15 at most (one point, or several close
/// together).
pub(super) fn fit(points: &[Geo], w: f64, h: f64, margin: f64) -> Option<(Geo, f64)> {
    let first = points.first()?;
    let (mut lo_lat, mut hi_lat, mut lo_lon, mut hi_lon) =
        (first.lat, first.lat, first.lon, first.lon);
    for p in points {
        lo_lat = lo_lat.min(p.lat);
        hi_lat = hi_lat.max(p.lat);
        lo_lon = lo_lon.min(p.lon);
        hi_lon = hi_lon.max(p.lon);
    }
    let (x0, y0) = project(
        Geo {
            lat: hi_lat,
            lon: lo_lon,
        },
        0.,
    );
    let (x1, y1) = project(
        Geo {
            lat: lo_lat,
            lon: hi_lon,
        },
        0.,
    );
    let center = unproject(f64::midpoint(x0, x1), f64::midpoint(y0, y1), 0.);
    let room_w = (w - 2. * margin).max(1.);
    let room_h = (h - 2. * margin).max(1.);
    let mut zoom = 15.;
    while zoom > MIN_ZOOM {
        let scale = TILE * 2_f64.powf(zoom);
        if (x1 - x0) * scale <= room_w && (y1 - y0) * scale <= room_h {
            break;
        }
        zoom -= 1.;
    }
    Some((center, zoom))
}

impl Scene {
    /// Where `p` falls in a map `w` by `h` points.
    fn place(&self, p: Geo, w: f64, h: f64) -> (f64, f64) {
        let (x, y) = project(p, self.iz);
        (
            (x - self.cx) * self.scale + w / 2.,
            (y - self.cy) * self.scale + h / 2.,
        )
    }

    /// A class's colour in this scene.
    fn ink(&self, class: MapClass) -> gpui_kit::Rgba {
        let colour = colour(class, self.dark);
        if self.muted { grey(colour) } else { colour }
    }

    /// One tile's fills (`pass` 0) or lines and names (`pass` 1).
    #[allow(clippy::cast_possible_truncation, reason = "points on a screen")]
    fn paint_tile(
        &self,
        tile: &SceneTile,
        pass: u8,
        (left, top, w, h): (f64, f64, f64, f64),
        labels: &mut Vec<(u32, usize, String, f64, f64)>,
        window: &mut Window,
    ) {
        // A stand-in from another zoom is `f` scene tiles across.
        let f = 2_f64.powf(self.iz - tile.z);
        let span = self.scale * f;
        let ox = (tile.x * f - self.cx) * self.scale + w / 2.;
        let oy = (tile.y * f - self.cy) * self.scale + h / 2.;
        // A stand-in's names would sit where the real tile's go: left out.
        let stand_in = (tile.z - self.iz).abs() > 0.5;
        for shape in tile.shapes.iter() {
            if shape.class == MapClass::Place {
                if pass == 1
                    && !stand_in
                    && let Some(text) = &shape.label
                    && let Some((x, y)) = shape.parts.first().and_then(|p| p.first())
                {
                    let (px_, py_) = (ox + f64::from(*x) * span, oy + f64::from(*y) * span);
                    if px_ > -40. && px_ < w + 40. && py_ > 0. && py_ < h + 10. {
                        labels.push((shape.rank, labels.len(), text.clone(), px_, py_));
                    }
                }
                continue;
            }
            let filled = shape.class.filled();
            if (pass == 0) != filled {
                continue;
            }
            #[allow(clippy::cast_possible_truncation, reason = "a zoom")]
            let width = shape.class.width(self.zoom as f32).max(0.5);
            let mut path = if filled {
                PathBuilder::fill()
            } else {
                PathBuilder::stroke(px(width))
            };
            let mut any = false;
            for part in &shape.parts {
                if part.len() < 2 {
                    continue;
                }
                // A part wholly off the map is not built.
                let (mut lo_x, mut hi_x, mut lo_y, mut hi_y) =
                    (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
                for (x, y) in part {
                    let (sx, sy) = (ox + f64::from(*x) * span, oy + f64::from(*y) * span);
                    lo_x = lo_x.min(sx);
                    hi_x = hi_x.max(sx);
                    lo_y = lo_y.min(sy);
                    hi_y = hi_y.max(sy);
                }
                if hi_x < -4. || lo_x > w + 4. || hi_y < -4. || lo_y > h + 4. {
                    continue;
                }
                for (i, (x, y)) in part.iter().enumerate() {
                    let at = point(
                        px((left + ox + f64::from(*x) * span) as f32),
                        px((top + oy + f64::from(*y) * span) as f32),
                    );
                    if i == 0 {
                        path.move_to(at);
                    } else {
                        path.line_to(at);
                    }
                }
                if filled {
                    path.close();
                }
                any = true;
            }
            if any && let Ok(path) = path.build() {
                window.paint_path(path, self.ink(shape.class));
            }
        }
    }

    /// Fills first, then lines with their class's width, then place names: the most important
    /// first, none within 90 by 22 points of one already placed.
    #[allow(clippy::cast_possible_truncation, reason = "points on a screen")]
    fn paint(&self, bounds: Bounds<Pixels>, font: &Font, window: &mut Window, cx: &mut App) {
        let ground = rgb(if self.dark { 0x001B_1B1F } else { 0x00F3_EFE8 });
        let ground = if self.muted { grey(ground) } else { ground };
        window.paint_quad(fill(bounds, ground));
        let (w, h) = (f64::from(bounds.size.width), f64::from(bounds.size.height));
        let (left, top) = (f64::from(bounds.origin.x), f64::from(bounds.origin.y));
        let mut labels: Vec<(u32, usize, String, f64, f64)> = Vec::new();
        for pass in 0..2u8 {
            for tile in &self.tiles {
                let mut draw = |window: &mut Window| {
                    self.paint_tile(tile, pass, (left, top, w, h), &mut labels, window);
                };
                match tile.over {
                    Some((x, y)) => {
                        let at = point(
                            px((left + (x - self.cx) * self.scale + w / 2.) as f32),
                            px((top + (y - self.cy) * self.scale + h / 2.) as f32),
                        );
                        let side = px(self.scale as f32);
                        let bounds = Bounds::new(at, gpui_kit::size(side, side));
                        window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), draw);
                    }
                    None => draw(window),
                }
            }
        }
        labels.sort_by_key(|l| (l.0, l.1));
        let mut placed: Vec<(f64, f64)> = Vec::new();
        let ink: gpui_kit::Hsla = self.ink(MapClass::Place).into();
        for (_, _, text, x, y) in labels {
            if placed
                .iter()
                .any(|(px_, py_)| (px_ - x).abs() < 90. && (py_ - y).abs() < 22.)
            {
                continue;
            }
            placed.push((x, y));
            let text: SharedString = text.into();
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color: ink,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window.text_system().shape_line(text, px(12.), &[run], None);
            let origin = point(
                px((left + x) as f32) - line.width() / 2.,
                px((top + y) as f32) - px(16.),
            );
            let _painted = line.paint(origin, px(16.), TextAlign::Left, None, window, cx);
        }
    }
}

/// A map `w` by `h` points centred on `center` at `zoom`, with `pin` marked when it is on it,
/// without colour when `muted`. Decorative by itself: what holds it says what it is.
#[allow(clippy::cast_possible_truncation, reason = "points on a screen")]
#[allow(
    clippy::too_many_arguments,
    reason = "where, how near, how big, its pin, and how it looks: each distinct"
)]
pub(super) fn map(
    center: Geo,
    zoom: f64,
    w: f32,
    h: f32,
    pin: Option<Geo>,
    muted: bool,
    l: Look,
    cx: &mut App,
) -> gpui_kit::Div {
    let dark = l.mode == dt::Mode::Dark;
    let scene = scene(center, zoom, f64::from(w), f64::from(h), dark, muted, cx);
    let pin = pin.map(|p| scene.place(p, f64::from(w), f64::from(h)));
    let painted = canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            let font = Font {
                weight: FontWeight::SEMIBOLD,
                ..window.text_style().font()
            };
            window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
                scene.paint(bounds, &font, window, cx);
            });
        },
    )
    .absolute()
    .size_full();
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_none()
        .overflow_hidden()
        .child(painted)
        .children(pin.map(|(x, y)| pin_mark(x as f32, y as f32, l)))
        .child(
            div()
                .absolute()
                .right(px(4.))
                .bottom(px(2.))
                .text_size(px(9.))
                .text_color(colour(MapClass::Place, dark))
                .child("© OpenStreetMap contributors"),
        )
}

/// A place's pin: its tip on the place, a soft shadow under it.
fn pin_mark(x: f32, y: f32, l: Look) -> gpui_kit::Div {
    div()
        .absolute()
        .left(px(x - 17.))
        .top(px(y - 41.))
        .w(px(34.))
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .size(px(34.))
                .rounded_full()
                .bg(c(l.p.primary))
                .border_2()
                .border_color(gpui_kit::white())
                .shadow(crate::design::shadow(l.p.foreground, 0.2, 2., 4.))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::MapPin, 18., l.p.primary_foreground)),
        )
        .child(div().w(px(3.)).h(px(7.)).rounded_full().bg(c(l.p.primary)))
}

/// What the map's keys and wheel do to a centre and a zoom; answers whether it took the key.
fn key_moves(key: &str, center: &mut Geo, zoom: &mut f64) -> bool {
    const STEP: f64 = 64.;
    match key {
        "left" => *center = moved(*center, STEP, 0., *zoom),
        "right" => *center = moved(*center, -STEP, 0., *zoom),
        "up" => *center = moved(*center, 0., STEP, *zoom),
        "down" => *center = moved(*center, 0., -STEP, *zoom),
        "+" | "=" => *zoom = (*zoom + 1.).min(MAX_ZOOM),
        "-" | "_" => *zoom = (*zoom - 1.).max(MIN_ZOOM),
        _ => return false,
    }
    true
}

/// A preview is not a chosen pin. Zooming takes control of the camera
/// without selecting the default centre as a destination.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum MapIntent {
    Preview,
    Browsing,
    Pinned,
}

impl MapIntent {
    fn zoom(&mut self) {
        if *self == Self::Preview {
            *self = Self::Browsing;
        }
    }
}

/// A map a person moves: drag it, pinch, turn the wheel, or with the keyboard on it use the arrows
/// and plus and minus.
pub(super) struct Moving {
    pub(super) intent: MapIntent,
    pub(super) fixed_pin: bool,
    pub(super) center: Geo,
    pub(super) zoom: f64,
    /// Where a drag began, and the centre then.
    pub(super) drag: Option<(Point<Pixels>, Geo)>,
    pub(super) focus: FocusHandle,
}

impl Moving {
    pub(super) fn new(center: Geo, zoom: f64, cx: &mut App) -> Self {
        Self {
            center,
            zoom,
            intent: MapIntent::Preview,
            fixed_pin: false,
            drag: None,
            focus: cx.focus_handle(),
        }
    }

    fn zoom_by(&mut self, by: f64) {
        if by != 0. {
            self.intent.zoom();
            self.zoom = (self.zoom + by).clamp(MIN_ZOOM, MAX_ZOOM);
        }
    }
}

/// The interactive map of a view that keeps a [`Moving`]: `get` finds it in the view.
#[allow(
    clippy::too_many_arguments,
    reason = "the map's width, height, pin and name, and its view's state: each distinct"
)]
pub(super) fn moving_map<V: 'static>(
    w: f32,
    h: f32,
    pin: Option<Geo>,
    label: &str,
    get: fn(&mut V) -> &mut Moving,
    state: &Moving,
    l: Look,
    cx: &mut Context<V>,
) -> AnyElement {
    let picture = map(state.center, state.zoom, w, h, pin, false, l, cx);
    map_surface((w, h), picture, label, get, state, l, cx)
}

/// The interaction layer can be exercised with a local canvas without fetching any tiles.
fn map_surface<V: 'static>(
    (w, h): (f32, f32),
    picture: gpui_kit::Div,
    label: &str,
    get: fn(&mut V) -> &mut Moving,
    state: &Moving,
    l: Look,
    cx: &mut Context<V>,
) -> AnyElement {
    let midpoint = Rc::new(Cell::new(None));
    let measured = midpoint.clone();
    div()
        .on_children_prepainted(move |children, _, _| {
            measured.set(children.first().map(Bounds::center));
        })
        .id("map")
        .role(Role::Group)
        .aria_label(SharedString::from(format!(
            "{label}. Arrow keys move the map, plus and minus zoom."
        )))
        .track_focus(&state.focus)
        .tab_stop(true)
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_none()
        .rounded(px(l.r.control))
        .overflow_hidden()
        .cursor(gpui_kit::CursorStyle::OpenHand)
        .focus_visible(move |s| s.shadow(crate::design::ring(l)))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            let m = get(this);
            let (mut center, mut zoom) = (m.center, m.zoom);
            if key_moves(event.keystroke.key.as_str(), &mut center, &mut zoom) {
                if m.center == center {
                    m.intent.zoom();
                } else {
                    m.intent = MapIntent::Pinned;
                }
                m.center = center;
                m.zoom = zoom;
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                let m = get(this);
                m.drag = Some((event.position, m.center));
                window.focus(&m.focus, cx);
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
            let m = get(this);
            if event.pressed_button != Some(MouseButton::Left) {
                m.drag = None;
                return;
            }
            if let Some((from, center)) = m.drag {
                let by = event.position - from;
                let next = moved(center, f64::from(by.x), f64::from(by.y), m.zoom);
                if next != m.center && by != point(px(0.), px(0.)) {
                    m.intent = MapIntent::Pinned;
                }
                m.center = next;
                cx.notify();
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseUpEvent, _, _| get(this).drag = None),
        )
        .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
            let dy = f64::from(event.delta.pixel_delta(px(20.)).y);
            get(this).zoom_by(dy / 120.);
            cx.stop_propagation();
            cx.notify();
        }))
        .on_pinch(cx.listener(move |this, event: &PinchEvent, _, cx| {
            let m = get(this);
            let anchor = if m.fixed_pin {
                (0., 0.)
            } else {
                let offset = event.position - midpoint.get().unwrap_or(event.position);
                (f64::from(offset.x), f64::from(offset.y))
            };
            let (center, zoom) = pinch(m.center, m.zoom, 1. + f64::from(event.delta), anchor);
            if (zoom - m.zoom).abs() > f64::EPSILON {
                m.intent.zoom();
                m.drag = None;
                m.center = center;
                m.zoom = zoom;
                cx.notify();
            }
            cx.stop_propagation();
        }))
        .child(picture)
        .child(
            div()
                .absolute()
                .top(px(10.))
                .right(px(10.))
                .flex()
                .flex_col()
                .gap_2()
                .child(div().rounded(px(l.r.icon_button)).bg(c(l.p.card)).child(
                    icon_btn("map-zoom-in", Icon::ZoomIn, "Zoom in").on_click(cx.listener(
                        move |this, _, _, cx| {
                            get(this).zoom_by(1.);
                            cx.notify();
                        },
                    )),
                ))
                .child(div().rounded(px(l.r.icon_button)).bg(c(l.p.card)).child(
                    icon_btn("map-zoom-out", Icon::ZoomOut, "Zoom out").on_click(cx.listener(
                        move |this, _, _, cx| {
                            get(this).zoom_by(-1.);
                            cx.notify();
                        },
                    )),
                )),
        )
        .into_any_element()
}

/// The size a map gets in a sheet `sheet_w` wide in this window.
pub(super) fn map_size(sheet_w: f32, window: &Window) -> (f32, f32) {
    let viewport = window.viewport_size();
    let w = (sheet_w.min(f32::from(viewport.width) - 48.) - 32.).max(200.);
    let h = (f32::from(viewport.height) - 330.).clamp(180., 420.);
    (w, h)
}

/// The width of the sheets that hold a map.
pub(super) const SHEET_W: f32 = 640.;

/// A place's map over the window.
struct PlaceMap {
    label: String,
    place: Geo,
    /// Who sent it: their avatar marks the place, as in the bubble.
    who: Option<[u8; 16]>,
    moving: Moving,
}

/// Opens the map of `place`, marked with `who`'s avatar when given.
pub fn open_place(
    label: &str,
    place: Geo,
    who: Option<[u8; 16]>,
    window: &mut Window,
    cx: &mut App,
) {
    let title = if label.is_empty() {
        "Location".to_owned()
    } else {
        label.to_owned()
    };
    let view = cx.new(|cx| PlaceMap {
        label: title.clone(),
        place,
        who,
        moving: Moving::new(place, 15., cx),
    });
    let focus = view.read(cx).moving.focus.clone();
    overlay::sheet_wide(title, view.into(), SHEET_W, window, cx);
    window.focus(&focus, cx);
}

/// Hands a place to the system's maps app, only when the person chooses it.
fn open_in_maps(place: Geo, label: &str, cx: &mut App) {
    let url = if cfg!(target_os = "macos") {
        let name: String = label
            .chars()
            .map(|ch| {
                if ch.is_alphanumeric() {
                    ch.to_string()
                } else {
                    "+".to_owned()
                }
            })
            .collect();
        format!(
            "https://maps.apple.com/?ll={:.6},{:.6}&q={name}",
            place.lat, place.lon
        )
    } else if cfg!(target_os = "windows") {
        format!("bingmaps:?cp={:.6}~{:.6}&lvl=16", place.lat, place.lon)
    } else {
        format!("geo:{:.6},{:.6}", place.lat, place.lon)
    };
    cx.open_url(&url);
}

impl Render for PlaceMap {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (w, h) = map_size(SHEET_W, window);
        let label = format!("Map of {}", self.label);
        let map = moving_map(
            w,
            h,
            self.who.is_none().then_some(self.place),
            &label,
            |v: &mut Self| &mut v.moving,
            &self.moving,
            l,
            cx,
        );
        // The sender's avatar on the place, moving with the map.
        let map = match self.who {
            Some(id) => {
                let (x, y) = spot(
                    self.moving.center,
                    self.moving.zoom,
                    f64::from(w),
                    f64::from(h),
                    self.place,
                );
                let (name, _) = super::live::who(id, cx);
                #[allow(clippy::cast_possible_truncation, reason = "points on a screen")]
                let pin =
                    super::live::avatar_pin(id, &name, (x as f32, y as f32), None, false, l, cx);
                div()
                    .relative()
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(l.r.control))
                    .overflow_hidden()
                    .child(map)
                    .child(pin)
                    .into_any_element()
            }
            None => map,
        };
        let (place, name) = (self.place, self.label.clone());
        div()
            .px_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(map)
            .child(small(
                format!("{:.5}, {:.5}", self.place.lat, self.place.lon),
                l,
            ))
            .child(
                div().flex().justify_end().child(
                    button("map-open", "Open in Maps")
                        .on_click(move |_, _, cx| open_in_maps(place, &name, cx)),
                ),
            )
    }
}

/// "48.2082, 16.3738" (or with a space or a semicolon between) as a place.
pub(super) fn typed_place(text: &str) -> Option<Geo> {
    let mut parts = text.split([',', ';', ' ']).filter(|p| !p.trim().is_empty());
    let lat: f64 = parts.next()?.trim().parse().ok()?;
    let lon: f64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() || !(-90. ..=90.).contains(&lat) || !(-180. ..=180.).contains(&lon) {
        return None;
    }
    Some(Geo { lat, lon })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_takes_camera_control_without_creating_or_erasing_a_pin() {
        let mut intent = MapIntent::Preview;
        intent.zoom();
        assert_eq!(intent, MapIntent::Browsing);
        intent = MapIntent::Pinned;
        intent.zoom();
        assert_eq!(intent, MapIntent::Pinned);
    }

    #[cfg(feature = "dev-shots")]
    #[test]
    fn trackpad_pinch_reaches_map_and_preserves_picker_pin() {
        struct Surface(Moving);
        impl Render for Surface {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                map_surface(
                    (400., 300.),
                    div().size_full(),
                    "Map",
                    |v: &mut Self| &mut v.0,
                    &self.0,
                    look(window, cx),
                    cx,
                )
            }
        }
        let mut app = gpui_kit::TestAppContext::single();
        let start = Geo {
            lat: 48.2,
            lon: 16.3,
        };
        let (view, cx) = app.add_window_view(|_, cx| Surface(Moving::new(start, 12., cx)));
        let position = point(px(280.), px(120.));
        cx.simulate_mouse_move(position, None, gpui_kit::Modifiers::default());
        cx.simulate_event(PinchEvent {
            position,
            delta: 1.,
            ..Default::default()
        });
        let center = view.update(cx, |v, _| {
            assert!((v.0.zoom - 13.).abs() < 1e-8);
            let at = moved(start, -80., 30., 12.);
            let (x, y) = spot(v.0.center, v.0.zoom, 400., 300., at);
            assert!((x - 280.).abs() < 1e-5 && (y - 120.).abs() < 1e-5);
            v.0.fixed_pin = true;
            v.0.intent = MapIntent::Pinned;
            v.0.center
        });
        cx.simulate_event(PinchEvent {
            position,
            delta: -0.5,
            ..Default::default()
        });
        view.update(cx, |v, _| {
            assert!((v.0.zoom - 12.).abs() < 1e-8);
            assert_eq!(v.0.center, center);
            assert_eq!(v.0.intent, MapIntent::Pinned);
        });
    }

    #[test]
    fn pinch_preserves_the_location_under_the_cursor_even_at_a_zoom_limit() {
        let start = Geo {
            lat: 48.2,
            lon: 16.3,
        };
        for (zoom, factor, expected) in [(12., 2., 13.), (17.5, 2., 18.), (2.5, 0.25, 2.)] {
            let at = moved(start, -80., 30., zoom);
            let (center, level) = pinch(start, zoom, factor, (80., -30.));
            assert!((level - expected).abs() < 1e-9);
            let (x, y) = spot(center, level, 0., 0., at);
            assert!((x - 80.).abs() < 1e-6 && (y + 30.).abs() < 1e-6);
            assert_eq!(pinch(start, zoom, factor, (0., 0.)).0, start);
        }
        assert_eq!(pinch(start, 15., 0., (80., -30.)), (start, 15.));
    }

    #[test]
    fn projection_round_trips() {
        let vienna = Geo {
            lat: 48.2082,
            lon: 16.3738,
        };
        let (x, y) = project(vienna, 14.);
        let back = unproject(x, y, 14.);
        assert!((back.lat - vienna.lat).abs() < 1e-6 && (back.lon - vienna.lon).abs() < 1e-6);
        // The tile the core is asked for at zoom 14.
        assert_eq!((x.floor(), y.floor()), (8937., 5681.));
    }

    #[test]
    fn dragging_right_moves_the_centre_west() {
        let from = Geo { lat: 0., lon: 0. };
        let to = moved(from, 256., 0., 3.);
        assert!(
            (to.lon + 45.).abs() < 1e-6,
            "one tile at zoom 3 is 45 degrees, got {}",
            to.lon
        );
        // The map never leaves the world.
        let edge = moved(
            Geo {
                lat: 0.,
                lon: -179.,
            },
            100_000.,
            0.,
            3.,
        );
        assert!(edge.lon >= -180.);
    }

    #[test]
    fn a_spot_is_placed_around_the_centre() {
        let centre = Geo {
            lat: 44.4268,
            lon: 26.1025,
        };
        let (x, y) = spot(centre, 15., 300., 200., centre);
        assert!((x - 150.).abs() < 1e-6 && (y - 100.).abs() < 1e-6);
        let (east, _) = spot(
            centre,
            15.,
            300.,
            200.,
            Geo {
                lat: 44.4268,
                lon: 26.11,
            },
        );
        assert!(east > 150., "east is to the right");
        // About 3.4 m a point at zoom 15 in Bucharest.
        let m = metres_per_point(44.4268, 15.);
        assert!((3.0..4.0).contains(&m), "{m}");
    }

    #[test]
    fn fitting_shows_every_point() {
        assert_eq!(fit(&[], 400., 300., 40.), None);
        let one = Geo {
            lat: 44.4268,
            lon: 26.1025,
        };
        let (centre, zoom) = fit(&[one], 400., 300., 40.).expect("one point");
        assert!((centre.lat - one.lat).abs() < 1e-9 && (centre.lon - one.lon).abs() < 1e-9);
        assert!((zoom - 15.).abs() < f64::EPSILON);
        let two = Geo {
            lat: 44.45,
            lon: 26.15,
        };
        let (centre, zoom) = fit(&[one, two], 400., 300., 40.).expect("two points");
        assert!((11. ..15.).contains(&zoom), "{zoom}");
        for p in [one, two] {
            let (x, y) = spot(centre, zoom, 400., 300., p);
            assert!(
                (40. ..=360.).contains(&x) && (40. ..=260.).contains(&y),
                "{x}, {y}"
            );
        }
    }

    #[test]
    fn typed_coordinates_are_read() {
        assert_eq!(
            typed_place("48.2082, 16.3738"),
            Some(Geo {
                lat: 48.2082,
                lon: 16.3738
            })
        );
        assert_eq!(
            typed_place("-33.9 151.2"),
            Some(Geo {
                lat: -33.9,
                lon: 151.2
            })
        );
        assert_eq!(typed_place("91, 0"), None);
        assert_eq!(typed_place("vienna"), None);
        assert_eq!(typed_place("1, 2, 3"), None);
    }
}
