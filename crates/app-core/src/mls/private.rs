//! Private groups. A client must resolve each leaf against the verified
//! device directory before using it as a grant recipient or accepting its work.
use super::{
    Role, Roles,
    crypto::{DeviceSigner, GROUP_CIPHERSUITE},
};
use crate::{
    Error, Result,
    crypto::Reader,
    session::{Decrypted, Local, Sessions},
};
use openmls::prelude::{Credential, LeafNodeIndex, MlsGroup};
use openmls_traits::signatures::Signer as _;
mod exclusions;
use exclusions::Exclusions;
use songbird_proto::private_group::{Class, KEYS, KEYS_LEN};
use songbird_types::AccountId;
use std::collections::BTreeMap;
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

/// The registered keys in fixed order. The caller pins them from the
/// verified generation, never from a role grant.
pub type Public = [[u8; 32]; KEYS];
/// Where the admin key is. The others are in the order of their classes.
const ADMIN: usize = 5;
const GRANT: &[u8] = b"songbird private grant v1\0";

pub struct Capabilities {
    public: Public,
    secrets: [Option<DeviceSigner>; KEYS],
    call_permit: Option<[u8; 64]>,
}

impl std::fmt::Debug for Capabilities {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Capabilities([redacted])")
    }
}

struct Grant<'a> {
    group: [u8; 16],
    epoch: u64,
    branch: [u8; 32],
    account: AccountId,
    device: [u8; 16],
    public: Public,
    roles: &'a Roles,
}

impl Grant<'_> {
    fn allowed(&self) -> [bool; KEYS] {
        let role = self.roles.role(&self.account);
        let admin = role >= Role::Admin;
        [
            self.roles.may_send(&self.account),
            self.roles.may_edit_info(&self.account),
            role >= self.roles.policy.add,
            admin,
            // Everyone can ask the admins for something, also where only they write.
            true,
            admin,
        ]
    }

    fn header(&self) -> Vec<u8> {
        let mut b = GRANT.to_vec();
        b.extend(self.group);
        b.extend(self.epoch.to_be_bytes());
        b.extend(self.branch);
        b.extend(self.account.as_bytes());
        b.extend(self.device);
        b.extend(self.public.as_flattened());
        b.extend(self.allowed().map(u8::from));
        b
    }
}

impl Capabilities {
    /// Only the creator or the admin preparing a new permission generation
    /// should generate them all. Install only the grants for the new roster.
    pub fn generate() -> Result<Self> {
        let mut public = [[0; 32]; KEYS];
        let mut secrets = std::array::from_fn(|_| None);
        for (slot, key) in secrets.iter_mut().zip(&mut public) {
            let signer = DeviceSigner::generate().map_err(|_| Error::Random)?;
            *key = signer.public().try_into().map_err(|_| Error::Verify)?;
            *slot = Some(signer);
        }
        Ok(Self {
            public,
            secrets,
            call_permit: None,
        })
    }

    #[must_use]
    pub const fn public(&self) -> Public {
        self.public
    }

    fn proof(&self, i: usize, input: &[u8]) -> Result<[u8; 64]> {
        self.secrets
            .get(i)
            .and_then(Option::as_ref)
            .ok_or(Error::Verify)?
            .sign(input)
            .map_err(|_| Error::Verify)?
            .try_into()
            .map_err(|_| Error::Verify)
    }
    pub fn sign(&self, class: Class, input: &[u8]) -> Result<[u8; 64]> {
        self.proof(usize::from(class.code() - 1), input)
    }
    pub fn countersign(&self, input: &[u8]) -> Result<[u8; 64]> {
        self.proof(ADMIN, input)
    }

    /// The keys and the permit to start calls.
    const BODY: usize = KEYS_LEN + 64;

    fn encode(&self, g: &Grant<'_>) -> Result<Zeroizing<Vec<u8>>> {
        let mut packet = Zeroizing::new(g.header());
        packet.extend_from_slice(&self.body(g)?);
        Ok(packet)
    }

