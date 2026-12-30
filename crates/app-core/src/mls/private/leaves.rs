//! Client-only leaf lifetime tracking. Only a verified change in the leaf
//! encryption key resets its age. A message or a new group epoch does not.
use super::{
    AccountId, BTreeMap, Class, DeviceSigner, Error, LeafNodeIndex, MlsGroup, Reader, Result, Role,
    Roster, Zeroizing, device,
};
use crate::{crypto::sha256, mls::DeviceProvider, store::Store};
use openmls::prelude::{
    LeafNodeParameters, MlsMessageIn, ProcessedMessageContent, Proposal, Sender,
    tls_codec::{Deserialize as _, Serialize as _},
};
use openmls_traits::OpenMlsProvider as _;
use songbird_proto::private_group::{MAX_POST, VERSION, bundle};

const DAY: u64 = 86400;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Refresh,
    Depart,
}
pub struct Maintenance {
    pub refresh: bool,
    pub prune: Vec<LeafNodeIndex>,
    /// Roles that cannot be removed by this admin or need succession.
    pub blocked: usize,
}
impl std::fmt::Debug for Maintenance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Maintenance(..)")
    }
}
impl Roster<'_> {
    /// Observe the latest verified state on sync and before preparing a prune.
    /// The caller supplies its local time in Unix seconds.
    pub fn maintenance(&self, store: &Store, now: u64) -> Result<Maintenance> {
        let id: [u8; 16] = self
            .group
            .group_id()
            .as_slice()
            .try_into()
            .map_err(|_| Error::Verify)?;
        let name = format!("pg1-age-{:032x}", u128::from_be_bytes(id));
        let epoch = self.group.epoch().as_u64();
        let mut old = BTreeMap::new();
        if let Some(data) = store.secret(&name)? {
            let mut r = Reader::new(&data);
            if r.u64()? > now || r.u64()? > epoch {
                return Err(Error::Verify);
            }
            let n = r.u16()?;
            if usize::from(n) > songbird_groups::roles::MAX_ENTRIES {
                return Err(Error::Storage);
            }
            for _ in 0..n {
                old.insert(r.array::<32>()?, r.u64()?);
            }
            r.finish()?;
        }
        let mut data = Zeroizing::new(now.to_be_bytes().to_vec());
        data.extend(epoch.to_be_bytes());
        data.extend(
            u16::try_from(self.leaves.len())
                .map_err(|_| Error::Storage)?
                .to_be_bytes(),
        );
        let own = self.group.own_leaf_index();
        let (_, actor) = self.leaves.get(&own).ok_or(Error::Verify)?;
        let role = self.roles.role(actor);
        let mut tasks = Maintenance {
            refresh: false,
            prune: Vec::new(),
            blocked: 0,
        };
        for m in self.group.members() {
            let (d, account) = self.leaves.get(&m.index).ok_or(Error::Verify)?;
            let digest = sha256(&[d, account.as_bytes(), &m.encryption_key]);
            // Whoever may not write can't ask for new keys, unless an admin has accepted them.
            // Their time starts once they may: a reader isn't dropped for what they can't do.
            let asks = m.index == own || self.roles.may_send(account);
            let first = old.get(&digest).copied().filter(|_| asks).unwrap_or(now);
            let age = now.checked_sub(first).ok_or(Error::Verify)?;
            data.extend(digest);
            data.extend(first.to_be_bytes());
            if m.index == own {
                tasks.refresh = age >= 30 * DAY;
            } else if age >= 60 * DAY {
                if role >= Role::Admin && (*account == *actor || role > self.roles.role(account)) {
                    tasks.prune.push(m.index);
                } else {
                    tasks.blocked += 1;
                }
            }
        }
        store.put_secret(&name, &data)?;
        Ok(tasks)
    }
}

