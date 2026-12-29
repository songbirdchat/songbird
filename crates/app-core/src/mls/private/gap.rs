//! Entries deleted before this device read them.
//!
//! The log keeps an entry for 30 days, and answers "nothing there" alike for an entry that was
//! never written and for one that was deleted. A device that was away for longer would wait for
//! ever for the next entry, with a chat that looks complete. This module tells the two apart
//! with requests every client already makes:
//!
//! - The current read key no longer opens the group's head: a change of members was missed.
//! - A later entry answers while the next one doesn't, or a send at the next place is refused
//!   although nothing can be read there: messages were missed.
//! - More than 29 days since this device last knew it was up to date, and none of the above:
//!   something may be missing, and the chat says so.
//!
//! The last verified state stays. It never jumps ahead: only a fresh invitation, checked like
//! any other, continues the chat. An entry that turns up at the next place after all (a server
//! restored from a backup) proves that nothing was skipped, and the notice goes.
use super::{
    Error, Reader, Result, delivery::Transport as _, recovery::Checkpoint, transport::Log,
};
use crate::{
    messenger::{Messenger, Net, Received, hex, now_ms},
    store::{NOTICE_MISSED, Store},
};
use rusqlite::params;
use songbird_proto::private_group::rpc;

type Id = [u8; 16];

const DAY: u64 = 86_400_000;
/// An entry read a day ago may have been the last one of its day, so a day less than the log
/// keeps them.
const AWAY: u64 = 29 * DAY;
/// Between two looks for later entries while something may be missing.
const LOOK_AGAIN: u64 = 3_600_000;
/// Between two looks because of an invitation that waits.
const INVITED: u64 = 30_000;
/// The furthest place looked at, counted from the next one.
const FURTHEST: u64 = 100_000;

/// What a chat's history lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gap {
    /// This device was away too long to know.
    Possible,
    /// Entries are gone, and nothing newer can be read without a fresh invitation.
    Certain,
}

/// What an empty next place means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Empty {
    /// Nothing was written there yet, as far as anyone can tell.
    UpToDate,
    /// Something was written there meanwhile: read it.
    Written,
    /// It was written and deleted.
    Missed,
}

/// When this device last knew that it had read everything.
#[derive(Clone, Copy)]
enum Known {
    Never,
    /// That long ago (ms).
    Ago(u64),
    /// The clock went back since, so it can't say.
    ClockWentBack,
}

impl Known {
    const fn ms(self) -> Option<u64> {
        match self {
            Self::Ago(ms) => Some(ms),
            Self::Never | Self::ClockWentBack => None,
        }
    }
}

struct Saved {
    gap: Gap,
    /// When later entries were last looked for.
    looked: u64,
    /// When the chat's notice was placed.
    noticed: u64,
}

fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| Error::Storage)
}

pub(super) fn name(g: Id) -> String {
    format!("pg1-gap-{}", hex(&g))
}

/// When this device last knew that it had read everything (its own clock, ms).
pub(super) fn seen_name(g: Id) -> String {
    format!("pg1-seen-{}", hex(&g))
}

fn load(store: &Store, g: Id) -> Result<Option<Saved>> {
    let Some(data) = store.secret(&name(g))? else {
        return Ok(None);
    };
    let mut r = Reader::new(&data);
    let gap = match r.take(1)? {
        [1] => Gap::Possible,
        [2] => Gap::Certain,
        _ => return Err(Error::Storage),
    };
    let saved = Saved {
        gap,
        looked: r.u64()?,
        noticed: r.u64()?,
    };
    r.finish()?;
    Ok(Some(saved))
}

fn save(store: &Store, g: Id, s: &Saved) -> Result<()> {
    let mut data = vec![match s.gap {
        Gap::Possible => 1,
        Gap::Certain => 2,
    }];
    data.extend(s.looked.to_be_bytes());
    data.extend(s.noticed.to_be_bytes());
    store.put_secret(&name(g), &data)
}

/// The gap found in `g`, if any. A group left or joined again has none.
pub(super) fn found(store: &Store, g: Id) -> Result<Option<Gap>> {
    Ok(load(store, g)?.map(|s| s.gap))
}

/// Places after the next one, close together at first and then further apart. Entries expire
/// oldest first, so those left are the last ones: a step of half the distance finds them when
/// at least half as many are left as were deleted.
fn places() -> impl Iterator<Item = u64> {
    std::iter::successors(Some(1_u64), |k| Some((k + 1).max(k + k / 2)))
        .take_while(|k| *k <= FURTHEST)
}

/// Fail what waits to be sent: it can't go out with keys the group no longer uses.
pub(super) fn fail_waiting(tx: &rusqlite::Transaction<'_>, g: Id, author: Id) -> Result<()> {
    db(tx.execute(
        "UPDATE messages SET status=-1 WHERE chat=?1 AND author=?2 AND status=0
         AND id IN (SELECT id FROM pg1_pending WHERE g=?1)",
        params![g, author],
    ))?;
    db(tx.execute("DELETE FROM pg1_pending WHERE g=?1", [g]))?;
    Ok(())
}

impl<N: Net> Messenger<N> {
    /// What this device's history of the group lacks.
    ///
    /// # Errors
    /// Returns a storage error if the local state cannot be read.
    pub fn private_gap(&self, g: Id) -> Result<Option<Gap>> {
        found(&self.store, g)
    }

