//! The group client: Songbird groups over the delivery service (PROTOCOL §6).
//!
//! - **KeyPackages** (§4.5): this device's, built with its group signing key and the
//!   capabilities every Songbird leaf has (the suite, basic credentials, the roles extension,
//!   self-remove), its credential the 16-byte device ID; one last-resort package.
//! - **Creating** (§6.2): a group at epoch 0 whose context names the roles (§6.6, this account
//!   the owner) and the delivery service as external sender (§6.11), exactly; then a commit adding
//!   the members' devices. Every fetched KeyPackage is validated in full (RFC 9420 §10.1), and its
//!   credential must be a device the account's signed list names.
//! - **Sending** (§6.5): `account [16] ‖ padded Content` as an MLS `PrivateMessage`, one shared
//!   body, franked. MLS names the sending device; the account rides inside, and receivers accept it
//!   only if that device is in the account's verified list.
//! - **Receiving**: a Welcome joins (the tree from `POST /v1/groups/state`); a commit is
//!   validated by OpenMLS and merged; a `PrivateMessage` is decrypted and stored under its group.
//!
//! Group state is saved to the encrypted store after every change.

use std::collections::{BTreeSet, HashMap};

use openmls::prelude::tls_codec::Deserialize as _;
use openmls::prelude::*;
use prost::Message as _;
use songbird_content::schema::{
    Content, DataMessage, Text, content::Body, data_message, group_update, receipt_message,
};
use songbird_groups::roles::{Policy, ROLES_EXTENSION, Roles};
use songbird_groups::wire::Bundle;
use songbird_proto::envelope::Stamp;
use songbird_proto::frame::{SendHints, SendStatus};
use songbird_types::AccountId;
use zeroize::Zeroizing;

use super::crypto::GROUP_CIPHERSUITE;
use crate::crypto::random;
use crate::messenger::{Messenger, Net, Received, Sealed, data_row, hex, now_ms};
use crate::store::{SentAs, Status};
use crate::{Error, Result};

/// The MLS exporter label of a group's access key.
const GROUP_ACCESS_LABEL: &str = "songbird group access v1";

/// A group's access key at the epoch it is moving to (a pending commit's) or else at its
/// current one: 16 bytes from MLS's exporter, with the group ID as context. Only that
/// epoch's members can derive it; the server keeps its SHA-256 and a sealed group send
/// presents the key.
pub(crate) fn group_access_key<C: OpenMlsCrypto>(
    group: &MlsGroup,
    crypto: &C,
) -> Result<Zeroizing<[u8; 16]>> {
    let context = group.group_id().as_slice().to_vec();
    let exported = Zeroizing::new(
        match group.pending_commit() {
            Some(staged) => staged.export_secret(crypto, GROUP_ACCESS_LABEL, &context, 16),
            None => group.export_secret(crypto, GROUP_ACCESS_LABEL, &context, 16),
        }
        .map_err(|_| Error::Malformed)?,
    );
    let mut key = Zeroizing::new([0u8; 16]);
    key.copy_from_slice(exported.get(..16).ok_or(Error::Malformed)?);
    Ok(key)
}

/// Whether `group` is a channel (its policy's flag, §6.10).
pub(crate) fn is_channel(group: &MlsGroup) -> bool {
    songbird_groups::ds::roles_in(group.extensions())
        .is_ok_and(|r| r.policy.flags & songbird_groups::roles::FLAG_CHANNEL != 0)
}

/// What a group request body ends with (version 2): SHA-256 of the access key of the
/// epoch the request makes.
pub(crate) fn group_access_hash<C: OpenMlsCrypto>(
    group: &MlsGroup,
    crypto: &C,
) -> Result<[u8; 32]> {
    let key = group_access_key(group, crypto)?;
    let d = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, key.as_ref());
    d.as_ref().try_into().map_err(|_| Error::Malformed)
}

/// KeyPackages kept on the server (single use).
pub const KEY_PACKAGES: usize = 20;

pub(crate) fn caps() -> Capabilities {
    Capabilities::new(
        None,
        Some(&[GROUP_CIPHERSUITE]),
        Some(&[
            ExtensionType::Unknown(ROLES_EXTENSION),
            ExtensionType::LastResort,
            #[cfg(feature = "private-groups")]
            ExtensionType::Unknown(super::private::directory::BINDING),
        ]),
        Some(&[ProposalType::SelfRemove]),
        Some(&[CredentialType::Basic]),
    )
}

/// The roles once `left` leave and `staying` remain: the leavers' entries go (an account with a
/// device still in the group keeps its own), and when no owner remains, the remaining account
/// with the highest role becomes the owner (the lowest ID among equals, so every member that
/// commits the leaving names the same one).
fn roles_after_leaving(old: &Roles, left: &[[u8; 16]], staying: &BTreeSet<AccountId>) -> Roles {
    use songbird_groups::roles::Role;
    let mut new = old.clone();
    for a in left {
        let a = AccountId::from_bytes(*a);
        if !staying.contains(&a) {
            new.explicit.remove(&a);
        }
    }
    let owners = staying
        .iter()
        .filter(|a| new.role(a) == Role::Owner)
        .count();
    if owners == 0
        && let Some(rank) = staying.iter().map(|a| old.role(a)).max()
        && let Some(heir) = staying.iter().find(|a| old.role(a) == rank)
    {
        new.explicit.insert(*heir, Role::Owner);
    }
    new
}

pub(crate) fn context_extensions(roles: &Roles, ds: &[u8; 32]) -> Result<Extensions<GroupContext>> {
    Extensions::from_vec(vec![
        Extension::RequiredCapabilities(RequiredCapabilitiesExtension::new(
            &[ExtensionType::Unknown(ROLES_EXTENSION)],
            &[ProposalType::SelfRemove],
            &[CredentialType::Basic],
        )),
        Extension::Unknown(ROLES_EXTENSION, UnknownExtension(roles.encode())),
        Extension::ExternalSenders(songbird_groups::ds::ds_external_senders(ds)),
    ])
    .map_err(|_| Error::Malformed)
}

pub(crate) fn join_config() -> MlsGroupJoinConfig {
    MlsGroupJoinConfig::builder()
        .wire_format_policy(PURE_PLAINTEXT_WIRE_FORMAT_POLICY)
        .max_past_epochs(1)
        .build()
}

pub(crate) fn tls<T: tls_codec::Serialize>(v: &T) -> Result<Vec<u8>> {
    v.tls_serialize_detached().map_err(|_| Error::Malformed)
}

impl<N: Net> Messenger<N> {
    fn credential(&self) -> CredentialWithKey {
        CredentialWithKey {
            credential: BasicCredential::new(self.local.device.to_vec()).into(),
            signature_key: self.mls_signer.public().into(),
        }
    }

    pub(crate) fn save_mls(&self) -> Result<()> {
        self.store.put_secret("mls_state", &self.mls.snapshot()?)
    }

    pub(super) fn key_package(&self, last_resort: bool) -> Result<Vec<u8>> {
        let mut b = KeyPackage::builder().leaf_node_capabilities(caps());
        #[cfg(feature = "private-groups")]
        {
            b = b.key_package_extensions(super::private::directory::extensions(
                &self.local,
                &self.mls_signer,
            )?);
        }
        if last_resort {
            b = b.mark_as_last_resort();
        }
        let kp = b
            .build(
                GROUP_CIPHERSUITE,
                &self.mls,
                &self.mls_signer,
                self.credential(),
            )
            .map_err(|_| Error::Malformed)?;
        tls(kp.key_package())
    }

    /// Publishes KeyPackages (`PUT /v1/keypackages`): up to [`KEY_PACKAGES`] single use and,
    /// with `last_resort`, the last-resort one.
    pub async fn publish_key_packages(&mut self, single: usize, last_resort: bool) -> Result<()> {
        let mut kps = Vec::new();
        for _ in 0..single.min(KEY_PACKAGES) {
            kps.push(self.key_package(false)?);
        }
        if last_resort {
            kps.push(self.key_package(true)?);
        }
        if kps.is_empty() {
            return Ok(());
        }
        let mut body = vec![1, u8::try_from(kps.len()).map_err(|_| Error::Malformed)?];
        for k in &kps {
            body.extend_from_slice(
                &u16::try_from(k.len())
                    .map_err(|_| Error::Malformed)?
                    .to_be_bytes(),
            );
            body.extend_from_slice(k);
        }
        // The private halves are saved before the server can hand out the public ones.
        self.save_mls()?;
        let (status, _) = self.net.api("PUT", "/v1/keypackages", body).await?;
        if status == 204 {
            Ok(())
        } else {
            Err(Error::Server(status))
        }
    }

    /// The delivery service's external-sender key (`POST /v1/groups/ds`), pinned on first use.
    pub(crate) async fn ds_key(&mut self) -> Result<[u8; 32]> {
        if let Some(k) = self.store.secret("ds_key")?
            && let Ok(k) = <[u8; 32]>::try_from(k.as_slice())
        {
            return Ok(k);
        }
        let (status, body) = self.net.api("POST", "/v1/groups/ds", vec![1]).await?;
        if status != 200 {
            return Err(Error::Server(status));
        }
        let k: [u8; 32] = body.as_slice().try_into().map_err(|_| Error::Malformed)?;
        if !songbird_keys::ed25519_public_key_ok(&k) {
            return Err(Error::Verify);
        }
        self.store.put_secret("ds_key", &k)?;
        Ok(k)
    }

