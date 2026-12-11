//! The Calls tab's data: the call history, recorded by the core as each call ends (the NSH
//! app's `CallState::history`, D-0183), and the call links this device made (made, listed and
//! revoked through app-core; joining a link's call is the call controller's, D-0223).

use serde::{Deserialize, Serialize};

use songbird_app_core::calls::{HistoryCall, HistoryOutcome, HistorySync};

use crate::calls::{CallPhase, CallState, EndReason};
use crate::core::{Core, CoreError};
use crate::kv;
use crate::observable::Observable;

/// The most calls the history keeps.
pub const MAX_HISTORY: usize = 300;

/// Which way a call went, as the history shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallDirection {
    Incoming,
    Outgoing,
    Missed,
    /// It never connected: the server refused it or the connection failed.
    Failed,
}

/// One call in the history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallRecord {
    /// The call.
    pub id: [u8; 16],
    /// The chat: the other person of a 1:1 call, or the group.
    pub chat: [u8; 16],
    pub group: bool,
    pub video: bool,
    pub direction: CallDirection,
    /// When it ended (ms since the epoch).
    pub at_ms: u64,
    /// How long it was connected.
    pub secs: u32,
    /// Where the call went on: the device of this account that answered it, or that it moved
    /// to (D-0319), as this device names it (empty when it gave no name).
    #[serde(default)]
    pub elsewhere: Option<String>,
}

/// What the history records for a call that ended for `reason`; `None` for a link's lobby
/// nobody let this device out of. A call answered on, or moved to, another of this account's
/// devices is recorded here too, saying so (D-0319).
#[must_use]
pub(crate) fn direction(
    reason: EndReason,
    incoming: bool,
    connected_ms: Option<u64>,
    ended_ms: u64,
) -> Option<(CallDirection, u32)> {
    let secs = connected_ms.map_or(0, |c| {
        u32::try_from(ended_ms.saturating_sub(c) / 1000).unwrap_or(u32::MAX)
    });
    let reached = connected_ms.is_some();
    Some(match reason {
        EndReason::Missed => (CallDirection::Missed, 0),
        EndReason::NotAdmitted => return None,
        EndReason::Declined | EndReason::AnsweredElsewhere => (CallDirection::Incoming, 0),
        EndReason::TheyDeclined | EndReason::Busy | EndReason::NoAnswer => {
            (CallDirection::Outgoing, 0)
        }
        EndReason::Failed if !reached => (CallDirection::Failed, 0),
        EndReason::Failed | EndReason::Hangup | EndReason::Removed | EndReason::Moved
            if incoming =>
        {
            (CallDirection::Incoming, secs)
        }
        EndReason::Failed | EndReason::Hangup | EndReason::Removed | EndReason::Moved => {
            (CallDirection::Outgoing, secs)
        }
    })
}

/// Follows the call going on and records it when it ends.
#[derive(Debug, Default)]
pub(crate) struct Recorder {
    call: Option<[u8; 16]>,
    incoming: bool,
    connected_ms: Option<u64>,
}

impl Recorder {
    /// The record to keep, once `state` says the call ended.
    pub(crate) fn see(&mut self, state: Option<&CallState>, now_ms: u64) -> Option<CallRecord> {
        let state = state?;
        if self.call != Some(state.id) {
            *self = Self {
                call: Some(state.id),
                incoming: !state.outgoing,
                connected_ms: None,
            };
        }
        match state.phase {
            CallPhase::Connected if self.connected_ms.is_none() => {
                self.connected_ms = Some(now_ms);
                None
            }
            CallPhase::Ended(reason) => {
                // A call carried on from another device counts from when it first connected.
                let connected = state.since_ms.or(self.connected_ms);
                let (direction, secs) = direction(reason, self.incoming, connected, now_ms)?;
                let elsewhere = matches!(reason, EndReason::AnsweredElsewhere | EndReason::Moved)
                    .then(|| state.elsewhere.clone().unwrap_or_default());
                let chat = state.group.or(state.peer)?;
                self.call = None;
                Some(CallRecord {
                    id: state.id,
                    chat,
                    group: state.group.is_some(),
                    video: state.video,
                    direction,
                    at_ms: now_ms,
                    secs,
                    elsewhere,
                })
            }
            _ => None,
        }
    }
}

