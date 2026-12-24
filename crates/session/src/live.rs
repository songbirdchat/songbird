//! Live location: a position shared with a chat, 1:1 or group, for 15 minutes, an hour
//! or 8 hours, moving as the sharer moves, inside end-to-end encrypted messages. The server
//! relays opaque envelopes and never sees a coordinate.
//!
//! The device that starts a share sends its moves: the app hands every position fix to
//! [`Core::live_location_moved`]; the core sends to each of this device's running shares when
//! the sharer has moved [`MIN_MOVE_M`] (at most every [`MIN_GAP_MS`]) and at least every
//! [`HEARTBEAT_MS`] while still, and sends nothing once a share's time is up. Receivers keep a
//! share's end from its start message and stop showing it as live then, whatever the sender's
//! device does.

use std::collections::HashMap;
use std::sync::Mutex;

use songbird_app_core::store::LiveRow;
use songbird_content::schema;
use songbird_content::validate::{LIVE_DURATIONS_S, MAX_ACCURACY_M};

use crate::core::{Core, CoreError};
use crate::maps::distance_m;

/// Least time between two moves sent for one share.
pub const MIN_GAP_MS: u64 = 10_000;
/// Distance that counts as a move.
pub const MIN_MOVE_M: f64 = 15.0;
/// A still sharer's position is sent again this often ("updated just now").
pub const HEARTBEAT_MS: u64 = 60_000;

/// What was last sent for a share: when, and where.
type Sent = (u64, f64, f64);

/// What was last sent for each share.
static SENT: Mutex<Option<HashMap<[u8; 16], Sent>>> = Mutex::new(None);

/// A running live location, as the screens show it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveShare {
    /// Its chat.
    pub chat: [u8; 16],
    /// The sharer.
    pub author: [u8; 16],
    /// The message that started it.
    pub id: [u8; 16],
    /// Where the sharer is now.
    pub lat: f64,
    /// Degrees.
    pub lon: f64,
    /// Metres (0 unknown).
    pub accuracy_m: u32,
    /// When it ends (this device's clock).
    pub ends_ms: u64,
    /// When it last moved.
    pub updated_ms: u64,
    /// This device sends its moves (it can stop it).
    pub here: bool,
}

fn share(r: &LiveRow, here: bool) -> LiveShare {
    LiveShare {
        chat: r.chat,
        author: r.author,
        id: r.id,
        lat: f64::from(r.lat_e7) / 1e7,
        lon: f64::from(r.lon_e7) / 1e7,
        accuracy_m: r.accuracy_m,
        ends_ms: r.ends_ms,
        updated_ms: r.updated_ms,
        here,
    }
}

/// Whether a fix at `at` (ms) and `(lat, lon)` should be sent, given what was sent last.
#[must_use]
pub(crate) fn due(last: Option<Sent>, at: u64, here: (f64, f64)) -> bool {
    let Some((sent, was_lat, was_lon)) = last else {
        return true;
    };
    let gap = at.saturating_sub(sent);
    gap >= HEARTBEAT_MS || (gap >= MIN_GAP_MS && distance_m((was_lat, was_lon), here) >= MIN_MOVE_M)
}

fn on_earth(lat: f64, lon: f64) -> bool {
    (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)
}

fn accuracy(m: f64) -> u32 {
    if m.is_finite() && m > 0.0 {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::as_conversions,
            reason = "clamped to 0..=100,000"
        )]
        let v = m.min(f64::from(MAX_ACCURACY_M)).ceil() as u32;
        v
    } else {
        0
    }
}

impl Core {
    /// Starts sharing this device's location with `chat` for `seconds` (900, 3,600 or 28,800):
    /// a live location message at `(lat, lon)`. Answers its message ID; the app then hands each
    /// position fix to [`Self::live_location_moved`] until [`Self::live_shares_here`] is empty.
    /// One share per chat: one this device already runs in `chat` ends first.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for another length or a point off the map; the send's.
    pub async fn start_live_location(
        &self,
        chat: impl Into<crate::SendTarget>,
        lat: f64,
        lon: f64,
        accuracy_m: f64,
        seconds: u32,
    ) -> Result<[u8; 16], CoreError> {
        self.start_live(chat, lat, lon, accuracy_m, seconds, None)
            .await
    }

