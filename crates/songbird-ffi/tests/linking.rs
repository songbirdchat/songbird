//! Linking a desktop to the account (PHX-M2): the desktop never registers; the phone reads its
//! code and links it, as WhatsApp does. Real cores against the real `songbird-api` and
//! `songbird-delivery` on the compose stack: the code, the link, the signed device list, messages
//! reaching both devices and the phone seeing what the desktop sent, the account's profile and
//! profile key reaching the desktop through the synced records, the phone's history coming over
//! to a device linked later (D-0326), and logging the desktop out.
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
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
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

    // The phone's chats come over to the laptop (D-0326), and a message Ben sends the moment it
    // is linked, before his server may know the laptop, reaches it too: directly or with them.
    // It may meet the laptop before its keys are published: the send then waits, not fails
    // (D-0351).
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

    // Security notices (GAP-3): the laptop writes to Ben, whose chat with Ana then says she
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
    ana.core.clear_pin().await.unwrap();
    assert!(matches!(
        ana.core.forget_this_device(),
        Err(CoreError::Invalid(_))
    ));
    desk2.core.forget_this_device().unwrap();
    assert_eq!(desk2.core.account().get(), None);
    assert_eq!(
        desk2.core.lifecycle().get(),
        songbird_session::Lifecycle::Ready
    );
    // Logged out here, it can be linked again; the phone removes it from the list.
    assert!(desk2.core.link_code().await.is_ok());
    desk2.core.cancel_link().await;
    ana.core.remove_device(d2.device).await.unwrap();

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

    for p in [ana, desk, ben, desk2] {
        let Phone { core, .. } = p;
        tokio::task::spawn_blocking(move || core.stop())
            .await
            .unwrap();
    }
}
