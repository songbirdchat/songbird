//! A sealed invitation can arrive before another member's verified device
//! list. Never issue directory requests based on the contents of the packet.
//! Keep the authenticated plaintext in `SQLCipher` with its original sender
//! binding. Retry full admission locally, without reusing a ratchet key.
use super::{Decrypted, Error, Result, Zeroizing, enroll};
use crate::{
    messenger::{Messenger, Net, now_ms},
    store::Store,
};
use rusqlite::{Transaction, params};
use std::cell::Cell;

type Id = [u8; 16];
fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| Error::Storage)
}

fn prune(store: &Store) -> Result<()> {
    db(store.db_ref().execute(
        "DELETE FROM pg3_deferred WHERE expires<=?1",
        [now_ms() / 1000],
    ))?;
    Ok(())
}

pub(crate) fn hold(
    store: &Store,
    msg: &Decrypted,
    identity: [u8; 32],
    persist: impl FnOnce(&Store, &Transaction<'_>) -> Result<()>,
) -> Result<()> {
    let tx = db(store.db_ref().unchecked_transaction())?;
    db(tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS pg3_deferred(
        account BLOB NOT NULL, device BLOB NOT NULL, identity BLOB NOT NULL,
        body BLOB NOT NULL, expires INTEGER NOT NULL);",
    ))?;
    prune(store)?;
    // Bound disk and retry work even for a malicious authenticated inviter.
    // A full queue must not block other mailbox traffic or evict earlier invites.
    if db(tx.execute(
        "INSERT INTO pg3_deferred(account,device,identity,body,expires)
         SELECT ?1,?2,?3,?4,?5 WHERE (SELECT count(*) < 32 AND
         coalesce(sum(length(body)),0)+length(?4)<=8388608 FROM pg3_deferred)",
        params![
            msg.account,
            msg.device,
            identity,
            msg.plaintext.as_slice(),
            now_ms() / 1000 + 30 * 86400
        ],
    ))? != 1
    {
        return Err(Error::Verify);
    }
    persist(store, &tx)?;
    db(tx.commit())
}

impl<N: Net> Messenger<N> {
    pub(crate) fn admit_private(
        &mut self,
        msg: &Decrypted,
        persist: impl FnOnce(&Store, &Transaction<'_>) -> Result<()>,
    ) -> Result<Id> {
        let local = &self.local;
        let store = &self.store;
        let failed = Cell::new(None);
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
            |tx| persist(store, tx),
        );
        match failed.take() {
            Some(e) => Err(e),
            None => result,
        }
    }

    /// Recheck invitations on reconnect after verified device lists change.
    /// No server queries. Each admission and deletion is one transaction.
    pub fn retry_private_invitations(&mut self) -> Result<Vec<Id>> {
        let conn = self.store.db_ref();
        if !db(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='pg3_deferred')",
            [],
            |r| r.get::<_, bool>(0),
        ))? {
            return Ok(Vec::new());
        }
        prune(&self.store)?;
        let ids: Vec<i64> = {
            let mut stmt = db(conn.prepare("SELECT rowid FROM pg3_deferred ORDER BY rowid"))?;
            db(db(stmt.query_map([], |r| r.get(0)))?.collect())?
        };
        let mut joined = Vec::new();
        for row in ids {
            let (msg, identity) = db(self.store.db_ref().query_row(
                "SELECT account,device,identity,body FROM pg3_deferred WHERE rowid=?1",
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
            ))?;
            if !self.store.is_blocked(&msg.account)?
                && self
                    .store
                    .devices(&msg.account)?
                    .contains(&(msg.device, identity))
            {
                match self.admit_private(&msg, |_, tx| {
                    db(tx.execute("DELETE FROM pg3_deferred WHERE rowid=?1", [row]))?;
                    Ok(())
                }) {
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
                .execute("DELETE FROM pg3_deferred WHERE rowid=?1", [row]))?;
        }
        Ok(joined)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
                .execute("UPDATE pg3_deferred SET expires=0", [])
                .unwrap(),
            32
        );
        msg.plaintext.resize(4 * 1024 * 1024, 1);
        queue(&msg).unwrap();
        queue(&msg).unwrap();
        assert!(matches!(queue(&msg), Err(Error::Verify)));
    }
}
