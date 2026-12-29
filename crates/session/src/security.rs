//! Security notices: what app-core's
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
//! chat. Nudges leave a line the same way ("You sent a nudge", "They sent you a nudge"):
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
const TIMER_SET: u8 = 5;
const SCENE_SET: u8 = 7;
const SEALED_REFUSED: u8 = songbird_app_core::store::NOTICE_SEALED_REFUSED;
const MISSED: u8 = songbird_app_core::store::NOTICE_MISSED;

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
    /// The disappearing-messages timer was set (`secs` 0: off), by this account (`mine`) or by
    /// [`ChatNotice::who`].
    TimerChanged {
        /// The new timer (seconds; 0 off).
        secs: u32,
        /// This account set it.
        mine: bool,
    },
    /// The chat's scene was set for both people (`removed`: taken away), by this account
    /// (`mine`) or by [`ChatNotice::who`].
    SceneChanged {
        /// The shared scene was taken away.
        removed: bool,
        /// This account set it.
        mine: bool,
    },
    /// The server kept refusing to deliver this account's messages here sealed, with no reason
    /// this device could find: they went identified, the server seeing who sent them.
    /// "Only send sealed" stops that.
    SealedRefused,
    /// This device was away for more than 30 days, and the server had deleted messages of this
    /// group before it could read them (`certain`), or may have.
    Missed {
        /// Messages are missing, not only possibly.
        certain: bool,
    },
}

/// A line in a chat, placed among its messages by time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatNotice {
    /// When this device noticed it (ms).
    pub at_ms: u64,
    /// What it says.
    pub kind: ChatNoticeKind,
    /// The name of whoever it is about (a timer's setter), empty when none or this account.
    pub who: String,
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
    fn from_row(
        (at_ms, kind, count, who): songbird_app_core::store::ChatNoticeRow,
        me: &[u8; 16],
        names: &crate::profile::Names,
    ) -> Option<Self> {
        let account = <[u8; 16]>::try_from(who.as_slice()).ok();
        let mine = account.as_ref() == Some(me);
        let kind = match kind {
            NEW_DEVICES => ChatNoticeKind::NewDevices { count },
            NOT_IN_LOG => ChatNoticeKind::KeyLogMismatch,
            NUDGE_SENT => ChatNoticeKind::NudgeSent,
            NUDGE_RECEIVED => ChatNoticeKind::NudgeReceived,
            TIMER_SET => ChatNoticeKind::TimerChanged { secs: count, mine },
            SCENE_SET => ChatNoticeKind::SceneChanged {
                removed: count == 0,
                mine,
            },
            SEALED_REFUSED => ChatNoticeKind::SealedRefused,
            MISSED => ChatNoticeKind::Missed {
                certain: count != 0,
            },
            _ => return None,
        };
        let who = match account {
            Some(a) if !mine => crate::profile::display_name(names, &a),
            _ => String::new(),
        };
        Some(Self { at_ms, kind, who })
    }
}

/// Keeps the line a timer change leaves in `chat`: set by `by` to `secs`.
pub(crate) fn keep_timer(
    m: &crate::actor::Core,
    chat: &[u8; 16],
    by: &[u8; 16],
    secs: u32,
) -> songbird_app_core::Result<()> {
    m.store
        .add_chat_notice_by(chat, crate::chats::now_ms(), TIMER_SET, secs, by)
}

/// Keeps the line a scene set for both leaves in `chat`: by `by`, `set` or taken
/// away.
pub(crate) fn keep_scene(
    m: &crate::actor::Core,
    chat: &[u8; 16],
    by: &[u8; 16],
    set: bool,
) -> songbird_app_core::Result<()> {
    m.store
        .add_chat_notice_by(chat, crate::chats::now_ms(), SCENE_SET, u32::from(set), by)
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
    let me = m.local().account;
    let names = crate::profile::people(m);
    Ok(m.store
        .chat_notices(chat, since_ms)?
        .into_iter()
        .filter_map(|row| ChatNotice::from_row(row, &me, &names))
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
            // A line goes in a chat this device has with them.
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
        let (me, them) = ([1; 16], [2; 16]);
        let mut names = crate::profile::Names::new();
        names.insert(
            crate::wire::hex(&them),
            crate::profile::Known {
                name: "Ana".into(),
                ..Default::default()
            },
        );
        let read = |row: (u64, u8, u32, Vec<u8>)| ChatNotice::from_row(row, &me, &names);
        assert_eq!(
            read((5, NEW_DEVICES, 2, Vec::new())),
            Some(ChatNotice {
                at_ms: 5,
                kind: ChatNoticeKind::NewDevices { count: 2 },
                who: String::new(),
            })
        );
        assert_eq!(
            read((6, NOT_IN_LOG, 0, Vec::new())).map(|n| n.kind),
            Some(ChatNoticeKind::KeyLogMismatch)
        );
        assert_eq!(
            read((8, NUDGE_SENT, 0, Vec::new())).map(|n| n.kind),
            Some(ChatNoticeKind::NudgeSent)
        );
        assert_eq!(
            read((9, NUDGE_RECEIVED, 0, Vec::new())).map(|n| n.kind),
            Some(ChatNoticeKind::NudgeReceived)
        );
        // A timer: this account's, or someone's by name.
        assert_eq!(
            read((10, TIMER_SET, 86_400, me.to_vec())),
            Some(ChatNotice {
                at_ms: 10,
                kind: ChatNoticeKind::TimerChanged {
                    secs: 86_400,
                    mine: true
                },
                who: String::new(),
            })
        );
        let theirs = read((11, TIMER_SET, 0, them.to_vec())).unwrap();
        assert_eq!(
            (theirs.kind, theirs.who.as_str()),
            (
                ChatNoticeKind::TimerChanged {
                    secs: 0,
                    mine: false
                },
                "Ana"
            )
        );
        for (count, certain) in [(0, false), (1, true)] {
            assert_eq!(
                read((12, MISSED, count, Vec::new())).map(|n| n.kind),
                Some(ChatNoticeKind::Missed { certain })
            );
        }
        assert_eq!(read((7, 9, 0, Vec::new())), None);
    }
}
