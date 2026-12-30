//! Three full MLS states and the real registry, no network service.
//! Role tokens are supplied by the test. Client role distribution is separate.
use super::*;
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
use songbird_accounts::{
    Db, Registry,
    private_log::{Change, Keys, Position, ResultOfWrite},
};
use songbird_proto::private_group::{Class, VERSION, split_sealed, statement, with_sealed};
use std::time::Duration;

const G: [u8; 16] = [0x42; 16];

fn read(c: &Client, g: &MlsGroup) -> [u8; 16] {
    let label = "songbird private group read v1";
    let key = if let Some(p) = g.pending_commit() {
        p.export_secret(c.provider.crypto(), label, &G, 16).unwrap()
    } else {
        g.export_secret(c.provider.crypto(), label, &G, 16).unwrap()
    };
    key.try_into().unwrap()
}

fn join(c: &Client, w: &MlsMessageOut) -> MlsGroup {
    let body = w.tls_serialize_detached().unwrap();
    let (opened, _, _) = sealed_delivery(&body);
    join_opened(c, opened)
}

fn join_opened(c: &Client, opened: Vec<u8>) -> MlsGroup {
    let join = MlsGroupJoinConfig::builder()
        .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
        .use_ratchet_tree_extension(true)
        .build();
    let msg = MlsMessageIn::tls_deserialize_exact(opened).unwrap();
    let MlsMessageBodyIn::Welcome(w) = msg.extract() else {
        panic!("expected Welcome")
    };
    // Supply no tree outside the encrypted Welcome.
    StagedWelcome::new_from_welcome(&c.provider, &join, w, None)
        .unwrap()
        .into_group(&c.provider)
        .unwrap()
}

fn role(id: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[id; 32]).unwrap()
}

fn keys(id: u8, key: [u8; 16]) -> Keys {
    let public = |v| role(v).public_key().as_ref().try_into().unwrap();
    Keys {
        read: Keys::read_hash(&key),
        post: public(id),
        edit: public(id + 1),
        add: public(id + 2),
        members: public(id + 3),
        ask: public(id + 5),
        admin: public(id + 4),
    }
}

/// A change with the part that the members open. The service only sees that it is there.
fn sealed(commit: &[u8]) -> Vec<u8> {
    with_sealed(&[7; 64], commit).unwrap()
}

fn proof(id: u8, input: &[u8]) -> [u8; 64] {
    role(id).sign(input).as_ref().try_into().unwrap()
}

async fn add(r: &Registry, c: &Client, g: &mut MlsGroup, other: &Client) -> MlsGroup {
    let pos = r
        .private_head(&G, &read(c, g))
        .await
        .unwrap()
        .unwrap()
        .position;
    g.set_aad(vec![VERSION, Class::Add.code()]);
    let (msg, w, _) = g
        .add_members(&c.provider, &c.signer, &[other.package()])
        .unwrap();
    let body = msg.tls_serialize_detached().unwrap();
    let next = keys(1, read(c, g));
    let change = Change {
        class: Class::Add,
        next,
        body: &body,
    };
    let auth = proof(3, &change.statement(&G, pos).unwrap());
    assert_eq!(
        r.private_commit(&G, pos, &change, &auth, None)
            .await
            .unwrap(),
        ResultOfWrite::Stored
    );
    g.merge_pending_commit(&c.provider).unwrap();
    let joined = join(other, &w);
    assert!(read(c, g) == read(other, &joined));
    joined
}

async fn catch_up(r: &Registry, c: &Client, g: &mut MlsGroup, seq: u64, class: Class) {
    let epoch = g.epoch().as_u64();
    let wire = r
        .private_entry(&G, epoch, seq, &read(c, g))
        .await
        .unwrap()
        .unwrap();
    assert!(class.matches(&G, epoch, &wire));
    let commit = split_sealed(&wire).map_or(&wire[..], |(_, commit)| commit);
    let msg = MlsMessageIn::tls_deserialize_exact(commit)
        .unwrap()
        .try_into_protocol_message()
        .unwrap();
    let processed = g.process_message(&c.provider, msg).unwrap();
    let ProcessedMessageContent::StagedCommitMessage(m) = processed.into_content() else {
        panic!("expected commit")
    };
    assert_eq!(m.queued_proposals().count(), 1);
    match class {
        Class::Add => assert_eq!(m.add_proposals().count(), 1),
        Class::Members => assert_eq!(m.remove_proposals().count(), 1),
        _ => panic!("expected membership operation"),
    }
    g.merge_staged_commit(&c.provider, *m).unwrap();
}