    async fn start_live(
        &self,
        target: impl Into<crate::SendTarget>,
        lat: f64,
        lon: f64,
        accuracy_m: f64,
        seconds: u32,
        answers: Option<schema::MessageRef>,
    ) -> Result<[u8; 16], CoreError> {
        let target = target.into();
        let chat = target.chat();
        if !LIVE_DURATIONS_S.contains(&seconds) {
            return Err(CoreError::Invalid(
                "live location is shared for 15 minutes, 1 hour or 8 hours",
            ));
        }
        if !on_earth(lat, lon) {
            return Err(CoreError::Invalid("that place isn't on the map"));
        }
        let message = schema::Message {
            location: Some(schema::LocationPin {
                latitude_e7: crate::conversation::e7(lat),
                longitude_e7: crate::conversation::e7(lon),
                live_s: seconds,
                accuracy_m: accuracy(accuracy_m),
                answers,
                ..Default::default()
            }),
            ..Default::default()
        };
        self.session()?
            .actor
            .with(move |m| crate::stories::check_target(m, target))
            .await??;
        for old in self.live_shares_here().await? {
            if old.chat == chat {
                self.stop_live_location(old.id).await?;
            }
        }
        let s = self.session()?;
        let id = s
            .actor
            .run(move |m| {
                Box::pin(async move {
                    let id = m.send_message(target, message, "Live location").await?;
                    m.mark_live_here(&id)?;
                    Ok::<_, songbird_app_core::Error>(id)
                })
            })
            .await??;
        if let Ok(mut g) = SENT.lock() {
            g.get_or_insert_default()
                .insert(id, (crate::chats::now_ms(), lat, lon));
        }
        self.shared().views.touch();
        Ok(id)
    }

    /// Asks the people in `chat` where they are: a location request, which each can
    /// answer with where they are, once or live, or decline, for 24 hours.
    ///
    /// # Errors
    /// The send's.
    pub async fn request_location(
        &self,
        chat: impl Into<crate::SendTarget>,
    ) -> Result<[u8; 16], CoreError> {
        let message = schema::Message {
            location_request: Some(schema::LocationRequest {}),
            ..Default::default()
        };
        self.send(chat, message, "Location request".into()).await
    }