/// Deliver this encrypted proposal to the admins (`ask`). Keep the provider, with the pending
/// proposal, for the change that is made of it.
pub fn propose(
    group: &mut MlsGroup,
    provider: &DeviceProvider,
    signer: &DeviceSigner,
    action: Action,
) -> Result<Vec<u8>> {
    if group.pending_proposals().next().is_some() {
        return Err(Error::Verify);
    }
    group.set_aad(vec![VERSION, Class::Members.code()]);
    let msg = match action {
        Action::Refresh => {
            group
                .propose_self_update(provider, signer, LeafNodeParameters::default())
                .map_err(|_| Error::Verify)?
                .0
        }
        Action::Depart => group
            .leave_group(provider, signer)
            .map_err(|_| Error::Verify)?,
    };
    let wire = msg.tls_serialize_detached().map_err(|_| Error::Malformed)?;
    let q = group.pending_proposals().next().ok_or(Error::Storage)?;
    // Include the local echo binding in the same encrypted provider snapshot.
    // OpenMLS cannot open our own proposal. Never ignore a failed decryption.
    let digest = sha256(&[&wire, q.proposal_reference_ref().as_slice()]);
    provider
        .storage()
        .values
        .write()
        .map_err(|_| Error::Storage)?
        .insert(binding(group), digest.to_vec());
    Ok(wire)
}
fn binding(group: &MlsGroup) -> Vec<u8> {
    [
        b"songbird private proposal echo v1\0".as_slice(),
        group.group_id().as_slice(),
    ]
    .concat()
}
pub(super) fn reference(
    group: &mut MlsGroup,
    provider: &DeviceProvider,
    wire: &[u8],
    resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
) -> Result<Vec<u8>> {
    if let Some(q) = group
        .pending_proposals()
        .find(|q| q.sender() == &Sender::Member(group.own_leaf_index()))
    {
        let reference = q.proposal_reference_ref().as_slice();
        let digest = sha256(&[wire, reference]);
        if provider
            .storage()
            .values
            .read()
            .map_err(|_| Error::Storage)?
            .get(&binding(group))
            .is_some_and(|v| v == &digest)
        {
            return Ok(reference.to_vec());
        }
    }
    accept(group, provider, wire, resolve)
}

pub(super) fn check(
    view: &Roster<'_>,
    sender: &Sender,
    p: &Proposal,
    resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
) -> Result<()> {
    let Sender::Member(index) = sender else {
        return Err(Error::Verify);
    };
    let (d, a) = view.leaves.get(index).ok_or(Error::Verify)?;
    match p {
        Proposal::Update(u)
            if device(u.leaf_node().credential())? == *d
                && resolve(d, u.leaf_node().signature_key().as_slice()) == Some(*a) =>
        {
            Ok(())
        }
        Proposal::Remove(r) if r.removed() == *index => Ok(()),
        _ => Err(Error::Verify),
    }
}
/// Process on a disposable snapshot. Discard the snapshot on any error.
pub fn accept(
    group: &mut MlsGroup,
    provider: &DeviceProvider,
    wire: &[u8],
    resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
) -> Result<Vec<u8>> {
    if wire.len() > MAX_POST {
        return Err(Error::Malformed);
    }
    let m = MlsMessageIn::tls_deserialize_exact(wire)
        .map_err(|_| Error::Malformed)?
        .try_into_protocol_message()
        .map_err(|_| Error::Malformed)?;
    let processed = group
        .process_message(provider, m)
        .map_err(|_| Error::Verify)?;
    if processed.aad() != [VERSION, Class::Members.code()] || processed.epoch() != group.epoch() {
        return Err(Error::Verify);
    }
    let ProcessedMessageContent::ProposalMessage(p) = processed.into_content() else {
        return Err(Error::Verify);
    };
    check(
        &Roster::verify(group, &resolve)?,
        p.sender(),
        p.proposal(),
        resolve,
    )?;
    let reference = p.proposal_reference_ref().as_slice().to_vec();
    group
        .store_pending_proposal(provider.storage(), *p)
        .map_err(|_| Error::Storage)?;
    Ok(reference)
}
/// Only an admin can post the result, with fresh role keys and both proofs.
pub fn commit(
    group: &mut MlsGroup,
    provider: &DeviceProvider,
    signer: &DeviceSigner,
    wires: &[&[u8]],
    resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
) -> Result<Vec<u8>> {
    let view = Roster::verify(group, &resolve)?;
    let (_, a) = view
        .leaves
        .get(&group.own_leaf_index())
        .ok_or(Error::Verify)?;
    if view.roles.role(a) < Role::Admin || group.pending_proposals().next().is_some() {
        return Err(Error::Verify);
    }
    for wire in wires {
        accept(group, provider, wire, &resolve)?;
    }
    group.set_aad(vec![VERSION, Class::Members.code()]);
    let removed = group
        .pending_proposals()
        .filter_map(|q| match q.proposal() {
            Proposal::Remove(r) => Some(r.removed()),
            _ => None,
        })
        .collect::<Vec<_>>();
    let commit = finish(group, provider, signer, &removed, true, &resolve)?;
    let commit = commit
        .tls_serialize_detached()
        .map_err(|_| Error::Malformed)?;
    bundle(wires, &commit).ok_or(Error::Malformed)
}

