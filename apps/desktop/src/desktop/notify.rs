//! Desktop notifications (DT-10, NT-1, MSG-95, MSG-96, GAP-5, GAP-21).
//!
//! The core decides what deserves one, on the device (`CoreEvent::Notice`): the switches for
//! direct messages, groups, reactions and calls, muted chats, the chat being read in a window
//! in front, hidden content, a supervised child's quiet hours, the tone or "None". Here it is
//! shown with the system's notification centre, one per chat (a newer one replaces it), with
//! the message tone; Mark as read is a real button on a message's notification; pressing one
//! brings the main window forward with its chat open. The Dock icon's badge is the core's
//! unread count. Timed mutes end by themselves: the core rebuilds its views every minute
//! (NT-5), and the badge follows them.
//!
//! macOS delivers notifications only to an app that runs from its bundle (Songbird.app), and
//! asks the person once, the first time one is shown; GPUI does both.

use gpui_kit::{
    App, Global, Subscription, SystemNotification, SystemNotificationAction,
    SystemNotificationResponse,
};
use songbird_session::{CoreEvent, Notice, NoticeKind};

use crate::core::model::{attempt, core, model};
use crate::shell::nav;

/// The id of a message notification's Mark as read button.
const MARK_READ: &str = "mark-read";

/// A chat's message tone sounds once in this long: an album's photos each bring a notice, and
/// the newest replaces the banner, but one album is one chirp.
const TONE_GAP: std::time::Duration = std::time::Duration::from_secs(2);

struct Notices {
    badge: Option<u32>,
    /// The chat whose tone sounded last, and when.
    last_tone: Option<([u8; 16], std::time::Instant)>,
    /// The chats with a notification up, and whether the list has counted them unread since:
    /// only an unread chat that turned read takes its notification back, never one whose
    /// count the list hasn't caught up with yet.
    up: Vec<([u8; 16], bool)>,
    /// Every notice shown since the app started, for the development driver.
    #[cfg(feature = "dev-tls")]
    shown: Vec<Notice>,
    _subscriptions: Vec<Subscription>,
}

impl Global for Notices {}

pub fn install(cx: &mut App) {
    let model = model(cx);
    let subscriptions = vec![
        cx.subscribe(&model, |_, event: &CoreEvent, cx| {
            if let CoreEvent::Notice(notice) = event {
                show(notice, cx);
            }
        }),
        cx.observe(&model, |_, cx| {
            follow_badge(cx);
            take_back_read(cx);
        }),
    ];
    cx.set_global(Notices {
        badge: None,
        up: Vec::new(),
        last_tone: None,
        #[cfg(feature = "dev-tls")]
        shown: Vec::new(),
        _subscriptions: subscriptions,
    });
    cx.on_system_notification_response(pressed);
    follow_badge(cx);
}

/// A notice's tag: one per chat, so a newer notice replaces the older.
fn tag(chat: &[u8; 16]) -> String {
    format!("chat:{}", nav::hex(chat))
}

fn chat_of(tag: &str) -> Option<[u8; 16]> {
    let hex = tag.strip_prefix("chat:")?;
    if hex.len() != 32 {
        return None;
    }
    let mut id = [0u8; 16];
    for (i, byte) in id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(id)
}

/// Shows `notice` with the system.
fn show(notice: &Notice, cx: &mut App) {
    let up = &mut cx.global_mut::<Notices>().up;
    if !up.iter().any(|(chat, _)| *chat == notice.chat) {
        up.push((notice.chat, false));
    }
    // A call rings with the call's own sound; a message or a reaction gets the message tone,
    // once for an album's photos.
    let tone = (!notice.silent && notice.kind != NoticeKind::Call) && {
        let now = std::time::Instant::now();
        let notices = cx.global_mut::<Notices>();
        let again = notices
            .last_tone
            .is_some_and(|(chat, at)| chat == notice.chat && now.duration_since(at) < TONE_GAP);
        if !again {
            notices.last_tone = Some((notice.chat, now));
        }
        !again
    };
    let message = notice.kind == NoticeKind::Message;
    // On macOS a message's notification carries its tone as its own sound, which Focus and Do
    // Not Disturb silence (D-0325). The system plays a notification's sound only while the app
    // is behind another; in front, the app plays the tone itself.
    #[cfg(target_os = "macos")]
    if notice.kind != NoticeKind::Call && super::mac_notify::available() {
        let in_front = cx.active_window().is_some();
        let posted = super::mac_notify::post(super::mac_notify::Post {
            tag: tag(&notice.chat),
            title: notice.title.clone(),
            body: notice.body.clone(),
            mark_read: message.then_some((MARK_READ, "Mark as read")),
            sound: (tone && !in_front)
                .then(|| crate::prefs::tone_file(&notice.tone))
                .flatten(),
        });
        if posted {
            if tone && in_front {
                let _started = crate::prefs::play_tone(&notice.tone);
            }
            #[cfg(feature = "dev-tls")]
            cx.global_mut::<Notices>().shown.push(notice.clone());
            return;
        }
    }
    let actions = if message {
        vec![SystemNotificationAction {
            id: MARK_READ.into(),
            label: "Mark as read".into(),
        }]
    } else {
        Vec::new()
    };
    cx.show_system_notification(SystemNotification {
        tag: tag(&notice.chat).into(),
        title: notice.title.clone().into(),
        body: notice.body.clone().into(),
        actions,
    });
    if tone {
        // Songbird's own tones through cpal, the same on the three systems (D-0292).
        let _started = crate::prefs::play_tone(&notice.tone);
    }
    #[cfg(feature = "dev-tls")]
    cx.global_mut::<Notices>().shown.push(notice.clone());
}