/// Keeps `record` first in the history and in `view`.
pub(crate) async fn keep(
    actor: &crate::actor::Actor,
    view: &Observable<Vec<CallRecord>>,
    record: CallRecord,
) {
    let list = actor
        .with(move |m| {
            let mut list: Vec<CallRecord> = kv::get_or_default(&m.store, kv::key::CALL_HISTORY);
            // One entry a call: a call answered elsewhere and then carried on here is the one
            // this device was in (D-0319).
            list.retain(|r| r.id != record.id);
            list.insert(0, record);
            list.truncate(MAX_HISTORY);
            if let Err(e) = kv::put(&m.store, kv::key::CALL_HISTORY, &list) {
                log::warn!("a call wasn't kept in the history: {e}");
            }
            list
        })
        .await;
    if let Ok(list) = list {
        view.set(list);
    }
}

/// What one history across this account's devices carries of `record` (D-0319): only a call
/// this device held to its end (a call answered on, or moved to, another device is that
/// device's to tell).
#[must_use]
pub(crate) fn to_sync(record: &CallRecord) -> Option<HistoryCall> {
    if record.elsewhere.is_some() {
        return None;
    }
    let (outcome, outgoing) = match (record.direction, record.secs) {
        (CallDirection::Missed, _) => (HistoryOutcome::Missed, false),
        (CallDirection::Failed, _) => (HistoryOutcome::Failed, true),
        (CallDirection::Incoming, 0) => (HistoryOutcome::Declined, false),
        (CallDirection::Outgoing, 0) => (HistoryOutcome::Missed, true),
        (CallDirection::Incoming, _) => (HistoryOutcome::Accepted, false),
        (CallDirection::Outgoing, _) => (HistoryOutcome::Accepted, true),
    };
    Some(HistoryCall {
        call: record.id,
        video: record.video,
        outcome,
        outgoing,
        started_at_ms: record
            .at_ms
            .saturating_sub(u64::from(record.secs).saturating_mul(1000)),
        secs: record.secs,
        peer: (!record.group).then_some(record.chat),
        group: record.group.then_some(record.chat),
    })
}

/// The record a call from another of this account's devices is here: one that connected
/// names that device (`device`, as this device names it); a missed, declined or failed call is
/// the account's, wherever it rang.
#[must_use]
pub(crate) fn from_sync(c: &HistoryCall, device: &str) -> Option<CallRecord> {
    let (direction, secs, on) = match (c.outcome, c.outgoing) {
        (HistoryOutcome::Accepted, false) => (CallDirection::Incoming, c.secs, true),
        (HistoryOutcome::Accepted, true) => (CallDirection::Outgoing, c.secs, true),
        (HistoryOutcome::Missed, false) => (CallDirection::Missed, 0, false),
        (HistoryOutcome::Declined, false) => (CallDirection::Incoming, 0, false),
        (HistoryOutcome::Missed | HistoryOutcome::Declined, true) => {
            (CallDirection::Outgoing, 0, false)
        }
        (HistoryOutcome::Failed, _) => (CallDirection::Failed, 0, false),
    };
    Some(CallRecord {
        id: c.call,
        chat: c.group.or(c.peer)?,
        group: c.group.is_some(),
        video: c.video,
        direction,
        at_ms: c
            .started_at_ms
            .saturating_add(u64::from(c.secs).saturating_mul(1000)),
        secs,
        elsewhere: on.then(|| device.to_owned()),
    })
}

