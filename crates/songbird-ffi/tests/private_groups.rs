//! Run the release path against the default API and delivery binaries.
#![allow(clippy::unwrap_used, reason = "synthetic test accounts")]
#[allow(clippy::too_many_lines, reason = "shared test stack startup")]
mod common;
use common::{phone::Phone, random_key, servers};
use songbird_session::{CoreError, CoreEvent, MessengerError, Received, Role, Status};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fresh_group_over_http_and_delivery() {
    let Some(stack) = servers().await else {
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let mut a = Phone::start("a", data.path().join("a"), &stack.endpoint).await;
    let mut b = Phone::start("b", data.path().join("b"), &stack.endpoint).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let alice = a.register(&format!("anna{suffix}")).await;
    let bob = b.register(&format!("brad{suffix}")).await;
    a.core
        .set_profile("Anna".into(), String::new())
        .await
        .unwrap();
    b.core
        .set_profile("Brad".into(), String::new())
        .await
        .unwrap();
    // Let the API refresh its directory after profile publication.
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    // A real contact shares their profile key over the sealed 1:1 session.
    // The gateway requires the recipient's access key for a closed profile.
    let before = b
        .core
        .send_text(alice.id, "hello".into(), None)
        .await
        .unwrap();
    assert_eq!(a.receives(bob.id).await, before);
    a.core.accept_request(bob.id).await.unwrap();
    let g = a
        .core
        .create_group("Trip".into(), vec![bob.id])
        .await
        .unwrap();
    b.event(30, |event| {
        matches!(event, CoreEvent::Received(Received::GroupUpdated { group, title })
            if *group == g && title == "Trip")
        .then_some(())
    })
    .await;
    assert_eq!(b.core.group_info(g).await.unwrap().members.len(), 2);
    b.core.go_offline().unwrap();
    let id = a.core.send_text(g, "hello".into(), None).await.unwrap();
    assert_eq!(
        a.core.message(alice.id, id).await.unwrap().unwrap().status,
        Status::Sent
    );
    b.core.reconnect().unwrap();
    wait_for_message(&b, alice.id, id).await;
    assert!(b.core.message(alice.id, id).await.unwrap().is_some());
    only_the_stranger_is_reportable(&a, alice.id, &b, bob.id).await;
    a.core.set_app_focused(true);
    b.core.set_app_focused(true);
    a.core.open_chat(g, 50).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let reply = b.core.send_text(g, "back".into(), None).await.unwrap();
    wait_for_message(&a, bob.id, reply).await;
    assert!(a.core.message(bob.id, reply).await.unwrap().is_some());
    assert!(b.core.set_role(g, bob.id, Role::Admin).await.is_err());
    assert!(a.core.set_role(g, alice.id, Role::Member).await.is_err());
    assert!(b.core.remove_members(g, vec![alice.id]).await.is_err());
    a.core.set_role(g, bob.id, Role::Admin).await.unwrap();
    wait_role(&b, g, Role::Admin).await;
    let mut policy = a.core.group_info(g).await.unwrap().policy;
    policy.admins_send = true;
    b.core.set_group_policy(g, policy).await.unwrap();
    wait_for_policy(&a, g).await;
    a.core.set_role(g, bob.id, Role::Member).await.unwrap();
    wait_role(&b, g, Role::Member).await;
    assert!(b.core.send_text(g, "forbidden".into(), None).await.is_err());
    later_add(&mut a, &mut b, &stack.endpoint, data.path(), g, id).await;
    a.core.remove_members(g, vec![bob.id]).await.unwrap();
    assert_eq!(a.core.group_info(g).await.unwrap().members.len(), 1);
    let secret = a
        .core
        .send_text(g, "after removal".into(), None)
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    assert!(b.core.message(alice.id, secret).await.unwrap().is_none());
    assert!(matches!(
        b.core.send_text(g, "departed".into(), None).await,
        Err(CoreError::Invalid(
            "you’re no longer a member of this group"
        ))
    ));
    wait_for_departure(&b, g, true).await;
    verify_departed_sends(&b, g).await;
    rejoin_and_leave(&a, &mut b, alice.id, bob.id, g).await;
    link_case(&mut a, &stack.endpoint, data.path(), g, alice.id, &b).await;
    let after = a
        .core
        .send_text(bob.id, "still direct".into(), None)
        .await
        .unwrap();
    b.event(30, |e| matches!(e,CoreEvent::Received(Received::Message(m)) if m.chat == alice.id && m.author == alice.id && m.id == after).then_some(())).await;
    assert!(a.core.message(bob.id, before).await.unwrap().is_some());
    b.stop().await;
    a.stop().await;
}

/// Bob wrote to Anna as a stranger, so she could report him. She never was one to him, and what
/// she writes in a group proves nothing.
async fn only_the_stranger_is_reportable(a: &Phone, anna: [u8; 16], b: &Phone, bob: [u8; 16]) {
    let by_bob = a.core.reportable(bob).await.unwrap();
    assert!(by_bob.provable);
    let texts: Vec<_> = by_bob.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(texts, ["hello"]);
    let by_anna = b.core.reportable(anna).await.unwrap();
    assert!(!by_anna.provable && by_anna.messages.is_empty());
}

async fn wait_for_message(phone: &Phone, author: [u8; 16], id: [u8; 16]) {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        while phone.core.message(author, id).await.unwrap().is_none() {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
}

async fn wait_role(phone: &Phone, g: [u8; 16], role: Role) {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        while phone.core.group_info(g).await.unwrap().my_role != role {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
}
async fn wait_for_policy(phone: &Phone, g: [u8; 16]) {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        while !phone.core.group_info(g).await.unwrap().policy.admins_send {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
}

async fn verify_departed_sends(b: &Phone, g: [u8; 16]) {
    assert!(matches!(
        b.core
            .send_poll(
                g,
                "Day?".into(),
                vec!["Sat".into(), "Sun".into()],
                false,
                None
            )
            .await,
        Err(CoreError::Invalid(
            "you’re no longer a member of this group"
        ))
    ));
    let photo = || songbird_session::OutgoingFile {
        bytes: vec![7; 1024],
        mime: "image/jpeg".into(),
        name: "test.jpg".into(),
        ..Default::default()
    };
    assert!(matches!(
        b.core.send_files(g, vec![photo()], String::new()).await,
        Err(CoreError::Invalid(
            "you’re no longer a member of this group"
        ))
    ));
    assert!(matches!(
        b.core.send_view_once(g, photo()).await,
        Err(CoreError::Invalid(
            "you’re no longer a member of this group"
        ))
    ));
}

async fn wait_for_departure(phone: &Phone, group: [u8; 16], expected: bool) {
    phone
        .chats_until(|rows| {
            rows.iter()
                .any(|r| r.id == group && r.left_group == expected)
                .then_some(())
        })
        .await;
}

async fn rejoin_and_leave(a: &Phone, b: &mut Phone, alice: [u8; 16], bob: [u8; 16], g: [u8; 16]) {
    assert!(a.core.leave_group(g).await.is_err());
    a.core.add_members(g, vec![bob]).await.unwrap();
    b.event(30, |e| {
        matches!(e,CoreEvent::Received(Received::GroupUpdated{group,..}) if *group==g).then_some(())
    })
    .await;
    let id = a
        .core
        .send_text(g, "welcome back".into(), None)
        .await
        .unwrap();
    wait_for_message(b, alice, id).await;
    wait_for_departure(b, g, false).await;
    b.core.leave_group(g).await.unwrap();
    wait_for_departure(b, g, true).await;
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        while a.core.group_info(g).await.unwrap().members.len() != 1 {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
}

async fn wait_count(phone: &Phone, g: [u8; 16], count: usize) {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        while phone.core.group_info(g).await.unwrap().members.len() != count {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
}

#[cfg(feature = "dev-tls")]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "explicit time-limited synthetic device test on a private LAN"]
async fn serve_device_trial() {
    let host: std::net::Ipv4Addr = std::env::var("SONGBIRD_GROUP_TEST_ADDRESS")
        .unwrap()
        .parse()
        .unwrap();
    assert!(host.is_private());
    let dir = std::path::PathBuf::from(std::env::var_os("SONGBIRD_GROUP_TEST_DIR").unwrap());
    assert!(dir.is_dir() && !dir.join("trial.pem").exists());
    let mut stack = common::bound_servers(true, 500, host).await.unwrap();
    let ep = &stack.endpoint;
    let port = ep.ws_addr.parse::<std::net::SocketAddrV4>().unwrap().port();
    std::fs::write(dir.join("trial.pem"), ep.dev_ca.as_ref().unwrap()).unwrap();
    std::fs::write(
        dir.join("address"),
        format!("{},{port}", ep.api.strip_prefix("https://").unwrap()),
    )
    .unwrap();
    let start = std::time::Instant::now();
    if let Ok(suffix) = std::env::var("SONGBIRD_GROUP_ADMIN_SUFFIX") {
        assert!(suffix.len() == 8 && suffix.bytes().all(|b| b.is_ascii_hexdigit()));
        tokio::select! {
            result = tokio::time::timeout(
                std::time::Duration::from_secs(540),
                device_admin(ep, &dir, &suffix),
            ) => result.unwrap(),
            () = wait_for_marker(&dir, "stop") => return,
        }
    } else if let Ok(suffix) = std::env::var("SONGBIRD_GROUP_HELD_SUFFIX") {
        assert!(suffix.len() == 8 && suffix.bytes().all(|b| b.is_ascii_hexdigit()));
        tokio::select! {
            result = tokio::time::timeout(
                std::time::Duration::from_secs(540),
                device_held(&mut stack, host, &dir, &suffix),
            ) => result.unwrap(),
            () = wait_for_marker(&dir, "stop") => return,
        }
        std::fs::write(dir.join("held-result"), "PASS").unwrap();
    } else if let Ok(suffix) = std::env::var("SONGBIRD_GROUP_REVIEW_SUFFIX") {
        assert!(suffix.len() == 8 && suffix.bytes().all(|b| b.is_ascii_hexdigit()));
        tokio::time::timeout(
            std::time::Duration::from_secs(300),
            review_owner(ep, &suffix),
        )
        .await
        .unwrap();
        std::fs::write(dir.join("review-result"), "PASS").unwrap();
    }
    while start.elapsed().as_secs() < 600 {
        if dir.join("stop").exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

async fn later_add(
    a: &mut Phone,
    b: &mut Phone,
    endpoint: &songbird_session::Endpoint,
    path: &std::path::Path,
    g: [u8; 16],
    id: [u8; 16],
) {
    let alice = a.core.account().get().unwrap();
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let mut c = Phone::start("c", path.join("c"), endpoint).await;
    let carol = c.register(&format!("cara{suffix}")).await;
    c.core
        .set_profile("Cara".into(), String::new())
        .await
        .unwrap();
    c.core.set_app_focused(true);
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    // Only the inviter knows Carol. Bob and Carol must explicitly
    // approve fetching each other's missing device lists.
    let sent = c
        .core
        .send_text(alice.id, "contact".into(), None)
        .await
        .unwrap();
    assert_eq!(a.receives(carol.id).await, sent);
    a.core.accept_request(carol.id).await.unwrap();
    let bob = b.core.account().get().unwrap();
    a.core.add_members(g, vec![carol.id]).await.unwrap();
    // Mobile group creation immediately configures the policy and link while
    // other devices can still be waiting for explicit directory review.
    let mut policy = a.core.group_info(g).await.unwrap().policy;
    policy.admins_call = !policy.admins_call;
    a.core.set_group_policy(g, policy).await.unwrap();
    a.core.create_group_link(g, true, 86400, 0).await.unwrap();
    // A post made after admission but before local directory review must
    // stay hidden until verification, then reach both affected readers.
    let pending = a
        .core
        .send_text(g, "awaiting review".into(), None)
        .await
        .unwrap();
    assert!(c.core.message(alice.id, pending).await.unwrap().is_none());
    review_keys(&c, bob.id, ReviewKind::Invitation).await;
    review_keys(b, carol.id, ReviewKind::Addition).await;
    assert_eq!(c.core.group_info(g).await.unwrap().members.len(), 3);
    wait_count(b, g, 3).await;
    assert!(c.core.message(alice.id, id).await.unwrap().is_none());
    wait_for_message(&c, alice.id, pending).await;
    wait_for_message(b, alice.id, pending).await;
    let latest = a.core.send_text(g, "to three".into(), None).await.unwrap();
    wait_for_message(&c, alice.id, latest).await;
    wait_for_message(b, alice.id, latest).await;
    a.core.remove_members(g, vec![carol.id]).await.unwrap();
    wait_count(b, g, 2).await;
    c.stop().await;
}

#[derive(Clone, Copy, Debug)]
enum ReviewKind {
    Invitation,
    Addition,
    Applicant,
}

async fn wait_review(
    phone: &Phone,
    unknown: [u8; 16],
    kind: ReviewKind,
) -> songbird_session::GroupKeyReview {
    let core = &phone.core;
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            // An eligible member may also have seen the link request
            // before a different device admitted this account.
            if let Some(review) = core
                .group_key_reviews()
                .await
                .unwrap()
                .into_iter()
                .find(|r| {
                    r.accounts == [unknown]
                        && r.invitation == matches!(kind, ReviewKind::Invitation)
                        && r.applicant == matches!(kind, ReviewKind::Applicant)
                })
            {
                break review;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap()
}

async fn review_keys(phone: &Phone, unknown: [u8; 16], kind: ReviewKind) {
    let core = &phone.core;
    let review = wait_review(phone, unknown, kind).await;
    core.set_locked(unknown, true).await.unwrap();
    assert!(core.group_key_reviews().await.unwrap().is_empty());
    assert!(core.request_group_keys(review.token.clone()).await.is_err());
    core.set_locked(unknown, false).await.unwrap();
    let mut invalid = review.token.clone();
    invalid.push('0');
    assert!(core.request_group_keys(invalid).await.is_err());
    assert!(
        core.group_key_reviews()
            .await
            .unwrap()
            .iter()
            .any(|r| r.token == review.token)
    );
    let result = core.request_group_keys(review.token.clone()).await;
    assert!(result.is_ok(), "{kind:?} key request failed: {result:?}");
    assert!(core.group_key_reviews().await.unwrap().is_empty());
    assert!(core.request_group_keys(review.token).await.is_err());
}

#[cfg(feature = "dev-tls")]
async fn review_owner(endpoint: &songbird_session::Endpoint, suffix: &str) {
    let dir = tempfile::tempdir().unwrap();
    let mut a = Phone::start("owner", dir.path().join("a"), endpoint).await;
    a.register(&format!("host{suffix}")).await;
    a.core
        .set_profile("Host".into(), String::new())
        .await
        .unwrap();
    a.core.set_app_focused(true);
    let mut peers = Vec::new();
    while peers.len() < 2 {
        let peer = a
            .event(180, |e| match e {
                CoreEvent::Received(Received::Message(m)) => Some(m.author),
                _ => None,
            })
            .await;
        assert!(!peers.contains(&peer));
        a.core.accept_request(peer).await.unwrap();
        peers.push(peer);
    }
    let [first, second]: [[u8; 16]; 2] = peers.clone().try_into().unwrap();
    let g = a
        .core
        .create_group("Lab".into(), vec![first])
        .await
        .unwrap();
    a.receives(first).await;
    a.core.add_members(g, vec![second]).await.unwrap();
    a.core.send_text(g, "verified".into(), None).await.unwrap();
    for peer in peers {
        let expected = if peer == first { 3 } else { 2 };
        while a.core.messages(peer, None, 10).await.unwrap().len() < expected {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }
    a.stop().await;
}

async fn link_case(
    owner: &mut Phone,
    endpoint: &songbird_session::Endpoint,
    path: &std::path::Path,
    g: [u8; 16],
    alice: [u8; 16],
    known: &Phone,
) {
    let a = &owner.core;
    let url = a.create_group_link(g, true, 86400, 1).await.unwrap();
    let mut guest = Phone::start("link", path.join("link"), endpoint).await;
    let suffix = u32::from_le_bytes(random_key()[..4].try_into().unwrap());
    let d = guest.register(&format!("dan{suffix:x}")).await;
    let c = &guest.core;
    c.set_profile("Dan".into(), String::new()).await.unwrap();
    c.set_app_focused(true);
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    assert!(matches!(
        c.join_by_link(url.clone()).await.unwrap(),
        songbird_session::Found::WaitingForApproval
    ));
    review_keys(owner, d.id, ReviewKind::Applicant).await;
    assert_eq!(a.join_requests(g).await.unwrap().first().unwrap().0, d.id);
    assert!(a.answer_join_request(g, d.id, true).await.is_err());
    assert_eq!(a.group_info(g).await.unwrap().members.len(), 1);
    let id = c.send_text(alice, "contact".into(), None).await.unwrap();
    assert_eq!(owner.receives(d.id).await, id);
    let a = &owner.core;
    a.accept_request(d.id).await.unwrap();
    assert_eq!(a.join_requests(g).await.unwrap().first().unwrap().0, d.id);
    assert_eq!(a.group_info(g).await.unwrap().members.len(), 1);
    a.answer_join_request(g, d.id, true).await.unwrap();
    guest
        .event(30, |e| {
            matches!(e,CoreEvent::Received(Received::GroupUpdated{group,..}) if *group==g)
                .then_some(())
        })
        .await;
    wait_count(&guest, g, 2).await;
    assert_eq!(a.join_requests(g).await.unwrap().len(), 0);
    assert!(guest.core.join_by_link(url).await.is_err());
    a.revoke_group_link(g).await.unwrap();
    assert!(a.group_info(g).await.unwrap().link.is_none());
    let auto = a.create_group_link(g, false, 86400, 1).await.unwrap();
    a.set_role(g, d.id, Role::Admin).await.unwrap();
    wait_role(&guest, g, Role::Admin).await;
    assert!(
        guest
            .core
            .group_info(g)
            .await
            .unwrap()
            .link
            .is_some_and(|s| s == auto)
    );
    a.set_role(g, d.id, Role::Member).await.unwrap();
    wait_role(&guest, g, Role::Member).await;
    assert!(guest.core.group_info(g).await.unwrap().link.is_none());
    assert!(
        a.group_info(g)
            .await
            .unwrap()
            .link
            .is_some_and(|s| s == auto)
    );
    // Force the stale-preview race. Another eligible device sees a
    // pending link request before the owner admits the known contact.
    let applicant = known.core.account().get().unwrap().id;
    a.set_app_focused(false);
    known.core.join_by_link(auto).await.unwrap();
    let stale = wait_review(&guest, applicant, ReviewKind::Applicant).await;
    a.set_app_focused(true);
    wait_count(owner, g, 3).await;
    review_keys(known, d.id, ReviewKind::Invitation).await;
    wait_review(&guest, applicant, ReviewKind::Addition).await;
    assert!(
        !guest
            .core
            .group_key_reviews()
            .await
            .unwrap()
            .iter()
            .any(|r| r.token == stale.token)
    );
    assert!(guest.core.request_group_keys(stale.token).await.is_err());
    review_keys(&guest, applicant, ReviewKind::Addition).await;
    wait_count(known, g, 3).await;
    wait_count(&guest, g, 3).await;
    a.revoke_group_link(g).await.unwrap();
    guest.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires an isolated loopback stack and explicit synthetic restore opt-in"]
async fn restored_mailbox() {
    assert_eq!(
        std::env::var("SONGBIRD_GROUP_RESET_LAB").as_deref(),
        Ok("synthetic-only")
    );
    let mut stack = servers().await.unwrap();
    let data = tempfile::tempdir().unwrap();
    let mut a = Phone::start("a", data.path().join("a"), &stack.endpoint).await;
    let mut b = Phone::start("b", data.path().join("b"), &stack.endpoint).await;
    let suffix = u32::from_le_bytes(random_key()[..4].try_into().unwrap());
    let alice = a.register(&format!("anna{suffix:x}")).await;
    let bob = b.register(&format!("brad{suffix:x}")).await;
    for phone in [&a, &b] {
        phone.core.set_app_focused(true);
        phone
            .core
            .set_profile(phone.name.to_owned(), String::new())
            .await
            .unwrap();
    }
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let before = b
        .core
        .send_text(alice.id, "before".into(), None)
        .await
        .unwrap();
    assert_eq!(a.receives(bob.id).await, before);
    a.core.accept_request(bob.id).await.unwrap();
    let g = a
        .core
        .create_group("Lab".into(), vec![bob.id])
        .await
        .unwrap();
    b.event(30, |e| {
        matches!(e,CoreEvent::Received(Received::GroupUpdated{group,..}) if *group==g).then_some(())
    })
    .await;
    b.core.set_app_focused(false);
    b.core.go_offline().unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let direct = a
        .core
        .send_text(bob.id, "offline".into(), None)
        .await
        .unwrap();
    let post = a.core.send_text(g, "retained".into(), None).await.unwrap();
    assert!(b.core.message(alice.id, direct).await.unwrap().is_none());
    assert!(b.core.message(alice.id, post).await.unwrap().is_none());
    a.core.go_offline().unwrap();
    stack.restore_lab().await;
    a.core.reconnect().unwrap();
    b.core.reconnect().unwrap();
    b.core.set_app_focused(true);
    for id in [direct, post] {
        wait_for_message(&b, alice.id, id).await;
    }
    assert!(a.core.message(bob.id, before).await.unwrap().is_some());
    let reply = b.core.send_text(g, "after".into(), None).await.unwrap();
    wait_for_message(&a, bob.id, reply).await;
    let dm = b
        .core
        .send_text(alice.id, "direct reply".into(), None)
        .await
        .unwrap();
    wait_for_message(&a, bob.id, dm).await;
    b.stop().await;
    a.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "explicit role and post races with a stopped third client"]
async fn private_role_races_with_offline_reader() {
    let Some(stack) = servers().await else { return };
    let data = tempfile::tempdir().unwrap();
    let key = random_key();
    let mut a = Phone::start("Alice", data.path().join("a"), &stack.endpoint).await;
    let mut b = Phone::start("Bob", data.path().join("b"), &stack.endpoint).await;
    let mut c = Phone::start_keyed("Cara", data.path().join("c"), &stack.endpoint, key).await;
    let tag = u32::from_le_bytes(random_key()[..4].try_into().unwrap());
    a.register(&format!("anna{tag:x}")).await;
    let bob = b.register(&format!("brad{tag:x}")).await.id;
    let cara = c.register(&format!("cara{tag:x}")).await.id;
    common::phone::group_contacts(&mut a, &mut b, &mut c).await;
    let g = a
        .core
        .create_group("Lab".into(), vec![bob, cara])
        .await
        .unwrap();
    for phone in [&mut b, &mut c] {
        phone
            .event(30, |e| {
                matches!(e,CoreEvent::Received(Received::GroupUpdated{group,..}) if *group==g)
                    .then_some(())
            })
            .await;
        wait_count(phone, g, 3).await;
    }
    c.stop().await;
    let mut expected = Vec::new();
    for round in 0..8 {
        let role = if round % 2 == 0 {
            Role::Admin
        } else {
            Role::Member
        };
        let (change, post) = tokio::join!(
            a.core.set_role(g, bob, role),
            b.core.send_text(g, format!("post {round}"), None)
        );
        change.unwrap();
        let id = post.unwrap();
        wait_role(&b, g, role).await;
        wait_for_message(&a, bob, id).await;
        assert!(b.core.group_key_reviews().await.unwrap().is_empty());
        expected.push(id);
    }
    let mut policy = a.core.group_info(g).await.unwrap().policy;
    policy.admins_send = true;
    a.core.set_group_policy(g, policy).await.unwrap();
    wait_for_policy(&b, g).await;
    assert!(b.core.send_text(g, "denied".into(), None).await.is_err());
    let c = Phone::start_keyed("Cara", data.path().join("c"), &stack.endpoint, key).await;
    c.core.set_app_focused(true);
    wait_for_policy(&c, g).await;
    let info = c.core.group_info(g).await.unwrap();
    assert!(
        info.members
            .iter()
            .any(|m| m.account == bob && m.role == Role::Member)
    );
    assert!(c.core.send_text(g, "denied".into(), None).await.is_err());
    for phone in [&a, &c] {
        let rows = phone.core.messages(g, None, 50).await.unwrap();
        let got: Vec<_> = rows
            .iter()
            .filter(|m| m.author == bob)
            .map(|m| m.id)
            .collect();
        assert_eq!(got, expected);
    }
    c.stop().await;
    b.stop().await;
    a.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn held_sends_require_individual_consent_after_reopen() {
    let Some(mut stack) = servers().await else {
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let key = random_key();
    let mut alice = Phone::start("Alice", data.path().join("a"), &stack.endpoint).await;
    let mut bob = Phone::start_keyed("Bob", data.path().join("b"), &stack.endpoint, key).await;
    let mut cara = Phone::start("Cara", data.path().join("c"), &stack.endpoint).await;
    let suffix = u32::from_le_bytes(random_key()[..4].try_into().unwrap());
    alice.register(&format!("anna{suffix:x}")).await;
    let author = bob.register(&format!("brad{suffix:x}")).await.id;
    let guest = cara.register(&format!("cara{suffix:x}")).await.id;
    common::phone::group_contacts(&mut alice, &mut bob, &mut cara).await;
    let group = alice
        .core
        .create_group("Trip".into(), vec![author])
        .await
        .unwrap();
    bob.event(30, |e| {
        matches!(e,CoreEvent::Received(Received::GroupUpdated{group:g,..}) if *g==group)
            .then_some(())
    })
    .await;
    for phone in [&alice, &bob, &cara] {
        phone.core.go_offline().unwrap();
    }
    stack.stop_lab();
    let first = bob
        .core
        .send_text(group, "hold".into(), None)
        .await
        .unwrap();
    let second = bob
        .core
        .send_text(group, "retry".into(), None)
        .await
        .unwrap();
    assert_eq!(
        bob.core
            .message(author, first)
            .await
            .unwrap()
            .unwrap()
            .status,
        Status::Sending
    );
    let file = bob
        .core
        .send_files(
            group,
            vec![songbird_session::OutgoingFile {
                bytes: vec![7; 4096],
                mime: "application/octet-stream".into(),
                name: "pending.bin".into(),
                ..Default::default()
            }],
            "pending upload".into(),
        )
        .await
        .unwrap()[0];
    bob.stop().await;
    stack.launch_all().await;
    alice.core.reconnect().unwrap();
    cara.core.reconnect().unwrap();
    for phone in [&alice, &cara] {
        common::until(&mut phone.core.link().changes(), 30, |l| {
            (*l == songbird_session::Link::Connected).then_some(())
        })
        .await;
    }
    // A connected WebSocket can precede mailbox readiness. When the
    // change already won, require the journal to finish without a second Add.
    match alice.core.add_members(group, vec![guest]).await {
        Err(CoreError::Messenger(MessengerError::Network)) => wait_count(&alice, group, 3).await,
        result => result.unwrap(),
    }
    cara.event(30, |e| {
        matches!(e,CoreEvent::Received(Received::GroupUpdated{group:g,..}) if *g==group)
            .then_some(())
    })
    .await;
    let bob = Phone::start_keyed("Bob", data.path().join("b"), &stack.endpoint, key).await;
    bob.core.set_app_focused(true);
    wait_count(&bob, group, 3).await;
    verify_held_sends(&bob, &cara, &alice, author, first, second).await;
    verify_held_file(&bob, &cara, &alice, author, file).await;
    bob.stop().await;
    cara.stop().await;
    alice.stop().await;
}

async fn verify_held_sends(
    bob: &Phone,
    cara: &Phone,
    alice: &Phone,
    author: [u8; 16],
    first: [u8; 16],
    second: [u8; 16],
) {
    let review = bob.core.group_key_reviews().await.unwrap().remove(0);
    assert!(review.outgoing);
    assert_eq!(review.preview, "hold");
    assert_eq!(review.recipients.len(), 3);
    let group = bob.core.message(author, first).await.unwrap().unwrap().chat;
    for locked in [group, cara.core.account().get().unwrap().id] {
        bob.core.set_locked(locked, true).await.unwrap();
        assert!(bob.core.group_key_reviews().await.unwrap().is_empty());
        for send in [true, false] {
            assert!(
                bob.core
                    .decide_group_send(review.token.clone(), send)
                    .await
                    .is_err()
            );
        }
        bob.core.set_locked(locked, false).await.unwrap();
        assert_eq!(
            bob.core
                .group_key_reviews()
                .await
                .unwrap()
                .first()
                .unwrap()
                .token,
            review.token
        );
    }
    assert!(
        bob.core
            .request_group_keys(review.token.clone())
            .await
            .is_err()
    );
    assert!(cara.core.message(author, first).await.unwrap().is_none());
    bob.core
        .decide_group_send(review.token.clone(), false)
        .await
        .unwrap();
    assert_eq!(
        bob.core
            .message(author, first)
            .await
            .unwrap()
            .unwrap()
            .status,
        Status::Failed
    );
    assert!(
        bob.core
            .decide_group_send(review.token, true)
            .await
            .is_err()
    );
    let next = bob.core.group_key_reviews().await.unwrap().remove(0);
    assert_eq!(next.preview, "retry");
    assert!(cara.core.message(author, second).await.unwrap().is_none());
    bob.core.decide_group_send(next.token, true).await.unwrap();
    wait_for_message(cara, author, second).await;
    wait_for_message(alice, author, second).await;
    assert!(cara.core.message(author, first).await.unwrap().is_none());
}

async fn verify_held_file(
    bob: &Phone,
    cara: &Phone,
    alice: &Phone,
    author: [u8; 16],
    file: [u8; 16],
) {
    bob.core.resume_uploads().await.unwrap();
    let review = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            if let Some(review) = bob
                .core
                .group_key_reviews()
                .await
                .unwrap()
                .into_iter()
                .next()
            {
                break review;
            }
            assert!(cara.core.message(author, file).await.unwrap().is_none());
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    assert!(review.outgoing);
    assert_eq!(review.preview, "pending upload");
    assert_eq!(review.recipients.len(), 3);
    for phone in [alice, cara] {
        assert!(phone.core.message(author, file).await.unwrap().is_none());
    }
    bob.core
        .decide_group_send(review.token, true)
        .await
        .unwrap();
    for phone in [alice, cara] {
        wait_for_message(phone, author, file).await;
        assert_eq!(
            phone.core.file(author, file, 0).await.unwrap(),
            vec![7; 4096]
        );
    }
    assert!(bob.core.group_key_reviews().await.unwrap().is_empty());
}

#[cfg(feature = "dev-tls")]
async fn wait_for_marker(dir: &std::path::Path, name: &str) {
    while !dir.join(name).is_file() {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

/// Verify a real app's settings write from a different device, then
/// demote the operator while the permissions screen is still visible.
#[cfg(feature = "dev-tls")]
async fn device_admin(endpoint: &songbird_session::Endpoint, dir: &std::path::Path, suffix: &str) {
    let data = tempfile::tempdir().unwrap();
    let mut owner = Phone::start("Host", data.path().join("host"), endpoint).await;
    owner.register(&format!("host{suffix}")).await;
    owner.core.set_app_focused(true);
    owner
        .core
        .set_profile("Host".into(), String::new())
        .await
        .unwrap();
    let sender = owner
        .event(200, |e| match e {
            CoreEvent::Received(Received::Message(m)) if m.chat == m.author => Some(m.author),
            _ => None,
        })
        .await;
    owner.core.accept_request(sender).await.unwrap();
    let group = owner
        .core
        .create_group("Admin lab".into(), vec![sender])
        .await
        .unwrap();
    owner.receives(sender).await;
    let original = owner.core.group_info(group).await.unwrap().policy;
    assert!(!original.admins_send && !original.admins_call);
    owner
        .core
        .set_role(group, sender, Role::Admin)
        .await
        .unwrap();
    std::fs::write(dir.join("promoted"), "READY").unwrap();
    while !owner
        .core
        .group_info(group)
        .await
        .unwrap()
        .policy
        .admins_send
    {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    assert!(
        !owner
            .core
            .group_info(group)
            .await
            .unwrap()
            .policy
            .admins_call
    );
    owner
        .core
        .set_role(group, sender, Role::Member)
        .await
        .unwrap();
    std::fs::write(dir.join("demoted"), "READY").unwrap();
    wait_for_marker(dir, "check").await;
    assert!(
        owner
            .core
            .group_info(group)
            .await
            .unwrap()
            .policy
            .admins_send
    );
    owner.core.set_group_policy(group, original).await.unwrap();
    owner
        .core
        .send_text(group, "Role changed".into(), None)
        .await
        .unwrap();
    std::fs::write(dir.join("restored"), "READY").unwrap();
    let post = owner
        .event(120, |e| match e {
            CoreEvent::Received(Received::Message(m)) if m.chat == group && m.author == sender => {
                Some(m.id)
            }
            _ => None,
        })
        .await;
    assert!(owner.core.message(sender, post).await.unwrap().is_some());
    std::fs::write(dir.join("admin-result"), "PASS").unwrap();
    wait_for_marker(dir, "stop").await;
    owner.stop().await;
}

/// Synthetic host and guest for a physical sender using the actual Requests
/// buttons. Only fixed stage markers leave the test process.
#[cfg(feature = "dev-tls")]
async fn device_held(
    stack: &mut common::Servers,
    host: std::net::Ipv4Addr,
    dir: &std::path::Path,
    suffix: &str,
) {
    let data = tempfile::tempdir().unwrap();
    let mut owner = Phone::start("Host", data.path().join("host"), &stack.endpoint).await;
    let mut guest = Phone::start("Guest", data.path().join("guest"), &stack.endpoint).await;
    let owner_id = owner.register(&format!("host{suffix}")).await.id;
    let guest_id = guest.register(&format!("guest{suffix}")).await.id;
    for phone in [&owner, &guest] {
        phone.core.set_app_focused(true);
        phone
            .core
            .set_profile(phone.name.into(), String::new())
            .await
            .unwrap();
    }
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let contact = guest
        .core
        .send_text(owner_id, "contact".into(), None)
        .await
        .unwrap();
    wait_for_message(&owner, guest_id, contact).await;
    owner.core.accept_request(guest_id).await.unwrap();
    let sender = owner
        .event(150, |e| match e {
            CoreEvent::Received(Received::Message(m))
                if m.author != guest_id && m.chat == m.author =>
            {
                Some(m.author)
            }
            _ => None,
        })
        .await;
    owner.core.accept_request(sender).await.unwrap();
    let group = owner
        .core
        .create_group("Delivery".into(), vec![sender])
        .await
        .unwrap();
    owner.receives(sender).await;
    for phone in [&owner, &guest] {
        phone.core.go_offline().unwrap();
    }
    stack.pause_device_lab(host);
    std::fs::write(dir.join("offline"), "READY").unwrap();
    wait_for_marker(dir, "resume").await;
    stack.launch_all().await;
    for phone in [&owner, &guest] {
        phone.core.reconnect().unwrap();
        common::until(&mut phone.core.link().changes(), 30, |l| {
            (*l == songbird_session::Link::Connected).then_some(())
        })
        .await;
    }
    match owner.core.add_members(group, vec![guest_id]).await {
        Err(CoreError::Messenger(MessengerError::Network)) => wait_count(&owner, group, 3).await,
        result => result.unwrap(),
    }
    review_keys(&guest, sender, ReviewKind::Invitation).await;
    wait_count(&guest, group, 3).await;
    std::fs::write(dir.join("expanded"), "READY").unwrap();
    let post = guest
        .event(260, |e| match e {
            CoreEvent::Received(Received::Message(m)) if m.chat == group && m.author == sender => {
                Some(m.id)
            }
            _ => None,
        })
        .await;
    wait_for_message(&owner, sender, post).await;
    for phone in [&owner, &guest] {
        let rows = phone.core.messages(group, None, 30).await.unwrap();
        let mut sent = rows.iter().filter(|m| m.author == sender);
        let only = sent.next().unwrap();
        assert_eq!(only.id, post);
        if dir.join("attachment").is_file() {
            assert_eq!(
                phone.core.file(sender, post, 0).await.unwrap(),
                vec![7; 4096]
            );
        } else {
            assert!(
                common::phone::text(only)
                    .trim()
                    .eq_ignore_ascii_case("retry")
            );
        }
        assert!(sent.next().is_none());
    }
    guest
        .core
        .send_text(group, "Only retry arrived".into(), None)
        .await
        .unwrap();
    guest.stop().await;
    owner.stop().await;
}

/// Cross two 64-slot catch-up boundaries with one process stopped. The
/// online reader has to see progress *before* the slow reader returns.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "explicit sustained delivery test with disposable services"]
async fn private_backlog_does_not_hold_up_online_members() {
    let Some(stack) = servers().await else { return };
    let data = tempfile::tempdir().unwrap();
    let key = random_key();
    let mut a = Phone::start("Alice", data.path().join("a"), &stack.endpoint).await;
    let mut b = Phone::start("Bob", data.path().join("b"), &stack.endpoint).await;
    let mut c = Phone::start_keyed("Cara", data.path().join("c"), &stack.endpoint, key).await;
    let tag = u32::from_le_bytes(random_key()[..4].try_into().unwrap());
    a.register(&format!("anna{tag:x}")).await;
    let bob = b.register(&format!("brad{tag:x}")).await.id;
    let cara = c.register(&format!("cara{tag:x}")).await.id;
    common::phone::group_contacts(&mut a, &mut b, &mut c).await;
    let g = a
        .core
        .create_group("Lab".into(), vec![bob, cara])
        .await
        .unwrap();
    for phone in [&mut b, &mut c] {
        phone
            .event(30, |e| {
                matches!(e,CoreEvent::Received(Received::GroupUpdated{group,..}) if *group==g)
                    .then_some(())
            })
            .await;
        wait_count(phone, g, 3).await;
    }
    c.stop().await;

    b.core.set_app_focused(true);
    b.core.open_chat(g, 200).await.unwrap();
    let author = a.core.account().get().unwrap().id;
    let mut expected = Vec::new();
    let start = std::time::Instant::now();
    for i in 0..144u32 {
        let id = a
            .core
            .send_text(g, format!("payload {i}"), None)
            .await
            .unwrap();
        expected.push(id);
        if i % 48 == 47 {
            wait_for_message(&b, author, id).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    }
    let delivered = start.elapsed();
    let restart = std::time::Instant::now();
    let c = Phone::start_keyed("Cara", data.path().join("c"), &stack.endpoint, key).await;
    c.core.set_app_focused(true);
    c.core.open_chat(g, 200).await.unwrap();
    wait_for_message(&c, author, *expected.last().unwrap()).await;
    let catchup = restart.elapsed();
    for phone in [&b, &c] {
        let rows = phone.core.messages(g, None, 200).await.unwrap();
        let got: Vec<_> = rows
            .iter()
            .filter(|m| m.author == author)
            .map(|m| m.id)
            .collect();
        assert_eq!(got, expected);
    }
    eprintln!(
        "group messages=144 paced_send_ms={} restart_to_tail_ms={}",
        delivered.as_millis(),
        catchup.as_millis()
    );
    for phone in [c, b, a] {
        phone.stop().await;
    }
}
