//! A chat's scene (MSG-64, D-0340): the page that chooses it (a picture from the computer, a
//! picture of a Scene pack, none), the packs this account makes and adds to, and the editor
//! that frames a picture (where it sits, how far it is zoomed, how strongly it shows). In a
//! direct chat a scene can be set for both people; a group's is each person's own. The core
//! syncs all of it to this account's phones and other computers.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Entity, FocusHandle, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathPromptOptions, PinchEvent,
    Pixels, Point, PromptLevel, Role, ScrollEvent, SharedString, Subscription, Window, canvas, div,
    prelude::*, px, relative,
};
use songbird_design_tokens as dt;
use songbird_session::{
    ChatKind, ChatState, CoreError, MAX_LIVE_SCENE_BYTES, MAX_LIVE_SCENE_SECS, MAX_SCENE_BYTES,
    MAX_SCENE_TITLE_CHARS, PackInfo, PackKind, SceneFrame, SceneImage, is_live,
};

use crate::chat::live::{self, Slot};
use crate::chat::scene::{self as drawn, Art, Shown};
use crate::core::model::{AppModel, model, run, send};
use crate::core::picture::scene_jpeg;
use crate::design::overlay;
use crate::design::{
    INSET_TILE, Icon, Look, Tone, banner, button, c, field, footnote, group, icon, look, ring, row,
    section_title, spinner, text, toast, toggled, wash,
};
use crate::shell::nav;
use crate::shell::page::page;

/// The scene page's preview, 9:16.
const PREVIEW: (f32, f32) = (135., 240.);
/// A picture's tile in a pack's grid, 9:16.
const TILE: (f32, f32) = (72., 128.);
/// The framing editor's canvas, 9:16.
const CANVAS: (f32, f32) = (216., 384.);
/// How strongly a new picture from the computer shows at first.
const PHOTO_STRENGTH: u8 = 40;
/// The largest picture read at all: it is made smaller before it goes. A video is trimmed
/// from its file, whatever its size.
const MAX_READ: u64 = 256 << 20;

/// The chat scene page of one chat.
struct Scenes {
    chat: [u8; 16],
    key: SharedString,
    model: Entity<AppModel>,
    packs: Option<Vec<PackInfo>>,
    /// What is being uploaded or changed, while it is.
    busy: Option<SharedString>,
    /// The chat's scene the packs were last read for: another scene (set on a phone, or by
    /// the other person) may be a pack this page hasn't seen.
    read_for: Option<[u8; 16]>,
    /// The preview's live scene, playing.
    player: Slot,
    _subscription: Subscription,
}

/// Opens the chat scene page for `chat`.
pub fn open(chat: [u8; 16], _window: &mut Window, cx: &mut App) {
    let key: SharedString = format!("chat-scene:{}", nav::hex(&chat)).into();
    let view = cx.new(|cx| {
        let model = model(cx);
        let subscription = cx.observe(&model, |this: &mut Scenes, _, cx| {
            let now = this.scene_now(cx);
            if now != this.read_for {
                this.load(cx);
            }
            cx.notify();
        });
        let mut this = Scenes {
            chat,
            key: key.clone(),
            model,
            packs: None,
            busy: None,
            read_for: None,
            player: Slot::default(),
            _subscription: subscription,
        };
        this.load(cx);
        this
    });
    nav::push(key, view, cx);
}

/// A picture or a video read from the computer, ready to go.
struct Prepared {
    image: SceneImage,
    /// What the preview shows.
    shown: Shown,
}

/// Reads `path` as a scene: a picture made at most 2560 pixels a side and a JPEG (its
/// metadata left behind), or a video trimmed to the picture of its first seconds (its sound
/// and metadata left behind, D-0341). Says what's wrong otherwise.
fn prepare(path: &Path) -> Result<Prepared, String> {
    use std::io::Read as _;

    let unreadable = || "Songbird couldn't read that file.".to_owned();
    let mut head = [0u8; 12];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .map_err(|_| unreadable())?;
    if drawn::is_video(&head) {
        let (bytes, clip) = live::trim(path, MAX_LIVE_SCENE_SECS, MAX_LIVE_SCENE_BYTES)?;
        return Ok(Prepared {
            image: SceneImage {
                bytes,
                width: clip.size.0,
                height: clip.size.1,
            },
            shown: Shown::Live(clip),
        });
    }
    let len = std::fs::metadata(path).map_err(|_| unreadable())?.len();
    if len > MAX_READ {
        return Err("That file is too large for a scene.".to_owned());
    }
    let bytes = std::fs::read(path).map_err(|_| unreadable())?;
    let (jpeg, picture) = scene_jpeg(&bytes).ok_or_else(|| {
        "Songbird can't use that file as a scene. Choose a JPEG, PNG, WebP or GIF picture, or \
         an MP4 video."
            .to_owned()
    })?;
    if jpeg.len() > MAX_SCENE_BYTES {
        return Err("That picture is too large for a scene.".to_owned());
    }
    Ok(Prepared {
        shown: Art::of(&picture, 2048).map_or(Shown::Failed, Shown::Ready),
        image: SceneImage {
            bytes: jpeg,
            width: picture.width(),
            height: picture.height(),
        },
    })
}

