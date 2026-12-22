//! A community association requires an admin edit in each private log.
//! A one-sided edit has no effect on access, discovery or membership.
use super::{Error, Result, Role};
use crate::{
    crypto::sha256,
    messenger::{Messenger, Net, Received, hex, unhex},
};
use songbird_content::schema::{DataMessage, GroupUpdate, data_message, group_update};
use songbird_types::AccountId;
use std::collections::BTreeSet;

type Id = [u8; 16];
const LIMIT: usize = 256;
const PARENT: &str = "pg1-community-parent-";
const CHILD: &str = "pg1-community-child-";

fn binding(parent: Id, child: Id, actor: Id) -> [u8; 32] {
    sha256(&[b"songbird private community v1\0", &parent, &child, &actor])
}
impl<N: Net> Messenger<N> {
    fn endorsements(&self, group: Id, side: &str) -> Result<BTreeSet<[u8; 48]>> {
        let Some(data) = self.store.secret(&format!("{side}{}", hex(&group)))? else {
            return Ok(BTreeSet::new());
        };
        let (items, tail) = data.as_chunks::<48>();
        if items.len() > LIMIT || !tail.is_empty() {
            return Err(Error::Storage);
        }
        Ok(items.iter().copied().collect())
    }

    pub(super) fn community_edit(&self, group: Id, actor: Id, value: &str) -> Result<Received> {
        let Some((side, token)) = [PARENT, CHILD]
            .into_iter()
            .find_map(|s| value.strip_prefix(s).map(|t| (s, t)))
        else {
            return Ok(Received::Nothing);
        };
        let Ok(digest) = unhex::<32>(token) else {
            return Ok(Received::Nothing);
        };
        let roles = self.group_roles(&group)?;
        if roles.role(&AccountId::from_bytes(actor)) < Role::Admin
            || roles.policy.is_channel()
            || (side == PARENT) != roles.policy.is_space()
        {
            return Ok(Received::Nothing);
        }
        let mut items = self.endorsements(group, side)?;
        let mut entry = [0; 48];
        entry[..16].copy_from_slice(&actor);
        entry[16..].copy_from_slice(&digest);
        if items.len() >= LIMIT || !items.insert(entry) {
            return Ok(Received::Nothing);
        }
        let items: Vec<_> = items.into_iter().collect();
        self.store
            .put_secret(&format!("{side}{}", hex(&group)), items.as_flattened())?;
        Ok(Received::GroupUpdated {
            group,
            title: self.group_title(&group)?,
        })
    }

    pub(crate) async fn associate_private(&mut self, parent: Id, child: Id) -> Result<()> {
        let actor = self.local.account;
        let me = AccountId::from_bytes(actor);
        if parent == child
            || !self.has_private_group(parent)?
            || !self.has_private_group(child)?
            || !self.group_kind(&parent)?.1
            || !matches!(self.group_kind(&child)?, (false, false, _))
        {
            return Err(Error::Verify);
        }
        let pair = [(parent, PARENT), (child, CHILD)];
        for (g, side) in pair {
            let roles = self.group_roles(&g)?;
            if roles.role(&me) < Role::Admin
                || !roles.may_edit_info(&me)
                || self.endorsements(g, side)?.len() >= LIMIT
            {
                return Err(Error::Verify);
            }
        }
        let token = hex(&binding(parent, child, actor));
        for (g, side) in pair {
            let update = GroupUpdate {
                kind: group_update::Kind::SettingsChanged.into(),
                actor: actor.to_vec(),
                value: format!("{side}{token}"),
                ..Default::default()
            };
            let data = DataMessage {
                group_id: g.to_vec(),
                kind: Some(data_message::Kind::GroupUpdate(update)),
                ..Default::default()
            };
            self.send_group_data(&g, data, "").await?;
        }
        Ok(())
    }

    pub(crate) fn associated_private(&self, parent: Id) -> Result<Option<Vec<Id>>> {
        if !self.has_private_group(parent)? || !self.group_kind(&parent)?.1 {
            return Ok(None);
        }
        let endorsements = self.endorsements(parent, PARENT)?;
        let mut groups = Vec::new();
        if !endorsements.is_empty() {
            for g in self.private_group_ids()? {
                if g == parent {
                    continue;
                }
                let children = self.endorsements(g, CHILD)?;
                if endorsements.intersection(&children).any(|entry| {
                    let Some((actor, digest)) = entry.split_first_chunk::<16>() else {
                        return false;
                    };
                    digest == binding(parent, g, *actor)
                }) {
                    groups.push(g);
                }
            }
        }
        Ok(Some(groups))
    }
}
