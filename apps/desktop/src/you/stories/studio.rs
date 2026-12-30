//! The same canvas renders drafts, the final review and opened stories.
//! Palette and type indices follow the mobile story format.
use super::{Step, Stories, available, photo};
use crate::core::model::run;
use crate::design::{
    Icon, Look, button, c, caption, field, icon, icon_btn, look, overlay, ring, text, time::now_ms,
    title, toast, toggled,
};
use crate::you::parts::pill;
use gpui_kit::component::input::Textarea;
use gpui_kit::{
    Context, Div, Focusable, FontWeight, ImageSource, KeyDownEvent, ObjectFit, RenderImage, Role,
    Window, div, img, linear_color_stop, linear_gradient, prelude::*, px, rgb,
};
use std::{collections::BTreeSet, sync::Arc};

const THEMES: [(&str, u32, u32); 12] = [
    ("Indigo", 0x6868ec, 0x151336),
    ("Violet", 0x9953ce, 0x251133),
    ("Rose", 0xe34889, 0x43102c),
    ("Red", 0xec5b54, 0x431525),
    ("Orange", 0xf1913e, 0x46200d),
    ("Cocoa", 0xb38468, 0x2d1f1b),
    ("Green", 0x3eb77a, 0x10352b),
    ("Teal", 0x36b1aa, 0x0d2937),
    ("Sky", 0x45b2de, 0x112545),
    ("Blue", 0x3288ef, 0x151f54),
    ("Slate", 0x828697, 0x171820),
    ("Black", 0x28282a, 0x030304),
];
const FONTS: [&str; 4] = ["Round", "Serif", "Mono", "Classic"];
const LIMIT: usize = 1024;
type Person = ([u8; 16], String);

