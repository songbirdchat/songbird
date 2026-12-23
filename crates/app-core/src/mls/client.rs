//! Private groups use the same verified directory and KeyPackages on every host.
use super::crypto::GROUP_CIPHERSUITE;
use super::private::admin::Change;
use crate::crypto::random;
use crate::messenger::{Messenger, Net, hex, now_ms};
use crate::{Error, Result};
use openmls::prelude::tls_codec::Deserialize as _;
use openmls::prelude::*;
use songbird_content::schema::{
    Content, DataMessage, Text, content::Body, data_message, group_update,
};
use songbird_groups::roles::{Policy, ROLES_EXTENSION};
use songbird_types::AccountId;
use std::collections::HashMap;

/// KeyPackages kept on the server (single use).
pub const KEY_PACKAGES: usize = 20;

pub(crate) fn caps() -> Capabilities {
    Capabilities::new(
        None,
        Some(&[GROUP_CIPHERSUITE]),
        Some(&[
            ExtensionType::Unknown(ROLES_EXTENSION),
            ExtensionType::LastResort,
            ExtensionType::Unknown(super::private::directory::BINDING),
        ]),
        Some(&[ProposalType::SelfRemove]),
        Some(&[CredentialType::Basic]),
    )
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
        self.create_private_group(gid, title, members).await?;
        Ok(gid)
    }

    /// Creates a private channel (§6): admins post; subscribers join read-only by link.
    pub async fn create_channel(&mut self, gid: [u8; 16], title: &str) -> Result<[u8; 16]> {
        self.create_private_with(gid, title, &[], Policy::CHANNEL)
            .await?;
        Ok(gid)
    }

    /// Creates a community (§6) around its announcement group, whose ID is the community's:
    /// only admins post there; its members are the community's members.
    pub async fn create_community(
        &mut self,
        cid: [u8; 16],
        title: &str,
        members: &[[u8; 16]],
    ) -> Result<[u8; 16]> {
        self.create_private_with(cid, title, members, super::private::enroll::ANNOUNCEMENT)
            .await?;
        Ok(cid)
    }

    /// Puts a group this device's account admins into a community it admins.
    pub async fn community_add_group(&mut self, cid: &[u8; 16], gid: &[u8; 16]) -> Result<()> {
        self.associate_private(*cid, *gid).await
    }

    /// A community's groups, or `None` when `cid` is not a community this device can read.
    pub fn community_groups(&self, cid: &[u8; 16]) -> Result<Option<Vec<[u8; 16]>>> {
        self.associated_private(*cid)
    }

    /// What kind of group this is, from its roles: (a channel, an announcement group — only
    /// admins send — and this account's role).
    pub fn group_kind(&self, gid: &[u8; 16]) -> Result<(bool, bool, songbird_groups::roles::Role)> {
        let roles = self.group_roles(gid)?;
        Ok((
            roles.policy.is_channel(),
            roles.policy.is_space(),
            roles.role(&AccountId::from_bytes(self.local.account)),
        ))
    }

    pub async fn add_members(&mut self, gid: &[u8; 16], accounts: &[[u8; 16]]) -> Result<()> {
        self.change_private(*gid, Change::Add(accounts)).await
    }

    pub async fn remove_members(&mut self, gid: &[u8; 16], accounts: &[[u8; 16]]) -> Result<()> {
        self.change_private(*gid, Change::Remove(accounts)).await
    }

    pub async fn leave_group(&mut self, gid: &[u8; 16]) -> Result<()> {
        self.private_depart(*gid).await
    }

    pub fn in_group(&self, gid: &[u8; 16]) -> Result<bool> {
        self.has_private_group(*gid)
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
        Ok(self.account_cache(gid)?.into_keys().collect())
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

    pub(crate) async fn send_group_content(
        &mut self,
        gid: &[u8; 16],
        content: Content,
        preview: &str,
    ) -> Result<[u8; 16]> {
        if !self.has_private_group(*gid)? {
            return Err(Error::NoSession);
        }
        self.send_private_post(*gid, &content, preview).await
    }

    pub(crate) async fn send_group_body(&mut self, gid: &[u8; 16], content: Content) -> Result<()> {
        self.send_group_content(gid, content, "").await.map(|_| ())
    }

    pub(crate) fn account_cache(&self, gid: &[u8; 16]) -> Result<HashMap<[u8; 16], [u8; 16]>> {
        Ok(self.private_members(*gid)?.1)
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

    pub fn change_log(&self, gid: &[u8; 16]) -> Result<Vec<LoggedChange>> {
        self.private_changes(*gid)
    }
}

/// Additional local detail for a group settings event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkChange {
    /// A link was created or replaced.
    Updated,
    /// The last link was removed.
    Revoked,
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
    /// Present only when this journal recorded a link change.
    pub link_change: Option<LinkChange>,
    /// Who changed it.
    pub actor: [u8; 16],
    /// Whom it concerned.
    pub subjects: Vec<[u8; 16]>,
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
}
