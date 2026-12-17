//! Contacts' names and photos come with the history (D-0326) and with a backup: a device that
//! got its chats from the phone, or from a restore, shows each person as the phone does, with
//! no "Songbird user …" stand-in, without anyone writing again and without opening a profile.
//! Real cores against the real `songbird-api` and `songbird-delivery` on the compose stack.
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

use common::phone::Phone;
use common::{random_key, servers, until};
use songbird_session::{BackupConfig, BackupDestination, HistoryState, LinkStep};

/// Ben's photo: the core seals whatever bytes it is given.
const PHOTO: &[u8] = b"\xff\xd8\xff\xe0 ben's photo \xff\xd9";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_linked_device_and_a_restored_phone_know_everyone_by_name() {
    let Some(stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("ana{suffix}")).await;
    let b = ben.register(&format!("ben{suffix}")).await;
    ben.core
        .set_profile("Ben Builder".into(), String::new())
        .await
        .unwrap();
    ben.core.set_avatar(PHOTO.to_vec()).await.unwrap();

    // Ana and Ben talk; Ana's phone learns Ben's name and photo from his key.
    ana.core
        .send_text(b.id, "hello ben".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    ben.core.accept_request(a.id).await.unwrap();
    ben.core
        .send_text(a.id, "hi ana".into(), None)
        .await
        .unwrap();
    ana.receives(b.id).await;
    ana.chats_until(|c| {
        c.iter()
            .any(|c| c.id == b.id && c.title == "Ben Builder")
            .then_some(())
    })
    .await;
    assert_eq!(ana.core.avatar(b.id).await.unwrap().as_deref(), Some(PHOTO));

    // A tablet links. Ben writes nothing after; the tablet has only the history.
    let tab = Phone::start("ana's tablet", data.path().join("tab"), ep).await;
    let code = tab.core.link_code().await.unwrap();
    let (accepted, linked) = tokio::join!(tab.core.accept_link(), ana.core.link_device(code));
    linked.unwrap();
    assert!(matches!(accepted.unwrap(), LinkStep::Linked(_)));
    until(&mut tab.core.history().changes(), 120, |h| match h {
        HistoryState::Done { .. } => Some(()),
        HistoryState::Failed => panic!("the history didn't come over"),
        _ => None,
    })
    .await;
    tab.chats_until(|c| {
        c.iter()
            .any(|c| c.id == b.id && c.title == "Ben Builder")
            .then_some(())
    })
    .await;
    assert_eq!(tab.core.known(b.id).await.unwrap().name, "Ben Builder");
    assert_eq!(
        tab.core.avatar(b.id).await.unwrap().as_deref(),
        Some(PHOTO),
        "the photo opens on the tablet with the key that came over"
    );

    // A backup restored on a new phone (the app deleted and installed again) knows him too.
    let folder = BackupConfig {
        destination: BackupDestination::Folder,
        folder: data.path().join("backups").display().to_string(),
        ..BackupConfig::default()
    };
    ana.core.set_backup_config(folder.clone()).await.unwrap();
    ana.core.back_up_now().await.unwrap();
    let key = ana.core.recovery_key().unwrap();
    ana.stop().await;
    let ana2 = Phone::start("ana again", data.path().join("ana2"), ep).await;
    let got = ana2.core.restore_backup(folder, key, None).await.unwrap();
    assert!(got.account_recovered, "{got:?}");
    ana2.chats_until(|c| {
        c.iter()
            .any(|c| c.id == b.id && c.title == "Ben Builder")
            .then_some(())
    })
    .await;
    assert_eq!(
        ana2.core.avatar(b.id).await.unwrap().as_deref(),
        Some(PHOTO)
    );

    tab.stop().await;
    ana2.stop().await;
    ben.stop().await;
}
