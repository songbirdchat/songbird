//! Keeps this device's push address registered with every private group that may notify it.
//!
//! - The address is sealed to the push service for one group at one revision, so a change of
//!   members ends it. It is registered again after this device verified the change, at a random
//!   moment, so members who read a change together don't answer it together.
//! - What was sealed is kept until the revision changes: a request whose answer was lost, or
//!   one from before a restart, goes again byte for byte and adds nothing.
//! - A group this device wants nothing from (archived for good, or left) registers nothing. A
//!   muted one does: its calls ring, and nobody but this device learns that it is muted.
//! - The service drops addresses after 25 to 30 days with one last wake-up. This device is not
//!   told why it was woken, so a wake-up that finds nothing new confirms old registrations
//!   again ([`Renew`]).
use super::{Checkpoint, Error, Reader, Result};
use crate::{
    crypto::random,
    messenger::{Messenger, Net, hex},
    store::Store,
};
use rusqlite::{OptionalExtension as _, params};
use songbird_keys::push_token::{Registration, seal_wake, wake_context};
use songbird_proto::private_group::rpc;
use std::time::Duration;

type Id = [u8; 16];

/// The address itself: in the encrypted store, never in a backup.
const ADDRESS: &str = "push-address";
/// The longest wait after an answer that asks to come back, or none.
const AGAIN: Duration = Duration::from_secs(60);
/// The longest wait of a group whose log this device has yet to read up to the change.
const STALE: Duration = Duration::from_mins(15);

/// Which confirmed registrations are sent again although their group didn't change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renew {
    /// None.
    No,
    /// Those confirmed a day ago or longer: a wake-up brought nothing new.
    Woken,
    /// Those confirmed a week ago or longer: the app opened, or the phone looked at its groups
    /// by itself, and a last wake-up may be lost.
    Opened,
}

impl Renew {
    const fn age_ms(self) -> Option<u64> {
        const DAY: u64 = 86_400_000;
        match self {
            Self::No => None,
            Self::Woken => Some(DAY),
            Self::Opened => Some(7 * DAY),
        }
    }
}

/// What became of one registration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registered {
    /// The service has it.
    Yes,
    /// The group is at another revision: read it, then plan again.
    Stale,
    /// Not reached or asked to wait: planned again.
    Later,
}

fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| Error::Storage)
}

fn tables(store: &Store) -> Result<()> {
    db(store.db_ref().execute_batch(
        "CREATE TABLE IF NOT EXISTS pg1_wake(
           g BLOB PRIMARY KEY,rev INTEGER NOT NULL,sealed BLOB NOT NULL,
           due_ms INTEGER,confirmed_ms INTEGER NOT NULL,tries INTEGER NOT NULL);",
    ))
}

/// `now_ms` and a random part of `within`.
fn soon(now_ms: u64, within: Duration) -> Result<u64> {
    let within = u64::try_from(within.as_millis()).map_err(|_| Error::Malformed)?;
    let draw = u64::from_le_bytes(*random::<8>()?);
    Ok(now_ms.saturating_add(draw % within.max(1)))
}

/// The verified revision of `g`, without opening the group.
fn revision(store: &Store, g: Id) -> Result<Option<u64>> {
    let head: Option<Vec<u8>> = db(store
        .db_ref()
        .query_row(
            "SELECT substr(value,1,33) FROM meta WHERE key=?1",
            [format!("s.{}", Checkpoint::store_key(g))],
            |r| r.get(0),
        )
        .optional())?;
    let Some(head) = head else { return Ok(None) };
    let mut r = Reader::new(&head);
    if r.u8()? != songbird_proto::private_group::VERSION || r.array()? != g {
        return Err(Error::Storage);
    }
    r.u64()?; // epoch
    Ok(Some(r.u64()?))
}

