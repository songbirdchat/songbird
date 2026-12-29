//! A sealed invitation can arrive before another member's verified device
//! list. Never issue directory requests based on the contents of the packet.
//! Keep the authenticated plaintext in `SQLCipher` with its original sender
//! binding. Retry full admission locally, without reusing a ratchet key.
//!
//! An invitation to a group that exists always comes before the change that adds this device
//! (`admin/handout.rs`), and that change may never be made. The group is shown only once its
//! log says that it was.
use super::{
    Decrypted, Error, Public, Reader, Result, Zeroizing, delivery::Transport as _,
    directory::Directory, enroll, transport::Log,
};
use crate::{
    messenger::{Messenger, Net, now_ms},
    store::Store,
};
use rusqlite::{OptionalExtension as _, Transaction, params};
use songbird_proto::private_group::rpc;
use std::cell::Cell;

type Id = [u8; 16];
fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| Error::Storage)
}

/// How long an invitation is kept (s): the log keeps the change as long.
const KEPT: u64 = 30 * 86400;
/// The outbox looks this long for the change after an invitation came (s). Later, every connect
/// and every wake-up does.
const LOOKED_FOR: u64 = 3600;
/// The change is a moment behind the invitation.
const FIRST_LOOK: u32 = 1_000;

/// Where an invitation leads.
struct Place {
    group: Id,
    epoch: u64,
    rev: u64,
    seq: u64,
    read_hash: [u8; 32],
    public: Public,
    key: Zeroizing<Id>,
}

fn exists(store: &Store) -> Result<bool> {
    db(store.db_ref().query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='pg1_deferred')",
        [],
        |r| r.get(0),
    ))
}

fn prune(store: &Store) -> Result<()> {
    db(store.db_ref().execute(
        "DELETE FROM pg1_deferred WHERE expires<=?1",
        [now_ms() / 1000],
    ))?;
    Ok(())
}

/// Keep supplements only for a still-pending invitation: from this very session peer, or from
/// someone who is in the group as the invitation or an Add held since then has it. They may
/// change the group again before this device is back to join it.
/// Matching permits bounded storage, never admission or use.
/// The invitation header was checked before hold. Both PG1I and PG1J start
/// with the same group and recipient fields after the four-byte tag.
pub(super) fn pending_until(
    store: &Store,
    sender: &Decrypted,
    identity: &[u8; 32],
    group: Id,
    recipient: Id,
) -> Result<Option<u64>> {
    let conn = store.db_ref();
    if !exists(store)? {
        return Ok(None);
    }
    let mut stmt = db(conn.prepare(
        "SELECT account,device,identity,body,expires FROM pg1_deferred WHERE expires>?1
         AND substr(body,1,4) IN (?2,?3) AND substr(body,5,16)=?4 AND substr(body,21,16)=?5",
    ))?;
    let mut rows = db(stmt.query(params![now_ms() / 1000, b"PG1I", b"PG1J", group, recipient]))?;
    let who = (sender.account, sender.device);
    let mut until = None;
    while let Some(row) = db(rows.next())? {
        let from: (Id, Id) = (db(row.get(0))?, db(row.get(1))?);
        let body: Vec<u8> = db(row.get(3))?;
        let known = if from == who {
            db(row.get::<_, [u8; 32]>(2))? == *identity
        } else {
            enroll::directory_in(&body)
                .and_then(Directory::listed)
                .is_some_and(|all| all.contains(&who))
                || added_since(store, group, who)?
        };
        if known {
            until = until.max(Some(db(row.get::<_, u64>(4))?));
        }
    }
    Ok(until)
}

/// Whether an Add held for `group` names this device.
fn added_since(store: &Store, group: Id, who: (Id, Id)) -> Result<bool> {
    super::admin::held(store, group).map(|all| {
        all.iter()
            .filter_map(|body| Directory::listed(body))
            .any(|all| all.contains(&who))
    })
}

