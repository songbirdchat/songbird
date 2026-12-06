//! Security notices (GAP-3, D-0218; the NSH app's `show_notices`, D-0168): what app-core's
//! key transparency and device lists noticed, shown where it belongs.
//!
//! - **A contact's new device** becomes a line in your chat with them, when Settings → Privacy
//!   → Security notifications is on (it is by default).
//! - **A device list the key log doesn't vouch for** becomes a line in that chat whatever the
//!   setting: it can mean the server is lying about someone's devices, which no switch hides.
//! - **This account's own new device** and **a key log that contradicts itself** are alerts
//!   ([`CoreEvent::Security`]); a contradiction also stays in [`Core::key_log_forked`] for the
//!   rest of the session.
//!
//! The lines are this device's own: kept in its store, never sent or synced, removed with the
//! chat. Nudges leave a line the same way ("You sent a nudge", "They sent you a nudge", MSG-8):
//! a nudge itself is never stored as a message.

use songbird_app_core::kt::Notice;

use crate::actor::Actor;
use crate::core::{Core, CoreEvent};
use crate::observable::Observable;
use crate::views::Views;

/// The store's codes for a line's kind.
const NEW_DEVICES: u8 = 1;
const NOT_IN_LOG: u8 = 2;
const NUDGE_SENT: u8 = 3;
const NUDGE_RECEIVED: u8 = 4;

/// What a security line in a chat says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatNoticeKind {
    /// They linked `count` new devices: their safety number changed.
    NewDevices {
        /// How many.
        count: u32,
    },
    /// Songbird's key log doesn't match the devices the server lists for them: check the
    /// safety number before sharing anything sensitive.
    KeyLogMismatch,
    /// This account nudged them.
    NudgeSent,
    /// They nudged this account.
    NudgeReceived,
}

/// A line in a chat, placed among its messages by time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChatNotice {
    /// When this device noticed it (ms).
    pub at_ms: u64,
    /// What it says.
    pub kind: ChatNoticeKind,
}

/// Something about this account the user should know at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityAlert {
    /// `count` new devices were linked to this account: if it wasn't the user, remove them in
    /// Linked devices.
    NewDevices {
        /// How many.
        count: u32,
    },
    /// Songbird's key log contradicts itself: the server may show this account something
    /// others don't see. Check safety numbers in person.
    KeyLogFork,
}

impl ChatNotice {
    fn from_row((at_ms, kind, count): (u64, u8, u32)) -> Option<Self> {
        let kind = match kind {
            NEW_DEVICES => ChatNoticeKind::NewDevices { count },
            NOT_IN_LOG => ChatNoticeKind::KeyLogMismatch,
            NUDGE_SENT => ChatNoticeKind::NudgeSent,
            NUDGE_RECEIVED => ChatNoticeKind::NudgeReceived,
            _ => return None,
        };
        Some(Self { at_ms, kind })
    }
}

/// Keeps the line a nudge leaves in the direct chat with `account` (`sent`: this account
/// nudged them).
pub(crate) fn keep_nudge(
    m: &crate::actor::Core,
    account: &[u8; 16],
    sent: bool,
) -> songbird_app_core::Result<()> {
    let kind = if sent { NUDGE_SENT } else { NUDGE_RECEIVED };
    m.store
        .add_chat_notice(account, crate::chats::now_ms(), kind, 0)
}

/// `chat`'s lines since `since_ms`, oldest first.
pub(crate) fn lines(
    m: &crate::actor::Core,
    chat: &[u8; 16],
    since_ms: u64,
) -> songbird_app_core::Result<Vec<ChatNotice>> {
    Ok(m.store
        .chat_notices(chat, since_ms)?
        .into_iter()
        .filter_map(ChatNotice::from_row)
        .collect())
}

/// Takes app-core's queued notices: lines go into their chats, alerts are answered.
pub(crate) async fn drain(actor: &Actor, views: &Views) -> Vec<SecurityAlert> {
    let contacts_too = views.settings.get().security_notifications;
    let now = crate::chats::now_ms();
    let taken = actor
        .with(move |m| -> songbird_app_core::Result<Vec<SecurityAlert>> {
            let notices = m.take_notices()?;
            if notices.is_empty() {
                return Ok(Vec::new());
            }
            let me = m.local().account;
            // A line goes in a chat this device has with them (as the NSH app's did).
            let chats: Vec<[u8; 16]> = m
                .store
                .chats()?
                .into_iter()
                .filter(|c| !c.group)
                .map(|c| c.id)
                .collect();
            let mut alerts = Vec::new();
            for n in notices {
                match n {
                    Notice::NewDevices { account, count } if account == me => {
                        alerts.push(SecurityAlert::NewDevices { count });
                    }
                    Notice::NewDevices { account, count } => {
                        if contacts_too && chats.contains(&account) {
                            m.store.add_chat_notice(&account, now, NEW_DEVICES, count)?;
                        }
                    }
                    Notice::ListNotInLog { account } => {
                        if chats.contains(&account) {
                            m.store.add_chat_notice(&account, now, NOT_IN_LOG, 0)?;
                        }
                    }
                    Notice::Fork => alerts.push(SecurityAlert::KeyLogFork),
                }
            }
            Ok(alerts)
        })
        .await;
    match taken {
        Ok(Ok(alerts)) => {
            if alerts.contains(&SecurityAlert::KeyLogFork) {
                views.key_log_forked.set(true);
            }
            alerts
        }
        _ => Vec::new(),
    }
}

/// Passes `alerts` on to the app.
pub(crate) fn announce(
    events: &tokio::sync::broadcast::Sender<CoreEvent>,
    alerts: Vec<SecurityAlert>,
) {
    for a in alerts {
        let _ = events.send(CoreEvent::Security(a));
    }
}

impl Core {
    /// Whether the key log contradicted itself during this session (a fork: the server may be
    /// showing this account something others don't see), now and from now on.
    #[must_use]
    pub fn key_log_forked(&self) -> &Observable<bool> {
        &self.shared().views.key_log_forked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_read_back_as_lines() {
        assert_eq!(
            ChatNotice::from_row((5, NEW_DEVICES, 2)),
            Some(ChatNotice {
                at_ms: 5,
                kind: ChatNoticeKind::NewDevices { count: 2 }
            })
        );
        assert_eq!(
            ChatNotice::from_row((6, NOT_IN_LOG, 0)).map(|n| n.kind),
            Some(ChatNoticeKind::KeyLogMismatch)
        );
        assert_eq!(
            ChatNotice::from_row((8, NUDGE_SENT, 0)).map(|n| n.kind),
            Some(ChatNoticeKind::NudgeSent)
        );
        assert_eq!(
            ChatNotice::from_row((9, NUDGE_RECEIVED, 0)).map(|n| n.kind),
            Some(ChatNoticeKind::NudgeReceived)
        );
        assert_eq!(ChatNotice::from_row((7, 9, 0)), None);
    }
}
