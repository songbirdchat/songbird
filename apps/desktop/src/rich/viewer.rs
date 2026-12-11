//! The media viewer (MSG-92): a chat's photos on a dark page over the conversation, one at a
//! time, with Previous and Next (and the arrow keys), zoom from 100% to 400% (and plus and
//! minus), the sender, the time and "N of M", the caption, and Reply, Forward, Star, Save and
//! Delete. Escape closes it. A video in the chat shows as a tile that plays in the system's
//! player. Also the one showing of a view-once photo (MSG-39).

use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, Entity, FocusHandle, FontWeight,
    KeyDownEvent, ObjectFit, Role, SharedString, Window, div, img, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{MAX_PAGE, MessageBody, MessageItem};

use super::bubbles::{pressable, reduced, source};
use super::store::{FileRef, Shown, redraw, store};
use crate::core::model::{attempt, core, model, run, send};
use crate::design::parts::Spoken as _;
use crate::design::time::{day_label, time_label};
use crate::design::{Icon, Look, avatar, c, icon, look, overlay, spinner, text, toast};
use crate::shell::nav;

/// The page key of the viewer.
const KEY: &str = "viewer";
/// Zoom's step and range.
const ZOOM_STEP: f32 = 0.5;
const ZOOM_MAX: f32 = 4.;

/// Whether a message is shown in the viewer: a photo or a video, not deleted to free space.
fn visual(m: &MessageItem) -> bool {
    matches!(
        m.body,
        MessageBody::Image { .. } | MessageBody::Video { .. }
    ) && !m.removed
}

/// The viewer.
pub struct Viewer {
    chat: [u8; 16],
    items: Vec<MessageItem>,
    at: usize,
    zoom: f32,
    focus: FocusHandle,
    /// The chat's own window it covers; `None` in the main window, where it is a page.
    covering: Option<AnyWindowHandle>,
}

/// Opens `message` in the viewer, among the chat's other photos and videos.
pub fn open(chat: [u8; 16], message: &MessageItem, window: &mut Window, cx: &mut App) {
    let first = message.clone();
    let covering = crate::desktop::is_chat_window(window, cx).then(|| window.window_handle());
    let view = cx.new(|cx| {
        let mut this = Viewer {
            chat,
            items: vec![first.clone()],
            at: 0,
            zoom: 1.,
            focus: cx.focus_handle(),
            covering,
        };
        // The open conversation has them at once; the chat's older ones come from the core.
        let open = store(cx).read(cx).open.clone();
        if open.chat == Some(chat) {
            this.take(
                open.messages
                    .iter()
                    .filter(|m| visual(m))
                    .cloned()
                    .collect(),
            );
        }
        run(
            cx,
            move |core| async move { core.messages(chat, None, MAX_PAGE).await },
            |this: &mut Viewer, page, cx| {
                if let Ok(page) = page {
                    this.take(page.into_iter().filter(visual).collect());
                    cx.notify();
                }
            },
        );
        this
    });
    let focus = view.read(cx).focus.clone();
    if covering.is_some() {
        // In a chat's own window it covers that window, not the main one.
        crate::desktop::cover(window, Some(view.into()), cx);
    } else {
        nav::push(KEY, view, cx);
    }
    window.focus(&focus, cx);
}

impl Viewer {
    /// Takes the chat's photos and videos, staying on the one shown.
    fn take(&mut self, mut all: Vec<MessageItem>) {
        let shown = self.items.get(self.at).map(|m| (m.author, m.id));
        if let Some((author, id)) = shown
            && !all.iter().any(|m| m.author == author && m.id == id)
            && let Some(m) = self.items.get(self.at)
        {
            all.push(m.clone());
        }
        all.sort_by_key(|m| (m.sent_ms, m.album.map_or(0, |a| a.index)));
        all.dedup_by(|a, b| a.author == b.author && a.id == b.id);
        self.at = shown
            .and_then(|(author, id)| all.iter().position(|m| m.author == author && m.id == id))
            .unwrap_or(0);
        self.items = all;
    }

    fn current(&self) -> Option<&MessageItem> {
        self.items.get(self.at)
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let next = self.at.saturating_add_signed(by);
        if next < self.items.len() && next != self.at {
            self.at = next;
            self.zoom = 1.;
            cx.notify();
        }
    }

    fn zoom_by(&mut self, by: f32, cx: &mut Context<Self>) {
        self.zoom = (self.zoom + by).clamp(1., ZOOM_MAX);
        cx.notify();
    }

