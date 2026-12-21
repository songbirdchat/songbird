//! Add-only selection for the membership benchmark. No network or presence queries.
use super::{Roles, client, crypto::GROUP_CIPHERSUITE};
use openmls::prelude::*;
use songbird_groups::{
    ds::roles_in,
    roles::{Change, MAX_ENTRIES, authorize},
};
use songbird_types::{AccountId, DeviceId};
use std::collections::BTreeMap;

/// The same capabilities used by the app's KeyPackages.
#[must_use]
pub fn capabilities() -> Capabilities {
    client::caps()
}

/// Install the app's actual group-context policy in a synthetic encrypted group.
pub fn config(roles: &Roles, ds: &[u8; 32]) -> crate::Result<MlsGroupCreateConfig> {
    Ok(MlsGroupCreateConfig::builder()
        .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
        .max_past_epochs(1)
        .ciphersuite(GROUP_CIPHERSUITE)
        .capabilities(capabilities())
        .with_group_context_extensions(context_extensions(roles, ds)?)
        .build())
}

/// Choose one signer for this exact batch of new accounts. The caller supplies
/// verified device ownership and a nonblocking, operation-specific readiness
/// check. The original signer must be authorized even when a helper is ready.
/// None rejects this path. Never use a selection after an epoch change or
/// retry with a second signer after staging a commit.
#[must_use]
pub fn select(
    group: &MlsGroup,
    adds: &[KeyPackage],
    account: impl Fn(DeviceId) -> Option<AccountId>,
    ready: impl Fn(LeafNodeIndex) -> bool,
) -> Option<LeafNodeIndex> {
    if !group.is_active()
        || group.ciphersuite() != GROUP_CIPHERSUITE
        || group.pending_commit().is_some()
        || group.pending_proposals().next().is_some()
        || adds.is_empty()
        || adds.len() >= MAX_ENTRIES
    {
        return None;
    }
    let roles = roles_in(group.extensions()).ok()?;
    let mut leaves = BTreeMap::new();
    let mut change = Change::default();
    let mut devices = std::collections::BTreeSet::new();
    for m in group.members() {
        let device = DeviceId::from_slice(m.credential.serialized_content()).ok()?;
        let owner = account(device)?;
        if !devices.insert(device) || leaves.len() >= MAX_ENTRIES - adds.len() {
            return None;
        }
        leaves.insert(m.index.u32(), owner);
        change.before.insert(owner);
    }
    for package in adds {
        let device =
            DeviceId::from_slice(package.leaf_node().credential().serialized_content()).ok()?;
        let owner = account(device)?;
        if package.ciphersuite() != GROUP_CIPHERSUITE
            || !devices.insert(device)
            || change.before.contains(&owner)
        {
            return None;
        }
        change.gained.insert(owner);
    }
    change.after = change.before.union(&change.gained).copied().collect();
    let local = group.own_leaf_index();
    authorize(leaves.get(&local.u32())?, &roles, &roles, &change).ok()?;

    // MLS fills the first vacant leaf. Prefer its sibling when filling a
    // gap, or the previous edge of a growing tree when appending.
    let end = leaves.last_key_value()?.0.checked_add(1)?;
    let next = (0..end)
        .find(|slot| !leaves.contains_key(slot))
        .unwrap_or(end);
    let preferred = if next == end { end - 1 } else { next ^ 1 };
    let candidate = LeafNodeIndex::new(preferred);
    if candidate != local
        && let Some(actor) = leaves.get(&preferred)
        && authorize(actor, &roles, &roles, &change).is_ok()
        && ready(candidate)
    {
        return Some(candidate);
    }
    Some(local)
}

fn context_extensions(roles: &Roles, ds: &[u8; 32]) -> crate::Result<Extensions<GroupContext>> {
    Extensions::from_vec(vec![
        Extension::RequiredCapabilities(RequiredCapabilitiesExtension::new(
            &[ExtensionType::Unknown(
                songbird_groups::roles::ROLES_EXTENSION,
            )],
            &[ProposalType::SelfRemove],
            &[CredentialType::Basic],
        )),
        Extension::Unknown(
            songbird_groups::roles::ROLES_EXTENSION,
            UnknownExtension(roles.encode()),
        ),
        Extension::ExternalSenders(songbird_groups::ds::ds_external_senders(ds)),
    ])
    .map_err(|_| crate::Error::Malformed)
}
