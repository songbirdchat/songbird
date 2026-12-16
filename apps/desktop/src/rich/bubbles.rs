//! The bodies of messages that aren't plain text (MSG-29..39): photos and GIFs, albums,
//! videos, voice messages, files, stickers and view-once media; the cards (polls, events,
//! contacts, places) are in `cards.rs`. A body sits inside the conversation's bubble, which
//! draws the chrome (the plate, the time, the receipt).

use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, Div, FontWeight, ImageSource, ObjectFit, PathBuilder, Role, SharedString,
    Stateful, Window, canvas, div, img, point, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{MessageBody, MessageItem, StickerOrigin};

use super::store::{FileRef, Pic, Progress, Shown, redraw, store};
use crate::core::model::{attempt, model};
use crate::design::parts::Spoken as _;
use crate::design::time::length;
use crate::design::{Icon, Look, c, icon, icon_btn, look, ring, spinner, text};
use crate::shell::nav::hex;

/// A photo's or video's width in a bubble on a desktop (NSH: 280); a portrait one is 75% of it.
pub const MEDIA_W: f32 = 280.;
/// The corner of a surface inside a bubble (the bubble's 20 less its 4 inset).
pub const INNER_R: f32 = 16.;
/// Photos and videos tagged as one album group from two (D-0317, as the phones, Telegram and
/// iMessage do).
const ALBUM_GRID: u32 = 2;

/// The ink of `message`'s bubble: the words' colour on its plate.
pub fn ink(message: &MessageItem, l: Look) -> dt::Rgba {
    if message.mine {
        l.p.bubble_out_foreground
    } else {
        l.p.bubble_in_foreground
    }
}

/// What a body says when its file was deleted from this device to free space.
pub fn gone(words: &'static str, ink: dt::Rgba) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(icon(Icon::Trash, 14., ink.opacity(0.6)))
        .child(text(words, dt::font::SMALL, 18., ink.opacity(0.7)).italic())
        .into_any_element()
}

/// A pressable element with an id, a role, a name and a focus ring: a bubble's controls.
pub fn pressable(
    id: impl Into<SharedString>,
    role: Role,
    label: impl Into<SharedString>,
    l: Look,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    div()
        .id(id)
        .role(role)
        .aria_label(label.into())
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .focus_visible(move |s| s.shadow(ring(l)))
}

/// Whether the animations setting asks for less motion.
pub fn reduced(cx: &App) -> bool {
    !model(cx).read(cx).settings.animations
}

/// A message's body, `None` for text and deleted messages (the conversation draws those).
pub fn body(
    chat: [u8; 16],
    message: &MessageItem,
    around: &[MessageItem],
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let l = look(window, cx);
    let ink = ink(message, l);
    Some(match &message.body {
        // A text that is only a pack link draws as the pack's card, or as the link it is when
        // the pack can't be fetched (D-0333).
        MessageBody::Text {
            pack: Some(link), ..
        } => super::stickers::card::card(message, link, ink, l, cx)?,
        MessageBody::Text { text, pictures, .. } if !pictures.is_empty() => {
            with_pictures(message, text, pictures, ink, cx)
        }
        MessageBody::Text { .. } | MessageBody::Deleted => return None,
        MessageBody::Image { .. } | MessageBody::Video { .. }
            if message.album.is_some_and(|a| a.count >= ALBUM_GRID) =>
        {
            if hidden(message) {
                // Drawn in the grid of the album's first item.
                return Some(div().into_any_element());
            }
            album_grid(chat, message, around, l, cx)
        }
        MessageBody::Image {
            caption,
            width,
            height,
            gif,
            blurhash,
            ..
        } => {
            let photo = photo(chat, message, (*width, *height), *gif, blurhash, l, cx);
            with_caption(photo, caption, ink, l)
        }
        MessageBody::Video { caption, secs } => {
            with_caption(video(message, *secs, l, cx), caption, ink, l)
        }
        MessageBody::Voice {
            secs,
            played,
            waveform,
        } => super::voice::body(message, *secs, *played, waveform, l, cx),
        MessageBody::File { name, size, mime } => file_card(message, name, *size, mime, ink, l, cx),
        MessageBody::Sticker {
            emoji,
            art,
            description,
            pack,
        } => sticker(message, emoji, art, description, *pack, l, cx),
        MessageBody::ViewOnce { photo, opened } => view_once(message, *photo, *opened, ink, l, cx),
        MessageBody::Poll { .. }
        | MessageBody::Event { .. }
        | MessageBody::Contact { .. }
        | MessageBody::Location { .. } => super::cards::card(chat, message, ink, l, cx),
        MessageBody::LocationRequest {
            open_until_ms,
            replies,
        } => super::request::card(chat, message, *open_until_ms, replies, ink, l, cx),
    })
}