    fn close(covering: Option<AnyWindowHandle>, cx: &mut App) {
        match covering {
            // After the event: the window is busy with it now.
            Some(handle) => cx.defer(move |cx| {
                let _gone =
                    handle.update(cx, |_, window, cx| crate::desktop::cover(window, None, cx));
            }),
            None => {
                nav::pop(cx);
            }
        }
    }

    /// Why saving is off for this chat, if it is.
    fn save_blocked(&self, cx: &App) -> Option<&'static str> {
        let chat = model(cx)
            .read(cx)
            .chat(self.chat)
            .map(|c| (c.locked, c.timer_secs));
        match chat {
            Some((true, _)) => {
                Some("Saving is off in locked chats, so their media stays inside Songbird.")
            }
            Some((_, secs)) if secs > 0 => {
                Some("Saving is off while disappearing messages are on in this chat.")
            }
            _ => None,
        }
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.current().cloned() else {
            return;
        };
        let video = matches!(m.body, MessageBody::Video { .. });
        let this = cx.entity();
        overlay::confirm(
            if video {
                "Delete this video?"
            } else {
                "Delete this photo?"
            },
            "It's removed from this device. Others in the chat still have it.",
            "Delete for me",
            window,
            cx,
            move |_, cx| {
                let (author, id) = (m.author, m.id);
                send(
                    cx,
                    move |core| async move { core.delete_for_me(author, id).await },
                    move |done, cx| match done {
                        Ok(()) => {
                            this.update(cx, |v, cx| {
                                v.items.retain(|x| !(x.author == author && x.id == id));
                                v.at = v.at.min(v.items.len().saturating_sub(1));
                                cx.notify();
                            });
                            if this.read(cx).items.is_empty() {
                                Viewer::close(this.read(cx).covering, cx);
                            }
                        }
                        Err(e) => {
                            log::warn!("delete for me: {e}");
                            toast::show("Couldn't delete it", cx);
                        }
                    },
                );
            },
        );
    }

    fn top_bar(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let covering = self.covering;
        let ink = l.p.call_foreground;
        let (who, when) = match self.current() {
            Some(m) => {
                let who = if m.mine {
                    "You".to_owned()
                } else {
                    let name = store(cx).update(cx, |s, cx| s.name(m.author, cx));
                    if name.is_empty() {
                        "Someone".to_owned()
                    } else {
                        name
                    }
                };
                (
                    who,
                    format!(
                        "{}, {} · {} of {}",
                        day_label(m.sent_ms),
                        time_label(m.sent_ms, false),
                        self.at + 1,
                        self.items.len()
                    ),
                )
            }
            None => (String::new(), String::new()),
        };
        let percent = format!("{:.0}%", self.zoom * 100.);
        div()
            .h(px(56.))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .child(
                dark_button("viewer-close", Icon::Close, "Close", false, l)
                    .on_click(move |_, _, cx| Viewer::close(covering, cx)),
            )
            .child(
                div()
                    .id("viewer-who")
                    .role(Role::Heading)
                    .aria_level(1)
                    .aria_label(SharedString::from(format!("{who}, {when}")))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        text(who, dt::font::BODY_DESKTOP, 20., ink)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .child(text(when, dt::font::SMALL, 18., ink.opacity(0.75)).truncate()),
            )
            .child(
                dark_button(
                    "viewer-zoom-out",
                    Icon::ZoomOut,
                    "Zoom out",
                    self.zoom <= 1.,
                    l,
                )
                .on_click(cx.listener(|this, _, _, cx| this.zoom_by(-ZOOM_STEP, cx))),
            )
            .child(
                div()
                    .id("viewer-zoom")
                    .spoken(SharedString::from(format!("Zoom {percent}")))
                    .w(px(48.))
                    .flex()
                    .justify_center()
                    .child(text(percent, dt::font::SMALL, 18., ink)),
            )
            .child(
                dark_button(
                    "viewer-zoom-in",
                    Icon::ZoomIn,
                    "Zoom in",
                    self.zoom >= ZOOM_MAX,
                    l,
                )
                .on_click(cx.listener(|this, _, _, cx| this.zoom_by(ZOOM_STEP, cx))),
            )
            .into_any_element()
    }

    /// The picture fitted into `room` and zoomed, or a video's tile.
    fn stage(&self, room: (f32, f32), l: Look, cx: &mut Context<Self>) -> AnyElement {
        let ink = l.p.call_foreground;
        let Some(m) = self.current().cloned() else {
            return div().into_any_element();
        };
        let reduced = reduced(cx);
        match &m.body {
            MessageBody::Image { width, height, .. } => {
                #[allow(clippy::cast_precision_loss, reason = "a picture's aspect")]
                let aspect = (*width).max(1) as f32 / (*height).max(1) as f32;
                let (mut w, mut h) = (room.0, room.0 / aspect);
                if h > room.1 {
                    h = room.1;
                    w = h * aspect;
                }
                let (w, h) = ((w * self.zoom).floor(), (h * self.zoom).floor());
                let shown = store(cx).update(cx, |s, cx| s.picture(&m, 0, true, cx));
                let picture: AnyElement = match shown {
                    Shown::Ready(pic) => img(source(&pic))
                        .w(px(w))
                        .h(px(h))
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    Shown::Failed => {
                        let file = FileRef::of(&m);
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_3()
                            .child(text(
                                "Couldn't download the photo. Try again.",
                                dt::font::BODY_DESKTOP,
                                20.,
                                ink,
                            ))
                            .child(
                                dark_button("viewer-retry", Icon::Refresh, "Try again", false, l)
                                    .on_click(move |_, _, cx| {
                                        store(cx).update(cx, |s, cx| {
                                            s.forget(file, cx);
                                            s.fetch(file, true, cx);
                                        });
                                    }),
                            )
                            .into_any_element()
                    }
                    _ => spinner(32., l, reduced),
                };
                let caption = match &m.body {
                    MessageBody::Image { caption, .. } => caption.clone(),
                    _ => String::new(),
                };
                div()
                    .id("viewer-picture")
                    .role(Role::Image)
                    .aria_label(SharedString::from(if caption.is_empty() {
                        "Photo".to_owned()
                    } else {
                        format!("Photo: {caption}")
                    }))
                    .rounded(px(l.r.small))
                    .overflow_hidden()
                    .flex_none()
                    .child(picture)
                    .into_any_element()
            }
            MessageBody::Video { secs, .. } => {
                let open = m.clone();
                let clock = crate::design::time::length(u64::from(*secs));
                pressable(
                    "viewer-video",
                    Role::Button,
                    format!("Video, {clock}, plays it in the system's player"),
                    l,
                )
                .w(px(room.0.min(560.)))
                .h(px(room.0.min(560.) * 10. / 16.))
                .rounded(px(l.r.small))
                .bg(c(ink.opacity(0.08)))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .on_click(move |_, _, cx| super::files::open_with_system(&open, 0, cx))
                .child(
                    div()
                        .size(px(64.))
                        .rounded_full()
                        .bg(c(ink.opacity(0.16)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::Play, 28., ink)),
                )
                .child(text(clock, dt::font::SMALL, 18., ink.opacity(0.75)))
                .into_any_element()
            }
            _ => div().into_any_element(),
        }
    }

    fn actions(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let covering = self.covering;
        let Some(m) = self.current().cloned() else {
            return div().into_any_element();
        };
        let blocked = self.save_blocked(cx);
        let can_reply = store(cx).read(cx).reply.is_some();
        let chat = self.chat;
        let video = matches!(m.body, MessageBody::Video { .. });
        let (reply_m, star_m, save_m, fwd_m) = (m.clone(), m.clone(), m.clone(), m.clone());
        let starred = m.starred;
        div()
            .flex_none()
            .flex()
            .justify_center()
            .gap_1()
            .pb_3()
            .when(can_reply, |el| {
                el.child(action("viewer-reply", Icon::Reply, "Reply", l).on_click(
                    move |_, window, cx| {
                        let hook = store(cx).read(cx).reply.clone();
                        Viewer::close(covering, cx);
                        if let Some(hook) = hook {
                            hook(&reply_m, window, cx);
                        }
                    },
                ))
            })
            .child(
                action("viewer-forward", Icon::Forward, "Forward", l).on_click(
                    move |_, window, cx| {
                        forward(&fwd_m, window, cx);
                    },
                ),
            )
            .child(
                action(
                    "viewer-star",
                    Icon::Star,
                    if starred { "Unstar" } else { "Star" },
                    l,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let on = !star_m.starred;
                    match core(cx).set_starred(chat, star_m.author, star_m.id, on) {
                        Ok(()) => {
                            if let Some(item) = this
                                .items
                                .iter_mut()
                                .find(|x| x.author == star_m.author && x.id == star_m.id)
                            {
                                item.starred = on;
                            }
                            toast::show(if on { "Starred" } else { "Unstarred" }, cx);
                            cx.notify();
                        }
                        Err(e) => {
                            log::warn!("star: {e}");
                            toast::show("Couldn't star it", cx);
                        }
                    }
                })),
            )
            .child(action("viewer-save", Icon::Download, "Save", l).on_click(
                move |_, window, cx| match blocked {
                    Some(reason) => overlay::tell("Saving is off", reason, window, cx),
                    None => super::files::keep_and_say(FileRef::of(&save_m), video, cx),
                },
            ))
            .child(
                action("viewer-delete", Icon::Trash, "Delete", l)
                    .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
            )
            .into_any_element()
    }
}