fn gradient(i: usize) -> gpui_kit::Background {
    let (_, a, b) = THEMES[i % THEMES.len()];
    linear_gradient(
        155.,
        linear_color_stop(rgb(a), 0.),
        linear_color_stop(rgb(b), 1.),
    )
}
fn style(el: Div, font: usize) -> Div {
    match font {
        0 => el
            .font_weight(FontWeight::BOLD)
            .when(cfg!(target_os = "macos"), |e| {
                e.font_family("Arial Rounded MT Bold")
            }),
        1 => el.font_family(if cfg!(target_os = "linux") {
            "DejaVu Serif"
        } else {
            "Georgia"
        }),
        2 => el.font_family(if cfg!(target_os = "macos") {
            "Menlo"
        } else if cfg!(target_os = "windows") {
            "Consolas"
        } else {
            "DejaVu Sans Mono"
        }),
        _ => el.font_weight(FontWeight::MEDIUM),
    }
}
fn width(window: &Window) -> (f32, bool) {
    let size = window.viewport_size();
    let w = f32::from(size.width);
    let narrow = w < 510.;
    let by_height = (f32::from(size.height) - 145.) * 9. / 16.;
    let max = if narrow {
        160.
    } else {
        (w - 440.).clamp(130., 314.)
    };
    (by_height.clamp(126., max), narrow)
}
/// A story's frame drawn small: its picture, or its colors.
pub(super) fn small(w: f32, palette: Option<usize>, photo: Option<Arc<RenderImage>>) -> Div {
    div()
        .relative()
        .w(px(w))
        .h(px(w * 16. / 9.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(12.))
        .overflow_hidden()
        .bg(palette.map_or_else(|| gpui_kit::rgba(0x8080_8030).into(), gradient))
        .when_some(photo, |el, p| {
            el.child(
                img(ImageSource::Render(p))
                    .size_full()
                    .rounded(px(12.))
                    .object_fit(ObjectFit::Cover),
            )
        })
}

/// A story's words, drawn small.
pub(super) fn small_words(words: &str, font: usize) -> Div {
    style(div(), font)
        .w_full()
        .px(px(5.))
        .text_center()
        .text_color(rgb(0xffffff))
        .text_size(px(9.))
        .line_height(px(11.))
        .line_clamp(7)
        .child(words.to_owned())
}

fn canvas(
    w: f32,
    palette: usize,
    font: usize,
    words: &str,
    photo: Option<Arc<RenderImage>>,
) -> Div {
    let h = w * 16. / 9.;
    let count = words.chars().count();
    let size = (w * match count {
        0..=45 => 0.098,
        46..=110 => 0.078,
        _ => 0.058,
    })
    .clamp(13., 31.);
    let media_h = if words.is_empty() { h } else { h * 0.60 };
    let text_h = if photo.is_some() {
        h - media_h - 16.
    } else {
        h - 32.
    };
    div()
        .w(px(w))
        .h(px(h))
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .rounded(px(18.))
        .overflow_hidden()
        .bg(gradient(palette))
        .when_some(photo, |el, p| {
            // As large as fits, at its own shape, so its corners can be round.
            let size = p.size(0);
            let shape = size.width.0.max(1) as f32 / size.height.0.max(1) as f32;
            let fit = w.min(media_h * shape);
            el.child(
                img(ImageSource::Render(p))
                    .w(px(fit))
                    .h(px(fit / shape))
                    .rounded(px(if words.is_empty() { 18. } else { 12. }))
                    .flex_none()
                    .object_fit(ObjectFit::Contain),
            )
        })
        .when(!words.is_empty(), |el| {
            el.child(
                div()
                    .id("story-caption")
                    .role(Role::Label)
                    .aria_label(words.to_owned())
                    .w_full()
                    .max_h(px(text_h))
                    .overflow_y_scroll()
                    .px_3()
                    .child(
                        style(div(), font)
                            .text_center()
                            .text_color(rgb(0xffffff))
                            .text_size(px(size))
                            .line_height(px(size * 1.22))
                            .child(words.to_owned()),
                    ),
            )
        })
}
fn fits(s: &str, photo: bool) -> bool {
    s.len() <= LIMIT && (photo || !s.trim().is_empty())
}

// The store returns chronological frames. Never let a new post change
// the identity of the frame being viewed, or advance into a different audience.
/// "5h left", "12m left".
fn left(end: u64, now: u64) -> String {
    let minutes = (end.saturating_sub(now) / 60_000).max(1);
    if minutes >= 60 {
        format!("{}h left", minutes / 60)
    } else {
        format!("{minutes}m left")
    }
}

fn sequence(
    frames: &[super::Item],
    author: [u8; 16],
    now: u64,
) -> impl Iterator<Item = &super::Item> {
    frames
        .iter()
        .filter(move |f| f.author == author && f.end > now)
}

/// Where watching someone's posts begins: at the first one not seen yet, or, once all are,
/// at the oldest.
fn first(frames: &[super::Item], author: [u8; 16], now: u64) -> Option<&super::Item> {
    sequence(frames, author, now)
        .find(|f| !f.seen)
        .or_else(|| sequence(frames, author, now).next())
}

impl Stories {
    fn step_story(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some((author, id)) = self.viewing else {
            return;
        };
        let now = now_ms();
        let app = self.model.read(cx);
        let mut previous = None;
        let mut next = false;
        let mut target = None;
        for f in sequence(&self.frames, author, now) {
            if next {
                target = Some(f);
                break;
            }
            if f.id == id {
                if !forward {
                    target = previous;
                    break;
                }
                next = true;
            }
            previous = Some(f);
        }
        if let Some(frame) = target
            && frame.label(app.me(), app.chat(author), now).is_some()
        {
            let mime = frame.mime.clone();
            self.play(author, frame.id, &mime, cx);
        }
    }

    fn remove_current(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((author, id)) = self.viewing else {
            return;
        };
        let target = cx.entity().downgrade();
        overlay::confirm(
            "Delete this story?",
            "This removes the post from your story and asks recipients to remove it. Saved copies may remain.",
            "Delete",
            window,
            cx,
            move |_, cx| {
                let _gone = target.update(cx, |v, cx| {
                    if v.busy
                        || v.viewing != Some((author, id))
                        || v.model.read(cx).me() != Some(author)
                        || crate::lock::is_locked(cx)
                    {
                        return;
                    }
                    v.busy = true;
                    cx.notify();
                    run(
                        cx,
                        move |core| async move { core.delete_story(id).await },
                        |v, result, cx| {
                            v.busy = false;
                            match result {
                                Ok(0) => toast::show("Story deleted", cx),
                                Ok(_) => toast::show(
                                    "Story deleted. Some recipients may still see it.",
                                    cx,
                                ),
                                Err(_) => toast::show("Couldn’t delete this story", cx),
                            }
                            v.clear(cx);
                            v.refresh(cx);
                        },
                    );
                });
            },
        );
    }

    fn go(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.step = step;
        // The previous field disappears. Move focus inside the sheet so that
        // Escape, Tab and typing never reach the chat underneath.
        match step {
            Step::Preview => window.focus(&self.focus, cx),
            Step::Create => self.words.update(cx, |field, cx| field.focus(window, cx)),
            Step::Audience => self.search.update(cx, |field, cx| field.focus(window, cx)),
        }
        cx.notify();
    }

    fn feed(&self, l: Look, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let mut row = div()
            .id("stories-feed")
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_2()
            .overflow_x_scroll();
        let now = now_ms();
        let mut counts = std::collections::BTreeMap::new();
        for f in self.frames.iter().filter(|f| f.end > now) {
            *counts.entry(f.author).or_insert(0usize) += 1;
        }
        let mut empty = true;
        for (i, f) in self.frames.iter().enumerate().rev() {
            let app = self.model.read(cx);
            let author = f.author;
            if Some(author) == app.me() {
                continue;
            }
            let Some(name) = f.label(app.me(), app.chat(author), now) else {
                continue;
            };
            let Some(count) = counts.remove(&author) else {
                continue;
            };
            let name = name.to_owned();
            let unseen = sequence(&self.frames, author, now).any(|f| !f.seen);
            empty = false;
            let face = crate::design::avatar::avatar(author, &name, 38., l, cx);
            row = row.child(
                div()
                    .id(("story", i))
                    .role(Role::Button)
                    .aria_label(if count == 1 {
                        format!("{name} · Open story")
                    } else {
                        format!("{name} · Open {count} stories")
                    })
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .w(px(78.))
                    .cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .child(
                        div()
                            .p(px(3.))
                            .rounded_full()
                            .border_2()
                            .border_color(c(if unseen { l.p.primary } else { l.p.border }))
                            .child(face),
                    )
                    .child(div().max_w_full().truncate().child(caption(name, l)))
                    .on_click(cx.listener(move |v, _, window, cx| {
                        if v.busy {
                            return;
                        }
                        window.focus(&v.focus, cx);
                        let start = first(&v.frames, author, now_ms());
                        if let Some((id, mime)) = start.map(|f| (f.id, f.mime.clone())) {
                            v.play(author, id, &mime, cx);
                        }
                    })),
            );
        }
        row.when(empty, |el| el.child(caption("No new stories", l)))
    }

    fn ready_to_view(&self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.receipt_pending
            || !window.is_window_active()
            || crate::lock::is_locked(cx)
            || self.enabled != Some(true)
        {
            return false;
        }
        let app = self.model.read(cx);
        self.frames.iter().any(|f| {
            self.viewing == Some((f.author, f.id))
                && f.label(app.me(), app.chat(f.author), now_ms()).is_some()
                && f.reportable(
                    app.me(),
                    self.photo.is_some()
                        || self.playing.is_some()
                        || self
                            .motion
                            .as_ref()
                            .is_some_and(|motion| motion.read(cx).advanced),
                )
        })
    }

    fn opened(&mut self, window: &mut Window, l: Look, cx: &mut Context<Self>) -> Option<Div> {
        let (author, id) = self.viewing?;
        let app = self.model.read(cx);
        let f = self
            .frames
            .iter()
            .find(|f| f.id == id && f.author == author)?;
        let name = f.label(app.me(), app.chat(author), now_ms())?.to_owned();
        let mine = app.me() == Some(author);
        let now = now_ms();
        let index = sequence(&self.frames, author, now).position(|item| item.id == id)?;
        let count = sequence(&self.frames, author, now).count();
        let pending = self.busy;
        let motion = self.motion.as_ref().map(|m| m.read(cx));
        let status = if f.mime.is_empty() || self.photo.is_some() {
            None
        } else if pending {
            Some("Loading story…")
        } else if self.playing.is_some() {
            Some("Playing audio")
        } else if let Some(m) = motion {
            Some(if m.failed {
                "Video preview unavailable"
            } else {
                "Silent preview"
            })
        } else {
            Some("Media unavailable")
        };
        let w = (f32::from(window.viewport_size().width) - 90.)
            .clamp(120., 348.)
            .min(
                ((f32::from(window.viewport_size().height)
                    - if motion.is_some() { 466. } else { 413. })
                    * 9.
                    / 16.)
                    .max(124.),
            );
        let content = canvas(
            w,
            f.palette,
            f.font,
            &f.text,
            motion
                .map(|m| m.frame.clone())
                .or_else(|| self.photo.clone()),
        );
        let playing = motion.map(|m| m.playing);
        let interactions = self.interactions(f, mine, l, window, cx);
        // Desktop advances manually. Keep each segment tied to its frame.
        let tracks = div().flex().w(px(w)).gap_1().children((0..count).map(|i| {
            div().flex_1().h(px(3.)).rounded_full().bg(c(if i <= index {
                l.p.primary
            } else {
                l.p.border
            }))
        }));
        // A click alone is insufficient. Re-check the active window, lock,
        // frame and contact once the ready artwork has had a frame to draw.
        if self.ready_to_view(window, cx) {
            cx.on_next_frame(window, move |v, window, cx| {
                if v.viewing == Some((author, id)) && v.ready_to_view(window, cx) {
                    v.receipt_pending = false;
                    if let Some(f) = v
                        .frames
                        .iter_mut()
                        .find(|f| (f.author, f.id) == (author, id))
                    {
                        f.seen = true;
                    }
                    run(
                        cx,
                        move |core| async move { core.view_story(author, id).await },
                        |_, _, _| {},
                    );
                }
            });
        }
        Some(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .child(tracks)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .when(count > 1, |el| {
                            el.child(
                                icon_btn("story-prev", Icon::ArrowLeft, "Previous story")
                                    .disabled(pending || index == 0)
                                    .on_click(cx.listener(|v, _, _, cx| v.step_story(false, cx))),
                            )
                        })
                        .child(title(name, l))
                        .when(count > 1, |el| {
                            el.child(caption(format!("{} of {count}", index + 1), l))
                                .child(
                                    icon_btn("story-next-frame", Icon::ChevronRight, "Next story")
                                        .disabled(pending || index + 1 >= count)
                                        .on_click(
                                            cx.listener(|v, _, _, cx| v.step_story(true, cx)),
                                        ),
                                )
                        })
                        .child(caption(left(f.end, now), l))
                        .when(!mine, |el| el.child(self.author_menu(author, cx)))
                        .when(mine, |el| {
                            el.child(
                                icon_btn("story-delete", Icon::Trash, "Delete this story")
                                    .disabled(pending)
                                    .on_click(
                                        cx.listener(|v, _, window, cx| {
                                            v.remove_current(window, cx)
                                        }),
                                    ),
                            )
                        }),
                )
                .child(content)
                .when_some(playing, |el, playing| {
                    el.child(
                        button(
                            "story-play",
                            if playing { "Pause video" } else { "Play video" },
                        )
                        .small()
                        .icon(if playing { Icon::Pause } else { Icon::Play })
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(m) = &v.motion {
                                m.update(cx, |m, cx| m.toggle(cx));
                            }
                        })),
                    )
                })
                .when_some(status, |el, s| el.child(caption(s, l)))
                .child(interactions)
                .child(
                    button("close-story", "Back to stories")
                        .icon(Icon::ArrowLeft)
                        .ghost()
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.clear(cx);
                            cx.notify();
                        })),
                ),
        )
    }

    fn create(&self, l: Look, compact: bool, cx: &mut Context<Self>) -> Div {
        let s = self.words.read(cx).value();
        let has_photo = self.preview.is_some() && !self.video_draft;
        let mut swatches = div().flex().flex_wrap().gap_1();
        for (i, (name, _, _)) in THEMES.iter().enumerate() {
            let selected = self.palette == i;
            swatches = swatches.child(
                div()
                    .id(("story-color", i))
                    .size(px(if compact { 24. } else { 28. }))
                    .flex_none()
                    .focusable()
                    .tab_stop(true)
                    .role(Role::RadioButton)
                    .aria_label(format!("{name} background"))
                    .aria_toggled(toggled(selected))
                    .cursor_pointer()
                    .rounded_full()
                    .bg(gradient(i))
                    .flex()
                    .justify_center()
                    .items_center()
                    .hover(|s| s.opacity(0.82))
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .when(selected, |el| {
                        el.child(
                            gpui_kit::svg()
                                .path(Icon::Check.path())
                                .size(px(18.))
                                .text_color(rgb(0xffffff)),
                        )
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.palette = i;
                        cx.notify();
                    })),
            );
        }
        let mut fonts = div().flex().flex_wrap().gap_1();
        for (i, name) in FONTS.iter().enumerate() {
            fonts = fonts.child(pill(
                ("story-font", i),
                *name,
                Some(style(div(), i).child("Aa").into_any_element()),
                self.font == i,
                l,
                cx.listener(move |v, _, _, cx| {
                    v.font = i;
                    cx.notify();
                }),
            ));
        }
        let mut media = div().flex().flex_wrap().items_center().gap_1().child(
            button(
                "story-photo",
                if has_photo {
                    "Replace photo"
                } else {
                    "Add photo"
                },
            )
            .icon(Icon::Image)
            .small()
            .outline()
            .disabled(self.busy)
            .on_click(cx.listener(|v, _, _, cx| v.choose(cx))),
        );
        media = media.child(
            button(
                "story-video",
                if self.video_draft {
                    "Replace video"
                } else {
                    "Add video"
                },
            )
            .icon(Icon::Video)
            .small()
            .outline()
            .disabled(self.busy)
            .on_click(cx.listener(|v, _, window, cx| v.choose_video(window, cx))),
        );
        if self.video_draft {
            media = media.child(
                icon_btn("edit-video-story", Icon::Edit, "Edit video")
                    .disabled(self.busy)
                    .on_click(
                        cx.listener(|v, _, window, cx| v.edit_video(v.draft.clone(), window, cx)),
                    ),
            );
        }
        if self.preview.is_some() {
            media = media.child(
                icon_btn(
                    "remove-photo",
                    Icon::Trash,
                    if self.video_draft {
                        "Remove video"
                    } else {
                        "Remove photo"
                    },
                )
                .disabled(self.busy)
                .on_click(cx.listener(|v, _, _, cx| {
                    v.remove_media();
                    cx.notify();
                })),
            );
        }
        let mut additions = div().flex().flex_wrap().items_center().gap_1();
        if has_photo {
            for (i, (glyph, name, _, _)) in photo::STAMPS.iter().enumerate() {
                let chosen = self.stamp.is_some_and(|(index, _)| i == index);
                let corner = self.stamp.map_or(1, |(_, corner)| corner);
                additions = additions.child(
                    icon_btn(("stamp", i), *glyph, format!("{name} sticker"))
                        .selected(chosen)
                        .disabled(self.busy)
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.decorate(v.framing, (!chosen).then_some((i, corner)), cx)
                        })),
                );
            }
            if let Some((i, corner)) = self.stamp {
                additions = additions.child(
                    button("move-stamp", "Move")
                        .small()
                        .ghost()
                        .icon(Icon::FlipCamera)
                        .spoken("Move sticker to next corner")
                        .disabled(self.busy)
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.decorate(v.framing, Some((i, (corner + 1) % 4)), cx)
                        })),
                );
                additions = additions.child(
                    icon_btn("clear-stamp", Icon::Close, "Remove sticker")
                        .disabled(self.busy)
                        .on_click(cx.listener(|v, _, _, cx| v.decorate(v.framing, None, cx))),
                );
            }
        } else {
            for (i, ch) in ["✨", "💜", "🌿", "🫶", "☀️", "🔥", "🥳", "🌊"]
                .into_iter()
                .enumerate()
            {
                additions = additions.child(button(("emoji", i), ch).ghost().small().on_click(
                    cx.listener(move |v, _, window, cx| {
                        v.words.update(cx, |field, cx| {
                            field.insert(ch.to_owned(), window, cx);
                            field.focus(window, cx);
                        });
                    }),
                ));
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(px(if compact { 6. } else { 12. }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap_1()
                    .child(title("New story", l))
                    .child(media),
            )
            .child(
                div()
                    .bg(c(l.p.card))
                    .border_1()
                    .border_color(c(l.p.input))
                    .rounded(px(l.r.control))
                    .text_size(px(16.))
                    .min_h(px(68.))
                    .p_2()
                    .child(
                        Textarea::new(&self.words)
                            .appearance(false)
                            .aria_label("Story text"),
                    ),
            )
            .when(s.len() > LIMIT * 3 / 4, |el| {
                el.child(text(
                    format!("{} / {LIMIT} bytes", s.len()),
                    12.,
                    16.,
                    if s.len() > LIMIT {
                        l.p.destructive
                    } else {
                        l.p.muted_foreground
                    },
                ))
            })
            .when(has_photo, |el| {
                let fill = self.framing != photo::Framing::Fit;
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(caption("Framing", l))
                        .child(pill(
                            "fit",
                            "Fit",
                            Some(icon(Icon::Minimize, 14., l.p.foreground).into_any_element()),
                            !fill,
                            l,
                            cx.listener(|v, _, _, cx| {
                                v.decorate(photo::Framing::Fit, v.stamp, cx);
                            }),
                        ))
                        .child(pill(
                            "fill",
                            "Fill",
                            Some(icon(Icon::Maximize, 14., l.p.foreground).into_any_element()),
                            fill,
                            l,
                            cx.listener(|v, _, _, cx| {
                                let target = photo::Framing::fill(&v.words.read(cx).value());
                                v.decorate(target, v.stamp, cx);
                            }),
                        )),
                )
            })
            .child(caption(
                if has_photo { "Photo stickers" } else { "Emoji" },
                l,
            ))
            .child(additions)
            .child(caption("Type style", l))
            .child(fonts)
            .child(caption("Background", l))
            .child(swatches)
            .child(
                button("story-next", "Choose audience")
                    .primary()
                    .full()
                    .icon(Icon::Users)
                    .disabled(self.busy || !fits(&s, self.preview.is_some()))
                    .on_click(cx.listener(|v, _, window, cx| v.go(Step::Audience, window, cx))),
            )
            .child(
                div()
                    .flex()
                    .justify_center()
                    .items_center()
                    .gap_1()
                    .child(icon(Icon::Lock, 13., l.p.muted_foreground))
                    .child(caption("Private for 24 hours", l)),
            )
    }

    fn audience(&self, people: &[Person], l: Look, cx: &mut Context<Self>) -> Div {
        let app = self.model.read(cx);
        let me = app.me();
        let visible: BTreeSet<_> = people.iter().map(|(id, _)| *id).collect();
        let mut lists = vec![(
            "Favourites".to_string(),
            app.chats
                .iter()
                .filter(|c| available(c, me) && c.state.favourite)
                .map(|c| c.id)
                .collect::<BTreeSet<_>>(),
        )];
        for name in &app.settings.lists {
            let ids = app
                .chats
                .iter()
                .filter(|c| available(c, me) && c.state.lists.contains(name))
                .map(|c| c.id)
                .collect();
            lists.push((name.to_owned(), ids));
        }
        let mut shortcuts = div().flex().flex_wrap().gap_2();
        for (i, (name, ids)) in lists.into_iter().enumerate() {
            if ids.is_empty() {
                continue;
            }
            let extra = ids.difference(&self.chosen).count();
            let title = if extra == 0 {
                format!("{name} ✓")
            } else {
                format!("{name} +{extra}")
            };
            shortcuts = shortcuts.child(pill(
                ("story-list", i),
                title,
                None,
                extra == 0,
                l,
                cx.listener(move |this, _, _, cx| {
                    if this.chosen.union(&ids).count() <= 64 {
                        this.chosen.extend(&ids);
                    } else {
                        toast::show("Choose up to 64 people", cx);
                    }
                    cx.notify();
                }),
            ));
        }

        let q = self.search.read(cx).value().trim().to_lowercase();
        let count = self.chosen.len();
        let mut options = div()
            .id("story-options")
            .max_h(px(216.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1();
        let mut matched = false;
        for (i, (id, name)) in people.iter().enumerate() {
            if !name.to_lowercase().contains(&q) {
                continue;
            }
            matched = true;
            let id = *id;
            let on = self.chosen.contains(&id);
            options = options.child(
                div()
                    .id(("person", i))
                    .focusable()
                    .tab_stop(true)
                    .role(Role::CheckBox)
                    .aria_label(name.clone())
                    .aria_toggled(toggled(on))
                    .rounded(px(l.r.control))
                    .min_h(px(40.))
                    .p_2()
                    .flex_none()
                    .flex()
                    .gap_2()
                    .items_center()
                    .cursor_pointer()
                    .bg(c(if on { l.p.accent } else { l.p.card }))
                    .hover(move |s| s.bg(c(l.p.secondary)))
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .child(icon(
                        if on { Icon::Check } else { Icon::User },
                        16.,
                        if on {
                            l.p.primary
                        } else {
                            l.p.muted_foreground
                        },
                    ))
                    .child(text(name.clone(), 14., 20., l.p.foreground).truncate())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if !v.chosen.remove(&id) {
                            if v.chosen.len() < 64 {
                                v.chosen.insert(id);
                            } else {
                                toast::show("Choose up to 64 people", cx);
                            }
                        }
                        cx.notify();
                    })),
            );
        }
        let friends = self
            .friends
            .intersection(&visible)
            .copied()
            .collect::<BTreeSet<_>>();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(title(format!("Audience · {count}"), l))
                    .child(
                        button("clear", "Clear")
                            .ghost()
                            .small()
                            .disabled(count == 0)
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.chosen.clear();
                                cx.notify();
                            })),
                    ),
            )
            .child(caption("Only the people you choose receive this story.", l))
            .child(field(&self.search, "Find someone", l))
            .child(shortcuts)
            .child(options.when(!matched, |el| {
                el.child(caption(
                    if people.is_empty() {
                        "Start a private chat first"
                    } else {
                        "No matches"
                    },
                    l,
                ))
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        button("story-close", "Close friends")
                            .small()
                            .outline()
                            .icon(Icon::Heart)
                            .disabled(self.busy || friends.is_empty())
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.chosen.clone_from(&friends);
                                cx.notify();
                            })),
                    )
                    .child(
                        button("story-save", "Save as close friends")
                            .small()
                            .ghost()
                            .disabled(self.busy || self.chosen == self.friends)
                            .on_click(cx.listener(|v, _, _, cx| {
                                let saved = v.chosen.clone();
                                let ids = saved.iter().copied().collect();
                                v.busy = true;
                                run(
                                    cx,
                                    move |core| async move { core.set_close_friends(ids).await },
                                    move |v, answer, cx| {
                                        v.busy = false;
                                        if answer.is_ok() {
                                            v.friends = saved;
                                            toast::show("Close friends saved on this device", cx);
                                        } else {
                                            toast::show("Check your selection", cx);
                                        }
                                        cx.notify();
                                    },
                                );
                            })),
                    ),
            )
            .child(
                button("story-review", "Preview")
                    .icon(Icon::Eye)
                    .primary()
                    .full()
                    .disabled(self.busy || count == 0 || count > 64)
                    .on_click(cx.listener(|v, _, window, cx| v.go(Step::Preview, window, cx))),
            )
            .child(
                button("edit", "Back to editing")
                    .icon(Icon::ArrowLeft)
                    .ghost()
                    .full()
                    .on_click(cx.listener(|v, _, window, cx| v.go(Step::Create, window, cx))),
            )
    }
    fn review(&self, people: &[Person], l: Look, cx: &mut Context<Self>) -> Div {
        let review = people
            .iter()
            .filter(|(id, _)| self.chosen.contains(id))
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let count = self.chosen.len();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(title(
                if self.video_draft {
                    "Video preview"
                } else {
                    "Preview"
                },
                l,
            ))
            .when(self.video_draft, |el| {
                el.child(
                    button("review-video", "Review video")
                        .icon(Icon::Play)
                        .outline()
                        .full()
                        .disabled(self.busy)
                        .on_click(cx.listener(|v, _, window, cx| {
                            v.edit_video(v.draft.clone(), window, cx)
                        })),
                )
            })
            .child(caption(
                match self.policy {
                    3 => "Everyone selected can like and reply.",
                    2 => "Only close friends can reply. Everyone selected can like.",
                    1 => "Likes only. Replies are off.",
                    _ => "Likes and replies are off.",
                },
                l,
            ))
            .child(caption("Visible for 24 hours to", l))
            .child(
                div()
                    .id("review")
                    .max_h(px(185.))
                    .overflow_y_scroll()
                    .child(crate::design::said(
                        review.clone(),
                        15.,
                        21.,
                        l.p.foreground,
                    )),
            )
            .child(
                button("change", "Change audience")
                    .icon(Icon::Users)
                    .outline()
                    .full()
                    .disabled(self.busy)
                    .on_click(cx.listener(|v, _, window, cx| v.go(Step::Audience, window, cx))),
            )
            .child(
                button("edit", "Edit story")
                    .icon(Icon::Edit)
                    .outline()
                    .full()
                    .disabled(self.busy)
                    .on_click(cx.listener(|v, _, window, cx| v.go(Step::Create, window, cx))),
            )
            .child(
                button("story-send", "Share for 24 hours")
                    .primary()
                    .full()
                    .icon(Icon::Send)
                    .disabled(
                        self.busy
                            || count == 0
                            || count > 64
                            || !fits(&self.words.read(cx).value(), self.preview.is_some()),
                    )
                    // This page is the question already: it shows the post and who gets it.
                    .on_click(cx.listener(|this, _, _, cx| {
                        let me = this.model.read(cx).me();
                        let model = this.model.read(cx);
                        let reachable = this
                            .chosen
                            .iter()
                            .all(|id| model.chat(*id).is_some_and(|c| available(c, me)));
                        if reachable && !crate::lock::is_locked(cx) {
                            this.share(cx);
                        } else {
                            toast::show("Check your selection again", cx);
                        }
                    })),
            )
    }
}
impl Render for Stories {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        if std::mem::take(&mut self.reset) {
            self.step = Step::Create;
            self.chosen.clear();
            self.remove_media();
            self.words
                .update(cx, |field, cx| field.set_value("", window, cx));
            self.search
                .update(cx, |field, cx| field.set_value("", window, cx));
        }
        if std::mem::take(&mut self.clear_reply) {
            self.reply
                .update(cx, |field, cx| field.set_value("", window, cx));
        }
        let ready = self.enabled == Some(true);
        let mut body = div()
            .id("story-studio")
            .role(Role::Group)
            .aria_label("Story studio")
            .track_focus(&self.focus)
            .px_4()
            .pt_1()
            .flex()
            .flex_col()
            .gap_3()
            .on_key_down(cx.listener(|v, event: &KeyDownEvent, window, cx| {
                if v.managing && event.keystroke.key == "escape" {
                    v.managing = false;
                    cx.notify();
                    cx.stop_propagation();
                } else if v.viewing.is_some()
                    && v.reply.read(cx).focus_handle(cx).is_focused(window)
                {
                    if event.keystroke.key == "enter" {
                        v.submit_reply(cx);
                        cx.stop_propagation();
                    }
                } else if v.viewing.is_some()
                    && matches!(event.keystroke.key.as_str(), "left" | "right")
                {
                    v.step_story(event.keystroke.key == "right", cx);
                    cx.stop_propagation();
                } else if event.keystroke.key == "escape" && (!v.busy || v.viewing.is_some()) {
                    if v.viewing.is_some() {
                        v.clear(cx);
                    } else if v.step == Step::Preview {
                        v.go(Step::Audience, window, cx);
                    } else if v.step == Step::Audience && !v.search.read(cx).value().is_empty() {
                        v.search
                            .update(cx, |field, cx| field.set_value("", window, cx));
                    } else if v.step == Step::Audience {
                        v.go(Step::Create, window, cx);
                    } else {
                        return;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
            }));
        if let Some(editor) = &self.video_editor {
            return body.child(editor.clone());
        }
        if ready && self.managing {
            return body.child(self.preferences(l, cx));
        }
        if ready && let Some(view) = self.opened(window, l, cx) {
            return body.child(view);
        }
        let refresh = icon_btn("stories-refresh", Icon::Refresh, "Refresh stories")
            .disabled(self.busy)
            .on_click(cx.listener(|v, _, _, cx| v.refresh(cx)));
        if !ready {
            return body
                .p_4()
                .items_center()
                .child(icon(Icon::ShieldCheck, 32., l.p.primary))
                .child(title(
                    if self.busy {
                        "Loading stories…"
                    } else if self.enabled.is_none() {
                        "Stories unavailable"
                    } else {
                        "Share privately for 24 hours"
                    },
                    l,
                ))
                .child(caption("Only the people you choose receive a story. Read receipts tell authors when you view theirs.", l))
                .when(self.enabled.is_some(), |el| {
                    el.child(
                        button("stories-toggle", "Turn on Stories")
                            .primary()
                            .disabled(self.busy)
                            .on_click(cx.listener(|v, _, _, cx| v.toggle(true, cx))),
                    )
                })
                .child(refresh);
        }
        if self.step == Step::Create {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.my_avatar(l,cx))
                    .child(self.feed(l, cx))
                    .child(icon_btn("story-preferences",Icon::Settings,"Story privacy and alerts")
                        .disabled(self.busy).on_click(cx.listener(|v,_,_,cx| {v.managing=true;cx.notify();})))
                    .child(refresh)
                    .child(
                        icon_btn("stories-toggle", Icon::EyeOff, "Clear and turn off Stories")
                            .disabled(self.busy)
                            .on_click(cx.listener(|_, _, window, cx| {
                                let entity = cx.entity().downgrade();
                                overlay::confirm(
                                    "Clear Stories?",
                                    "This clears the feed and your posts on this device. Other people may still see what you shared.",
                                    "Turn off",
                                    window,
                                    cx,
                                    move |_, cx| {
                                        let _gone = entity.update(cx, |v, cx| v.toggle(false, cx));
                                    },
                                );
                            })),
                    ),
            );
        }
        let (w, narrow) = width(window);
        let words = self.words.read(cx).value();
        let empty = words.trim().is_empty() && self.preview.is_none();
        let draft = canvas(
            w,
            self.palette,
            self.font,
            if empty { "Your story" } else { words.trim() },
            self.preview.clone(),
        );
        let draft = div()
            .id("story-canvas")
            .flex_none()
            .when(self.step == Step::Create, |el| {
                el.role(Role::Button)
                    .aria_label("Edit story text")
                    .focusable()
                    .tab_stop(true)
                    .cursor_text()
                    .rounded(px(18.))
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .on_click(cx.listener(|v, _, window, cx| {
                        v.words.update(cx, |field, cx| field.focus(window, cx));
                    }))
            })
            .child(draft);
        let tools = if self.step == Step::Create {
            self.create(l, f32::from(window.viewport_size().height) < 650., cx)
        } else {
            let app = self.model.read(cx);
            let people = app
                .chats
                .iter()
                .filter(|c| available(c, app.me()))
                .map(|c| (c.id, c.title.clone()))
                .collect::<Vec<_>>();
            self.chosen
                .retain(|id| people.iter().any(|(peer, _)| peer == id));
            if self.step == Step::Audience {
                self.audience(&people, l, cx)
            } else {
                self.review(&people, l, cx)
            }
        };
        body.child(
            div()
                .flex()
                .items_center()
                .gap_5()
                .when(narrow, |el| el.flex_col())
                .child(draft)
                .child(
                    div()
                        .min_w_0()
                        .when(narrow, |e| e.w_full())
                        .when(!narrow, |e| e.flex_1())
                        .child(tools),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paging_keeps_the_author_order_and_omits_expired_frames() {
        let frame = |id, author, end| super::super::Item {
            id: [id; 16],
            author: [author; 16],
            end,
            text: String::new(),
            mime: String::new(),
            likes: false,
            replies: false,
            liked: false,
            seen: false,
            palette: 0,
            font: 0,
        };
        let frames = [
            frame(1, 2, 100),
            frame(2, 2, 101),
            frame(3, 3, 102),
            frame(4, 2, 103),
        ];
        assert_eq!(
            sequence(&frames, [2; 16], 100)
                .map(|f| f.id)
                .collect::<Vec<_>>(),
            vec![[2; 16], [4; 16]]
        );
    }

    #[test]
    fn watching_starts_at_the_first_unseen_post_and_then_from_the_oldest() {
        let frame = |id, seen| super::super::Item {
            id: [id; 16],
            author: [2; 16],
            end: 100,
            text: String::new(),
            mime: String::new(),
            likes: false,
            replies: false,
            liked: false,
            seen,
            palette: 0,
            font: 0,
        };
        let start = |frames: &[super::super::Item]| first(frames, [2; 16], 0).map(|f| f.id);
        let some_seen = [frame(1, true), frame(2, false), frame(3, false)];
        assert_eq!(start(&some_seen), Some([2; 16]));
        assert_eq!(start(&[frame(1, true), frame(2, true)]), Some([1; 16]));
        assert_eq!(start(&[]), None);
    }

    #[test]
    fn empty_text_needs_media_and_the_wire_limit_is_bytes() {
        assert!(!fits("  ", false));
        assert!(fits("", true));
        assert!(fits(&"🪶".repeat(256), false));
        assert!(!fits(&"🪶".repeat(257), true));
    }
}