/// A notification was pressed: its chat opens in the main window, in front; or its Mark as
/// read button was.
pub fn pressed(response: SystemNotificationResponse, cx: &mut App) {
    let Some(chat) = chat_of(&response.tag) else {
        super::shell::show_main_window(cx);
        return;
    };
    if response
        .action_id
        .as_ref()
        .is_some_and(|id| id == MARK_READ)
    {
        attempt(
            cx,
            "Couldn't mark the chat as read",
            move |core| async move { core.mark_read(chat).await },
        );
        return;
    }
    super::shell::in_main_window(cx, move |window, cx| {
        cx.activate(true);
        if crate::lock::is_locked(cx) {
            // The lock screen comes first; the chat stays where it was.
            return;
        }
        let locked_chat = model(cx).read(cx).chat(chat).is_some_and(|c| c.locked);
        if locked_chat {
            crate::lock::confirm("Open this locked chat", window, cx, move |yes, _, cx| {
                if yes {
                    nav::open_chat(chat, cx);
                }
            });
        } else {
            nav::open_chat(chat, cx);
        }
    });
}

/// Takes back the notification of every chat read since (here, or on another device, as
/// WhatsApp does): what the notification centre still shows is what's still unread.
fn take_back_read(cx: &mut App) {
    if cx.global::<Notices>().up.is_empty() {
        return;
    }
    let model = model(cx);
    let mut up = std::mem::take(&mut cx.global_mut::<Notices>().up);
    let mut read = Vec::new();
    {
        let m = model.read(cx);
        up.retain_mut(|(chat, counted)| match m.chat(*chat) {
            Some(c) if c.unread > 0 || c.state.marked_unread => {
                *counted = true;
                true
            }
            // Deleted, or read after it was counted unread.
            None => {
                read.push(*chat);
                false
            }
            Some(_) if *counted => {
                read.push(*chat);
                false
            }
            Some(_) => true,
        });
    }
    cx.global_mut::<Notices>().up = up;
    for chat in read {
        cx.dismiss_system_notification(&tag(&chat)).detach();
    }
}

/// The Dock icon's badge follows the unread count (MSG-96).
fn follow_badge(cx: &mut App) {
    let count = core(cx).badge();
    let notices = cx.global_mut::<Notices>();
    if notices.badge == Some(count) {
        return;
    }
    notices.badge = Some(count);
    #[cfg(target_os = "macos")]
    super::mac::set_badge(count);
}

/// Presses the notification shown last for `title`, as a person would in the notification
/// centre (which the driver can't reach); with `read`, its Mark as read button.
#[cfg(feature = "dev-tls")]
pub fn press_last(title: &str, read: bool, cx: &mut App) -> String {
    let found = cx
        .global::<Notices>()
        .shown
        .iter()
        .rev()
        .find(|n| n.title.starts_with(title))
        .map(|n| n.chat);
    match found {
        Some(chat) => {
            pressed(
                SystemNotificationResponse {
                    tag: gpui_kit::SharedString::from(tag(&chat)),
                    action_id: read.then(|| gpui_kit::SharedString::from(MARK_READ)),
                },
                cx,
            );
            "ok".to_owned()
        }
        None => format!("no notification titled {title}"),
    }
}

/// What the development driver's `state` says: the badge and the notices shown.
#[cfg(feature = "dev-tls")]
pub fn describe(cx: &App) -> String {
    let notices = cx.global::<Notices>();
    let shown: Vec<String> = notices
        .shown
        .iter()
        .map(|n| {
            format!(
                "[{:?} {:?}: {:?} silent={} tone={}]",
                n.kind, n.title, n.body, n.silent, n.tone
            )
        })
        .collect();
    format!(
        "badge={:?} bundled={} notices={} {}",
        notices.badge,
        bundled(),
        shown.len(),
        shown.join(" ")
    )
}

/// Whether the system will deliver notifications to this copy of the app: on macOS only
/// from its bundle.
#[must_use]
pub fn bundled() -> bool {
    #[cfg(target_os = "macos")]
    {
        objc2_foundation::NSBundle::mainBundle()
            .bundleIdentifier()
            .is_some()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_names_its_chat() {
        let chat = [0xab; 16];
        assert_eq!(chat_of(&tag(&chat)), Some(chat));
        assert_eq!(chat_of("chat:12"), None);
        assert_eq!(chat_of("other"), None);
    }
}
