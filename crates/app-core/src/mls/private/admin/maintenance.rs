//! Every device gets a new key in the group each month. An admin's phone makes the change by
//! itself, any other asks for it (`ask`). Whose key is two months old is gone, and is removed.
use super::AccountId;
use super::{Advance, Change, Messenger, Net, Own, Result, Role, Roster, hex, leaves, now_ms};

/// The keys are looked at this often (s), and asked for anew at most this often. Each change
/// makes what was asked before it worthless.
const RETRY: u64 = 3600;

impl<N: Net> Messenger<N> {
    pub(super) async fn maintain_leaves(&mut self, state: &Advance) -> Result<bool> {
        let (cp, now) = (&state.checkpoint, now_ms() / 1000);
        let g = cp.group;
        // Avoid rescanning every leaf and writing the clock at the
        // foreground poll interval. A new epoch always needs observation.
        if let Some(data) = self.store.secret(&format!("pg1-age-{}", hex(&g)))?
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
        let admin = view.roles.role(&AccountId::from_bytes(self.local.account)) >= Role::Admin;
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
        if let Some(own) = Own::load(&self.store, g)?
            && (now.saturating_sub(own.at) < RETRY
                || own.made.is_some_and(|m| m.asked_in == cp.read_hash))
        {
            return Ok(false);
        }
        self.propose_leaf(g, leaves::Action::Refresh).await?;
        Ok(true)
    }
}
