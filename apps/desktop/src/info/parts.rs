//! What the info pages share: the round actions under a name, a chat's own settings rows,
//! the labels the pages write, and what a chat has shared.

use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, ClickEvent, ClipboardItem, ElementId, FontWeight, Role, SharedString,
    Stateful, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{
    CHAT_THEMES, ChatItem, Core, GroupInfo, MUTED_ALWAYS, MessageBody, MessageItem, Seen,
};

use crate::core::model::{attempt, core, send};
use crate::design::overlay::{self, item};
use crate::design::time::{clock, day_of, now_ms, when_label};
use crate::design::{Icon, Look, c, icon, ring, row, text, toast, wash};

/// A member's role in a group (the screen reader's `Role` is GPUI's).
pub use songbird_session::Role as GroupRole;

/// An element id from a name and an account's or a group's id.
#[must_use]
pub fn el(name: &'static str, id: &[u8; 16]) -> ElementId {
    let mut first = [0u8; 8];
    first.copy_from_slice(&id[..8]);
    ElementId::NamedInteger(name.into(), u64::from_be_bytes(first))
}

/// The first word of a name: "Block Mara".
#[must_use]
pub fn first_word(name: &str) -> &str {
    name.split_whitespace().next().unwrap_or(name)
}

/// "1 member" or "3 members".
#[must_use]
pub fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// How someone is, in words (NSH's `presence_label`).
#[must_use]
pub fn presence_line(seen: &Seen) -> String {
    match seen {
        Seen::Online => "Online".to_owned(),
        Seen::Away => "Away".to_owned(),
        Seen::Busy => "Busy".to_owned(),
        Seen::LastSeen(at) => match day_of(*at) {
            0 => format!("Last seen today at {}", clock(*at)),
            -1 => format!("Last seen yesterday at {}", clock(*at)),
            _ => format!("Last seen {}", when_label(*at)),
        },
        Seen::Recently => "Last seen recently".to_owned(),
    }
}

/// A disappearing-messages timer in words.
#[must_use]
pub fn timer_label(secs: u32) -> String {
    match secs {
        0 => "Off".to_owned(),
        86_400 => "24 hours".to_owned(),
        604_800 => "7 days".to_owned(),
        2_419_200 => "4 weeks".to_owned(),
        s if s % 604_800 == 0 => count(units(s / 604_800), "week", "weeks"),
        s if s % 86_400 == 0 => count(units(s / 86_400), "day", "days"),
        s if s % 3600 == 0 => count(units(s / 3600), "hour", "hours"),
        s => count(units((s / 60).max(1)), "minute", "minutes"),
    }
}

fn units(n: u32) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// Until when a chat is muted.
#[must_use]
pub fn mute_label(chat: &ChatItem) -> String {
    if !chat.muted {
        "Off".to_owned()
    } else if chat.state.muted_until == MUTED_ALWAYS {
        "Always".to_owned()
    } else {
        format!("Until {}", when_until(chat.state.muted_until))
    }
}

/// A moment to come: today's clock, else the day and the clock.
fn when_until(ms: u64) -> String {
    if day_of(ms) == 0 {
        clock(ms)
    } else {
        format!("{} {}", when_label(ms), clock(ms))
    }
}

/// A chat theme's name.
#[must_use]
pub fn theme_label(theme: u8) -> &'static str {
    CHAT_THEMES
        .get(usize::from(theme))
        .copied()
        .unwrap_or("Dusk")
}

/// A role as the member list writes it.
#[must_use]
pub fn role_label(role: GroupRole) -> &'static str {
    match role {
        GroupRole::ReadOnly => "Can read",
        GroupRole::Member => "Member",
        GroupRole::Moderator => "Moderator",
        GroupRole::Admin => "Admin",
        GroupRole::Owner => "Owner",
    }
}

/// Whether a role runs the group.
#[must_use]
pub fn is_admin(role: GroupRole) -> bool {
    matches!(role, GroupRole::Admin | GroupRole::Owner)
}

/// Who to ask when a member can't do something: the owner, else an admin.
#[must_use]
pub fn ask_line(info: &GroupInfo, what: &str) -> String {
    let pick = info
        .members
        .iter()
        .find(|m| m.role == GroupRole::Owner && !m.me)
        .or_else(|| {
            info.members
                .iter()
                .find(|m| m.role == GroupRole::Admin && !m.me)
        });
    match pick {
        Some(p) => format!(
            "Only admins can {what}. Ask {} ({}).",
            p.name,
            role_label(p.role)
        ),
        None => format!("Only admins can {what}."),
    }
}

