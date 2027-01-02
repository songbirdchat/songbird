//! A chat's row (NSH's quiet row), the pinned people's tile, and the menu both open
//! on a right click, on Shift+F10 or the Menu key, and on a screen reader's "show menu".
//!
//! A row is one option of a list box: its label says everything the row draws (who, what is
//! unread, the preview, the time), so nothing inside it is a node of its own.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    AccessibleAction, AnyElement, App, Div, FontWeight, HighlightStyle, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, Point, Role, SharedString, Stateful, StyledText, Window, canvas, div,
    point, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{ChatItem, ChatKind, CoreError, MUTED_ALWAYS};

use super::model::{self, Preview};
use crate::core::model::{core, model as app_model, send};
use crate::design::overlay::{self, MenuItem, item};
use crate::design::time::{now_ms, when_label};
use crate::design::{
    Icon, Look, Presence, avatar, avatar_with_presence, c, h, icon, ring, text, toast,
};
use crate::shell::nav;

/// A row's height on a desktop.
pub const ROW_H: f32 = 68.;
/// A row's avatar.
pub const AVATAR: f32 = 46.;

/// An id as an element's key: its first eight bytes.
#[must_use]
pub fn key(id: &[u8; 16]) -> u64 {
    let mut first = [0u8; 8];
    first.copy_from_slice(&id[..8]);
    u64::from_be_bytes(first)
}

/// The title a chat shows: its own, or "Someone new" for a request from a person whose name
/// this device doesn't know yet.
#[must_use]
pub fn shown_title(chat: &ChatItem) -> String {
    if chat.title.trim().is_empty() {
        "Someone new".into()
    } else {
        chat.title.clone()
    }
}

/// Where a row sits, and what the list knows about its chat.
#[derive(Clone, Default)]
pub struct Place {
    /// Its chat is the one open in the conversation pane (a wide window shows it chosen).
    pub open: bool,
    /// Someone is typing in it.
    pub typing: bool,
    /// Who, by name, in a group (empty in a direct chat, or before their names are known).
    pub typists: Vec<String>,
    /// Its place in its list, from 0, and the list's length.
    pub index: usize,
    /// The list's length.
    pub count: usize,
    /// The search's words, to mark in the title.
    pub query: Option<SharedString>,
}

/// A point inside an element, kept while it is drawn: where a menu opened from the keyboard
/// appears.
fn anchor(at: &Rc<Cell<Point<Pixels>>>) -> impl IntoElement + use<> {
    let at = Rc::clone(at);
    canvas(move |bounds, _, _| at.set(bounds.origin), |_, (), _, _| {})
        .absolute()
        .left(px(56.))
        .top(px(44.))
        .size_0()
}

/// Whether `event` is the keyboard's way to a context menu: Shift+F10 or the Menu key.
fn menu_key(event: &KeyDownEvent) -> bool {
    let key = event.keystroke.key.as_str();
    (key == "f10" && event.keystroke.modifiers.shift) || key == "menu" || key == "contextmenu"
}

/// The other person's presence, for a direct chat whose person shares it.
fn presence_of(chat: &ChatItem, cx: &App) -> Option<Presence> {
    if chat.kind != ChatKind::Direct {
        return None;
    }
    if !chat.blocked && !chat.request && !chat.locked {
        core(cx).note_visible_contact(chat.id);
    }
    app_model(cx)
        .read(cx)
        .presence
        .get(&chat.id)
        .and_then(Presence::of)
}

