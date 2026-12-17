//! The chat scene maker and the emoticon maker (D-0347), beside the sticker maker on the same
//! page: the pack's kind decides what is added and how one item is edited.
//!
//! - **A chat scene**: 1 to 10 photos (file dialog, drop, paste), each made upright and
//!   screen-sized by the core. The chosen one shows in a portrait preview behind sample
//!   bubbles, at the faintness a chat draws it; it gets a description. Once shared, **Use in a
//!   chat** sets it as a chat's scene.
//! - **Emoticons**: pictures, many at once, each named from its file (`party_parrot.png` is
//!   `:party_parrot:`). The chosen one's names are chips; a name taken or not a name shows in
//!   the core's words; the preview puts it in a line of text at text size.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{
    AnyElement, Context, FontWeight, ImageSource, ObjectFit, RenderImage, Role, SharedString,
    Window, div, img, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{DraftInfo, DraftSticker, PackKind};

use super::{DraftPage, said};
use crate::core::model::run;
use crate::design::overlay::{self, item};
use crate::design::{Icon, Look, button, c, field, footnote, icon_btn, labelled_field, text};

/// How faint a chat draws its scene (the phones' 0.14).
pub const SCENE_OPACITY: f32 = 0.14;
/// The scene preview, a phone's screen.
const PREVIEW_W: f32 = 180.;
const PREVIEW_H: f32 = 320.;
/// The longest emoticon name, and the most names one has.
const MAX_NAME: usize = 30;
const MAX_NAMES: usize = 8;

/// The most items a pack of `kind` holds.
pub const fn room(kind: PackKind) -> usize {
    match kind {
        PackKind::Scene => 10,
        PackKind::Emoticons => 150,
        PackKind::Stickers | PackKind::Sounds => super::MAX_STICKERS,
    }
}

/// What one item of `kind` is called, and many.
pub const fn words(kind: PackKind) -> (&'static str, &'static str) {
    match kind {
        PackKind::Scene => ("background", "Backgrounds"),
        PackKind::Emoticons => ("emoticon", "Emoticons"),
        PackKind::Stickers | PackKind::Sounds => ("sticker", "Stickers"),
    }
}

/// An emoticon's name from its file's: `Party Parrot.png` is `party_parrot`.
#[must_use]
pub fn name_from(file: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let mut out = String::new();
    for ch in stem.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '+') {
            out.push(ch);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let mut out: String = out.trim_matches('_').chars().take(MAX_NAME).collect();
    while out.chars().count() < 2 {
        out = format!("emoticon{out}");
    }
    out
}

impl DraftPage {
    pub(super) fn kind(&self, cx: &mut Context<Self>) -> PackKind {
        self.info(cx).map_or(PackKind::Stickers, |i| i.kind)
    }

    /// Writes the chosen item's words, as its kind keeps them.
    pub(super) fn update_kind_item(
        &mut self,
        item: &DraftSticker,
        kind: PackKind,
        cx: &mut Context<Self>,
    ) {
        let draft = self.id;
        let id = item.id;
        let description = self.description.read(cx).value().to_string();
        let names = item.shortcodes.clone();
        run(
            cx,
            move |core| async move {
                match kind {
                    PackKind::Scene => core.update_draft_scene(draft, id, description).await,
                    _ => {
                        core.update_draft_emoticon(draft, id, names, description)
                            .await
                    }
                }
            },
            |this: &mut Self, done, cx| {
                this.item_problem = done.err().map(|e| said(&e));
                cx.notify();
            },
        );
    }

