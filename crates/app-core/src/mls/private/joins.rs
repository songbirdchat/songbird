//! An invitation secret is distributed only inside the link or a sealed
//! session to an authorized inviter. Never send the link fragment to the log.
use super::{
    AccountId, DeviceSigner, Error, GROUP_CIPHERSUITE, Reader, Result, Roster, Zeroizing, device,
};
use crate::{
    crypto::{open, random, seal},
    mls::{DeviceProvider, FLAG_APPROVAL, links::derive},
};
use openmls::prelude::{
    KeyPackage, KeyPackageIn, ProtocolVersion,
    tls_codec::{Deserialize as _, Serialize as _},
};
use openmls_traits::{OpenMlsProvider as _, signatures::Signer as _};
use songbird_proto::group_link::GroupLink;
const DOMAIN: &[u8] = b"songbird private join v1\0";
const WEEK: u64 = 7 * 86400;

pub fn auth(link: &GroupLink) -> Result<Zeroizing<[u8; 32]>> {
    derive(&link.secret, b"pg1 request authorization")
}
/// The committed link key also binds whether human approval is required.
pub fn proof(link: &GroupLink, approval: bool) -> Result<[u8; 32]> {
    let seed = derive(
        &link.secret,
        &[b"pg1 proof".as_slice(), &link.handle, &[u8::from(approval)]].concat(),
    )?;
    DeviceSigner::from_seed(seed.as_ref())
        .map_err(|_| Error::Verify)?
        .public()
        .try_into()
        .map_err(|_| Error::Verify)
}
fn context(link: &GroupLink) -> Vec<u8> {
    [DOMAIN, &link.handle].concat()
}

pub fn seal_request(
    link: &GroupLink,
    account: [u8; 16],
    package: &KeyPackage,
    signer: &DeviceSigner,
    expires: u64,
) -> Result<Vec<u8>> {
    if signer.public() != package.leaf_node().signature_key().as_slice()
        || package.ciphersuite() != GROUP_CIPHERSUITE
    {
        return Err(Error::Verify);
    }
    let aad = context(link);
    let mut body = Zeroizing::new(aad.clone());
    body.extend(expires.to_be_bytes());
    body.extend(account);
    body.extend(
        package
            .tls_serialize_detached()
            .map_err(|_| Error::Malformed)?,
    );
    let signature = signer.sign(&body).map_err(|_| Error::Verify)?;
    body.extend(signature);
    let nonce = *random::<12>()?;
    let key = derive(&link.secret, b"pg1 sealed join request")?;
    let mut out = nonce.to_vec();
    out.extend(seal(&key, &nonce, &aad, &body)?);
    if out.len() > 16384 {
        return Err(Error::Malformed);
    }
    Ok(out)
}

/// The account is only a claim until its signed device list and MLS
/// signature binding are verified. No directory lookup occurs here.
pub(super) fn inspect(
    provider: &DeviceProvider,
    link: &GroupLink,
    wire: &[u8],
    now: u64,
) -> Result<([u8; 16], u64, KeyPackage)> {
    if !(100..=16384).contains(&wire.len()) {
        return Err(Error::Malformed);
    }
    let aad = context(link);
    let key = derive(&link.secret, b"pg1 sealed join request")?;
    let (nonce, cipher) = wire.split_first_chunk().ok_or(Error::Malformed)?;
    let plain = Zeroizing::new(open(&key, nonce, &aad, cipher)?);
    let (signed, sig) = plain.split_last_chunk::<64>().ok_or(Error::Malformed)?;
    let mut r = Reader::new(signed);
    if r.take(aad.len())? != aad {
        return Err(Error::Verify);
    }
    let expires = r.u64()?;
    if expires <= now || expires > now.saturating_add(WEEK) {
        return Err(Error::Verify);
    }
    let claimed = r.array()?;
    let kp = KeyPackageIn::tls_deserialize_exact(r.rest())
        .map_err(|_| Error::Malformed)?
        .validate(provider.crypto(), ProtocolVersion::Mls10)
        .map_err(|_| Error::Verify)?;
    let leaf = kp.leaf_node();
    device(leaf.credential())?;
    let key: [u8; 32] = leaf
        .signature_key()
        .as_slice()
        .try_into()
        .map_err(|_| Error::Verify)?;
    if claimed == [0; 16]
        || kp.ciphersuite() != GROUP_CIPHERSUITE
        || !songbird_keys::ed25519_verify(&key, signed, sig)
    {
        return Err(Error::Verify);
    }
    Ok((claimed, expires, kp))
}

impl Roster<'_> {
    /// Only auto-admit when both the committed link and group policy allow it.
    /// The registry separately requires an admin proof for approval links.
    #[allow(
        clippy::too_many_arguments,
        reason = "all checks bind one decrypted request"
    )]
    pub fn open_request(
        &self,
        provider: &DeviceProvider,
        link: &GroupLink,
        approval: bool,
        wire: &[u8],
        now: u64,
        approved: bool,
        resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
    ) -> Result<KeyPackage> {
        let (_, actor) = self
            .leaves
            .get(&self.group.own_leaf_index())
            .ok_or(Error::Verify)?;
        if self.roles.role(actor) < self.roles.policy.add
            || self.roles.links.get(&link.handle) != Some(&proof(link, approval)?)
            || (self.roles.policy.flags & FLAG_APPROVAL != 0 && !approval)
            || (approval && !approved)
            || !(100..=16384).contains(&wire.len())
        {
            return Err(Error::Verify);
        }
        let (claimed, _, kp) = inspect(provider, link, wire, now)?;
        let leaf = kp.leaf_node();
        let d = device(leaf.credential())?;
        let account = resolve(&d, leaf.signature_key().as_slice()).ok_or(Error::Verify)?;
        if *account.as_bytes() != claimed
            || self
                .exclusions
                .denies(self.group.group_id().as_slice(), &link.handle, &d, &account)
            || self.leaves.values().any(|(x, _)| *x == d)
            || self.leaves.len() >= songbird_groups::roles::MAX_ENTRIES
        {
            return Err(Error::Verify);
        }
        Ok(kp)
    }
}