/// Asks for files (`multiple` or one) and reads them as scenes off the main thread; `then`
/// gets those that could be used, after a toast for those that couldn't.
fn pick<V: 'static>(
    multiple: bool,
    handle: AnyWindowHandle,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Vec<Prepared>, &mut Window, &mut Context<V>) + 'static,
) {
    let picked = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple,
        prompt: Some("Choose".into()),
    });
    cx.spawn(async move |this, cx| {
        let paths: Vec<PathBuf> = picked
            .await
            .ok()
            .and_then(Result::ok)
            .flatten()
            .unwrap_or_default();
        if paths.is_empty() {
            return;
        }
        let read = cx
            .background_executor()
            .spawn(async move { paths.iter().map(|p| prepare(p)).collect::<Vec<_>>() })
            .await;
        let mut ready = Vec::new();
        let mut problems = Vec::new();
        for r in read {
            match r {
                Ok(p) => ready.push(p),
                Err(why) => problems.push(why),
            }
        }
        let _closed = handle.update(cx, |_, window, cx| {
            match problems.as_slice() {
                [] => {}
                [one] => toast::show(one.clone(), cx),
                many => toast::show(
                    format!(
                        "{} files couldn't be used as scenes. Choose pictures{}.",
                        many.len(),
                        if live::PLAYS { " or videos" } else { "" }
                    ),
                    cx,
                ),
            }
            if !ready.is_empty() {
                let _gone = this.update(cx, |this, cx| then(this, ready, window, cx));
            }
        });
    })
    .detach();
}

/// The development driver's `scene <path>`: reads `path` as "Choose a picture…" does and
/// opens the framer for the open chat, so a scene goes through the same trim (D-0341).
#[cfg(feature = "dev-tls")]
pub(crate) fn choose_file(
    chat: [u8; 16],
    path: &Path,
    window: &mut Window,
    cx: &mut App,
) -> String {
    match prepare(path) {
        Ok(p) => {
            open_framer(chat, Source::Photo(p.image), Some(p.shown), window, cx);
            "ok".to_owned()
        }
        Err(why) => why,
    }
}

/// "N pictures", for what is being uploaded.
fn pictures(n: usize) -> String {
    if n == 1 {
        "1 picture".to_owned()
    } else {
        format!("{n} pictures")
    }
}

impl Scenes {
    fn scene_now(&self, cx: &App) -> Option<[u8; 16]> {
        self.model
            .read(cx)
            .chat(self.chat)
            .and_then(|c| c.state.scene)
    }

