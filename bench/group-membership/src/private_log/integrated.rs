//! One isolated flow through real MLS, registered roles, sealed sessions,
//! service admission, mailbox, encrypted client storage and the registry.
use super::*;
use songbird_api::{
    devices::Outcome,
    groups::{AddProofs, Groups},
    messages::SendStack,
};
use songbird_app_core::{
    crypto::{X25519Pair, pqxdh::Bundle, random, sha256},
    mls::{
        Policy, Roles, opportunistic,
        private::{self, Capabilities as Grants, Checkpoint, Invitation, Roster},
    },
    session::{Decrypted, Local, Prekeys, Sessions},
    store::Store,
};
use songbird_mailbox::{Mailbox as _, memory::MemoryMailbox};
use songbird_proto::{keys as prekey, private_group::welcome};
use songbird_send::{Directory, LiveDirectory, Pusher};
use songbird_types::{AccountId, DeviceId};
use std::sync::Arc;

struct Device {
    mls: Client,
    local: Local,
    prekeys: Prekeys,
    sessions: Sessions,
}
impl Device {
    fn new(index: usize) -> Self {
        let id = (index as u128).to_be_bytes();
        Self {
            mls: Client::new(index),
            local: Local {
                account: id,
                device: id,
                identity: X25519Pair::generate().unwrap(),
            },
            prekeys: Prekeys::default(),
            sessions: Sessions::default(),
        }
    }

    fn session(&mut self, peer: &mut Self) {
        let mut upload =
            prekey::Upload::decode(&peer.prekeys.upload(&peer.local, true, 1, 1).unwrap()).unwrap();
        peer.prekeys.uploaded();
        let reply = prekey::encode_bundles(&[prekey::Bundle {
            device: DeviceId::from_bytes(peer.local.device),
            identity: songbird_app_core::crypto::serialize_x25519(&peer.local.identity.public()),
            signed: upload.signed.unwrap(),
            one_time_ec: upload.one_time_ec.pop(),
            kem: upload.one_time_kem.pop().unwrap(),
            kem_one_time: true,
        }]);
        let bundle = Bundle::parse_all(&reply).unwrap().pop().unwrap();
        self.sessions
            .start(&self.local, peer.local.account, &bundle)
            .unwrap();
    }
    fn decrypt(&mut self, peer: &Self, body: &[u8]) -> Decrypted {
        let inner = Sessions::open(&self.local, body).unwrap();
        let plain = self
            .sessions
            .decrypt(
                &self.local,
                &mut self.prekeys,
                inner,
                Some(peer.local.identity.public()),
            )
            .unwrap();
        assert_eq!(plain.device, peer.local.device);
        plain
    }
    fn package(&self) -> KeyPackage {
        let c = &self.mls;
        KeyPackage::builder()
            .leaf_node_capabilities(opportunistic::capabilities())
            .build(
                GROUP_CIPHERSUITE,
                &c.provider,
                &c.signer,
                c.credential.clone(),
            )
            .unwrap()
            .key_package()
            .clone()
    }
}

// A fixed, verified directory for the three synthetic devices.
type DirectoryKeys = std::collections::BTreeMap<[u8; 16], Vec<u8>>;
fn resolve(keys: &DirectoryKeys) -> impl Fn(&[u8; 16], &[u8]) -> Option<AccountId> + '_ {
    |d, k| (keys.get(d)?.as_slice() == k).then_some(AccountId::from_bytes(*d))
}

fn registered(keys: &Grants, read: [u8; 16]) -> Keys {
    let [post, edit, add, members, admin] = keys.public();
    Keys {
        read: Keys::read_hash(&read),
        post,
        edit,
        add,
        members,
        admin,
    }
}

async fn mailbox(to: &Device, sealed: &[u8]) -> Vec<u8> {
    let d = DeviceId::from_bytes(to.local.device);
    let account = AccountId::from_bytes(to.local.account);
    let dir = Directory::from_accounts([(d, [3; 32], account)])
        .with_access([(account, songbird_send::directory::Access::OPEN)]);
    let mailbox = Arc::new(MemoryMailbox::new(4, 1));
    let path = SendStack {
        directory: Arc::new(LiveDirectory::from(dir)),
        mailbox: mailbox.clone(),
        router: songbird_router::LocalRouter::new(),
        push: Pusher::disabled(),
        metrics: Default::default(),
        policy: Default::default(),
    };
    let groups = Groups::new(&[8; 32]).unwrap();
    for _ in 0..2 {
        assert!(matches!(
            groups
                .private_welcome(&path, d, sealed, &AddProofs::default(), 10)
                .await,
            Outcome::Done
        ));
    }
    let rows = mailbox.fetch_after(&d, 0, 8).await.unwrap();
    assert_eq!(rows.len(), 1);
    let delivered = welcome(&rows[0].envelope).unwrap().to_vec();
    assert!(welcome(sealed).is_none());
    delivered
}

fn transfer(
    sender: &mut Device,
    from: &MlsGroup,
    recipient: &mut Device,
    to: &MlsGroup,
    keys: &Grants,
    dir: &DirectoryKeys,
) -> Grants {
    let sender_view = Roster::verify(from, resolve(dir)).unwrap();
    let sealed = sender_view
        .seal_grant(
            keys,
            &sender.local,
            &mut sender.sessions,
            recipient.local.device,
        )
        .unwrap();
    let message = recipient.decrypt(sender, &sealed);
    let view = Roster::verify(to, resolve(dir)).unwrap();
    let grants = view
        .receive_grant(&recipient.local, keys.public(), &message)
        .unwrap();
    assert!(grants.countersign(b"rotate").is_err());
    assert!(grants.sign(Class::Members, b"remove").is_err());
    assert!(grants.sign(Class::Add, b"add").is_ok());
    grants
}

async fn invite(
    reg: &Registry,
    sender: &mut Device,
    group: &mut MlsGroup,
    keys: &Grants,
    recipient: &mut Device,
    dir: &DirectoryKeys,
) -> (MlsGroup, Grants) {
    sender.session(recipient);
    let c = &sender.mls;
    let pos = reg
        .private_head(&G, &read(c, group))
        .await
        .unwrap()
        .unwrap()
        .position;
    group.set_aad(vec![VERSION, Class::Add.code()]);
    let (commit, w, _) = group
        .add_members(&c.provider, &c.signer, &[recipient.package()])
        .unwrap();
    let body = commit.tls_serialize_detached().unwrap();
    let change = Change {
        class: Class::Add,
        next: registered(keys, read(c, group)),
        body: &body,
    };
    let auth = keys
        .sign(Class::Add, &change.statement(&G, pos).unwrap())
        .unwrap();
    reg.private_commit(&G, pos, &change, &auth, None)
        .await
        .unwrap();
    group.merge_pending_commit(&c.provider).unwrap();
    let invitation = Invitation::Inline(w.tls_serialize_detached().unwrap().into())
        .encode()
        .unwrap();
    let sealed = sender
        .sessions
        .encrypt(
            &sender.local,
            &(recipient.local.account, recipient.local.device),
            &invitation,
        )
        .unwrap();
    let frame = mailbox(recipient, &sealed).await;
    let decrypted = recipient.decrypt(sender, &frame);
    let opened = Invitation::decode(&decrypted.plaintext)
        .unwrap()
        .resolve(None)
        .unwrap();
    let joined = join_opened(&recipient.mls, opened.to_vec());
    let head = reg
        .private_head(&G, &read(&recipient.mls, &joined))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(head.keys, change.next);
    let granted = transfer(sender, group, recipient, &joined, keys, dir);
    (joined, granted)
}

fn process(c: &Client, g: &mut MlsGroup, wire: &[u8]) -> ProcessedMessage {
    let m = MlsMessageIn::tls_deserialize_exact(wire)
        .unwrap()
        .try_into_protocol_message()
        .unwrap();
    g.process_message(&c.provider, m).unwrap()
}

