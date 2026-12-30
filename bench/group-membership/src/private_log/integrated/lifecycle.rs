use super::*;
use songbird_accounts::private_log::joins::{Admission, Link, decision, requests};
use songbird_app_core::mls::private::joins;
use songbird_proto::group_link::GroupLink;
pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[tokio::test]
#[ignore = "requires isolated SurrealDB"]
async fn member_link_join_offline_admin_and_approval() {
    for approval in [false, true] {
        let reg = registry().await;
        let (mut a, mut b, mut c) = (Device::new(1), Device::new(2), Device::new(3));
        let dir: DirectoryKeys = [&a, &b, &c]
            .into_iter()
            .map(|d| (d.local.device, d.mls.signer.public().to_vec()))
            .collect();
        let link = GroupLink {
            handle: *random::<16>().unwrap(),
            secret: *random::<32>().unwrap(),
        };
        let mut roles = Roles::new(AccountId::from_bytes(a.local.account), Policy::GROUP);
        roles
            .links
            .insert(link.handle, joins::proof(&link, approval).unwrap());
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
        let auth = joins::auth(&link).unwrap();
        let registration = Link {
            handle: link.handle,
            sha: sha256(&[auth.as_ref()]),
            max: 1,
            expires: now() + 600,
            approval,
        };
        let proof = admin.countersign(&registration.statement(&G, 1)).unwrap();
        assert!(
            reg.private_link(&G, 1, &registration, &[0; 64])
                .await
                .is_err()
        );
        reg.private_link(&G, 1, &registration, &proof)
            .await
            .unwrap();
        let req = joins::seal_request(
            &link,
            c.local.account,
            &c.package(),
            &c.mls.signer,
            now() + 300,
        )
        .unwrap();
        let wrong_account =
            joins::seal_request(&link, [99; 16], &c.package(), &c.mls.signer, now() + 300).unwrap();
        let roster = Roster::verify(&gb, resolve(&dir)).unwrap();
        assert!(
            roster
                .open_request(
                    &b.mls.provider,
                    &link,
                    approval,
                    &wrong_account,
                    now(),
                    true,
                    resolve(&dir)
                )
                .is_err()
        );
        assert!(
            roster
                .open_request(
                    &b.mls.provider,
                    &link,
                    approval,
                    &req,
                    now(),
                    true,
                    |_, _| None
                )
                .is_err()
        );
        assert!(!req.windows(16).any(|s| s == c.local.device));
        assert!(
            reg.private_request(&link.handle, &[0; 32], &req)
                .await
                .is_err()
        );
        for _ in 0..2 {
            reg.private_request(&link.handle, &auth, &req)
                .await
                .unwrap();
        }
        let key = read(&b.mls, &gb);
        let list = member.sign(Class::Add, &requests(&G, 1, &key)).unwrap();
        assert!(reg.private_requests(&G, 1, &key, &[0; 64]).await.is_err());
        let rows = reg.private_requests(&G, 1, &key, &list).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0], req);
        // A scheduled refresh must preserve the exact pending request and
        // reject all authorization proofs from the previous permission keys.
        let cp = Checkpoint {
            group: G,
            epoch: 1,
            rev: 1,
            seq: 1,
            read_hash: Keys::read_hash(&key),
            public: admin.public(),
        };
        let refresh =
            leaves::refresh_admin(&mut ga, &a.mls.provider, &a.mls.signer, resolve(&dir)).unwrap();
        let admin = rotate(&reg, &a, &mut ga, &admin, &refresh, 1).await;
        let record = reg.private_record(&G, 1, 2, &key).await.unwrap().unwrap();
        let state = cp.advance(&b.mls.provider, &record, resolve(&dir)).unwrap();
        gb = state.group;
        b.mls.provider = state.provider;
        assert!(reg.private_requests(&G, 1, &key, &list).await.is_err());
        let current = read(&b.mls, &gb);
        let fresh_list = requests(&G, 2, &current);
        assert!(
            reg.private_requests(
                &G,
                2,
                &current,
                &member.sign(Class::Add, &fresh_list).unwrap()
            )
            .await
            .is_err()
        );
        let member = transfer(&mut a, &ga, &mut b, &gb, &admin, &dir);
        assert_eq!(
            reg.private_requests(
                &G,
                2,
                &current,
                &member.sign(Class::Add, &fresh_list).unwrap()
            )
            .await
            .unwrap(),
            rows
        );
        reg.private_request(&link.handle, &auth, &req)
            .await
            .unwrap();
        let view = Roster::verify(&gb, resolve(&dir)).unwrap();
        let open = |wire: &[u8], approved: bool| {
            view.open_request(
                &b.mls.provider,
                &link,
                approval,
                wire,
                now(),
                approved,
                resolve(&dir),
            )
        };
        let mut bad = req.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(open(&bad, true).is_err());
        assert_eq!(open(&req, false).is_ok(), !approval);
        assert!(
            view.open_request(
                &b.mls.provider,
                &link,
                approval,
                &req,
                now() + 301,
                true,
                resolve(&dir)
            )
            .is_err()
        );
        assert!(
            view.open_request(
                &b.mls.provider,
                &link,
                approval,
                &req,
                now(),
                true,
                |_, _| None
            )
            .is_err()
        );
        let approved = approval.then(|| sha256(&[&req]));
        let batch = [bad.as_slice(), req.as_slice()];
        if approval {
            assert!(
                joins::stage_next(
                    &mut gb,
                    &b.mls.provider,
                    &b.mls.signer,
                    &link,
                    &batch,
                    now(),
                    None,
                    &[],
                    resolve(&dir)
                )
                .unwrap()
                .is_none()
            );
        }
        let staged = joins::stage_next(
            &mut gb,
            &b.mls.provider,
            &b.mls.signer,
            &link,
            &batch,
            now(),
            approved,
            &[],
            resolve(&dir),
        )
        .unwrap()
        .unwrap();
        assert_eq!(staged.device, c.local.device);
        assert_eq!(staged.account.as_bytes(), &c.local.account);
        assert_eq!(staged.request, sha256(&[&req]));
        let pos = Position {
            epoch: 2,
            rev: 2,
            seq: 2,
        };
        let body = staged.commit;
        let change = Change {
            class: Class::Add,
            next: registered(&member, read(&b.mls, &gb)),
            body: &body,
        };
        let stmt = change.statement(&G, pos).unwrap();
        let sig = member.sign(Class::Add, &stmt).unwrap();
        assert!(
            reg.private_commit(&G, pos, &change, &sig, None)
                .await
                .is_err()
        );
        let mut admission = Admission {
            handle: link.handle,
            request: staged.request,
            approval: None,
        };
        reg.private_request(&link.handle, &auth, &[7; 512])
            .await
            .unwrap();
        let approval_input = decision(&G, 2, &admission, &stmt);
        if approval {
            assert!(
                reg.private_admit(
                    &G,
                    pos,
                    &change,
                    &sig,
                    &admission,
                    &member.sign(Class::Add, &approval_input).unwrap()
                )
                .await
                .is_err()
            );
            admission.approval = Some(admin.countersign(&approval_input).unwrap());
        }

        assert!(
            reg.private_admit(&G, pos, &change, &sig, &admission, &[0; 64])
                .await
                .is_err()
        );
        for result in [ResultOfWrite::Stored, ResultOfWrite::Replay] {
            assert_eq!(
                reg.private_admit(
                    &G,
                    pos,
                    &change,
                    &sig,
                    &admission,
                    &member.sign(Class::Add, &approval_input).unwrap()
                )
                .await
                .unwrap(),
                result
            );
        }
        assert!(
            reg.private_request(&link.handle, &auth, &req)
                .await
                .is_err()
        );
        let empty = reg
            .db()
            .query1("RETURN count(SELECT id FROM pg1_request)=0;", vec![])
            .await
            .unwrap();
        assert!(matches!(empty, songbird_surreal::Value::Bool(true)));
        let cp = Checkpoint {
            group: G,
            epoch: 2,
            rev: 2,
            seq: 2,
            read_hash: Keys::read_hash(&current),
            public: admin.public(),
        };
        let added = reg
            .private_record(&G, 2, 3, &current)
            .await
            .unwrap()
            .unwrap();
        cp.advance(&a.mls.provider, &added, resolve(&dir)).unwrap();
        gb.merge_pending_commit(&b.mls.provider).unwrap();
        b.session(&mut c);
        let invitation = Invitation::Inline(staged.welcome).encode().unwrap();
        let sealed = b
            .sessions
            .encrypt(&b.local, &(c.local.account, c.local.device), &invitation)
            .unwrap();
        let frame = mailbox(&c, &sealed).await;
        let opened = Invitation::decode(&c.decrypt(&b, &frame).plaintext)
            .unwrap()
            .resolve(None)
            .unwrap();
        let gc = join_opened(&c.mls, opened.to_vec());
        agree(&b.mls, &gb, &c.mls, &gc, 3);
        transfer(&mut b, &gb, &mut c, &gc, &member, &dir);
    }
}