    /// Reads the installed Scene packs.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.read_for = self.scene_now(cx);
        run(
            cx,
            |core| async move { core.packs().await },
            |this: &mut Self, packs: Result<Vec<PackInfo>, CoreError>, cx| {
                match packs {
                    Ok(packs) => {
                        this.packs = Some(
                            packs
                                .into_iter()
                                .filter(|p| p.kind == PackKind::Scene)
                                .collect(),
                        );
                    }
                    Err(e) => {
                        this.packs.get_or_insert_with(Vec::new);
                        toast::show(format!("Couldn't read your scenes: {e}"), cx);
                    }
                }
                cx.notify();
            },
        );
    }

    /// "Choose a picture…": a picture or a short video from the computer, framed, then set.
    fn choose_picture(&mut self, handle: AnyWindowHandle, cx: &mut Context<Self>) {
        let chat = self.chat;
        pick(false, handle, cx, move |_, mut ready, window, cx| {
            if let Some(p) = ready.pop() {
                open_framer(chat, Source::Photo(p.image), Some(p.shown), window, cx);
            }
        });
    }

    /// "New scene pack…": pictures from the computer, a name, then the pack is made.
    fn new_pack(handle: AnyWindowHandle, cx: &mut Context<Self>) {
        pick(true, handle, cx, move |_, ready, window, cx| {
            let page = cx.entity();
            open_name_sheet(
                page,
                ready.into_iter().map(|p| p.image).collect(),
                window,
                cx,
            );
        });
    }

    fn create(&mut self, title: String, images: Vec<SceneImage>, cx: &mut Context<Self>) {
        self.busy = Some(format!("Uploading {}…", pictures(images.len())).into());
        cx.notify();
        run(
            cx,
            move |core| async move { core.create_scene_pack(title, images).await },
            |this: &mut Self, made: Result<PackInfo, CoreError>, cx| {
                this.busy = None;
                match made {
                    Ok(pack) => toast::show(format!("{} is ready", pack.title), cx),
                    Err(e) => toast::show(format!("Couldn't make the scene pack: {e}"), cx),
                }
                this.load(cx);
            },
        );
    }

    /// "Add pictures…" on a pack this account made.
    fn add_to(pack: [u8; 16], handle: AnyWindowHandle, cx: &mut Context<Self>) {
        pick(true, handle, cx, move |this: &mut Self, ready, _, cx| {
            let images: Vec<SceneImage> = ready.into_iter().map(|p| p.image).collect();
            this.edit(pack, Vec::new(), images, cx);
        });
    }

    /// Takes picture `object` out of a pack this account made.
    fn remove_from(&mut self, pack: [u8; 16], object: u32, cx: &mut Context<Self>) {
        self.edit(pack, vec![object], Vec::new(), cx);
    }

    fn edit(
        &mut self,
        pack: [u8; 16],
        remove: Vec<u32>,
        add: Vec<SceneImage>,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(if add.is_empty() {
            "Removing the picture…".into()
        } else {
            format!("Adding {}…", pictures(add.len())).into()
        });
        cx.notify();
        run(
            cx,
            move |core| async move { core.edit_scene_pack(pack, None, remove, add).await },
            |this: &mut Self, edited: Result<PackInfo, CoreError>, cx| {
                this.busy = None;
                if let Err(e) = edited {
                    toast::show(format!("Couldn't change the scene pack: {e}"), cx);
                }
                this.load(cx);
            },
        );
    }

    /// "No scene": in a direct chat whose scene both see, for both or just for this person.
    fn remove_scene(
        &mut self,
        shared: bool,
        title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chat = self.chat;
        let clear = move |for_both: bool, cx: &mut App| {
            send(
                cx,
                move |core| async move {
                    core.set_chat_scene(chat, None, 0, SceneFrame::default(), for_both)
                        .await
                },
                |done, cx| {
                    if let Err(e) = done {
                        toast::show(format!("Couldn't remove the scene: {e}"), cx);
                    }
                },
            );
        };
        if !shared {
            clear(false, cx);
            return;
        }
        let answer = window.prompt(
            PromptLevel::Info,
            "Remove the scene?",
            Some(&format!("{title} sees this scene too.")),
            &["Remove for you both", "Remove just for you", "Cancel"],
            cx,
        );
        cx.spawn(async move |_, cx| {
            let for_both = match answer.await {
                Ok(0) => true,
                Ok(1) => false,
                _ => return,
            };
            cx.update(|cx| clear(for_both, cx));
        })
        .detach();
    }

    /// A picture's tile in a pack's grid: its thumbnail (a play badge for a moving one),
    /// ringed when it is the chat's scene.
    fn tile(
        &self,
        pack: &PackInfo,
        index: usize,
        chosen: bool,
        l: Look,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let item = pack.items.get(index)?;
        let (id, object, mine, count) = (pack.id, item.object, pack.mine, pack.items.len());
        let live = is_live(&item.content_type);
        let shown = drawn::art(id, object, true, cx);
        let reduced = !self.model.read(cx).settings.animations;
        let inner = match shown {
            Shown::Ready(art) => drawn::backdrop(
                art,
                SceneFrame {
                    strength: 100,
                    ..SceneFrame::default()
                },
                l.r.small,
            )
            .into_any_element(),
            Shown::Live(clip) => div()
                .absolute()
                .inset_0()
                .child(drawn::backdrop(
                    clip.still,
                    SceneFrame {
                        strength: 100,
                        ..SceneFrame::default()
                    },
                    l.r.small,
                ))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(px(28.))
                                .rounded_full()
                                .bg(c(l.p.card))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(Icon::Play, 14., l.p.foreground)),
                        ),
                )
                .into_any_element(),
            Shown::Unplayable => div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(28.))
                        .rounded_full()
                        .bg(c(l.p.card))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::Play, 14., l.p.foreground)),
                )
                .into_any_element(),
            Shown::Loading => div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(spinner(14., l, reduced))
                .into_any_element(),
            Shown::Failed => div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::Image, 18., l.p.muted_foreground))
                .into_any_element(),
        };
        let spoken = format!(
            "{}, picture {} of {count}{}{}",
            pack.title,
            index + 1,
            if live { ", moving" } else { "" },
            if mine {
                ". Delete removes it from the pack"
            } else {
                ""
            },
        );
        let page = cx.entity();
        let page_key = page.clone();
        let page_menu = page.clone();
        let chat = self.chat;
        let current = self.model.read(cx).chat(chat).map(|c| c.state.clone());
        let started = current
            .as_ref()
            .and_then(|st| (st.scene == Some(id) && chosen).then_some(st.scene_frame));
        Some(
            div()
                .id(SharedString::from(format!(
                    "scene-{}-{object}",
                    nav::hex(&id)
                )))
                .role(Role::RadioButton)
                .aria_label(SharedString::from(spoken))
                .aria_toggled(toggled(chosen))
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .p(px(2.))
                .rounded(px(l.r.small + 3.))
                .border_2()
                .border_color(if chosen {
                    c(l.p.primary)
                } else {
                    wash(l.p.primary, 0.)
                })
                .focus_visible(move |s| s.shadow(ring(l)))
                .on_click(move |_, window, cx| {
                    let source = Source::Pack { pack: id, object };
                    let frame = started;
                    open_framer_at(chat, source, None, frame, window, cx);
                })
                .when(mine, |el| {
                    el.on_mouse_down(
                        MouseButton::Right,
                        move |event: &MouseDownEvent, window, cx| {
                            let page = page_menu.clone();
                            overlay::menu(
                                event.position,
                                vec![
                                    overlay::item("Remove from pack", move |window, cx| {
                                        ask_remove(&page, id, object, count, window, cx);
                                    })
                                    .icon(Icon::Trash)
                                    .danger(),
                                ],
                                window,
                                cx,
                            );
                        },
                    )
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "delete" | "backspace") {
                            cx.stop_propagation();
                            ask_remove(&page_key, id, object, count, window, cx);
                        }
                    })
                })
                .child(
                    div()
                        .relative()
                        .w(px(TILE.0))
                        .h(px(TILE.1))
                        .rounded(px(l.r.small))
                        .overflow_hidden()
                        .bg(c(l.p.muted))
                        .child(inner),
                )
                .into_any_element(),
        )
    }
}

