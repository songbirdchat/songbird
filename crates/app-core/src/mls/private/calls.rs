//! A room belongs to a single verified epoch. Only the encrypted log
//! tells members that the room exists. No account signature on admission.
use super::{
    AccountId, Checkpoint, Class, Error, Result, Roster, bootstrap, delivery::Next, transport::Log,
};
use crate::{
    calls::{Ticket, ticket},
    messenger::{Messenger, Net, json},
};
use songbird_proto::private_group::rpc;

impl<N: Net> Messenger<N> {
    pub(crate) async fn private_call_ticket(
        &mut self,
        g: [u8; 16],
        join: Option<[u8; 16]>,
        video: bool,
    ) -> Result<Ticket> {
        if !matches!(self.sync_private_group(g).await?, Next::Idle)
            || self.private_removal_pending(g)?
            || self
                .store
                .secret(&format!("pg1-leaving-{:032x}", u128::from_be_bytes(g)))?
                .is_some()
        {
            return Err(Error::KeysPending);
        }
        let state = Checkpoint::load(g, &self.store)?;
        let cp = &state.checkpoint;
        let dir = self.private_directory(g)?;
        let roster = Roster::verify(&state.group, |d, k| dir.resolve(d, k))?;
        let grant = roster.load_grant(&self.local, cp.public, &self.store)?;
        let account = AccountId::from_bytes(self.local.account);
        let post = roster.roles.may_send(&account);
        let mode = if join.is_some() {
            if post { rpc::SPEAK } else { rpc::LISTEN }
        } else {
            if !post || !roster.roles.may_start_call(&account) {
                return Err(Error::Verify);
            }
            if video { rpc::VIDEO } else { rpc::AUDIO }
        };
        let room = join.unwrap_or_default();
        let input = rpc::call_input(&g, cp.epoch, cp.rev, mode, &room);
        let proof = if post {
            grant.sign(Class::Post, &input)?
        } else {
            [0; 64]
        };
        let authority = if join.is_some() {
            [0; 64]
        } else if let Some(permit) = grant.call_permit {
            permit
        } else {
            grant.countersign(&input)?
        };
        let read = bootstrap::access(&state.provider, &state.group)?;
        let request = rpc::encode(
            rpc::CALL,
            g,
            &[
                &cp.epoch.to_be_bytes(),
                &cp.rev.to_be_bytes(),
                read.as_slice(),
                &[mode],
                &room,
                &proof,
                &authority,
            ],
        );
        let reply = Log(&self.net)
            .request(request)
            .await?
            .filter(|b| b.len() <= 16 * 1024)
            .ok_or(Error::Verify)?;
        let mut t = ticket(&json(&reply)?)?;
        t.listen_only = mode == rpc::LISTEN;
        if t.call == [0; 16] || join.is_some_and(|id| id != t.call) {
            return Err(Error::Verify);
        }
        Ok(t)
    }
}