    /// Every device of `account` as a validated KeyPackage, each device on its signed list.
    pub(super) async fn key_packages_of(&mut self, account: &[u8; 16]) -> Result<Vec<KeyPackage>> {
        let listed = self.devices_of(account, false).await?;
        let body = serde_json::json!({ "account": hex(account) })
            .to_string()
            .into_bytes();
        let (status, answer) = self.net.api("POST", "/v1/keypackages/fetch", body).await?;
        if status != 200 {
            return Err(Error::Server(status));
        }
        let mut r = crate::crypto::Reader::new(&answer);
        if r.u8()? != 1 {
            return Err(Error::Malformed);
        }
        let n = r.u8()?;
        let mut out = Vec::new();
        for _ in 0..n {
            let device: [u8; 16] = r.array()?;
            let _flags = r.u8()?;
            let len = usize::from(r.u16()?);
            let kp_in =
                KeyPackageIn::tls_deserialize_exact(r.take(len)?).map_err(|_| Error::Malformed)?;
            let kp = kp_in
                .validate(self.mls.crypto(), ProtocolVersion::Mls10)
                .map_err(|_| Error::Verify)?;
            let cred = kp.leaf_node().credential().serialized_content();
            if cred != device.as_slice() || !listed.iter().any(|(d, _)| *d == device) {
                return Err(Error::Verify);
            }
            out.push(kp);
        }
        r.finish()?;
        Ok(out)
    }

    /// Creates a group with `members` (other accounts), titled `title`. Answers the group ID.
    pub async fn create_group(&mut self, title: &str, members: &[[u8; 16]]) -> Result<[u8; 16]> {
        let gid = *random::<16>()?;
        self.create_group_with_id(gid, title, members).await
    }

    /// [`Self::create_group`] with an ID the caller drew (16 random bytes), so a UI can name the
    /// chat before the server answers.
    pub async fn create_group_with_id(
        &mut self,
        gid: [u8; 16],
        title: &str,
        members: &[[u8; 16]],
    ) -> Result<[u8; 16]> {
        self.create_with_policy(gid, title, members, Policy::GROUP)
            .await
    }

    /// Creates a private channel (§6.10): admins post; subscribers join read-only by link.
    pub async fn create_channel(&mut self, gid: [u8; 16], title: &str) -> Result<[u8; 16]> {
        #[cfg(feature = "private-groups")]
        if N::PRIVATE_GROUPS_ONLY {
            self.create_private_with(gid, title, &[], Policy::CHANNEL)
                .await?;
            return Ok(gid);
        }
        self.create_with_policy(gid, title, &[], Policy::CHANNEL)
            .await
    }

    /// Creates a community (§6.9) around its announcement group, whose ID is the community's
    ///: only admins post there; its members are the community's members.
    pub async fn create_community(
        &mut self,
        cid: [u8; 16],
        title: &str,
        members: &[[u8; 16]],
    ) -> Result<[u8; 16]> {
        #[cfg(feature = "private-groups")]
        if N::PRIVATE_GROUPS_ONLY {
            self.create_private_with(cid, title, members, super::private::enroll::ANNOUNCEMENT)
                .await?;
            return Ok(cid);
        }
        let policy = Policy {
            send: songbird_groups::roles::Role::Admin,
            ..Policy::GROUP
        };
        self.create_with_policy(cid, title, members, policy).await?;
        let mut body = vec![1];
        body.extend_from_slice(&cid);
        body.extend_from_slice(&cid);
        let (status, _) = self.net.api("POST", "/v1/communities", body).await?;
        if status == 204 || status == 200 {
            Ok(cid)
        } else {
            Err(Error::Server(status))
        }
    }

    /// Puts a group this device's account admins into a community it admins.
    pub async fn community_add_group(&mut self, cid: &[u8; 16], gid: &[u8; 16]) -> Result<()> {
        #[cfg(feature = "private-groups")]
        if N::PRIVATE_GROUPS_ONLY {
            return self.associate_private(*cid, *gid).await;
        }
        let mut body = vec![1];
        body.extend_from_slice(cid);
        body.extend_from_slice(gid);
        let (status, _) = self
            .net
            .api("POST", "/v1/communities/groups/add", body)
            .await?;
        if status == 204 || status == 200 {
            Ok(())
        } else {
            Err(Error::Server(status))
        }
    }

    /// A community's groups, or `None` when `cid` is not a community this device can read.
    pub async fn community_groups(&mut self, cid: &[u8; 16]) -> Result<Option<Vec<[u8; 16]>>> {
        #[cfg(feature = "private-groups")]
        if N::PRIVATE_GROUPS_ONLY {
            return self.associated_private(*cid);
        }
        let mut body = vec![1];
        body.extend_from_slice(cid);
        let (status, answer) = self.net.api("POST", "/v1/communities/state", body).await?;
        if status == 404 {
            return Ok(None);
        }
        if status != 200 {
            return Err(Error::Server(status));
        }
        let mut r = crate::crypto::Reader::new(&answer);
        let _announcement: [u8; 16] = r.array()?;
        let _meta_v = r.u64()?;
        let _meta = r.bytes32(16 << 10)?;
        let n = r.u16()?;
        let mut out = Vec::with_capacity(usize::from(n));
        for _ in 0..n {
            out.push(r.array()?);
        }
        r.finish()?;
        Ok(Some(out))
    }

    /// What kind of group this is, from its roles: (a channel, an announcement group — only
    /// admins send — and this account's role).
    pub fn group_kind(&self, gid: &[u8; 16]) -> Result<(bool, bool, songbird_groups::roles::Role)> {
        let roles = self.group_roles(gid)?;
        let channel = roles.policy.flags & songbird_groups::roles::FLAG_CHANNEL != 0;
        let announcement = !channel && roles.policy.send >= songbird_groups::roles::Role::Admin;
        Ok((
            channel,
            announcement,
            roles.role(&AccountId::from_bytes(self.local.account)),
        ))
    }

    async fn create_with_policy(
        &mut self,
        gid: [u8; 16],
        title: &str,
        members: &[[u8; 16]],
        policy: Policy,
    ) -> Result<[u8; 16]> {
        if N::PRIVATE_GROUPS_ONLY {
            return Err(Error::Verify);
        }
        let ds = self.ds_key().await?;
        let roles = Roles::new(AccountId::from_bytes(self.local.account), policy);
        let cfg = MlsGroupCreateConfig::builder()
            .wire_format_policy(PURE_PLAINTEXT_WIRE_FORMAT_POLICY)
            .ciphersuite(GROUP_CIPHERSUITE)
            .max_past_epochs(1)
            .capabilities(caps())
            .with_group_context_extensions(context_extensions(&roles, &ds)?)
            .build();
        let group = MlsGroup::new_with_group_id(
            &self.mls,
            &self.mls_signer,
            &cfg,
            GroupId::from_slice(&gid),
            self.credential(),
        )
        .map_err(|_| Error::Malformed)?;
        let info = tls(&group
            .export_group_info(self.mls.crypto(), &self.mls_signer, false)
            .map_err(|_| Error::Malformed)?)?;
        let tree = tls(&group.export_ratchet_tree())?;
        let mut body = vec![2];
        body.extend_from_slice(&gid);
        crate::crypto::put_bytes32(&mut body, &info)?;
        crate::crypto::put_bytes32(&mut body, &tree)?;
        body.extend_from_slice(&group_access_hash(&group, self.mls.crypto())?);
        self.save_mls()?;
        let (status, _) = self.net.api("POST", "/v1/groups", body).await?;
        if status != 204 && status != 200 {
            return Err(Error::Server(status));
        }
        self.store.ensure_group_chat(&gid)?;
        self.store
            .put_secret(&format!("group_title.{}", hex(&gid)), title.as_bytes())?;
        // The change log's key: made here, handed to everyone added.
        self.store
            .put_secret(&format!("group_log_key.{}", hex(&gid)), &*random::<32>()?)?;
        if !members.is_empty() {
            // The "created" update below carries the key; no separate announcement.
            self.creating = true;
            let added = self.add_members(&gid, members).await;
            self.creating = false;
            added?;
        }
        // The title (and that the group exists) as a group update everyone reads.
        let update = songbird_content::schema::GroupUpdate {
            kind: group_update::Kind::Created.into(),
            actor: self.local.account.to_vec(),
            subjects: members.iter().map(|m| m.to_vec()).collect(),
            value: title.into(),
            // The change log's key, for everyone added.
            log_key: self.log_key(&gid)?.map(|k| k.to_vec()).unwrap_or_default(),
        };
        let data = DataMessage {
            group_id: gid.to_vec(),
            kind: Some(data_message::Kind::GroupUpdate(update)),
            ..Default::default()
        };
        self.send_group_data(&gid, data, title).await?;
        Ok(gid)
    }

    /// Adds every device of `accounts` (a commit; the server fans out the Welcome).
    pub async fn add_members(&mut self, gid: &[u8; 16], accounts: &[[u8; 16]]) -> Result<()> {
        #[cfg(feature = "private-groups")]
        if self.has_private_group(*gid)? {
            return self
                .change_private(*gid, super::private::admin::Change::Add(accounts))
                .await;
        }
        let mut kps = Vec::new();
        for a in accounts {
            kps.extend(self.key_packages_of(a).await?);
        }
        let line = LogLine::new(group_update::Kind::MembersAdded, accounts);
        self.commit(gid, kps, Vec::new(), Some(line)).await?;
        // Those added get the change log's key (inside the group, after the commit).
        if !self.creating && !accounts.is_empty() {
            self.announce_log_key(gid, group_update::Kind::MembersAdded, accounts)
                .await?;
        }
        Ok(())
    }

