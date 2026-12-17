//! A chat's scene drawn (MSG-64, D-0340): the picture of a Scene pack behind the messages,
//! framed as the chat's state says (the point kept in view, the zoom past filling, how
//! strongly it shows). Pictures are fetched from the core, decoded off the main thread once and
//! kept here for every window. A live scene (a short video) plays on phones only: GPUI has no
//! video, so the desktop draws the theme's canvas for it and says so where scenes are chosen.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    App, Bounds, Corners, Div, Global, Pixels, RenderImage, Role, SharedString, Window, canvas,
    div, point, prelude::*, px, size,
};
use image::{DynamicImage, Frame};
use songbird_design_tokens as dt;
use songbird_session::{CoreError, DEFAULT_PACK_STRENGTH, SceneFrame};

use super::ink::Ink;
use crate::core::model::{model, send};
use crate::design::{c, look, spinner, text};

/// The longest side a scene is drawn from behind a conversation.
const BIG_SIDE: u32 = 2048;
/// The longest side of a scene's thumbnail.
const SMALL_SIDE: u32 = 320;
/// How many decoded scenes are kept, and how many thumbnails.
const KEEP_BIG: usize = 6;
const KEEP_SMALL: usize = 160;
/// How long after a failed fetch before it is tried again (a pack may still be installing).
const RETRY: Duration = Duration::from_secs(10);

/// A scene's picture, decoded for drawing.
#[derive(Clone)]
pub struct Art {
    pub image: Arc<RenderImage>,
    /// Its size in pixels.
    pub width: f32,
    pub height: f32,
}

impl Art {
    /// A decoded picture as GPUI draws it (BGRA), at most `side` pixels a side.
    #[must_use]
    pub fn of(picture: &DynamicImage, side: u32) -> Option<Self> {
        let small = if picture.width().max(picture.height()) > side {
            picture.thumbnail(side, side)
        } else {
            picture.clone()
        };
        let mut pixels = small.into_rgba8();
        let (w, h) = pixels.dimensions();
        if w == 0 || h == 0 {
            return None;
        }
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        #[allow(clippy::cast_precision_loss, reason = "at most 2048 pixels")]
        let (width, height) = (w as f32, h as f32);
        Some(Self {
            image: Arc::new(RenderImage::new(vec![Frame::new(pixels)])),
            width,
            height,
        })
    }
}

/// Where a scene's picture is.
#[derive(Clone)]
pub enum Shown {
    Ready(Art),
    /// A live scene: a video, which plays on phones.
    Live,
    Loading,
    /// The pack isn't here (yet), or its picture isn't one.
    Failed,
}

enum Slot {
    Shown(Shown),
    Failed(Instant),
}

#[derive(Default)]
struct Cache {
    slots: HashMap<([u8; 16], u32, bool), Slot>,
}

impl Global for Cache {}

/// Whether `bytes` are a video (an `MP4` or `QuickTime` file), a live scene.
#[must_use]
pub fn is_video(bytes: &[u8]) -> bool {
    matches!(bytes, [_, _, _, _, b'f', b't', b'y', b'p', ..])
}

fn decode(bytes: &[u8], side: u32) -> Shown {
    if is_video(bytes) {
        return Shown::Live;
    }
    crate::core::picture::decode(bytes)
        .and_then(|picture| Art::of(&picture, side))
        .map_or(Shown::Failed, Shown::Ready)
}

/// Picture `object` of scene pack `pack` (0: its first), large for a conversation or `small`
/// for a thumbnail. The first ask fetches and decodes it; every window is drawn again once it
/// is here.
pub fn art(pack: [u8; 16], object: u32, small: bool, cx: &mut App) -> Shown {
    let key = (pack, object, small);
    match cx.default_global::<Cache>().slots.get(&key) {
        Some(Slot::Shown(shown)) => return shown.clone(),
        Some(Slot::Failed(at)) if at.elapsed() < RETRY => return Shown::Failed,
        _ => {}
    }
    make_room(small, cx);
    cx.default_global::<Cache>()
        .slots
        .insert(key, Slot::Shown(Shown::Loading));
    send(
        cx,
        move |core| async move {
            let object = if object == 0 {
                core.packs()
                    .await?
                    .into_iter()
                    .find(|p| p.id == pack)
                    .and_then(|p| p.items.first().map(|i| i.object))
                    .ok_or(CoreError::Invalid("that scene isn't installed"))?
            } else {
                object
            };
            core.pack_item(pack, object).await
        },
        move |bytes, cx| match bytes {
            Ok(bytes) => {
                let side = if small { SMALL_SIDE } else { BIG_SIDE };
                let decoding = cx
                    .background_executor()
                    .spawn(async move { decode(&bytes, side) });
                cx.spawn(async move |cx| {
                    let shown = decoding.await;
                    cx.update(|cx| {
                        let slot = match shown {
                            Shown::Failed => Slot::Failed(Instant::now()),
                            shown => Slot::Shown(shown),
                        };
                        cx.default_global::<Cache>().slots.insert(key, slot);
                        cx.refresh_windows();
                    });
                })
                .detach();
            }
            Err(e) => {
                log::info!("a scene's picture isn't here yet: {e}");
                cx.default_global::<Cache>()
                    .slots
                    .insert(key, Slot::Failed(Instant::now()));
                cx.refresh_windows();
            }
        },
    );
    Shown::Loading
}

