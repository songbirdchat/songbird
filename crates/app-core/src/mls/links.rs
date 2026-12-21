//! Private group link requests, role changes and encrypted metadata.
use crate::crypto::hkdf;
use crate::messenger::{Messenger, Net, hex};
use crate::{Error, Result};
use songbird_proto::group_link::GroupLink;
use zeroize::Zeroizing;

pub(super) fn derive(secret: &[u8; 32], info: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    let mut out = Zeroizing::new([0u8; 32]);
    hkdf(b"songbird.v1/group-link", secret, &[info], out.as_mut())?;
    Ok(out)
}

impl<N: Net> Messenger<N> {
    pub async fn create_link(&mut self, gid: &[u8; 16], approval: bool) -> Result<String> {
        self.create_link_with(gid, approval, 0, 0).await
    }

    /// [`Self::create_link`] with limits the server enforces: the link stops working after
    /// `ttl_s` seconds or `max_uses` joins (§6). Zero selects the default
    /// lifetime (one year for private groups) or no user-specified use limit.
    pub async fn create_link_with(
        &mut self,
        gid: &[u8; 16],
        approval: bool,
        ttl_s: u64,
        max_uses: u32,
    ) -> Result<String> {
        self.private_link(*gid, approval, ttl_s, max_uses).await
    }

    /// The limits of the link this device made for a group: (expires at ms, 0: never; most
    /// joins, 0: any; joins wait for approval).
    pub fn group_link_limits(&self, gid: &[u8; 16]) -> Result<Option<(u64, u32, bool)>> {
        Ok(self
            .store
            .secret(&format!("group_link_opts.{}", hex(gid)))?
            .and_then(|v| {
                let e = u64::from_be_bytes(v.get(..8)?.try_into().ok()?);
                let n = u32::from_be_bytes(v.get(8..12)?.try_into().ok()?);
                Some((e, n, v.get(12) == Some(&1)))
            }))
    }

    /// The group's roles as this device sees them: its policy and every account whose role is
    /// not the default.
    pub fn group_roles(&self, gid: &[u8; 16]) -> Result<songbird_groups::roles::Roles> {
        Ok(self.private_members(*gid)?.0)
    }

    /// Gives `account` another role in a group (a commit every member checks against the
    /// roles rule, §6: an admin who outranks both roles, or an owner).
    pub async fn set_role(
        &mut self,
        gid: &[u8; 16],
        account: &[u8; 16],
        role: songbird_groups::roles::Role,
    ) -> Result<()> {
        let mut roles = self.group_roles(gid)?;
        let who = songbird_types::AccountId::from_bytes(*account);
        if role == roles.policy.default_role {
            roles.explicit.remove(&who);
        } else {
            roles.explicit.insert(who, role);
        }
        self.commit_roles(gid, &roles).await
    }

    /// Changes a group's policy ("only admins can send", "only admins can edit group info",
    /// approving new members): a commit only admins may make (§6).
    pub async fn set_policy(
        &mut self,
        gid: &[u8; 16],
        change: impl FnOnce(&mut songbird_groups::roles::Policy),
    ) -> Result<()> {
        let mut roles = self.group_roles(gid)?;
        let before = roles.policy;
        change(&mut roles.policy);
        if roles.policy == before {
            return Ok(());
        }
        self.commit_roles(gid, &roles).await
    }

    /// Renames a group or changes its description: a group update every member shows, from
    /// those its roles let edit the info (checked here and by every receiver).
    pub async fn set_group_info(
        &mut self,
        gid: &[u8; 16],
        title: Option<&str>,
        about: Option<&str>,
    ) -> Result<()> {
        use songbird_content::schema::{DataMessage, GroupUpdate, data_message, group_update};
        let me = songbird_types::AccountId::from_bytes(self.local.account);
        if !self.group_roles(gid)?.may_edit_info(&me) {
            return Err(Error::Server(403));
        }
        let changes = [
            (title, group_update::Kind::TitleChanged),
            (about, group_update::Kind::DescriptionChanged),
        ];
        for (value, kind) in changes {
            let Some(value) = value else { continue };
            let update = GroupUpdate {
                kind: kind.into(),
                actor: self.local.account.to_vec(),
                subjects: Vec::new(),
                value: value.into(),
                log_key: Vec::new(),
            };
            let data = DataMessage {
                group_id: gid.to_vec(),
                kind: Some(data_message::Kind::GroupUpdate(update)),
                ..Default::default()
            };
            self.send_group_data(gid, data, "").await?;
        }
        Ok(())
    }
    /// Only the private log carries the authenticated attachment pointer.
    pub async fn set_group_photo(&mut self, gid: &[u8; 16], photo: Option<&[u8]>) -> Result<()> {
        use songbird_content::schema::{DataMessage, GroupUpdate, data_message, group_update};
        let me = songbird_types::AccountId::from_bytes(self.local.account);
        if !self.group_roles(gid)?.may_edit_info(&me) {
            return Err(Error::Server(403));
        }
        let value = if let Some(image) = photo {
            if image.is_empty() || image.len() > MAX_PHOTO {
                return Err(Error::Malformed);
            }
            let (mut pointer, encrypted) =
                crate::attachments::encrypt(image, &crate::attachments::FileMeta::default())?;
            let devices = self.group_devices(gid)?.len();
            let id = crate::attachments::upload(&self.net, &encrypted, devices).await?;
            pointer.object_id = id.to_vec();
            photo_value(&pointer)
        } else {
            String::new()
        };
        let update = GroupUpdate {
            kind: group_update::Kind::AvatarChanged.into(),
            actor: self.local.account.to_vec(),
            subjects: Vec::new(),
            value: value.clone(),
            log_key: Vec::new(),
        };
        let data = DataMessage {
            group_id: gid.to_vec(),
            kind: Some(data_message::Kind::GroupUpdate(update)),
            ..Default::default()
        };
        self.send_group_data(gid, data, "").await?;
        if let Some(image) = photo {
            self.cache_photo(gid, &value, image)?;
        }
        Ok(())
    }