/// The messages `message` stands for: an album's items, in album order, when it is a grid
/// album's first; else itself.
pub fn members(message: &MessageItem, around: &[MessageItem]) -> Vec<MessageItem> {
    let Some(album) = message
        .album
        .filter(|a| a.count >= ALBUM_GRID && a.index == 0)
    else {
        return vec![message.clone()];
    };
    if !matches!(
        message.body,
        MessageBody::Image { .. } | MessageBody::Video { .. }
    ) {
        return vec![message.clone()];
    }
    let mut items: Vec<MessageItem> = around
        .iter()
        .filter(|m| {
            m.album.is_some_and(|a| a.id == album.id)
                && m.author == message.author
                && matches!(
                    m.body,
                    MessageBody::Image { .. } | MessageBody::Video { .. }
                )
        })
        .cloned()
        .collect();
    if !items.iter().any(|m| m.id == message.id) {
        items.push(message.clone());
    }
    items.sort_by_key(|m| m.album.map_or(0, |a| a.index));
    items.dedup_by_key(|m| m.id);
    items
}

/// Whether `message` is drawn inside another message's bubble (an album's later items are in
/// the grid of its first), so the conversation should leave its row out.
pub fn hidden(message: &MessageItem) -> bool {
    matches!(
        message.body,
        MessageBody::Image { .. } | MessageBody::Video { .. }
    ) && message
        .album
        .is_some_and(|a| a.count >= ALBUM_GRID && a.index != 0)
}

fn with_caption(media: AnyElement, caption: &str, ink: dt::Rgba, l: Look) -> AnyElement {
    if caption.trim().is_empty() {
        return media;
    }
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(media)
        .child(super::text::words(
            caption,
            dt::font::BODY_DESKTOP,
            20.,
            ink,
            l,
        ))
        .into_any_element()
}

/// A photo's or GIF's size in a bubble: 280 wide (a portrait one 210), its height by its
/// aspect, kept between 0.6 and 2.
pub fn media_size(width: u32, height: u32) -> (f32, f32) {
    #[allow(clippy::cast_precision_loss, reason = "a picture's aspect")]
    let aspect = if width > 0 && height > 0 {
        (width as f32 / height as f32).clamp(0.6, 2.)
    } else {
        4. / 3.
    };
    let w = if aspect < 1. { MEDIA_W * 0.75 } else { MEDIA_W };
    (w, (w / aspect).round())
}

/// A picture as GPUI draws it.
pub fn source(pic: &Pic) -> ImageSource {
    match pic {
        Pic::Still(image) => ImageSource::Render(Arc::clone(image)),
        Pic::Moving(image) => ImageSource::Image(Arc::clone(image)),
    }
}

/// A pill over a picture: Download, Retry, Resume.
pub fn pill(
    id: String,
    glyph: Icon,
    label: &'static str,
    spoken: &'static str,
    l: Look,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    pressable(id, Role::Button, spoken, l)
        .flex()
        .items_center()
        .gap_1()
        .px_3()
        .py(px(6.))
        .rounded_full()
        .bg(c(l.p.overlay))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            run(window, cx);
        })
        .child(icon(glyph, 16., l.p.call_foreground))
        .when(!label.is_empty(), |el| {
            el.child(
                text(label, dt::font::SMALL, 18., l.p.call_foreground)
                    .font_weight(FontWeight::SEMIBOLD),
            )
        })
        .into_any_element()
}