/// Whether this account may start a call in the group.
#[must_use]
pub fn may_call(info: &GroupInfo) -> bool {
    !info.policy.admins_call || is_admin(info.my_role)
}

/// Whether this account may add people to the group.
#[must_use]
pub fn may_add(info: &GroupInfo) -> bool {
    info.may_moderate || !info.policy.admins_add || is_admin(info.my_role)
}

/// Puts `words` on the clipboard and says `done`.
pub fn copy(words: impl Into<String>, done: &'static str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(words.into()));
    toast::show(done, cx);
}

/// One of the actions under an info page's name: Audio, Video, Search, Add.
pub fn action_tile(
    id: &'static str,
    glyph: Icon,
    label: &'static str,
    l: Look,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .flex_1()
        .min_w_0()
        .max_w(px(96.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .py_3()
        .rounded(px(l.r.card))
        .bg(c(l.p.card))
        .border_1()
        .border_color(c(l.p.border))
        .hover(move |s| s.bg(c(l.p.muted)))
        .active(move |s| s.bg(wash(l.p.foreground, 0.10)))
        .focus_visible(move |s| s.shadow(ring(l)))
        .on_click(on_click)
        .child(icon(glyph, 22., l.p.primary))
        .child(text(label, dt::font::SMALL, 18., l.p.foreground).font_weight(FontWeight::MEDIUM))
}

/// Mutes `chat` until `until_ms` ([`MUTED_ALWAYS`]: always; 0: not at all) and says so.
pub fn set_muted(chat: [u8; 16], until_ms: u64, cx: &mut App) {
    match core(cx).set_muted_until(chat, until_ms) {
        Ok(()) => toast::show(
            if until_ms == 0 {
                "Notifications on"
            } else {
                "Notifications muted"
            },
            cx,
        ),
        Err(e) => toast::show(e.to_string(), cx),
    }
}

/// The menu a "Mute notifications" row opens.
pub fn mute_menu(chat: &ChatItem, event: &ClickEvent, window: &mut Window, cx: &mut App) {
    let id = chat.id;
    let items = if chat.muted {
        vec![item("Unmute", move |_, cx| set_muted(id, 0, cx)).icon(Icon::Bell)]
    } else {
        vec![
            item("For 8 hours", move |_, cx| {
                set_muted(id, now_ms() + 8 * 3_600_000, cx);
            }),
            item("For 1 week", move |_, cx| {
                set_muted(id, now_ms() + 7 * 86_400_000, cx);
            }),
            item("Always", move |_, cx| set_muted(id, MUTED_ALWAYS, cx)),
        ]
    };
    overlay::menu_at_click(event, items, window, cx);
}

/// Locks `chat` on this device, or unlocks it. Locking needs the app lock, which is what
/// opens a locked chat; unlocking asks the person to prove it is them.
pub fn toggle_lock(chat: [u8; 16], locked: bool, window: &mut Window, cx: &mut App) {
    if locked {
        crate::lock::confirm("Unlock this chat", window, cx, move |ok, _, cx| {
            if !ok {
                return;
            }
            send(
                cx,
                move |core| async move { core.set_locked(chat, false).await },
                |done, cx| match done {
                    Ok(()) => toast::show("Chat unlocked", cx),
                    Err(e) => toast::show(e.to_string(), cx),
                },
            );
        });
        return;
    }
    let handle = window.window_handle();
    send(
        cx,
        move |core| async move {
            let status = core.app_lock_status().await?;
            if status.on {
                core.set_locked(chat, true).await?;
            }
            Ok::<bool, songbird_session::CoreError>(status.on)
        },
        move |done, cx| match done {
            Ok(true) => toast::show("Chat locked. Find it in Locked chats.", cx),
            Ok(false) => {
                let _closed = handle.update(cx, |_, window, cx| {
                    overlay::ask_first(
                        "Set an app passcode first",
                        "A locked chat opens with your app passcode. Set one in Privacy, App lock.",
                        "Open App lock",
                        window,
                        cx,
                        crate::lock::open_settings,
                    );
                });
            }
            Err(e) => toast::show(e.to_string(), cx),
        },
    );
}

/// A chat's own settings rows: mute, theme, scene, disappearing messages, lock (to).
/// `scene` is the chosen scene's name.
pub fn settings_rows(chat: &ChatItem, scene: Option<SharedString>) -> Vec<AnyElement> {
    let id = chat.id;
    let locked = chat.locked;
    let for_menu = chat.clone();
    vec![
        row("info-mute", "Mute notifications")
            .tile(Icon::BellOff)
            .value(mute_label(chat))
            .on_click(move |event, window, cx| mute_menu(&for_menu, event, window, cx))
            .into_any_element(),
        row("info-tone", "Notification tone")
            .tile(Icon::Bell)
            .value(crate::prefs::tone_title(&chat.state.tone))
            .on_click(move |_, _, cx| crate::prefs::open_chat_sound(id, false, cx))
            .into_any_element(),
        row("info-ring", "Ringtone")
            .tile(Icon::Bell)
            .value(crate::prefs::tone_title(&chat.state.ringtone))
            .on_click(move |_, _, cx| crate::prefs::open_chat_sound(id, true, cx))
            .into_any_element(),
        row("info-theme", "Theme")
            .tile(Icon::Palette)
            .value(theme_label(chat.state.theme))
            .on_click(move |_, window, cx| super::theme::open(id, window, cx))
            .into_any_element(),
        row("info-scene", "Chat scene")
            .tile(Icon::Image)
            .value(scene.unwrap_or_else(|| "None".into()))
            .on_click(move |_, window, cx| super::scene::open(id, window, cx))
            .into_any_element(),
        row("info-timer", "Disappearing messages")
            .tile(Icon::Timer)
            .value(timer_label(chat.timer_secs))
            .on_click(move |_, window, cx| super::theme::open_timer(id, window, cx))
            .into_any_element(),
        row("info-lock", "Lock chat")
            .tile(Icon::Lock)
            .subtitle("Hide it in Locked chats, behind your app passcode")
            .switch(locked)
            .on_click(move |_, window, cx| toggle_lock(id, locked, window, cx))
            .into_any_element(),
    ]
}

/// Whether a message carries a photo or a video.
#[must_use]
pub fn is_media(m: &MessageItem) -> bool {
    matches!(
        m.body,
        MessageBody::Image { .. } | MessageBody::Video { .. }
    )
}

/// Whether a message carries a document.
#[must_use]
pub fn is_doc(m: &MessageItem) -> bool {
    matches!(m.body, MessageBody::File { .. })
}

/// The link a text message carries, with its title: its preview's, else the first address
/// written in it.
#[must_use]
pub fn link_of(m: &MessageItem) -> Option<(String, String)> {
    let MessageBody::Text { text, link, .. } = &m.body else {
        return None;
    };
    if let Some(card) = link
        && !card.url.is_empty()
    {
        return Some((card.url.clone(), card.title.clone()));
    }
    text.split_whitespace()
        .find(|word| word.starts_with("https://") || word.starts_with("http://"))
        .map(|url| {
            let url = url.trim_end_matches(['.', ',', ')', '!', '?']);
            (url.to_owned(), String::new())
        })
}

/// The site of an address: "songbird.chat".
#[must_use]
pub fn site(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// A file's size in words.
#[must_use]
pub fn size_label(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss, reason = "a size shown to one decimal")]
    let b = bytes as f64;
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", b / 1e9)
    } else if bytes >= 1_000_000 {
        format!("{:.1} MB", b / 1e6)
    } else if bytes >= 1000 {
        format!("{:.0} kB", b / 1e3)
    } else {
        format!("{bytes} B")
    }
}