    /// What `g` may have of these keys.
    fn body(&self, g: &Grant<'_>) -> Result<Zeroizing<Vec<u8>>> {
        if self.public != g.public {
            return Err(Error::Verify);
        }
        let mut packet = Zeroizing::new(Vec::with_capacity(Self::BODY));
        for (allowed, key) in g.allowed().into_iter().zip(&self.secrets) {
            if allowed {
                packet.extend(key.as_ref().ok_or(Error::Verify)?.seed());
            } else {
                // All permission sets have the same encrypted payload length.
                packet.extend([0; 32]);
            }
        }
        let permit = if g.roles.policy.call <= Role::Member {
            let input = songbird_proto::private_group::rpc::call_permit(&g.group, &g.public[0]);
            if let Some(proof) = self.call_permit {
                if !songbird_keys::ed25519_verify(&g.public[ADMIN], &input, &proof) {
                    return Err(Error::Verify);
                }
                proof
            } else {
                self.countersign(&input)?
            }
        } else {
            [0; 64]
        };
        packet.extend(permit);
        Ok(packet)
    }

    fn decode(g: &Grant<'_>, packet: &[u8]) -> Result<Self> {
        let header = g.header();
        let mut r = Reader::new(packet);
        if r.take(header.len())? != header {
            return Err(Error::Verify);
        }
        Self::open_body(g, r.rest())
    }

    /// Exactly the keys that `g` may have, checked against their public halves.
    fn open_body(g: &Grant<'_>, body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let mut secrets = std::array::from_fn(|_| None);
        for ((slot, allowed), key) in secrets.iter_mut().zip(g.allowed()).zip(g.public) {
            if allowed {
                let signer = DeviceSigner::from_seed(r.take(32)?).map_err(|_| Error::Verify)?;
                if signer.public() != key {
                    return Err(Error::Verify);
                }
                *slot = Some(signer);
            } else if r.take(32)? != [0; 32] {
                return Err(Error::Verify);
            }
        }
        let permit = r.array::<64>()?;
        let call_permit = if g.roles.policy.call <= Role::Member {
            let input = songbird_proto::private_group::rpc::call_permit(&g.group, &g.public[0]);
            if !songbird_keys::ed25519_verify(&g.public[ADMIN], &input, &permit) {
                return Err(Error::Verify);
            }
            Some(permit)
        } else if permit == [0; 64] {
            None
        } else {
            return Err(Error::Verify);
        };
        r.finish()?;
        Ok(Self {
            call_permit,
            public: g.public,
            secrets,
        })
    }
}

fn device(c: &Credential) -> Result<[u8; 16]> {
    c.serialized_content().try_into().map_err(|_| Error::Verify)
}

/// A snapshot borrowed from the exact MLS group. The directory resolver
/// must verify the device's MLS signature key and return its owning account.
pub struct Roster<'a> {
    group: &'a MlsGroup,
    roles: Roles,
    exclusions: Exclusions,
    leaves: BTreeMap<LeafNodeIndex, ([u8; 16], AccountId)>,
}
impl std::fmt::Debug for Roster<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Roster([redacted])")
    }
}

impl<'a> Roster<'a> {
    pub fn verify(
        group: &'a MlsGroup,
        resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
    ) -> Result<Self> {
        if !group.is_active()
            || group.ciphersuite() != GROUP_CIPHERSUITE
            || group.group_id().as_slice().len() != 16
        {
            return Err(Error::Verify);
        }
        if !songbird_groups::ds::context_extensions_allowed(group.extensions(), None) {
            return Err(Error::Verify);
        }
        let (roles, exclusions) = Exclusions::read(group.extensions())?;
        let mut leaves = BTreeMap::new();
        let mut seen = std::collections::BTreeSet::new();
        for m in group.members() {
            let d = device(&m.credential)?;
            if !seen.insert(d) || seen.len() > songbird_groups::roles::MAX_ENTRIES {
                return Err(Error::Verify);
            }
            let owner = resolve(&d, &m.signature_key).ok_or(Error::Verify)?;
            leaves.insert(m.index, (d, owner));
        }
        Ok(Self {
            group,
            roles,
            exclusions,
            leaves,
        })
    }