/// A ring that fills as a share of something is done, with the share in its middle when
/// there is room (GAP-24).
pub fn progress_ring(progress: Progress, size: f32, ink: dt::Rgba) -> AnyElement {
    let fraction = progress.fraction;
    let line = (size / 12.).max(2.5);
    let track = ink.opacity(0.3);
    let drawn = canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let r = f32::from(bounds.size.width.min(bounds.size.height)) / 2. - line / 2.;
            let centre = bounds.center();
            let at = |angle: f32| {
                point(
                    centre.x + px(r * angle.cos()),
                    centre.y + px(r * angle.sin()),
                )
            };
            let start = -std::f32::consts::FRAC_PI_2;
            let mut whole = PathBuilder::stroke(px(line));
            whole.move_to(at(start));
            let mut arc = PathBuilder::stroke(px(line));
            arc.move_to(at(start));
            // Forty-eight steps a turn make a smooth enough circle at these sizes.
            for i in 1..=48 {
                #[allow(clippy::cast_precision_loss, reason = "a step of a turn")]
                let t = i as f32 / 48.;
                whole.line_to(at(start + t * std::f32::consts::TAU));
                if t <= fraction {
                    arc.line_to(at(start + t * std::f32::consts::TAU));
                }
            }
            if let Ok(path) = whole.build() {
                window.paint_path(path, c(track));
            }
            if fraction >= 1. / 48.
                && let Ok(path) = arc.build()
            {
                window.paint_path(path, c(ink));
            }
        },
    )
    .absolute()
    .size_full();
    let label = if progress.paused {
        "Paused".to_owned()
    } else {
        format!("{}%", progress.percent())
    };
    div()
        .id("upload-ring")
        .role(Role::ProgressIndicator)
        .aria_label(SharedString::from(progress.spoken()))
        .relative()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(drawn)
        .when(size >= 40., |el| {
            el.child(text(label, 11., 14., ink).font_weight(FontWeight::SEMIBOLD))
        })
        .into_any_element()
}

/// What covers a picture that isn't here: its blurred stand-in, or a quiet plate.
fn stand_in(blurhash: &str, aspect: f32, l: Look, cx: &mut App) -> AnyElement {
    let blur = store(cx).update(cx, |s, _| s.blur(blurhash, aspect));
    match blur {
        Some(image) => img(ImageSource::Render(image))
            .size_full()
            .object_fit(ObjectFit::Fill)
            .into_any_element(),
        None => div().size_full().bg(c(l.p.muted)).into_any_element(),
    }
}

fn centred() -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
}

/// A photo or GIF (MSG-29): the picture at its aspect; its blurred stand-in with a spinner,
/// Download or Retry until it is here; the upload ring while it goes up. Pressing it opens the
/// viewer.
fn photo(
    chat: [u8; 16],
    message: &MessageItem,
    size: (u32, u32),
    gif: bool,
    blurhash: &str,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    if message.removed {
        return gone(
            "This photo was deleted from this device to free space.",
            ink(message, l),
        );
    }
    let (w, h) = media_size(size.0, size.1);
    let file = FileRef::of(message);
    let (shown, upload) = store(cx).update(cx, |s, cx| {
        (s.picture(message, 0, false, cx), s.upload(&message.id))
    });
    let hexed = hex(&message.id);
    let reduced = reduced(cx);
    let mut tile = div()
        .relative()
        .w(px(w))
        .h(px(h))
        .rounded(px(INNER_R))
        .overflow_hidden()
        .flex_none();
    tile = match &shown {
        Shown::Ready(pic) => tile.child(img(source(pic)).size_full().object_fit(ObjectFit::Cover)),
        _ => tile.child(stand_in(blurhash, w / h, l, cx)),
    };
    let over: Option<AnyElement> = if let Some(progress) = upload {
        Some(
            centred()
                .bg(c(l.p.overlay.opacity(0.5)))
                .flex_col()
                .gap_2()
                .child(progress_ring(progress, 48., l.p.call_foreground))
                .when(progress.paused, |el| {
                    el.child(pill(
                        format!("photo-resume-{hexed}"),
                        Icon::Upload,
                        "Resume",
                        "Resume sending",
                        l,
                        |_, cx| {
                            resume(cx);
                        },
                    ))
                })
                .into_any_element(),
        )
    } else {
        match shown {
            Shown::Ready(_) => None,
            Shown::Loading => Some(centred().child(spinner(28., l, reduced)).into_any_element()),
            Shown::Waiting => Some(
                centred()
                    .child(pill(
                        format!("photo-download-{hexed}"),
                        Icon::Download,
                        "Download",
                        "Download photo",
                        l,
                        move |_, cx| {
                            fetch(file, cx);
                        },
                    ))
                    .into_any_element(),
            ),
            Shown::Failed => Some(
                centred()
                    .child(pill(
                        format!("photo-retry-{hexed}"),
                        Icon::Refresh,
                        "Retry",
                        "Couldn't download the photo. Retry",
                        l,
                        move |_, cx| retry(file, cx),
                    ))
                    .into_any_element(),
            ),
        }
    };
    let hd = size.0.max(size.1) > 1600;
    let badge = if gif {
        Some("GIF")
    } else if hd {
        Some("HD")
    } else {
        None
    };
    let spoken = match (gif, hd) {
        (true, _) => "GIF, opens it",
        (false, true) => "HD photo, opens it",
        _ => "Photo, opens it",
    };
    let message = message.clone();
    pressable(format!("photo-{hexed}"), Role::Button, spoken, l)
        .rounded(px(INNER_R))
        .on_click(move |_, window, cx| open_media(chat, &message, window, cx))
        .child(tile.children(over).children(badge.map(|b| {
            div()
                .absolute()
                .left(px(8.))
                .bottom(px(8.))
                .px(px(6.))
                .py(px(1.))
                .rounded_full()
                .bg(c(l.p.overlay))
                .child(text(b, 11., 14., l.p.call_foreground).font_weight(FontWeight::BOLD))
        })))
        .into_any_element()
}

