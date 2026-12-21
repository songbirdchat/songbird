//!. Policy check on ONE sealed Welcome, before storage or delivery.
//! Account and policy must come from the server directory.
use super::AddProofs;
use songbird_send::directory::Access;
use songbird_types::{AccountId, DeviceId};

/// Only the designated sealed Welcome class can use this check. Do not
/// accept a Welcome from a generic user-message envelope on the client.
#[must_use]
pub fn allowed(
    access: &Access,
    account: &AccountId,
    device: &DeviceId,
    sealed: &[u8],
    proofs: &AddProofs,
    now_s: u64,
) -> bool {
    if sealed.is_empty()
        || sealed.len() > songbird_proto::private_group::MAX_SEALED
        || proofs.approvals.len() > 8
    {
        return false;
    }
    if !access.open || access.groups_contacts || access.approval_key.is_some() {
        let (Some(expected), Some(provided)) = (access.key, proofs.add_key) else {
            return false;
        };
        if aws_lc_rs::constant_time::verify_slices_are_equal(&expected, &provided).is_err() {
            return false;
        }
    }
    let Some(key) = access.approval_key else {
        return true;
    };
    proofs.approvals.iter().any(|(expires, sig)| {
        *expires > now_s
            && *expires <= now_s.saturating_add(songbird_proto::supervision::MAX_APPROVAL_S)
            && songbird_keys::ed25519_verify(
                &key,
                &approval(account, device, sealed, *expires),
                sig,
            )
    })
}

fn approval(account: &AccountId, device: &DeviceId, sealed: &[u8], expires: u64) -> Vec<u8> {
    let hash = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, sealed);
    let mut digest = [0; 32];
    digest.copy_from_slice(hash.as_ref());
    songbird_proto::supervision::welcome_approval(account, device, &digest, expires)
}

impl super::Groups {
    /// Internal version 3 entry point. The caller supplies the service clock.
    /// No account, group, sender, idempotency key or policy from the request.
    pub async fn private_welcome(
        &self,
        path: &dyn crate::messages::Submit,
        device: DeviceId,
        sealed: &[u8],
        proofs: &AddProofs,
        now_s: u64,
    ) -> crate::devices::Outcome {
        use crate::devices::Outcome;
        use songbird_proto::private_group::WELCOME;
        let dir = path.directory();
        let Some(account) = dir.listed_account(&device) else {
            return Outcome::NotFound;
        };
        if !allowed(
            &dir.access(&account),
            &account,
            &device,
            sealed,
            proofs,
            now_s,
        ) {
            return Outcome::NotFound;
        }
        let key = self.idempotency_of(
            b"private welcome v3",
            device.as_bytes(),
            &super::sha256(sealed),
        );
        let body = [WELCOME.as_slice(), sealed].concat();
        match path.shared(&[device], body.into(), key).await {
            Ok(()) => Outcome::Done,
            Err(_) => Outcome::Unavailable,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "synthetic recipients")]
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
    #[test]
    fn private_welcome_requires_contact_and_exact_parent_approval() {
        use songbird_proto::private_group::rpc;
        let a = AccountId::from_bytes([1; 16]);
        let d = DeviceId::from_bytes([2; 16]);
        let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let access = Access {
            key: Some([3; 16]),
            groups_contacts: true,
            approval_key: Some(key.public_key().as_ref().try_into().unwrap()),
            ..Access::OPEN
        };
        let sealed = b"sealed-welcome";
        let approve = |expires| {
            key.sign(&approval(&a, &d, sealed, expires))
                .as_ref()
                .try_into()
                .unwrap()
        };
        let mut proofs = AddProofs::default();
        assert!(!allowed(&access, &a, &d, sealed, &proofs, 10));
        proofs.add_key = access.key;
        assert!(!allowed(&access, &a, &d, sealed, &proofs, 10));
        proofs.approvals.push((20, approve(20)));
        let wire = rpc::encode(
            rpc::WELCOME,
            *d.as_bytes(),
            &[
                &[1, 1],
                &[3; 16],
                &20u64.to_be_bytes(),
                &approve(20),
                sealed,
            ],
        );
        assert_eq!(
            hex::encode(&wire),
            include_str!("../../../../docs/vectors/private-group-v3-welcome.hex").trim()
        );
        assert!(allowed(&access, &a, &d, sealed, &proofs, 10));
        assert!(!allowed(&access, &a, &d, sealed, &proofs, 20));
        assert!(!allowed(&access, &a, &d, b"different", &proofs, 10));
        assert!(!allowed(
            &access,
            &a,
            &DeviceId::from_bytes([4; 16]),
            sealed,
            &proofs,
            10
        ));
        assert!(!allowed(
            &access,
            &AccountId::from_bytes([4; 16]),
            &d,
            sealed,
            &proofs,
            10
        ));
        proofs.add_key = None;
        assert!(!allowed(&access, &a, &d, sealed, &proofs, 10));
        assert!(!allowed(&Access::OPEN, &a, &d, &[], &proofs, 10));
        assert!(!allowed(
            &Access::OPEN,
            &a,
            &d,
            &vec![0; 65537],
            &proofs,
            10
        ));
        assert!(allowed(&Access::OPEN, &a, &d, sealed, &proofs, 10));
    }
}