    fn cache_photo(&self, gid: &[u8; 16], value: &str, image: &[u8]) -> Result<()> {
        let binding = crate::crypto::sha256(&[value.as_bytes()]);
        self.store.put_secret(
            &format!("pg1-photo.{}", hex(gid)),
            &[binding.as_slice(), image].concat(),
        )
    }

    /// Cache one verified image per group in the encrypted store. A replaced
    /// pointer, including a different key for the same object, misses the cache.
    pub async fn group_photo(&self, gid: &[u8; 16]) -> Result<Option<Vec<u8>>> {
        let Some(raw) = self.store.secret(&format!("group_photo.{}", hex(gid)))? else {
            return Ok(None);
        };
        if raw.is_empty() {
            return Ok(None);
        }
        let value = std::str::from_utf8(&raw).map_err(|_| Error::Malformed)?;
        let pointer = parse_photo(value).ok_or(Error::Malformed)?;
        let binding = crate::crypto::sha256(&[&raw]);
        if let Some(cached) = self.store.secret(&format!("pg1-photo.{}", hex(gid)))?
            && let Some(image) = cached.strip_prefix(&binding)
        {
            return Ok(Some(image.to_vec()));
        }
        let image = match crate::attachments::download_unconfirmed(&self.net, &pointer).await {
            Err(Error::Server(404)) => return Ok(None),
            result => result?,
        };
        self.cache_photo(gid, value, &image)?;
        crate::attachments::confirm_download(&self.net, &pointer).await;
        Ok(Some(image.to_vec()))
    }

    /// The link this device made for a group, if any.
    pub fn group_link(&self, gid: &[u8; 16]) -> Result<Option<String>> {
        if self
            .store
            .secret(&format!("pg1-register-{}", hex(gid)))?
            .is_some()
        {
            return Ok(None);
        }
        Ok(self
            .store
            .secret(&format!("group_link.{}", hex(gid)))?
            .map(|v| String::from_utf8_lossy(&v).into_owned()))
    }

    pub async fn revoke_link(&mut self, gid: &[u8; 16], url: &str) -> Result<()> {
        if self.group_link(gid)?.as_deref() != Some(url) {
            return Err(Error::Verify);
        }
        self.change_private(*gid, super::private::admin::Change::Link(None))
            .await
    }

    async fn commit_roles(
        &mut self,
        gid: &[u8; 16],
        roles: &songbird_groups::roles::Roles,
    ) -> Result<()> {
        self.change_private(*gid, super::private::admin::Change::Roles(roles))
            .await
    }

    /// The group appears when its verified Welcome arrives.
    pub async fn open_link(&mut self, url: &str) -> Result<()> {
        let link = GroupLink::parse(url.trim()).ok_or(Error::Malformed)?;
        self.private_join(&link).await
    }

    pub async fn join_requests(&mut self, gid: &[u8; 16]) -> Result<Vec<([u8; 16], u64)>> {
        self.private_requests(*gid).await
    }
    pub async fn approve_request(&mut self, gid: &[u8; 16], account: &[u8; 16]) -> Result<()> {
        self.answer_private(*gid, *account, true).await
    }
    pub async fn decline_request(&mut self, gid: &[u8; 16], account: &[u8; 16]) -> Result<()> {
        self.answer_private(*gid, *account, false).await
    }
}

use songbird_content::attachment::{DIGEST_LEN, KEY_LEN};
use songbird_content::schema::AttachmentPointer;

pub const MAX_PHOTO: usize = 512 * 1024;

fn photo_value(p: &AttachmentPointer) -> String {
    hex(&[&p.object_id[..], &p.key, &p.digest, &p.size.to_be_bytes()].concat())
}

pub(crate) fn parse_photo(value: &str) -> Option<AttachmentPointer> {
    let bytes = crate::messenger::unhex::<{ 32 + KEY_LEN + DIGEST_LEN + 8 }>(value).ok()?;
    let (id, rest) = bytes.split_at(32);
    let (key, rest) = rest.split_at(KEY_LEN);
    let (digest, size) = rest.split_at(DIGEST_LEN);
    let size = u64::from_be_bytes(size.try_into().ok()?);
    if size == 0 || usize::try_from(size).ok()? > MAX_PHOTO {
        return None;
    }
    Some(AttachmentPointer {
        object_id: id.to_vec(),
        key: key.to_vec(),
        digest: digest.to_vec(),
        size,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn photo_pointers_require_complete_keys_and_bounded_sizes() {
        let mut p = AttachmentPointer {
            object_id: vec![1; 32],
            key: vec![2; KEY_LEN],
            digest: vec![3; DIGEST_LEN],
            size: u64::try_from(MAX_PHOTO).unwrap(),
            ..Default::default()
        };
        let value = photo_value(&p);
        assert_eq!(parse_photo(&value).as_ref(), Some(&p));
        for n in 0..value.len() {
            assert!(parse_photo(value.split_at(n).0).is_none());
        }
        assert!(parse_photo(&(value + "00")).is_none());
        for size in [0, u64::try_from(MAX_PHOTO).unwrap() + 1, u64::MAX] {
            p.size = size;
            assert!(parse_photo(&photo_value(&p)).is_none());
        }
    }
}
