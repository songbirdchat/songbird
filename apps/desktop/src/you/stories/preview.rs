//! The small picture of a story above an answer to it. The core keeps the picture with the
//! story, so nothing is asked of anyone, and it goes when the story does.
use super::{Item, PostKey, photo, studio};
use crate::core::model::send;
use crate::design::{Icon, icon};
use crate::rich::video_editor::Motion;
use gpui_kit::{AnyElement, App, Global, RenderImage, prelude::*};
use songbird_session::{Core, stories::Preview};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

const WIDTH: f32 = 60.;
/// The longer side of a kept picture.
const SIDE: u32 = 320;
const MOST_BYTES: usize = 64 * 1024;
/// How many previews stay ready at once.
const MOST_READY: usize = 64;
/// How long after a failed read the next one waits.
const RETRY: Duration = Duration::from_secs(5);

enum Slot {
    Loading,
    Ready(Item, Option<Arc<RenderImage>>),
    /// Nothing to show, since then.
    Gone(Instant),
}

#[derive(Default)]
struct Cache(HashMap<PostKey, Slot>);

impl Global for Cache {}

/// A photo, or a clip's first frame, as a small JPEG. Sound has none. Called off-thread.
fn small(media: &[u8], mime: &str) -> Option<Vec<u8>> {
    let poster;
    let source = match mime {
        "image/jpeg" => media,
        "video/mp4" => {
            poster = Motion::poster(media)?;
            &poster
        }
        _ => return None,
    };
    let image = photo::decode(source)?.thumbnail(SIDE, SIDE).into_rgb8();
    [75, 50, 25, 10].into_iter().find_map(|quality| {
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
            .encode_image(&image)
            .ok()?;
        (out.len() <= MOST_BYTES).then_some(out)
    })
}

/// Keeps a picture of a photo or clip on screen, once.
pub(super) async fn keep(core: &Core, (author, id): PostKey, mime: String, media: Vec<u8>) {
    if !matches!(core.story_preview(author, id).await, Ok(Some(p)) if p.picture.is_empty()) {
        return;
    }
    let jpeg = tokio::task::spawn_blocking(move || small(&media, &mime)).await;
    if let Ok(Some(jpeg)) = jpeg {
        // Without it the answer shows the story's colors.
        let _kept = core.keep_story_picture(author, id, jpeg).await;
    }
}

fn load(key: PostKey, cx: &mut App) {
    let (author, id) = key;
    send(
        cx,
        move |core| async move {
            let found = core.story_preview(author, id).await.ok()??;
            let Preview {
                frame,
                mut picture,
                media,
            } = found;
            let item = Item::from(frame);
            if picture.is_empty() && !media.is_empty() {
                let mime = item.mime.clone();
                let made = tokio::task::spawn_blocking(move || small(&media, &mime)).await;
                if let Ok(Some(jpeg)) = made {
                    let _kept = core.keep_story_picture(author, id, jpeg.clone()).await;
                    picture = jpeg;
                }
            }
            let shown = tokio::task::spawn_blocking(move || photo::texture(&picture)).await;
            Some((item, shown.ok().flatten()))
        },
        move |found, cx| {
            let slot = found.map_or_else(
                || Slot::Gone(Instant::now()),
                |(item, picture)| Slot::Ready(item, picture),
            );
            cx.default_global::<Cache>().0.insert(key, slot);
            cx.refresh_windows();
        },
    );
}

/// Reads the shown previews again: a story ended, or one was opened and has a picture now.
pub(crate) fn refresh(cx: &mut App) {
    let slots = &mut cx.default_global::<Cache>().0;
    slots.retain(|_, slot| !matches!(slot, Slot::Gone(_)));
    let again: Vec<_> = slots
        .iter()
        .filter(|(_, slot)| matches!(slot, Slot::Ready(..)))
        .map(|(key, _)| *key)
        .collect();
    for key in again {
        load(key, cx);
    }
}

/// The story `key`, small, or `None` once there is nothing to show. The first ask reads it.
pub(crate) fn thumbnail(key: PostKey, cx: &mut App) -> Option<AnyElement> {
    let slots = &mut cx.default_global::<Cache>().0;
    let (item, picture) = match slots.get(&key) {
        Some(Slot::Ready(item, picture)) => (Some(item), picture.clone()),
        Some(Slot::Loading) => (None, None),
        Some(Slot::Gone(at)) if at.elapsed() < RETRY => return None,
        _ => {
            if slots.len() >= MOST_READY {
                slots.clear();
            }
            slots.insert(key, Slot::Loading);
            load(key, cx);
            (None, None)
        }
    };
    Some(draw(item, picture))
}

fn draw(item: Option<&Item>, picture: Option<Arc<RenderImage>>) -> AnyElement {
    let white = songbird_design_tokens::Rgba(0xffff_ffff);
    let glyph = item.and_then(|f| match f.mime.as_str() {
        "video/mp4" => Some(Icon::Play),
        "image/jpeg" if picture.is_none() => Some(Icon::Image),
        mime if mime.starts_with("audio/") && f.text.is_empty() => Some(Icon::Mic),
        _ => None,
    });
    let palette = item.map(|f| f.palette);
    let words = item.filter(|f| picture.is_none() && glyph.is_none() && !f.text.is_empty());
    studio::small(WIDTH, palette, picture)
        .children(words.map(|f| studio::small_words(&f.text, f.font)))
        .children(glyph.map(|g| {
            gpui_kit::div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(g, 18., white))
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_picture_is_small_and_sound_has_none() {
        // Noise compresses worst.
        let mut seed = 7_u32;
        let noise = image::RgbImage::from_fn(900, 1600, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgb([(seed >> 8) as u8, (seed >> 16) as u8, (seed >> 24) as u8])
        });
        let mut media = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut media, 95)
            .encode_image(&noise)
            .unwrap();
        let jpeg = small(&media, "image/jpeg").unwrap();
        assert!(jpeg.len() <= MOST_BYTES);
        let picture = photo::decode(&jpeg).unwrap();
        assert_eq!((picture.width(), picture.height()), (180, SIDE));
        assert!(small(&media, "audio/mp4").is_none());
        assert!(small(b"not a photo", "image/jpeg").is_none());
        let clip = include_bytes!("../../chat/fixtures/live-20s.mp4");
        if let Some(jpeg) = small(clip, "video/mp4") {
            assert!(jpeg.len() <= MOST_BYTES);
        }
    }
}