/// Merges what another of this account's devices said about its history into this one's
/// (D-0319): its calls replace what this device knew of them, unless this device held the call
/// itself; its removals and clears apply here too, and a call removed stays removed.
pub(crate) async fn merge(
    actor: &crate::actor::Actor,
    view: &Observable<Vec<CallRecord>>,
    device: String,
    sync: HistorySync,
) {
    let list = actor
        .with(move |m| {
            let mut list: Vec<CallRecord> = kv::get_or_default(&m.store, kv::key::CALL_HISTORY);
            let mut cleared: u64 = kv::get_or_default(&m.store, kv::key::CALL_HISTORY_CLEARED);
            let mut removed: Vec<[u8; 16]> =
                kv::get_or_default(&m.store, kv::key::CALL_HISTORY_REMOVED);
            if sync.cleared_before_ms > cleared {
                cleared = sync.cleared_before_ms;
                kv::put(&m.store, kv::key::CALL_HISTORY_CLEARED, &cleared)?;
            }
            if !sync.removed.is_empty() {
                for id in &sync.removed {
                    if !removed.contains(id) {
                        removed.push(*id);
                    }
                }
                let over = removed.len().saturating_sub(MAX_HISTORY);
                removed.drain(..over);
                kv::put(&m.store, kv::key::CALL_HISTORY_REMOVED, &removed)?;
            }
            list.retain(|r| r.at_ms > cleared && !removed.contains(&r.id));
            for c in &sync.calls {
                let Some(record) = from_sync(c, &device) else {
                    continue;
                };
                if record.at_ms <= cleared || removed.contains(&record.id) {
                    continue;
                }
                match list.iter().position(|r| r.id == record.id) {
                    // This device held the call itself: its own record stands.
                    Some(i) if list.get(i).is_some_and(|r| r.elsewhere.is_none()) => {}
                    Some(i) => {
                        if let Some(slot) = list.get_mut(i) {
                            *slot = record;
                        }
                    }
                    None => list.push(record),
                }
            }
            list.sort_by_key(|r| std::cmp::Reverse(r.at_ms));
            list.truncate(MAX_HISTORY);
            kv::put(&m.store, kv::key::CALL_HISTORY, &list).map(|()| list)
        })
        .await;
    match list {
        Ok(Ok(list)) => view.set(list),
        Ok(Err(e)) => log::warn!("another device's call history wasn't merged: {e}"),
        Err(_) => {}
    }
}

/// A call link this device made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallLinkInfo {
    /// The link to share (`https://songbird.chat/call#…`).
    pub url: String,
    pub name: String,
    pub video: bool,
    /// New people wait in a lobby for this device to let them in.
    pub lobby: bool,
    /// When the server forgets it.
    pub expires_ms: u64,
}

fn info(l: &songbird_app_core::store::StoredCallLink) -> CallLinkInfo {
    CallLinkInfo {
        url: songbird_proto::call_link::CallLink { root: *l.root }.to_link(),
        name: l.name.clone(),
        video: l.video,
        lobby: l.lobby,
        expires_ms: l.expires_ms,
    }
}

/// The longest call link name (app-core's limit, in bytes).
pub const MAX_LINK_NAME: usize = songbird_content::call::MAX_NAME;

impl Core {
    /// The call history, newest first, now and from now on.
    #[must_use]
    pub fn call_history(&self) -> &Observable<Vec<CallRecord>> {
        &self.shared().views.calls
    }