/// Asks before taking a picture out of a pack; the last one stays.
fn ask_remove(
    page: &Entity<Scenes>,
    pack: [u8; 16],
    object: u32,
    count: usize,
    window: &mut Window,
    cx: &mut App,
) {
    if count <= 1 {
        toast::show("A scene pack keeps at least one picture.", cx);
        return;
    }
    let page = page.clone();
    overlay::confirm(
        "Remove this picture from the pack?",
        "It goes from the pack on all your devices. Chats showing it go back to no scene.",
        "Remove",
        window,
        cx,
        move |_, cx| page.update(cx, |page, cx| page.remove_from(pack, object, cx)),
    );
}

impl Render for Scenes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (state, title, direct) = {
            let model = self.model.read(cx);
            match model.chat(self.chat) {
                Some(chat) => (
                    chat.state.clone(),
                    chat.title.clone(),
                    chat.kind == ChatKind::Direct,
                ),
                None => (ChatState::default(), String::new(), false),
            }
        };
        let chat = self.chat;
        let busy = self.busy.is_some();
        let reduced = !self.model.read(cx).settings.animations;

        // The preview of the scene as it is now.
        let shown = match state.scene {
            Some(pack) => drawn::art(pack, state.scene_object, false, cx),
            None => Shown::Failed,
        };
        let named = match state.scene {
            None => "No scene".to_owned(),
            Some(pack) => self
                .packs
                .iter()
                .flatten()
                .find(|p| p.id == pack)
                .map_or_else(
                    || "A scene".to_owned(),
                    |p| {
                        if p.photo {
                            "Your picture".to_owned()
                        } else {
                            p.title.clone()
                        }
                    },
                ),
        };
        let preview = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .pt_4()
            .child(drawn::sample(
                chat,
                &shown,
                state.scene_frame,
                PREVIEW.0,
                PREVIEW.1,
                &mut self.player,
                window,
                cx,
            ))
            .child(text(named, dt::font::SMALL, 18., l.p.muted_foreground));

        // Theirs, with the way back to this person's own.
        let theirs = state.scene_by_them.then(|| {
            div()
                .mx_4()
                .mt_4()
                .flex()
                .flex_col()
                .gap_2()
                .child(banner(
                    Tone::Info,
                    Icon::Image,
                    format!("{title} chose this scene for you both"),
                    l,
                ))
                .child(
                    div().flex().justify_end().child(
                        button("scene-use-own", "Use my own")
                            .small()
                            .disabled(busy)
                            .on_click(move |_, _, cx| {
                                send(
                                    cx,
                                    move |core| async move { core.use_own_scene(chat).await },
                                    |done, cx| {
                                        if let Err(e) = done {
                                            toast::show(
                                                format!("Couldn't go back to your scene: {e}"),
                                                cx,
                                            );
                                        }
                                    },
                                );
                            }),
                    ),
                )
        });

        let working = self.busy.clone().map(|what| {
            div()
                .mx_4()
                .mt_4()
                .flex()
                .items_center()
                .gap_2()
                .child(spinner(16., l, reduced))
                .child(
                    div()
                        .id("scene-busy")
                        .role(Role::Status)
                        .aria_label(what.clone())
                        .child(text(what, dt::font::SMALL, 18., l.p.foreground)),
                )
        });

        let page_entity = cx.entity();
        let (pick_one, pick_pack, remove) = (
            page_entity.clone(),
            page_entity.clone(),
            page_entity.clone(),
        );
        let shared = state.scene_shared && direct;
        let them = title.clone();
        let actions = vec![
            row("scene-choose", "Choose a picture…")
                .tile(Icon::Image)
                .subtitle(if live::PLAYS {
                    format!(
                        "A photo, or a video: its first {MAX_LIVE_SCENE_SECS} seconds play, \
                         without sound"
                    )
                } else {
                    "A photo".to_owned()
                })
                .disabled(busy)
                .on_click(move |_, window, cx| {
                    let handle = window.window_handle();
                    pick_one.update(cx, |page, cx| page.choose_picture(handle, cx));
                })
                .into_any_element(),
            row("scene-new-pack", "New scene pack…")
                .tile(Icon::Plus)
                .disabled(busy)
                .on_click(move |_, window, cx| {
                    let handle = window.window_handle();
                    pick_pack.update(cx, |_, cx| Scenes::new_pack(handle, cx));
                })
                .into_any_element(),
            row("scene-none", "No scene")
                .tile(Icon::Close)
                .radio(state.scene.is_none())
                .disabled(busy || state.scene.is_none())
                .on_click(move |_, window, cx| {
                    remove.update(cx, |page, cx| page.remove_scene(shared, &them, window, cx));
                })
                .into_any_element(),
        ];

        // Every pack's pictures.
        let mut sections: Vec<AnyElement> = Vec::new();
        let packs: Vec<PackInfo> = self
            .packs
            .iter()
            .flatten()
            .filter(|p| !p.photo)
            .cloned()
            .collect();
        for pack in &packs {
            let first = pack.items.first().map(|i| i.object);
            let mut tiles: Vec<AnyElement> = Vec::new();
            for (i, item) in pack.items.iter().enumerate() {
                let chosen = state.scene == Some(pack.id)
                    && (state.scene_object == item.object
                        || (state.scene_object == 0 && first == Some(item.object)));
                if let Some(tile) = self.tile(pack, i, chosen, l, cx) {
                    tiles.push(tile);
                }
            }
            if pack.mine {
                let id = pack.id;
                let page = page_entity.clone();
                tiles.push(
                    div()
                        .id(SharedString::from(format!("scene-add-{}", nav::hex(&id))))
                        .role(Role::Button)
                        .aria_label(SharedString::from(format!(
                            "Add pictures to {}",
                            pack.title
                        )))
                        .focusable()
                        .tab_stop(!busy)
                        .cursor_pointer()
                        .p(px(2.))
                        .rounded(px(l.r.small + 3.))
                        .border_2()
                        .border_color(wash(l.p.primary, 0.))
                        .focus_visible(move |s| s.shadow(ring(l)))
                        .on_click(move |_, window, cx| {
                            let handle = window.window_handle();
                            page.update(cx, |page, cx| {
                                if page.busy.is_none() {
                                    Scenes::add_to(id, handle, cx);
                                }
                            });
                        })
                        .child(
                            div()
                                .w(px(TILE.0))
                                .h(px(TILE.1))
                                .rounded(px(l.r.small))
                                .border_1()
                                .border_color(c(l.p.border))
                                .bg(c(l.p.card))
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap_1()
                                .child(icon(Icon::Plus, 18., l.p.primary))
                                .child(text("Add", dt::font::CAPTION, 15., l.p.primary)),
                        )
                        .into_any_element(),
                );
            }
            let heading = if pack.author.is_empty() || pack.mine {
                pack.title.clone()
            } else {
                format!("{} · {}", pack.title, pack.author)
            };
            sections.push(section_title(heading, l).into_any_element());
            sections.push(
                div()
                    .id(SharedString::from(format!(
                        "scene-pack-{}",
                        nav::hex(&pack.id)
                    )))
                    .role(Role::RadioGroup)
                    .aria_label(SharedString::from(pack.title.clone()))
                    .mx_4()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(tiles)
                    .into_any_element(),
            );
        }

        let note = if direct {
            format!(
                "When you set a scene you can show it to {title} too. They can go back to their \
                 own."
            )
        } else {
            "Only you see the scene you choose in a group.".to_owned()
        };
        let body = div()
            .flex()
            .flex_col()
            .child(preview)
            .children(theirs)
            .children(working)
            .child(div().pt_4().child(group(actions, INSET_TILE, l)))
            .children(sections)
            .when(self.packs.is_none(), |el| {
                el.child(
                    div()
                        .pt_4()
                        .flex()
                        .justify_center()
                        .child(spinner(18., l, reduced)),
                )
            })
            .child(footnote(note, l));
        page(self.key.clone(), "Chat scene", Vec::new(), body, window, cx)
    }
}