#[tokio::test]
#[ignore = "requires isolated SurrealDB"]
async fn three_devices_recover_and_distribute_permissions() {
    let reg = registry().await;
    let (mut a, mut b, mut c) = (Device::new(1), Device::new(2), Device::new(3));
    let dir: DirectoryKeys = [&a, &b, &c]
        .into_iter()
        .map(|d| (d.local.device, d.mls.signer.public().to_vec()))
        .collect();
    use songbird_accounts::private_log::joins::{Link, requests};
    use songbird_proto::group_link::GroupLink;
    let invite_link = GroupLink {
        handle: *random::<16>().unwrap(),
        secret: *random::<32>().unwrap(),
    };
    let mut roles = Roles::new(AccountId::from_bytes(a.local.account), Policy::GROUP);
    roles.links.insert(
        invite_link.handle,
        private::joins::proof(&invite_link, false).unwrap(),
    );
    let mut ga = MlsGroup::new_with_group_id(
        &a.mls.provider,
        &a.mls.signer,
        &private::config(&roles).unwrap(),
        GroupId::from_slice(&G),
        a.mls.credential.clone(),
    )
    .unwrap();
    let admin = Grants::generate().unwrap();
    reg.new_private_group(&G, &registered(&admin, read(&a.mls, &ga)))
        .await
        .unwrap();
    let (mut gb, member) = invite(&reg, &mut a, &mut ga, &admin, &mut b, &dir).await;
    // Alice is offline while Bob sends the Welcome and only Carol's allowed keys.
    let (mut gc, carol) = invite(&reg, &mut b, &mut gb, &member, &mut c, &dir).await;
    let commit = reg
        .private_record(&G, 1, 2, &read(&a.mls, &ga))
        .await
        .unwrap()
        .unwrap();
    let before_add = Checkpoint {
        group: G,
        epoch: 1,
        seq: 1,
        rev: 1,
        read_hash: Keys::read_hash(&read(&a.mls, &ga)),
        public: admin.public(),
    };
    assert!(
        before_add
            .advance(&a.mls.provider, &commit, |_, _| None)
            .is_err()
    );
    // The test member signs an otherwise valid add with a mismatched read hash.
    let mut broken = commit.to_vec();
    broken[12..44].copy_from_slice(&[9; 32]);
    let invalid = Change {
        class: Class::Add,
        body: &broken[108..],
        next: Keys {
            read: [9; 32],
            ..registered(&admin, [0; 16])
        },
    };
    let signature = member
        .sign(
            Class::Add,
            &invalid
                .statement(
                    &G,
                    Position {
                        epoch: 1,
                        rev: 1,
                        seq: 1,
                    },
                )
                .unwrap(),
        )
        .unwrap();
    broken[44..108].copy_from_slice(&signature);
    assert!(
        before_add
            .advance(&a.mls.provider, &broken, resolve(&dir))
            .is_err()
    );
    let state = before_add
        .advance(&a.mls.provider, &commit, resolve(&dir))
        .unwrap();
    a.mls.provider = state.provider;
    ga = state.group;
    agree(&a.mls, &ga, &c.mls, &gc, 3);
    let good = read(&a.mls, &ga);
    let before = Checkpoint {
        group: G,
        epoch: 2,
        rev: 2,
        seq: 2,
        read_hash: Keys::read_hash(&good),
        public: admin.public(),
    };
    use private::delivery::{Delivery, Next};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("device.db");
    let key = random::<32>().unwrap();
    let store = Store::open(&path, &key).unwrap();
    before.save(&c.mls.provider, &store).unwrap();
    Roster::verify(&gc, resolve(&dir))
        .unwrap()
        .save_grant(&c.local, &carol, &store)
        .unwrap();
    let sender = Delivery::open(G, &store).unwrap();
    let id = sender
        .queue(&c.local, b"verified", 1, resolve(&dir))
        .unwrap();
    let Next::Send(first) = sender
        .next(&c.local, &c.mls.signer, 2, resolve(&dir))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(id, first.id);
    let auth = private::joins::auth(&invite_link).unwrap();
    let link = Link {
        handle: invite_link.handle,
        sha: sha256(&[auth.as_ref()]),
        max: 2,
        approval: false,
        expires: lifecycle::now() + 600,
    };
    reg.private_link(
        &G,
        2,
        &link,
        &admin.countersign(&link.statement(&G, 2)).unwrap(),
    )
    .await
    .unwrap();
    let waiting = vec![7; 512];
    reg.private_request(&link.handle, &auth, &waiting)
        .await
        .unwrap();
    let original = mistag(&reg, &b, &mut gb, &member).await;
    let observed = process(&a.mls, &mut ga, &original);
    assert!(
        Roster::verify(&ga, resolve(&dir))
            .unwrap()
            .authorize(Class::Add, &observed, resolve(&dir))
            .is_err()
    );
    let rotated = correct(&reg, &a, &mut ga, &admin, &good, &dir).await;
    let marker = reg.private_entry(&G, 2, 3, &good).await.unwrap().unwrap();
    let mut tampered = marker.to_vec();
    *tampered.last_mut().unwrap() ^= 1;
    assert!(before.repair(&tampered).is_err());
    let receipt = before.repair(&marker).unwrap();
    assert_eq!(receipt.original, sha256(&[&original]));
    assert_eq!(receipt.public, rotated.public());
    assert_eq!(receipt.through, 4);
    let access = read(&a.mls, &ga);
    let proof = rotated
        .sign(Class::Add, &requests(&G, receipt.rev, &access))
        .unwrap();
    assert_eq!(
        reg.private_requests(&G, receipt.rev, &access, &proof)
            .await
            .unwrap(),
        vec![waiting]
    );
    assert!(sender.apply(&tampered, resolve(&dir)).is_err());
    sender.apply(&marker, resolve(&dir)).unwrap();
    assert!(matches!(
        sender
            .next(&c.local, &c.mls.signer, 3, resolve(&dir))
            .unwrap(),
        Next::WaitingForGrant
    ));
    drop(store);

    let reopened = Store::open(&path, &key).unwrap();
    let loaded = Checkpoint::load(G, &reopened).unwrap();
    assert_eq!(loaded.checkpoint.seq, 4);
    assert!(
        loaded
            .checkpoint
            .advance(&loaded.provider, &marker, resolve(&dir))
            .is_err()
    );
    c.mls.provider = loaded.provider;
    gc = loaded.group;
    assert_eq!(receipt.read_hash, Keys::read_hash(&read(&c.mls, &gc)));
    agree(&a.mls, &ga, &c.mls, &gc, 2);
    assert!(
        reg.private_head(&G, &read(&b.mls, &gb))
            .await
            .unwrap()
            .is_none()
    );
    a.session(&mut c);
    let view = Roster::verify(&gc, resolve(&dir)).unwrap();
    assert!(
        view.load_grant(&c.local, rotated.public(), &reopened)
            .is_err()
    );
    let fresh = transfer(&mut a, &ga, &mut c, &gc, &rotated, &dir);
    view.save_grant(&c.local, &fresh, &reopened).unwrap();
    drop(fresh);
    drop(reopened);
    let store = Store::open(&path, &key).unwrap();
    let fresh = view
        .load_grant(&c.local, loaded.checkpoint.public, &store)
        .unwrap();
    assert!(fresh.countersign(b"admin").is_err());
    assert!(
        Roster::verify(&ga, resolve(&dir))
            .unwrap()
            .seal_grant(&rotated, &a.local, &mut a.sessions, b.local.device)
            .is_err()
    );
    let Next::Send(retry) = Delivery::open(G, &store)
        .unwrap()
        .next(&c.local, &c.mls.signer, 4, resolve(&dir))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(retry.id, id);
    assert_ne!(retry.wire, first.wire);
    let saved = Checkpoint::load(G, &store).unwrap();
    c.mls.provider = saved.provider;
    gc = saved.group;
    drop(store);
    post(
        &reg,
        (&c, &mut gc),
        &carol,
        &fresh,
        (&a, &mut ga),
        &dir,
        &retry,
    )
    .await;
    // Lose the HTTP acknowledgement. Reopen and send the identical write.
    let store = Store::open(&path, &key).unwrap();
    let sender = Delivery::open(G, &store).unwrap();
    let Next::Send(again) = sender
        .next(&c.local, &c.mls.signer, 5, resolve(&dir))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(again.wire, retry.wire);
    let pos = Position {
        epoch: again.epoch,
        rev: again.rev,
        seq: again.after,
    };
    assert_eq!(
        reg.private_post(&G, pos, &again.wire, &again.signature)
            .await
            .unwrap(),
        ResultOfWrite::Replay
    );
    let record = reg
        .private_record(&G, pos.epoch, 5, &read(&c.mls, &gc))
        .await
        .unwrap()
        .unwrap();
    sender.apply(&record, resolve(&dir)).unwrap();
    assert!(matches!(
        sender
            .next(&c.local, &c.mls.signer, 6, resolve(&dir))
            .unwrap(),
        Next::Idle
    ));
    assert!(sender.apply(&record, resolve(&dir)).is_err());
}