/// Run explicitly so a missing test server cannot silently pass.
#[test]
#[ignore = "requires isolated SurrealDB"]
fn private_log_offline_admin() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(scenario());
}

async fn registry() -> Registry {
    let cfg = songbird_surreal::Config {
        addr: std::env::var("SONGBIRD_TEST_SURREALDB").unwrap(),
        host: "localhost".into(),
        tls: None,
        user: std::env::var("SONGBIRD_TEST_SURREALDB_USER").unwrap_or_else(|_| "root".into()),
        pass: std::env::var("SONGBIRD_TEST_SURREALDB_PASS").unwrap(),
        namespace: "test".into(),
        database: format!(
            "private_{:032x}",
            u128::from_be_bytes(*songbird_app_core::crypto::random::<16>().unwrap())
        ),
        timeout: Duration::from_secs(15),
        max_message_bytes: 16 << 20,
    };
    Registry::connect(Db::connect(cfg).await.unwrap())
        .await
        .unwrap()
}

async fn scenario() {
    let r = registry().await;
    let (a, b, c) = (Client::new(0), Client::new(1), Client::new(2));
    let config = MlsGroupCreateConfig::builder()
        .use_ratchet_tree_extension(true)
        .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
        .ciphersuite(GROUP_CIPHERSUITE)
        .build();
    let mut ga = MlsGroup::new_with_group_id(
        &a.provider,
        &a.signer,
        &config,
        GroupId::from_slice(&G),
        a.credential.clone(),
    )
    .unwrap();
    r.new_private_group(&G, &keys(1, read(&a, &ga)))
        .await
        .unwrap();
    let mut gb = add(&r, &a, &mut ga, &b).await;
    let old = read(&a, &ga);
    // Alice does nothing while Bob invites Carol.
    let mut gc = add(&r, &b, &mut gb, &c).await;
    assert!(!read(&c, &gc).eq(&old));
    assert!(r.private_head(&G, &old).await.unwrap().is_none());
    catch_up(&r, &a, &mut ga, 2, Class::Add).await;
    agree(&a, &ga, &c, &gc, 3);
    let pos = Position {
        epoch: 2,
        seq: 2,
        rev: 2,
    };
    let previous = read(&b, &gb);
    ga.set_aad(vec![VERSION, Class::Members.code()]);
    let (msg, _, _) = ga
        .remove_members(&a.provider, &a.signer, &[LeafNodeIndex::new(1)])
        .unwrap();
    let body = sealed(&msg.tls_serialize_detached().unwrap());
    let change = Change {
        class: Class::Members,
        next: keys(11, read(&a, &ga)),
        body: &body,
    };
    let input = change.statement(&G, pos).unwrap();
    r.private_commit(&G, pos, &change, &proof(4, &input), Some(&proof(5, &input)))
        .await
        .unwrap();
    ga.merge_pending_commit(&a.provider).unwrap();
    catch_up(&r, &c, &mut gc, 3, Class::Members).await;
    catch_up(&r, &b, &mut gb, 3, Class::Members).await;
    assert!(!gb.is_active());
    agree(&a, &ga, &c, &gc, 2);
    ga.set_aad(vec![VERSION, Class::Post.code()]);
    let body = ga
        .create_message(&a.provider, &a.signer, b"after removal")
        .unwrap()
        .tls_serialize_detached()
        .unwrap();
    let p = Position {
        epoch: 3,
        seq: 3,
        rev: 3,
    };
    let auth = proof(11, &statement(&G, 3, 3, 4, Class::Post, &body));
    r.private_post(&G, p, &body, &auth).await.unwrap();
    assert!(
        r.private_entry(&G, 3, 4, &previous)
            .await
            .unwrap()
            .is_none()
    );
    let bytes = r
        .private_entry(&G, 3, 4, &read(&c, &gc))
        .await
        .unwrap()
        .unwrap();
    let msg = MlsMessageIn::tls_deserialize_exact(&bytes)
        .unwrap()
        .try_into_protocol_message()
        .unwrap();
    let ProcessedMessageContent::ApplicationMessage(m) =
        gc.process_message(&c.provider, msg).unwrap().into_content()
    else {
        panic!("expected message")
    };
    assert_eq!(m.into_bytes(), b"after removal");
    rotate_without_removal(&r, &a, &mut ga, &c, &mut gc).await;
}

