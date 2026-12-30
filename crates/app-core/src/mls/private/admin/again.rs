//! Take someone out of a group and invite them again, with fresh keys: the way back for a
//! device that missed entries the log no longer has.
//!
//! These are two changes, and this device can stop between them. What is left to do is saved
//! first, so that nobody stays out because a phone died half-way.
use super::{
    AccountId, Change, Checkpoint, Error, Id, Messenger, Net, Reader, Result, Role, Roster, hex,
    now_ms,
};

/// How long an unfinished change is tried again (ms).
const TRIED_FOR: u64 = 7 * 86_400_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Remove,
    Add,
}

struct Again {
    account: Id,
    step: Step,
    until: u64,
}

pub(in crate::mls::private) fn again_name(g: Id) -> String {
    format!("pg1-again-{}", hex(&g))
}

impl<N: Net> Messenger<N> {
    fn save_again(&self, g: Id, a: &Again) -> Result<()> {
        let mut data = a.account.to_vec();
        data.push(match a.step {
            Step::Remove => 1,
            Step::Add => 2,
        });
        data.extend(a.until.to_be_bytes());
        self.store.put_secret(&again_name(g), &data)
    }

    fn load_again(&self, g: Id) -> Result<Option<Again>> {
        let Some(data) = self.store.secret(&again_name(g))? else {
            return Ok(None);
        };
        let mut r = Reader::new(&data);
        let again = Again {
            account: r.array()?,
            step: match r.take(1)? {
                [1] => Step::Remove,
                [2] => Step::Add,
                _ => return Err(Error::Storage),
            },
            until: r.u64()?,
        };
        r.finish()?;
        Ok(Some(again))
    }

    /// Who could take this account out of the group and invite it again, as far as this device
    /// last knew: people of a higher role, then this account's own other device.
    ///
    /// # Errors
    /// The saved state can't be read.
    pub fn private_helpers(&self, g: Id) -> Result<Vec<Id>> {
        let dir = self.private_directory(g)?;
        let state = Checkpoint::load(g, &self.store)?;
        let view = Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
        let me = AccountId::from_bytes(self.local.account);
        let mine = view.roles.role(&me);
        let mut out: Vec<(Role, Id)> = Vec::new();
        for (d, a) in view.leaves.values() {
            let role = view.roles.role(a);
            let account = *a.as_bytes();
            let able = role >= Role::Admin
                && role >= view.roles.policy.add
                && (role > mine || (*a == me && *d != self.local.device));
            if able
                && !out.iter().any(|(_, seen)| *seen == account)
                && !self.store.is_blocked(&account)?
            {
                out.push((role, account));
            }
        }
        out.sort_by_key(|(role, a)| (*a == self.local.account, std::cmp::Reverse(*role), *a));
        Ok(out.into_iter().map(|(_, a)| a).collect())
    }

    /// Take `account` out of the group and invite it again. For this account it does so with
    /// its other devices.
    ///
    /// # Errors
    /// Not allowed, or the network failed: then the rest is done when the group is next
    /// refreshed.
    pub async fn add_again(&mut self, g: Id, account: Id) -> Result<()> {
        if self.store.is_blocked(&account)? {
            return Err(Error::Verify);
        }
        // Without their keys they would only be taken out.
        if self.devices_of(&account, true).await?.is_empty() {
            return Err(Error::KeysPending);
        }
        self.save_again(
            g,
            &Again {
                account,
                step: Step::Remove,
                until: now_ms().saturating_add(TRIED_FOR),
            },
        )?;
        self.finish_again(g).await.map(|_| ())
    }

    /// Do what is left of [`Self::add_again`]. Answers whether there was anything.
    pub(super) async fn finish_again(&mut self, g: Id) -> Result<bool> {
        let Some(mut again) = self.load_again(g)? else {
            return Ok(false);
        };
        if again.until <= now_ms() {
            self.forget_again(g)?;
            return Ok(false);
        }
        let accounts = [again.account];
        if again.step == Step::Remove {
            if self.in_roster(g, again.account)? {
                self.step_again(g, Change::Again(again.account)).await?;
            }
            again.step = Step::Add;
            self.save_again(g, &again)?;
        }
        // Another admin may have invited them meanwhile.
        if !self.in_roster(g, again.account)? {
            self.step_again(g, Change::Add(&accounts)).await?;
        }
        self.forget_again(g)?;
        Ok(true)
    }

    async fn step_again(&mut self, g: Id, change: Change<'_>) -> Result<()> {
        let result = self.change_private(g, change).await;
        // Refused for good, not for now.
        if matches!(result, Err(Error::Verify | Error::Malformed)) {
            self.forget_again(g)?;
        }
        result
    }

    fn forget_again(&self, g: Id) -> Result<()> {
        super::db(self.store.db_ref().execute(
            "DELETE FROM meta WHERE key=?1",
            [format!("s.{}", again_name(g))],
        ))?;
        Ok(())
    }

    /// Whether the account has a device in the group, other than this one.
    fn in_roster(&self, g: Id, account: Id) -> Result<bool> {
        Ok(self
            .private_directory(g)?
            .addresses()
            .any(|(a, d)| a == account && d != self.local.device))
    }
}