/// Downloads a picture that isn't here (Download).
fn fetch(file: FileRef, cx: &mut App) {
    store(cx).update(cx, |s, cx| s.fetch(file, false, cx));
}

/// Forgets a failed download and tries again (Retry).
fn retry(file: FileRef, cx: &mut App) {
    store(cx).update(cx, |s, cx| {
        s.forget(file, cx);
        s.fetch(file, false, cx);
    });
}

/// Starts every paused upload again.
pub fn resume(cx: &mut App) {
    attempt(cx, "Couldn't resume sending", |core| async move {
        core.resume_uploads().await
    });
}

/// An album (MSG-31, D-0317): two side by side, three as one wide over two, four or more as two
/// rows of two, the fourth saying how many more; a place still on its way waits with a spinner.
/// Each item stays its own message.
fn album_grid(
    chat: [u8; 16],
    first: &MessageItem,
    around: &[MessageItem],
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let Some(album) = first.album else {
        return div().into_any_element();
    };
    let store = store(cx);
    let items = members(first, around);
    let total = album
        .count
        .max(u32::try_from(items.len()).unwrap_or(u32::MAX));
    let shown = total.min(4);
    let more = total - shown;
    let half = (MEDIA_W - 2.) / 2.;
    let reduced = reduced(cx);
    let mut cells: Vec<AnyElement> = Vec::new();
    for place in 0..shown {
        let item = items
            .iter()
            .find(|m| m.album.is_some_and(|a| a.index == place))
            .cloned();
        let covered = place == 3 && more > 0;
        let (w, h) = album_cell(shown, place, half);
        let cell = match item {
            Some(item) => {
                let video = matches!(item.body, MessageBody::Video { .. });
                let picture = square(&item, w, h, l, cx);
                let spoken = if covered {
                    format!("{} more, opens them", more + 1)
                } else if video {
                    format!("Video {} of {total}", place + 1)
                } else {
                    format!("Photo {} of {total}", place + 1)
                };
                let upload = store.read(cx).upload(&item.id);
                let open = item.clone();
                pressable(
                    format!("album-{}-{place}", hex(&album.id)),
                    Role::Button,
                    spoken,
                    l,
                )
                .relative()
                .w(px(w))
                .h(px(h))
                .overflow_hidden()
                .on_click(move |_, window, cx| open_media(chat, &open, window, cx))
                .child(picture)
                .when(video && !covered, |el| {
                    el.child(centred().child(play_disc(36., l)))
                })
                .when_some(upload.filter(|_| !covered), |el, progress| {
                    el.child(
                        centred()
                            .bg(c(l.p.overlay.opacity(0.5)))
                            .child(progress_ring(progress, 40., l.p.call_foreground)),
                    )
                })
                .when(covered, |el| {
                    el.child(
                        centred().bg(c(l.p.overlay)).child(
                            text(
                                format!("+{more}"),
                                dt::font::HEADING,
                                26.,
                                l.p.call_foreground,
                            )
                            .font_weight(FontWeight::SEMIBOLD),
                        ),
                    )
                })
                .into_any_element()
            }
            None => div()
                .id(("album-waiting", place as usize))
                .role(Role::ProgressIndicator)
                .aria_label("Still arriving")
                .w(px(w))
                .h(px(h))
                .bg(c(l.p.muted))
                .flex()
                .items_center()
                .justify_center()
                .child(spinner(22., l, reduced))
                .into_any_element(),
        };
        cells.push(cell);
    }
    let caption = items.iter().find_map(|m| match &m.body {
        MessageBody::Image { caption, .. } | MessageBody::Video { caption, .. }
            if !caption.trim().is_empty() =>
        {
            Some(caption.clone())
        }
        _ => None,
    });
    let grid = div()
        .id(SharedString::from(format!("album-{}", hex(&album.id))))
        .role(Role::Group)
        .aria_label(SharedString::from(format!("Album, {total} items")))
        .w(px(MEDIA_W))
        .flex()
        .flex_wrap()
        .gap(px(2.))
        .rounded(px(INNER_R))
        .overflow_hidden()
        .children(cells)
        .into_any_element();
    match caption {
        Some(caption) => with_caption(grid, &caption, ink(first, l), l),
        None => grid,
    }
}

