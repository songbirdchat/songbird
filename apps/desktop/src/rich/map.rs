//! Maps (D-0142, MSG-37, MSG-53, MSG-98, BE-23): OpenStreetMap vector tiles from Songbird's own
//! server, decoded and styled by the core (`Core::map_tile`) and painted here. No map company
//! is asked anything; the server sees which tiles an address asks for, never which account.
//!
//! - [`still`]: a place's map in its bubble, zoom 15, its pin at the centre;
//! - [`open_place`]: a place's map over the window, to pan and zoom around its pin;
//! - [`open_picker`]: "Send a location": the map moves under a fixed pin.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Font, FontWeight,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels,
    Point, Role, ScrollEvent, SharedString, TextAlign, TextRun, Window, canvas, div, fill, point,
    prelude::*, px, rgb,
};
use songbird_design_tokens as dt;
use songbird_session::{MAP_MAX_ZOOM, MapClass, MapShape};

use super::store::{Store, redraw, store};
use crate::core::model::{attempt, core};
use crate::design::parts::Spoken as _;
#[cfg(not(target_os = "macos"))]
use crate::design::toast;
use crate::design::{Icon, Look, button, c, field, icon, icon_btn, look, overlay, small};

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
    /// Where the location picker was last left, this session.
    last: Option<(Geo, f64)>,
}