    fn grant(&self, d: [u8; 16], public: Public) -> Result<Grant<'_>> {
        let (_, account) = self
            .leaves
            .values()
            .find(|(device, _)| *device == d)
            .ok_or(Error::Verify)?;
        for (i, key) in public.iter().enumerate() {
            if !songbird_keys::ed25519_public_key_ok(key) || public.iter().take(i).any(|p| p == key)
            {
                return Err(Error::Verify);
            }
        }
        Ok(Grant {
            group: self
                .group
                .group_id()
                .as_slice()
                .try_into()
                .map_err(|_| Error::Verify)?,
            epoch: self.group.epoch().as_u64(),
            branch: crate::crypto::sha256(&[self.group.epoch_authenticator().as_slice()]),
            account: *account,
            device: d,
            public,
            roles: &self.roles,
        })
    }

    fn issuer(&self, local: &Local) -> Result<()> {
        if self.leaves.get(&self.group.own_leaf_index())
            != Some(&(local.device, AccountId::from_bytes(local.account)))
        {
            return Err(Error::Verify);
        }
        Ok(())
    }

    /// An on-device membership export. No other member, key or capability is included.
    pub fn export_membership(&self, local: &Local) -> Result<serde_json::Value> {
        self.issuer(local)?;
        let id: [u8; 16] = self
            .group
            .group_id()
            .as_slice()
            .try_into()
            .map_err(|_| Error::Verify)?;
        Ok(serde_json::json!({
            "group":format!("{:032x}",u128::from_be_bytes(id)),
            "version":songbird_proto::private_group::VERSION,
            "epoch":self.group.epoch().as_u64(),
            "role":self.roles.role(&AccountId::from_bytes(local.account)).as_u8()
        }))
    }

    /// Store only this device's permitted subset. A crash between checkpoint
    /// and grant writes leaves the previous grant unusable on the new branch.
    pub fn save_grant(
        &self,
        local: &Local,
        keys: &Capabilities,
        store: &crate::store::Store,
    ) -> Result<()> {
        self.issuer(local)?;
        let grant = self.grant(local.device, keys.public)?;
        let packet = keys.encode(&grant)?;
        store.put_secret(
            &format!("pg1-grant-{:032x}", u128::from_be_bytes(grant.group)),
            &packet,
        )
    }

    /// Reject a stale generation, a different device, or a previous branch.
    pub fn load_grant(
        &self,
        local: &Local,
        public: Public,
        store: &crate::store::Store,
    ) -> Result<Capabilities> {
        self.issuer(local)?;
        let grant = self.grant(local.device, public)?;
        let packet = store
            .secret(&format!(
                "pg1-grant-{:032x}",
                u128::from_be_bytes(grant.group)
            ))?
            .ok_or(Error::KeysPending)?;
        Capabilities::decode(&grant, &packet)
    }

    /// Use the normal authenticated, sealed session to one verified device.
    pub fn seal_grant(
        &self,
        keys: &Capabilities,
        local: &Local,
        sessions: &mut Sessions,
        to: [u8; 16],
    ) -> Result<Vec<u8>> {
        self.issuer(local)?;
        let g = self.grant(to, keys.public)?;
        let packet = keys.encode(&g)?;
        sessions.encrypt(local, &(*g.account.as_bytes(), to), &packet)
    }

    /// The caller obtains the sender from the authenticated one-to-one
    /// session. The grant must match both the roster and the expected keys.
    pub fn receive_grant(
        &self,
        local: &Local,
        public: Public,
        message: &Decrypted,
    ) -> Result<Capabilities> {
        self.issuer(local)?;
        let sender = self.grant(message.device, public)?;
        let grant = self.grant(local.device, public)?;
        if sender.account.as_bytes() != &message.account
            || sender
                .allowed()
                .into_iter()
                .zip(grant.allowed())
                .any(|(has, needs)| needs && !has)
        {
            return Err(Error::Verify);
        }
        Capabilities::decode(&grant, &message.plaintext)
    }
}