/// A cell's width and height in an album of `shown` places (at most four), `half` being half
/// the album's width less the gap: two are 4:5 side by side, three are one 1.6:1 over two
/// squares, four are two rows of squares (D-0317).
fn album_cell(shown: u32, place: u32, half: f32) -> (f32, f32) {
    match (shown, place) {
        (2, _) => (half, half / 0.8),
        (3, 0) => (MEDIA_W, MEDIA_W / 1.6),
        _ => (half, half),
    }
}

/// A round dark disc with a play glyph, over a video.
fn play_disc(size: f32, l: Look) -> AnyElement {
    div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(c(l.p.overlay))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(Icon::Play, size * 0.45, l.p.call_foreground))
        .into_any_element()
}

/// A message's picture filling a `w` by `h` box (albums, tiles), cropped to it; a video is a
/// dark box (no poster: see [`video`]).
fn square(message: &MessageItem, w: f32, h: f32, l: Look, cx: &mut App) -> AnyElement {
    let MessageBody::Image { blurhash, .. } = &message.body else {
        return div()
            .w(px(w))
            .h(px(h))
            .bg(c(l.p.call_bg))
            .into_any_element();
    };
    let shown = store(cx).update(cx, |s, cx| s.picture(message, 0, false, cx));
    if let Shown::Ready(pic) = &shown {
        return img(source(pic))
            .w(px(w))
            .h(px(h))
            .object_fit(ObjectFit::Cover)
            .into_any_element();
    }
    let file = FileRef::of(message);
    let over: AnyElement = match shown {
        Shown::Loading => spinner(20., l, reduced(cx)),
        _ => pill(
            format!("square-download-{}", hex(&message.id)),
            Icon::Download,
            "",
            "Download photo",
            l,
            move |_, cx| {
                retry(file, cx);
            },
        ),
    };
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .child(stand_in(blurhash, w / h, l, cx))
        .child(centred().child(over))
        .into_any_element()
}

/// A video (MSG-30, GAP-11): a dark 16:10 tile with a play disc and its length; pressing it
/// plays it in the system's player. No poster: GPUI has no video decoder, and the system's
/// player is what decodes video from other people here.
fn video(message: &MessageItem, secs: u32, l: Look, cx: &mut App) -> AnyElement {
    if message.removed {
        return gone(
            "This video was deleted from this device to free space.",
            ink(message, l),
        );
    }
    let w = MEDIA_W;
    let h = (w * 10. / 16.).round();
    let file = FileRef::of(message);
    let (upload, fetching) = {
        let s = store(cx);
        let s = s.read(cx);
        (s.upload(&message.id), s.fetching.contains(&file))
    };
    let reduced = reduced(cx);
    let clock = length(u64::from(secs));
    let hexed = hex(&message.id);
    let middle: AnyElement = if let Some(progress) = upload {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(progress_ring(progress, 48., l.p.call_foreground))
            .when(progress.paused, |el| {
                el.child(pill(
                    format!("video-resume-{hexed}"),
                    Icon::Upload,
                    "Resume",
                    "Resume sending",
                    l,
                    |_, cx| {
                        resume(cx);
                    },
                ))
            })
            .into_any_element()
    } else if fetching {
        spinner(28., l, reduced)
    } else {
        play_disc(56., l)
    };
    let spoken = if message.downloaded {
        format!("Video, {clock}, plays it")
    } else {
        format!("Video, {clock}, downloads and plays it")
    };
    let open = message.clone();
    pressable(format!("video-{hexed}"), Role::Button, spoken, l)
        .relative()
        .w(px(w))
        .h(px(h))
        .rounded(px(INNER_R))
        .overflow_hidden()
        .bg(c(l.p.call_bg))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, _, cx| super::files::open_with_system(&open, 0, cx))
        .child(middle)
        .child(
            div()
                .absolute()
                .left(px(8.))
                .bottom(px(8.))
                .px(px(6.))
                .py(px(1.))
                .rounded_full()
                .bg(c(l.p.overlay))
                .child(
                    text(clock, 12., 16., l.p.call_foreground).font_weight(FontWeight::SEMIBOLD),
                ),
        )
        .into_any_element()
}