// A commit that declares an add but contains a removal. The log cannot see
// proposals, so honest devices must refuse it before advancing MLS state.
async fn mistag(r: &Registry, b: &Device, g: &mut MlsGroup, member: &Grants) -> Vec<u8> {
    let p = r
        .private_head(&G, &read(&b.mls, g))
        .await
        .unwrap()
        .unwrap()
        .position;
    g.set_aad(vec![VERSION, Class::Add.code()]);
    let (msg, _, _) = g
        .remove_members(&b.mls.provider, &b.mls.signer, &[LeafNodeIndex::new(2)])
        .unwrap();
    let body = msg.tls_serialize_detached().unwrap();
    let change = Change {
        class: Class::Add,
        next: registered(member, read(&b.mls, g)),
        body: &body,
    };
    let auth = member
        .sign(Class::Add, &change.statement(&G, p).unwrap())
        .unwrap();
    r.private_commit(&G, p, &change, &auth, None).await.unwrap();
    g.merge_pending_commit(&b.mls.provider).unwrap();
    let p = r
        .private_head(&G, &read(&b.mls, g))
        .await
        .unwrap()
        .unwrap()
        .position;
    g.set_aad(vec![VERSION, Class::Post.code()]);
    let post = g
        .create_message(&b.mls.provider, &b.mls.signer, b"quarantine this")
        .unwrap()
        .tls_serialize_detached()
        .unwrap();
    let input = statement(&G, p.epoch, p.rev, p.seq + 1, Class::Post, &post);
    r.private_post(&G, p, &post, &member.sign(Class::Post, &input).unwrap())
        .await
        .unwrap();
    body
}

async fn correct(
    r: &Registry,
    a: &Device,
    g: &mut MlsGroup,
    old: &Grants,
    good: &[u8; 16],
    dir: &DirectoryKeys,
) -> Grants {
    let t = r
        .private_repair_target(&G, 2, 3, good)
        .await
        .unwrap()
        .unwrap();
    let body = private::leaves::remove(
        g,
        &a.mls.provider,
        &a.mls.signer,
        &[LeafNodeIndex::new(1)],
        resolve(dir),
    )
    .unwrap();
    let new = Grants::generate().unwrap();
    let change = Change {
        class: Class::Members,
        next: registered(&new, read(&a.mls, g)),
        body: &body,
    };
    let input = t.statement(&G, &change).unwrap();
    let m = old.sign(Class::Members, &input).unwrap();
    let admin = old.countersign(&input).unwrap();
    for answer in [ResultOfWrite::Stored, ResultOfWrite::Replay] {
        assert_eq!(
            r.private_repair(&G, t, &change, &m, &admin).await.unwrap(),
            answer
        );
    }
    g.merge_pending_commit(&a.mls.provider).unwrap();
    new
}

async fn post(
    r: &Registry,
    sender: (&Device, &mut MlsGroup),
    old: &Grants,
    valid: &Grants,
    recipient: (&Device, &mut MlsGroup),
    dir: &DirectoryKeys,
    retry: &private::delivery::Attempt,
) {
    let (c, g) = sender;
    let (a, ga) = recipient;
    let p = r
        .private_head(&G, &read(&c.mls, g))
        .await
        .unwrap()
        .unwrap()
        .position;
    assert_eq!(p.seq, 4);
    use songbird_accounts::{private_log::wake, push_token};
    let (secret, public) = push_token::key_pair(&random::<32>().unwrap()).unwrap();
    let ctx = wake::context(&G, p.rev);
    let sealed = push_token::seal(
        &public,
        &ctx,
        &push_token::Registration::Fcm {
            token: "synthetic".into(),
        },
    )
    .unwrap();
    r.private_wake(&G, p.rev, &read(&a.mls, ga), &sealed)
        .await
        .unwrap();

    let wire = retry.wire.clone();
    let input = statement(&G, p.epoch, p.rev, p.seq + 1, Class::Post, &wire);
    assert!(
        r.private_post(&G, p, &wire, &old.sign(Class::Post, &input).unwrap())
            .await
            .is_err()
    );
    r.private_post(&G, p, &wire, &retry.signature)
        .await
        .unwrap();
    let handles = r.private_wakes(&G, p.rev).await.unwrap();
    assert_eq!(handles.len(), 1);
    assert_eq!(
        songbird_push::private_wake::dispatch(&secret, &ctx, &handles[0], &Sink, &Sink, &Sink)
            .await,
        songbird_push_providers::Outcome::Delivered
    );
    let record = r
        .private_record(&G, p.epoch, 5, &read(&a.mls, ga))
        .await
        .unwrap()
        .unwrap();
    let prev = Checkpoint {
        group: G,
        epoch: p.epoch,
        seq: p.seq,
        rev: p.rev,
        public: valid.public(),
        read_hash: Keys::read_hash(&read(&a.mls, ga)),
    };
    let store = Store::memory(&random::<32>().unwrap()).unwrap();
    prev.save(&a.mls.provider, &store).unwrap();
    let receiver = private::delivery::Delivery::open(G, &store).unwrap();
    receiver.apply(&record, resolve(dir)).unwrap();
    assert!(receiver.apply(&record, resolve(dir)).is_err());
    assert_eq!(
        receiver
            .message(c.local.device, retry.id)
            .unwrap()
            .unwrap()
            .as_slice(),
        b"verified"
    );
    assert_eq!(Checkpoint::load(G, &store).unwrap().checkpoint.seq, 5);

    // Another valid ciphertext for the same logical post in the next slot.
    // The first event must remain intact while the verified cursor advances.
    for (slot, class, plain) in [
        (
            6,
            Class::Post,
            [b"PG1D".as_slice(), &retry.id, b"replay"].concat(),
        ),
        (7, Class::Edit, b"settings".to_vec()),
    ] {
        g.set_aad(vec![VERSION, class.code()]);
        let body = g
            .create_message(&c.mls.provider, &c.mls.signer, &plain)
            .unwrap()
            .tls_serialize_detached()
            .unwrap();
        let sig = valid
            .sign(class, &statement(&G, p.epoch, p.rev, slot, class, &body))
            .unwrap();
        let tag = if class == Class::Post {
            songbird_proto::private_group::POST_RECORD
        } else {
            songbird_proto::private_group::EDIT_RECORD
        };
        let raw = [tag.as_slice(), &sig, &body].concat();
        receiver.apply(&raw, resolve(dir)).unwrap();
    }
    assert_eq!(
        receiver
            .message(c.local.device, retry.id)
            .unwrap()
            .unwrap()
            .as_slice(),
        b"verified"
    );
    assert_eq!(receiver.edit(7).unwrap().unwrap().as_slice(), b"settings");
    assert_eq!(Checkpoint::load(G, &store).unwrap().checkpoint.seq, 7);
}

struct Sink;
impl songbird_push_providers::Provider for Sink {
    async fn send(&self, t: &songbird_push_providers::Target) -> songbird_push_providers::Outcome {
        assert_eq!(
            t,
            &songbird_push_providers::Target::Fcm {
                token: "synthetic".into()
            }
        );
        songbird_push_providers::Outcome::Delivered
    }
}

mod large {
    use super::*;
    use songbird_app_core::{Error, Result, messenger::Net};
    use songbird_proto::frame::{SendHints, SendStatus};
    use std::cell::RefCell;

