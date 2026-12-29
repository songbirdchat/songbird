#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "synthetic group fixtures"
)]
use super::*;
use crate::mls::Policy;
#[test]
fn only_entitled_keys_are_serialized() {
    let owner = AccountId::from_bytes([1; 16]);
    let member = AccountId::from_bytes([2; 16]);
    let keys = Capabilities::generate().unwrap();
    let roles = Roles::new(owner, Policy::GROUP);
    let mut grant = Grant {
        group: [1; 16],
        epoch: 1,
        branch: [0; 32],
        account: member,
        device: [3; 16],
        public: keys.public,
        roles: &roles,
    };
    let packet = keys.encode(&grant).unwrap();
    let received = Capabilities::decode(&grant, &packet).unwrap();
    assert!(received.sign(Class::Add, b"add").is_ok());
    assert!(received.sign(Class::Members, b"remove").is_err());
    assert!(received.countersign(b"replace admin").is_err());
    assert!(received.call_permit.is_some());
    let mut damaged = packet.clone();
    *damaged.last_mut().unwrap() ^= 1;
    assert!(Capabilities::decode(&grant, &damaged).is_err());
    let mut restricted_roles = roles.clone();
    restricted_roles.policy.call = Role::Admin;
    grant.roles = &restricted_roles;
    assert!(Capabilities::decode(&grant, &packet).is_err());
    let restricted = keys.encode(&grant).unwrap();
    let member_only = Capabilities::decode(&grant, &restricted).unwrap();
    assert!(member_only.call_permit.is_none());
    assert!(member_only.sign(Class::Post, b"post").is_ok());
    grant.roles = &roles;
    grant.account = owner;
    assert!(received.encode(&grant).is_err());
    assert!(Capabilities::decode(&grant, &packet).is_err());
    grant.account = member;
    grant.epoch += 1;
    assert!(Capabilities::decode(&grant, &packet).is_err());
    grant.epoch -= 1;
    grant.public = Capabilities::generate().unwrap().public;
    assert!(Capabilities::decode(&grant, &packet).is_err());
    grant.public = keys.public;
    let channel = Roles::new(owner, Policy::CHANNEL);
    grant.roles = &channel;
    assert!(Capabilities::decode(&grant, &packet).is_err());
    let restricted = keys.encode(&grant).unwrap();
    assert_eq!(restricted.len(), packet.len());
    let subscriber = Capabilities::decode(&grant, &restricted).unwrap();
    let mut excess = restricted;
    *excess.last_mut().unwrap() = 1;
    assert!(Capabilities::decode(&grant, &excess).is_err());
    assert!(subscriber.sign(Class::Post, b"post").is_err());
    for len in 0..packet.len() {
        assert!(Capabilities::decode(&grant, &packet[..len]).is_err());
    }
}

#[test]
fn no_short_or_unverified_correction_can_move_a_cursor() {
    let public = Capabilities::generate().unwrap().public();
    let base = Checkpoint {
        group: [2; 16],
        epoch: 4,
        rev: 4,
        seq: 7,
        read_hash: [3; 32],
        public,
    };
    for n in 0..600 {
        let mut junk = songbird_proto::private_group::REPAIR.to_vec();
        junk.resize(n, 0);
        assert!(base.repair(&junk).is_err());
    }
}

#[test]
fn welcome_object_must_open_before_it_can_be_used() {
    let plain = vec![42; 64000];
    let (pointer, mut object) =
        crate::attachments::encrypt(&plain, &crate::attachments::FileMeta::default()).unwrap();
    let mut pointer = pointer;
    pointer.object_id = vec![4; 32];
    let payload = Invitation::Remote(pointer).encode().unwrap();
    let invitation = Invitation::decode(&payload).unwrap();
    assert!(invitation.resolve(None).is_err());
    assert_eq!(invitation.resolve(Some(&object)).unwrap().as_slice(), plain);
    object.pop();
    assert!(invitation.resolve(Some(&object)).is_err());
    assert!(Invitation::decode(&[3, 1, 1]).is_err());
    assert!(Invitation::decode(&[]).is_err());
}

