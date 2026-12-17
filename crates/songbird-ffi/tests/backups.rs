//! Backups, restore, account recovery and the transfer (PHX-M2, D-0224). Real cores against the
//! real `songbird-api` (with its vault and token keys) and `songbird-delivery` on the compose
//! stack: a phone backs up to the server's vault (with blinded day passes), a folder and an S3
//! bucket on `RustFS`; a new phone with no account restores with the recovery key, which
//! recovers the account as its main phone, brings the messages back and writes to a contact
//! again; a mistyped key is refused; and the transfer moves the account to another new phone
//! over the local network once both show the same digits.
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

use common::phone::{Phone, text};
use common::{random_key, servers, until};
use songbird_session::{
    BackupConfig, BackupDestination, CoreError, NextcloudAccount, S3Account, TransferState,
};

/// The texts of the chat with `peer`, oldest first.
async fn texts(phone: &Phone, peer: [u8; 16]) -> Vec<String> {
    phone
        .core
        .messages(peer, None, 50)
        .await
        .unwrap()
        .iter()
        .map(|m| text(m).to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_backup_brings_the_account_back_on_a_new_phone() {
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
    ana.core
        .set_profile("Ana".into(), "Architect".into())
        .await
        .unwrap();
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
    assert_eq!(texts(&ana, b.id).await, ["hello ben", "hi ana"]);

    // --- The recovery key: made once, the same every time it's shown.
    let key = ana.core.recovery_key().unwrap();
    assert_eq!(ana.core.recovery_key().unwrap(), key);
    assert_eq!(key.split('-').count(), 16, "{key:?} in groups of four");

    // --- Settings are checked before they're kept.
    let bad = BackupConfig {
        destination: BackupDestination::Nextcloud,
        ..BackupConfig::default()
    };
    assert!(matches!(
        ana.core.set_backup_config(bad).await,
        Err(CoreError::Invalid(_))
    ));
    let google = BackupConfig {
        destination: BackupDestination::GoogleDrive,
        ..BackupConfig::default()
    };
    assert!(ana.core.set_backup_config(google).await.is_err());

    // --- To the server's vault: blinded day passes and a creation token, then the backup.
    let server = BackupConfig {
        on: true,
        ..BackupConfig::default()
    };
    ana.core.set_backup_config(server.clone()).await.unwrap();
    assert_eq!(ana.core.backup_config().await.unwrap(), server);
    let first = ana.core.back_up_now().await.unwrap();
    assert!(first.records >= 4, "{first:?}");
    assert!(first.uploaded > 0);
    let status = ana.core.backup_status().get();
    assert!(status.running.is_none() && status.last_ms > 0 && status.problem.is_none());
    // Again: nothing new to upload beyond the manifest's own chunks.
    let again = ana.core.back_up_now().await.unwrap();
    assert!(
        again.uploaded <= first.uploaded,
        "{again:?} after {first:?}"
    );

    // --- A backup frozen mid-way (as when iOS ends the app's background time) is stopped:
    // "Backing up…" ends, Back up now works again and the last backup is still the last.
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = silent.local_addr().unwrap();
    let held = tokio::spawn(async move {
        // Accepts and never answers: the backup waits on it.
        let mut open = Vec::new();
        while let Ok((c, _)) = silent.accept().await {
            open.push(c);
        }
    });
    let frozen = BackupConfig {
        destination: BackupDestination::Nextcloud,
        nextcloud: NextcloudAccount {
            url: format!("https://{addr}/dav"),
            user: "ana".into(),
            password: "app-password".into(),
        },
        ..BackupConfig::default()
    };
    ana.core.set_backup_config(frozen).await.unwrap();
    let before = ana.core.backup_status().get().last_ms;
    let mut progress = ana.core.backup_status().changes();
    let (stopped, ()) = tokio::join!(ana.core.back_up_now(), async {
        until(&mut progress, 20, |s| s.running.map(|_| ())).await;
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        ana.core.stop_backup();
    });
    assert!(matches!(stopped, Err(CoreError::Refused(_))), "{stopped:?}");
    let status = ana.core.backup_status().get();
    assert!(
        status.running.is_none(),
        "the stopped backup still shows as running"
    );
    assert_eq!(
        status.last_ms, before,
        "a stopped backup isn't the last one"
    );
    ana.core.stop_backup(); // none going on: nothing happens
    held.abort();
    ana.core.set_backup_config(server.clone()).await.unwrap();
    ana.core.back_up_now().await.unwrap();

    // --- To a folder, and to an S3 bucket on the stack's RustFS.
    let folder = BackupConfig {
        destination: BackupDestination::Folder,
        folder: data.path().join("backups").display().to_string(),
        ..BackupConfig::default()
    };
    ana.core.set_backup_config(folder.clone()).await.unwrap();
    ana.core.back_up_now().await.unwrap();
    let s3_addr = std::env::var("SONGBIRD_TEST_RUSTFS").unwrap();
    let (access, secret) = (
        std::env::var("SONGBIRD_TEST_RUSTFS_ACCESS_KEY").unwrap(),
        std::env::var("SONGBIRD_TEST_RUSTFS_SECRET_KEY").unwrap(),
    );
    let bucket = "songbird-backup-app-test";
    songbird_s3::Client::new(songbird_s3::Config::new(
        s3_addr.clone(),
        bucket.into(),
        songbird_types::Secret::new(access.clone()),
        songbird_types::Secret::new(secret.clone()),
    ))
    .unwrap()
    .create_bucket()
    .await
    .unwrap();
    let s3 = BackupConfig {
        destination: BackupDestination::S3,
        s3: S3Account {
            endpoint: format!("http://{s3_addr}"),
            bucket: bucket.into(),
            region: String::new(),
            access_key: access,
            secret_key: secret,
        },
        ..BackupConfig::default()
    };
    ana.core.set_backup_config(s3.clone()).await.unwrap();
    ana.core.back_up_now().await.unwrap();

    // --- A new phone, no account. A mistyped key is refused before anything is read.
    let mut ana2 = Phone::start("ana's new phone", data.path().join("ana2"), ep).await;
    let mut typo = key.clone();
    let last = typo.pop().unwrap();
    typo.push(if last == 'A' { 'B' } else { 'A' });
    let refused = ana2
        .core
        .restore_backup(server.clone(), typo, None)
        .await
        .unwrap_err();
    assert!(matches!(refused, CoreError::Refused(_)), "{refused:?}");
    assert!(ana2.core.account().get().is_none());

    // --- Restoring from the vault recovers the account here, as its main phone.
    let got = ana2
        .core
        .restore_backup(server.clone(), key.clone(), None)
        .await
        .unwrap();
    assert!(got.account_recovered, "{got:?}");
    assert_eq!((got.chats, got.messages), (1, 2), "{got:?}");
    let now = ana2.core.account().get().unwrap();
    assert_eq!(now.id, a.id);
    assert!(ana2.core.is_main_device());
    assert_eq!(texts(&ana2, b.id).await, ["hello ben", "hi ana"]);
    ana2.chats_until(|c| c.iter().any(|c| c.id == b.id).then_some(()))
        .await;

    until(&mut ana2.core.profile().changes(), 30, |p| {
        (p.name == "Ana").then_some(())
    })
    .await;
    // The key came with it, and backups go on where they were.
    assert_eq!(ana2.core.recovery_key().unwrap(), key);
    assert!(ana2.core.backup_config().await.unwrap().on);
    until(&mut ana2.core.link().changes(), 30, |l| {
        (*l == songbird_session::Link::Connected).then_some(())
    })
    .await;

    // --- It writes to Ben, who reads it from the same account, and Ben's answer arrives.
    ana2.core
        .send_text(b.id, "new phone".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    assert_eq!(
        texts(&ben, a.id).await.last().map(String::as_str),
        Some("new phone")
    );
    ben.core
        .send_text(a.id, "got it".into(), None)
        .await
        .unwrap();
    ana2.receives(b.id).await;

    // --- The folder's and the bucket's backups open too (into the account now here).
    for from in [folder, s3] {
        let got = ana2
            .core
            .restore_backup(from, key.clone(), None)
            .await
            .unwrap();
        assert!(!got.account_recovered);
        assert_eq!(got.messages, 2);
    }

    // --- The transfer: another new phone listens, the old one connects, both show the
    //     same digits, and only after "they match" does anything move.
    let mut ana3 = Phone::start("ana's newest phone", data.path().join("ana3"), ep).await;
    let code = ana3.core.transfer_listen().await.unwrap();
    assert!(matches!(
        ana2.core.transfer_listen().await,
        Err(CoreError::Registered)
    ));
    let digits = ana2.core.transfer_connect(code).await.unwrap();
    let shown = until(&mut ana3.core.transfer_state().changes(), 30, |s| match s {
        TransferState::Compare { digits } => Some(*digits),
        _ => None,
    })
    .await;
    assert_eq!(shown, digits);
    assert!(ana3.core.account().get().is_none());
    ana3.core.transfer_confirm(true);
    ana2.core.transfer_send().await.unwrap();
    let moved = until(&mut ana3.core.transfer_state().changes(), 60, |s| match s {
        TransferState::Done(r) => Some(Ok(*r)),
        TransferState::Failed(why) => Some(Err(why.clone())),
        _ => None,
    })
    .await
    .unwrap();
    assert!(moved.account_recovered, "{moved:?}");
    assert!(moved.messages >= 4, "{moved:?}");
    assert_eq!(ana3.core.account().get().unwrap().id, a.id);
    assert!(texts(&ana3, b.id).await.contains(&"got it".to_owned()));
    until(&mut ana3.core.link().changes(), 30, |l| {
        (*l == songbird_session::Link::Connected).then_some(())
    })
    .await;
    ana3.core
        .send_text(b.id, "moved again".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    drop(ana);
    let _ = ana3.events.try_recv();
}