    // The transport double accepts an opaque upload and exactly one verified fetch.
    #[derive(Default)]
    pub(super) struct Objects(RefCell<Vec<u8>>);
    impl Net for Objects {
        async fn api(&self, method: &str, path: &str, body: Vec<u8>) -> Result<(u16, Vec<u8>)> {
            assert_eq!((method, path), ("POST", "/v1/attachments"));
            let body = String::from_utf8(body).unwrap();
            assert!(body.contains("\"fetches\":1"));
            assert!(!body.contains("group"));
            Ok((
                201,
                format!(
                    r#"{{"id":"{}","part_size":4194304,"parts":1}}"#,
                    "aa".repeat(32)
                )
                .into_bytes(),
            ))
        }
        async fn upload(&self, method: &str, path: &str, body: Vec<u8>) -> Result<(u16, Vec<u8>)> {
            assert_eq!(method, "PUT");
            assert_eq!(path, format!("/v1/attachments/{}", "aa".repeat(32)));
            *self.0.borrow_mut() = body;
            Ok((201, vec![]))
        }
        async fn fetch(&self, path: &str) -> Result<(u16, Vec<u8>, Option<String>)> {
            assert_eq!(path, format!("/v1/attachments/{}", "aa".repeat(32)));
            Ok((200, self.0.borrow().clone(), None))
        }
        async fn fetch_post(&self, path: &str) -> Result<u16> {
            assert!(path.ends_with("/fetched"));
            self.0.borrow_mut().clear();
            Ok(204)
        }
        async fn ephemeral(&self, _: [u8; 16], _: Vec<u8>) -> Result<()> {
            Err(Error::Network)
        }
        async fn attention(&self, _: [u8; 16], _: Vec<u8>) -> Result<()> {
            Err(Error::Network)
        }
        async fn send(
            &self,
            _: [u8; 16],
            _: SendHints,
            _: Vec<([u8; 16], Vec<u8>)>,
        ) -> Result<SendStatus> {
            Err(Error::Network)
        }
    }

    #[tokio::test]
    async fn private_welcome_through_object_grant_and_reserved_mailbox() {
        let mut a = Device::new(1);
        let mut b = Device::new(2);
        let roles = Roles::new(AccountId::from_bytes(a.local.account), Policy::GROUP);
        let mut g = MlsGroup::new_with_group_id(
            &a.mls.provider,
            &a.mls.signer,
            &private::config(&roles).unwrap(),
            GroupId::from_slice(&G),
            a.mls.credential.clone(),
        )
        .unwrap();
        let initial: Vec<_> = (3..=128).map(|i| Device::new(i).package()).collect();
        g.add_members(&a.mls.provider, &a.mls.signer, &initial)
            .unwrap();
        g.merge_pending_commit(&a.mls.provider).unwrap();
        let (_, w, _) = g
            .add_members(&a.mls.provider, &a.mls.signer, &[b.package()])
            .unwrap();
        g.merge_pending_commit(&a.mls.provider).unwrap();
        let raw = w.tls_serialize_detached().unwrap();
        let net = Objects::default();
        let invitation = Invitation::prepare(&net, &raw).await.unwrap();
        assert!(matches!(invitation, Invitation::Remote(_)));
        a.session(&mut b);
        let sealed = a
            .sessions
            .encrypt(
                &a.local,
                &(b.local.account, b.local.device),
                &invitation.encode().unwrap(),
            )
            .unwrap();
        let packet = mailbox(&b, &sealed).await;
        let decrypted = b.decrypt(&a, &packet);
        let invitation = Invitation::decode(&decrypted.plaintext).unwrap();
        net.0.borrow_mut()[0] ^= 1;
        assert!(invitation.download(&net).await.is_err());
        assert!(!net.0.borrow().is_empty());
        net.0.borrow_mut()[0] ^= 1;
        let opened = invitation.download(&net).await.unwrap();
        assert!(net.0.borrow().is_empty());
        let joined = join_opened(&b.mls, opened.to_vec());
        agree(&a.mls, &g, &b.mls, &joined, 128);
    }
}

struct Transport<'a>(&'a Registry);
impl private::transport::Exchange for Transport<'_> {
    async fn exchange(&self, bytes: Vec<u8>) -> songbird_app_core::Result<(u16, Vec<u8>)> {
        Ok(
            match self
                .0
                .private_rpc(&bytes, |c| {
                    Some(native::franker().stamp(c, native::STAMP_MS, &[0; 16], &[0; 16]))
                })
                .await
                .unwrap()
            {
                Some(data) => (200, data),
                None => (204, Vec::new()),
            },
        )
    }
}

#[tokio::test]
#[ignore = "requires isolated SurrealDB"]
async fn expansion_requires_consent_bound_to_the_new_branch() {
    use private::delivery::{Delivery, Next};
    let reg = registry().await;
    let (mut a, mut b, mut c) = (Device::new(1), Device::new(2), Device::new(3));
    let dir: DirectoryKeys = [&a, &b, &c]
        .into_iter()
        .map(|d| (d.local.device, d.mls.signer.public().to_vec()))
        .collect();
    let roles = Roles::new(AccountId::from_bytes(a.local.account), Policy::GROUP);
    let mut ga = MlsGroup::new_with_group_id(
        &a.mls.provider,
        &a.mls.signer,
        &private::config(&roles).unwrap(),
        GroupId::from_slice(&G),
        a.mls.credential.clone(),
    )
    .unwrap();
    let admin = Grants::generate().unwrap();
    let bridge = Transport(&reg);
    let net = private::transport::Log(&bridge);
    net.create(G, Keys::read_hash(&read(&a.mls, &ga)), &admin)
        .await
        .unwrap();
    let (mut gb, member) = invite(&reg, &mut a, &mut ga, &admin, &mut b, &dir).await;
    let store = Store::memory(&random::<32>().unwrap()).unwrap();
    let cp = Checkpoint {
        group: G,
        epoch: 1,
        rev: 1,
        seq: 1,
        read_hash: Keys::read_hash(&read(&a.mls, &ga)),
        public: admin.public(),
    };
    cp.save(&a.mls.provider, &store).unwrap();
    let delivery = Delivery::open(G, &store).unwrap();
    let id = delivery
        .queue(&a.local, b"before add", 1, resolve(&dir))
        .unwrap();
    invite(&reg, &mut b, &mut gb, &member, &mut c, &dir).await;

    let Next::Review {
        id: pending,
        branch,
    } = delivery
        .sync(&net, &a.local, &a.mls.signer, 2, resolve(&dir))
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(id, pending);
    assert!(
        delivery
            .confirm_retry(&a.local, id, cp.read_hash, resolve(&dir))
            .is_err()
    );
    let state = Checkpoint::load(G, &store).unwrap();
    assert_eq!(state.checkpoint.seq, 2);
    Roster::verify(&state.group, resolve(&dir))
        .unwrap()
        .save_grant(&a.local, &admin, &store)
        .unwrap();
    delivery
        .confirm_retry(&a.local, id, branch, resolve(&dir))
        .unwrap();
    assert!(matches!(
        delivery
            .sync(&net, &a.local, &a.mls.signer, 3, resolve(&dir))
            .await
            .unwrap(),
        Next::Idle
    ));
    assert_eq!(Checkpoint::load(G, &store).unwrap().checkpoint.seq, 3);
    let expired = delivery
        .queue(&a.local, b"expire", 4, resolve(&dir))
        .unwrap();
    assert!(
        matches!(delivery.next(&a.local,&a.mls.signer,4+30*86400,resolve(&dir)).unwrap(),Next::Expired(x) if x==expired)
    );
    delivery.dismiss_expired(expired).unwrap();
    assert!(matches!(
        delivery
            .next(&a.local, &a.mls.signer, 5, resolve(&dir))
            .unwrap(),
        Next::Idle
    ));
}
mod lifecycle;