/// Exercise a permission-key rollover without changing the MLS roster.
/// The fixture supplies both generations of role signers.
async fn rotate_without_removal(
    r: &Registry,
    a: &Client,
    ga: &mut MlsGroup,
    c: &Client,
    gc: &mut MlsGroup,
) {
    let old = read(c, gc);
    let pos = r.private_head(&G, &old).await.unwrap().unwrap().position;
    ga.set_aad(vec![VERSION, Class::Members.code()]);
    let body = ga
        .self_update(&a.provider, &a.signer, LeafNodeParameters::default())
        .unwrap()
        .commit()
        .tls_serialize_detached()
        .unwrap();
    let body = sealed(&body);
    let change = Change {
        class: Class::Members,
        next: keys(21, read(a, ga)),
        body: &body,
    };
    let input = change.statement(&G, pos).unwrap();
    let members = proof(14, &input);
    assert!(
        r.private_commit(&G, pos, &change, &members, None)
            .await
            .is_err()
    );
    assert!(
        r.private_commit(&G, pos, &change, &members, Some(&proof(5, &input)))
            .await
            .is_err()
    );
    r.private_commit(&G, pos, &change, &members, Some(&proof(15, &input)))
        .await
        .unwrap();
    ga.merge_pending_commit(&a.provider).unwrap();
    assert!(r.private_head(&G, &old).await.unwrap().is_none());
    let closing = r
        .private_entry(&G, pos.epoch, pos.seq + 1, &old)
        .await
        .unwrap()
        .unwrap();
    assert!(Class::Members.matches(&G, pos.epoch, &closing));
    let msg = MlsMessageIn::tls_deserialize_exact(split_sealed(&closing).unwrap().1)
        .unwrap()
        .try_into_protocol_message()
        .unwrap();
    let ProcessedMessageContent::StagedCommitMessage(m) =
        gc.process_message(&c.provider, msg).unwrap().into_content()
    else {
        panic!("expected rollover")
    };
    assert_eq!(m.queued_proposals().count(), 0);
    gc.merge_staged_commit(&c.provider, *m).unwrap();
    agree(a, ga, c, gc, 2);
    let head = r.private_head(&G, &read(c, gc)).await.unwrap().unwrap();
    assert_eq!(head.keys, change.next);
    let p = head.position;
    ga.set_aad(vec![VERSION, Class::Edit.code()]);
    let edit = ga
        .create_message(&a.provider, &a.signer, b"after rollover")
        .unwrap()
        .tls_serialize_detached()
        .unwrap();
    let input = statement(&G, p.epoch, p.rev, p.seq + 1, Class::Edit, &edit);
    assert!(
        r.private_edit(&G, p, &edit, &proof(12, &input))
            .await
            .is_err()
    );
    r.private_edit(&G, p, &edit, &proof(22, &input))
        .await
        .unwrap();
    assert!(
        r.private_entry(&G, p.epoch, p.seq + 1, &old)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        r.private_entry(&G, p.epoch, p.seq + 1, &read(c, gc))
            .await
            .unwrap()
            .unwrap()
            .as_ref()
            == edit
    );
}