/// A round button on the dark page.
fn dark_button(
    id: &'static str,
    glyph: Icon,
    label: &'static str,
    disabled: bool,
    l: Look,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let ink = l.p.call_foreground;
    let el = div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .size(px(36.))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .child(icon(glyph, 20., ink));
    if disabled {
        el.opacity(0.35)
    } else {
        el.focusable()
            .tab_stop(true)
            .cursor_pointer()
            .hover(move |s| s.bg(c(ink.opacity(0.12))))
            .focus_visible(move |s| s.shadow(crate::design::ring_in(ink)))
    }
}

/// One of the action bar's buttons: a glyph over its word.
fn action(
    id: &'static str,
    glyph: Icon,
    label: &'static str,
    l: Look,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let ink = l.p.call_foreground;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .w(px(68.))
        .min_h(px(48.))
        .py_1()
        .rounded(px(l.r.control))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.))
        .hover(move |s| s.bg(c(ink.opacity(0.1))))
        .focus_visible(move |s| s.shadow(crate::design::ring_in(ink)))
        .child(icon(glyph, 22., ink))
        .child(text(label, dt::font::CAPTION, 16., ink).font_weight(FontWeight::MEDIUM))
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        // A sheet over it (Forward) took the keys and gave them to nobody: Escape and the
        // arrows come back here.
        if window.focused(cx).is_none() && !overlay::is_open(window, cx) {
            window.focus(&self.focus, cx);
        }
        let ink = l.p.call_foreground;
        let viewport = window.viewport_size();
        let wide = crate::shell::root::is_wide(window);
        let list = if wide {
            crate::design::LIST_W + 2. * crate::design::MARGIN + crate::design::GAP
        } else {
            0.
        };
        let room = (
            (f32::from(viewport.width) - list - 120.).max(160.),
            (f32::from(viewport.height) - 250.).max(160.),
        );
        let caption = match self.current().map(|m| &m.body) {
            Some(MessageBody::Image { caption, .. } | MessageBody::Video { caption, .. }) => {
                caption.clone()
            }
            _ => String::new(),
        };
        let first = self.at == 0;
        let last = self.at + 1 >= self.items.len();
        let top = self.top_bar(l, cx);
        let stage = self.stage(room, l, cx);
        let actions = self.actions(l, cx);
        div()
            .id("viewer")
            .role(Role::Dialog)
            .aria_label("Media viewer")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => Viewer::close(this.covering, cx),
                    "left" => this.step(-1, cx),
                    "right" => this.step(1, cx),
                    "+" | "=" => this.zoom_by(ZOOM_STEP, cx),
                    "-" => this.zoom_by(-ZOOM_STEP, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(c(l.p.call_bg))
            .text_color(c(ink))
            .child(top)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .id("viewer-stage")
                            .size_full()
                            .overflow_scroll()
                            // Centred while it fits; a zoomed picture grows from the corner,
                            // so all of it can be scrolled to.
                            .child(
                                div()
                                    .min_w(gpui_kit::relative(1.))
                                    .min_h(gpui_kit::relative(1.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(stage),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(12.))
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .child(
                                dark_button("viewer-previous", Icon::Back, "Previous", first, l)
                                    .bg(c(ink.opacity(0.16)))
                                    .on_click(cx.listener(|this, _, _, cx| this.step(-1, cx))),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .right(px(12.))
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .child(
                                dark_button("viewer-next", Icon::ChevronRight, "Next", last, l)
                                    .bg(c(ink.opacity(0.16)))
                                    .on_click(cx.listener(|this, _, _, cx| this.step(1, cx))),
                            ),
                    ),
            )
            .when(!caption.trim().is_empty(), |el| {
                el.child(
                    div().flex().justify_center().px_4().py_2().child(
                        div()
                            .max_w(px(640.))
                            .min_h(px(36.))
                            .child(super::text::words(
                                &caption,
                                dt::font::BODY_DESKTOP,
                                20.,
                                ink,
                                l,
                            )),
                    ),
                )
            })
            .child(actions)
    }
}