#[tokio::test]
#[ignore = "requires isolated SurrealDB"]
async fn fresh_group_recovers_create_and_add_then_exchanges_posts() {
    use private::{
        bootstrap::Start,
        delivery::{Delivery, Next},
        transport::Log,
    };
    let r = registry().await;
    let (mut a, mut b) = (Device::new(1), Device::new(2));
    use private::{
        directory::{Directory as Pins, extensions},
        enroll,
    };
    let mut pins = Pins::own(&a.local, &a.mls.signer).unwrap();
    let c = Device::new(3);
    let packages = [&b, &c].map(|peer| {
        let package = KeyPackage::builder()
            .leaf_node_capabilities(opportunistic::capabilities())
            .key_package_extensions(extensions(&peer.local, &peer.mls.signer).unwrap())
            .build(
                GROUP_CIPHERSUITE,
                &peer.mls.provider,
                &peer.mls.signer,
                peer.mls.credential.clone(),
            )
            .unwrap()
            .key_package()
            .clone();
        pins.add(&peer.local.account, &peer.local.identity.public(), &package)
            .unwrap();
        package
    });
    let dir = |d: &[u8; 16], k: &[u8]| pins.resolve(d, k);
    let trusted = [
        (a.local.device, a.local.identity.public()),
        (b.local.device, b.local.identity.public()),
        (c.local.device, c.local.identity.public()),
    ];
    let lookup = |account: &[u8; 16], d: &[u8; 16]| {
        trusted
            .iter()
            .find(|(device, _)| device == d && d == account)
            .map(|(_, key)| *key)
    };
    let local = Store::memory(&random::<32>().unwrap()).unwrap();
    let receiver = Store::memory(&random::<32>().unwrap()).unwrap();
    let transport = Transport(&r);
    let net = Log(&transport);

    assert!(Start::prepare(&local, G, &a.local, &a.mls.signer, &packages, |_, _| None).is_err());
    Start::prepare(&local, G, &a.local, &a.mls.signer, &packages, dir).unwrap();
    assert!(Start::prepare(&local, G, &a.local, &a.mls.signer, &packages, dir).is_err());
    assert!(Checkpoint::load(G, &local).is_err());
    let mut start = Start::load(&local, G).unwrap();
    let envelope = start.publish(&net, &a.local, dir).await.unwrap();
    drop(start);
    let mut start = Start::load(&local, G).unwrap();
    assert_eq!(
        *envelope,
        *start.publish(&net, &a.local, dir).await.unwrap()
    );
    start.activate(&local, &a.local, dir).unwrap();
    assert!(r.legacy_groups_empty().await.unwrap());
    let active = Checkpoint::load(G, &local).unwrap();
    let body = enroll::packet(
        &active,
        &local,
        &a.local,
        &pins,
        b.local.device,
        &envelope,
        "Test group",
    )
    .unwrap();
    a.session(&mut b);
    let native = Store::memory(&random::<32>().unwrap()).unwrap();
    native.save_local(&b.local).unwrap();
    native.save_prekeys(&b.prekeys).unwrap();
    native
        .put_secret("mls_signer", b.mls.signer.seed())
        .unwrap();
    native
        .put_secret("mls_state", &b.mls.provider.snapshot().unwrap())
        .unwrap();
    // This offline recipient already knows its own device. Only the
    // unknown third account must wait for the user's key review.
    native.pin_account(&b.local.account, &[13; 32]).unwrap();
    native
        .set_devices(
            &b.local.account,
            1,
            &[(b.local.device, b.local.identity.public())],
        )
        .unwrap();
    native.pin_account(&a.local.account, &[11; 32]).unwrap();
    native
        .set_devices(
            &a.local.account,
            1,
            &[(a.local.device, a.local.identity.public())],
        )
        .unwrap();
    let mut trial = a.sessions.clone();
    let invitation = Invitation::Inline(body.clone()).encode().unwrap();
    let sealed = trial
        .encrypt(&a.local, &(b.local.account, b.local.device), &invitation)
        .unwrap();
    let frame = [songbird_proto::private_group::WELCOME.as_slice(), &sealed].concat();
    use songbird_app_core::messenger::{Messenger, Received};
    let mut app = Messenger::open(native, large::Objects::default(), None).unwrap();
    let mut broken = frame.clone();
    *broken.last_mut().unwrap() ^= 1;
    assert!(matches!(
        app.receive(&broken).await.unwrap(),
        Received::Nothing
    ));
    assert!(!app.is_group(&G));
    // The third device is unknown. A sealed invitation must survive
    // restart, without accepting the unverified roster or fetching it.
    assert!(matches!(
        app.receive(&frame).await.unwrap(),
        Received::Nothing
    ));
    assert!(!app.is_group(&G));
    let mut app = Messenger::open(app.store, large::Objects::default(), None).unwrap();
    assert!(app.retry_private_invitations().unwrap().is_empty());
    assert!(!app.is_group(&G));
    app.store.pin_account(&c.local.account, &[12; 32]).unwrap();
    app.store
        .set_devices(
            &c.local.account,
            1,
            &[(c.local.device, c.local.identity.public())],
        )
        .unwrap();
    assert_eq!(app.retry_private_invitations().unwrap(), vec![G]);
    assert!(app.retry_private_invitations().unwrap().is_empty());
    assert!(app.is_group(&G));
    assert!(matches!(
        app.receive(&frame).await.unwrap(),
        Received::Nothing
    ));
    assert_eq!(app.group_title(&G).unwrap(), "Test group");
    let msg = a
        .sessions
        .encrypt(&a.local, &(b.local.account, b.local.device), &body)
        .unwrap();
    let welcome = mailbox(&b, &msg).await;
    let mut decrypted = b.decrypt(&a, &welcome);
    let join = |msg: &Decrypted, provider: &mut songbird_app_core::mls::DeviceProvider| {
        enroll::accept(&receiver, provider, &b.local, &b.mls.signer, msg, lookup)
    };
    decrypted.device = b.local.device;
    assert!(join(&decrypted, &mut b.mls.provider).is_err());
    decrypted.device = a.local.device;
    assert!(
        enroll::accept(
            &receiver,
            &mut b.mls.provider,
            &b.local,
            &b.mls.signer,
            &decrypted,
            |_, _| None
        )
        .is_err()
    );
    let last = decrypted.plaintext.len() - 1;
    decrypted.plaintext[last] ^= 1;
    assert!(join(&decrypted, &mut b.mls.provider).is_err());
    decrypted.plaintext[last] ^= 1;
    assert!(Checkpoint::load(G, &receiver).is_err());
    assert_eq!(join(&decrypted, &mut b.mls.provider).unwrap(), G);
    assert!(join(&decrypted, &mut b.mls.provider).is_err());
    let received = enroll::load(&receiver, G, lookup).unwrap();
    let dir = |d: &[u8; 16], k: &[u8]| received.resolve(d, k);
    let send = Delivery::open(G, &receiver).unwrap();
    let id = send.queue(&b.local, b"first", 1, dir).unwrap();
    assert!(matches!(
        send.sync(&net, &b.local, &b.mls.signer, 2, dir)
            .await
            .unwrap(),
        Next::Idle
    ));
    let recv = Delivery::open(G, &local).unwrap();
    assert!(matches!(
        recv.sync(&net, &a.local, &a.mls.signer, 3, dir)
            .await
            .unwrap(),
        Next::Idle
    ));
    assert_eq!(
        recv.message(b.local.device, id)
            .unwrap()
            .unwrap()
            .as_slice(),
        b"first"
    );
}