/// A message in one line: its text, else what it is.
#[must_use]
pub fn line_of(m: &MessageItem) -> String {
    match &m.body {
        MessageBody::Text { text, .. } => {
            let text = text.trim();
            if text.is_empty() {
                "Message".to_owned()
            } else {
                text.to_owned()
            }
        }
        MessageBody::Image { caption, gif, .. } => {
            if !caption.trim().is_empty() {
                caption.trim().to_owned()
            } else if *gif {
                "GIF".to_owned()
            } else {
                "Photo".to_owned()
            }
        }
        MessageBody::Video { caption, .. } => {
            if caption.trim().is_empty() {
                "Video".to_owned()
            } else {
                caption.trim().to_owned()
            }
        }
        MessageBody::Voice { .. } => "Voice message".to_owned(),
        MessageBody::File { name, .. } => {
            if name.is_empty() {
                "File".to_owned()
            } else {
                name.clone()
            }
        }
        MessageBody::Poll { question, .. } => format!("Poll: {question}"),
        MessageBody::LocationRequest { .. } => "Location request".to_owned(),
        MessageBody::Event { title, .. } => format!("Event: {title}"),
        MessageBody::Contact { name, .. } => format!("Contact: {name}"),
        MessageBody::Location { label, .. } => {
            if label.is_empty() {
                "Location".to_owned()
            } else {
                label.clone()
            }
        }
        MessageBody::Sticker { emoji, .. } => format!("{emoji} Sticker").trim_start().to_owned(),
        MessageBody::ViewOnce { photo, .. } => {
            if *photo {
                "View-once photo".to_owned()
            } else {
                "View-once video".to_owned()
            }
        }
        MessageBody::Deleted => "Deleted message".to_owned(),
    }
}