    /// Removes every device of `accounts` from a group (an admin who outranks them; the server
    /// checks the roles rule, §6.6).
    pub async fn remove_members(&mut self, gid: &[u8; 16], accounts: &[[u8; 16]]) -> Result<()> {
        #[cfg(feature = "private-groups")]
        if self.has_private_group(*gid)? {
            return self
                .change_private(*gid, super::private::admin::Change::Remove(accounts))
                .await;
        }
        let mut devices = Vec::new();
        for a in accounts {
            devices.extend(self.devices_of(a, false).await?.into_iter().map(|(d, _)| d));
        }
        let group = self.load_group(gid)?;
        let leaves: Vec<LeafNodeIndex> = group
            .members()
            .filter(|m| {
                devices
                    .iter()
                    .any(|d| d.as_slice() == m.credential.serialized_content())
            })
            .map(|m| m.index)
            .collect();
        if leaves.is_empty() {
            return Ok(());
        }
        let line = LogLine::new(group_update::Kind::MembersRemoved, accounts);
        self.commit(gid, Vec::new(), leaves, Some(line)).await
    }

    /// Commits every group's queued proposals: a member's leave whose commit failed when it
    /// arrived (the server's commit budget answered 429, or there was no connection) is kept in
    /// the group's state, and goes now. Stops at the first network failure.
    pub async fn commit_pending_all(&mut self) -> Result<()> {
        let groups: Vec<[u8; 16]> = self
            .store
            .chats()?
            .into_iter()
            .filter(|c| c.group)
            .map(|c| c.id)
            .collect();
        for gid in groups {
            #[cfg(feature = "private-groups")]
            if self.has_private_group(gid)? {
                continue;
            }
            if !self.is_group(&gid) {
                continue;
            }
            if let Err(Error::Network) = self.commit_pending(&gid).await {
                return Err(Error::Network);
            }
        }
        Ok(())
    }

    /// Commits proposals others queued (a member leaving): no role is needed (§6.7).
    pub async fn commit_pending(&mut self, gid: &[u8; 16]) -> Result<()> {
        let group = self.load_group(gid)?;
        if group.pending_proposals().next().is_none() {
            return Ok(());
        }
        // Who leaves: the senders of the queued `SelfRemove`s.
        let leaves: HashMap<u32, [u8; 16]> = group
            .members()
            .filter_map(|m| {
                Some((
                    m.index.u32(),
                    <[u8; 16]>::try_from(m.credential.serialized_content()).ok()?,
                ))
            })
            .collect();
        let leaving: BTreeSet<[u8; 16]> = group
            .pending_proposals()
            .filter_map(|q| match (q.proposal(), q.sender()) {
                (Proposal::SelfRemove, Sender::Member(i)) => leaves.get(&i.u32()).copied(),
                _ => None,
            })
            .collect();
        let devices: BTreeSet<[u8; 16]> = leaves.values().copied().collect();
        let owner_of = self
            .member_accounts(gid, &devices)
            .await
            .unwrap_or_default();
        let accounts: Vec<[u8; 16]> = leaving
            .iter()
            .filter_map(|d| owner_of.get(d).copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let staying: BTreeSet<AccountId> = owner_of
            .iter()
            .filter(|(d, _)| !leaving.contains(*d))
            .map(|(_, a)| AccountId::from_bytes(*a))
            .collect();
        let line = LogLine::new(group_update::Kind::MemberLeft, &accounts);
        let old =
            songbird_groups::ds::roles_in(group.extensions()).map_err(|_| Error::Malformed)?;
        let new = roles_after_leaving(&old, &accounts, &staying);
        if new == old {
            return self.commit(gid, Vec::new(), Vec::new(), Some(line)).await;
        }
        // The roles rule (§6.6) refuses a commit whose roles still name someone who left, and
        // one that leaves the group without an owner: the committer drops the entry and, when
        // the last owner left, names the heir.
        let ds = self
            .store
            .secret("ds_key")?
            .and_then(|k| <[u8; 32]>::try_from(k.as_slice()).ok())
            .ok_or(Error::NoSession)?;
        let exts = context_extensions(&new, &ds)?;
        self.commit_with(gid, Vec::new(), Vec::new(), Some(exts), Some(line))
            .await
    }

    pub(crate) fn load_group(&self, gid: &[u8; 16]) -> Result<MlsGroup> {
        MlsGroup::load(self.mls.storage(), &GroupId::from_slice(gid))
            .map_err(|_| Error::Storage)?
            .ok_or(Error::NoSession)
    }

    /// One commit with adds and removals (and any queued proposals), sent and merged on 200.
    pub(crate) async fn commit(
        &mut self,
        gid: &[u8; 16],
        adds: Vec<KeyPackage>,
        removes: Vec<LeafNodeIndex>,
        line: Option<LogLine>,
    ) -> Result<()> {
        self.commit_with(gid, adds, removes, None, line).await
    }

    /// [`Self::commit`], also changing the group's context extensions (roles, link keys).
    pub(crate) async fn commit_with(
        &mut self,
        gid: &[u8; 16],
        adds: Vec<KeyPackage>,
        removes: Vec<LeafNodeIndex>,
        exts: Option<Extensions<GroupContext>>,
        line: Option<LogLine>,
    ) -> Result<()> {
        let mut group = self.load_group(gid)?;
        let from_epoch = group.epoch().as_u64();
        let builder = group
            .commit_builder()
            .propose_adds(adds)
            .propose_removals(removes);
        let builder = match exts {
            Some(e) => builder
                .propose_group_context_extensions(e)
                .map_err(|_| Error::Malformed)?,
            None => builder,
        };
        let (commit, welcome, info) = builder
            .load_psks(self.mls.storage())
            .map_err(|_| Error::Malformed)?
            .create_group_info(true)
            .build(self.mls.rand(), self.mls.crypto(), &self.mls_signer, |_| {
                true
            })
            .map_err(|_| Error::Malformed)?
            .stage_commit(&self.mls)
            .map_err(|_| Error::Malformed)?
            .into_messages();
        let commit = tls(&commit)?;
        let welcome = welcome.map(|w| tls(&w)).transpose()?;
        let info = tls(&info.ok_or(Error::Malformed)?)?;
        // The change log's entry for this commit, when this device holds the key.
        let log = match line {
            Some(line) => self.log_entry(gid, from_epoch, &line)?,
            None => None,
        };
        let bundle = Bundle {
            commit: &commit,
            welcome: welcome.as_deref(),
            group_info: &info,
            log: log.as_deref(),
        }
        .encode();
        let mut body = vec![2];
        body.extend_from_slice(gid);
        body.extend_from_slice(&bundle);
        body.extend_from_slice(&group_access_hash(&group, self.mls.crypto())?);
        self.save_mls()?;
        let (status, _) = self.net.api("POST", "/v1/groups/commit", body).await?;
        if status == 200 {
            group
                .merge_pending_commit(&self.mls)
                .map_err(|_| Error::Storage)?;
            self.save_mls()
        } else {
            let _ = group.clear_pending_commit(self.mls.storage());
            self.save_mls()?;
            Err(Error::Server(status))
        }
    }

    /// Leaves a group: proposes this device's own removal (`SelfRemove`,
    /// `POST /v1/groups/propose`); the next member to commit removes it (§6.7). The group is
    /// forgotten here at once.
    pub async fn leave_group(&mut self, gid: &[u8; 16]) -> Result<()> {
        #[cfg(feature = "private-groups")]
        if self.has_private_group(*gid)? {
            return self.private_depart(*gid).await;
        }
        let mut group = self.load_group(gid)?;
        let msg = group
            .leave_group_via_self_remove(&self.mls, &self.mls_signer)
            .map_err(|_| Error::Malformed)?;
        let mut body = vec![1];
        body.extend_from_slice(gid);
        body.extend_from_slice(&tls(&msg)?);
        let (status, _) = self.net.api("POST", "/v1/groups/propose", body).await?;
        if status != 204 && status != 200 {
            return Err(Error::Server(status));
        }
        let _ = group.delete(self.mls.storage());
        self.save_mls()
    }

    /// Sends files to a group: each encrypted and uploaded once for every other device in it.
    pub async fn send_group_files(
        &mut self,
        gid: &[u8; 16],
        files: Vec<(Vec<u8>, crate::attachments::FileMeta)>,
        text: &str,
    ) -> Result<[u8; 16]> {
        self.send_group_files_in(gid, files, text, None).await
    }

    /// [`Self::send_group_files`], as one item of an album: written first, then
    /// uploaded and sent with its id, waiting for a connection if there is none
    /// (`Messenger::send_files_with`).
    pub async fn send_group_files_in(
        &mut self,
        gid: &[u8; 16],
        files: Vec<(Vec<u8>, crate::attachments::FileMeta)>,
        text: &str,
        album: Option<crate::attachments::AlbumRef>,
    ) -> Result<[u8; 16]> {
        self.send_files_with(gid, true, self.store.timer(gid)?, files, text, album)
            .await
    }

    /// [`Self::send_group_files_in`]'s first half, with no network: see
    /// `Messenger::store_files_with`.
    pub fn prepare_group_files_in(
        &mut self,
        gid: &[u8; 16],
        files: Vec<(Vec<u8>, crate::attachments::FileMeta)>,
        text: &str,
        album: Option<crate::attachments::AlbumRef>,
    ) -> Result<[u8; 16]> {
        self.store_files_with(gid, true, self.store.timer(gid)?, files, text, album)
    }

    /// The accounts' devices in a group, as this device sees them.
    pub fn group_devices(&self, gid: &[u8; 16]) -> Result<Vec<[u8; 16]>> {
        #[cfg(feature = "private-groups")]
        if self.has_private_group(*gid)? {
            return Ok(self.private_members(*gid)?.1.into_keys().collect());
        }
        let group = MlsGroup::load(self.mls.storage(), &GroupId::from_slice(gid))
            .map_err(|_| Error::Storage)?
            .ok_or(Error::NoSession)?;
        Ok(group
            .members()
            .filter_map(|m| <[u8; 16]>::try_from(m.credential.serialized_content()).ok())
            .collect())
    }

    /// The title this device knows for a group.
    pub fn group_title(&self, gid: &[u8; 16]) -> Result<String> {
        Ok(self
            .store
            .secret(&format!("group_title.{}", hex(gid)))?
            .map(|t| String::from_utf8_lossy(&t).into_owned())
            .unwrap_or_default())
    }

    /// The description this device knows for a group (empty: none).
    pub fn group_about(&self, gid: &[u8; 16]) -> Result<String> {
        Ok(self
            .store
            .secret(&format!("group_about.{}", hex(gid)))?
            .map(|t| String::from_utf8_lossy(&t).into_owned())
            .unwrap_or_default())
    }

    /// Sends a text to a group.
    pub async fn send_group_text(&mut self, gid: &[u8; 16], text: &str) -> Result<[u8; 16]> {
        let message = songbird_content::schema::Message {
            text: Some(Text {
                body: text.into(),
                spans: Vec::new(),
            }),
            ..Default::default()
        };
        let data = DataMessage {
            group_id: gid.to_vec(),
            kind: Some(data_message::Kind::Message(message)),
            ..Default::default()
        };
        self.send_group_data(gid, data, text).await
    }

    pub(crate) async fn send_group_data(
        &mut self,
        gid: &[u8; 16],
        mut data: DataMessage,
        preview: &str,
    ) -> Result<[u8; 16]> {
        if matches!(data.kind, Some(data_message::Kind::Message(_))) {
            data.expire_timer_s = self.store.timer(gid)?;
        }
        let id = *random::<16>()?;
        let content = Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: id.to_vec(),
            sent_at_ms: now_ms(),
            body: Some(Body::Data(data)),
        };
        self.send_group_content(gid, content, preview).await
    }

