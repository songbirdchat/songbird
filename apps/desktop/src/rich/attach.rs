//! The attach menu and sending files.
//!
//! On a desktop the menu is the platform's kind of menu at the attach button: Photos and
//! videos, Document, View once, Location, Contact, Poll, Event, Sticker. Files come from the
//! system's own dialog, a drop or a paste, and every way leads to the same sheet: what will be
//! sent (each file's name, kind and size, or why it can't go), a caption, "HD" for photos and
//! "View once" for a single photo or video, then Send. Previews and edits stay local. A
//! photo is turned upright, scaled (unless HD) and written again, so no camera metadata leaves.

mod clips;

use super::video_editor;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, ObjectFit, PathPromptOptions, Pixels, Point,
    RenderImage, Role, SharedString, Window, div, img, prelude::*, px,
};
use image::Frame;
use songbird_design_tokens as dt;
use songbird_session::{MAX_ALBUM, MAX_FILE, OutgoingFile};

use super::files::{self, Picked};
use crate::core::model::{model, send};
use crate::design::{Icon, button, c, field, footnote, icon, look, overlay, row, text, toast};

/// The most documents sent at once.
const MAX_DOCUMENTS: usize = 10;

/// Opens the attach menu for `chat` at `at`.
pub fn menu(
    chat: songbird_session::SendTarget,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let items = vec![
        overlay::item("Photos and videos", move |window, cx| {
            pick(chat, Kind::Media, window, cx)
        })
        .icon(Icon::Image),
        overlay::item("Document", move |window, cx| {
            pick(chat, Kind::Documents, window, cx)
        })
        .icon(Icon::File),
        overlay::item("View once", move |window, cx| {
            pick(chat, Kind::Once, window, cx)
        })
        .icon(Icon::Eye),
        overlay::item("Location", move |window, cx| {
            super::locate::open(chat, window, cx)
        })
        .icon(Icon::MapPin)
        .rule(),
        overlay::item("Contact", move |window, cx| {
            super::compose::contact(chat, window, cx)
        })
        .icon(Icon::Contact),
        overlay::item("Poll", move |window, cx| {
            super::compose::poll(chat, window, cx)
        })
        .icon(Icon::Poll),
        overlay::item("Event", move |window, cx| {
            super::compose::event(chat, window, cx)
        })
        .icon(Icon::Calendar),
        overlay::item("Sticker", move |window, cx| {
            super::picker::open(
                chat,
                super::picker::Tab::Stickers,
                Point::default(),
                window,
                cx,
            )
        })
        .icon(Icon::Sticker),
    ];
    // Above the button, clear of it: the composer sits at the window's foot. `at` is the
    // button's middle; the menu is about 290 points tall.
    let above = at - gpui_kit::point(px(0.), px(290. + 22. + 8.));
    overlay::menu(above, items, window, cx);
}

/// What the system's dialog is opened for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Media,
    Documents,
    Once,
}

/// Opens the system's file dialog, then the sheet with what was chosen.
fn pick(chat: songbird_session::SendTarget, kind: Kind, window: &mut Window, cx: &mut App) {
    let asked = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: kind != Kind::Once,
        prompt: Some("Choose".into()),
    });
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = asked.await else {
            return;
        };
        let _gone = handle.update(cx, |_, window, cx| stage(chat, paths, kind, window, cx));
    })
    .detach();
}

/// Sends files dropped on or pasted into `chat`: the same sheet, pictures as photos.
pub fn send_files(
    chat: songbird_session::SendTarget,
    paths: Vec<PathBuf>,
    window: &mut Window,
    cx: &mut App,
) {
    if paths.is_empty() {
        return;
    }
    stage(chat, paths, Kind::Media, window, cx);
}