/// A file (MSG-33): its glyph, name and "kind · size"; pressing it opens it with the system's
/// app for it (never one that could run a program), Save keeps it where the person chooses.
/// One being sent shows its upload instead.
fn file_card(
    message: &MessageItem,
    name: &str,
    size: u64,
    mime: &str,
    ink: dt::Rgba,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let file = FileRef::of(message);
    let (upload, fetching) = {
        let s = store(cx);
        let s = s.read(cx);
        (s.upload(&message.id), s.fetching.contains(&file))
    };
    let reduced = reduced(cx);
    let kind = super::files::kind(mime, name);
    let under = if message.removed {
        "Deleted to free space".to_owned()
    } else if let Some(progress) = upload {
        if progress.paused {
            format!("Paused · {}", super::files::size_label(size))
        } else {
            format!("Sending, {}%", progress.percent())
        }
    } else {
        format!("{kind} · {}", super::files::size_label(size))
    };
    let glyph: AnyElement = match upload {
        Some(progress) => progress_ring(progress, 30., ink),
        None if fetching => spinner(20., l, reduced),
        None => icon(Icon::File, 20., ink).into_any_element(),
    };
    let hexed = hex(&message.id);
    let open = message.clone();
    let main = pressable(
        format!("file-{hexed}"),
        Role::Button,
        format!("File {name}, {under}, opens it"),
        l,
    )
    .flex_1()
    .min_w_0()
    .flex()
    .items_center()
    .gap(px(10.))
    .rounded(px(10.))
    .when(!message.removed, |el| {
        el.on_click(move |_, _, cx| super::files::open_with_system(&open, 0, cx))
    })
    .child(
        div()
            .size(px(44.))
            .flex_none()
            .rounded(px(10.))
            .bg(c(ink.opacity(0.1)))
            .flex()
            .items_center()
            .justify_center()
            .child(glyph),
    )
    .child(
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                text(name.to_owned(), dt::font::SMALL, 18., ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(2),
            )
            .child(text(under, dt::font::CAPTION, 16., ink.opacity(0.7))),
    );
    let save = message.clone();
    let trailing: Option<AnyElement> = match upload {
        Some(p) if p.paused => Some(
            icon_btn(
                SharedString::from(format!("file-resume-{hexed}")),
                Icon::Upload,
                "Resume sending",
            )
            .ink(ink)
            .on_click(|_, _, cx| resume(cx))
            .into_any_element(),
        ),
        None if !message.removed => Some(
            icon_btn(
                SharedString::from(format!("file-save-{hexed}")),
                Icon::Download,
                format!("Save {name}"),
            )
            .ink(ink)
            .on_click(move |_, window, cx| super::files::save_as(&save, 0, window, cx))
            .into_any_element(),
        ),
        _ => None,
    };
    div()
        .w(px(MEDIA_W - 24.))
        .flex()
        .items_center()
        .gap_2()
        .child(main)
        .children(trailing)
        .into_any_element()
}

/// Pressing a sticker in a chat (D-0333): one that still names its pack (sent by an older
/// app) opens the pack's sheet; one of no pack shows large, with Add to Favorites; a built-in
/// one is an emoji, and does nothing.
pub fn open_sticker(message: &MessageItem, window: &mut Window, cx: &mut App) {
    let MessageBody::Sticker { pack, .. } = &message.body else {
        return;
    };
    if super::stickers::origin_of(*pack) == StickerOrigin::Builtin {
        return;
    }
    let held = message.clone();
    let (author, id) = (message.author, message.id);
    let handle = window.window_handle();
    crate::core::model::send(
        cx,
        move |core| async move { core.message_sticker(author, id).await },
        move |sticker, cx| {
            let _closed = handle.update(cx, |_, window, cx| match sticker {
                Ok(s) if s.origin == StickerOrigin::Pack => {
                    super::open_pack_of_message(author, id, window, cx);
                }
                Ok(s) if s.origin == StickerOrigin::Builtin => {}
                _ => super::stickers::sheet::open_single(held, window, cx),
            });
        },
    );
}