    /// This account's profile key, for a message to group `gid`: groups share their members'
    /// profile keys (PROTOCOL §5.10), as Signal's group messages carry the sender's, so members
    /// who never wrote one-to-one see each other's names. Left out while the group holds an
    /// account this one blocked, or a device this one can't name yet (the account cache is
    /// warmed on join and on send): a block rotates the key so the blocked account reads
    /// nothing new, and a group message must not hand it back.
    fn group_profile_key(&self, gid: &[u8; 16]) -> Option<[u8; 32]> {
        let devices = self.group_devices(gid).ok()?;
        let accounts = self.account_cache(gid).ok()?;
        for d in devices.iter().filter(|d| **d != self.local.device) {
            let a = accounts.get(d)?;
            if *a != self.local.account && self.store.is_blocked(a).ok()? {
                return None;
            }
        }
        self.profile_key().ok().map(|k| *k)
    }

    /// `content` sealed for the group's current epoch: the MLS message, its franking
    /// commitment, and the epoch.
    fn seal_group(
        &mut self,
        gid: &[u8; 16],
        content: &Content,
    ) -> Result<(Vec<u8>, Option<[u8; 32]>, u64)> {
        let franking = *random::<32>()?;
        let profile_key = self.group_profile_key(gid);
        let (padded, commitment) =
            songbird_content::seal_with_profile_key(content, Some(franking), profile_key)
                .map_err(|_| Error::Malformed)?;
        let mut payload = Zeroizing::new(Vec::with_capacity(16 + padded.len()));
        payload.extend_from_slice(&self.local.account);
        payload.extend_from_slice(&padded);
        let mut group = MlsGroup::load(self.mls.storage(), &GroupId::from_slice(gid))
            .map_err(|_| Error::Storage)?
            .ok_or(Error::NoSession)?;
        let epoch = group.epoch().as_u64();
        let msg = group
            .create_message(&self.mls, &self.mls_signer, &payload)
            .map_err(|_| Error::Malformed)?;
        self.save_mls()?;
        Ok((tls(&msg)?, commitment, epoch))
    }

    /// Sends `content` to a group with its own message id: one MLS message, sealed for the
    /// group's current epoch, kept in the group outbox until the server takes it. With
    /// no connection it waits as Sending and goes on the next [`Self::flush_outbox`] with the same
    /// id and idempotency key, so a message the server did take (its answer lost) is never sent
    /// twice; only a later epoch seals it again, and then members drop the repeat by its id.
    pub(crate) async fn send_group_content(
        &mut self,
        gid: &[u8; 16],
        content: Content,
        preview: &str,
    ) -> Result<[u8; 16]> {
        #[cfg(feature = "private-groups")]
        if self.has_private_group(*gid)? {
            return self.send_private_post(*gid, &content, preview).await;
        } else if self.known_group_chat(*gid)? || self.private_left(*gid)? {
            return Err(Error::NoSession);
        }
        let id: [u8; 16] = content
            .message_id
            .as_slice()
            .try_into()
            .map_err(|_| Error::Malformed)?;
        // Who is in the group, named (best effort): whether the profile key may go with it.
        let devices: BTreeSet<[u8; 16]> = self.group_devices(gid)?.into_iter().collect();
        let _ = self.member_accounts(gid, &devices).await;
        let (body, commitment, epoch) = self.seal_group(gid, &content)?;
        if matches!(
            &content.body,
            Some(Body::Data(DataMessage {
                kind: Some(data_message::Kind::Message(_)),
                ..
            }))
        ) {
            let mut row = data_row(
                &content,
                content_data(&content)?,
                *gid,
                self.local.account,
                Status::Sending,
            )?;
            row.text = preview.into();
            self.store.insert_message(&row, false)?;
            // Who it went to: its ticks wait for them, not for anyone who joins later.
            if let Some(accounts) = self.group_accounts(gid)? {
                self.store
                    .set_audience(&self.local.account, &id, &accounts)?;
            }
        }
        let entry = crate::store::GroupOutboxEntry {
            message: id,
            gid: *gid,
            idem: *random::<16>()?,
            epoch,
            body,
            commitment: commitment.map(|c| c.to_vec()).unwrap_or_default(),
            content: content.encode_to_vec(),
        };
        self.store.group_outbox_put(&entry, now_ms())?;
        match self.deliver_group(&entry).await {
            Ok(()) => Ok(id),
            // Offline: it waits in the group outbox (Sending) and goes on the next flush.
            Err(Error::Network) => {
                log::info!("a group message waits in the outbox: the network failed");
                self.left_waiting(crate::messenger::NETWORK_RETRY_MS);
                Ok(id)
            }
            Err(e) => Err(e),
        }
    }