/// "Forward to…": the eight most recent chats; a press forwards the message's file and
/// caption there.
struct Forward {
    message: MessageItem,
}

/// Opens "Forward to…" for `message`'s files.
pub fn forward(message: &MessageItem, window: &mut Window, cx: &mut App) {
    let view = cx.new(|_| Forward {
        message: message.clone(),
    });
    overlay::sheet("Forward to…", view.into(), window, cx);
}

impl Render for Forward {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let chats: Vec<([u8; 16], String)> = model(cx)
            .read(cx)
            .chats
            .iter()
            .filter(|c| !c.blocked && !c.request && c.kind != songbird_session::ChatKind::Channel)
            .take(8)
            .map(|c| (c.id, c.title.clone()))
            .collect();
        let count = chats.len();
        let (author, id) = (self.message.author, self.message.id);
        let rows = chats.into_iter().enumerate().map(|(i, (chat, title))| {
            let face = avatar(chat, &title, 36., l, cx);
            let name = title.clone();
            // Its own row, so what it does is read with the name: "Forward to Mara".
            super::bubbles::pressable(
                format!("forward-to-{i}"),
                Role::Button,
                format!("Forward to {title}"),
                l,
            )
            .aria_position_in_set(i + 1)
            .aria_size_of_set(count)
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(px(l.r.control))
            .hover(move |s| s.bg(c(l.p.accent)))
            .child(face)
            .child(
                text(title, dt::font::BODY_DESKTOP, 20., l.p.foreground)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .on_click(move |_, window, cx| {
                overlay::close_sheet(window, cx);
                let name = name.clone();
                send(
                    cx,
                    move |core| async move { core.forward_files(author, id, vec![chat]).await },
                    move |done, cx| match done {
                        Ok(_) => toast::show(format!("Forwarded to {name}"), cx),
                        Err(e) => {
                            log::warn!("forward: {e}");
                            toast::show("Couldn't forward it", cx);
                        }
                    },
                );
            })
            .into_any_element()
        });
        div()
            .px_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .id("forward-chats")
                    .role(Role::List)
                    .aria_label("Chats")
                    .aria_size_of_set(count)
                    .child(crate::design::group(rows, crate::design::INSET_AVATAR, l).mx_0()),
            )
            .child(
                crate::design::footnote(
                    "Forwarded media is marked as forwarded. It stays end-to-end encrypted.",
                    l,
                )
                .mx_0(),
            )
    }
}

