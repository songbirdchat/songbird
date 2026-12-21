//! Private leaf maintenance. A readiness exchange never queues an MLS
//! proposal by itself. Only a recent reply from a verified admin counts.
use super::{
    AccountId, Advance, Change, Id, Invitation, Log, Messenger, Net, Result, Role, Roster, Store,
    db, hex, leaves, params, rpc, sha256,
};
use crate::crypto::random;
use rusqlite::OptionalExtension as _;

const WINDOW: u64 = 90;
const RETRY: u64 = 3600;
const ASK: u8 = 1;
const READY: u8 = 2;

fn channel(state: &Advance) -> [u8; 32] {
    let cp = &state.checkpoint;
    sha256(&[
        b"songbird private refresh readiness v3\0",
        &cp.group,
        &cp.read_hash,
    ])
}

fn fresh(probe: &[u8], branch: &[u8; 32], nonce: &Id, now: u64) -> bool {
    let Some((sent, value)) = probe.split_first_chunk::<8>() else {
        return false;
    };
    value.strip_prefix(branch.as_slice()) == Some(nonce.as_slice())
        && now
            .checked_sub(u64::from_be_bytes(*sent))
            .is_some_and(|age| age < WINDOW)
}

impl<N: Net> Messenger<N> {
    // Use existing sealed sessions only. Never fetch a stranger's keys
    // because of a probe. Persist the sending chain before network I/O.
    async fn notify_leaf(
        &mut self,
        state: &Advance,
        addr: (Id, Id),
        tag: u8,
        nonce: Id,
    ) -> Result<()> {
        if self.store.is_blocked(&addr.0)? || !self.sessions.has(&addr) {
            return Ok(());
        }
        let mut body = b"PG3U".to_vec();
        body.extend(state.checkpoint.group);
        body.extend(channel(state));
        body.push(tag);
        body.extend(nonce);
        self.send_leaf_notice(addr, &body).await
    }

    pub(super) async fn send_leaf_notice(&mut self, addr: (Id, Id), body: &[u8]) -> Result<()> {
        let invite = Invitation::prepare(&self.net, body).await?.encode()?;
        let mut sessions = self.sessions.clone();
        let sealed = sessions.encrypt(&self.local, &addr, &invite)?;
        let tx = db(self.store.db_ref().unchecked_transaction())?;
        Store::write_sessions(&tx, &sessions, &addr)?;
        db(tx.commit())?;
        self.sessions = sessions;
        let access = self.welcome_access(addr.0)?;
        Log(&self.net)
            .request(rpc::encode(rpc::WELCOME, addr.1, &[&access, &sealed]))
            .await?;
        Ok(())
    }

    pub(super) async fn maintain_leaves(&mut self, state: &Advance, now: u64) -> Result<bool> {
        let cp = &state.checkpoint;
        let g = cp.group;
        let echo = channel(state);
        let conn = self.store.db_ref();
        let incoming=db(conn.query_row(
            "SELECT account,device,body FROM pg3_control WHERE g=?1 AND echo=?2 ORDER BY rowid LIMIT 1",
            params![g,echo],|r|Ok((r.get::<_,Id>(0)?,r.get::<_,Id>(1)?,r.get::<_,Vec<u8>>(2)?))).optional())?;
        // Avoid rescanning every leaf and writing the clock at the
        // foreground poll interval. A new epoch always needs observation.
        if incoming.is_none()
            && let Some(data) = self.store.secret(&format!("pg3-age-{}", hex(&g)))?
            && let Some((at, rest)) = data.split_first_chunk::<8>()
            && rest.starts_with(&cp.epoch.to_be_bytes())
            && now.saturating_sub(u64::from_be_bytes(*at)) < RETRY
        {
            return Ok(false);
        }
        if self.private_work()?.iter().any(|(id, _)| *id == g) {
            return Ok(false);
        }
        let dir = self.private_directory(g)?;
        let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
        let tasks = view.maintenance(&self.store, now)?;
        let role = |a: Id| view.roles.role(&AccountId::from_bytes(a));
        let admin = role(self.local.account) >= Role::Admin;
        let name = format!("pg3-probe-{}", hex(&g));
        let previous = self.store.secret(&name)?;
        if let Some((a, d, body)) = incoming {
            db(conn.execute(
                "DELETE FROM pg3_control WHERE g=?1 AND echo=?2 AND device=?3",
                params![g, echo, d],
            ))?;
            if !view
                .leaves
                .values()
                .any(|(device, account)| *device == d && *account.as_bytes() == a)
                || d == self.local.device
                || self.store.is_blocked(&a)?
            {
                return Ok(false);
            }
            let Some((&tag, bytes)) = body.split_first() else {
                return Ok(false);
            };
            let Ok(nonce) = Id::try_from(bytes) else {
                return Ok(false);
            };
            if tag == ASK && admin && role(a) < Role::Admin {
                self.notify_leaf(state, (a, d), READY, nonce).await?;
            } else if tag == READY
                && !admin
                && tasks.refresh
                && role(a) >= Role::Admin
                && previous
                    .as_ref()
                    .is_some_and(|p| fresh(p, &echo, &nonce, now))
            {
                self.propose_leaf(g, leaves::Action::Refresh).await?;
                return Ok(true);
            }
        }
        if !tasks.prune.is_empty() {
            self.change_private(g, Change::Prune(now)).await?;
            return Ok(true);
        }
        if !tasks.refresh {
            return Ok(false);
        }
        if admin {
            self.change_private(g, Change::Refresh).await?;
            return Ok(true);
        }
        if previous
            .as_ref()
            .and_then(|p| p.first_chunk::<8>())
            .is_some_and(|at| now.saturating_sub(u64::from_be_bytes(*at)) < RETRY)
        {
            return Ok(false);
        }
        let nonce = *random::<16>()?;
        let mut probe = now.to_be_bytes().to_vec();
        probe.extend(echo);
        probe.extend(nonce);
        self.store.put_secret(&name, &probe)?;
        for (d, a) in view.leaves.values() {
            if view.roles.role(a) >= Role::Admin {
                let _ = self
                    .notify_leaf(state, (*a.as_bytes(), *d), ASK, nonce)
                    .await;
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readiness_requires_exact_nonce_and_recent_local_clock() {
        let nonce = *random::<16>().unwrap();
        let mut other = nonce;
        other[0] ^= 1;
        let echo = [7; 32];
        let mut probe = 100u64.to_be_bytes().to_vec();
        probe.extend(echo);
        probe.extend(nonce);
        assert!(fresh(&probe, &echo, &nonce, 189));
        assert!(!fresh(&probe, &[6; 32], &nonce, 100));
        assert!(!fresh(&probe, &echo, &nonce, 190));
        assert!(!fresh(&probe, &echo, &nonce, 99));
        assert!(!fresh(&probe, &echo, &other, 100));
        assert!(!fresh(&[], &echo, &nonce, 100));
    }
}
