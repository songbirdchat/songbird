//! A chat's scene behind its messages (MSG-13, D-0331): the scene pack's first artwork, filling
//! the conversation, faint enough that the messages over it stay readable.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, Global, ImageSource, ObjectFit, RenderImage, div, img, prelude::*,
};
use songbird_session::PackKind;

use super::motion;
use crate::core::model::send;

/// How faint a chat draws its scene (the phones' 0.14).
pub const OPACITY: f32 = 0.14;

/// The scenes drawn so far, by pack (`None` while fetching, or for one that can't be drawn).
#[derive(Default)]
struct Scenes(HashMap<[u8; 16], Option<Arc<RenderImage>>>);

impl Global for Scenes {}

/// The scene of pack `pack`, filling what it is put in, once its artwork is ready.
pub fn backdrop(pack: [u8; 16], cx: &mut App) -> Option<AnyElement> {
    if !cx.has_global::<Scenes>() {
        cx.set_global(Scenes::default());
    }
    if let Some(art) = cx.global::<Scenes>().0.get(&pack) {
        return art.clone().map(|art| {
            div()
                .absolute()
                .inset_0()
                .child(
                    img(ImageSource::Render(art))
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .opacity(OPACITY),
                )
                .into_any_element()
        });
    }
    cx.global_mut::<Scenes>().0.insert(pack, None);
    send(
        cx,
        move |core| async move {
            let packs = core.packs().await.ok()?;
            let first = packs
                .into_iter()
                .find(|p| p.id == pack && p.kind == PackKind::Scene)?
                .items
                .into_iter()
                .next()?;
            let bytes = core.pack_item(pack, first.object).await.ok()?;
            tokio::task::spawn_blocking(move || motion::decode_scene(&bytes))
                .await
                .ok()
                .flatten()
        },
        move |art, cx| {
            cx.global_mut::<Scenes>().0.insert(pack, art);
            cx.refresh_windows();
        },
    );
    None
}