impl Tiles {
    /// A tile's shapes if they are here; else asks for them (once) and answers `None` for now.
    fn shapes(&mut self, key: Key, cx: &mut Context<Store>) -> Option<Arc<Vec<MapShape>>> {
        match self.slots.get(&key) {
            Some(Slot::Ready(shapes)) => return Some(Arc::clone(shapes)),
            Some(Slot::Loading | Slot::Unknown) => return None,
            Some(Slot::Failed(at)) if at.elapsed() < RETRY => return None,
            Some(Slot::Failed(_)) | None => {}
        }
        // Past 512 tiles, all but those on their way are dropped.
        if self.slots.len() > 512 {
            self.slots.retain(|_, slot| matches!(slot, Slot::Loading));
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
}

/// One frame of a map, ready to paint.
struct Scene {
    dark: bool,
    zoom: f64,
    /// How many points a tile spans at the shown zoom.
    scale: f64,
    /// The tiles' integer zoom, and the centre in tile coordinates at it.
    iz: f64,
    cx: f64,
    cy: f64,
    tiles: Vec<(f64, f64, Arc<Vec<MapShape>>)>,
}

/// What a map at `center` and `zoom`, `w` by `h` points, draws now: the tiles at the integer
/// zoom below `zoom` (at most the server's deepest) that are here.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "tile numbers, clamped to the grid"
)]
fn scene(center: Geo, zoom: f64, w: f64, h: f64, dark: bool, cx: &mut App) -> Scene {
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
        store.update(cx, |s, cx| {
            let mut ty = y0;
            while ty <= y1 {
                let mut tx = x0;
                while tx <= x1 {
                    let key = (iz as u8, tx as u32, ty as u32);
                    if let Some(shapes) = s.tiles.shapes(key, cx) {
                        tiles.push((tx, ty, shapes));
                    }
                    tx += 1.;
                }
                ty += 1.;
            }
        });
    }
    Scene {
        dark,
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

impl Scene {
    /// Where `p` falls in a map `w` by `h` points.
    fn place(&self, p: Geo, w: f64, h: f64) -> (f64, f64) {
        let (x, y) = project(p, self.iz);
        (
            (x - self.cx) * self.scale + w / 2.,
            (y - self.cy) * self.scale + h / 2.,
        )
    }

    /// Fills first, then lines with their class's width, then place names: the most important
    /// first, none within 90 by 22 points of one already placed.
    #[allow(clippy::cast_possible_truncation, reason = "points on a screen")]
    fn paint(&self, bounds: Bounds<Pixels>, font: &Font, window: &mut Window, cx: &mut App) {
        let ground = rgb(if self.dark { 0x001B_1B1F } else { 0x00F3_EFE8 });
        window.paint_quad(fill(bounds, ground));
        let (w, h) = (f64::from(bounds.size.width), f64::from(bounds.size.height));
        let (left, top) = (f64::from(bounds.origin.x), f64::from(bounds.origin.y));
        let mut labels: Vec<(u32, usize, &str, f64, f64)> = Vec::new();
        for pass in 0..2 {
            for (tx, ty, shapes) in &self.tiles {
                let ox = (tx - self.cx) * self.scale + w / 2.;
                let oy = (ty - self.cy) * self.scale + h / 2.;
                for shape in shapes.iter() {
                    if shape.class == MapClass::Place {
                        if pass == 1
                            && let Some(text) = &shape.label
                            && let Some((x, y)) = shape.parts.first().and_then(|p| p.first())
                        {
                            let (px_, py_) = (
                                ox + f64::from(*x) * self.scale,
                                oy + f64::from(*y) * self.scale,
                            );
                            if px_ > -40. && px_ < w + 40. && py_ > 0. && py_ < h + 10. {
                                labels.push((shape.rank, labels.len(), text, px_, py_));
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
                            let (sx, sy) = (
                                ox + f64::from(*x) * self.scale,
                                oy + f64::from(*y) * self.scale,
                            );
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
                                px((left + ox + f64::from(*x) * self.scale) as f32),
                                px((top + oy + f64::from(*y) * self.scale) as f32),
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
                        window.paint_path(path, colour(shape.class, self.dark));
                    }
                }
            }
        }
        labels.sort_by_key(|l| (l.0, l.1));
        let mut placed: Vec<(f64, f64)> = Vec::new();
        let ink: gpui_kit::Hsla = colour(MapClass::Place, self.dark).into();
        for (_, _, text, x, y) in labels {
            if placed
                .iter()
                .any(|(px_, py_)| (px_ - x).abs() < 90. && (py_ - y).abs() < 22.)
            {
                continue;
            }
            placed.push((x, y));
            let text: SharedString = text.to_owned().into();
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

/// A map `w` by `h` points centred on `center` at `zoom`, with `pin` marked when it is on it.
/// Decorative by itself: what holds it says what it is.
#[allow(clippy::cast_possible_truncation, reason = "points on a screen")]
fn map(
    center: Geo,
    zoom: f64,
    w: f32,
    h: f32,
    pin: Option<Geo>,
    l: Look,
    cx: &mut App,
) -> gpui_kit::Div {
    let dark = l.mode == dt::Mode::Dark;
    let scene = scene(center, zoom, f64::from(w), f64::from(h), dark, cx);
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

/// A place's still map (MSG-37): zoom 15, its pin at the centre.
pub fn still(place: Geo, w: f32, h: f32, l: Look, cx: &mut App) -> gpui_kit::Div {
    map(place, 15., w, h, Some(place), l, cx)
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

/// A map a person moves: drag it, turn the wheel, or with the keyboard on it use the arrows
/// and plus and minus.
struct Moving {
    center: Geo,
    zoom: f64,
    /// Where a drag began, and the centre then.
    drag: Option<(Point<Pixels>, Geo)>,
    focus: FocusHandle,
}

impl Moving {
    fn new(center: Geo, zoom: f64, cx: &mut App) -> Self {
        Self {
            center,
            zoom,
            drag: None,
            focus: cx.focus_handle(),
        }
    }

    fn zoom_by(&mut self, by: f64) {
        self.zoom = (self.zoom + by).clamp(MIN_ZOOM, MAX_ZOOM);
    }
}

/// The interactive map of a view that keeps a [`Moving`]: `get` finds it in the view.
#[allow(
    clippy::too_many_arguments,
    reason = "the map's width, height, pin and name, and its view's state: each distinct"
)]
fn moving_map<V: 'static>(
    w: f32,
    h: f32,
    pin: Option<Geo>,
    label: &str,
    get: fn(&mut V) -> &mut Moving,
    state: &Moving,
    l: Look,
    cx: &mut Context<V>,
) -> AnyElement {
    let picture = map(state.center, state.zoom, w, h, pin, l, cx);
    div()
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
                m.center = moved(center, f64::from(by.x), f64::from(by.y), m.zoom);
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
fn map_size(sheet_w: f32, window: &Window) -> (f32, f32) {
    let viewport = window.viewport_size();
    let w = (sheet_w.min(f32::from(viewport.width) - 48.) - 32.).max(200.);
    let h = (f32::from(viewport.height) - 330.).clamp(180., 420.);
    (w, h)
}

/// The width of the sheets that hold a map.
const SHEET_W: f32 = 640.;

/// A place's map over the window (MSG-98, GAP-19).
struct PlaceMap {
    label: String,
    place: Geo,
    moving: Moving,
}

/// Opens the map of `place`.
pub fn open_place(label: &str, place: Geo, window: &mut Window, cx: &mut App) {
    let title = if label.is_empty() {
        "Location".to_owned()
    } else {
        label.to_owned()
    };
    let view = cx.new(|cx| PlaceMap {
        label: title.clone(),
        place,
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
            Some(self.place),
            &label,
            |v: &mut Self| &mut v.moving,
            &self.moving,
            l,
            cx,
        );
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

/// "Send a location" (MSG-53): the person moves the map under a fixed pin, then sends that
/// place.
struct Picker {
    chat: [u8; 16],
    moving: Moving,
    /// Coordinates typed to go to.
    typed: Entity<InputState>,
    problem: Option<SharedString>,
    /// A fix is being asked of the system (not offered on macOS, see `locate`).
    #[cfg_attr(
        target_os = "macos",
        expect(dead_code, reason = "no one-shot location on macOS yet")
    )]
    locating: bool,
}

/// Opens "Send a location" for `chat`.
pub fn open_picker(chat: [u8; 16], window: &mut Window, cx: &mut App) {
    // Where the map was last left, this session; else the middle of Europe at country scale.
    let (center, zoom) = store(cx)
        .read(cx)
        .tiles
        .last
        .unwrap_or((Geo { lat: 48., lon: 12. }, 5.));
    let view = cx.new(|cx| {
        let typed = cx.new(|cx| InputState::new(window, cx).placeholder("48.2082, 16.3738"));
        cx.subscribe_in(
            &typed,
            window,
            |this: &mut Picker, _, event: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.go(cx);
                }
            },
        )
        .detach();
        Picker {
            chat,
            moving: Moving::new(center, zoom, cx),
            typed,
            problem: None,
            locating: false,
        }
    });
    let focus = view.read(cx).moving.focus.clone();
    overlay::sheet_wide("Send a location", view.into(), SHEET_W, window, cx);
    window.focus(&focus, cx);
}

/// "48.2082, 16.3738" (or with a space or a semicolon between) as a place.
fn typed_place(text: &str) -> Option<Geo> {
    let mut parts = text.split([',', ';', ' ']).filter(|p| !p.trim().is_empty());
    let lat: f64 = parts.next()?.trim().parse().ok()?;
    let lon: f64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() || !(-90. ..=90.).contains(&lat) || !(-180. ..=180.).contains(&lon) {
        return None;
    }
    Some(Geo { lat, lon })
}

impl Picker {
    fn go(&mut self, cx: &mut Context<Self>) {
        let text = self.typed.read(cx).value().to_string();
        match typed_place(&text) {
            Some(place) => {
                self.moving.center = place;
                self.moving.zoom = self.moving.zoom.max(14.);
                self.problem = None;
            }
            None => {
                self.problem =
                    Some("Write a latitude and a longitude, like 48.2082, 16.3738.".into());
            }
        }
        cx.notify();
    }

    /// Centres the map on where this computer is: one fix, asked of the system.
    #[cfg(not(target_os = "macos"))]
    fn locate(&mut self, cx: &mut Context<Self>) {
        self.locating = true;
        cx.notify();
        let (tell, told) = tokio::sync::oneshot::channel();
        songbird_device::location::current(Box::new(move |found| {
            let _gone = tell.send(found);
        }));
        cx.spawn(async move |this, cx| {
            let found = told.await;
            let _gone = this.update(cx, |this, cx| {
                this.locating = false;
                match found {
                    Ok(Ok(position)) => {
                        this.moving.center = Geo { lat: position.latitude, lon: position.longitude };
                        this.moving.zoom = 16.;
                    }
                    Ok(Err(songbird_device::location::Failure::Denied)) => toast::show(
                        "Songbird isn't allowed to use your location. Allow it in your device's settings.",
                        cx,
                    ),
                    _ => toast::show("Your location isn't available right now. Move the map instead.", cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (chat, at, zoom) = (self.chat, self.moving.center, self.moving.zoom);
        store(cx).update(cx, |s, _| s.tiles.last = Some((at, zoom)));
        overlay::close_sheet(window, cx);
        let name = format!("{:.5}, {:.5}", at.lat, at.lon);
        attempt(cx, "Couldn't send the location", move |core| async move {
            core.send_location(chat, at.lat, at.lon, name).await
        });
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (w, h) = map_size(SHEET_W, window);
        let at = self.moving.center;
        let label = format!("Map. The pin is at {:.5}, {:.5}", at.lat, at.lon);
        let map = moving_map(
            w,
            h,
            None,
            &label,
            |v: &mut Self| &mut v.moving,
            &self.moving,
            l,
            cx,
        );
        // The pin stays in the middle; the map moves under it.
        let fixed = div()
            .absolute()
            .left(px(w / 2. - 17.))
            .top(px(h / 2. - 34.))
            .child(icon(Icon::MapPin, 34., l.p.primary));
        let mut actions = div().flex().items_center().gap_2();
        #[cfg(not(target_os = "macos"))]
        {
            actions = actions.child(
                button("location-mine", "Use my location")
                    .disabled(self.locating)
                    .on_click(cx.listener(|this, _, _, cx| this.locate(cx))),
            );
        }
        actions = actions.child(div().flex_1()).child(
            button("location-send", "Send this location")
                .primary()
                .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
        );
        div()
            .px_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().relative().child(map).child(fixed))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(field(&self.typed, "Go to coordinates: latitude, longitude", l).flex_1())
                    .child(
                        button("location-go", "Go")
                            .on_click(cx.listener(|this, _, _, cx| this.go(cx))),
                    ),
            )
            .children(self.problem.clone().map(|problem| {
                div()
                    .id("location-problem")
                    .spoken(problem.clone())
                    .text_size(px(dt::font::SMALL))
                    .text_color(c(l.p.destructive))
                    .child(problem)
            }))
            .child(small(
                "Move the map so the pin marks the place. Only the people in this chat see it.",
                l,
            ))
            .child(actions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