    /// A name typed for the chosen emoticon, kept on Enter.
    pub(super) fn name_entered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.name_field.read(cx).value().to_string();
        let Some(item) = self.sticker(cx) else {
            return;
        };
        let mut names = item.shortcodes.clone();
        for raw in typed.split([',', ' ']).filter(|r| !r.trim().is_empty()) {
            let name = format!(":{}:", raw.trim().trim_matches(':').to_lowercase());
            if !names.contains(&name) {
                names.push(name);
            }
        }
        if names.len() > MAX_NAMES {
            self.item_problem = Some(format!("An emoticon has at most {MAX_NAMES} names.").into());
            cx.notify();
            return;
        }
        self.name_field
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.set_names(&item, names, cx);
    }

    pub(super) fn drop_name(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(item) = self.sticker(cx) else {
            return;
        };
        if item.shortcodes.len() <= 1 {
            self.item_problem = Some("An emoticon needs a name.".into());
            cx.notify();
            return;
        }
        let mut names = item.shortcodes.clone();
        names.remove(at);
        self.set_names(&item, names, cx);
    }

    fn set_names(&mut self, item: &DraftSticker, names: Vec<String>, cx: &mut Context<Self>) {
        let draft = self.id;
        let id = item.id;
        let description = item.description.clone();
        run(
            cx,
            move |core| async move {
                core.update_draft_emoticon(draft, id, names, description)
                    .await
            },
            |this: &mut Self, done, cx| {
                // The core's words say what is wrong with a name (taken, or not a name).
                this.item_problem = done.err().map(|e| said(&e));
                cx.notify();
            },
        );
    }

    /// A scene's artwork, decoded once (the sticker decoder keeps to sticker sizes).
    pub(super) fn scene_art(
        &mut self,
        item: [u8; 16],
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        if let Some(art) = self.scenes.get(&item) {
            return art.clone();
        }
        self.scenes.insert(item, None);
        let draft = self.id;
        run(
            cx,
            move |core| async move {
                let bytes = core.draft_sticker_art(draft, item).await.ok()?;
                tokio::task::spawn_blocking(move || super::super::motion::decode_scene(&bytes))
                    .await
                    .ok()
                    .flatten()
            },
            move |this: &mut Self, art, cx| {
                this.scenes.insert(item, art);
                cx.notify();
            },
        );
        None
    }

    /// An item's picture in the grid, for scenes (the others are drawn as stickers).
    pub(super) fn scene_cell(
        &mut self,
        item: [u8; 16],
        side: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.scene_art(item, cx) {
            Some(art) => img(ImageSource::Render(art))
                .w(px(side * 0.62))
                .h(px(side))
                .rounded(px(6.))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div().size(px(side)).into_any_element(),
        }
    }

    /// The editor of the chosen scene or emoticon.
    pub(super) fn kind_editor(
        &mut self,
        info: &DraftInfo,
        item: &DraftSticker,
        l: Look,
        cx: &mut Context<Self>,
    ) -> (AnyElement, AnyElement) {
        match info.kind {
            PackKind::Scene => (self.scene_preview(item.id, l, cx), self.scene_fields(l)),
            _ => (
                self.emoticon_preview(info, item, l, cx),
                self.emoticon_fields(item, l, cx),
            ),
        }
    }

    fn scene_preview(&mut self, item: [u8; 16], l: Look, cx: &mut Context<Self>) -> AnyElement {
        let art = self.scene_art(item, cx);
        let bubble = |words: &'static str, mine: bool| {
            div().flex().when(mine, |el| el.justify_end()).child(
                div()
                    .max_w(px(PREVIEW_W * 0.72))
                    .px_2()
                    .py_1()
                    .rounded(px(12.))
                    .bg(c(if mine { l.p.primary } else { l.p.raised }))
                    .child(text(
                        words,
                        dt::font::CAPTION,
                        15.,
                        if mine {
                            l.p.primary_foreground
                        } else {
                            l.p.foreground
                        },
                    )),
            )
        };
        div()
            .id("scene-preview")
            .role(Role::Image)
            .aria_label("How the background looks in a chat")
            .relative()
            .w(px(PREVIEW_W))
            .h(px(PREVIEW_H))
            .flex_none()
            .rounded(px(l.r.card))
            .overflow_hidden()
            .bg(c(l.p.background))
            .border_1()
            .border_color(c(l.p.border))
            .children(art.map(|art| {
                img(ImageSource::Render(art))
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .opacity(SCENE_OPACITY)
            }))
            .child(
                div()
                    .absolute()
                    .size_full()
                    .p_2()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .gap_1()
                    .child(bubble("Are you coming tonight?", false))
                    .child(bubble("On my way!", true))
                    .child(bubble("See you there", false)),
            )
            .into_any_element()
    }

    fn scene_fields(&self, l: Look) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(labelled_field(
                &self.description,
                "Description",
                Some("Read by screen readers.".into()),
                None,
                l,
            ))
            .into_any_element()
    }

    fn emoticon_preview(
        &mut self,
        info: &DraftInfo,
        item: &DraftSticker,
        l: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let art = self.art(item, dt::font::BODY_DESKTOP + 4., l, cx);
        let name = item.shortcodes.first().cloned().unwrap_or_default();
        let _ = info;
        div()
            .id("emoticon-preview")
            .role(Role::Image)
            .aria_label(SharedString::from(format!("{name} in a line of text")))
            .w(px(220.))
            .flex_none()
            .p_3()
            .rounded(px(l.r.card))
            .bg(c(l.p.secondary))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .text_size(px(dt::font::BODY_DESKTOP))
                    .text_color(c(l.p.foreground))
                    .child("That was")
                    .child(art)
                    .child("so good"),
            )
            .child(text(name, dt::font::CAPTION, 16., l.p.muted_foreground))
            .into_any_element()
    }

    fn emoticon_fields(&self, item: &DraftSticker, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let chips = item.shortcodes.iter().enumerate().map(|(i, n)| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .pl_2()
                .pr_1()
                .h(px(28.))
                .rounded_full()
                .bg(c(l.p.secondary))
                .child(text(n.clone(), dt::font::SMALL, 18., l.p.foreground))
                .child(
                    icon_btn(
                        ("emoticon-name-drop", i),
                        Icon::Close,
                        format!("Remove {n}"),
                    )
                    .sized(22., 12.)
                    .on_click(cx.listener(move |this, _, _, cx| this.drop_name(i, cx))),
                )
                .into_any_element()
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        text("Names", dt::font::SMALL, 18., l.p.muted_foreground)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .children(chips)
                            .when(item.shortcodes.len() < MAX_NAMES, |el| {
                                el.child(field(&self.name_field, "Add a name", l).w(px(180.)))
                            }),
                    )
                    .child(footnote(
                        "Type :name in a message to use it. Letters, digits, - + and _; press Enter to add.",
                        l,
                    )),
            )
            .child(labelled_field(
                &self.description,
                "Description",
                Some("Read by screen readers.".into()),
                None,
                l,
            ))
            .into_any_element()
    }

    /// Use in a chat: a menu of chats; the shared scene becomes the chosen one's.
    pub(super) fn use_in_chat(
        &mut self,
        pack: [u8; 16],
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chats = crate::core::model::model(cx).read(cx).chats.clone();
        let items: Vec<_> = chats
            .into_iter()
            .filter(|chat| !chat.blocked)
            .take(12)
            .map(|chat| {
                let id = chat.id;
                let title = chat.title.clone();
                item(chat.title.clone(), move |_, cx| {
                    let title = title.clone();
                    crate::core::model::send(
                        cx,
                        move |core| async move {
                            core.set_chat_scene(
                                id,
                                Some(pack),
                                0,
                                songbird_session::SceneFrame::default(),
                                false,
                            )
                            .await
                        },
                        move |done, cx| match done {
                            Ok(()) => crate::design::toast::show(
                                format!("The scene is now “{title}”’s background"),
                                cx,
                            ),
                            Err(e) => crate::design::toast::show(said(&e), cx),
                        },
                    );
                })
                .icon(Icon::Chats)
            })
            .collect();
        if items.is_empty() {
            return;
        }
        overlay::menu(at, items, window, cx);
    }

    /// The share section's extra for a shared scene.
    pub(super) fn scene_actions(
        &self,
        info: &DraftInfo,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (pack, _) = info.published.clone()?;
        (info.kind == PackKind::Scene).then(|| {
            div()
                .child(
                    button("draft-use-scene", "Use in a chat")
                        .small()
                        .icon(Icon::Chats)
                        .on_click(cx.listener(
                            move |this, e: &gpui_kit::ClickEvent, window, cx| {
                                this.use_in_chat(pack, e.position(), window, cx);
                            },
                        )),
                )
                .into_any_element()
        })
    }
}

/// What is told about a scene's item count, for the section title.
#[must_use]
pub fn count_title(kind: PackKind, count: usize) -> String {
    let (_, many) = words(kind);
    format!("{many} · {count} of {}", room(kind))
}

/// The installed scene packs' scenes are kept by id; an unused map entry is cheap.
pub type Scenes = HashMap<[u8; 16], Option<Arc<RenderImage>>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_from_file_names() {
        assert_eq!(name_from("Party Parrot.png"), "party_parrot");
        assert_eq!(name_from("cat--wave+1.webp"), "cat--wave+1");
        assert_eq!(name_from("✨.png"), "emoticon");
        assert_eq!(name_from("a.png"), "emoticona");
    }
}