/// The sheet that names a new scene pack.
struct NameSheet {
    page: Entity<Scenes>,
    name: Entity<InputState>,
    images: Vec<SceneImage>,
    problem: Option<SharedString>,
    _subscription: Subscription,
}

fn open_name_sheet(
    page: Entity<Scenes>,
    images: Vec<SceneImage>,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| {
        let name = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder("My scenes");
            input.set_value("My scenes", window, cx);
            input
        });
        let subscription = cx.subscribe_in(
            &name,
            window,
            |this: &mut NameSheet, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.create(window, cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            },
        );
        NameSheet {
            page,
            name,
            images,
            problem: None,
            _subscription: subscription,
        }
    });
    let name = view.read(cx).name.clone();
    overlay::sheet("New scene pack", view.into(), window, cx);
    name.update(cx, |input, cx| input.focus(window, cx));
}

impl NameSheet {
    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.name.read(cx).value().trim().to_owned();
        let title = if typed.is_empty() {
            "My scenes".to_owned()
        } else {
            typed
        };
        if title.chars().count() > MAX_SCENE_TITLE_CHARS {
            self.problem =
                Some(format!("A name has at most {MAX_SCENE_TITLE_CHARS} characters.").into());
            cx.notify();
            return;
        }
        let images = std::mem::take(&mut self.images);
        if images.is_empty() {
            return;
        }
        overlay::close_sheet(window, cx);
        self.page
            .update(cx, |page, cx| page.create(title, images, cx));
    }
}

impl Render for NameSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let count = self.images.len();
        div()
            .px_4()
            .pb_2()
            .flex()
            .flex_col()
            .gap_3()
            .child(footnote(
                format!(
                    "{} go into the pack. It's on all your devices, and you can add more later.",
                    pictures(count)
                ),
                l,
            ))
            .child(field(&self.name, "Name", l))
            .children(self.problem.clone().map(|why| {
                div()
                    .id("scene-name-problem")
                    .role(Role::Alert)
                    .aria_label(why.clone())
                    .child(text(why, dt::font::SMALL, 18., l.p.destructive))
            }))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        button("scene-name-cancel", "Cancel")
                            .ghost()
                            .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
                    )
                    .child(
                        button("scene-name-create", "Make pack")
                            .primary()
                            .disabled(count == 0)
                            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                    ),
            )
    }
}