/// What the sheet holds.
struct Stage {
    chat: songbird_session::SendTarget,
    picked: Vec<Picked>,
    previews: HashMap<usize, Arc<RenderImage>>,
    caption: Entity<InputState>,
    hd: bool,
    once: bool,
    documents: bool,
    /// More files were chosen than go at once; the rest are left out.
    left_out: usize,
    sending: bool,
    opening: bool,
    editor: Option<Entity<video_editor::Editor>>,
    // The order of the file list is fixed for the lifetime of the sheet.
    edited: HashMap<usize, Arc<Vec<u8>>>,
}

/// Keep the file picker, switch and send path on the same eligibility rule.
/// The session does not allow animated GIFs as view-once messages.
fn eligible_once(picked: &[Picked]) -> bool {
    matches!(picked, [p] if p.refused.is_none() && (p.is_video() || still(p)))
}

fn still(p: &Picked) -> bool {
    p.is_picture() && p.mime != "image/gif"
}

fn stage(
    chat: songbird_session::SendTarget,
    paths: Vec<PathBuf>,
    kind: Kind,
    window: &mut Window,
    cx: &mut App,
) {
    let documents = kind == Kind::Documents;
    let most = if documents { MAX_DOCUMENTS } else { MAX_ALBUM };
    let left_out = paths.len().saturating_sub(most);
    let picked: Vec<Picked> = paths.into_iter().take(most).map(Picked::of).collect();
    if kind == Kind::Once && !eligible_once(&picked) {
        let detail = picked.first().and_then(|p| p.refused.as_ref()).map_or_else(
            || {
                "Choose one photo or video. GIFs and documents can't be sent with View once."
                    .to_owned()
            },
            files::Refused::words,
        );
        overlay::tell("Can't send with View once", &detail, window, cx);
        return;
    }
    let hd = model(cx).read(cx).settings.hd_uploads;
    let title = model(cx)
        .read(cx)
        .chat(chat.chat())
        .map(|c| c.title.clone())
        .unwrap_or_default();
    let width = if picked.iter().any(|p| clips::editable(p, documents)) {
        624.
    } else {
        480.
    };
    let view = cx.new(|cx| {
        let caption = cx.new(|cx| InputState::new(window, cx).placeholder("Add a caption"));
        cx.subscribe_in(
            &caption,
            window,
            |this: &mut Stage, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.send(window, cx);
                }
            },
        )
        .detach();
        // Small previews of the pictures, made off the main thread.
        for (i, p) in picked.iter().enumerate() {
            if p.is_picture() && p.refused.is_none() {
                let path = p.path.clone();
                cx.spawn(async move |this, cx| {
                    let preview = cx
                        .background_executor()
                        .spawn(async move { thumbnail(&path) })
                        .await;
                    if let Some(preview) = preview {
                        let _gone = this.update(cx, |this: &mut Stage, cx| {
                            this.previews.insert(i, preview);
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
        }
        let once = kind == Kind::Once;
        Stage {
            chat,
            picked,
            previews: HashMap::new(),
            caption,
            hd,
            once,
            documents,
            left_out,
            sending: false,
            opening: false,
            editor: None,
            edited: HashMap::new(),
        }
    });
    let focus = view.read(cx).caption.clone();
    let heading = if title.is_empty() {
        "Send".to_owned()
    } else {
        format!("Send to {title}")
    };
    overlay::sheet_wide(heading, view.into(), width, window, cx);
    if kind != Kind::Once {
        focus.update(cx, |state, cx| state.focus(window, cx));
    }
}

/// A picture on disk as a preview 96 pixels a side.
fn thumbnail(path: &std::path::Path) -> Option<Arc<RenderImage>> {
    let meta = std::fs::metadata(path).ok()?;
    if usize::try_from(meta.len()).map_or(true, |n| n > MAX_FILE) {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    small_preview(&bytes)
}
fn small_preview(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let picture = files::upright(bytes)?.thumbnail(96, 96);
    let mut pixels = picture.into_rgba8();
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

impl Stage {
    fn sendable(&self) -> impl Iterator<Item = &Picked> {
        self.picked.iter().filter(|p| p.refused.is_none())
    }

    fn pictures(&self) -> bool {
        !self.documents && self.sendable().any(still)
    }

    /// One photo or video, the only thing that can be sent to be seen once.
    fn can_be_once(&self) -> bool {
        !self.documents && eligible_once(&self.picked)
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() || self.opening {
            return;
        }
        let chosen: Vec<_> = self
            .picked
            .iter()
            .enumerate()
            .filter(|(_, p)| p.refused.is_none())
            .map(|(i, p)| (p.clone(), self.edited.get(&i).cloned()))
            .collect();
        if chosen.is_empty() || self.sending || (self.once && !self.can_be_once()) {
            return;
        }
        self.sending = true;
        cx.notify();
        let (chat, hd, documents) = (self.chat, self.hd, self.documents);
        let once = self.once;
        let caption = self.caption.read(cx).value().trim().to_owned();
        overlay::close_sheet(window, cx);
        cx.spawn(async move |_, cx| {
            let prepared: Vec<OutgoingFile> = cx
                .background_executor()
                .spawn(async move {
                    chosen
                        .into_iter()
                        .map(|(p, clip)| clips::prepare(&p, clip, hd, documents))
                        .collect::<Option<Vec<_>>>()
                        .unwrap_or_default()
                })
                .await;
            cx.update(|cx| {
                if prepared.is_empty() {
                    toast::show("Couldn't read the files.", cx);
                    return;
                }
                if once {
                    let file = prepared.into_iter().next().unwrap_or_default();
                    send(
                        cx,
                        move |core| async move { core.send_view_once(chat, file).await },
                        |sent, cx| {
                            if let Err(e) = sent {
                                log::warn!("view once: {e}");
                                toast::show("Couldn't send it.", cx);
                            }
                        },
                    );
                } else {
                    send(
                        cx,
                        move |core| async move { core.send_files(chat, prepared, caption).await },
                        |sent, cx| {
                            if let Err(e) = sent {
                                log::warn!("send files: {e}");
                                toast::show("Couldn't send the files.", cx);
                            }
                        },
                    );
                }
            });
        })
        .detach();
    }
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        if let Some(editor) = &self.editor {
            return div().px_4().child(editor.clone());
        }
        let count = self.picked.len();
        let rows = self.picked.iter().enumerate().map(|(i, p)| {
            let lead = match self.previews.get(&i) {
                Some(preview) => div()
                    .size(px(44.))
                    .flex_none()
                    .rounded(px(l.r.small))
                    .overflow_hidden()
                    .child(
                        img(Arc::clone(preview))
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                    .into_any_element(),
                None => div()
                    .size(px(44.))
                    .flex_none()
                    .rounded(px(l.r.small))
                    .bg(c(l.p.muted))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(
                        if p.is_video() {
                            Icon::Video
                        } else if p.is_picture() {
                            Icon::Image
                        } else {
                            Icon::File
                        },
                        20.,
                        l.p.muted_foreground,
                    ))
                    .into_any_element(),
            };
            let (under, bad) = match &p.refused {
                Some(why) => (why.words(), true),
                None => {
                    let as_what = if self.documents {
                        "Document".to_owned()
                    } else if self.edited.contains_key(&i) {
                        "Edited video".to_owned()
                    } else if p.mime == "image/gif" {
                        "GIF".to_owned()
                    } else if p.is_picture() {
                        if self.hd {
                            "Photo, HD".to_owned()
                        } else {
                            "Photo".to_owned()
                        }
                    } else {
                        files::kind(p.mime, &p.name)
                    };
                    (format!("{as_what} · {}", files::size_label(p.size)), false)
                }
            };
            let spoken = format!("{}, {under}", p.name);
            div()
                .id(("staged", i))
                .role(Role::ListItem)
                .aria_label(SharedString::from(spoken))
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .flex()
                .items_center()
                .gap_3()
                .py_1()
                .child(lead)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(
                            text(p.name.clone(), dt::font::BODY_DESKTOP, 20., l.p.foreground)
                                .truncate(),
                        )
                        .child(text(
                            under,
                            dt::font::SMALL,
                            18.,
                            if bad {
                                l.p.destructive
                            } else {
                                l.p.muted_foreground
                            },
                        )),
                )
                .when(clips::editable(p, self.documents), |row| {
                    row.child(
                        button(("edit-video", i), "Edit video")
                            .small()
                            .outline()
                            .spoken(format!("Edit video {}", p.name))
                            .disabled(self.opening || self.sending)
                            .on_click(
                                cx.listener(move |v, _, window, cx| v.edit_video(i, window, cx)),
                            ),
                    )
                })
                .into_any_element()
        });
        let ready = self.sendable().count();
        let send_label = match (ready, self.once) {
            (_, true) => "Send to view once".to_owned(),
            (0, _) => "Nothing to send".to_owned(),
            (1, _) => "Send".to_owned(),
            (n, _) => format!("Send {n}"),
        };
        let mut options: Vec<gpui_kit::AnyElement> = Vec::new();
        if self.pictures() && !self.once {
            options.push(
                row("stage-hd", "HD")
                    .subtitle("Send photos at full size. Standard ones are up to 1600 pixels.")
                    .switch(self.hd)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.hd = !this.hd;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        if self.can_be_once() {
            options.push(
                row("stage-once", "View once")
                    .subtitle("They can open it one time. It isn't kept on this computer.")
                    .switch(self.once)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.once = !this.once;
                        if this.once {
                            overlay::focus_sheet(window, cx);
                        } else {
                            this.caption.update(cx, |state, cx| state.focus(window, cx));
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        div()
            .px_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .id("staged-files")
                    .role(Role::List)
                    .aria_label("Files to send")
                    .flex()
                    .flex_col()
                    .child(div().flex().flex_col().children(rows)),
            )
            .when(self.left_out > 0, |el| {
                let most = if self.documents {
                    MAX_DOCUMENTS
                } else {
                    MAX_ALBUM
                };
                el.child(crate::design::said(
                    format!(
                        "Only {most} go at once: {} more were left out.",
                        self.left_out
                    ),
                    dt::font::SMALL,
                    18.,
                    l.p.destructive,
                ))
            })
            .when(!self.once, |el| {
                el.child(field(&self.caption, "Caption", l))
            })
            .when(!options.is_empty(), |el| {
                el.child(crate::design::group(options, crate::design::INSET_PLAIN, l).mx_0())
            })
            .child(footnote("Files and photos are end-to-end encrypted too.", l).mx_0())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        button("stage-cancel", "Cancel")
                            .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
                    )
                    .child(
                        button("stage-send", send_label)
                            .primary()
                            .disabled(
                                ready == 0
                                    || self.opening
                                    || self.sending
                                    || (self.once && !self.can_be_once()),
                            )
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picked(name: &str) -> Picked {
        Picked {
            path: name.into(),
            name: name.into(),
            size: 12,
            mime: files::mime_of(name),
            refused: None,
        }
    }

    #[test]
    fn view_once_requires_exactly_one_available_non_gif_visual() {
        for name in ["photo.jpg", "still.PNG", "video.mov", "clip.mp4"] {
            assert!(eligible_once(&[picked(name)]));
        }
        for name in ["animated.GIF", "notes.txt", "file.pdf", "song.mp3"] {
            assert!(!eligible_once(&[picked(name)]));
        }
        let mut missing = picked("photo.jpg");
        missing.refused = Some(files::Refused::Unreadable);
        assert!(!eligible_once(&[missing]));
        assert!(!eligible_once(&[]));
        assert!(!eligible_once(&[picked("photo.png"), picked("other.jpg")]));
    }
}