#[test]
#[ignore = "large private Welcome size study"]
fn sealed_welcome_sizes() {
    for n in [8, 128, 1024] {
        let a = Client::new(0);
        let b = Client::new(n - 1);
        let config = MlsGroupCreateConfig::builder()
            .use_ratchet_tree_extension(true)
            .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
            .ciphersuite(GROUP_CIPHERSUITE)
            .build();
        let mut g = MlsGroup::new_with_group_id(
            &a.provider,
            &a.signer,
            &config,
            GroupId::from_slice(&G),
            a.credential.clone(),
        )
        .unwrap();
        for start in (1..n - 1).step_by(64) {
            let packages: Vec<_> = (start..(start + 64).min(n - 1))
                .map(|i| Client::new(i).package())
                .collect();
            g.add_members(&a.provider, &a.signer, &packages).unwrap();
            g.merge_pending_commit(&a.provider).unwrap();
        }
        let (_, w, _) = g
            .add_members(&a.provider, &a.signer, &[b.package()])
            .unwrap();
        g.merge_pending_commit(&a.provider).unwrap();
        let body = w.tls_serialize_detached().unwrap();
        let (opened, sealed, blob) = sealed_delivery(&body);
        assert!(body == opened);
        let joined = join_opened(&b, opened);
        agree(&a, &g, &b, &joined, n);
        println!(
            "members={n}, welcome={}, sealed={sealed}, object={blob}",
            body.len()
        );
    }
}

/// Actual sealed session, with an in-memory object store for large Welcomes.
/// Only the encrypted envelope carries the random object locator and key.
fn sealed_delivery(plain: &[u8]) -> (Vec<u8>, usize, usize) {
    use songbird_app_core::mls::private::Invitation;
    use songbird_app_core::{
        attachments,
        crypto::{X25519Pair, pqxdh::Bundle, random},
        session::{Local, Prekeys, Sessions},
    };
    use songbird_proto::keys;
    use songbird_types::DeviceId;
    let local = |v| Local {
        account: [v; 16],
        device: [v; 16],
        identity: X25519Pair::generate().unwrap(),
    };
    let (a, b) = (local(1), local(2));
    let mut prekeys = Prekeys::default();
    let mut upload = keys::Upload::decode(&prekeys.upload(&b, false, 1, 1).unwrap()).unwrap();
    prekeys.uploaded();
    let fetch = keys::encode_bundles(&[keys::Bundle {
        device: DeviceId::from_bytes(b.device),
        identity: upload.identity.unwrap(),
        signed: upload.signed.unwrap(),
        one_time_ec: upload.one_time_ec.pop(),
        kem: upload.one_time_kem.pop().unwrap(),
        kem_one_time: true,
    }]);
    let bundle = Bundle::parse_all(&fetch).unwrap().pop().unwrap();
    let mut sender = Sessions::default();
    sender.start(&a, b.account, &bundle).unwrap();
    let mut objects = std::collections::HashMap::new();
    let invitation = if plain.len() > 56 * 1024 {
        let locator = *random::<32>().unwrap();
        let (mut pointer, object) =
            attachments::encrypt(plain, &attachments::FileMeta::default()).unwrap();
        pointer.object_id = locator.to_vec();
        objects.insert(locator, object);
        Invitation::Remote(pointer)
    } else {
        Invitation::Inline(plain.to_vec().into())
    };
    let frame = invitation.encode().unwrap();
    let sealed = sender.encrypt(&a, &(b.account, b.device), &frame).unwrap();
    assert!(sealed.len() <= 64 * 1024);
    let inner = Sessions::open(&b, &sealed).unwrap();
    let decoded = Sessions::default()
        .decrypt(&b, &mut prekeys, inner, Some(a.identity.public()))
        .unwrap();
    let received = Invitation::decode(&decoded.plaintext).unwrap();
    let blob = match &received {
        Invitation::Remote(pointer) => {
            let id: [u8; 32] = pointer.object_id.as_slice().try_into().unwrap();
            let blob = &objects[&id];
            assert!(received.resolve(Some(&blob[..blob.len() - 1])).is_err());
            Some(blob.as_slice())
        }
        Invitation::Inline(_) => None,
    };
    let opened = received.resolve(blob).unwrap().to_vec();
    (opened, sealed.len(), objects.values().map(Vec::len).sum())
}