/// A view-once photo, shown once (MSG-39): the file is deleted for good as it is shown; a
/// video plays once in the system's player.
struct Once {
    picture: Option<super::store::Pic>,
}

/// Opens a view-once message.
pub fn view_once(message: &MessageItem, window: &mut Window, cx: &mut App) {
    let MessageBody::ViewOnce {
        photo,
        opened: false,
    } = message.body
    else {
        toast::show("Already viewed.", cx);
        return;
    };
    let (author, id) = (message.author, message.id);
    let consume = move |cx: &mut App| {
        attempt(cx, "Couldn't finish viewing it", move |core| async move {
            core.consume_view_once(author, id).await
        });
    };
    if !photo {
        super::files::open_with_system(message, 0, cx);
        consume(cx);
        return;
    }
    let handle = window.window_handle();
    super::files::fetch(
        FileRef::of(message),
        "Couldn't download it. Try again.",
        cx,
        move |bytes, cx| {
            cx.spawn(async move |cx| {
                let picture = cx
                    .background_executor()
                    .spawn(async move { super::store::decode_for_viewer(bytes) })
                    .await;
                let _gone = handle.update(cx, |_, window, cx| {
                    let Some(picture) = picture else {
                        toast::show("Couldn't open it.", cx);
                        return;
                    };
                    let view: Entity<Once> = cx.new(|_| Once {
                        picture: Some(picture),
                    });
                    overlay::sheet_wide("View once", view.into(), 720., window, cx);
                    consume(cx);
                    redraw(cx);
                });
            })
            .detach();
        },
    );
}

impl Render for Once {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let viewport = window.viewport_size();
        let (w, h) = (
            (f32::from(viewport.width) - 120.).clamp(200., 680.),
            (f32::from(viewport.height) - 200.).max(200.),
        );
        let _ = cx;
        div()
            .px_4()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .children(self.picture.as_ref().map(|pic| {
                div()
                    .id("view-once-picture")
                    .role(Role::Image)
                    .aria_label("View once photo")
                    .child(
                        img(source(pic))
                            .max_w(px(w))
                            .max_h(px(h))
                            .object_fit(ObjectFit::Contain),
                    )
            }))
            .child(crate::design::footnote(
                "This photo can be viewed only once. Closing it removes it.",
                l,
            ))
    }
}
