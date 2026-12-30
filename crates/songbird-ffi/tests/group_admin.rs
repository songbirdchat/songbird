//! The rest of the core's services with no UI, beside `services.rs`: real cores against
//! the real `songbird-api` and `songbird-delivery` on the compose stack. Forwarding, the
//! disappearing-messages timer, safety numbers and verification, blocking, invites; a group's
//! members, roles, policy, invite link with approval, change log and leaving; channels and
//! communities.
//!
//! Needs the stack and its settings in the environment (see `common`); skipped without them
//! unless `SONGBIRD_REQUIRE_STACK` is set.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "tests"
)]

mod common;

use std::future::Future;
use std::time::Duration;

use common::phone::{Phone, text};
use common::{listed, random_key, servers};
use songbird_session::{CoreError, CoreEvent, Found, GroupPolicy, Received, Role};
use tokio::time::timeout;

/// What `f` answers once it answers something, within `secs`.
async fn eventually<T, Fut: Future<Output = Option<T>>>(
    what: &str,
    secs: u64,
    mut f: impl FnMut() -> Fut,
) -> T {
    timeout(Duration::from_secs(secs), async {
        loop {
            if let Some(v) = f().await {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("waited {secs} s for {what}"))
}

fn joined(gid: [u8; 16]) -> impl FnMut(&CoreEvent) -> Option<()> {
    move |e| {
        matches!(e, CoreEvent::Received(Received::GroupUpdated { group, .. }) if *group == gid)
            .then_some(())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn groups_contacts_and_the_rest_work_with_no_ui() {
    let Some(stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), ep).await;
    let mut cy = Phone::start("cy", data.path().join("cy"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let (ana_name, ben_name, cy_name) = (
        format!("ana{suffix}"),
        format!("ben{suffix}"),
        format!("cy{suffix}"),
    );
    let a = ana.register(&ana_name).await;
    let b = ben.register(&ben_name).await;
    let c = cy.register(&cy_name).await;
    for (p, names) in [
        (&ana, [&ben_name, &cy_name]),
        (&ben, [&ana_name, &cy_name]),
        (&cy, [&ana_name, &ben_name]),
    ] {
        for n in names {
            p.core.find(n.clone()).await.unwrap();
        }
    }

    // --- Invites: made on the server, kept on this device.
    let code = ana.core.create_invite().await.unwrap();
    assert_ne!(code, "");
    assert_eq!(ana.core.my_invites().await.unwrap(), [code]);

    // --- A 1:1 chat: the timer reaches the other side; the safety number is the same on both.
    let first = ana
        .core
        .send_text(b.id, "forward me".into(), None)
        .await
        .unwrap();
    assert_eq!(ben.receives(a.id).await, first);
    ben.core.accept_request(a.id).await.unwrap();
    // Both native menus offer only these exact presets. Verify the
    // receiving side sees each interval and the switch back to Off.
    for expected in [86_400, 604_800, 2_419_200, 0] {
        ana.core.set_timer(b.id, expected).await.unwrap();
        let actual = ben
            .event(30, |e| match e {
                CoreEvent::Received(Received::TimerChanged { chat, secs, .. }) if *chat == a.id => {
                    Some(*secs)
                }
                _ => None,
            })
            .await;
        assert_eq!(actual, expected);
        ben.chats_until(|l| {
            l.iter()
                .find(|x| x.id == a.id && x.timer_secs == expected)
                .map(|_| ())
        })
        .await;
    }
    for unsupported in [5, 3_600, 28_800, 7_776_000] {
        assert!(matches!(
            ana.core.set_timer(b.id, unsupported).await,
            Err(CoreError::Invalid(_))
        ));
    }

    let mine = ana.core.safety(b.id).await.unwrap();
    let theirs = ben.core.safety(a.id).await.unwrap();
    assert_eq!(mine.digits, theirs.digits);
    assert_eq!(mine.digits.chars().filter(char::is_ascii_digit).count(), 60);
    assert!(!mine.verified);
    ana.core.set_verified(b.id, true).await.unwrap();
    assert!(ana.core.safety(b.id).await.unwrap().verified);

    // --- Forwarding: Ben passes Ana's message on to Cy, marked as forwarded.
    let sent = ben.core.forward(a.id, first, vec![c.id]).await.unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(cy.receives(b.id).await, sent[0]);
    let at_cy = cy.core.message(b.id, sent[0]).await.unwrap().unwrap();
    assert_eq!(text(&at_cy), "forward me");
    assert!(at_cy.forwarded);

    // --- Blocking: listed while it lasts; after unblocking, Ben's messages arrive again.
    ana.core.block(b.id).await.unwrap();
    assert!(ana.core.is_blocked(b.id).await.unwrap());
    assert_eq!(ana.core.blocked().await.unwrap(), [b.id]);
    ana.core.unblock(b.id).await.unwrap();
    assert_eq!(ana.core.blocked().await.unwrap(), Vec::<[u8; 16]>::new());
    let again = ben
        .core
        .send_text(a.id, "still here".into(), None)
        .await
        .unwrap();
    assert_eq!(ana.receives(b.id).await, again);

    // --- A group: members added and removed, a role, the policy.
    common::phone::group_contacts(&mut ana, &mut ben, &mut cy).await;
    let gid = listed(|| ana.core.create_group("Team".into(), vec![b.id])).await;
    ben.event(30, joined(gid)).await;
    listed(|| ana.core.add_members(gid, vec![c.id])).await;
    cy.event(30, joined(gid)).await;
    assert_eq!(ana.core.group_info(gid).await.unwrap().members.len(), 3);

    ana.core.set_role(gid, b.id, Role::Admin).await.unwrap();
    let info = ana.core.group_info(gid).await.unwrap();
    assert_eq!(info.my_role, Role::Owner);
    assert!(
        info.members
            .iter()
            .any(|m| m.account == b.id && m.role == Role::Admin)
    );
    eventually("ben to be an admin", 30, || async {
        (ben.core.group_info(gid).await.ok()?.my_role == Role::Admin).then_some(())
    })
    .await;

    // An admin deletes a member's message for everyone; a member can't.
    assert!(ana.core.group_info(gid).await.unwrap().may_moderate);
    assert!(!cy.core.group_info(gid).await.unwrap().may_moderate);
    let post = cy
        .core
        .send_text(gid, "off topic".into(), None)
        .await
        .unwrap();
    assert_eq!(ana.receives(c.id).await, post);
    assert_eq!(ben.receives(c.id).await, post);
    assert!(matches!(
        cy.core.delete_member_message(gid, a.id, post).await,
        Err(CoreError::Refused(_))
    ));
    ben.core
        .delete_member_message(gid, c.id, post)
        .await
        .unwrap();
    for p in [&mut ana, &mut cy] {
        p.event(30, |e| {
            matches!(e, CoreEvent::Received(Received::Deleted { id, .. }) if *id == post)
                .then_some(())
        })
        .await;
    }
    let gone = ana.core.message(c.id, post).await.unwrap().unwrap();
    assert_eq!(gone.body, songbird_session::MessageBody::Deleted);

    let policy = GroupPolicy {
        admins_send: true,
        admins_add: true,
        admins_edit: true,
        admins_call: false,
        approval: true,
    };
    ana.core.set_group_policy(gid, policy).await.unwrap();
    assert_eq!(ana.core.group_info(gid).await.unwrap().policy, policy);
    eventually("the policy to reach cy", 30, || async {
        cy.core
            .group_info(gid)
            .await
            .ok()?
            .policy
            .admins_send
            .then_some(())
    })
    .await;

    ana.core.remove_members(gid, vec![c.id]).await.unwrap();
    cy.event(30, |e| {
        matches!(e, CoreEvent::Received(Received::RemovedFromGroup { group }) if *group == gid)
            .then_some(())
    })
    .await;
    assert_eq!(ana.core.group_info(gid).await.unwrap().members.len(), 2);

    // The server gives each device a budget for group changes (2 a second, a burst of 10): a
    // person tapping through screens stays inside it; this test, at full speed, waits for it.
    tokio::time::sleep(Duration::from_secs(4)).await;

    // --- The invite link, with approval: Cy asks, Ana lets Cy in.
    let url = ana.core.create_group_link(gid, true, 0, 0).await.unwrap();
    assert_eq!(
        ana.core.group_info(gid).await.unwrap().link.as_deref(),
        Some(url.as_str())
    );
    assert_eq!(
        cy.core.join_by_link(url.clone()).await.unwrap(),
        Found::WaitingForApproval
    );
    eventually("cy's request", 30, || async {
        let asked = ana.core.join_requests(gid).await.ok()?;
        asked.iter().any(|(who, _)| *who == c.id).then_some(())
    })
    .await;
    ana.core.answer_join_request(gid, c.id, true).await.unwrap();
    cy.event(30, joined(gid)).await;
    assert_eq!(ana.core.group_info(gid).await.unwrap().members.len(), 3);
    ana.core.revoke_group_link(gid).await.unwrap();

    // The change log says it in words.
    let log = ana.core.change_log(gid).await.unwrap();
    assert!(
        log.iter()
            .any(|l| l.text == "You changed the group's settings")
    );
    assert!(
        log.iter()
            .any(|l| l.text == "You updated the group invite link")
    );
    assert!(
        log.iter()
            .any(|l| l.text == "You revoked the group invite link")
    );
    assert!(log.iter().any(|l| l.text.contains("added")), "{log:?}");

    // Ben, an admin, leaves; Ana's device commits it as it arrives, dropping his role (the
    // roles rule refuses roles that name someone who left). That commit, the channel and the
    // community come out of the same budget as the changes above: wait for it again.
    tokio::time::sleep(Duration::from_secs(4)).await;
    ben.core.leave_group(gid).await.unwrap();
    eventually("ben to be gone", 30, || async {
        let members = ana.core.group_info(gid).await.ok()?.members;
        members.iter().all(|m| m.account != b.id).then_some(())
    })
    .await;

    // --- A channel and a community.
    let ch = ana.core.create_channel("News".into()).await.unwrap();
    let news = ana.core.group_info(ch).await.unwrap();
    assert!(news.channel);
    assert_eq!((news.title.as_str(), news.my_role), ("News", Role::Owner));
    assert!(!news.receipts);
    let channel_link = ana
        .core
        .create_group_link(ch, false, 86400, 1)
        .await
        .unwrap();
    assert_eq!(
        cy.core.join_by_link(channel_link).await.unwrap(),
        Found::WaitingForApproval
    );
    cy.event(30, joined(ch)).await;
    assert_eq!(
        cy.core.group_info(ch).await.unwrap().my_role,
        Role::ReadOnly
    );
    assert!(cy.core.send_text(ch, "denied".into(), None).await.is_err());
    let announcement = ana.core.send_text(ch, "news".into(), None).await.unwrap();
    cy.event(30, |e| matches!(e,CoreEvent::Received(Received::Message(m)) if m.id == announcement && m.chat == ch).then_some(())).await;
    let cid = ana
        .core
        .create_community("Club".into(), vec![c.id])
        .await
        .unwrap();
    cy.event(30, joined(cid)).await;
    assert!(cy.core.community_add_group(cid, gid).await.is_err());
    ana.core.community_add_group(cid, gid).await.unwrap();
    eventually("community link verified by both groups", 30, || async {
        cy.core
            .community_groups(cid)
            .await
            .ok()??
            .contains(&gid)
            .then_some(())
    })
    .await;
    let groups = ana.core.community_groups(cid).await.unwrap().unwrap();
    assert!(groups.contains(&gid));
    assert!(
        ana.core
            .request_space_exit(cid, groups.clone())
            .await
            .is_err()
    );
    assert!(cy.core.request_space_exit(cid, Vec::new()).await.is_err());
    cy.core.set_locked(gid, true).await.unwrap();
    assert!(
        cy.core
            .request_space_exit(cid, groups.clone())
            .await
            .is_err()
    );
    cy.core.set_locked(gid, false).await.unwrap();
    cy.core.set_chat_tone(cid, "Tweet".into()).unwrap();
    ana.core
        .send_text(cid, "Space update".into(), None)
        .await
        .unwrap();
    let tone = cy
        .event(30, |e| match e {
            CoreEvent::Notice(n) if n.chat == cid && n.group => Some(n.tone.clone()),
            _ => None,
        })
        .await;
    assert_eq!(tone, "Tweet");
    cy.core.request_space_exit(cid, groups).await.unwrap();

    for p in [ana, ben, cy] {
        let Phone { core, .. } = p;
        tokio::task::spawn_blocking(move || core.stop())
            .await
            .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn group_creation_limit_is_distinct_from_being_offline() {
    let Some(stack) = servers().await else { return };
    let dir = tempfile::tempdir().unwrap();
    let mut phone = Phone::start("creator", dir.path().join("creator"), &stack.endpoint).await;
    let suffix = u32::from_le_bytes(random_key()[..4].try_into().unwrap());
    phone.register(&format!("creator{suffix:x}")).await;
    // The test deployment has its own budget. Channels and Spaces use the
    // same creation route as groups, including the shared burst of four.
    for i in 1..=4 {
        phone
            .core
            .create_channel(format!("News {i}"))
            .await
            .unwrap();
    }
    for result in [
        phone.core.create_channel("Extra".into()).await,
        phone
            .core
            .create_community("Extra".into(), Vec::new())
            .await,
    ] {
        assert_eq!(
            result,
            Err(CoreError::Refused(
                "Too many groups, channels or Spaces created. Wait a few minutes and try again."
                    .into()
            ))
        );
    }
    phone.stop().await;
}

/// Cy hasn't accepted Ana when she makes a group with Cy in it. Everyone else has a group that
/// works, and Cy joins it as it is by then.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_open_invitation_leaves_the_group_usable() {
    let Some(stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), ep).await;
    let mut cy = Phone::start("cy", data.path().join("cy"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("ana{suffix}")).await;
    let b = ben.register(&format!("ben{suffix}")).await;
    let c = cy.register(&format!("cy{suffix}")).await;
    // Everyone has found the others. Ana is Ben's contact, and nobody is Cy's.
    for p in [&ana, &ben, &cy] {
        p.core.set_app_focused(true);
        p.core
            .set_profile(p.name.to_owned(), String::new())
            .await
            .unwrap();
        for who in ["ana", "ben", "cy"].iter().filter(|who| **who != p.name) {
            p.core.find(format!("{who}{suffix}")).await.unwrap();
        }
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    ana.core
        .send_text(b.id, "hello".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    ben.core.accept_request(a.id).await.unwrap();
    ana.core
        .send_text(c.id, "hello".into(), None)
        .await
        .unwrap();
    cy.receives(a.id).await;

    let g = ana
        .core
        .create_group("Trip".into(), vec![b.id, c.id])
        .await
        .unwrap();
    ben.event(30, joined(g)).await;
    let pending = async |p: &Phone| p.core.group_info(g).await.unwrap().invitations_pending;
    assert!(pending(&ana).await);
    ana.core
        .create_group_link(g, false, 86_400, 0)
        .await
        .expect("a link, although Cy hasn't answered");
    ana.core.set_role(g, b.id, Role::Admin).await.unwrap();
    ana.core
        .send_text(g, "while Cy thinks about it".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    assert!(pending(&ana).await);

    // The app is closed and opened, and only then does Cy accept Ana.
    let ana = ana.restart(ep).await;
    ana.core.set_app_focused(true);
    cy.core.accept_request(a.id).await.unwrap();
    cy.event(30, joined(g)).await;
    cy.core.open_chat(g, 50).await.unwrap();
    cy.conversation_until(|all| {
        all.iter()
            .any(|m| text(m) == "while Cy thinks about it")
            .then_some(())
    })
    .await;
    eventually("the invitation to be taken", 30, async || {
        (!pending(&ana).await).then_some(())
    })
    .await;
    assert_eq!(cy.core.group_info(g).await.unwrap().members.len(), 3);

    for p in [ana, ben, cy] {
        p.stop().await;
    }
}

/// Cy knows Ana and not Ben, whom Ana made an administrator. The service hands Cy nothing that
/// Ben sends him, and yet Cy follows what Ben changes, also with his app closed meanwhile, and
/// can leave the group, also when only administrators write, with nobody but Ben there to see to it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_administrator_nobody_knows_loses_nobody() {
    let Some(stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), ep).await;
    let mut cy = Phone::start("cy", data.path().join("cy"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("ana{suffix}")).await;
    let b = ben.register(&format!("ben{suffix}")).await;
    let c = cy.register(&format!("cy{suffix}")).await;
    for p in [&ana, &ben, &cy] {
        p.core.set_app_focused(true);
        p.core
            .set_profile(p.name.to_owned(), String::new())
            .await
            .unwrap();
    }
    // Everyone has found the others. That makes nobody a contact.
    for p in [&ana, &ben, &cy] {
        for who in ["ana", "ben", "cy"].iter().filter(|who| **who != p.name) {
            p.core.find(format!("{who}{suffix}")).await.unwrap();
        }
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    for (p, id) in [(&mut ben, b.id), (&mut cy, c.id)] {
        ana.core.send_text(id, "hello".into(), None).await.unwrap();
        p.receives(a.id).await;
        p.core.accept_request(a.id).await.unwrap();
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    let g = ana
        .core
        .create_group("Trip".into(), vec![b.id, c.id])
        .await
        .unwrap();
    ben.event(30, joined(g)).await;
    cy.event(30, joined(g)).await;
    ana.core.set_role(g, b.id, Role::Admin).await.unwrap();
    let role = async |p: &Phone, who: [u8; 16]| {
        let info = p.core.group_info(g).await.unwrap();
        let member = info.members.iter().find(|m| m.account == who);
        member.map(|m| m.role)
    };
    eventually("Ben to be an administrator", 30, async || {
        (role(&ben, b.id).await == Some(Role::Admin)).then_some(())
    })
    .await;

    // Cy's app is open for one change, and closed for the next.
    let rules = |admins_add| GroupPolicy {
        admins_send: false,
        admins_add,
        admins_edit: true,
        admins_call: false,
        approval: false,
    };
    ben.core.set_group_policy(g, rules(true)).await.unwrap();
    ben.core
        .send_text(g, "I tidied up the rules".into(), None)
        .await
        .unwrap();
    cy.receives(b.id).await;
    let closed = cy.close().await;
    ben.core.set_role(g, c.id, Role::Moderator).await.unwrap();
    ben.core.set_group_policy(g, rules(false)).await.unwrap();
    ben.core
        .send_text(g, "and once more".into(), None)
        .await
        .unwrap();
    let mut cy = closed.open(ep).await;
    cy.receives(b.id).await;
    assert_eq!(role(&cy, c.id).await, Some(Role::Moderator));
    cy.core
        .send_text(g, "I can write".into(), None)
        .await
        .unwrap();
    ben.receives(c.id).await;
    ana.receives(c.id).await;

    // Cy may only read from now on, and Ana's app is closed: Ben alone sees to it that Cy is out.
    let quiet = GroupPolicy {
        admins_send: true,
        ..rules(false)
    };
    ben.core.set_group_policy(g, quiet).await.unwrap();
    eventually("Cy to see that only administrators write", 30, async || {
        let info = cy.core.group_info(g).await.ok()?;
        info.policy.admins_send.then_some(())
    })
    .await;
    let ana = ana.close().await;
    cy.core.leave_group(g).await.unwrap();
    eventually("Cy to be out", 60, async || {
        role(&ben, c.id).await.is_none().then_some(())
    })
    .await;
    let mut ana = ana.open(ep).await;
    ben.core
        .send_text(g, "just the two of us".into(), None)
        .await
        .unwrap();
    ana.receives(b.id).await;
    assert_eq!(role(&ana, c.id).await, None);

    for p in [ana, ben, cy] {
        p.stop().await;
    }
}