/// Estimate two routing choices for a tree-bearing Welcome. Every counted
/// payload is serialized. No service request headers or fan-out modeled.
#[test]
#[ignore = "complete version 1 transfer study"]
fn private_transfer_sweep() {
    let mut csv =
        String::from("size,helper,request,commit,welcome,envelope,attachment,direct,returned\n");
    for n in (3..=128).chain([1024]) {
        for helper in [false, true] {
            let a = Client::new(0);
            let b = Client::new(n - 2);
            let c = Client::new(n - 1);
            let config = MlsGroupCreateConfig::builder()
                .use_ratchet_tree_extension(true)
                .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
                .ciphersuite(GROUP_CIPHERSUITE)
                .build();
            let mut ga = MlsGroup::new_with_group_id(
                &a.provider,
                &a.signer,
                &config,
                GroupId::from_slice(&G),
                a.credential.clone(),
            )
            .unwrap();
            let mut initial: Vec<_> = (1..n - 2).map(|i| Client::new(i).package()).collect();
            initial.push(b.package());
            let (_, w, _) = ga.add_members(&a.provider, &a.signer, &initial).unwrap();
            ga.merge_pending_commit(&a.provider).unwrap();
            let mut gb = join(&b, &w);
            let kp = c.package();
            let request = if helper {
                let package = kp.tls_serialize_detached().unwrap();
                let wire = ga
                    .create_message(&a.provider, &a.signer, &package)
                    .unwrap()
                    .tls_serialize_detached()
                    .unwrap();
                let m = MlsMessageIn::tls_deserialize_exact(&wire)
                    .unwrap()
                    .try_into_protocol_message()
                    .unwrap();
                let ProcessedMessageContent::ApplicationMessage(payload) =
                    gb.process_message(&b.provider, m).unwrap().into_content()
                else {
                    panic!("expected request")
                };
                assert!(payload.into_bytes() == package);
                wire.len()
            } else {
                0
            };
            let (signer, g, receiver, peer) = if helper {
                (&b, &mut gb, &a, &mut ga)
            } else {
                (&a, &mut ga, &b, &mut gb)
            };
            g.set_aad(vec![VERSION, Class::Add.code()]);
            let (msg, w, _) = g
                .add_members(&signer.provider, &signer.signer, &[kp])
                .unwrap();
            g.merge_pending_commit(&signer.provider).unwrap();
            let commit = msg.tls_serialize_detached().unwrap();
            assert!(Class::Add.matches(&G, 1, &commit));
            let m = MlsMessageIn::tls_deserialize_exact(&commit)
                .unwrap()
                .try_into_protocol_message()
                .unwrap();
            let ProcessedMessageContent::StagedCommitMessage(staged) = peer
                .process_message(&receiver.provider, m)
                .unwrap()
                .into_content()
            else {
                panic!("expected commit")
            };
            assert_eq!(staged.add_proposals().count(), 1);
            peer.merge_staged_commit(&receiver.provider, *staged)
                .unwrap();
            agree(signer, g, receiver, peer, n);
            let body = w.tls_serialize_detached().unwrap();
            let (opened, envelope, attachment) = sealed_delivery(&body);
            assert!(opened == body);
            let joined = join_opened(&c, opened);
            agree(signer, g, &c, &joined, n);
            let direct = request + commit.len() + envelope + attachment;
            let returned = direct + if helper { body.len() } else { 0 };
            writeln!(
                csv,
                "{n},{},{request},{},{},{envelope},{attachment},{direct},{returned}",
                u8::from(helper),
                commit.len(),
                body.len()
            )
            .unwrap();
        }
    }
    std::fs::write("target/private-transfer.csv", csv).unwrap();
}

#[cfg(test)]
mod integrated;