mod recovery;
pub use recovery::{Advance, Checkpoint, Correction};
mod welcome;
pub use welcome::Invitation;

impl Roster<'_> {
    fn link_policy(&self, class: Class, handles: &[[u8; 16]], next: &Roles) -> Result<Exclusions> {
        let mut expected = self.exclusions.clone();
        if class == Class::Members {
            // The public deletion list must exactly match encrypted group policy.
            if !self
                .roles
                .links
                .keys()
                .filter(|h| !next.links.contains_key(*h))
                .eq(handles.iter())
                || self
                    .roles
                    .links
                    .iter()
                    .any(|(h, k)| next.links.get(h).is_some_and(|v| v != k))
            {
                return Err(Error::Verify);
            }
            expected.retain(next);
        }
        Ok(expected)
    }

    fn check_link_add(&self, h: &[u8; 16], d: &[u8; 16], owner: &AccountId) -> Result<()> {
        if !self.roles.links.contains_key(h)
            || self
                .exclusions
                .denies(self.group.group_id().as_slice(), h, d, owner)
        {
            return Err(Error::Verify);
        }
        Ok(())
    }

    fn verified_sender(
        &self,
        msg: &openmls::prelude::ProcessedMessage,
    ) -> Result<&([u8; 16], AccountId)> {
        use openmls::prelude::Sender;
        let Sender::Member(index) = msg.sender() else {
            return Err(Error::Verify);
        };
        let identity = self.leaves.get(index).ok_or(Error::Verify)?;
        if msg.group_id() != self.group.group_id()
            || msg.epoch() != self.group.epoch()
            || device(msg.credential())? != identity.0
        {
            return Err(Error::Verify);
        }
        Ok(identity)
    }

    /// Validate the authenticated sender and the operation before any merge.
    /// The caller checkpoints the provider before processing an untrusted entry.
    pub fn authorize(
        &self,
        class: Class,
        msg: &openmls::prelude::ProcessedMessage,
        resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
    ) -> Result<()> {
        use openmls::prelude::{ProcessedMessageContent, Proposal};
        use songbird_groups::roles::{Change, authorize};
        use std::collections::BTreeSet;
        let (sender, account) = self.verified_sender(msg)?;
        let handles = class.handles(msg.aad()).ok_or(Error::Verify)?;
        let staged = match msg.content() {
            ProcessedMessageContent::ApplicationMessage(_) => {
                return match class {
                    Class::Post if self.roles.may_send(account) => Ok(()),
                    Class::Edit if self.roles.may_edit_info(account) => Ok(()),
                    // Whoever may write asks like they write.
                    Class::Ask if !self.roles.may_send(account) => Ok(()),
                    _ => Err(Error::Verify),
                };
            }
            ProcessedMessageContent::StagedCommitMessage(c) => c,
            _ => return Err(Error::Verify),
        };
        if !songbird_groups::ds::context_extensions_allowed(
            staged.group_context().extensions(),
            None,
        ) {
            return Err(Error::Verify);
        }
        let (next, exclusions) = Exclusions::read(staged.group_context().extensions())?;
        let mut expected = self.link_policy(class, handles, &next)?;
        match class {
            Class::Add
                if self.roles == next
                    && self.roles.role(account) >= self.roles.policy.add
                    && staged.add_proposals().next().is_some()
                    && self.group.extensions() == staged.group_context().extensions() => {}
            Class::Members if self.roles.role(account) >= Role::Admin => {}
            _ => return Err(Error::Verify),
        }
        if let Some(leaf) = staged.update_path_leaf_node()
            && (device(leaf.credential())? != *sender
                || resolve(sender, leaf.signature_key().as_slice()) != Some(*account))
        {
            return Err(Error::Verify);
        }
        let mut admitted = None;
        let mut change = Change::default();
        let mut devices = BTreeSet::new();
        let mut remaining = self.leaves.clone();
        let mut evicted = Vec::new();
        for &(d, a) in self.leaves.values() {
            devices.insert(d);
            change.before.insert(a);
        }
        for q in staged.queued_proposals() {
            if q.sender() != msg.sender() {
                if class != Class::Members {
                    return Err(Error::Verify);
                }
                leaves::check(self, q.sender(), q.proposal(), &resolve)?;
                if let Proposal::Remove(r) = q.proposal() {
                    remaining.remove(&r.removed()).ok_or(Error::Verify)?;
                }
                continue;
            }
            match q.proposal() {
                Proposal::Add(add) if class == Class::Add => {
                    let leaf = add.key_package().leaf_node();
                    let d = device(leaf.credential())?;
                    if !devices.insert(d) || devices.len() > songbird_groups::roles::MAX_ENTRIES {
                        return Err(Error::Verify);
                    }
                    let owner =
                        resolve(&d, leaf.signature_key().as_slice()).ok_or(Error::Verify)?;
                    if let Some(h) = handles.first() {
                        bind_link_account(&mut admitted, owner)?;
                        self.check_link_add(h, &d, &owner)?;
                    }
                    change.gained.insert(owner);
                    change.after.insert(owner);
                }
                Proposal::Remove(remove) if class == Class::Members => {
                    let (d, owner) = remaining.remove(&remove.removed()).ok_or(Error::Verify)?;
                    evicted.push((d, owner));
                    change.lost.insert(owner);
                }
                Proposal::GroupContextExtensions(_) if class == Class::Members => {}
                _ => return Err(Error::Verify),
            }
        }
        change.after.extend(remaining.values().map(|(_, a)| *a));
        for (d, a) in evicted {
            expected.remove(
                self.group.group_id().as_slice(),
                &next,
                &d,
                &a,
                !change.after.contains(&a),
            );
        }
        if exclusions != expected {
            return Err(Error::Verify);
        }
        authorize(account, &self.roles, &next, &change).map_err(|_| Error::Verify)
    }
}