/// Whether an invitation back into `group`, a group this device still has, waits.
pub(super) fn waiting(store: &Store, group: Id, recipient: Id) -> Result<bool> {
    let conn = store.db_ref();
    if !exists(store)? {
        return Ok(false);
    }
    db(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pg1_deferred WHERE expires>?1
         AND substr(body,1,4)=?2 AND substr(body,5,16)=?3 AND substr(body,21,16)=?4)",
        params![now_ms() / 1000, b"PG1J", group, recipient],
        |r| r.get(0),
    ))
}

pub(crate) fn hold(
    store: &Store,
    msg: &Decrypted,
    identity: [u8; 32],
    persist: impl FnOnce(&Store, &Transaction<'_>) -> Result<()>,
) -> Result<()> {
    let tx = db(store.db_ref().unchecked_transaction())?;
    db(tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS pg1_deferred(
        account BLOB NOT NULL, device BLOB NOT NULL, identity BLOB NOT NULL,
        body BLOB NOT NULL, expires INTEGER NOT NULL);",
    ))?;
    prune(store)?;
    // The same person's newer invitation to the same group: the older one's place was lost.
    if msg.plaintext.starts_with(b"PG1J") {
        db(tx.execute(
            "DELETE FROM pg1_deferred WHERE account=?1 AND device=?2
             AND substr(body,1,36)=substr(?3,1,36)",
            params![msg.account, msg.device, msg.plaintext.as_slice()],
        ))?;
    }
    // Bound disk and retry work even for a malicious authenticated inviter.
    // A full queue must not block other mailbox traffic or evict earlier invites.
    if db(tx.execute(
        "INSERT INTO pg1_deferred(account,device,identity,body,expires)
         SELECT ?1,?2,?3,?4,?5 WHERE (SELECT count(*) < 32 AND
         coalesce(sum(length(body)),0)+length(?4)<=8388608 FROM pg1_deferred)",
        params![
            msg.account,
            msg.device,
            identity,
            msg.plaintext.as_slice(),
            now_ms() / 1000 + KEPT
        ],
    ))? != 1
    {
        return Err(Error::Verify);
    }
    persist(store, &tx)?;
    db(tx.commit())
}