#[cfg(test)]
mod delivery {
    use super::*;
    use crate::{devices::Outcome, groups::Groups, messages::SendStack};
    use songbird_mailbox::{Mailbox as _, memory::MemoryMailbox};
    use songbird_send::{Directory, LiveDirectory, Pusher};
    use std::sync::Arc;
    #[tokio::test]
    async fn private_welcome_is_reserved_idempotent_and_checks_the_live_directory() {
        let a = AccountId::from_bytes([1; 16]);
        let d = DeviceId::from_bytes([2; 16]);
        let dir = || {
            Directory::from_accounts([(d, [3; 32], a)]).with_access([(
                a,
                Access {
                    key: Some([7; 16]),
                    ..Access::default()
                },
            )])
        };
        let directory = Arc::new(LiveDirectory::from(dir()));
        let mailbox = Arc::new(MemoryMailbox::new(4, 1));
        let path = SendStack {
            directory: directory.clone(),
            mailbox: mailbox.clone(),
            router: songbird_router::LocalRouter::new(),
            push: Pusher::disabled(),
            metrics: songbird_send::SendMetrics::default(),
            policy: songbird_send::Policy::default(),
        };
        #[cfg(not(feature = "legacy-groups"))]
        let groups = Groups::new(&[4; 32]).unwrap();
        #[cfg(feature = "legacy-groups")]
        let groups = Groups::new(&[4; 32], songbird_groups::Limits::default()).unwrap();
        let data = b"sealed";
        let mut proofs = AddProofs::default();
        assert!(matches!(
            groups.private_welcome(&path, d, data, &proofs, 10).await,
            Outcome::NotFound
        ));
        proofs.add_key = Some([7; 16]);
        directory.store(dir().with_pending([d]));
        assert!(matches!(
            groups.private_welcome(&path, d, data, &proofs, 10).await,
            Outcome::NotFound
        ));
        assert_eq!(mailbox.pending(&d), 0);
        directory.store(dir());
        for _ in 0..2 {
            assert!(matches!(
                groups.private_welcome(&path, d, data, &proofs, 10).await,
                Outcome::Done
            ));
        }
        let rows = mailbox.fetch_after(&d, 0, 4).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert!(songbird_proto::envelope::is_reserved(&rows[0].envelope));
        assert_eq!(
            songbird_proto::private_group::welcome(&rows[0].envelope),
            Some(data.as_slice())
        );
        assert!(songbird_proto::private_group::welcome(data).is_none());
    }
}