use songbird_api::groups::private_calls::{Call, Tickets};
use songbird_app_core::mls::private::leaves::{self, Action};

#[tokio::test]
#[ignore = "requires isolated SurrealDB"]
async fn refresh_prune_and_epoch_calls() {
    const DAY: u64 = 86400;
    let reg = registry().await;
    let (mut a, mut b, mut c) = (Device::new(1), Device::new(2), Device::new(3));
    let dir: DirectoryKeys = [&a, &b, &c]
        .into_iter()
        .map(|d| (d.local.device, d.mls.signer.public().to_vec()))
        .collect();
    let mut roles = Roles::new(AccountId::from_bytes(a.local.account), Policy::GROUP);
    let link = GroupLink {
        handle: *random::<16>().unwrap(),
        secret: *random::<32>().unwrap(),
    };
    roles
        .links
        .insert(link.handle, joins::proof(&link, false).unwrap());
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
    let old = read(&b.mls, &gb);
    let (_gc, _) = invite(&reg, &mut a, &mut ga, &admin, &mut c, &dir).await;
    let cp = Checkpoint {
        group: G,
        epoch: 1,
        rev: 1,
        seq: 1,
        read_hash: Keys::read_hash(&old),
        public: admin.public(),
    };
    let record = reg.private_record(&G, 1, 2, &old).await.unwrap().unwrap();
    let bob = cp.advance(&b.mls.provider, &record, resolve(&dir)).unwrap();
    gb = bob.group;
    b.mls.provider = bob.provider;
    let key = read(&b.mls, &gb);
    let cp = bob.checkpoint;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("leaves.db");
    let secret = random::<32>().unwrap();
    let store = Store::open(&path, &secret).unwrap();
    let view = Roster::verify(&ga, resolve(&dir)).unwrap();
    assert!(view.maintenance(&store, 0).unwrap().prune.is_empty());
    drop(store);
    let store = Store::open(&path, &secret).unwrap();
    assert!(!view.maintenance(&store, 30 * DAY - 1).unwrap().refresh);
    assert!(view.maintenance(&store, 30 * DAY).unwrap().refresh);
    assert!(view.maintenance(&store, 29 * DAY).is_err());
    let calls = Tickets::new("synthetic", hex_secret(), &random::<32>().unwrap());
    let mut call = Call {
        group: G,
        epoch: 2,
        rev: 2,
        id: *random::<16>().unwrap(),
        video: false,
    };
    let auth = admin.countersign(&call.statement()).unwrap();
    let talk = member.sign(Class::Post, &call.publish()).unwrap();
    assert!(
        calls
            .issue(&reg, &call, &key, &auth, Some(&[0; 64]))
            .await
            .is_err()
    );
    let first = calls
        .issue(&reg, &call, &key, &auth, Some(&talk))
        .await
        .unwrap();
    assert_eq!(first.token.split('.').count(), 3);
    assert_eq!(
        first.room,
        calls
            .issue(&reg, &call, &key, &auth, None)
            .await
            .unwrap()
            .room
    );
    let proposal =
        leaves::propose(&mut gb, &b.mls.provider, &b.mls.signer, Action::Refresh).unwrap();
    let mut wrong = proposal.clone();
    *wrong.last_mut().unwrap() ^= 1;
    let trial =
        songbird_app_core::mls::DeviceProvider::restore(&a.mls.provider.snapshot().unwrap())
            .unwrap();
    let mut trial_group = MlsGroup::load(trial.storage(), ga.group_id())
        .unwrap()
        .unwrap();
    assert!(leaves::accept(&mut trial_group, &trial, &wrong, resolve(&dir)).is_err());
    let body = leaves::commit(
        &mut ga,
        &a.mls.provider,
        &a.mls.signer,
        &[&proposal],
        resolve(&dir),
    )
    .unwrap();
    let next = rotate(&reg, &a, &mut ga, &admin, &body, 2).await;
    let record = reg.private_record(&G, 2, 3, &key).await.unwrap().unwrap();
    let bob = cp.advance(&b.mls.provider, &record, resolve(&dir)).unwrap();
    let carol = cp.advance(&c.mls.provider, &record, resolve(&dir)).unwrap();
    agree(&a.mls, &ga, &b.mls, &bob.group, 3);
    assert_eq!(carol.checkpoint.seq, 3);
    let view = Roster::verify(&ga, resolve(&dir)).unwrap();
    assert!(!view.maintenance(&store, 30 * DAY).unwrap().refresh);
    assert!(
        view.maintenance(&store, 60 * DAY - 1)
            .unwrap()
            .prune
            .is_empty()
    );
    let tasks = view.maintenance(&store, 60 * DAY).unwrap();
    assert_eq!(tasks.prune, vec![LeafNodeIndex::new(2)]);
    let inter = read(&a.mls, &ga);
    // Fork both providers. A valid MLS removal without the link exclusion,
    // or an otherwise valid refresh falsely claiming a revocation, must fail.
    for false_revocation in [false, true] {
        use songbird_app_core::mls::DeviceProvider;
        let signer = &a.mls.signer;
        let sender = DeviceProvider::restore(&a.mls.provider.snapshot().unwrap()).unwrap();
        let receiver = DeviceProvider::restore(&bob.provider.snapshot().unwrap()).unwrap();
        let mut fork = MlsGroup::load(sender.storage(), ga.group_id())
            .unwrap()
            .unwrap();
        let mut peer = MlsGroup::load(receiver.storage(), ga.group_id())
            .unwrap()
            .unwrap();
        let mut aad = vec![VERSION, Class::Members.code()];
        let msg = if false_revocation {
            aad.extend(link.handle);
            fork.set_aad(aad);
            fork.self_update(&sender, signer, LeafNodeParameters::default())
                .unwrap()
                .into_messages()
                .0
        } else {
            fork.set_aad(aad);
            fork.remove_members(&sender, signer, &tasks.prune)
                .unwrap()
                .0
        };
        let wire = msg.tls_serialize_detached().unwrap();
        let m = MlsMessageIn::tls_deserialize_exact(wire)
            .unwrap()
            .try_into_protocol_message()
            .unwrap();
        let observed = peer.process_message(&receiver, m).unwrap();
        assert!(
            Roster::verify(&peer, resolve(&dir))
                .unwrap()
                .authorize(Class::Members, &observed, resolve(&dir))
                .is_err()
        );
    }
    let body = leaves::prune(
        &mut ga,
        &a.mls.provider,
        &a.mls.signer,
        &store,
        60 * DAY,
        resolve(&dir),
    )
    .unwrap();
    let final_keys = rotate(&reg, &a, &mut ga, &next, &body, 3).await;
    let record = reg.private_record(&G, 3, 4, &inter).await.unwrap().unwrap();
    let after = bob
        .checkpoint
        .advance(&bob.provider, &record, resolve(&dir))
        .unwrap();
    let other = Device::new(44);
    let removed = joins::seal_request(
        &link,
        c.local.account,
        &c.package(),
        &c.mls.signer,
        now() + 60,
    )
    .unwrap();
    let another = joins::seal_request(
        &link,
        other.local.account,
        &other.package(),
        &other.mls.signer,
        now() + 60,
    )
    .unwrap();
    let view = Roster::verify(&after.group, resolve(&dir)).unwrap();
    assert!(
        view.open_request(
            &after.provider,
            &link,
            false,
            &removed,
            now(),
            false,
            resolve(&dir)
        )
        .is_err()
    );
    // A replacement phone with a new signing key, same removed account.
    let other_resolve = |d: &[u8; 16], k: &[u8]| {
        (*d == other.local.device && k == other.mls.signer.public())
            .then_some(AccountId::from_bytes(c.local.account))
    };
    assert!(
        view.open_request(
            &after.provider,
            &link,
            false,
            &another,
            now(),
            true,
            other_resolve
        )
        .is_err()
    );
    assert!(
        view.open_request(
            &after.provider,
            &link,
            false,
            &another,
            now(),
            false,
            |d, k| (*d == other.local.device && k == other.mls.signer.public())
                .then_some(AccountId::from_bytes(*d))
        )
        .is_ok()
    );
    assert_eq!(after.group.members().count(), 2);
    assert!(
        carol
            .checkpoint
            .advance(&carol.provider, &record, resolve(&dir))
            .is_err()
    );
    assert!(calls.issue(&reg, &call, &key, &auth, None).await.is_err());
    call.rev = 4;
    call.epoch = 4;
    let fresh = final_keys.countersign(&call.statement()).unwrap();
    assert!(
        calls
            .issue(&reg, &call, &inter, &fresh, None)
            .await
            .is_err()
    );
    let key = read(&a.mls, &ga);
    assert!(calls.issue(&reg, &call, &key, &auth, None).await.is_err());
    let renewed = calls.issue(&reg, &call, &key, &fresh, None).await.unwrap();
    assert_ne!(renewed.room, first.room);
    let mut gb = after.group;
    let leave = leaves::propose(&mut gb, &after.provider, &b.mls.signer, Action::Depart).unwrap();
    assert!(
        after
            .checkpoint
            .departed(&after.provider, &record, resolve(&dir))
            .is_err()
    );
    let body = leaves::commit(
        &mut ga,
        &a.mls.provider,
        &a.mls.signer,
        &[&leave],
        resolve(&dir),
    )
    .unwrap();
    rotate(&reg, &a, &mut ga, &final_keys, &body, 4).await;
    let record = reg.private_record(&G, 4, 5, &key).await.unwrap().unwrap();
    after
        .checkpoint
        .departed(&after.provider, &record, resolve(&dir))
        .unwrap();
    assert_eq!(ga.members().count(), 1);
    // Alone in the group, the sole admin can refresh without a helper.
    let body =
        leaves::refresh_admin(&mut ga, &a.mls.provider, &a.mls.signer, resolve(&dir)).unwrap();
    assert!(Class::Members.matches(&G, 5, &sealed(&body)));
}