#[test]
fn signed_group_keys_require_the_right_device_and_account() {
    use crate::{crypto::X25519Pair, mls::DeviceProvider};
    use directory::Directory;
    use openmls::prelude::{
        BasicCredential, CredentialWithKey, KeyPackage, KeyPackageIn, OpenMlsProvider as _,
        ProtocolVersion,
        tls_codec::{Deserialize as _, Serialize as _},
    };
    let local = Local {
        account: [1; 16],
        device: [2; 16],
        identity: X25519Pair::generate().unwrap(),
    };
    let other = X25519Pair::generate().unwrap();
    let signer = DeviceSigner::generate().unwrap();
    let wrong = DeviceSigner::generate().unwrap();
    let provider = DeviceProvider::default();
    let identity = local.identity.public();
    let make = |signed: Option<&DeviceSigner>, last: bool| {
        let mut builder =
            KeyPackage::builder().leaf_node_capabilities(super::super::client::caps());
        if let Some(key) = signed {
            builder = builder.key_package_extensions(directory::extensions(&local, key).unwrap());
        }
        if last {
            builder = builder.mark_as_last_resort();
        }
        let kp = builder
            .build(
                GROUP_CIPHERSUITE,
                &provider,
                &signer,
                CredentialWithKey {
                    credential: BasicCredential::new(local.device.to_vec()).into(),
                    signature_key: signer.public().into(),
                },
            )
            .unwrap();
        let raw = kp.key_package().tls_serialize_detached().unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert_eq!(
            songbird_keys::mls::check(&raw, &local.device, now)
                .unwrap()
                .last_resort,
            last
        );
        KeyPackageIn::tls_deserialize_exact(raw)
            .unwrap()
            .validate(provider.crypto(), ProtocolVersion::Mls10)
            .unwrap()
    };
    let mut pins = Directory::default();
    for invalid in [make(None, false), make(Some(&wrong), false)] {
        assert!(pins.add(&local.account, &identity, &invalid).is_err());
    }
    let package = make(Some(&signer), true);
    assert!(pins.add(&[9; 16], &identity, &package).is_err());
    assert!(pins.add(&local.account, &other.public(), &package).is_err());
    pins.add(&local.account, &identity, &package).unwrap();
    assert!(pins.add(&local.account, &identity, &package).is_err());
    assert_eq!(
        pins.resolve(&local.device, signer.public()),
        Some(AccountId::from_bytes(local.account))
    );
    assert!(pins.resolve(&local.device, wrong.public()).is_none());
    let bytes = pins.encode();
    let trusted = |a: &[u8; 16], d: &[u8; 16]| {
        (*a == local.account && *d == local.device).then_some(identity)
    };
    assert!(Directory::decode(&bytes, trusted).is_ok());
    assert!(Directory::decode(&bytes, |_, _| None).is_err());
    assert!(Directory::decode(&[&bytes[..], &bytes[..]].concat(), trusted).is_err());
    for end in 0..bytes.len() {
        assert!(Directory::decode(&bytes[..end], trusted).is_err());
    }
    for i in [0, 16, 32, 64, 127] {
        let mut corrupt = bytes.clone();
        corrupt[i] ^= 1;
        assert!(Directory::decode(&corrupt, trusted).is_err());
    }
}