    /// Removes calls from the history (`None`: all of them).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn clear_call_history(&self, ids: Option<Vec<[u8; 16]>>) -> Result<(), CoreError> {
        let s = self.session()?;
        // The same on this account's other devices (D-0319): the calls by id, or everything up
        // to now.
        let sync = match &ids {
            None => HistorySync {
                cleared_before_ms: crate::chats::now_ms(),
                ..HistorySync::default()
            },
            Some(ids) => HistorySync {
                removed: ids.iter().take(256).copied().collect(),
                ..HistorySync::default()
            },
        };
        let mark = sync.clone();
        let list = s
            .actor
            .with(move |m| {
                let mut list: Vec<CallRecord> = match &ids {
                    None => Vec::new(),
                    Some(_) => kv::get_or_default(&m.store, kv::key::CALL_HISTORY),
                };
                if let Some(ids) = &ids {
                    list.retain(|r| !ids.contains(&r.id));
                    let mut removed: Vec<[u8; 16]> =
                        kv::get_or_default(&m.store, kv::key::CALL_HISTORY_REMOVED);
                    removed.extend(
                        ids.iter()
                            .filter(|id| !removed.contains(id))
                            .collect::<Vec<_>>(),
                    );
                    let over = removed.len().saturating_sub(MAX_HISTORY);
                    removed.drain(..over);
                    kv::put(&m.store, kv::key::CALL_HISTORY_REMOVED, &removed)?;
                } else {
                    kv::put(
                        &m.store,
                        kv::key::CALL_HISTORY_CLEARED,
                        &mark.cleared_before_ms,
                    )?;
                }
                kv::put(&m.store, kv::key::CALL_HISTORY, &list).map(|()| list)
            })
            .await??;
        self.shared().views.calls.set(list);
        tell(&s.actor, sync);
        Ok(())
    }

    /// Makes a call link named `name`.
    ///
    /// # Errors
    /// The name's length; the server's or the network's.
    pub async fn create_call_link(
        &self,
        name: String,
        video: bool,
        lobby: bool,
    ) -> Result<CallLinkInfo, CoreError> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(CoreError::Invalid("give the link a name"));
        }
        if name.len() > MAX_LINK_NAME {
            return Err(CoreError::Invalid("that name is too long"));
        }
        let s = self.session()?;
        let link = s
            .actor
            .run(move |m| Box::pin(async move { m.create_call_link(&name, video, lobby).await }))
            .await?
            .map_err(|_| CoreError::Refused("The link couldn't be made. Try again.".into()))?;
        Ok(info(&link))
    }

    /// The call links this device made and the server still keeps, newest first.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn call_links(&self) -> Result<Vec<CallLinkInfo>, CoreError> {
        let s = self.session()?;
        let links = s.actor.with(|m| m.call_links()).await??;
        Ok(links.iter().rev().map(info).collect())
    }

    /// Revokes a link this device made: nobody can join it again, and its call ends.
    ///
    /// # Errors
    /// Not a call link; the server's or the network's.
    pub async fn revoke_call_link(&self, url: String) -> Result<(), CoreError> {
        let root = songbird_proto::call_link::CallLink::parse(url.trim())
            .ok_or(CoreError::Invalid("that isn't a call link"))?
            .root;
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.revoke_call_link(&root).await }))
            .await?
            .map_err(|_| CoreError::Refused("The link couldn't be revoked. Try again.".into()))
    }

    /// Whether `url` is a call link, and its name when this device made it.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn describe_call_link(&self, url: String) -> Result<Option<CallLinkInfo>, CoreError> {
        let Some(link) = songbird_proto::call_link::CallLink::parse(url.trim()) else {
            return Ok(None);
        };
        let own = self.call_links().await?.into_iter().find(|l| {
            songbird_proto::call_link::CallLink::parse(&l.url).map(|x| x.root) == Some(link.root)
        });
        Ok(Some(own.unwrap_or(CallLinkInfo {
            url: link.to_link(),
            name: String::new(),
            video: true,
            lobby: false,
            expires_ms: 0,
        })))
    }
}

/// Tells this account's other devices `sync` (D-0319), in the background: a device that misses
/// it keeps its own history, as before.
pub(crate) fn tell(actor: &crate::actor::Actor, sync: HistorySync) {
    if sync.calls.is_empty() && sync.removed.is_empty() && sync.cleared_before_ms == 0 {
        return;
    }
    let actor = actor.clone();
    tokio::spawn(async move {
        let sent = actor
            .run(move |m| Box::pin(async move { m.send_call_history(&sync).await }))
            .await;
        if !matches!(sent, Ok(Ok(()))) {
            log::info!("the call history didn't reach the other devices");
        }
    });
}