/// A sticker (MSG-38, D-0334): its artwork, still or animated, or its emoji drawn large. A
/// sound sticker wears a speaker and plays its sound on a click, never by itself; an
/// animation plays again on a hover or click; a still, silent one with artwork opens on a
/// press ([`open_sticker`]).
fn sticker(
    message: &MessageItem,
    emoji: &str,
    art: &str,
    description: &str,
    pack: [u8; 16],
    l: Look,
    cx: &mut App,
) -> AnyElement {
    use super::stickers::art::{self, Voice};
    use super::stickers::hear::{self, Heard};

    let hexed = hex(&message.id);
    let (author, id) = (message.author, message.id);
    // A picture's sound is the message's second file; an older app sent the sound alone.
    let older_sound = art.starts_with("audio/");
    let voice = if older_sound || (art.starts_with("image/") && message.files > 1) {
        Voice::Sound
    } else {
        Voice::Silent
    };
    // A sticker made on a phone has no emoji, only what it shows (D-0323).
    let mut spoken = if description.is_empty() {
        format!("Sticker {emoji}")
    } else {
        format!("Sticker: {description}")
    };
    if voice == Voice::Sound {
        spoken.push_str(", plays a sound");
    }
    let drawn = if art.starts_with("image/") {
        super::stickers::shelf::shelf(cx).update(cx, |s, cx| s.message_art(author, id, cx))
    } else {
        None
    };
    let animated = drawn.as_ref().is_some_and(|d| d.animated());
    let side = if art.starts_with("image/") {
        140.
    } else {
        120.
    };
    let picture = div().size(px(side)).child(art::sticker(
        drawn.into(),
        emoji,
        side,
        voice,
        l.p.foreground,
        cx,
    ));
    let opens = voice == Voice::Silent
        && !animated
        && art.starts_with("image/")
        && super::stickers::origin_of(pack) != StickerOrigin::Builtin;
    let pressed = message.clone();
    div()
        .id(SharedString::from(format!("sticker-{hexed}")))
        .role(if opens || voice == Voice::Sound {
            Role::Button
        } else {
            Role::Image
        })
        .aria_label(SharedString::from(spoken))
        .when(voice == Voice::Sound, |el| {
            el.cursor_pointer().on_click(move |_, _, cx| {
                cx.stop_propagation();
                let heard = if older_sound {
                    Heard::OlderMessage { author, id }
                } else {
                    Heard::Message { author, id }
                };
                hear::play(heard, cx);
            })
        })
        .when(opens, |el| {
            el.cursor_pointer().on_click(move |_, window, cx| {
                cx.stop_propagation();
                open_sticker(&pressed, window, cx);
            })
        })
        .size(px(side))
        .flex()
        .items_center()
        .justify_center()
        .child(picture)
        .into_any_element()
}

/// A text with pictures inside it (D-0323): its words and pictures flow in one wrapping row,
/// each picture a line high where its description stands, the description until it arrives;
/// read aloud as the words.
fn with_pictures(
    message: &MessageItem,
    words: &str,
    pictures: &[songbird_session::InlinePicture],
    ink: dt::Rgba,
    cx: &mut App,
) -> AnyElement {
    let size = dt::font::BODY_DESKTOP;
    let mut row = div()
        .id(SharedString::from(format!("pictures-{}", hex(&message.id))))
        .role(Role::Group)
        .aria_label(SharedString::from(words.to_owned()))
        .flex()
        .flex_wrap()
        .items_center()
        .max_w(px(420.))
        .gap_y(px(2.));
    let push_words = |row: Stateful<Div>, s: &str| -> Stateful<Div> {
        let mut row = row;
        // Each word its own piece, so the row wraps between words; a space keeps its width.
        for (i, word) in s.split(' ').enumerate() {
            let piece = if i == 0 {
                word.to_owned()
            } else {
                format!("\u{a0}{word}")
            };
            if !piece.is_empty() {
                row = row.child(text(piece, size, 20., ink));
            }
        }
        row
    };
    let mut at = 0usize;
    for p in pictures {
        let (Ok(start), Ok(end)) = (
            usize::try_from(p.start),
            usize::try_from(p.start.saturating_add(p.len)),
        ) else {
            continue;
        };
        let (Some(before), Some(description)) = (words.get(at..start), words.get(start..end))
        else {
            continue;
        };
        row = push_words(row, before);
        let shown = store(cx).update(cx, |s, cx| {
            s.fetch(
                FileRef {
                    author: message.author,
                    id: message.id,
                    idx: p.file,
                },
                false,
                cx,
            );
            s.picture(message, p.file, false, cx)
        });
        row = match shown {
            Shown::Ready(pic) => row.child(
                img(source(&pic))
                    .size(px(size * 1.3))
                    .object_fit(ObjectFit::Contain),
            ),
            _ => push_words(row, description),
        };
        at = end;
    }
    row = push_words(row, words.get(at..).unwrap_or_default());
    row.into_any_element()
}