#[test]
fn key_review_requires_verified_endpoints_and_bounds_each_batch() {
    use crate::{crypto::X25519Pair, store::Store};
    use directory::Directory;
    let device = |i| Local {
        account: [i; 16],
        device: [i; 16],
        identity: X25519Pair::generate().unwrap(),
    };
    let row = |d: &Local| {
        Directory::own(d, &DeviceSigner::generate().unwrap())
            .unwrap()
            .encode()
    };
    let local = device(1);
    let sender = device(2);
    let store = Store::memory(&[9; 32]).unwrap();
    let preview =
        |bytes: &[u8]| Directory::missing(bytes, &local, (sender.account, sender.device), &store);
    let mut body = row(&local);
    body.extend_from_slice(&row(&sender));
    let newcomers: Vec<_> = (3..=130).map(device).collect();
    for newcomer in &newcomers {
        body.extend_from_slice(&row(newcomer));
    }
    assert!(preview(&body).is_err());
    store.pin_account(&sender.account, &[11; 32]).unwrap();
    store
        .set_devices(
            &sender.account,
            1,
            &[(sender.device, sender.identity.public())],
        )
        .unwrap();
    let first = preview(&body).unwrap();
    assert_eq!(first, (3..=10).map(|i| [i; 16]).collect::<Vec<_>>());
    assert!(preview(&body[128..]).is_err());
    body[127] ^= 1;
    assert!(preview(&body).is_err());
    body[127] ^= 1;
    store.set_blocked(&[7; 16], true).unwrap();
    assert!(preview(&body).is_err());
    assert_eq!(store.devices(&[3; 16]).unwrap().len(), 0);
    store.set_blocked(&[7; 16], false).unwrap();
    let (batches, remainder) = newcomers.as_chunks::<8>();
    assert_eq!(batches.len(), 16);
    assert_eq!(remainder.len(), 0);
    for batch in batches {
        let expected: Vec<_> = batch.iter().map(|n| n.account).collect();
        assert_eq!(preview(&body).unwrap(), expected);
        for n in batch {
            store.pin_account(&n.account, &[11; 32]).unwrap();
            store
                .set_devices(&n.account, 1, &[(n.device, n.identity.public())])
                .unwrap();
        }
    }
    assert_eq!(preview(&body).unwrap().len(), 0);
    *body.last_mut().unwrap() ^= 1;
    assert!(preview(&body).is_err());
}

#[test]
fn link_admission_is_for_one_account_only() {
    let a = AccountId::from_bytes([1; 16]);
    let b = AccountId::from_bytes([2; 16]);
    let mut admitted = None;
    assert!(bind_link_account(&mut admitted, a).is_ok());
    assert!(bind_link_account(&mut admitted, a).is_ok());
    assert!(bind_link_account(&mut admitted, b).is_err());
    assert_eq!(admitted, Some(a));
}

/// A device linked moments ago is unknown to a server that still reads the old directory. What
/// that device sends keeps opening: only the signed list says that a device is gone.
#[test]
fn a_device_the_server_does_not_know_yet_keeps_its_session() {
    use super::world::{World, run};
    use crate::messenger::Received;
    use songbird_proto::control::DeviceMismatch;
    let w = World::of(2);
    let (phone, desk) = (&w.phones[0], &w.phones[1]);
    let key = |index| {
        desk.with(|m| {
            run(m.link_key_envelope(
                &phone.account,
                &phone.device,
                &[7; 16],
                "desk",
                index,
                &[8; 32],
            ))
        })
        .unwrap()
    };
    let opens = |envelope: Vec<u8>| {
        matches!(
            phone.with(|m| run(m.receive(&envelope))),
            Ok(Received::Call { .. })
        )
    };
    assert!(opens(key(0)));
    let unknown = DeviceMismatch {
        extra: vec![desk.device.to_vec()],
        ..DeviceMismatch::default()
    };
    phone
        .with(|m| m.on_mismatch(&desk.account, &unknown))
        .unwrap();
    assert!(opens(key(1)));
    // Off the signed list it is gone, and its session with it.
    phone
        .with(|m| m.store.set_devices(&desk.account, 2, &[]))
        .unwrap();
    phone
        .with(|m| m.on_mismatch(&desk.account, &unknown))
        .unwrap();
    assert!(!opens(key(2)));
}