/// Loads the history into `view`.
pub(crate) async fn load(actor: &crate::actor::Actor, view: &Observable<Vec<CallRecord>>) {
    if let Ok(list) = actor
        .with(|m| kv::get_or_default::<Vec<CallRecord>>(&m.store, kv::key::CALL_HISTORY))
        .await
    {
        view.set(list);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(id: u8, phase: CallPhase) -> CallState {
        CallState {
            id: [id; 16],
            peer: Some([9; 16]),
            group: None,
            video: false,
            phase,
            code: None,
            muted: false,
            reconnecting: false,
            hand: false,
            participants: Vec::new(),
            link: None,
            low_data: false,
            outgoing: phase != CallPhase::Incoming,
            since_ms: None,
            elsewhere: Some("Radu's MacBook".into()),
            moving_to: None,
            carried_from: None,
        }
    }

    #[test]
    fn the_history_follows_the_nsh_apps_rules() {
        assert_eq!(
            direction(EndReason::Missed, true, None, 9),
            Some((CallDirection::Missed, 0))
        );
        assert_eq!(
            direction(EndReason::AnsweredElsewhere, true, None, 9),
            Some((CallDirection::Incoming, 0))
        );
        assert_eq!(
            direction(EndReason::Moved, false, Some(1_000), 61_000),
            Some((CallDirection::Outgoing, 60))
        );
        assert_eq!(direction(EndReason::NotAdmitted, false, None, 9), None);
        assert_eq!(
            direction(EndReason::Declined, true, None, 9),
            Some((CallDirection::Incoming, 0))
        );
        assert_eq!(
            direction(EndReason::NoAnswer, false, None, 9),
            Some((CallDirection::Outgoing, 0))
        );
        assert_eq!(
            direction(EndReason::Failed, false, None, 9),
            Some((CallDirection::Failed, 0))
        );
        assert_eq!(
            direction(EndReason::Hangup, true, Some(1_000), 61_000),
            Some((CallDirection::Incoming, 60))
        );
    }

    #[test]
    fn a_call_is_recorded_once_when_it_ends() {
        let mut r = Recorder::default();
        assert_eq!(r.see(Some(&state(1, CallPhase::Ringing)), 0), None);
        assert_eq!(r.see(Some(&state(1, CallPhase::Connected)), 2_000), None);
        let rec = r
            .see(Some(&state(1, CallPhase::Ended(EndReason::Hangup))), 32_000)
            .unwrap();
        assert_eq!(
            (rec.direction, rec.secs, rec.chat),
            (CallDirection::Outgoing, 30, [9; 16])
        );
        // A new call that rang here and stopped is missed.
        assert_eq!(r.see(Some(&state(2, CallPhase::Incoming)), 40_000), None);
        let rec = r
            .see(Some(&state(2, CallPhase::Ended(EndReason::Missed))), 50_000)
            .unwrap();
        assert_eq!(rec.direction, CallDirection::Missed);
        assert_eq!(rec.elsewhere, None);
        assert_eq!(r.see(None, 60_000), None);
        // Answered on another device: recorded here, naming it (D-0319).
        assert_eq!(r.see(Some(&state(3, CallPhase::Incoming)), 70_000), None);
        let rec = r
            .see(
                Some(&state(3, CallPhase::Ended(EndReason::AnsweredElsewhere))),
                71_000,
            )
            .unwrap();
        assert_eq!(
            (rec.direction, rec.secs, rec.elsewhere.as_deref()),
            (CallDirection::Incoming, 0, Some("Radu's MacBook"))
        );
        // Carried on here from another device: counted from when it first connected.
        let mut carried = state(4, CallPhase::Connecting);
        carried.since_ms = Some(100_000);
        assert_eq!(r.see(Some(&carried), 130_000), None);
        carried.phase = CallPhase::Ended(EndReason::Hangup);
        let rec = r.see(Some(&carried), 160_000).unwrap();
        assert_eq!((rec.direction, rec.secs), (CallDirection::Outgoing, 60));
    }

    fn record(direction: CallDirection, secs: u32, elsewhere: Option<&str>) -> CallRecord {
        CallRecord {
            id: [3; 16],
            chat: [9; 16],
            group: false,
            video: true,
            direction,
            at_ms: 100_000,
            secs,
            elsewhere: elsewhere.map(str::to_owned),
        }
    }

    /// One history across this account's devices (D-0319): a call held here to its end goes
    /// to the others as it was; one that went on elsewhere is that device's to tell.
    #[test]
    fn a_call_crosses_to_the_other_devices_as_it_was() {
        assert_eq!(
            to_sync(&record(CallDirection::Incoming, 0, Some("Ana's iPhone"))),
            None
        );
        let on = "Ana's iPhone";
        for (direction, secs, elsewhere) in [
            (CallDirection::Incoming, 60, Some(on)),
            (CallDirection::Outgoing, 61, Some(on)),
            (CallDirection::Missed, 0, None),
            (CallDirection::Incoming, 0, None),
            (CallDirection::Outgoing, 0, None),
            (CallDirection::Failed, 0, None),
        ] {
            let held = record(direction, secs, None);
            let c = to_sync(&held).unwrap();
            assert_eq!(c.started_at_ms, 100_000 - u64::from(secs) * 1000);
            let there = from_sync(&c, on).unwrap();
            assert_eq!(there, record(direction, secs, elsewhere), "{direction:?}");
        }
        // A group's call names the group; a call naming no chat isn't kept.
        let mut g = record(CallDirection::Outgoing, 5, None);
        g.group = true;
        let c = to_sync(&g).unwrap();
        assert_eq!((c.group, c.peer), (Some([9; 16]), None));
        assert!(from_sync(&HistoryCall { group: None, ..c }, on).is_none());
    }
}