mod native {
    use super::*;
    use songbird_app_core::{
        Error, Result,
        messenger::{DeviceList, Messenger, Net, Received},
    };
    use songbird_proto::{
        frame::{SendHints, SendStatus},
        private_group::{WELCOME, rpc},
    };
    use std::cell::RefCell;
    pub(super) const STAMP_MS: u64 = 1_800_000_000_000;
    pub(super) fn franker() -> songbird_send::Franker {
        songbird_send::Franker::from_secret(&[42; 32]).unwrap()
    }
    fn check_report(body: &[u8]) {
        use songbird_api::reports::{Verdict, verify};
        use songbird_proto::report::Report;
        let keys = songbird_send::Frankers {
            current: franker(),
            previous: vec![],
        };
        let mut report = Report::decode(body).unwrap();
        assert_eq!(report.sender, 1u128.to_be_bytes());
        assert_eq!(report.stamp.stamped_at_ms, STAMP_MS);
        let check =
            |r: &Report| verify(&keys, r, &2u128.to_be_bytes(), STAMP_MS + 1000, 86_400_000);
        let expected = Verdict {
            sender_attested: false,
            group: true,
        };
        assert_eq!(check(&report).unwrap(), expected);
        report.sender = [6; 16];
        assert_eq!(check(&report).unwrap(), expected);
        report.content[0] ^= 1;
        assert!(check(&report).is_err());
    }
    #[derive(Copy, Clone, Default, PartialEq, Eq)]
    enum Outage {
        #[default]
        Online,
        CompetingPost,
        Maintenance,
        BeforePost,
        AfterPost,
    }
    struct Bridge<'a> {
        reads: std::cell::Cell<(usize, usize)>,
        race: &'a RefCell<Option<Vec<u8>>>,
        outage: &'a std::cell::Cell<Outage>,
        reg: &'a Registry,
        sender: &'a Device,
        recipient: &'a Device,
        packages: Vec<u8>,
        list: Vec<u8>,
        sent: &'a RefCell<Vec<Vec<u8>>>,
    }
    impl Net for Bridge<'_> {
        fn defers_proofs(&self) -> bool {
            true
        }
        async fn private_log(&self, bytes: Vec<u8>) -> Result<(u16, Vec<u8>)> {
            let f = rpc::Frame::parse(&bytes).unwrap();
            if f.kind == rpc::RECORD {
                let (count, n) = self.reads.get();
                self.reads.set((count + 1, n + bytes.len()));
            }
            if f.kind == rpc::MEMBERS {
                let pending = self.race.take();
                if let Some(first) = pending {
                    assert_eq!(
                        self.reg
                            .private_rpc(&first, |c| Some(
                                franker().stamp(c, STAMP_MS, &[0; 16], &[0; 16])
                            ))
                            .await
                            .unwrap(),
                        Some(Vec::new())
                    );
                    assert!(self.reg.private_rpc(&bytes, |_| None).await.is_err());
                    return Ok((409, vec![]));
                }
            }
            if f.kind == rpc::POST && self.outage.get() == Outage::CompetingPost {
                self.race.replace(Some(bytes));
                return Err(Error::Network);
            }
            if f.kind == rpc::POST && self.outage.get() != Outage::Online {
                if self.outage.get() == Outage::AfterPost {
                    assert_eq!(
                        self.reg
                            .private_rpc(&bytes, |c| Some(
                                franker().stamp(c, STAMP_MS, &[0; 16], &[0; 16])
                            ))
                            .await
                            .unwrap(),
                        Some(vec![])
                    );
                }
                return Err(Error::Network);
            }
            if f.kind == rpc::POST {
                // Refuse to write without a receipt. A retried write with a
                // different clock must keep the original stamp and slot.
                assert!(self.reg.private_rpc(&bytes, |_| None).await.is_err());
                for at in [STAMP_MS, STAMP_MS + 10] {
                    assert_eq!(
                        self.reg
                            .private_rpc(&bytes, |c| Some(
                                franker().stamp(c, at, &[0; 16], &[0; 16])
                            ))
                            .await
                            .unwrap(),
                        Some(Vec::new())
                    );
                }
                return Ok((200, vec![]));
            }
            if f.kind == rpc::WELCOME {
                if self.outage.get() == Outage::Maintenance {
                    let dest = if f.target == self.sender.local.device {
                        self.sender
                    } else {
                        self.recipient
                    };
                    assert_eq!(f.target, dest.local.device);
                    let frame = mailbox(dest, f.payload.strip_prefix(&[0, 0]).unwrap()).await;
                    self.sent.borrow_mut().push(frame);
                    return Ok((204, vec![]));
                }
                assert_eq!(f.target, self.recipient.local.device);
                let sealed = f.payload.strip_prefix(&[0, 0]).unwrap();
                let delivered = mailbox(self.recipient, sealed).await;
                self.sent.borrow_mut().push(delivered);
                if matches!(self.sent.borrow().len(), 1 | 3 | 4) {
                    return Err(Error::Network);
                }
                return Ok((204, vec![]));
            }
            private::transport::Exchange::exchange(&Transport(self.reg), bytes).await
        }
        async fn api(&self, method: &str, path: &str, body: Vec<u8>) -> Result<(u16, Vec<u8>)> {
            assert_eq!(method, "POST");
            match path {
                "/v1/reports" => {
                    check_report(&body);
                    Ok((204, vec![]))
                }
                "/v1/keypackages/fetch" => Ok((200, self.packages.clone())),
                "/v1/devices/list/fetch" => Ok((200, self.list.clone())),
                _ => panic!("unexpected signed operation"),
            }
        }
        async fn upload(&self, _: &str, _: &str, _: Vec<u8>) -> Result<(u16, Vec<u8>)> {
            Err(Error::Network)
        }
        async fn fetch(&self, _: &str) -> Result<(u16, Vec<u8>, Option<String>)> {
            Err(Error::Network)
        }
        async fn fetch_post(&self, _: &str) -> Result<u16> {
            Err(Error::Network)
        }
        async fn ephemeral(&self, _: [u8; 16], _: Vec<u8>) -> Result<()> {
            Err(Error::Network)
        }
        async fn attention(&self, _: [u8; 16], _: Vec<u8>) -> Result<()> {
            Err(Error::Network)
        }
        async fn send(
            &self,
            _: [u8; 16],
            _: SendHints,
            _: Vec<([u8; 16], Vec<u8>)>,
        ) -> Result<SendStatus> {
            Err(Error::Network)
        }
    }
    fn package_for(b: &Device) -> Vec<u8> {
        KeyPackage::builder()
            .leaf_node_capabilities(opportunistic::capabilities())
            .key_package_extensions(
                private::directory::extensions(&b.local, &b.mls.signer).unwrap(),
            )
            .build(
                GROUP_CIPHERSUITE,
                &b.mls.provider,
                &b.mls.signer,
                b.mls.credential.clone(),
            )
            .unwrap()
            .key_package()
            .tls_serialize_detached()
            .unwrap()
    }

    #[tokio::test]
    #[ignore = "requires isolated SurrealDB"]
    async fn foreground_cost_across_private_groups() {
        let reg = registry().await;
        let (mut a, mut b) = (Device::new(1), Device::new(2));
        let sent = RefCell::new(vec![]);
        a.session(&mut b);
        let key = role(13);
        let list = DeviceList {
            version: 1,
            devices: vec![(b.local.device, [11; 32], b.local.identity.public(), true)],
        }
        .sign(&b.local.account, &key)
        .unwrap();
        let outage = std::cell::Cell::new(Outage::Maintenance);
        let race = RefCell::new(None);
        let net = || {
            let package = package_for(&b);
            Bridge {
                race: &race,
                outage: &outage,
                reg: &reg,
                sender: &a,
                recipient: &b,
                sent: &sent,
                list: list.clone(),
                reads: std::cell::Cell::default(),
                packages: [
                    &[1, 1][..],
                    &b.local.device,
                    &[0],
                    &u16::try_from(package.len()).unwrap().to_be_bytes(),
                    &package,
                ]
                .concat(),
            }
        };
        let mut store = Store::memory(&random::<32>().unwrap()).unwrap();
        store.save_local(&a.local).unwrap();
        store
            .pin_account(
                &b.local.account,
                &key.public_key().as_ref().try_into().unwrap(),
            )
            .unwrap();
        store
            .save_sessions(&a.sessions, &(b.local.account, b.local.device))
            .unwrap();
        let mut alice = Messenger::open(store, net(), None).unwrap();
        for n in 1..=64u8 {
            if n > 1 {
                alice = Messenger::open(alice.store, net(), None).unwrap();
            }
            alice
                .create_private_group([n; 16], "Synthetic", &[b.local.account])
                .await
                .unwrap();
            if !matches!(n, 1 | 8 | 32 | 64) {
                continue;
            }
            let ids = alice.private_group_ids().unwrap();
            assert_eq!(ids.len(), usize::from(n));
            for g in &ids {
                alice.refresh_private_group(*g).await.unwrap();
            }
            alice.net().reads.set((0, 0));
            let start = std::time::Instant::now();
            let mut timings = vec![];
            for _ in 0..5 {
                for g in &ids {
                    let before = std::time::Instant::now();
                    assert!(!alice.refresh_private_group(*g).await.unwrap());
                    timings.push(before.elapsed().as_micros());
                }
            }
            let us = start.elapsed().as_micros() / 5;
            timings.sort_unstable();
            let (reads, bytes) = alice.net().reads.get();
            assert_eq!((reads, bytes), (5 * ids.len(), 250 * ids.len()));
            eprintln!(
                "idle groups={n} sweep_us={us} p95_read_us={} reads={} body_bytes={}",
                timings[timings.len() * 95 / 100],
                reads / 5,
                bytes / 5
            );
        }
    }

    #[tokio::test]
    #[ignore = "requires isolated SurrealDB"]
    async fn fresh_group_native_retries_exact_welcome_after_reopen() {
        let reg = registry().await;
        let (mut a, mut b) = (Device::new(1), Device::new(2));
        let sent = RefCell::new(vec![]);
        a.session(&mut b);
        let package = package_for(&b);
        let key = role(13);
        let list = DeviceList {
            version: 1,
            devices: vec![(b.local.device, [11; 32], b.local.identity.public(), true)],
        }
        .sign(&b.local.account, &key)
        .unwrap();
        let outage = std::cell::Cell::default();
        let race = RefCell::new(None);
        let net = || Bridge {
            reads: std::cell::Cell::default(),
            race: &race,
            outage: &outage,
            reg: &reg,
            sender: &a,
            recipient: &b,
            sent: &sent,
            list: list.clone(),
            packages: [
                &[1, 1][..],
                &b.local.device,
                &[0],
                &u16::try_from(package.len()).unwrap().to_be_bytes(),
                &package,
            ]
            .concat(),
        };
        let mut store = Store::memory(&random::<32>().unwrap()).unwrap();
        store.save_local(&a.local).unwrap();
        store
            .pin_account(
                &b.local.account,
                &key.public_key().as_ref().try_into().unwrap(),
            )
            .unwrap();
        store
            .save_sessions(&a.sessions, &(b.local.account, b.local.device))
            .unwrap();
        let mut alice = Messenger::open(store, net(), None).unwrap();
        // The group was created. Only the first Welcome acknowledgement
        // was lost, so the caller sees one group with a pending invitation.
        alice
            .create_private_group(G, "Private", &[b.local.account])
            .await
            .unwrap();
        assert_eq!(sent.borrow().len(), 1);
        assert_eq!(alice.private_group_ids().unwrap(), [G]);
        assert!(alice.private_invitations_pending(G).unwrap());
        let mut alice = Messenger::open(alice.store, net(), None).unwrap();
        assert!(alice.private_invitations_pending(G).unwrap());
        assert!(alice.outbox_waits().unwrap());
        alice.flush_queued().await.unwrap();
        assert!(!alice.outbox_waits().unwrap());
        assert!(!alice.private_invitations_pending(G).unwrap());
        alice.resume_private_group(G).await.unwrap();
        assert_eq!(alice.private_group_ids().unwrap(), [G]);
        assert_eq!(sent.borrow().len(), 2);
        assert!(sent.borrow()[0] == sent.borrow()[1]);
        assert_eq!(alice.group_title(&G).unwrap(), "Private");
        let store = Store::memory(&random::<32>().unwrap()).unwrap();
        store.save_local(&b.local).unwrap();
        store.save_prekeys(&b.prekeys).unwrap();
        store.put_secret("mls_signer", b.mls.signer.seed()).unwrap();
        store
            .put_secret("mls_state", &b.mls.provider.snapshot().unwrap())
            .unwrap();
        store.pin_account(&a.local.account, &[11; 32]).unwrap();
        store
            .set_devices(
                &a.local.account,
                1,
                &[(a.local.device, a.local.identity.public())],
            )
            .unwrap();
        // An already linked recipient knows its own account key, but has
        // not fetched the signed device list yet.
        store
            .pin_account(
                &b.local.account,
                &key.public_key().as_ref().try_into().unwrap(),
            )
            .unwrap();
        let mut bob = Messenger::open(store, net(), None).unwrap();
        let frame = [WELCOME.as_slice(), &sent.borrow()[0]].concat();
        assert!(
            matches!(bob.receive(&frame).await.unwrap(),Received::GroupUpdated{group,title} if group==G && title=="Private")
        );
        assert_eq!(
            bob.store.devices(&b.local.account).unwrap(),
            vec![(b.local.device, b.local.identity.public())]
        );
        assert_eq!(
            bob.group_accounts(&G).unwrap().unwrap(),
            vec![a.local.account, b.local.account]
        );
        assert_eq!(
            bob.group_kind(&G).unwrap().2,
            songbird_groups::roles::Role::Member
        );
        assert!(alice.in_group(&G).unwrap());
        let id = alice.send_group_text(&G, "hello").await.unwrap();
        assert_eq!(
            alice
                .store
                .message(&a.local.account, &id)
                .unwrap()
                .unwrap()
                .status,
            songbird_app_core::store::Status::Sent
        );
        bob.sync_private_group(G).await.unwrap();
        let mut bob = Messenger::open(bob.store, net(), None).unwrap();
        bob.sync_private_group(G).await.unwrap();
        let row = bob.store.message(&a.local.account, &id).unwrap().unwrap();
        assert_eq!(row.text, "hello");
        assert_eq!(
            bob.report_group(&G, songbird_proto::report::Reason::Spam.code(), 1)
                .await
                .unwrap(),
            1
        );
        assert_eq!(row.chat, G);
        assert_eq!(bob.store.chats().unwrap()[0].unread, 1);
        let reply = bob.send_group_text(&G, "back").await.unwrap();
        alice.sync_private_group(G).await.unwrap();
        assert_eq!(
            alice
                .store
                .message(&b.local.account, &reply)
                .unwrap()
                .unwrap()
                .text,
            "back"
        );
        expiry_and_cancellation(&mut alice, &mut bob, &outage).await;
        bob = refresh_cycle(&mut alice, bob, net(), &sent).await;
        outage.set(Outage::CompetingPost);
        bob.send_group_text(&G, "wins same slot").await.unwrap();
        assert!(race.borrow().is_some());
        outage.set(Outage::Online);
        interrupted_promotion(alice, bob, &b, &sent, net()).await;
        assert!(race.borrow().is_none());
        assert!(reg.legacy_groups_empty().await.unwrap());
    }

    fn age_leaves(store: &Store, days: u64) {
        let key = format!("pg1-age-{:032x}", u128::from_be_bytes(G));
        let mut ages = store.secret(&key).unwrap().unwrap();
        let past = u64::from_be_bytes(ages[..8].try_into().unwrap()) - days * 86400;
        ages[..8].copy_from_slice(&past.to_be_bytes());
        for row in ages[18..].as_chunks_mut::<40>().0 {
            row[32..].copy_from_slice(&past.to_be_bytes());
        }
        store.put_secret(&key, &ages).unwrap();
    }
    async fn refresh_cycle<'a>(
        alice: &mut Messenger<Bridge<'a>>,
        mut bob: Messenger<Bridge<'a>>,
        net: Bridge<'a>,
        sent: &RefCell<Vec<Vec<u8>>>,
    ) -> Messenger<Bridge<'a>> {
        let outage = net.outage;
        let receive = || [WELCOME.as_slice(), &sent.borrow_mut().pop().unwrap()].concat();
        bob.refresh_private_group(G).await.unwrap();
        age_leaves(&bob.store, 30);
        outage.set(Outage::Maintenance);
        bob.refresh_private_group(G).await.unwrap();
        assert_eq!(sent.borrow().len(), 3);
        let probe = receive();
        // An offline admin must not stop application sends.
        outage.set(Outage::Online);
        let id = bob.send_group_text(&G, "before readiness").await.unwrap();
        alice.sync_private_group(G).await.unwrap();
        assert!(
            alice
                .store
                .message(&2u128.to_be_bytes(), &id)
                .unwrap()
                .is_some()
        );
        outage.set(Outage::Maintenance);
        alice.receive(&probe).await.unwrap();
        alice.refresh_private_group(G).await.unwrap();
        bob.receive(&receive()).await.unwrap();
        assert!(bob.refresh_private_group(G).await.unwrap());
        let proposal = receive();
        outage.set(Outage::Online);
        let pending = bob.send_group_text(&G, "after readiness").await.unwrap();
        let mut bob = Messenger::open(bob.store, net, None).unwrap();
        assert!(matches!(
            bob.sync_private_group(G).await.unwrap(),
            private::delivery::Next::WaitingForGrant
        ));
        outage.set(Outage::Maintenance);
        alice.receive(&proposal).await.unwrap();
        assert!(alice.refresh_private_group(G).await.unwrap());
        bob.receive(&receive()).await.unwrap();
        outage.set(Outage::Online);
        bob.sync_private_group(G).await.unwrap();
        alice.sync_private_group(G).await.unwrap();
        assert_eq!(
            alice
                .store
                .message(&2u128.to_be_bytes(), &pending)
                .unwrap()
                .unwrap()
                .text,
            "after readiness"
        );
        assert_eq!(sent.borrow().len(), 2);
        bob
    }

    async fn expiry_and_cancellation(
        alice: &mut Messenger<Bridge<'_>>,
        bob: &mut Messenger<Bridge<'_>>,
        outage: &std::cell::Cell<Outage>,
    ) {
        let author = 1u128.to_be_bytes();
        alice.set_timer(&G, 60).await.unwrap();
        bob.sync_private_group(G).await.unwrap();
        assert_eq!(bob.store.timer(&G).unwrap(), 60);
        if std::env::var("SONGBIRD_GROUP_WALL_TIMER").as_deref() == Ok("1") {
            let id = alice
                .prepare_group_files_in(
                    &G,
                    vec![(
                        vec![0; 100],
                        songbird_app_core::attachments::FileMeta {
                            content_type: "application/octet-stream".into(),
                            ..Default::default()
                        },
                    )],
                    "expiry",
                    None,
                )
                .unwrap();
            let job = alice.next_upload(&id).await.unwrap().unwrap();
            tokio::time::sleep(std::time::Duration::from_secs(61)).await;
            // Deliver the uploader callback after expiry but before the timer sweep.
            alice.uploaded(job, [4; 32]).unwrap();
            assert!(alice.store.pending_media_get(&id).unwrap().is_none());
            alice.finish_media(&id).await.unwrap();
            bob.sync_private_group(G).await.unwrap();
            assert!(bob.store.message(&author, &id).unwrap().is_none());
            assert!(alice.expire_messages().unwrap().contains(&(G, author, id)));
            assert!(alice.store.file(&author, &id, 0).unwrap().is_none());
        }
        let id = alice.send_group_text(&G, "temporary").await.unwrap();
        bob.sync_private_group(G).await.unwrap();
        for store in [&mut alice.store, &mut bob.store] {
            let at = store.message(&author, &id).unwrap().unwrap().stored_ms + 60_000;
            assert!(store.purge_expired(at - 1).unwrap().is_empty());
            assert_eq!(store.purge_expired(at).unwrap(), [(G, author, id)]);
            assert!(store.message(&author, &id).unwrap().is_none());
            assert_ne!(store.chats().unwrap()[0].preview, "temporary");
        }
        assert_eq!(
            bob.store
                .franks_in(&G, &2u128.to_be_bytes(), 20)
                .unwrap()
                .len(),
            1
        );
        for action in 0..4 {
            outage.set(if action == 3 {
                Outage::AfterPost
            } else {
                Outage::BeforePost
            });
            let id = alice.send_group_text(&G, "offline").await.unwrap();
            assert!(alice.outbox_waits().unwrap());
            match action {
                0 => {
                    let at = alice
                        .store
                        .message(&author, &id)
                        .unwrap()
                        .unwrap()
                        .stored_ms
                        + 60_000;
                    assert_eq!(alice.store.purge_expired(at).unwrap(), [(G, author, id)]);
                }
                1 | 3 => alice.store.delete_message(&author, &id).unwrap(),
                _ => alice.store.clear_chat(&G).unwrap(),
            }
            assert!(!alice.outbox_waits().unwrap());
            outage.set(Outage::Online);
            alice.sync_private_group(G).await.unwrap();
            bob.sync_private_group(G).await.unwrap();
            assert!(alice.store.message(&author, &id).unwrap().is_none());
            assert_eq!(
                bob.store.message(&author, &id).unwrap().is_some(),
                action == 3
            );
        }
        let next = alice.send_group_text(&G, "after").await.unwrap();
        bob.sync_private_group(G).await.unwrap();
        assert!(bob.store.message(&author, &next).unwrap().is_some());
    }

    async fn interrupted_promotion<'a>(
        mut alice: Messenger<Bridge<'a>>,
        mut bob: Messenger<Bridge<'a>>,
        b: &Device,
        sent: &RefCell<Vec<Vec<u8>>>,
        net: Bridge<'a>,
    ) {
        use songbird_groups::roles::Role;
        // The log accepted the change, but its mailbox acknowledgement was lost.
        assert!(matches!(
            alice.set_role(&G, &b.local.account, Role::Admin).await,
            Err(Error::Network)
        ));
        let mut alice = Messenger::open(alice.store, net, None).unwrap();
        assert!(alice.outbox_waits().unwrap());
        assert!(matches!(alice.flush_queued().await, Err(Error::Network)));
        assert!(matches!(
            bob.sync_private_group(G).await.unwrap(),
            private::delivery::Next::WaitingForGrant
        ));
        assert_eq!(bob.group_kind(&G).unwrap().2, Role::Member);
        // Reading the log must not be coupled to a failed mailbox.
        alice.sync_private_group(G).await.unwrap();
        assert_eq!(sent.borrow().len(), 4);
        alice.flush_queued().await.unwrap();
        assert!(!alice.outbox_waits().unwrap());
        assert_eq!(sent.borrow().len(), 5);
        assert!(sent.borrow()[2..].windows(2).all(|p| p[0] == p[1]));
        let packet = [WELCOME.as_slice(), &sent.borrow()[4]].concat();
        bob.receive(&packet).await.unwrap();
        bob.sync_private_group(G).await.unwrap();
        assert_eq!(bob.group_kind(&G).unwrap().2, Role::Admin);
        alice.refresh_private_group(G).await.unwrap();
        age_leaves(&alice.store, 30);
        assert!(alice.refresh_private_group(G).await.unwrap());
        assert_eq!(sent.borrow().len(), 6);
        let frame = [WELCOME.as_slice(), &sent.borrow()[5]].concat();
        bob.receive(&frame).await.unwrap();
        bob.sync_private_group(G).await.unwrap();
        assert!(bob.in_group(&G).unwrap());
        alice.refresh_private_group(G).await.unwrap();
        age_leaves(&alice.store, 60);
        assert!(alice.refresh_private_group(G).await.unwrap());
        bob.sync_private_group(G).await.unwrap();
        assert!(!bob.in_group(&G).unwrap());
        assert!(!bob.has_private_group(G).unwrap());
        assert_eq!(
            alice.group_accounts(&G).unwrap().unwrap(),
            vec![1u128.to_be_bytes()]
        );
    }
}