    /// Sends a waiting group message: as sealed while the group is in that epoch, else
    /// sealed again for the current one (same message id, a new idempotency key). The server's
    /// answer ends its wait: taken, it is Sent; refused, Failed. A network failure leaves it
    /// waiting.
    async fn deliver_group(&mut self, entry: &crate::store::GroupOutboxEntry) -> Result<()> {
        let me = self.local.account;
        let group = match self.load_group(&entry.gid) {
            Ok(g) => g,
            // No longer in the group: it can't be sent.
            Err(Error::NoSession) => {
                self.store.group_outbox_done(&entry.message)?;
                self.store.advance(&me, &entry.message, Status::Failed)?;
                return Err(Error::NoSession);
            }
            Err(e) => return Err(e),
        };
        let mut entry = entry.clone();
        if group.epoch().as_u64() != entry.epoch {
            let content =
                Content::decode(entry.content.as_slice()).map_err(|_| Error::Malformed)?;
            let (body, commitment, epoch) = self.seal_group(&entry.gid, &content)?;
            entry.body = body;
            entry.commitment = commitment.map(|c| c.to_vec()).unwrap_or_default();
            entry.epoch = epoch;
            entry.idem = *random::<16>()?;
            self.store.group_outbox_put(&entry, now_ms())?;
        }
        let hints = SendHints {
            group: Some(entry.gid),
            commitment: entry.commitment.as_slice().try_into().ok(),
            ..SendHints::default()
        };
        let (status, how) = match self
            .submit_group(&group, entry.idem, hints, entry.body.clone())
            .await
        {
            Ok(sent) => sent,
            // Only sealed sends are allowed, and this one couldn't go sealed.
            Err(Error::NotSealed(why)) => {
                log::info!("a group message wasn't sent: it couldn't go sealed ({why:?})");
                self.store.group_outbox_done(&entry.message)?;
                self.store.set_sent_as(&me, &entry.message, why)?;
                self.store.advance(&me, &entry.message, Status::Failed)?;
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        self.store.group_outbox_done(&entry.message)?;
        self.after_group_send(&entry.gid, how).await;
        if status == SendStatus::Accepted {
            self.store.set_sent_as(&me, &entry.message, how)?;
            self.store.advance(&me, &entry.message, Status::Sent)?;
            Ok(())
        } else {
            self.store.advance(&me, &entry.message, Status::Failed)?;
            Err(Error::Server(0))
        }
    }

    /// Sends every group message waiting for the server, oldest first. Stops at the
    /// first network failure: the rest wait too.
    pub(crate) async fn flush_group_outbox(&mut self) -> Result<()> {
        for entry in self.store.group_outbox()? {
            // Refused or no longer possible: already marked, the rest go on.
            if let Err(Error::Network) = self.deliver_group(&entry).await {
                return Err(Error::Network);
            }
        }
        Ok(())
    }

    /// Sends any content to a group (a call signal): one MLS message, not stored as a message.
    pub(crate) async fn send_group_body(&mut self, gid: &[u8; 16], content: Content) -> Result<()> {
        self.send_group_hinted(gid, content, false).await
    }

    /// Sends content no member need see at once (receipts): no offline device is woken.
    pub(crate) async fn send_group_silent(
        &mut self,
        gid: &[u8; 16],
        content: Content,
    ) -> Result<()> {
        self.send_group_hinted(gid, content, true).await
    }

    async fn send_group_hinted(
        &mut self,
        gid: &[u8; 16],
        content: Content,
        silent: bool,
    ) -> Result<()> {
        #[cfg(feature = "private-groups")]
        if self.has_private_group(*gid)? {
            return self.send_private_post(*gid, &content, "").await.map(|_| ());
        }
        let (padded, _) = songbird_content::seal(&content, None).map_err(|_| Error::Malformed)?;
        let mut payload = Zeroizing::new(Vec::with_capacity(16 + padded.len()));
        payload.extend_from_slice(&self.local.account);
        payload.extend_from_slice(&padded);
        let mut group = self.load_group(gid)?;
        let msg = group
            .create_message(&self.mls, &self.mls_signer, &payload)
            .map_err(|_| Error::Malformed)?;
        self.save_mls()?;
        let hints = SendHints {
            group: Some(*gid),
            silent,
            ..SendHints::default()
        };
        let (status, how) = self
            .submit_group(&group, *random::<16>()?, hints, tls(&msg)?)
            .await?;
        self.after_group_send(gid, how).await;
        if status == SendStatus::Accepted {
            Ok(())
        } else {
            Err(Error::Server(0))
        }
    }

    /// Sends a group message sealed when it can: with the group access key of the
    /// group's epoch, unless the group is a channel (its posts are identified). The server
    /// refusing the key (401, an epoch it holds none for), sealed sender off (404), a stale
    /// epoch or a channel sends it identified instead, with the same idempotency key (nothing
    /// was stored); a rate limit or a stored answer stands. Also says whether the server refused
    /// the sealed send, for [`Self::heal_group_access`].
    /// The epoch and group access key that seal `gid`'s messages and typing now : none in a channel (its posts name the poster) or while this device's own
    /// commit is in flight (the key would be the next epoch's).
    pub(crate) fn group_sealing(&self, gid: &[u8; 16]) -> Result<Option<(u64, [u8; 16])>> {
        let group = self.load_group(gid)?;
        if is_channel(&group) || group.pending_commit().is_some() {
            return Ok(None);
        }
        let key = group_access_key(&group, self.mls.crypto())?;
        Ok(Some((group.epoch().as_u64(), *key)))
    }

    /// Sends a group body: sealed under the group access key of its epoch, else
    /// identified, with how it went. With [`Messenger::sealed_only`] a body that
    /// can't go sealed fails with [`Error::NotSealed`], or waits ([`Error::Network`]) while this
    /// device's own commit is in flight.
    pub(crate) async fn submit_group(
        &self,
        group: &MlsGroup,
        idem: [u8; 16],
        hints: SendHints,
        body: Vec<u8>,
    ) -> Result<(SendStatus, SentAs)> {
        let how = if is_channel(group) {
            SentAs::Channel
        } else if group.pending_commit().is_some() {
            if self.sealed_only {
                return Err(Error::Network);
            }
            SentAs::GroupChanging
        } else {
            let key = group_access_key(group, self.mls.crypto())?;
            match self
                .net
                .send_group_sealed(idem, hints, body.clone(), *key)
                .await?
            {
                Sealed::Sent(SendStatus::Rejected {
                    reason: songbird_proto::frame::RejectReason::StaleEpoch,
                    ..
                }) => SentAs::GroupChanging,
                Sealed::Sent(SendStatus::Rejected {
                    reason: songbird_proto::frame::RejectReason::NotAllowed,
                    ..
                })
                | Sealed::Refused => SentAs::Refused,
                Sealed::Off => SentAs::ServerOff,
                Sealed::Sent(status) => return Ok((status, SentAs::Sealed)),
            }
        };
        if self.sealed_only {
            return Err(Error::NotSealed(how));
        }
        Ok((self.net.send_group(idem, hints, body).await?, how))
    }

    /// After a refused sealed group send, once per epoch: asks the server for the
    /// group's stored access key hash (`POST /v1/groups/access`). At this device's own epoch, a
    /// hash other than the one it derives, or none (a committer that sent none or a wrong one; a
    /// group made before), is replaced by an empty commit with the right one. Any other
    /// answer leaves it: another epoch is not this device's to judge. Best effort: a failure
    /// waits for the next refusal at a later epoch.
    /// After the server refused a sealed group send (outside strict mode: the check is an
    /// identified request): asks it which access key hash it holds for `gid`. At this epoch and
    /// right, the refusal had no reason, and it counts toward telling the user (`Ok(true)`,
    ///). Missing or wrong at this epoch (a group from before, a lost write), a
    /// commit replaces it, once per epoch.
    pub(crate) async fn heal_group_access(&mut self, gid: &[u8; 16]) -> Result<bool> {
        let group = self.load_group(gid)?;
        let epoch = group.epoch().as_u64();
        let mut body = vec![1];
        body.extend_from_slice(gid);
        let (status, answer) = self.net.api("POST", "/v1/groups/access", body).await?;
        if status != 200 {
            return Ok(false);
        }
        let mut r = crate::crypto::Reader::new(&answer);
        let at = r.u64()?;
        let stored: Option<[u8; 32]> = match r.u8()? {
            0 => None,
            _ => Some(r.array()?),
        };
        r.finish()?;
        if at != epoch {
            return Ok(false);
        }
        if stored == Some(group_access_hash(&group, self.mls.crypto())?) {
            log::warn!("the server refused a sealed group send with the key it holds");
            return Ok(true);
        }
        let mark = format!("group_access_checked.{}", hex(gid));
        if self
            .store
            .secret(&mark)?
            .is_some_and(|v| v.as_slice() == epoch.to_be_bytes())
        {
            return Ok(false);
        }
        self.store.put_secret(&mark, &epoch.to_be_bytes())?;
        log::warn!("a group's access key hash is missing or wrong: committing to replace it");
        self.commit(gid, Vec::new(), Vec::new(), None).await?;
        Ok(false)
    }

    /// After a group send went `how`: a sealed one starts the chat's refusal count
    /// again; a refused one is checked (outside strict mode) and healed.
    async fn after_group_send(&mut self, gid: &[u8; 16], how: SentAs) {
        match how {
            SentAs::Sealed => {
                let _ = self.store.clear_sealed_refusals(gid);
            }
            SentAs::Refused if !self.sealed_only => {
                if let Ok(true) = self.heal_group_access(gid).await {
                    self.unexplained_refusal(gid);
                }
            }
            _ => {}
        }
    }

    /// Handles an MLS envelope: a Welcome, a commit or a group message.
    pub(crate) async fn receive_mls(
        &mut self,
        bytes: &[u8],
        stamp: Option<Stamp>,
    ) -> Result<Received> {
        let Ok(msg) = MlsMessageIn::tls_deserialize_exact(bytes) else {
            dropped!("an MLS message that doesn't parse");
            return Ok(Received::Nothing);
        };
        match msg.extract() {
            MlsMessageBodyIn::Welcome(w) => self.join(w).await,
            MlsMessageBodyIn::PublicMessage(m) => self.process(m.into(), None).await,
            MlsMessageBodyIn::PrivateMessage(m) => self.process(m.into(), stamp).await,
            _ => {
                dropped!("an MLS message of a kind no device receives");
                Ok(Received::Nothing)
            }
        }
    }

    async fn join(&mut self, welcome: Welcome) -> Result<Received> {
        let processed = match ProcessedWelcome::new_from_welcome(&self.mls, &join_config(), welcome)
        {
            Ok(p) => p,
            Err(e) => {
                // No key package of this device's opens it (one used up, or from another install).
                log::info!(target: "songbird::receive", "dropped: a Welcome this device can't open ({e})");
                return Ok(Received::Nothing);
            }
        };
        let gid: [u8; 16] = processed
            .unverified_group_info()
            .group_id()
            .as_slice()
            .try_into()
            .map_err(|_| Error::Malformed)?;
        let mut body = vec![1];
        body.extend_from_slice(&gid);
        let (status, state) = self.net.api("POST", "/v1/groups/state", body).await?;
        if status != 200 {
            log::info!(target: "songbird::receive", "dropped: a Welcome whose group state answered {status}");
            return Ok(Received::Nothing);
        }
        let mut r = crate::crypto::Reader::new(&state);
        let _epoch = r.u64()?;
        let _info = r.bytes32(4 << 20)?;
        let tree = RatchetTreeIn::tls_deserialize_exact(r.bytes32(4 << 20)?)
            .map_err(|_| Error::Malformed)?;
        let staged = match processed.into_staged_welcome(&self.mls, Some(tree)) {
            Ok(s) => s,
            Err(e) => {
                log::info!(target: "songbird::receive", "dropped: a Welcome that doesn't match its group's tree ({e})");
                return Ok(Received::Nothing);
            }
        };
        // The group must name exactly the delivery service this device pins.
        let ds = self.ds_key().await?;
        if !songbird_groups::ds::extensions_allowed(staged.group_context(), Some(&ds)) {
            dropped!("a Welcome to a group naming another delivery service");
            return Ok(Received::Nothing);
        }
        let joined = staged.into_group(&self.mls).map_err(|_| Error::Storage)?;
        log::info!(target: "songbird::receive", "joined a group from its Welcome");
        self.save_mls()?;
        self.store.ensure_group_chat(&gid)?;
        self.warm_accounts(&gid, &joined).await;
        Ok(Received::Joined { group: gid })
    }

    /// The group's device → account pairs this device verified and keeps.
    pub(crate) fn account_cache(&self, gid: &[u8; 16]) -> Result<HashMap<[u8; 16], [u8; 16]>> {
        #[cfg(feature = "private-groups")]
        if self.has_private_group(*gid)? {
            return Ok(self.private_members(*gid)?.1);
        }
        Ok(self
            .store
            .secret(&format!("group_accounts.{}", hex(gid)))?
            .map(|b| {
                b.as_chunks::<32>()
                    .0
                    .iter()
                    .filter_map(|c| {
                        let (d, a) = c.split_first_chunk::<16>()?;
                        Some((*d, <[u8; 16]>::try_from(a).ok()?))
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// The group's member accounts, sorted, each once: every device in the group's tree named
    /// by the verified cache (warmed on joining, on commits and on sending). `None` while a
    /// device isn't named yet (this account's own device needs no naming).
    pub fn group_accounts(&self, gid: &[u8; 16]) -> Result<Option<Vec<[u8; 16]>>> {
        let cache = self.account_cache(gid)?;
        let mut accounts = Vec::new();
        for d in self.group_devices(gid)? {
            match cache.get(&d) {
                Some(a) => accounts.push(*a),
                None if d == self.local.device => accounts.push(self.local.account),
                None => return Ok(None),
            }
        }
        accounts.sort_unstable();
        accounts.dedup();
        Ok(Some(accounts))
    }

    /// Names every device in group `gid` (the server's group state, each pair checked against
    /// its account's device list), so [`Self::group_accounts`] has them all: a group created
    /// here never asked.
    pub async fn name_group_members(&mut self, gid: &[u8; 16]) -> Result<()> {
        #[cfg(feature = "private-groups")]
        if self.has_private_group(*gid)? {
            return self.private_members(*gid).map(|_| ());
        }
        let devices: BTreeSet<[u8; 16]> = self.group_devices(gid)?.into_iter().collect();
        self.member_accounts(gid, &devices).await.map(|_| ())
    }

    /// The accounts of `devices` in group `gid`: from this device's cache, else from
    /// the server's group state; every pair checked against the account's signed device list
    /// (a device no longer listed has no account: it is dead). Devices the server leaves out are
    /// left out here.
    pub(crate) async fn member_accounts(
        &mut self,
        gid: &[u8; 16],
        devices: &BTreeSet<[u8; 16]>,
    ) -> Result<HashMap<[u8; 16], [u8; 16]>> {
        let key = format!("group_accounts.{}", hex(gid));
        let mut cache = self.account_cache(gid)?;
        if devices.iter().any(|d| !cache.contains_key(d)) {
            let mut body = vec![1];
            body.extend_from_slice(gid);
            let (status, state) = self.net.api("POST", "/v1/groups/state", body).await?;
            if status == 200 {
                for (d, a) in state_accounts(&state)? {
                    if devices.contains(&d) && !cache.contains_key(&d) {
                        cache.insert(d, a);
                    }
                }
            }
        }
        let mut out = HashMap::new();
        for d in devices {
            let Some(a) = cache.get(d).copied() else {
                continue;
            };
            let mut listed = self.store.devices(&a)?.iter().any(|(x, _)| x == d);
            if !listed {
                listed = self
                    .devices_of(&a, true)
                    .await
                    .is_ok_and(|v| v.iter().any(|(x, _)| x == d));
            }
            if listed {
                out.insert(*d, a);
            } else {
                cache.remove(d);
            }
        }
        let mut b = Vec::with_capacity(cache.len() * 32);
        for (d, a) in &cache {
            b.extend_from_slice(d);
            b.extend_from_slice(a);
        }
        self.store.put_secret(&key, &b)?;
        Ok(out)
    }

    /// The group's change-log key, if this device has it.
    pub fn log_key(&self, gid: &[u8; 16]) -> Result<Option<Zeroizing<[u8; 32]>>> {
        Ok(self
            .store
            .secret(&format!("group_log_key.{}", hex(gid)))?
            .and_then(|k| <[u8; 32]>::try_from(k.as_slice()).ok())
            .map(Zeroizing::new))
    }

    /// Hands the change log's key to the group (those just added or joined read it).
    async fn announce_log_key(
        &mut self,
        gid: &[u8; 16],
        kind: group_update::Kind,
        subjects: &[[u8; 16]],
    ) -> Result<()> {
        let Some(key) = self.log_key(gid)? else {
            return Ok(());
        };
        let update = songbird_content::schema::GroupUpdate {
            kind: kind.into(),
            actor: self.local.account.to_vec(),
            subjects: subjects.iter().map(|s| s.to_vec()).collect(),
            value: String::new(),
            log_key: key.to_vec(),
        };
        let data = DataMessage {
            group_id: gid.to_vec(),
            kind: Some(data_message::Kind::GroupUpdate(update)),
            ..Default::default()
        };
        self.send_group_data(gid, data, "").await.map(|_| ())
    }

    /// This commit's change-log entry: `nonce [12] | ChaCha20-Poly1305(log key, nonce,
    /// 1 | at_ms u64 | GroupUpdate, aad = "songbird.v1/change-log-entry\0" | group |
    /// from_epoch)`, signed by this device's leaf key as §6.7 says.
    fn log_entry(
        &self,
        gid: &[u8; 16],
        from_epoch: u64,
        line: &LogLine,
    ) -> Result<Option<Vec<u8>>> {
        use aws_lc_rs::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
        use openmls_traits::signatures::Signer as _;
        use prost::Message as _;
        let Some(key) = self.log_key(gid)? else {
            return Ok(None);
        };
        let update = songbird_content::schema::GroupUpdate {
            kind: line.kind.into(),
            actor: self.local.account.to_vec(),
            subjects: line.subjects.iter().map(|s| s.to_vec()).collect(),
            value: String::new(),
            log_key: Vec::new(),
        };
        let mut plain = vec![1];
        plain.extend_from_slice(&now_ms().to_be_bytes());
        plain.extend_from_slice(&update.encode_to_vec());
        let sealing = LessSafeKey::new(
            UnboundKey::new(&CHACHA20_POLY1305, &*key).map_err(|_| Error::Malformed)?,
        );
        let nonce = random::<12>()?;
        sealing
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(*nonce),
                Aad::from(log_aad(gid, from_epoch)),
                &mut plain,
            )
            .map_err(|_| Error::Malformed)?;
        let mut ciphertext = nonce.to_vec();
        ciphertext.extend_from_slice(&plain);
        if ciphertext.len() > songbird_groups::wire::MAX_LOG_CIPHERTEXT {
            // A change naming more people than an entry holds goes unlogged.
            return Ok(None);
        }
        let content = songbird_groups::wire::log_signed_content(gid, from_epoch, &ciphertext);
        let sig = self
            .mls_signer
            .sign(&content)
            .map_err(|_| Error::Malformed)?;
        let sig: [u8; 64] = sig.as_slice().try_into().map_err(|_| Error::Malformed)?;
        Ok(Some(songbird_groups::wire::LogEntry::encode(
            &ciphertext,
            &sig,
        )))
    }

    /// The group's change log ("Member changes", §6.7), oldest first: what this device can open
    /// with the log key (entries from before it had the key, or written without one, are left
    /// out).
    pub async fn change_log(&mut self, gid: &[u8; 16]) -> Result<Vec<LoggedChange>> {
        use aws_lc_rs::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
        use prost::Message as _;
        #[cfg(feature = "private-groups")]
        if self.has_private_group(*gid)? {
            return self.private_changes(*gid);
        }
        let Some(key) = self.log_key(gid)? else {
            return Ok(Vec::new());
        };
        let opening = LessSafeKey::new(
            UnboundKey::new(&CHACHA20_POLY1305, &*key).map_err(|_| Error::Malformed)?,
        );
        let mut out = Vec::new();
        let mut after = u64::MAX;
        loop {
            let mut body = vec![1];
            body.extend_from_slice(gid);
            body.extend_from_slice(&after.to_be_bytes());
            let (status, answer) = self.net.api("POST", "/v1/groups/log", body).await?;
            if status != 200 {
                return Err(Error::Server(status));
            }
            let mut r = crate::crypto::Reader::new(&answer);
            let n = r.u16()?;
            let mut last = None;
            for _ in 0..n {
                let epoch = r.u64()?;
                let len = usize::from(r.u16()?);
                let entry = r.take(len)?;
                last = Some(epoch);
                let Ok(e) = songbird_groups::wire::LogEntry::parse(entry) else {
                    continue;
                };
                let Some((nonce, sealed)) = e.ciphertext.split_first_chunk::<12>() else {
                    continue;
                };
                let mut buf = sealed.to_vec();
                let Ok(plain) = opening.open_in_place(
                    Nonce::assume_unique_for_key(*nonce),
                    Aad::from(log_aad(gid, epoch)),
                    &mut buf,
                ) else {
                    continue;
                };
                let Some((&1, rest)) = plain.split_first() else {
                    continue;
                };
                let Some((at, proto)) = rest.split_first_chunk::<8>() else {
                    continue;
                };
                let Ok(u) = songbird_content::schema::GroupUpdate::decode(proto) else {
                    continue;
                };
                let (Ok(actor), Ok(kind)) = (
                    <[u8; 16]>::try_from(u.actor.as_slice()),
                    group_update::Kind::try_from(u.kind),
                ) else {
                    continue;
                };
                out.push(LoggedChange {
                    epoch,
                    at_ms: u64::from_be_bytes(*at),
                    kind,
                    actor,
                    subjects: u
                        .subjects
                        .iter()
                        .filter_map(|s| <[u8; 16]>::try_from(s.as_slice()).ok())
                        .collect(),
                });
            }
            r.finish()?;
            // The server answers at most 200 at a time, oldest first.
            match last {
                Some(e) if n == 200 => after = e,
                _ => break,
            }
        }
        Ok(out)
    }

    /// Learns (and verifies) the accounts of every member device now; failures leave the cache
    /// as it was.
    pub(crate) async fn warm_accounts(&mut self, gid: &[u8; 16], group: &MlsGroup) {
        let devices: BTreeSet<[u8; 16]> = group
            .members()
            .filter_map(|m| <[u8; 16]>::try_from(m.credential.serialized_content()).ok())
            .collect();
        let _ = self.member_accounts(gid, &devices).await;
    }

    /// Whether a member's commit is one `committer`'s role allows (`roles::authorize`, the rule
    /// the server ran), in accounts this device verified.
    async fn commit_allowed(
        &mut self,
        gid: &[u8; 16],
        group: &MlsGroup,
        staged: &StagedCommit,
        committer: &[u8; 16],
    ) -> Result<bool> {
        let device_of = |c: &Credential| <[u8; 16]>::try_from(c.serialized_content()).ok();
        let leaves: HashMap<u32, [u8; 16]> = group
            .members()
            .filter_map(|m| Some((m.index.u32(), device_of(&m.credential)?)))
            .collect();
        let mut self_removed = BTreeSet::new();
        let mut server_removed = BTreeSet::new();
        let mut removed = BTreeSet::new();
        for q in staged.queued_proposals() {
            match (q.proposal(), q.sender()) {
                (Proposal::SelfRemove, Sender::Member(i)) => {
                    self_removed.insert(i.u32());
                    removed.insert(i.u32());
                }
                (Proposal::Remove(r), Sender::External(_)) => {
                    server_removed.insert(r.removed().u32());
                    removed.insert(r.removed().u32());
                }
                (Proposal::Remove(r), _) => {
                    removed.insert(r.removed().u32());
                }
                _ => {}
            }
        }
        let added: Vec<[u8; 16]> = staged
            .add_proposals()
            .filter_map(|a| device_of(a.add_proposal().key_package().leaf_node().credential()))
            .collect();
        let mut wanted: BTreeSet<[u8; 16]> = leaves.values().copied().collect();
        wanted.extend(added.iter().copied());
        wanted.insert(*committer);
        let accounts = self.member_accounts(gid, &wanted).await?;
        let Some(actor) = accounts.get(committer).copied() else {
            return Ok(false);
        };
        let acct = |d: &[u8; 16]| accounts.get(d).copied().map(AccountId::from_bytes);
        let mut c = songbird_groups::roles::Change::default();
        let mut removed_devices = BTreeSet::new();
        for idx in &removed {
            let Some(d) = leaves.get(idx) else {
                return Ok(false);
            };
            removed_devices.insert(*d);
            if let Some(a) = acct(d) {
                if server_removed.contains(idx) {
                    c.external.insert(a);
                } else if self_removed.contains(idx) {
                    c.left.insert(a);
                } else {
                    c.lost.insert(a);
                }
            }
        }
        for d in leaves.values() {
            if let Some(a) = acct(d) {
                c.before.insert(a);
                if !removed_devices.contains(d) {
                    c.after.insert(a);
                }
            }
        }
        for d in &added {
            if let Some(a) = acct(d) {
                c.gained.insert(a);
                c.after.insert(a);
            }
        }
        let (Ok(old), Ok(new)) = (
            songbird_groups::ds::roles_in(group.extensions()),
            songbird_groups::ds::roles_in(staged.group_context().extensions()),
        ) else {
            return Ok(false);
        };
        Ok(
            songbird_groups::roles::authorize(&AccountId::from_bytes(actor), &old, &new, &c)
                .is_ok(),
        )
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one match over the MLS message kinds, read top to bottom"
    )]
    async fn process(&mut self, msg: ProtocolMessage, stamp: Option<Stamp>) -> Result<Received> {
        let gid: [u8; 16] = msg
            .group_id()
            .as_slice()
            .try_into()
            .map_err(|_| Error::Malformed)?;
        let Some(mut group) = MlsGroup::load(self.mls.storage(), &GroupId::from_slice(&gid))
            .map_err(|_| Error::Storage)?
        else {
            dropped!("a group message for a group this device isn't in");
            return Ok(Received::Nothing);
        };
        let from_epoch = group.epoch().as_u64();
        let processed = match group.process_message(&self.mls, msg) {
            Ok(p) => p,
            Err(e) => {
                log::info!(target: "songbird::receive", "dropped: a group message that doesn't process ({e})");
                return Ok(Received::Nothing);
            }
        };
        let sender_device = Some(processed.credential().serialized_content().to_vec());
        let join = matches!(processed.sender(), Sender::NewMemberCommit);
        let aad = processed.aad().to_vec();
        match processed.into_content() {
            ProcessedMessageContent::StagedCommitMessage(staged) => {
                // A join by link (an external commit): the rule and the link proof (§6.8); or a
                // member account's new device (§6.3 rule 5), checked against the signed
                // device lists of the accounts in the group.
                let by_link = join && Self::join_allowed(&group, &staged, &aad, from_epoch);
                let own_device = if join && !by_link {
                    self.own_account_join(&gid, &group, &staged).await
                } else {
                    None
                };
                if join && !by_link && own_device.is_none() {
                    dropped!("a join the group's rules don't allow");
                    return Ok(Received::Nothing);
                }
                let ds = self
                    .store
                    .secret("ds_key")?
                    .and_then(|k| <[u8; 32]>::try_from(k.as_slice()).ok());
                if !songbird_groups::ds::extensions_allowed(staged.group_context(), ds.as_ref()) {
                    dropped!("a commit naming another delivery service");
                    return Ok(Received::Nothing);
                }
                // A member's commit must be one its committer's role allows (§6.6): checked
                // here as the server checked it, from accounts this device verified itself.
                // (A commit removing this device ends the group here whatever it holds: the
                // server merged it, and this device can follow the group no further.)
                let me = group.own_leaf_index().u32();
                let removes_me = staged.remove_proposals().any(|r| r.remove_proposal().removed().u32() == me)
                    || staged.queued_proposals().any(|q| {
                        matches!((q.proposal(), q.sender()), (Proposal::SelfRemove, Sender::Member(i)) if i.u32() == me)
                    });
                if !join && !removes_me {
                    let committer: Option<[u8; 16]> =
                        sender_device.as_deref().and_then(|d| d.try_into().ok());
                    let allowed = match committer {
                        Some(c) => self.commit_allowed(&gid, &group, &staged, &c).await?,
                        None => false,
                    };
                    if !allowed {
                        return Ok(Received::GroupRulesBroken { group: gid });
                    }
                }
                group
                    .merge_staged_commit(&self.mls, *staged)
                    .map_err(|_| Error::Storage)?;
                self.save_mls()?;
                // A commit that removed this device: the group is over for it.
                if !group.is_active() {
                    let _ = group.delete(self.mls.storage());
                    self.save_mls()?;
                    return Ok(Received::RemovedFromGroup { group: gid });
                }
                // Who is who now, while this device may still ask (a later commit removing a
                // member is checked from it).
                self.warm_accounts(&gid, &group).await;
                // Someone who left is no longer waited for.
                self.settle_group(&gid)?;
                if let Some(account) = own_device {
                    // A member's new device: the same person, no line in the chat. This
                    // account's own devices hand it what it can't read from the tree.
                    if account == self.local.account {
                        self.after_own_join(&gid).await;
                    }
                    return Ok(Received::System);
                }
                if join {
                    // Someone joined by a link: they get the change log's key.
                    let _ = self
                        .announce_log_key(&gid, group_update::Kind::MemberJoinedByLink, &[])
                        .await;
                    return Ok(Received::GroupUpdated {
                        group: gid,
                        title: String::new(),
                    });
                }
                Ok(Received::System)
            }
            // A member's own `SelfRemove` (leaving): kept, and committed by this device now
            // (no role is needed). The delivery service's removals need each device's account,
            // which a device does not learn from the tree: left to other members and the
            // server for now.
            ProcessedMessageContent::ProposalMessage(p) => {
                if matches!(p.proposal(), Proposal::SelfRemove) {
                    group
                        .store_pending_proposal(self.mls.storage(), *p)
                        .map_err(|_| Error::Storage)?;
                    self.save_mls()?;
                    let _ = self.commit_pending(&gid).await;
                    return Ok(Received::GroupUpdated {
                        group: gid,
                        title: String::new(),
                    });
                }
                Ok(Received::Nothing)
            }
            ProcessedMessageContent::ApplicationMessage(app) => {
                self.save_mls()?;
                let bytes = Zeroizing::new(app.into_bytes());
                let (account, padded) = bytes.split_first_chunk::<16>().ok_or(Error::Malformed)?;
                // The device MLS names must be on the claimed account's verified list.
                let device: [u8; 16] = sender_device
                    .as_deref()
                    .and_then(|d| d.try_into().ok())
                    .ok_or(Error::Malformed)?;
                let account = *account;
                let mut listed = self
                    .store
                    .devices(&account)?
                    .iter()
                    .any(|(d, _)| *d == device);
                if !listed {
                    listed = self
                        .devices_of(&account, true)
                        .await
                        .is_ok_and(|v| v.iter().any(|(d, _)| *d == device));
                }
                if !listed {
                    return Ok(Received::Nothing);
                }
                // Only those the group's roles let send (announcement groups, channels) write;
                // every member answers with receipts.
                let may_send = songbird_groups::ds::roles_in(group.extensions())
                    .map_or(true, |roles| {
                        roles.may_send(&AccountId::from_bytes(account))
                    });
                let account = &account;
                if self.store.is_blocked(account)? {
                    return Ok(Received::Nothing);
                }
                let Ok(opened) = songbird_content::open(padded) else {
                    dropped!("a group message whose content doesn't open");
                    return Ok(Received::Nothing);
                };
                if let Some(Body::GroupReceipt(g)) = &opened.content.body {
                    return self.apply_group_receipt(&gid, account, g).await;
                }
                if !may_send {
                    return Ok(Received::Nothing);
                }
                // The sender's profile key, shared with the group (§5.10): their name here too.
                if let Some(pk) = opened.profile_key
                    && *account != self.local.account
                {
                    self.store.set_profile_key(account, &pk)?;
                }
                let content = opened.content.clone();
                // Call signals are not visible messages: not franked (§5.3).
                if let Some(Body::Call(c)) = &content.body {
                    return Ok(
                        crate::calls::signal_of(c, content.sent_at_ms, now_ms()).map_or(
                            Received::Nothing,
                            |(call, signal)| Received::Call {
                                account: *account,
                                group: Some(gid),
                                call,
                                signal,
                            },
                        ),
                    );
                }
                // Visible messages must be franked, and the stamp must open (§5.3).
                if stamp.is_none_or(|s| !opened.franking_matches(&s.commitment)) {
                    return Ok(Received::Nothing);
                }
                let Ok(data) = content_data(&content) else {
                    return Ok(Received::Nothing);
                };
                if data.group_id.as_slice() != gid.as_slice() {
                    return Ok(Received::Nothing);
                }
                if !matches!(data.kind, Some(data_message::Kind::GroupUpdate(_)))
                    && let Some(r) = self.apply_event(&gid, account, data, content.sent_at_ms)?
                {
                    return Ok(r);
                }
                if let Some(data_message::Kind::GroupUpdate(u)) = &data.kind {
                    // The change log's key, from a member (kept once; never replaced).
                    if u.log_key.len() == 32 && self.log_key(&gid)?.is_none() {
                        self.store
                            .put_secret(&format!("group_log_key.{}", hex(&gid)), &u.log_key)?;
                    }
                    if u.kind == i32::from(group_update::Kind::MembersAdded)
                        || u.kind == i32::from(group_update::Kind::MemberJoinedByLink)
                    {
                        return Ok(Received::GroupUpdated {
                            group: gid,
                            title: String::new(),
                        });
                    }
                    let kind = group_update::Kind::try_from(u.kind)
                        .unwrap_or(group_update::Kind::Unspecified);
                    // A new name or description only from those the roles let edit the group's
                    // info ("only admins can edit group info", §6.6).
                    if matches!(
                        kind,
                        group_update::Kind::TitleChanged
                            | group_update::Kind::DescriptionChanged
                            | group_update::Kind::AvatarChanged
                    ) && songbird_groups::ds::roles_in(group.extensions())
                        .is_ok_and(|r| !r.may_edit_info(&AccountId::from_bytes(*account)))
                    {
                        return Ok(Received::Nothing);
                    }
                    // A new photo: its object and key, or none; never a title.
                    if kind == group_update::Kind::AvatarChanged {
                        let value = super::links::parse_photo(&u.value)
                            .map(|_| u.value.as_bytes())
                            .unwrap_or_default();
                        self.store
                            .put_secret(&format!("group_photo.{}", hex(&gid)), value)?;
                        return Ok(Received::GroupUpdated {
                            group: gid,
                            title: String::new(),
                        });
                    }
                    if kind == group_update::Kind::DescriptionChanged {
                        self.store.put_secret(
                            &format!("group_about.{}", hex(&gid)),
                            u.value.as_bytes(),
                        )?;
                        return Ok(Received::GroupUpdated {
                            group: gid,
                            title: String::new(),
                        });
                    }
                    if !u.value.is_empty() {
                        self.store.put_secret(
                            &format!("group_title.{}", hex(&gid)),
                            u.value.as_bytes(),
                        )?;
                    }
                    return Ok(Received::GroupUpdated {
                        group: gid,
                        title: u.value.clone(),
                    });
                }
                let row = data_row(&content, data, gid, *account, Status::Delivered)?;
                if self.store.insert_message(&row, true)? {
                    // Its delivered receipt goes into the group soon, with any others.
                    self.queue_group_receipt(
                        &gid,
                        account,
                        &row.id,
                        receipt_message::Kind::Delivered,
                    )?;
                    // What reporting it needs, exactly as received: a group's shared body may be
                    // reported by any member (§5.14).
                    if let (Some(st), Some(fk)) = (stamp, opened.franking_key) {
                        self.store.put_frank(
                            account,
                            &row.id,
                            &crate::messenger::stamp_bytes(&st),
                            &fk,
                            &opened.content_bytes,
                        )?;
                    }
                    Ok(Received::Message(row))
                } else {
                    Ok(Received::Nothing)
                }
            }
            _ => Ok(Received::Nothing),
        }
    }
}

fn content_data(c: &Content) -> Result<&DataMessage> {
    match &c.body {
        Some(Body::Data(d)) => Ok(d),
        _ => Err(Error::Malformed),
    }
}

/// What a commit changed, for its change-log entry.
pub(crate) struct LogLine {
    kind: group_update::Kind,
    subjects: Vec<[u8; 16]>,
}

impl LogLine {
    pub(crate) fn settings() -> Self {
        Self::new(group_update::Kind::SettingsChanged, &[])
    }

    pub(crate) fn of(kind: group_update::Kind, subjects: &[[u8; 16]]) -> Self {
        Self::new(kind, subjects)
    }

    fn new(kind: group_update::Kind, subjects: &[[u8; 16]]) -> Self {
        Self {
            kind,
            subjects: subjects.to_vec(),
        }
    }
}

/// One change in a group's change log, opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggedChange {
    /// The epoch the commit was made from.
    pub epoch: u64,
    /// When the committer made it (its clock).
    pub at_ms: u64,
    /// What changed.
    pub kind: group_update::Kind,
    /// Who changed it.
    pub actor: [u8; 16],
    /// Whom it concerned.
    pub subjects: Vec<[u8; 16]>,
}

/// The associated data of a change-log entry's sealing.
fn log_aad(gid: &[u8; 16], from_epoch: u64) -> Vec<u8> {
    let label = b"songbird.v1/change-log-entry\0";
    let mut a = Vec::with_capacity(label.len() + 24);
    a.extend_from_slice(label);
    a.extend_from_slice(gid);
    a.extend_from_slice(&from_epoch.to_be_bytes());
    a
}

/// The member accounts a `/v1/groups/state` answer ends with: after `epoch | info |
/// tree | meta_v | meta`, `n u16 | n × (device | account)`. An answer without them names none.
pub(crate) fn state_accounts(state: &[u8]) -> Result<Vec<([u8; 16], [u8; 16])>> {
    let mut r = crate::crypto::Reader::new(state);
    let _epoch = r.u64()?;
    let _info = r.bytes32(4 << 20)?;
    let _tree = r.bytes32(4 << 20)?;
    let _meta_v = r.u64()?;
    let _meta = r.bytes32(16 << 10)?;
    let Ok(n) = r.u16() else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(usize::from(n));
    for _ in 0..n {
        out.push((r.array()?, r.array()?));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_capabilities_name_the_roles_extension() {
        let c = caps();
        assert!(
            c.extensions()
                .contains(&ExtensionType::Unknown(ROLES_EXTENSION))
        );
        assert!(c.ciphersuites().contains(&GROUP_CIPHERSUITE.into()));
    }

    #[test]
    fn leaving_drops_the_leavers_role_and_names_an_heir() {
        use songbird_groups::roles::Role;
        let acc = |n: u8| AccountId::from_bytes([n; 16]);
        let mut old = Roles::new(acc(1), Policy::GROUP);
        old.explicit.insert(acc(2), Role::Admin);
        old.explicit.insert(acc(3), Role::Admin);
        let all = |xs: &[u8]| xs.iter().map(|n| acc(*n)).collect::<BTreeSet<_>>();
        // A member leaving changes nothing.
        assert_eq!(roles_after_leaving(&old, &[[4; 16]], &all(&[1, 2, 3])), old);
        // An admin leaving: the entry goes, the owner stays.
        let new = roles_after_leaving(&old, &[[2; 16]], &all(&[1, 3, 4]));
        assert_eq!(new.role(&acc(2)), Role::Member);
        assert_eq!(new.role(&acc(1)), Role::Owner);
        // An account with another device still in the group keeps its role.
        assert_eq!(roles_after_leaving(&old, &[[2; 16]], &all(&[1, 2, 3])), old);
        // The owner leaving: the admin with the lowest ID becomes the owner, not the member.
        let new = roles_after_leaving(&old, &[[1; 16]], &all(&[2, 3, 4]));
        assert_eq!(new.role(&acc(1)), Role::Member);
        assert_eq!(
            (new.role(&acc(2)), new.role(&acc(3)), new.role(&acc(4))),
            (Role::Owner, Role::Admin, Role::Member)
        );
        // The checks the server runs agree.
        let change = songbird_groups::roles::Change {
            before: all(&[1, 2, 3, 4]),
            after: all(&[2, 3, 4]),
            left: all(&[1]),
            ..songbird_groups::roles::Change::default()
        };
        assert_eq!(
            songbird_groups::roles::authorize(&acc(4), &old, &new, &change),
            Ok(())
        );
    }
}