/// Lets go of the decoded pictures of one size when there are too many, their textures with
/// them once the frame being drawn is over.
fn make_room(small: bool, cx: &mut App) {
    let keep = if small { KEEP_SMALL } else { KEEP_BIG };
    let cache = cx.default_global::<Cache>();
    let held = cache.slots.keys().filter(|k| k.2 == small).count();
    if held < keep {
        return;
    }
    let mut gone = Vec::new();
    cache.slots.retain(|k, slot| {
        if k.2 != small {
            return true;
        }
        match slot {
            // Still on its way: its answer comes back to this slot.
            Slot::Shown(Shown::Loading) => true,
            Slot::Shown(Shown::Ready(art)) => {
                gone.push(Arc::clone(&art.image));
                false
            }
            _ => false,
        }
    });
    cx.defer(move |cx| {
        for image in gone {
            cx.drop_image(image, None);
        }
    });
}

/// How strongly a scene shows, 0 to 1: the frame's, or the default for a pack's picture.
#[must_use]
pub fn strength(frame: SceneFrame) -> f32 {
    let percent = if frame.strength == 0 {
        DEFAULT_PACK_STRENGTH
    } else {
        frame.strength
    };
    f32::from(percent) / 100.
}

/// Where a picture `iw` by `ih` sits in an area `w` by `h`, framed by `frame`: scaled to fill
/// the area, then zoomed; its focus point at the area's centre as far as the picture still
/// covers the area. Answers its left, top, width and height.
#[must_use]
pub fn place(w: f32, h: f32, iw: f32, ih: f32, frame: SceneFrame) -> [f32; 4] {
    if iw <= 0. || ih <= 0. {
        return [0., 0., w, h];
    }
    let frame = frame.bounded();
    let scale = (w / iw).max(h / ih) * f32::from(frame.zoom) / 100.;
    let (dw, dh) = (iw * scale, ih * scale);
    let fx = f32::from(frame.x) / 1000. * dw;
    let fy = f32::from(frame.y) / 1000. * dh;
    let left = (w / 2. - fx).clamp(w - dw, 0.);
    let top = (h / 2. - fy).clamp(h - dh, 0.);
    [left, top, dw, dh]
}

/// The scene's picture over the whole of its parent (which is `relative`), framed, at its
/// strength, its corners rounded by `radius`.
#[must_use]
pub fn backdrop(art: Art, frame: SceneFrame, radius: f32) -> Div {
    let painted = canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let [left, top, w, h] = place(
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
                art.width,
                art.height,
                frame,
            );
            let at = Bounds {
                origin: point(bounds.origin.x + px(left), bounds.origin.y + px(top)),
                size: size(px(w), px(h)),
            };
            if let Err(e) = window.paint_image(
                bounds,
                at,
                Corners::all(px(radius)),
                Arc::clone(&art.image),
                0,
                false,
            ) {
                log::warn!("a scene couldn't be drawn: {e}");
            }
        },
    )
    .size_full();
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .opacity(strength(frame))
        .child(painted)
}

/// The scene of `chat` behind its messages, when it has one that is here and still.
pub(super) fn behind(chat: [u8; 16], cx: &mut App) -> Option<Div> {
    let (pack, object, frame) = {
        let model = model(cx);
        let model = model.read(cx);
        let st = &model.chat(chat)?.state;
        (st.scene?, st.scene_object, st.scene_frame)
    };
    match art(pack, object, false, cx) {
        Shown::Ready(art) => Some(backdrop(art, frame, 0.)),
        Shown::Live | Shown::Loading | Shown::Failed => None,
    }
}