impl<N: Net> Messenger<N> {
    /// Takes up an invitation. To a group that exists, only once its log has the change that
    /// adds this device: until then [`Error::KeysPending`], and it is held.
    pub(crate) async fn admit_private(
        &mut self,
        msg: &Decrypted,
        persist: impl FnOnce(&Store, &Transaction<'_>) -> Result<()>,
    ) -> Result<Id> {
        if !msg.plaintext.starts_with(b"PG1J") {
            return self.admit_checked(msg, |_| Ok(()), persist);
        }
        let mut place = None;
        let looked = self.admit_checked(
            msg,
            |p| {
                place = Some(p);
                Err(Error::KeysPending)
            },
            |_, _| Err(Error::Storage),
        );
        let Some(place) = place else {
            return looked;
        };
        if !self.change_was_made(&place).await {
            self.left_waiting(FIRST_LOOK);
            return Err(Error::KeysPending);
        }
        self.admit_checked(
            msg,
            |p| {
                if p.read_hash == place.read_hash {
                    Ok(())
                } else {
                    Err(Error::Verify)
                }
            },
            persist,
        )
    }

    /// Whether the group is where the invitation says, or was: nothing can be read with a key
    /// of an epoch that never came. No answer is no.
    async fn change_was_made(&self, p: &Place) -> bool {
        let log = Log(&self.net);
        let Some(next) = p.seq.checked_add(1) else {
            return false;
        };
        if matches!(
            log.record(p.group, p.epoch, next, &p.key).await,
            Ok(Some(_))
        ) {
            return true;
        }
        let head = log
            .request(rpc::encode(rpc::HEAD, p.group, &[p.key.as_slice()]))
            .await;
        let Ok(Some(head)) = head else {
            return false;
        };
        let mut r = Reader::new(&head);
        let mut same = || -> Result<bool> {
            let counters = (r.u64()?, r.u64()?);
            r.take(32)?; // names the winning change
            Ok(counters == (p.epoch, p.rev)
                && r.array::<32>()? == p.read_hash
                && r.rest() == p.public.as_flattened())
        };
        same().unwrap_or(false)
    }

    fn admit_checked(
        &mut self,
        msg: &Decrypted,
        made: impl FnOnce(Place) -> Result<()>,
        persist: impl FnOnce(&Store, &Transaction<'_>) -> Result<()>,
    ) -> Result<Id> {
        let local = &self.local;
        let store = &self.store;
        let failed = Cell::new(None);
        let joined = Cell::new(None);
        let result = enroll::accept_with(
            store,
            &mut self.mls,
            local,
            &self.mls_signer,
            msg,
            |account, device| {
                if *device == local.device {
                    return (*account == local.account).then(|| local.identity.public());
                }
                let keys = match store.devices(account) {
                    Ok(keys) => keys,
                    Err(e) => {
                        failed.set(Some(e));
                        return None;
                    }
                };
                let key = keys
                    .into_iter()
                    .find(|(d, _)| d == device)
                    .map(|(_, key)| key);
                if key.is_none() {
                    failed.set(Some(Error::KeysPending));
                }
                key
            },
            |cp, key| {
                joined.set(Some((cp.group, cp.epoch)));
                made(Place {
                    group: cp.group,
                    epoch: cp.epoch,
                    rev: cp.rev,
                    seq: cp.seq,
                    read_hash: cp.read_hash,
                    public: cp.public,
                    key,
                })
            },
            |tx| {
                persist(store, tx)?;
                // Nor is any other invitation to the group as it is now, or was, any use.
                if let Some((group, epoch)) = joined.get()
                    && exists(store)?
                {
                    db(tx.execute(
                        "DELETE FROM pg1_deferred WHERE substr(body,1,4)=?1
                         AND substr(body,5,16)=?2 AND substr(body,37,8)<=?3",
                        params![b"PG1J", group, epoch.to_be_bytes()],
                    ))?;
                }
                Ok(())
            },
        );
        match failed.take() {
            Some(e) => Err(e),
            None => result,
        }
    }

    /// Whether an invitation came lately and the change that goes with it hasn't yet.
    pub(crate) fn invited_lately(&self) -> Result<bool> {
        self.invited_since((now_ms() / 1000).saturating_sub(LOOKED_FOR))
    }

    pub(super) fn invited_since(&self, since: u64) -> Result<bool> {
        if !exists(&self.store)? {
            return Ok(false);
        }
        db(self.store.db_ref().query_row(
            "SELECT EXISTS(SELECT 1 FROM pg1_deferred WHERE substr(body,1,4)=?1 AND expires>=?2)",
            params![b"PG1J", since + KEPT],
            |r| r.get(0),
        ))
    }

    /// Recheck invitations on reconnect, after verified device lists change and while a change
    /// is awaited. Asks only the group's log, whether the change was made.
    /// Each admission and deletion is one transaction.
    pub async fn retry_private_invitations(&mut self) -> Result<Vec<Id>> {
        let conn = self.store.db_ref();
        if !exists(&self.store)? {
            return Ok(Vec::new());
        }
        prune(&self.store)?;
        let ids: Vec<i64> = {
            let mut stmt = db(conn.prepare("SELECT rowid FROM pg1_deferred ORDER BY rowid"))?;
            db(db(stmt.query_map([], |r| r.get(0)))?.collect())?
        };
        let mut joined = Vec::new();
        for row in ids {
            // One that was taken up can have ended others.
            let Some((msg, identity)) = db(self
                .store
                .db_ref()
                .query_row(
                    "SELECT account,device,identity,body FROM pg1_deferred WHERE rowid=?1",
                    [row],
                    |r| {
                        Ok((
                            Decrypted {
                                account: r.get(0)?,
                                device: r.get(1)?,
                                plaintext: Zeroizing::new(r.get(3)?),
                                new_session: false,
                            },
                            r.get::<_, [u8; 32]>(2)?,
                        ))
                    },
                )
                .optional())?
            else {
                continue;
            };
            if !self.store.is_blocked(&msg.account)?
                && self
                    .store
                    .devices(&msg.account)?
                    .contains(&(msg.device, identity))
            {
                match self
                    .admit_private(&msg, |_, tx| {
                        db(tx.execute("DELETE FROM pg1_deferred WHERE rowid=?1", [row]))?;
                        Ok(())
                    })
                    .await
                {
                    Ok(g) => {
                        joined.push(g);
                        continue;
                    }
                    Err(Error::KeysPending) => continue,
                    Err(Error::Verify | Error::Malformed | Error::Duplicate) => {}
                    Err(e) => return Err(e),
                }
            }
            db(self
                .store
                .db_ref()
                .execute("DELETE FROM pg1_deferred WHERE rowid=?1", [row]))?;
        }
        Ok(joined)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[allow(clippy::unwrap_used, reason = "synthetic encrypted store")]
    fn supplements_require_the_same_pending_inviter_and_recipient() {
        let store = Store::memory(&[44; 32]).unwrap();
        let mut msg = Decrypted {
            account: [1; 16],
            device: [2; 16],
            plaintext: Zeroizing::new([b"PG1I".as_slice(), &[3; 16], &[4; 16]].concat()),
            new_session: false,
        };
        let matches = |m: &Decrypted| {
            pending_until(&store, m, &[5; 32], [3; 16], [4; 16])
                .unwrap()
                .is_some()
        };
        assert!(!matches(&msg));
        hold(&store, &msg, [5; 32], |_, _| Ok(())).unwrap();
        assert!(matches(&msg));
        for (identity, group, recipient) in [(6, 3, 4), (5, 6, 4), (5, 3, 6)] {
            assert_eq!(
                pending_until(&store, &msg, &[identity; 32], [group; 16], [recipient; 16]).unwrap(),
                None
            );
        }
        msg.device = [6; 16];
        assert!(!matches(&msg));
        msg.device = [2; 16];
        msg.account = [6; 16];
        assert!(!matches(&msg));
        msg.account = [1; 16];
        store
            .db_ref()
            .execute("UPDATE pg1_deferred SET expires=0", [])
            .unwrap();
        assert!(!matches(&msg));
    }

    #[test]
    #[allow(clippy::unwrap_used, reason = "synthetic encrypted store")]
    fn holding_an_invite_is_atomic_bounded_and_expires() {
        let store = Store::memory(&[44; 32]).unwrap();
        let mut msg = Decrypted {
            account: [1; 16],
            device: [2; 16],
            plaintext: Zeroizing::new(vec![3; 128]),
            new_session: false,
        };
        let queue = |m: &Decrypted| hold(&store, m, [4; 32], |_, _| Ok(()));
        assert!(
            hold(&store, &msg, [4; 32], |s, _| {
                s.put_secret("trial", &[5])?;
                Err(Error::Storage)
            })
            .is_err()
        );
        assert!(store.secret("trial").unwrap().is_none());
        for _ in 0..32 {
            queue(&msg).unwrap();
        }
        assert!(matches!(queue(&msg), Err(Error::Verify)));
        assert_eq!(
            store
                .db_ref()
                .execute("UPDATE pg1_deferred SET expires=0", [])
                .unwrap(),
            32
        );
        msg.plaintext.resize(4 * 1024 * 1024, 1);
        queue(&msg).unwrap();
        queue(&msg).unwrap();
        assert!(matches!(queue(&msg), Err(Error::Verify)));
    }
}