/// Prepare an admin removal or a corrective commit. A removed device
/// cannot return through an existing link. On the final leaf, exclude the
/// whole account, including any replacement devices.
pub fn remove(
    group: &mut MlsGroup,
    provider: &DeviceProvider,
    signer: &DeviceSigner,
    removed: &[LeafNodeIndex],
    resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
) -> Result<Vec<u8>> {
    let view = Roster::verify(group, &resolve)?;
    let own = group.own_leaf_index();
    let (_, actor) = view.leaves.get(&own).ok_or(Error::Verify)?;
    let role = view.roles.role(actor);
    if removed.is_empty()
        || removed.len() > view.leaves.len()
        || role < Role::Admin
        || group.pending_proposals().next().is_some()
    {
        return Err(Error::Verify);
    }
    let mut seen = std::collections::BTreeSet::new();
    for index in removed {
        let (_, a) = view.leaves.get(index).ok_or(Error::Verify)?;
        if *index == own || !seen.insert(*index) || (a != actor && role <= view.roles.role(a)) {
            return Err(Error::Verify);
        }
    }
    group.set_aad(vec![VERSION, Class::Members.code()]);
    finish(group, provider, signer, removed, false, resolve)?
        .tls_serialize_detached()
        .map_err(|_| Error::Malformed)
}

/// Recompute the eligible leaves on the exact branch before removing any.
pub fn prune(
    group: &mut MlsGroup,
    provider: &DeviceProvider,
    signer: &DeviceSigner,
    store: &Store,
    now: u64,
    resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
) -> Result<Vec<u8>> {
    let tasks = Roster::verify(group, &resolve)?.maintenance(store, now)?;
    remove(group, provider, signer, &tasks.prune, resolve)
}

/// Remove explicit roles only when the last leaf for that account leaves.
/// Never assign an owner here. Transfer ownership first.
fn finish(
    group: &mut MlsGroup,
    provider: &DeviceProvider,
    signer: &DeviceSigner,
    removed: &[LeafNodeIndex],
    by_ref: bool,
    resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
) -> Result<openmls::prelude::MlsMessageOut> {
    let (mut roles, mut exclusions) = super::Exclusions::read(group.extensions())?;
    let count = roles.explicit.len();
    let remaining: std::collections::BTreeSet<_> = group
        .members()
        .filter(|m| !removed.contains(&m.index))
        .map(|m| resolve(&device(&m.credential)?, &m.signature_key).ok_or(Error::Verify))
        .collect::<Result<_>>()?;
    roles.explicit.retain(|a, _| remaining.contains(a));
    if !remaining.iter().any(|a| roles.role(a) == Role::Owner) {
        return Err(Error::Verify);
    }
    let restrict = !by_ref && !roles.links.is_empty() && !removed.is_empty();
    if restrict {
        let view = Roster::verify(group, &resolve)?;
        for index in removed {
            let (d, a) = view.leaves.get(index).ok_or(Error::Verify)?;
            exclusions.remove(
                group.group_id().as_slice(),
                &roles,
                d,
                a,
                !remaining.contains(a),
            );
        }
    }
    let mut builder = group.commit_builder().consume_proposal_store(by_ref);
    if !by_ref {
        builder = builder.propose_removals(removed.iter().copied());
    }
    if restrict || count != roles.explicit.len() {
        let exts = super::config_with(&roles, &exclusions)?
            .group_context_extensions()
            .clone();
        builder = builder
            .propose_group_context_extensions(exts)
            .map_err(|_| Error::Verify)?;
    }
    let (msg, _, _) = builder
        .load_psks(provider.storage())
        .map_err(|_| Error::Verify)?
        .build(provider.rand(), provider.crypto(), signer, |_| true)
        .map_err(|_| Error::Verify)?
        .stage_commit(provider)
        .map_err(|_| Error::Verify)?
        .into_messages();
    Ok(msg)
}

/// An admin may refresh directly, including in a single-device group.
pub fn refresh_admin(
    group: &mut MlsGroup,
    provider: &DeviceProvider,
    signer: &DeviceSigner,
    resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
) -> Result<Vec<u8>> {
    let view = Roster::verify(group, resolve)?;
    let (_, account) = view
        .leaves
        .get(&group.own_leaf_index())
        .ok_or(Error::Verify)?;
    if view.roles.role(account) < Role::Admin || group.pending_proposals().next().is_some() {
        return Err(Error::Verify);
    }
    group.set_aad(vec![VERSION, Class::Members.code()]);
    let (msg, _, _) = group
        .self_update(provider, signer, LeafNodeParameters::default())
        .map_err(|_| Error::Verify)?
        .into_messages();
    msg.tls_serialize_detached().map_err(|_| Error::Malformed)
}