/// A chat's avatar: with the presence badge for a person, with the group's or the channel's
/// mark cut into its corner for the others.
fn chat_avatar(
    chat: &ChatItem,
    size: f32,
    presence: Option<Presence>,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let title = shown_title(chat);
    let glyph = match chat.kind {
        ChatKind::Direct => {
            return avatar_with_presence(chat.id, &title, size, presence, l.p.pane, l, cx)
                .into_any_element();
        }
        ChatKind::Group => Icon::Users,
        ChatKind::Announcement | ChatKind::Channel => Icon::Megaphone,
    };
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(avatar(chat.id, &title, size, l, cx))
        .child(
            div()
                .absolute()
                .right(px(-3.))
                .bottom(px(-3.))
                .size(px(20.))
                .rounded_full()
                .bg(c(l.p.pane))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(16.))
                        .rounded_full()
                        .bg(c(l.p.secondary))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(glyph, 10., l.p.muted_foreground)),
                ),
        )
        .into_any_element()
}

/// The count of unread messages on its capsule, drawn only: the row's label says it.
#[must_use]
pub fn count_badge(count: u32, quiet: bool, l: Look) -> Div {
    let shown: SharedString = if count > 999 {
        "999+".into()
    } else {
        count.to_string().into()
    };
    let (plate, ink) = if quiet {
        (l.p.muted_foreground, l.p.background)
    } else {
        (l.p.primary, l.p.primary_foreground)
    };
    div()
        .min_w(px(20.))
        .h(px(20.))
        .px(px(6.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(c(plate))
        .text_size(px(dt::font::CAPTION))
        .font_weight(FontWeight::BOLD)
        .text_color(c(ink))
        .child(shown)
}

/// A line of text with the search's match marked.
#[must_use]
pub fn marked(content: String, range: Option<std::ops::Range<usize>>, l: Look) -> AnyElement {
    match range {
        Some(range) if range.end <= content.len() => StyledText::new(content)
            .with_highlights([(
                range,
                HighlightStyle {
                    background_color: Some(h(l.p.highlight)),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..Default::default()
                },
            )])
            .into_any_element(),
        _ => SharedString::from(content).into_any_element(),
    }
}

/// One chat's row.
pub fn chat_row(
    chat: &ChatItem,
    place: &Place,
    wide: bool,
    l: Look,
    cx: &mut App,
) -> Stateful<Div> {
    let id = chat.id;
    let title = shown_title(chat);
    let when = if chat.last_ms == 0 {
        String::new()
    } else {
        when_label(chat.last_ms)
    };
    let presence = presence_of(chat, cx);
    let shown = model::preview(chat, place.typing, place.open);
    let spoken = model::spoken(chat, &shown, &when, presence.map(Presence::label));
    let unread = model::is_unread(chat);
    let loud = model::is_loud(chat);
    let chosen = place.open && wide;
    let at = Rc::new(Cell::new(point(px(0.), px(0.))));
    let (key_at, a11y_at) = (Rc::clone(&at), Rc::clone(&at));

    let range = place
        .query
        .as_ref()
        .and_then(|q| model::match_range(&title, q));
    let mut title_line = div().flex().items_center().gap_1();
    title_line = title_line.child(
        div()
            .min_w_0()
            .truncate()
            .text_size(px(dt::font::BODY_DESKTOP))
            .line_height(px(20.))
            .text_color(c(l.p.foreground))
            .font_weight(if loud {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .child(marked(title, range, l)),
    );
    if chat.verified {
        title_line = title_line.child(icon(Icon::ShieldCheck, 15., l.p.primary));
    }
    if chat.locked {
        title_line = title_line.child(icon(Icon::Lock, 15., l.p.muted_foreground));
    }
    title_line = title_line.child(div().flex_1().min_w(px(8.)));
    if unread {
        title_line =
            title_line.child(div().size(px(8.)).flex_none().rounded_full().bg(c(if loud {
                l.p.primary
            } else {
                l.p.muted_foreground
            })));
    }
    title_line = title_line.child(
        text(when, dt::font::CAPTION, 16., l.p.muted_foreground)
            .flex_none()
            .whitespace_nowrap(),
    );

    let small = |content: String, ink: dt::Rgba| text(content, dt::font::SMALL, 20., ink);
    let mut preview_line = div().flex().items_center().gap_1();
    match &shown {
        Preview::None if chat.last_ms == 0 => {
            preview_line = preview_line.child(
                small("No messages yet".into(), l.p.muted_foreground)
                    .flex_1()
                    .truncate(),
            );
        }
        Preview::None => {
            preview_line = preview_line.child(div().flex_1());
        }
        Preview::Typing => {
            preview_line = preview_line.child(
                small(model::typing_words(&place.typists), l.p.primary)
                    .flex_1()
                    .truncate(),
            );
        }
        Preview::Draft(draft) => {
            preview_line = preview_line
                .child(
                    small("Draft:".into(), l.p.primary)
                        .flex_none()
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(
                    small(draft.clone(), l.p.muted_foreground)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                );
        }
        Preview::Message {
            prefix,
            text: words,
        } => {
            if model::failed(chat) {
                preview_line = preview_line.child(icon(Icon::Alert, 14., l.p.warning));
            }
            if chat.last_voice {
                preview_line = preview_line.child(icon(Icon::Mic, 14., l.p.muted_foreground));
            }
            if !prefix.is_empty() {
                preview_line = preview_line.child(
                    small(prefix.trim_end().to_owned(), l.p.muted_foreground)
                        .flex_none()
                        .font_weight(FontWeight::MEDIUM),
                );
            }
            preview_line = preview_line.child(
                small(words.clone(), l.p.muted_foreground)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            );
        }
    }
    if chat.timer_secs > 0 {
        preview_line = preview_line.child(icon(Icon::Timer, 16., l.p.muted_foreground));
    }
    if chat.muted {
        preview_line = preview_line.child(icon(Icon::BellOff, 16., l.p.muted_foreground));
    }
    if chat.state.pinned {
        preview_line = preview_line.child(icon(Icon::Pin, 16., l.p.muted_foreground));
    }
    if chat.mentions > 0 {
        let (plate, ink) = if chat.muted {
            (l.p.muted_foreground, l.p.background)
        } else {
            (l.p.primary, l.p.primary_foreground)
        };
        preview_line = preview_line.child(
            div()
                .size(px(20.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(c(plate))
                .text_size(px(dt::font::CAPTION))
                .font_weight(FontWeight::BOLD)
                .text_color(c(ink))
                .child("@"),
        );
    }
    // The count only when it says more than the dot does.
    if chat.unread > 1 {
        preview_line = preview_line.child(count_badge(chat.unread, chat.muted, l));
    }

    div()
        .id(("chat", key(&id)))
        .role(Role::ListBoxOption)
        .aria_label(SharedString::from(spoken))
        .aria_selected(place.open)
        .aria_position_in_set(place.index + 1)
        .aria_size_of_set(place.count)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .relative()
        .mx_2()
        .px_2()
        .h(px(ROW_H))
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .rounded(px(l.r.control))
        .when(chosen, |el| el.bg(c(l.p.sidebar_accent)))
        .hover(move |s| if chosen { s } else { s.bg(c(l.p.muted)) })
        .focus_visible(move |s| s.bg(c(l.p.accent)).shadow(ring(l)))
        .on_click(move |_, _, cx| nav::open_chat(id, cx))
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                open_menu(id, event.position, window, cx);
                cx.stop_propagation();
            },
        )
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if menu_key(event) {
                open_menu(id, key_at.get(), window, cx);
                cx.stop_propagation();
            }
        })
        .on_a11y_action(AccessibleAction::ShowContextMenu, move |_, window, cx| {
            open_menu(id, a11y_at.get(), window, cx);
        })
        .child(anchor(&at))
        .child(chat_avatar(chat, AVATAR, presence, l, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(title_line)
                .child(preview_line),
        )
}

/// One of the pinned people above the list: a large avatar with a ring while unread, the
/// count on the ring, and the first name under it.
pub fn pinned_tile(
    chat: &ChatItem,
    place: &Place,
    wide: bool,
    l: Look,
    cx: &mut App,
) -> Stateful<Div> {
    let id = chat.id;
    let title = shown_title(chat);
    let when = if chat.last_ms == 0 {
        String::new()
    } else {
        when_label(chat.last_ms)
    };
    let presence = presence_of(chat, cx);
    let shown = model::preview(chat, place.typing, place.open);
    let spoken = model::spoken(chat, &shown, &when, presence.map(Presence::label));
    let unread = model::is_unread(chat);
    let loud = model::is_loud(chat);
    let chosen = place.open && wide;
    let at = Rc::new(Cell::new(point(px(0.), px(0.))));
    let (key_at, a11y_at) = (Rc::clone(&at), Rc::clone(&at));
    let ring_ink = if loud {
        l.p.primary
    } else {
        l.p.muted_foreground
    };
    let mut portrait = div()
        .relative()
        .size(px(60.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .when(unread, |el| el.border_2().border_color(c(ring_ink)))
        .child(chat_avatar(chat, 52., presence, l, cx));
    if chat.unread > 0 {
        portrait = portrait.child(
            div()
                .absolute()
                .top(px(-4.))
                .right(px(-6.))
                .child(count_badge(chat.unread, chat.muted, l)),
        );
    }
    div()
        .id(("pin", key(&id)))
        .role(Role::ListBoxOption)
        .aria_label(SharedString::from(spoken))
        .aria_selected(place.open)
        .aria_position_in_set(place.index + 1)
        .aria_size_of_set(place.count)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .relative()
        .min_w_0()
        .px_1()
        .py_2()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .rounded(px(l.r.control))
        .when(chosen, |el| el.bg(c(l.p.sidebar_accent)))
        .hover(move |s| if chosen { s } else { s.bg(c(l.p.muted)) })
        .focus_visible(move |s| s.shadow(ring(l)))
        .on_click(move |_, _, cx| nav::open_chat(id, cx))
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                open_menu(id, event.position, window, cx);
                cx.stop_propagation();
            },
        )
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if menu_key(event) {
                open_menu(id, key_at.get(), window, cx);
                cx.stop_propagation();
            }
        })
        .on_a11y_action(AccessibleAction::ShowContextMenu, move |_, window, cx| {
            open_menu(id, a11y_at.get(), window, cx);
        })
        .child(anchor(&at))
        .child(portrait)
        .child(
            text(
                model::first_name(&title),
                dt::font::CAPTION,
                16.,
                l.p.foreground,
            )
            .w_full()
            .text_center()
            .truncate()
            .font_weight(if loud {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            }),
        )
}

/// Says what a change to a chat's record did, or why the core refused it.
fn said(result: Result<(), CoreError>, done: Option<&'static str>, cx: &mut App) {
    match result {
        Ok(()) => {
            if let Some(done) = done {
                toast::show(done, cx);
            }
        }
        Err(e) => toast::show(sentence(&e.to_string()), cx),
    }
}

/// The core's words as a sentence: a capital first and a full stop.
#[must_use]
pub fn sentence(words: &str) -> String {
    let mut chars = words.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out: String = first.to_uppercase().chain(chars).collect();
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

/// Opens the menu of chat `id` at `at`.
pub fn open_menu(id: [u8; 16], at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let Some(chat) = app_model(cx).read(cx).chat(id).cloned() else {
        return;
    };
    overlay::menu_wide(at, menu_items(&chat, at), 232., window, cx);
}

/// A chat's menu, its labels following the chat's state.
fn menu_items(chat: &ChatItem, at: Point<Pixels>) -> Vec<MenuItem> {
    let id = chat.id;
    let title = shown_title(chat);
    let mut items = Vec::new();
    if !chat.request {
        items.push(
            item("Open in new window", move |_, cx| {
                crate::desktop::pop_out(id, cx)
            })
            .icon(Icon::Maximize),
        );
    }
    if model::in_inbox(chat) {
        let pinned = chat.state.pinned;
        items.push(
            item(
                if pinned { "Unpin chat" } else { "Pin chat" },
                move |_, cx| {
                    said(core(cx).set_pinned(id, !pinned), None, cx);
                },
            )
            .icon(Icon::Pin),
        );
    }
    if chat.muted {
        items.push(
            item("Unmute notifications", move |_, cx| {
                said(
                    core(cx).set_muted_until(id, 0),
                    Some("Notifications on"),
                    cx,
                );
            })
            .icon(Icon::Bell),
        );
    } else {
        items.push(
            item("Mute notifications…", move |window, cx| {
                overlay::menu_wide(at, mute_items(id), 232., window, cx);
            })
            .icon(Icon::BellOff),
        );
    }
    let archived = chat.state.archived;
    items.push(
        item(
            if archived {
                "Unarchive chat"
            } else {
                "Archive chat"
            },
            move |_, cx| {
                said(
                    core(cx).set_archived(id, !archived),
                    Some(if archived {
                        "Chat unarchived"
                    } else {
                        "Chat archived"
                    }),
                    cx,
                );
            },
        )
        .icon(Icon::Archive),
    );
    let unread = model::is_unread(chat);
    items.push(
        item(
            if unread {
                "Mark as read"
            } else {
                "Mark as unread"
            },
            move |_, cx| {
                if unread {
                    said(core(cx).set_marked_unread(id, false), None, cx);
                    send(
                        cx,
                        move |core| async move { core.mark_read(id).await },
                        |answer, cx| said(answer, None, cx),
                    );
                } else {
                    said(core(cx).set_marked_unread(id, true), None, cx);
                }
            },
        )
        .icon(Icon::Check),
    );
    let favourite = chat.state.favourite;
    items.push(
        item(
            if favourite {
                "Remove from favourites"
            } else {
                "Add to favourites"
            },
            move |_, cx| {
                said(
                    core(cx).set_favourite(id, !favourite),
                    Some(if favourite {
                        "Removed from favourites"
                    } else {
                        "Added to favourites"
                    }),
                    cx,
                );
            },
        )
        .icon(Icon::Heart),
    );
    items.push(
        item("Add to list…", move |window, cx| {
            overlay::menu_wide(at, list_items(id, cx), 232., window, cx);
        })
        .icon(Icon::Layers),
    );
    let locked = chat.locked;
    items.push(
        item(
            if locked { "Unlock chat" } else { "Lock chat" },
            move |_, cx| {
                set_locked(id, !locked, cx);
            },
        )
        .icon(if locked { Icon::Unlock } else { Icon::Lock }),
    );
    if chat.kind == ChatKind::Direct {
        let blocked = chat.blocked;
        let who = title.clone();
        items.push(
            item(
                if blocked { "Unblock" } else { "Block" },
                move |window, cx| {
                    if blocked {
                        send(
                            cx,
                            move |core| async move { core.unblock(id).await },
                            |answer, cx| said(answer, Some("Unblocked"), cx),
                        );
                    } else {
                        confirm_block(id, &who, window, cx);
                    }
                },
            )
            .icon(Icon::Ban),
        );
    }
    let group = chat.kind != ChatKind::Direct;
    items.push(
        item("Delete chat", move |window, cx| {
            confirm_delete(id, &title, group, window, cx)
        })
        .icon(Icon::Trash)
        .danger()
        .rule(),
    );
    items
}

/// How long to mute for.
fn mute_items(id: [u8; 16]) -> Vec<MenuItem> {
    const HOUR: u64 = 3_600_000;
    [
        ("For 1 hour", Some(HOUR)),
        ("For 8 hours", Some(8 * HOUR)),
        ("For 1 week", Some(7 * 24 * HOUR)),
        ("Always", None),
    ]
    .into_iter()
    .map(|(label, length)| {
        item(label, move |_, cx| {
            let until = length.map_or(MUTED_ALWAYS, |ms| now_ms().saturating_add(ms));
            said(
                core(cx).set_muted_until(id, until),
                Some("Notifications muted"),
                cx,
            );
        })
    })
    .collect()
}

/// The person's lists, the ones the chat is in checked, and the way to a new one.
fn list_items(id: [u8; 16], cx: &mut App) -> Vec<MenuItem> {
    let (names, mine) = {
        let app = app_model(cx).read(cx);
        (
            model::list_names(&app.settings.lists, &app.chats),
            app.chat(id)
                .map(|c| c.state.lists.clone())
                .unwrap_or_default(),
        )
    };
    let mut items: Vec<MenuItem> = names
        .into_iter()
        .map(|name| {
            let on = mine.contains(&name);
            let mut next = mine.clone();
            if on {
                next.retain(|l| l != &name);
            } else {
                next.push(name.clone());
            }
            let done = if on {
                format!("Removed from {name}")
            } else {
                format!("Added to {name}")
            };
            item(name, move |_, cx| {
                match core(cx).set_chat_lists(id, next.clone()) {
                    Ok(()) => toast::show(done.clone(), cx),
                    Err(e) => toast::show(sentence(&e.to_string()), cx),
                }
            })
            .checked(on)
        })
        .collect();
    let new = item("New list…", super::pages::lists).icon(Icon::Plus);
    items.push(if items.is_empty() { new } else { new.rule() });
    items
}

/// Locks or unlocks a chat on this device. A chat is locked only once the app has a
/// passcode: that is what opens the locked chats.
fn set_locked(id: [u8; 16], locked: bool, cx: &mut App) {
    send(
        cx,
        move |core| async move {
            if locked && !core.app_lock_status().await?.on {
                return Ok(false);
            }
            core.set_locked(id, locked).await?;
            Ok::<bool, CoreError>(true)
        },
        move |answer, cx| match answer {
            Ok(true) => {
                if locked && nav::current_chat(cx) == Some(id) {
                    nav::close_chat(cx);
                }
                toast::show(
                    if locked {
                        "Chat locked. Find it in Locked chats."
                    } else {
                        "Chat unlocked"
                    },
                    cx,
                );
            }
            Ok(false) => toast::show(
                "Set an app passcode first (Privacy → App lock): it opens locked chats.",
                cx,
            ),
            Err(e) => toast::show(sentence(&e.to_string()), cx),
        },
    );
}

/// Asks, then blocks the person.
pub fn confirm_block(id: [u8; 16], who: &str, window: &mut Window, cx: &mut App) {
    overlay::confirm(
        &format!("Block {who}?"),
        "They won't be able to message or call you, and they won't be told.",
        "Block",
        window,
        cx,
        move |_, cx| {
            send(
                cx,
                move |core| async move { core.block(id).await },
                |answer, cx| said(answer, Some("Blocked"), cx),
            );
        },
    );
}

/// Asks, then deletes the chat from this device; the conversation closes if it was open.
pub fn confirm_delete(id: [u8; 16], title: &str, group: bool, window: &mut Window, cx: &mut App) {
    let (ask, words) = if group {
        (
            format!("Delete \u{201C}{title}\u{201D}?"),
            "If you're still in it, you'll leave it first. Its messages are deleted from this device; the others keep theirs.",
        )
    } else {
        (
            format!("Delete chat with {title}?"),
            "Its messages are deleted from this device. Others in the chat keep their copy.",
        )
    };
    overlay::confirm(&ask, words, "Delete chat", window, cx, move |_, cx| {
        send(
            cx,
            move |core| async move { core.delete_chat(id).await },
            move |answer, cx| {
                if answer.is_ok() && nav::current_chat(cx) == Some(id) {
                    nav::close_chat(cx);
                }
                said(answer, Some("Chat deleted"), cx);
            },
        );
    });
}
