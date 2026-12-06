//! Linking a desktop to the account (PHX-M2): the desktop never registers; the phone reads its
//! code and links it, as WhatsApp does. Real cores against the real `songbird-api` and
//! `songbird-delivery` on the compose stack: the code, the link, the signed device list, messages
//! reaching both devices and the phone seeing what the desktop sent, the account's profile and
//! profile key reaching the desktop through the synced records, and logging the desktop out.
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
use songbird_session::{CoreError, CoreEvent, Found, Link, LinkStep, Received};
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
    let suffix = format!("{:x}", u32::from_le_bytes(random_key()[..4].try_into().unwrap()));
    let (ana_name, ben_name) = (format!("ana{suffix}"), format!("ben{suffix}"));
    let a = ana.register(&ana_name).await;
    let b = ben.register(&ben_name).await;
    ana.core.set_profile("Ana".into(), "Architect".into()).await.unwrap();
    assert!(ana.core.is_main_device());
    assert!(!desk.core.is_main_device());

    // Before a code: nothing to accept; a code that isn't one is refused.
    assert!(matches!(desk.core.accept_link().await, Err(CoreError::Invalid(_))));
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
    until(&mut desk.core.link().changes(), 30, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
    // A linked device can't link again, and only the phone changes the device list.
    assert_eq!(desk.core.link_code().await, Err(CoreError::Registered));
    assert_eq!(
        desk.core.remove_device(a.device).await,
        Err(CoreError::Refused("Only your main phone can change your devices.".into()))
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
    let shown = until(&mut desk.core.profile().changes(), 30, |p| {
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
    let hello = ben.core.send_text(a.id, "hi both".into(), None).await.unwrap();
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

    // The phone logs the desktop out.
    ana.core.remove_device(d.device).await.unwrap();
    let left = ana.core.devices().await.unwrap();
    assert_eq!(left.len(), 1);
    assert!(left[0].this_device);
    assert_eq!(
        ana.core.remove_device(a.device).await,
        Err(CoreError::Invalid("this phone can't log itself out"))
    );

    for p in [ana, desk, ben] {
        let Phone { core, .. } = p;
        tokio::task::spawn_blocking(move || core.stop()).await.unwrap();
    }
}