/// A pending Add. Store its Welcome privately and release it through the
/// reserved mailbox only after this exact transition wins.
pub struct StagedJoin {
    pub account: AccountId,
    pub device: [u8; 16],
    pub request: [u8; 32],
    pub commit: Vec<u8>,
    pub welcome: Zeroizing<Vec<u8>>,
}
impl std::fmt::Debug for StagedJoin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StagedJoin(..)")
    }
}

/// Stage at most one account per sync, with its verified companion packages. Approval is an explicit selection of
/// one ciphertext, never blanket consent to a batch. Discard a losing trial.
#[allow(
    clippy::too_many_arguments,
    reason = "isolated caller supplies the MLS state, link, policy decision and directory"
)]
pub fn stage_next(
    group: &mut super::MlsGroup,
    provider: &DeviceProvider,
    signer: &DeviceSigner,
    link: &GroupLink,
    batch: &[&[u8]],
    now: u64,
    approved: Option<[u8; 32]>,
    companions: &[KeyPackage],
    resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
) -> Result<Option<StagedJoin>> {
    use songbird_proto::private_group::{Class, VERSION};
    if batch.len() > 256
        || group.pending_commit().is_some()
        || group.pending_proposals().next().is_some()
    {
        return Err(Error::Malformed);
    }
    let view = Roster::verify(group, &resolve)?;
    let approval = approved.is_some();
    if view.roles.links.get(&link.handle) != Some(&proof(link, approval)?) {
        return Ok(None);
    }
    for &wire in batch {
        if wire.len() > 16384 {
            continue;
        }
        let request = crate::crypto::sha256(&[wire]);
        if approved.is_some_and(|id| id != request) {
            continue;
        }
        let Ok(kp) = view.open_request(provider, link, approval, wire, now, approval, &resolve)
        else {
            continue;
        };
        let leaf = kp.leaf_node();
        let device = device(leaf.credential())?;
        let account = resolve(&device, leaf.signature_key().as_slice()).ok_or(Error::Verify)?;
        let mut packages = vec![kp];
        let mut seen: std::collections::BTreeSet<_> =
            view.leaves.values().map(|(d, _)| *d).collect();
        seen.insert(device);
        for other in companions {
            let leaf = other.leaf_node();
            let d = super::device(leaf.credential())?;
            if !seen.insert(d)
                || seen.len() > songbird_groups::roles::MAX_ENTRIES
                || resolve(&d, leaf.signature_key().as_slice()) != Some(account)
            {
                return Err(Error::Verify);
            }
            view.check_link_add(&link.handle, &d, &account)?;
            packages.push(other.clone());
        }
        let mut aad = vec![VERSION, Class::Add.code()];
        aad.extend(link.handle);
        group.set_aad(aad);
        let (commit, w, _) = group
            .add_members(provider, signer, &packages)
            .map_err(|_| Error::Verify)?;
        return Ok(Some(StagedJoin {
            account,
            device,
            request,
            commit: commit
                .tls_serialize_detached()
                .map_err(|_| Error::Malformed)?,
            welcome: Zeroizing::new(w.tls_serialize_detached().map_err(|_| Error::Malformed)?),
        }));
    }
    Ok(None)
}

/// Publish a new set of link proof keys as an encrypted role change.
/// Include retained links unchanged. Only omitted handles are revoked.
/// Register new handles after the commit wins. An empty set revokes all.
pub fn replace_links(
    group: &mut super::MlsGroup,
    provider: &DeviceProvider,
    signer: &DeviceSigner,
    links: &[(&GroupLink, bool)],
    resolve: impl Fn(&[u8; 16], &[u8]) -> Option<AccountId>,
) -> Result<Vec<u8>> {
    use songbird_proto::private_group::{Class, VERSION};
    let view = Roster::verify(group, resolve)?;
    let (_, actor) = view
        .leaves
        .get(&group.own_leaf_index())
        .ok_or(Error::Verify)?;
    if view.roles.role(actor) < super::Role::Admin
        || !view.roles.may_manage_links(actor)
        || links.len() > 16
        || group.pending_proposals().next().is_some()
    {
        return Err(Error::Verify);
    }
    let mut roles = view.roles;
    let previous = std::mem::take(&mut roles.links);
    for &(link, approval) in links {
        let key = proof(link, approval)?;
        if previous.get(&link.handle).is_some_and(|old| *old != key)
            || (roles.policy.flags & FLAG_APPROVAL != 0 && !approval)
            || roles.links.insert(link.handle, key).is_some()
        {
            return Err(Error::Verify);
        }
    }
    let mut exclusions = view.exclusions;
    exclusions.retain(&roles);
    let exts = super::config_with(&roles, &exclusions)?
        .group_context_extensions()
        .clone();
    let mut aad = vec![VERSION, Class::Members.code()];
    for h in previous.keys().filter(|h| !roles.links.contains_key(*h)) {
        aad.extend(h);
    }
    group.set_aad(aad);
    let (commit, _, _) = group
        .update_group_context_extensions(provider, exts, signer)
        .map_err(|_| Error::Verify)?;
    commit
        .tls_serialize_detached()
        .map_err(|_| Error::Malformed)
}