/// A small conversation of `chat` in its own colours over `shown` framed by `frame`, `w` by
/// `h` points: the scene page's preview and the framing editor's canvas.
pub fn sample(
    chat: [u8; 16],
    shown: &Shown,
    frame: SceneFrame,
    w: f32,
    h: f32,
    window: &Window,
    cx: &mut App,
) -> Div {
    let l = look(window, cx);
    let ink = {
        let model = model(cx);
        let model = model.read(cx);
        let theme = model.chat(chat).map_or(0, |c| c.state.theme);
        Ink::of(theme, &model.settings, l)
    };
    let reduced = !model(cx).read(cx).settings.animations;
    let bubble = |words: &'static str, mine: bool| {
        div()
            .flex()
            .when(mine, gpui_kit::Styled::justify_end)
            .child(
                div()
                    .max_w(relative_w(w))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(l.r.bubble))
                    .bg(c(ink.plate(mine)))
                    .child(text(words, dt::font::SMALL, 17., ink.text(mine))),
            )
    };
    let over = match shown {
        Shown::Ready(art) => Some(backdrop(art.clone(), frame, l.r.card).into_any_element()),
        Shown::Loading => Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(spinner(18., l, reduced))
                .into_any_element(),
        ),
        Shown::Live => Some(
            div()
                .absolute()
                .top(px(12.))
                .left(px(12.))
                .right(px(12.))
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(l.r.small))
                        .bg(c(l.p.card))
                        .child(text(
                            "Moving scene — plays on your phones",
                            dt::font::CAPTION,
                            15.,
                            l.p.muted_foreground,
                        )),
                )
                .into_any_element(),
        ),
        Shown::Failed => None,
    };
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_none()
        .rounded(px(l.r.card))
        .overflow_hidden()
        .border_1()
        .border_color(c(l.p.border))
        .bg(c(ink.canvas))
        .when_some(ink.wallpaper, |el, tint| {
            el.child(div().absolute().inset_0().bg(c(tint)))
        })
        .children(over)
        .child(
            div()
                .id("scene-sample")
                .role(Role::Image)
                .aria_label(SharedString::from(match shown {
                    Shown::Live => "Preview: a moving scene, which plays on your phones",
                    _ => "Preview of the chat with this scene",
                }))
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .p(px(10.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(bubble("Look at this!", false))
                .child(bubble("Love it", true)),
        )
}

/// A bubble's widest in a sample `w` points wide.
fn relative_w(w: f32) -> Pixels {
    px(w * 0.75)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(x: u16, y: u16, zoom: u16) -> SceneFrame {
        SceneFrame {
            x,
            y,
            zoom,
            strength: 0,
        }
    }

    #[test]
    fn a_picture_fills_the_area_and_keeps_its_focus_in_view() {
        // A square picture in a tall area: scaled to the height, centred across.
        let [left, top, w, h] = place(90., 160., 100., 100., SceneFrame::default());
        assert!((w - 160.).abs() < 0.01 && (h - 160.).abs() < 0.01);
        assert!((left - -35.).abs() < 0.01 && top.abs() < 0.01);
        // Its focus far left: the picture's left edge stays at the area's.
        let [left, ..] = place(90., 160., 100., 100., frame(0, 500, 100));
        assert!(left.abs() < 0.01);
        // Far right: its right edge at the area's.
        let [left, _, w, _] = place(90., 160., 100., 100., frame(1000, 500, 100));
        assert!((left + w - 90.).abs() < 0.01);
        // Zoomed twice: twice as large, still covering.
        let [left, top, w, h] = place(90., 160., 100., 100., frame(500, 500, 200));
        assert!((w - 320.).abs() < 0.01 && (h - 320.).abs() < 0.01);
        assert!(left <= 0. && top <= 0. && left + w >= 90. && top + h >= 160.);
    }

    #[test]
    fn a_pack_picture_shows_at_its_default_strength() {
        assert!((strength(SceneFrame::default()) - 0.14).abs() < 0.001);
        assert!((strength(frame(500, 500, 100)) - 0.14).abs() < 0.001);
        let strong = SceneFrame {
            strength: 60,
            ..SceneFrame::default()
        };
        assert!((strength(strong) - 0.6).abs() < 0.001);
    }

    #[test]
    fn a_video_is_told_from_a_picture() {
        assert!(is_video(b"\0\0\0\x18ftypmp42"));
        assert!(!is_video(&[0xFF, 0xD8, 0xFF, 0xE0]));
    }
}