/// What the framing editor frames.
#[derive(Clone)]
enum Source {
    /// Picture `object` of an installed Scene pack.
    Pack { pack: [u8; 16], object: u32 },
    /// A picture or a video from the computer, set as the chat's own.
    Photo(SceneImage),
}

/// The picture a scene is framed by: a picture's, or a live scene's first frame.
fn still(shown: &Shown) -> Option<&Art> {
    match shown {
        Shown::Ready(art) => Some(art),
        Shown::Live(clip) => Some(&clip.still),
        Shown::Unplayable | Shown::Loading | Shown::Failed => None,
    }
}

/// Which slider is being dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slide {
    Zoom,
    Strength,
}

/// The framing editor: the picture behind a sample conversation, moved by dragging, zoomed
/// by the wheel, a pinch or the slider, and how strongly it shows.
struct Framer {
    chat: [u8; 16],
    /// The other person of a direct chat; `None` in a group.
    them: Option<String>,
    source: Source,
    /// The picture from the computer, decoded (a pack's comes from the shared cache).
    own: Option<Shown>,
    frame: SceneFrame,
    /// Where Reset goes: the whole picture at the source's own strength.
    reset: SceneFrame,
    /// Where a drag of the picture began, and the focus then.
    drag: Option<(Point<Pixels>, u16, u16)>,
    sliding: Option<Slide>,
    zoom_track: Rc<Cell<Bounds<Pixels>>>,
    strength_track: Rc<Cell<Bounds<Pixels>>>,
    busy: bool,
    window: AnyWindowHandle,
    focus: FocusHandle,
    /// The live scene, playing.
    player: Slot,
}

/// Opens the framing editor for `source` in `chat`, `shown` being its picture when it is
/// from the computer.
fn open_framer(
    chat: [u8; 16],
    source: Source,
    shown: Option<Shown>,
    window: &mut Window,
    cx: &mut App,
) {
    open_framer_at(chat, source, shown, None, window, cx);
}

/// As [`open_framer`], starting from `frame` (the chat's, when it is this picture).
fn open_framer_at(
    chat: [u8; 16],
    source: Source,
    shown: Option<Shown>,
    frame: Option<SceneFrame>,
    window: &mut Window,
    cx: &mut App,
) {
    let them = model(cx)
        .read(cx)
        .chat(chat)
        .and_then(|c| (c.kind == ChatKind::Direct).then(|| c.title.clone()));
    let base = match source {
        Source::Photo(_) => PHOTO_STRENGTH,
        Source::Pack { .. } => songbird_session::DEFAULT_PACK_STRENGTH,
    };
    let reset = SceneFrame {
        strength: base,
        ..SceneFrame::default()
    };
    let mut start = frame.unwrap_or(reset).bounded();
    if start.strength == 0 {
        start.strength = base;
    }
    let handle = window.window_handle();
    let view = cx.new(|cx| {
        // A picture from the computer is drawn from here only: its texture goes with the
        // editor.
        cx.on_release(|this: &mut Framer, cx| match this.own.take() {
            Some(Shown::Ready(art)) => cx.drop_image(art.image, None),
            Some(Shown::Live(clip)) => cx.drop_image(clip.still.image, None),
            _ => {}
        })
        .detach();
        Framer {
            chat,
            them,
            source,
            own: shown,
            frame: start,
            reset,
            drag: None,
            sliding: None,
            zoom_track: Rc::new(Cell::new(Bounds::default())),
            strength_track: Rc::new(Cell::new(Bounds::default())),
            busy: false,
            window: handle,
            focus: cx.focus_handle(),
            player: Slot::default(),
        }
    });
    let focus = view.read(cx).focus.clone();
    overlay::sheet_wide("Frame the scene", view.into(), 460., window, cx);
    window.focus(&focus, cx);
}

impl Framer {
    fn shown(&self, cx: &mut App) -> Shown {
        match (&self.source, &self.own) {
            (_, Some(shown)) => shown.clone(),
            (Source::Pack { pack, object }, None) => drawn::art(*pack, *object, false, cx),
            (Source::Photo(_), None) => Shown::Failed,
        }
    }