fn hex_secret() -> String {
    format!("{:064x}", u128::from_be_bytes(*random::<16>().unwrap()))
}

async fn rotate(
    reg: &Registry,
    a: &Device,
    ga: &mut MlsGroup,
    old: &Grants,
    body: &[u8],
    epoch: u64,
) -> Grants {
    let body = &sealed(body);
    let next = Grants::generate().unwrap();
    let pos = Position {
        epoch,
        rev: epoch,
        seq: epoch,
    };
    let change = Change {
        class: Class::Members,
        next: registered(&next, read(&a.mls, ga)),
        body,
    };
    let input = change.statement(&G, pos).unwrap();
    reg.private_commit(
        &G,
        pos,
        &change,
        &old.sign(Class::Members, &input).unwrap(),
        Some(&old.countersign(&input).unwrap()),
    )
    .await
    .unwrap();
    ga.merge_pending_commit(&a.mls.provider).unwrap();
    next
}

#[tokio::test]
#[ignore = "requires isolated SurrealDB"]
async fn link_expiration_denial_revocation_and_retention() {
    let r = registry().await;
    let admin = Grants::generate().unwrap();
    let a = Device::new(1);
    let link = GroupLink {
        handle: *random::<16>().unwrap(),
        secret: *random::<32>().unwrap(),
    };
    let dir = DirectoryKeys::from([(a.local.device, a.mls.signer.public().to_vec())]);
    let mut roles = Roles::new(AccountId::from_bytes(a.local.account), Policy::GROUP);
    roles
        .links
        .insert(link.handle, joins::proof(&link, false).unwrap());
    let second = GroupLink {
        handle: *random::<16>().unwrap(),
        secret: *random::<32>().unwrap(),
    };
    roles
        .links
        .insert(second.handle, joins::proof(&second, false).unwrap());
    let mut ga = MlsGroup::new_with_group_id(
        &a.mls.provider,
        &a.mls.signer,
        &private::config(&roles).unwrap(),
        GroupId::from_slice(&G),
        a.mls.credential.clone(),
    )
    .unwrap();
    let key = read(&a.mls, &ga);
    r.new_private_group(&G, &registered(&admin, key))
        .await
        .unwrap();
    let auth = *joins::auth(&link).unwrap();
    let mut l = Link {
        handle: link.handle,
        sha: sha256(&[&auth]),
        expires: now() - 1,
        max: 4,
        approval: false,
    };
    assert!(
        r.private_link(&G, 0, &l, &admin.countersign(&l.statement(&G, 0)).unwrap())
            .await
            .is_err()
    );
    l.expires = now() + 3600;
    let registration = admin.countersign(&l.statement(&G, 0)).unwrap();
    r.private_link(&G, 0, &l, &registration).await.unwrap();
    // Replaying the same registration after a lost reply must not replace
    // the row, reset usage or accept a different limit under the same handle.
    r.private_link(&G, 0, &l, &registration).await.unwrap();
    l.max += 1;
    let altered = admin.countersign(&l.statement(&G, 0)).unwrap();
    assert!(r.private_link(&G, 0, &l, &altered).await.is_err());
    l.max -= 1;
    let cipher = [9; 512];
    let read = admin.sign(Class::Add, &requests(&G, 0, &key)).unwrap();
    r.private_request(&l.handle, &auth, &cipher).await.unwrap();
    let mut denied = Admission {
        handle: l.handle,
        request: sha256(&[&cipher]),
        approval: None,
    };
    assert!(r.private_decline(&G, 0, &denied).await.is_err());
    denied.approval = Some(admin.countersign(&decision(&G, 0, &denied, &[])).unwrap());
    r.private_decline(&G, 0, &denied).await.unwrap();
    assert!(
        r.private_requests(&G, 0, &key, &read)
            .await
            .unwrap()
            .is_empty()
    );
    r.private_request(&l.handle, &auth, &cipher).await.unwrap();
    r.db()
        .exec("UPDATE pg1_request SET at=time::now()-8d;", vec![])
        .await
        .unwrap();
    assert!(
        r.private_requests(&G, 0, &key, &read)
            .await
            .unwrap()
            .is_empty()
    );
    r.purge_private_groups().await.unwrap();
    r.private_request(&l.handle, &auth, &cipher).await.unwrap();
    assert_eq!(
        r.private_requests(&G, 0, &key, &read).await.unwrap().len(),
        1
    );
    let other = *joins::auth(&second).unwrap();
    let retained = Link {
        handle: second.handle,
        sha: sha256(&[&other]),
        ..l
    };
    let proof = admin.countersign(&retained.statement(&G, 0)).unwrap();
    r.private_link(&G, 0, &retained, &proof).await.unwrap();
    let waiting = vec![8; 512];
    r.private_request(&second.handle, &other, &waiting)
        .await
        .unwrap();
    assert!(
        joins::replace_links(
            &mut ga,
            &a.mls.provider,
            &a.mls.signer,
            &[(&second, true)],
            resolve(&dir)
        )
        .is_err()
    );
    let body = joins::replace_links(
        &mut ga,
        &a.mls.provider,
        &a.mls.signer,
        &[(&second, false)],
        resolve(&dir),
    )
    .unwrap();
    let fresh = rotate(&r, &a, &mut ga, &admin, &body, 0).await;
    assert!(r.private_request(&l.handle, &auth, &cipher).await.is_err());
    assert!(r.private_requests(&G, 0, &key, &read).await.is_err());
    let current = super::read(&a.mls, &ga);
    let list = fresh.sign(Class::Add, &requests(&G, 1, &current)).unwrap();
    assert_eq!(
        r.private_requests(&G, 1, &current, &list).await.unwrap(),
        vec![waiting]
    );
    assert!(r.private_link(&G, 0, &l, &registration).await.is_err());
    let body =
        joins::replace_links(&mut ga, &a.mls.provider, &a.mls.signer, &[], resolve(&dir)).unwrap();
    rotate(&r, &a, &mut ga, &fresh, &body, 1).await;
    assert!(
        r.private_request(&second.handle, &other, &cipher)
            .await
            .is_err()
    );
    for table in ["pg1_request", "pg1_link"] {
        let result = r
            .db()
            .query1(&format!("RETURN count(SELECT id FROM {table})=0;"), vec![])
            .await
            .unwrap();
        assert!(matches!(result, songbird_surreal::Value::Bool(true)));
    }
}