#[test]
fn full_outbox_reopens_in_order_and_reclaims_expired_slots() {
    use private::delivery::{Delivery, Next};
    use songbird_app_core::Error;
    let owner = Device::new(1);
    let local = &owner.local;
    let mls = &owner.mls;
    let dir = DirectoryKeys::from([(local.device, mls.signer.public().to_vec())]);
    let roles = Roles::new(AccountId::from_bytes(local.account), Policy::GROUP);
    let g = MlsGroup::new_with_group_id(
        &mls.provider,
        &mls.signer,
        &private::config(&roles).unwrap(),
        GroupId::from_slice(&G),
        mls.credential.clone(),
    )
    .unwrap();
    let admin = Grants::generate().unwrap();
    let initial = Checkpoint {
        group: G,
        epoch: 0,
        rev: 0,
        seq: 0,
        read_hash: Keys::read_hash(&read(mls, &g)),
        public: admin.public(),
    };
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("sender.db");
    let key = random::<32>().unwrap();
    let deadline = 30 * 86400 + 1;
    let (ids, attempt) = {
        let store = Store::open(&path, &key).unwrap();
        initial.save(&mls.provider, &store).unwrap();
        Roster::verify(&g, resolve(&dir))
            .unwrap()
            .save_grant(local, &admin, &store)
            .unwrap();
        let outbox = Delivery::open(G, &store).unwrap();
        let ids: Vec<_> = (0..128u8)
            .map(|i| outbox.queue(local, &[i], 1, resolve(&dir)).unwrap())
            .collect();
        assert!(matches!(
            outbox.queue(local, b"overflow", 2, resolve(&dir)),
            Err(Error::TooFarAhead)
        ));
        let Next::Send(attempt) = outbox.next(local, &mls.signer, 2, resolve(&dir)).unwrap() else {
            panic!()
        };
        (ids, attempt)
    };
    let store = Store::open(&path, &key).unwrap();
    let outbox = Delivery::open(G, &store).unwrap();
    let Next::Send(retry) = outbox
        .next(local, &mls.signer, deadline - 1, resolve(&dir))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(retry.id, ids[0]);
    assert!(attempt.wire == retry.wire && attempt.signature == retry.signature);
    assert!(matches!(
        outbox.queue(local, b"still full", deadline - 1, resolve(&dir)),
        Err(Error::TooFarAhead)
    ));
    for expected in ids {
        assert!(
            matches!(outbox.next(local,&mls.signer,deadline,resolve(&dir)).unwrap(),Next::Expired(id) if expected==id)
        );
        outbox.dismiss_expired(expected).unwrap();
    }
    assert!(matches!(
        outbox
            .next(local, &mls.signer, deadline, resolve(&dir))
            .unwrap(),
        Next::Idle
    ));
    let fresh = outbox
        .queue(local, b"fresh", deadline, resolve(&dir))
        .unwrap();
    assert!(
        matches!(outbox.next(local,&mls.signer,deadline,resolve(&dir)).unwrap(),Next::Send(a) if a.id==fresh)
    );
    assert_eq!(Checkpoint::load(G, &store).unwrap().checkpoint.seq, 0);
}