    /// The focus point's range across and down in the editor, for a picture `iw` by `ih` at
    /// this zoom: past it the picture can't move.
    fn focus_range(&self, iw: f32, ih: f32) -> ((u16, u16), (u16, u16)) {
        let [_, _, dw, dh] = drawn::place(CANVAS.0, CANVAS.1, iw, ih, self.frame);
        let span = |area: f32, drawn: f32| {
            let edge = (area / 2. / drawn * 1000.).clamp(0., 500.);
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "0 to 1000"
            )]
            let (lo, hi) = (edge.round() as u16, (1000. - edge).round() as u16);
            (lo, hi)
        };
        (span(CANVAS.0, dw), span(CANVAS.1, dh))
    }

    fn set_zoom(&mut self, zoom: f32) {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "100 to 500"
        )]
        let zoom = zoom.clamp(100., 500.).round() as u16;
        self.frame.zoom = zoom;
    }

    fn set_slider(&mut self, which: Slide, value: u16) {
        match which {
            Slide::Zoom => self.frame.zoom = value.clamp(100, 500),
            #[allow(clippy::cast_possible_truncation, reason = "5 to 100")]
            Slide::Strength => self.frame.strength = value.clamp(5, 100) as u8,
        }
    }

    /// Moves the focus by `dx`, `dy` thousandths of the picture.
    fn nudge(&mut self, dx: i32, dy: i32, cx: &mut App) {
        if let Some(art) = still(&self.shown(cx)) {
            let ((x0, x1), (y0, y1)) = self.focus_range(art.width, art.height);
            let step = |v: u16, by: i32, lo: u16, hi: u16| {
                let v = i32::from(v.clamp(lo, hi)) + by;
                u16::try_from(v.clamp(i32::from(lo), i32::from(hi))).unwrap_or(500)
            };
            self.frame.x = step(self.frame.x, dx, x0, x1);
            self.frame.y = step(self.frame.y, dy, y0, y1);
        }
    }

    /// "Set": for both people or just this one in a direct chat, just this one in a group.
    fn ask_set(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(them) = self.them.clone() else {
            self.set(false, cx);
            return;
        };
        let both = format!("For you and {them}");
        let answer = window.prompt(
            PromptLevel::Info,
            "Who sees this scene?",
            Some(&format!(
                "{them} sees it too, and can go back to their own. Or keep it just for you."
            )),
            &[both.as_str(), "Just for you", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            let for_both = match answer.await {
                Ok(0) => true,
                Ok(1) => false,
                _ => return,
            };
            let _gone = this.update(cx, |this, cx| this.set(for_both, cx));
        })
        .detach();
    }

    fn set(&mut self, for_both: bool, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let (chat, frame) = (self.chat, self.frame.bounded());
        let source = self.source.clone();
        run(
            cx,
            move |core| async move {
                match source {
                    Source::Pack { pack, object, .. } => {
                        core.set_chat_scene(chat, Some(pack), object, frame, for_both)
                            .await
                    }
                    Source::Photo(image) => core
                        .scene_from_photo(chat, image, frame, for_both)
                        .await
                        .map(|_| ()),
                }
            },
            |this: &mut Self, done: Result<(), CoreError>, cx| {
                this.busy = false;
                cx.notify();
                match done {
                    Ok(()) => {
                        let _closed = this
                            .window
                            .update(cx, |_, window, cx| overlay::close_sheet(window, cx));
                    }
                    Err(e) => toast::show(format!("Couldn't set the scene: {e}"), cx),
                }
            },
        );
    }

    /// A slider for `which`, from `min` to `max` by `step`, read as percent.
    #[allow(
        clippy::too_many_arguments,
        reason = "a slider's name, range and step, each distinct"
    )]
    fn slider(
        &self,
        which: Slide,
        label: &'static str,
        value: u16,
        (min, max, step): (u16, u16, u16),
        l: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let track = match which {
            Slide::Zoom => Rc::clone(&self.zoom_track),
            Slide::Strength => Rc::clone(&self.strength_track),
        };
        let at = move |position: Point<Pixels>, track: &Rc<Cell<Bounds<Pixels>>>| -> u16 {
            let b = track.get();
            let w = f32::from(b.size.width).max(1.);
            let t = (f32::from(position.x - b.origin.x) / w).clamp(0., 1.);
            let span = f32::from(max - min);
            let raw = f32::from(min) + t * span;
            let stepped = (raw / f32::from(step)).round() * f32::from(step);
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "within the slider's range"
            )]
            let v = stepped.clamp(f32::from(min), f32::from(max)) as u16;
            v
        };
        let fraction = f32::from(value.saturating_sub(min)) / f32::from(max - min).max(1.);
        let (down_track, move_track, paint_track) =
            (Rc::clone(&track), Rc::clone(&track), Rc::clone(&track));
        let busy = self.busy;
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                text(label, dt::font::SMALL, 18., l.p.foreground)
                    .w(px(78.))
                    .flex_none(),
            )
            .child(
                div()
                    .id(label)
                    .role(Role::Slider)
                    .aria_label(label)
                    .aria_numeric_value(f64::from(value))
                    .aria_min_numeric_value(f64::from(min))
                    .aria_max_numeric_value(f64::from(max))
                    .aria_numeric_value_step(f64::from(step))
                    .aria_value(SharedString::from(format!("{value}%")))
                    .focusable()
                    .tab_stop(!busy)
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .relative()
                    .flex_1()
                    .h(px(24.))
                    .rounded_full()
                    .cursor_pointer()
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        let v = match event.keystroke.key.as_str() {
                            "left" | "down" => value.saturating_sub(step).max(min),
                            "right" | "up" => (value + step).min(max),
                            "pageup" => (value + step * 5).min(max),
                            "pagedown" => value.saturating_sub(step * 5).max(min),
                            "home" => min,
                            "end" => max,
                            _ => return,
                        };
                        cx.stop_propagation();
                        this.set_slider(which, v);
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.sliding = Some(which);
                            this.set_slider(which, at(event.position, &down_track));
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                        if event.pressed_button != Some(MouseButton::Left) {
                            if this.sliding.is_some() {
                                this.sliding = None;
                            }
                            return;
                        }
                        if this.sliding == Some(which) {
                            this.set_slider(which, at(event.position, &move_track));
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, _| this.sliding = None),
                    )
                    .child(
                        canvas(
                            move |bounds, _, _| paint_track.set(bounds),
                            |_, (), _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(10.))
                            .h(px(4.))
                            .rounded_full()
                            .bg(c(l.p.muted)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(10.))
                            .h(px(4.))
                            .w(relative(fraction))
                            .rounded_full()
                            .bg(c(l.p.primary)),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(4.))
                            .left(relative(fraction))
                            .ml(px(-8.))
                            .size(px(16.))
                            .rounded_full()
                            .bg(c(l.p.card))
                            .border_1()
                            .border_color(c(l.p.border))
                            .shadow(crate::design::shadow(l.p.foreground, 0.18, 1., 3.)),
                    ),
            )
            .child(
                text(
                    format!("{value}%"),
                    dt::font::SMALL,
                    18.,
                    l.p.muted_foreground,
                )
                .w(px(44.))
                .flex_none()
                .text_right(),
            )
            .into_any_element()
    }
}