/// A photo or video seen once (MSG-39): a "1" badge; "Open to view", "Sent" or "Opened".
fn view_once(
    message: &MessageItem,
    photo: bool,
    opened: bool,
    ink: dt::Rgba,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let what = if photo { "Photo" } else { "Video" };
    let state = if message.mine {
        "Sent"
    } else if opened {
        "Opened"
    } else {
        "Open to view"
    };
    let can_open = !message.mine && !opened;
    let fetching = store(cx).read(cx).fetching.contains(&FileRef::of(message));
    let mark = if can_open {
        l.p.primary
    } else {
        ink.opacity(0.5)
    };
    let badge: AnyElement = if fetching {
        spinner(22., l, reduced(cx))
    } else {
        div()
            .size(px(28.))
            .flex_none()
            .rounded_full()
            .border_2()
            .border_color(c(mark))
            .flex()
            .items_center()
            .justify_center()
            .child(text("1", 13., 16., mark).font_weight(FontWeight::BOLD))
            .into_any_element()
    };
    let content = div().flex().items_center().gap(px(10.)).child(badge).child(
        div()
            .flex()
            .flex_col()
            .child(text(what, dt::font::BODY_DESKTOP, 20., ink).font_weight(FontWeight::SEMIBOLD))
            .child(text(state, dt::font::CAPTION, 16., ink.opacity(0.7))),
    );
    let spoken = format!(
        "View once {}, {}",
        what.to_lowercase(),
        state.to_lowercase()
    );
    let id = format!("view-once-{}", hex(&message.id));
    if !can_open {
        return div()
            .id(SharedString::from(id))
            .spoken(SharedString::from(spoken))
            .child(content)
            .into_any_element();
    }
    let open = message.clone();
    pressable(id, Role::Button, spoken, l)
        .rounded(px(10.))
        .on_click(move |_, window, cx| super::viewer::view_once(&open, window, cx))
        .child(content)
        .into_any_element()
}

/// A message's picture, video or file as a square tile `side` points across, for grids of
/// shared media. It is drawn only: whoever holds it makes it pressable.
pub fn tile(
    _chat: [u8; 16],
    message: &MessageItem,
    side: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let l = look(window, cx);
    let plate = div()
        .size(px(side))
        .rounded(px(l.r.small))
        .overflow_hidden()
        .flex_none();
    let glyph_size = (side / 3.).clamp(16., 32.);
    match &message.body {
        MessageBody::Image { .. } if !message.removed => plate
            .child(square(message, side, side, l, cx))
            .into_any_element(),
        MessageBody::Video { secs, .. } if !message.removed => plate
            .relative()
            .bg(c(l.p.call_bg))
            .flex()
            .items_center()
            .justify_center()
            .child(play_disc((side / 3.).clamp(20., 44.), l))
            .child(
                div().absolute().left(px(4.)).bottom(px(4.)).child(
                    text(length(u64::from(*secs)), 11., 14., l.p.call_foreground)
                        .font_weight(FontWeight::SEMIBOLD),
                ),
            )
            .into_any_element(),
        MessageBody::File { name, .. } => plate
            .bg(c(l.p.muted))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .p_1()
            .child(icon(Icon::File, glyph_size, l.p.muted_foreground))
            .when(side >= 72., |el| {
                el.child(
                    text(name.clone(), 11., 14., l.p.muted_foreground)
                        .truncate()
                        .max_w(px(side - 8.)),
                )
            })
            .into_any_element(),
        _ => plate
            .bg(c(l.p.muted))
            .flex()
            .items_center()
            .justify_center()
            .child(icon(Icon::Image, glyph_size, l.p.muted_foreground))
            .into_any_element(),
    }
}

/// Opens a message's picture in the viewer, a video in the system's player, a file with the
/// system's app for it, and a place on its map.
pub fn open_media(chat: [u8; 16], message: &MessageItem, window: &mut Window, cx: &mut App) {
    match &message.body {
        MessageBody::Image { .. } => super::viewer::open(chat, message, window, cx),
        MessageBody::Video { .. } | MessageBody::File { .. } | MessageBody::Voice { .. } => {
            super::files::open_with_system(message, 0, cx);
        }
        MessageBody::Location {
            lat,
            lon,
            live: Some(live),
            ..
        } => {
            let place = super::map::Geo {
                lat: *lat,
                lon: *lon,
            };
            if super::live::running(live, crate::design::time::now_ms()) {
                super::live::open(chat, Some(message.author), window, cx);
            } else {
                super::map::open_place(
                    "Live location ended",
                    place,
                    Some(message.author),
                    window,
                    cx,
                );
            }
        }
        MessageBody::Location {
            label, lat, lon, ..
        } => {
            super::map::open_place(
                label,
                super::map::Geo {
                    lat: *lat,
                    lon: *lon,
                },
                Some(message.author),
                window,
                cx,
            );
        }
        MessageBody::ViewOnce { opened: false, .. } if !message.mine => {
            super::viewer::view_once(message, window, cx)
        }
        _ => {}
    }
    redraw(cx);
}