    fn set_gap(&self, g: Id, gap: Gap) -> Result<()> {
        let now = now_ms();
        let before = load(&self.store, g)?;
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        let noticed = match &before {
            Some(s) if s.gap == gap => s.noticed,
            _ => {
                if let Some(s) = &before {
                    self.store
                        .remove_chat_notice(&g, s.noticed, NOTICE_MISSED)?;
                }
                self.store.add_chat_notice(
                    &g,
                    now,
                    NOTICE_MISSED,
                    u32::from(gap == Gap::Certain),
                )?;
                now
            }
        };
        save(
            &self.store,
            g,
            &Saved {
                gap,
                looked: now,
                noticed,
            },
        )?;
        if gap == Gap::Certain {
            fail_waiting(&tx, g, self.local.account)?;
        }
        db(tx.commit())?;
        if before.is_none_or(|s| s.gap != gap) {
            self.private_event(Received::GroupUpdated {
                group: g,
                title: String::new(),
            });
        }
        Ok(())
    }

    /// How long ago this device last knew that it had read everything.
    fn known(&self, g: Id) -> Result<Known> {
        let seen = self
            .store
            .secret(&seen_name(g))?
            .and_then(|b| Some(u64::from_be_bytes(b.as_slice().try_into().ok()?)));
        Ok(seen.map_or(Known::Never, |s| {
            now_ms()
                .checked_sub(s)
                .map_or(Known::ClockWentBack, Known::Ago)
        }))
    }

    /// The next entry was read: nothing lies between it and the one before.
    pub(super) fn no_gap(&self, g: Id) -> Result<()> {
        let Some(s) = load(&self.store, g)? else {
            // Entries go oldest first: one that is still there was followed by all the others.
            if !matches!(self.known(g)?, Known::Ago(..DAY)) {
                self.store
                    .put_secret(&seen_name(g), &now_ms().to_be_bytes())?;
            }
            return Ok(());
        };
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        self.store
            .remove_chat_notice(&g, s.noticed, NOTICE_MISSED)?;
        db(tx.execute("DELETE FROM meta WHERE key=?1", [format!("s.{}", name(g))]))?;
        self.store
            .put_secret(&seen_name(g), &now_ms().to_be_bytes())?;
        db(tx.commit())?;
        self.private_event(Received::GroupUpdated {
            group: g,
            title: String::new(),
        });
        Ok(())
    }

    /// Decide what it means that the place after `cp` is empty. `refused`: a write there was
    /// just turned down. `look`: there is a reason to look now, such as a held invitation.
    pub(super) async fn empty_place(
        &self,
        cp: &Checkpoint,
        key: &Id,
        refused: bool,
        look: bool,
    ) -> Result<Empty> {
        let g = cp.group;
        let now = now_ms();
        let saved = load(&self.store, g)?;
        let age = self.known(g)?;
        if !refused {
            let within =
                |d: Option<u64>, most| d.is_some_and(|d| d < if look { INVITED } else { most });
            match &saved {
                Some(s) if s.gap == Gap::Certain => return Ok(Empty::Missed),
                Some(s) if within(now.checked_sub(s.looked), LOOK_AGAIN) => {
                    return Ok(Empty::UpToDate);
                }
                None if within(age.ms(), DAY) => return Ok(Empty::UpToDate),
                _ => {}
            }
        }
        let next = cp.seq.checked_add(1).ok_or(Error::Verify)?;
        let away = matches!(age, Known::ClockWentBack | Known::Ago(AWAY..));
        let missed = refused
            || !self.still_head(cp, key).await?
            || (away && self.later_entry(cp, key, next).await?);
        if missed {
            // Whatever moved the group on may have done so since the place was read.
            if Log(&self.net)
                .record(g, cp.epoch, next, key)
                .await?
                .is_some()
            {
                return Ok(Empty::Written);
            }
            self.set_gap(g, Gap::Certain)?;
            return Ok(Empty::Missed);
        }
        match (saved, age) {
            (Some(_), _) | (None, Known::Ago(AWAY..)) => self.set_gap(g, Gap::Possible)?,
            (None, _) => self.store.put_secret(&seen_name(g), &now.to_be_bytes())?,
        }
        Ok(Empty::UpToDate)
    }

    /// Whether the group is still where this device last saw it, as far as members go.
    async fn still_head(&self, cp: &Checkpoint, key: &Id) -> Result<bool> {
        let Some(head) = Log(&self.net)
            .request(rpc::encode(rpc::HEAD, cp.group, &[key]))
            .await?
        else {
            return Ok(false);
        };
        let mut r = Reader::new(&head);
        Ok(r.u64()? == cp.epoch && r.u64()? == cp.rev)
    }

    async fn later_entry(&self, cp: &Checkpoint, key: &Id, next: u64) -> Result<bool> {
        for k in places() {
            let Some(place) = next.checked_add(k) else {
                break;
            };
            if Log(&self.net)
                .record(cp.group, cp.epoch, place, key)
                .await?
                .is_some()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl<T: super::transport::Exchange> Log<'_, T> {
    /// Offer a signed write for the next place. `false`: the place was taken.
    pub(super) async fn offer(&self, bytes: Vec<u8>) -> Result<bool> {
        match self.0.exchange(bytes).await? {
            (200, data) if data.is_empty() => Ok(true),
            (409, _) => Ok(false),
            (400 | 403, _) => Err(Error::Verify),
            (404, _) => Err(Error::Server(404)),
            _ => Err(Error::Network),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a synthetic log and device")]
mod tests;