impl<N: Net> Messenger<N> {
    /// Keeps where this device gets its pushes; `None`: nowhere. Answers whether that changed.
    ///
    /// # Errors
    /// The registration is out of bounds, or the store fails.
    pub fn set_push_address(&self, address: Option<&Registration>) -> Result<bool> {
        // Calls ring through the device's own registration, so a new call token changes nothing.
        let new = address
            .map(|a| match a {
                Registration::Apns { token, .. } => Registration::Apns {
                    token: token.clone(),
                    voip: None,
                }
                .encode(),
                other => other.encode(),
            })
            .transpose()
            .map_err(|_| Error::Malformed)?;
        let old = self.store.secret(ADDRESS)?;
        if old.as_deref().map(Vec::as_slice) == new.as_deref() {
            return Ok(false);
        }
        tables(&self.store)?;
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        db(tx.execute("DELETE FROM pg1_wake", []))?;
        match new {
            Some(new) => self.store.put_secret(ADDRESS, &new)?,
            None => {
                db(tx.execute("DELETE FROM meta WHERE key=?1", [format!("s.{ADDRESS}")]))?;
            }
        }
        db(tx.commit())?;
        Ok(true)
    }

    /// Whether this device gets pushes at all. A computer doesn't.
    ///
    /// # Errors
    /// The store fails.
    pub fn has_push_address(&self) -> Result<bool> {
        Ok(self.store.secret(ADDRESS)?.is_some())
    }

    /// Plans what is left to register: each at a random moment `within` from `now_ms`, or
    /// sooner if it was planned sooner. With no time left (`within` is zero) everything is due
    /// now, also what a failed try put off. `quiet` says which groups get no address. Answers
    /// when the first is due.
    ///
    /// # Errors
    /// The store fails.
    pub fn plan_group_wakes(
        &self,
        push_key: &[u8; 32],
        quiet: impl Fn(&Id) -> bool,
        now_ms: u64,
        within: Duration,
        renew: Renew,
    ) -> Result<Option<u64>> {
        tables(&self.store)?;
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        let address = self.store.secret(ADDRESS)?;
        let mut keep = Vec::new();
        if let Some(address) = &address {
            let address = Registration::decode(address).map_err(|_| Error::Storage)?;
            for g in self.private_group_ids()? {
                if self.closed_to_wakes(g)? {
                    continue;
                }
                keep.push(g);
                if let Some(rev) = revision(&self.store, g)? {
                    plan(
                        &tx,
                        (g, rev),
                        (push_key, &address),
                        quiet(&g),
                        (now_ms, within, renew),
                    )?;
                }
            }
        }
        let mut stmt = db(tx.prepare("SELECT g FROM pg1_wake"))?;
        let held: Vec<Id> = db(db(stmt.query_map([], |r| r.get(0)))?.collect())?;
        drop(stmt);
        for g in held.iter().filter(|g| !keep.contains(g)) {
            db(tx.execute("DELETE FROM pg1_wake WHERE g=?1", [g]))?;
        }
        let first = db(tx.query_row("SELECT min(due_ms) FROM pg1_wake", [], |r| r.get(0)))?;
        db(tx.commit())?;
        Ok(first)
    }

    /// This device is on its way out of `g`, or lost its place in it.
    fn closed_to_wakes(&self, g: Id) -> Result<bool> {
        Ok(self
            .store
            .secret(&format!("pg1-leaving-{}", hex(&g)))?
            .is_some()
            || self.private_gap(g)?.is_some())
    }

    /// The groups to register now ([`Self::plan_group_wakes`]).
    ///
    /// # Errors
    /// The store fails.
    pub fn due_group_wakes(&self, now_ms: u64) -> Result<Vec<Id>> {
        tables(&self.store)?;
        let mut stmt = db(self
            .store
            .db_ref()
            .prepare("SELECT g FROM pg1_wake WHERE due_ms<=?1 ORDER BY due_ms"))?;
        let due = db(stmt.query_map([now_ms], |r| r.get(0)))?;
        db(due.collect())
    }