    /// Answers location request `id` (by `author`) in `chat` with this device's position: once
    /// (`seconds` 0, `name` the place's name from the map tiles), or live for 900, 3,600 or
    /// 28,800 seconds. Answers the new message's id; for a live one, hand every fix to
    /// [`Self::live_location_moved`] after.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] when it isn't a request in that chat from someone else, it's past
    /// its 24 hours, or for a point off the map; the send's.
    #[allow(
        clippy::too_many_arguments,
        reason = "the request and the answer's fields"
    )]
    pub async fn answer_location_request(
        &self,
        chat: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
        lat: f64,
        lon: f64,
        accuracy_m: f64,
        seconds: u32,
        name: String,
    ) -> Result<[u8; 16], CoreError> {
        self.open_request(chat, author, id).await?;
        let answers = Some(schema::MessageRef {
            author: author.to_vec(),
            message_id: id.to_vec(),
        });
        if seconds > 0 {
            return self
                .start_live(chat, lat, lon, accuracy_m, seconds, answers)
                .await;
        }
        if !on_earth(lat, lon) {
            return Err(CoreError::Invalid("that place isn't on the map"));
        }
        let message = schema::Message {
            location: Some(schema::LocationPin {
                latitude_e7: crate::conversation::e7(lat),
                longitude_e7: crate::conversation::e7(lon),
                name: name.trim().chars().take(200).collect(),
                accuracy_m: accuracy(accuracy_m),
                answers,
                ..Default::default()
            }),
            ..Default::default()
        };
        self.send(chat, message, "Location".into()).await
    }

    /// Declines location request `id` (by `author`) in `chat`: everyone in the chat sees it.
    ///
    /// # Errors
    /// As [`Self::answer_location_request`]; the send's.
    pub async fn decline_location_request(
        &self,
        chat: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
    ) -> Result<(), CoreError> {
        self.open_request(chat, author, id).await?;
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.decline_location(&chat, &author, &id).await }))
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Checks that `(author, id)` is a location request in `chat` this account may still answer.
    async fn open_request(
        &self,
        chat: [u8; 16],
        author: [u8; 16],
        id: [u8; 16],
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        let (row, me) = s
            .actor
            .with(move |m| {
                Ok::<_, songbird_app_core::Error>((
                    m.store.message(&author, &id)?,
                    m.local().account,
                ))
            })
            .await??;
        let row = row
            .filter(|r| r.chat == chat && songbird_app_core::messenger::is_location_request(r))
            .ok_or(CoreError::Invalid(
                "that location request isn't in this chat",
            ))?;
        if row.author == me {
            return Err(CoreError::Invalid("you asked for this location yourself"));
        }
        if crate::chats::now_ms() >= crate::conversation::request_open_until(&row) {
            return Err(CoreError::Invalid(
                "this location request is more than a day old",
            ));
        }
        Ok(())
    }

    /// A new position of this device: sent to each of its running shares that is due one.
    /// Answers how many shares are still running here (0: the app stops following the
    /// location).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a point off the map; no session.
    pub async fn live_location_moved(
        &self,
        lat: f64,
        lon: f64,
        accuracy_m: f64,
    ) -> Result<u32, CoreError> {
        if !on_earth(lat, lon) {
            return Err(CoreError::Invalid("that place isn't on the map"));
        }
        let s = self.session()?;
        let running = s.actor.with(|m| m.live_here()).await??;
        let now = crate::chats::now_ms();
        let due_ids: Vec<[u8; 16]> = {
            let g = SENT
                .lock()
                .map_err(|_| CoreError::Invalid("live location"))?;
            running
                .iter()
                .filter(|r| {
                    due(
                        g.as_ref().and_then(|m| m.get(&r.id)).copied(),
                        now,
                        (lat, lon),
                    )
                })
                .map(|r| r.id)
                .collect()
        };
        let acc = accuracy(accuracy_m);
        for id in due_ids {
            // One share failing to send (offline) doesn't hold up the others; the outbox
            // retries a 1:1 update, and the next fix supersedes it anyway.
            let sent = s
                .actor
                .run(move |m| {
                    Box::pin(async move { m.update_live_location(&id, lat, lon, acc, false).await })
                })
                .await;
            if matches!(sent, Ok(Ok(true)))
                && let Ok(mut g) = SENT.lock()
            {
                g.get_or_insert_default().insert(id, (now, lat, lon));
            }
        }
        if let Ok(mut g) = SENT.lock()
            && let Some(m) = g.as_mut()
        {
            m.retain(|id, _| running.iter().any(|r| r.id == *id));
        }
        self.shared().views.touch();
        Ok(u32::try_from(running.len()).unwrap_or(u32::MAX))
    }

    /// Stops one of this device's live locations now (it shows as ended everywhere).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] when it isn't running here; the send's.
    pub async fn stop_live_location(&self, id: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        let row = s
            .actor
            .with(move |m| m.live_here().map(|v| v.into_iter().find(|r| r.id == id)))
            .await??
            .ok_or(CoreError::Invalid("that live location has already ended"))?;
        let (lat, lon) = (f64::from(row.lat_e7) / 1e7, f64::from(row.lon_e7) / 1e7);
        let acc = row.accuracy_m;
        s.actor
            .run(move |m| {
                Box::pin(async move { m.update_live_location(&id, lat, lon, acc, true).await })
            })
            .await??;
        if let Ok(mut g) = SENT.lock()
            && let Some(m) = g.as_mut()
        {
            m.remove(&id);
        }
        self.shared().views.touch();
        Ok(())
    }

    /// Stops every live location this device is sharing.
    ///
    /// # Errors
    /// The first send that fails (the others are still stopped).
    pub async fn stop_all_live_locations(&self) -> Result<(), CoreError> {
        let mut first = Ok(());
        for share in self.live_shares_here().await? {
            if let Err(e) = self.stop_live_location(share.id).await
                && first.is_ok()
            {
                first = Err(e);
            }
        }
        first
    }

    /// The live locations this device is sharing, soonest to end first.
    ///
    /// # Errors
    /// No session.
    pub async fn live_shares_here(&self) -> Result<Vec<LiveShare>, CoreError> {
        let s = self.session()?;
        let rows = s.actor.with(|m| m.live_here()).await??;
        Ok(rows.iter().map(|r| share(r, true)).collect())
    }

    /// Everyone sharing their live location in `chat` now, this account included, most
    /// recently moved first (the group map's people): one each, their latest-moved share, when
    /// two of someone's devices (or an old client) run more than one.
    ///
    /// # Errors
    /// No session.
    pub async fn live_shares_in(&self, chat: [u8; 16]) -> Result<Vec<LiveShare>, CoreError> {
        let s = self.session()?;
        let (rows, here) = s
            .actor
            .with(move |m| {
                let rows = m.store.live_locations_in(&chat, crate::chats::now_ms())?;
                let here: Vec<[u8; 16]> = m.live_here()?.iter().map(|r| r.id).collect();
                Ok::<_, songbird_app_core::Error>((rows, here))
            })
            .await??;
        let mut seen = Vec::new();
        Ok(rows
            .iter()
            .filter(|r| {
                let first = !seen.contains(&r.author);
                seen.push(r.author);
                first
            })
            .map(|r| share(r, here.contains(&r.id)))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_are_sent_when_far_enough_and_often_enough_and_still_sharers_every_minute() {
        let start = (1_000_000, 44.4268, 26.1025);
        assert!(due(None, 0, (0.0, 0.0)), "the first fix always goes");
        // Moved 50 m but only 5 s later: wait.
        assert!(!due(Some(start), 1_005_000, (44.42725, 26.1025)));
        // Moved 50 m, 12 s later: send.
        assert!(due(Some(start), 1_012_000, (44.42725, 26.1025)));
        // Moved 5 m, 30 s later: not a move.
        assert!(!due(Some(start), 1_030_000, (44.42684, 26.1025)));
        // Still, a minute later: the heartbeat.
        assert!(due(Some(start), 1_060_000, (44.4268, 26.1025)));
    }

    #[test]
    fn accuracy_is_whole_metres_within_bounds() {
        assert_eq!(accuracy(4.2), 5);
        assert_eq!(accuracy(-1.0), 0);
        assert_eq!(accuracy(f64::NAN), 0);
        assert_eq!(accuracy(1e9), MAX_ACCURACY_M);
    }
}