// A link use admits exactly one account. Check every leaf independently,
// including on clients that did not prepare the invitation.
fn bind_link_account(admitted: &mut Option<AccountId>, owner: AccountId) -> Result<()> {
    if *admitted.get_or_insert(owner) != owner {
        return Err(Error::Verify);
    }
    Ok(())
}

/// New groups use only client member proposals. No external delivery-service sender.
pub fn config(roles: &Roles) -> Result<openmls::prelude::MlsGroupCreateConfig> {
    config_with(roles, &Exclusions::default())
}
fn config_with(
    roles: &Roles,
    exclusions: &Exclusions,
) -> Result<openmls::prelude::MlsGroupCreateConfig> {
    use openmls::prelude::{
        CredentialType, Extension, ExtensionType, Extensions, MlsGroupCreateConfig,
        PURE_CIPHERTEXT_WIRE_FORMAT_POLICY, ProposalType, RequiredCapabilitiesExtension,
        UnknownExtension,
    };
    use songbird_groups::roles::ROLES_EXTENSION;
    let exts = Extensions::from_vec(vec![
        Extension::RequiredCapabilities(RequiredCapabilitiesExtension::new(
            &[ExtensionType::Unknown(ROLES_EXTENSION)],
            &[ProposalType::SelfRemove],
            &[CredentialType::Basic],
        )),
        Extension::Unknown(ROLES_EXTENSION, UnknownExtension(exclusions.encode(roles)?)),
    ])
    .map_err(|_| Error::Malformed)?;
    Ok(MlsGroupCreateConfig::builder()
        .use_ratchet_tree_extension(true)
        .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
        .ciphersuite(GROUP_CIPHERSUITE)
        .capabilities(super::client::caps())
        .with_group_context_extensions(exts)
        .build())
}
pub(crate) mod admin;
mod admission;
mod ask;
use admission::Offer;
pub mod bootstrap;
mod calls;
mod client;
mod community;
pub(crate) mod deferred;
pub mod gap;
mod keys;
mod review;
pub use review::KeyReview;
pub mod delivery;
pub mod directory;
pub mod enroll;
pub mod joins;
pub mod leaves;
pub mod transport;
pub mod wake;
#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    clippy::type_complexity,
    reason = "a synthetic server and phones"
)]
mod world;