/// What a chat has shared, as its info page shows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shelf {
    /// How many photos, videos, documents and links.
    pub count: usize,
    /// The newest eight: photos and videos first, then documents, then links.
    pub strip: Vec<MessageItem>,
    /// How many starred messages.
    pub starred: usize,
}

/// A chat's messages on this device, newest first (up to 2,000, read in pages).
pub async fn messages_of(core: &Arc<Core>, chat: [u8; 16]) -> Vec<MessageItem> {
    let mut all = Vec::new();
    let mut before = None;
    for _ in 0..10 {
        let Ok(page) = core.messages(chat, before, 200).await else {
            break;
        };
        let full = page.len() == 200;
        before = page.first().map(|m| m.sent_ms);
        all.extend(page.into_iter().rev());
        if !full || before.is_none() {
            break;
        }
    }
    all
}

/// Reads what `chat` has shared.
pub async fn shelf_of(core: &Arc<Core>, chat: [u8; 16]) -> Shelf {
    let all = messages_of(core, chat).await;
    let media = all.iter().filter(|m| is_media(m));
    let docs = all.iter().filter(|m| is_doc(m));
    let links = all.iter().filter(|m| link_of(m).is_some());
    let count = media.clone().count() + docs.clone().count() + links.clone().count();
    let strip = media.chain(docs).chain(links).take(8).cloned().collect();
    let starred = core
        .starred()
        .await
        .map(|all| all.iter().filter(|m| m.chat == chat).count())
        .unwrap_or(0);
    Shelf {
        count,
        strip,
        starred,
    }
}

/// A link in the strip: its glyph and a short name on the accent.
pub fn link_tile(
    id: ElementId,
    title: &str,
    side: f32,
    l: Look,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<gpui_kit::Div> {
    let title: SharedString = title.to_owned().into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(SharedString::from(format!("Link: {title}")))
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .size(px(side))
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .p(px(4.))
        .rounded(px(l.r.small))
        .bg(c(l.p.accent))
        .overflow_hidden()
        .focus_visible(move |s| s.shadow(ring(l)))
        .on_click(on_click)
        .child(icon(Icon::Link, 20., l.p.primary))
        .child(
            // A site is one word: cut short at its end, never broken inside.
            text(title, 10., 12., l.p.foreground)
                .w_full()
                .text_center()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis(),
        )
}

/// Deletes `chat` from this device after asking, then closes it.
pub fn delete_chat(chat: [u8; 16], title: &str, window: &mut Window, cx: &mut App) {
    overlay::confirm(
        &format!("Delete chat with {title}?"),
        "Its messages are deleted from this device. Others in the chat keep their copy.",
        "Delete",
        window,
        cx,
        move |_, cx| {
            crate::shell::nav::close_chat(cx);
            attempt(cx, "Couldn't delete the chat", move |core| async move {
                core.delete_chat(chat).await
            });
            toast::show("Chat deleted", cx);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timers_read_as_the_choices() {
        assert_eq!(timer_label(0), "Off");
        assert_eq!(timer_label(86_400), "24 hours");
        assert_eq!(timer_label(604_800), "7 days");
        assert_eq!(timer_label(2_419_200), "4 weeks");
        assert_eq!(timer_label(3600), "1 hour");
    }

    #[test]
    fn a_site_is_the_address_without_its_path() {
        assert_eq!(site("https://songbird.chat/help/x?y"), "songbird.chat");
        assert_eq!(site("songbird.chat"), "songbird.chat");
    }

    #[test]
    fn counts_agree_in_number() {
        assert_eq!(count(1, "member", "members"), "1 member");
        assert_eq!(count(3, "member", "members"), "3 members");
    }
}