impl Render for Framer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let shown = self.shown(cx);
        let size = still(&shown).map(|art| (art.width, art.height));
        let movable = size.is_some();
        let picture = drawn::sample(
            self.chat,
            &shown,
            self.frame,
            CANVAS.0,
            CANVAS.1,
            &mut self.player,
            window,
            cx,
        );
        // The mouse is heard over everything the canvas draws: a live scene plays in a view of
        // the system's, under the window's content.
        let grab = div()
            .id("scene-frame-grab")
            .absolute()
            .inset_0()
            .when(movable, |el| el.cursor(gpui_kit::CursorStyle::OpenHand))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.drag = Some((event.position, this.frame.x, this.frame.y));
                    window.focus(&this.focus, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    this.drag = None;
                    return;
                }
                let (Some((from, x, y)), Some((iw, ih))) = (this.drag, size) else {
                    return;
                };
                let [_, _, dw, dh] = drawn::place(CANVAS.0, CANVAS.1, iw, ih, this.frame);
                let ((x0, x1), (y0, y1)) = this.focus_range(iw, ih);
                let by = event.position - from;
                let moved = |v: u16, d: f32, span: f32, lo: u16, hi: u16| {
                    let v = f32::from(v.clamp(lo, hi)) - d / span.max(1.) * 1000.;
                    #[allow(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "0 to 1000"
                    )]
                    let v = v.clamp(f32::from(lo), f32::from(hi)).round() as u16;
                    v
                };
                this.frame.x = moved(x, f32::from(by.x), dw, x0, x1);
                this.frame.y = moved(y, f32::from(by.y), dh, y0, y1);
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.drag = None),
            )
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let dy = f32::from(event.delta.pixel_delta(px(20.)).y);
                this.set_zoom(f32::from(this.frame.zoom) + dy / 2.);
                cx.stop_propagation();
                cx.notify();
            }))
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| {
                this.set_zoom(f32::from(this.frame.zoom) * (1. + event.delta));
                cx.stop_propagation();
                cx.notify();
            }));
        let canvas_area = div()
            .id("scene-frame")
            .role(Role::Group)
            .aria_label(if movable {
                "The scene. Drag or use the arrow keys to move it, the wheel or plus and minus to zoom."
            } else {
                "The scene"
            })
            .track_focus(&self.focus)
            .tab_stop(true)
            .rounded(px(l.r.card))
            .focus_visible(move |s| s.shadow(ring(l)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                const STEP: i32 = 25;
                match event.keystroke.key.as_str() {
                    "left" => this.nudge(-STEP, 0, cx),
                    "right" => this.nudge(STEP, 0, cx),
                    "up" => this.nudge(0, -STEP, cx),
                    "down" => this.nudge(0, STEP, cx),
                    "+" | "=" => this.set_zoom(f32::from(this.frame.zoom) + 10.),
                    "-" | "_" => this.set_zoom(f32::from(this.frame.zoom) - 10.),
                    // Return on the picture sets it, as the Set button does.
                    "enter" => this.ask_set(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .relative()
            .child(picture)
            .child(grab);

        let zoom = self.slider(Slide::Zoom, "Zoom", self.frame.zoom, (100, 500, 10), l, cx);
        let strength = self.slider(
            Slide::Strength,
            "Visibility",
            u16::from(self.frame.strength),
            (5, 100, 5),
            l,
            cx,
        );
        let busy = self.busy;
        let note = match shown {
            Shown::Unplayable => Some(
                "A moving scene plays on your phones. This computer shows the chat's theme \
                 behind it.",
            ),
            Shown::Failed => Some("This picture isn't on this computer yet."),
            Shown::Ready(_) | Shown::Live(_) | Shown::Loading => None,
        };
        let reduced = !model(cx).read(cx).settings.animations;
        div()
            .px_4()
            .pb_2()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().flex().justify_center().child(canvas_area))
            .children(note.map(|n| footnote(n, l).mx_0()))
            .child(zoom)
            .child(strength)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        button("scene-reset", "Reset")
                            .ghost()
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.frame = this.reset;
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .when(busy, |el| el.child(spinner(16., l, reduced)))
                    .child(
                        button("scene-cancel", "Cancel")
                            .ghost()
                            .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
                    )
                    .child(
                        button("scene-set", if busy { "Setting…" } else { "Set" })
                            .primary()
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| this.ask_set(window, cx))),
                    ),
            )
    }
}
