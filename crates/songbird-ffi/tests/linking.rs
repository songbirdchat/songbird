//! Linking a desktop to the account: the desktop never registers; the phone reads its
//! code and links it, as WhatsApp does. Real cores against the real `songbird-api` and
//! `songbird-delivery` on the compose stack: the code, the link, the signed device list, messages
//! reaching both devices and the phone seeing what the desktop sent, the account's profile and
//! profile key reaching the desktop through the synced records, the phone's history coming over
//! to a device linked later, and logging the desktop out.
//!
//! Needs the stack and its settings in the environment (see `common`); skipped without them
//! unless `SONGBIRD_REQUIRE_STACK` is set.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    reason = "tests"
)]

mod common;

use std::time::Duration;

use common::phone::{Phone, text};
use common::{random_key, servers, until};
use songbird_session::{
    ChatNoticeKind, CoreError, CoreEvent, Found, HistoryState, Link, LinkStep, Received,
    SecurityAlert,
};
use tokio::time::timeout;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_phone_links_a_desktop_that_never_registers() {
    let Some(stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let phone_key = random_key();
    let mut ana = Phone::start_keyed("ana", data.path().join("ana"), ep, phone_key).await;
    let mut desk = Phone::start("ana's desktop", data.path().join("desk"), ep).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let (ana_name, ben_name) = (format!("ana{suffix}"), format!("ben{suffix}"));
    let a = ana.register(&ana_name).await;
    let b = ben.register(&ben_name).await;
    ana.core
        .set_profile("Ana".into(), "Architect".into())
        .await
        .unwrap();
    assert!(ana.core.is_main_device());
    assert!(!desk.core.is_main_device());

    // Before a code: nothing to accept; a code that isn't one is refused.
    assert!(matches!(
        desk.core.accept_link().await,
        Err(CoreError::Invalid(_))
    ));
    assert!(matches!(
        ana.core.link_device("SONGBIRD:SAFETY:1234".into()).await,
        Err(CoreError::Invalid(_))
    ));

    // Leaving the QR screen while a long poll is open must release the
    // registration lock immediately. A fresh code can then link normally.
    let _old_code = desk.core.link_code().await.unwrap();
    let (cancelled, ()) = tokio::join!(
        timeout(Duration::from_secs(5), desk.core.accept_link()),
        async {
            tokio::time::sleep(Duration::from_millis(150)).await;
            desk.core.cancel_link().await;
        }
    );
    assert!(matches!(cancelled, Ok(Err(CoreError::Invalid(_)))));

    // The desktop shows its code; the phone reads it; both finish.
    let code = desk.core.link_code().await.unwrap();
    assert!(code.starts_with("SONGBIRD:LINK:"));
    let (accepted, linked) = tokio::join!(desk.core.accept_link(), ana.core.link_device(code));
    linked.unwrap();
    let LinkStep::Linked(d) = accepted.unwrap() else {
        panic!("the desktop wasn't linked");
    };
    assert_eq!(d.id, a.id);
    assert_ne!(d.device, a.device);
    assert_eq!(desk.core.account().get(), Some(d));
    assert!(!desk.core.is_main_device());
    desk.event(30, |e| (*e == CoreEvent::Published).then_some(()))
        .await;
    until(&mut desk.core.link().changes(), 60, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
    // A linked device can't link again, and only the phone changes the device list.
    assert_eq!(desk.core.link_code().await, Err(CoreError::Registered));
    assert_eq!(
        desk.core.remove_device(a.device).await,
        Err(CoreError::Refused(
            "Only your main phone can change your devices.".into()
        ))
    );

    // The signed list names both; each side says which one it is.
    let devices = ana.core.devices().await.unwrap();
    assert_eq!(devices.len(), 2);
    assert!(devices[0].this_device && devices[0].primary && devices[0].name == "This device");
    assert!(devices[1].id == d.device && !devices[1].primary && !devices[1].pending);
    let seen = desk.core.devices().await.unwrap();
    assert!(seen[0].this_device && seen[0].id == d.device);
    ana.core
        .rename_device(d.device, "Work laptop".into())
        .await
        .unwrap();
    assert_eq!(ana.core.devices().await.unwrap()[1].name, "Work laptop");

    // The account's profile reaches the desktop through the synced records.
    desk.core.sync_now();
    let shown = until(&mut desk.core.profile().changes(), 60, |p| {
        (p.name == "Ana").then(|| p.clone())
    })
    .await;
    assert_eq!(shown.username.as_deref(), Some(ana_name.as_str()));
    assert_eq!(shown.about, "Architect");

    // Ben writes to the account: both devices get it.
    let Found::Account { account, .. } = ben.core.find(ana_name.clone()).await.unwrap() else {
        panic!("ben didn't find ana");
    };
    assert_eq!(account, a.id);
    let hello = ben
        .core
        .send_text(a.id, "hi both".into(), None)
        .await
        .unwrap();
    for p in [&mut ana, &mut desk] {
        let got = p.receives(b.id).await;
        assert_eq!(got, hello);
    }
    ana.core.accept_request(b.id).await.unwrap();

    // The desktop answers: Ben gets it from the account, and the phone sees what was sent.
    let answer = desk
        .core
        .send_text(b.id, "from my desk".into(), None)
        .await
        .unwrap();
    let got = ben
        .event(30, |e| match e {
            CoreEvent::Received(Received::Message(m)) if m.id == answer => Some(m.author),
            _ => None,
        })
        .await;
    assert_eq!(got, a.id);
    let on_phone = timeout(Duration::from_secs(30), async {
        loop {
            if let Ok(Some(m)) = ana.core.message(a.id, answer).await {
                return m;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the phone saw what the desktop sent");
    assert_eq!(text(&on_phone), "from my desk");
    assert!(on_phone.mine);

    // The desktop seals with the account's profile key: Ben still reads Ana's profile.
    ben.core.refresh_profile(a.id).await.unwrap();
    assert_eq!(ben.core.known(a.id).await.unwrap().name, "Ana");

    // A group invite targets the whole signed device list. Each leaf
    // receives a separate sealed Welcome but the account appears once.
    for p in [&ana, &desk, &ben] {
        p.core.set_app_focused(true);
    }
    let shared_group = ben
        .core
        .create_group("Devices".into(), vec![a.id])
        .await
        .unwrap();
    for p in [&mut ana, &mut desk] {
        p.event(30, |e| {
            matches!(e,CoreEvent::Received(Received::GroupUpdated {group,..}) if *group==shared_group)
                .then_some(())
        })
        .await;
        assert_eq!(
            p.core.group_info(shared_group).await.unwrap().members.len(),
            2
        );
    }
    for phone in [&ana, &ben] {
        assert!(matches!(
            phone.core.delete_account().await,
            Err(CoreError::Refused(_))
        ));
        assert!(phone.core.account().get().is_some());
    }
    let shared = desk
        .core
        .send_text(shared_group, "both leaves".into(), None)
        .await
        .unwrap();
    for p in [&mut ana, &mut ben] {
        p.event(30,|e| matches!(e,CoreEvent::Received(Received::Message(m)) if m.id==shared && m.chat==shared_group && m.author==a.id).then_some(())).await;
    }
    // With a two-step PIN, a second desktop needs it: the wrong one is refused, the right one
    // links. That desktop then logs itself out.
    let mut desk2 = Phone::start("ana's laptop", data.path().join("desk2"), ep).await;
    ana.core.set_pin("482915".into()).await.unwrap();
    assert!(matches!(
        desk.core.set_pin("123456".into()).await,
        Err(CoreError::Refused(_))
    ));
    assert!(matches!(
        ana.core.set_pin("12".into()).await,
        Err(CoreError::Invalid(_))
    ));
    let code = desk2.core.link_code().await.unwrap();
    let desktop = async {
        assert_eq!(
            desk2.core.accept_link().await.unwrap(),
            LinkStep::NeedsFactor
        );
        assert_eq!(
            desk2.core.link_with_pin("000000".into()).await.unwrap(),
            LinkStep::WrongFactor
        );
        desk2.core.link_with_pin("482915".into()).await.unwrap()
    };
    let (step, linked) = tokio::join!(desktop, ana.core.link_device(code));
    linked.unwrap();
    let LinkStep::Linked(d2) = step else {
        panic!("the laptop wasn't linked with the PIN");
    };
    assert_eq!(d2.id, a.id);
    assert_eq!(ana.core.devices().await.unwrap().len(), 3);

    // The phone's chats come over to the laptop, and a message Ben sends the moment it
    // is linked, before his server may know the laptop, reaches it too: directly or with them.
    // It may meet the laptop before its keys are published: the send then waits, not fails
    let at_link = ben
        .core
        .send_text(a.id, "right as it linked".into(), None)
        .await
        .unwrap();
    let came = until(&mut desk2.core.history().changes(), 120, |h| match h {
        HistoryState::Done { added } => Some(*added),
        HistoryState::Failed => panic!("the history didn't come over"),
        _ => None,
    })
    .await;
    assert!(came >= 2, "the history held the chat so far ({came} new)");
    for (author, id, said) in [
        (b.id, hello, "hi both"),
        (a.id, answer, "from my desk"),
        (b.id, at_link, "right as it linked"),
    ] {
        let m = timeout(Duration::from_secs(30), async {
            loop {
                if let Ok(Some(m)) = desk2.core.message(author, id).await {
                    return m;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("the laptop has \"{said}\""));
        assert_eq!(text(&m), said);
    }
    // The first desktop took its own (what it already had stays as it is).
    assert!(matches!(
        desk.core.history().get(),
        HistoryState::Done { .. }
    ));

    // Security notices: the laptop writes to Ben, whose chat with Ana then says she
    // linked a new device; Ana's desktop is told a device joined the account.
    desk2
        .event(30, |e| (*e == CoreEvent::Published).then_some(()))
        .await;
    ben.core.open_chat(a.id, 50).await.unwrap();
    let fresh = desk2
        .core
        .send_text(b.id, "from the laptop".into(), None)
        .await
        .unwrap();
    assert_eq!(ben.receives(a.id).await, fresh);
    let line = until(&mut ben.core.conversation().changes(), 90, |c| {
        c.notices.first().cloned()
    })
    .await;
    assert_eq!(line.kind, ChatNoticeKind::NewDevices { count: 1 });
    let copy = timeout(Duration::from_secs(30), async {
        loop {
            if let Ok(Some(m)) = desk.core.message(a.id, fresh).await {
                return m;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the desktop got the laptop's copy");
    assert!(copy.mine);
    let alert = desk
        .event(90, |e| match e {
            CoreEvent::Security(a) => Some(*a),
            _ => None,
        })
        .await;
    assert_eq!(alert, SecurityAlert::NewDevices { count: 1 });
    assert!(!desk.core.key_log_forked().get());
    ben.core.close_chat();
    // Linking after enrollment transfers history, never a current leaf.
    desk2.core.set_app_focused(true);
    assert!(
        desk2
            .core
            .send_text(shared_group, "before admission".into(), None)
            .await
            .is_err()
    );
    assert!(
        ben.core
            .add_members(shared_group, vec![a.id])
            .await
            .is_err()
    );
    assert!(
        ana.core
            .group_info(shared_group)
            .await
            .unwrap()
            .missing_devices
    );
    ana.core
        .add_members(shared_group, vec![a.id])
        .await
        .unwrap();
    for (name, phone) in [
        ("primary", &ana),
        ("first desktop", &desk),
        ("second desktop", &desk2),
    ] {
        timeout(Duration::from_secs(30), async {
            loop {
                for review in phone.core.group_key_reviews().await.unwrap() {
                    assert!(review.accounts.iter().all(|id| *id == a.id || *id == b.id));
                    phone.core.request_group_keys(review.token).await.unwrap();
                }
                if phone
                    .core
                    .group_info(shared_group)
                    .await
                    .is_ok_and(|info| info.members.len() == 2)
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{name} did not finish group admission"));
    }
    assert!(
        !ana.core
            .group_info(shared_group)
            .await
            .unwrap()
            .missing_devices
    );
    let late = desk2
        .core
        .send_text(shared_group, "after admission".into(), None)
        .await
        .unwrap();
    ben.event(30,|e|matches!(e,CoreEvent::Received(Received::Message(m)) if m.id==late && m.chat==shared_group && m.author==a.id).then_some(())).await;
    assert!(
        ana.core
            .add_members(shared_group, vec![a.id])
            .await
            .is_err()
    );
    // The operator of the lost laptop cannot sign its own departure.
    // Log it out while the group owner is absent, then require a fresh
    // membership commit before the primary phone can send again.
    ben.core.set_app_focused(false);
    ben.core.go_offline().unwrap();
    ana.core.remove_device(d2.device).await.unwrap();
    // Prove account denial independently of anything the laptop does locally.
    assert!(desk2.core.devices().await.is_err());
    desk2.core.forget_this_device().unwrap();
    assert!(
        !ana.core
            .devices()
            .await
            .unwrap()
            .iter()
            .any(|d| d.id == d2.device)
    );
    assert!(
        ana.core
            .group_info(shared_group)
            .await
            .unwrap()
            .removal_pending
    );
    assert!(
        ana.core
            .send_text(shared_group, "wait".into(), None)
            .await
            .is_err()
    );
    assert!(
        ana.core
            .start_group_call(shared_group, false)
            .await
            .is_err()
    );
    ana.stop().await;
    let mut ana = Phone::start_keyed("ana", data.path().join("ana"), ep, phone_key).await;
    ana.core.set_app_focused(true);
    assert!(
        ana.core
            .group_info(shared_group)
            .await
            .unwrap()
            .removal_pending
    );
    ben.core.reconnect().unwrap();
    ben.core.set_app_focused(true);
    // Distinguish a missing reconnect from a stalled membership change.
    // Keep diagnostics free of account, group, device and key material.
    let mut both_connected = false;
    let mut polls = 0u32;
    let rotation = timeout(Duration::from_secs(60), async {
        while ana
            .core
            .group_info(shared_group)
            .await
            .unwrap()
            .removal_pending
        {
            polls += 1;
            both_connected |= ana.core.link().get() == Link::Connected
                && ben.core.link().get() == Link::Connected;
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    })
    .await;
    if rotation.is_err() {
        // Only query the owner after the original deadline. The query
        // itself must not hold up the failure if its actor is stalled.
        let owner_pending = timeout(Duration::from_secs(2), ben.core.group_info(shared_group))
            .await
            .ok()
            .and_then(Result::ok)
            .map(|info| info.removal_pending);
        panic!(
            "lost laptop rotation timed out: polls={polls} both_connected={both_connected} \
             primary_connected={} owner_connected={} owner_pending={owner_pending:?}",
            ana.core.link().get() == Link::Connected,
            ben.core.link().get() == Link::Connected,
        );
    }
    let id = ana
        .core
        .send_text(shared_group, "remaining devices".into(), None)
        .await
        .unwrap();
    for p in [&mut ben, &mut desk] {
        p.event(30,|e|matches!(e,CoreEvent::Received(Received::Message(m)) if m.id==id && m.chat==shared_group).then_some(())).await;
    }
    ben.core
        .remove_members(shared_group, vec![a.id])
        .await
        .unwrap();
    for p in [&mut ana, &mut desk] {
        p.event(30, |e| {
            matches!(e,CoreEvent::Received(Received::RemovedFromGroup {group}) if *group==shared_group)
                .then_some(())
        })
        .await;
        assert!(
            p.core
                .send_text(shared_group, "removed".into(), None)
                .await
                .is_err()
        );
    }

    ana.core.clear_pin().await.unwrap();
    assert!(matches!(
        ana.core.forget_this_device(),
        Err(CoreError::Invalid(_))
    ));
    assert_eq!(desk2.core.account().get(), None);
    assert_eq!(
        desk2.core.lifecycle().get(),
        songbird_session::Lifecycle::Ready
    );
    // Logged out here, it can be linked again; the phone removes it from the list.
    assert!(desk2.core.link_code().await.is_ok());
    desk2.core.cancel_link().await;

    // The account report says what the server holds, without message content.
    let report = ana.core.account_report().await.unwrap();
    assert!(report.contains("devices"));

    // The phone logs the desktop out.
    ana.core.remove_device(d.device).await.unwrap();
    let left = ana.core.devices().await.unwrap();
    assert_eq!(left.len(), 1);
    assert!(left[0].this_device);
    assert_eq!(
        ana.core.remove_device(a.device).await,
        Err(CoreError::Invalid("this phone can't log itself out"))
    );

    // A verified departure permits local deletion without a second leave.
    ana.core.delete_chat(shared_group).await.unwrap();
    // Deleting the account erases it from the phone; the core stays up with no account.
    ana.core.delete_account().await.unwrap();
    assert_eq!(ana.core.account().get(), None);
    assert_eq!(ana.core.chats().get(), Vec::new());
    assert!(matches!(
        ana.core.devices().await,
        Err(CoreError::NoAccount)
    ));
    assert!(matches!(
        ben.core.find(ana_name.clone()).await,
        Err(CoreError::Refused(_))
    ));

    // Only the creator remains in this group.
    ben.core.delete_account().await.unwrap();
    assert_eq!(ben.core.account().get(), None);

    for p in [ana, desk, ben, desk2] {
        let Phone { core, .. } = p;
        tokio::task::spawn_blocking(move || core.stop())
            .await
            .unwrap();
    }
}