    /// Sends one planned registration.
    ///
    /// # Errors
    /// The store fails. A network failure is [`Registered::Later`].
    pub async fn register_group_wake(&self, g: Id, now_ms: u64) -> Result<Registered> {
        tables(&self.store)?;
        let row = db(self
            .store
            .db_ref()
            .query_row(
                "SELECT rev,sealed,tries FROM pg1_wake WHERE g=?1 AND due_ms IS NOT NULL",
                [g],
                |r| {
                    Ok((
                        r.get::<_, u64>(0)?,
                        r.get::<_, Vec<u8>>(1)?,
                        r.get::<_, u32>(2)?,
                    ))
                },
            )
            .optional())?;
        let Some((rev, sealed, tries)) = row else {
            return Ok(Registered::Yes);
        };
        if revision(&self.store, g)? != Some(rev) {
            return Ok(Registered::Stale); // the next plan seals for the new one
        }
        let state = Checkpoint::load(g, &self.store)?;
        let key = super::bootstrap::access(&state.provider, &state.group)?;
        let status = self
            .net
            .private_log(rpc::wake(g, rev, &key, &sealed))
            .await
            .map_or(0, |(status, _)| status);
        let (answer, wait) = match status {
            200 => {
                db(self.store.db_ref().execute(
                    "UPDATE pg1_wake SET due_ms=NULL,confirmed_ms=?2,tries=0 WHERE g=?1",
                    params![g, now_ms],
                ))?;
                return Ok(Registered::Yes);
            }
            // Another revision, or a full set. This device reads the group before it asks
            // again, and asks less and less often while that changes nothing.
            400..=404 | 409 => (Registered::Stale, STALE.min(AGAIN * (1 << tries.min(4)))),
            _ => (Registered::Later, AGAIN),
        };
        db(self.store.db_ref().execute(
            "UPDATE pg1_wake SET due_ms=?2,tries=tries+1 WHERE g=?1",
            params![g, soon(now_ms, wait)?],
        ))?;
        Ok(answer)
    }
}

/// Plans one group: at most one row, for its current revision.
fn plan(
    tx: &rusqlite::Transaction<'_>,
    (g, rev): (Id, u64),
    (push_key, address): (&[u8; 32], &Registration),
    quiet: bool,
    (now_ms, within, renew): (u64, Duration, Renew),
) -> Result<()> {
    let row = db(tx
        .query_row(
            "SELECT rev,due_ms,confirmed_ms,tries FROM pg1_wake WHERE g=?1",
            [g],
            |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    r.get::<_, Option<u64>>(1)?,
                    r.get::<_, u64>(2)?,
                    r.get::<_, u32>(3)?,
                ))
            },
        )
        .optional())?;
    let due = soon(now_ms, within)?;
    let window = u64::try_from(within.as_millis()).map_err(|_| Error::Malformed)?;
    match row {
        // Archived after it was confirmed: the row stays, so taking it back repeats nothing.
        Some((have, _, confirmed, _)) if quiet && have == rev && confirmed > 0 => {
            db(tx.execute("UPDATE pg1_wake SET due_ms=NULL WHERE g=?1", [g]))?;
        }
        Some(_) if quiet => {
            db(tx.execute("DELETE FROM pg1_wake WHERE g=?1", [g]))?;
        }
        None if quiet => {}
        Some((have, planned, confirmed, tries)) if have == rev => {
            let renewed = renew
                .age_ms()
                .is_some_and(|age| now_ms.saturating_sub(confirmed) >= age);
            let keep = match planned {
                // Drawn once: a plan made again and again must not creep towards now. A try
                // that failed waits for its next one, unless there may be no later.
                Some(planned) => {
                    planned <= now_ms.saturating_add(window) || (tries > 0 && window > 0)
                }
                None => !renewed,
            };
            if keep {
                return Ok(());
            }
            db(tx.execute("UPDATE pg1_wake SET due_ms=?2 WHERE g=?1", params![g, due]))?;
        }
        _ => {
            // Another provider's address can be too long to look like everyone else's: those
            // devices hear of a group's news when they next connect.
            let Ok(sealed) = seal_wake(push_key, &wake_context(&g, rev), address) else {
                return Ok(());
            };
            db(tx.execute(
                "INSERT OR REPLACE INTO pg1_wake VALUES(?1,?2,?3,?4,0,0)",
                params![g, rev, sealed, due],
            ))?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "wake/tests.rs"]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]
mod tests;
