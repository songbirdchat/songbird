//! Settings → Storage and data (SET-15) with real cores on the compose stack: Manage storage
//! lists the files this device keeps, by chat, with their size, kind and name, and deleting one
//! frees it while its message stays and says so (the server let the file go once everyone had
//! it, so it can't come back); a locked chat's files are left alone. Network usage counts what crossed the network, by lane, until it's reset.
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
use common::{random_key, servers};
use songbird_session::{CoreError, OutgoingFile, StoredKind};
use std::time::Duration;
use tokio::time::timeout;

fn photo(size: usize) -> Vec<OutgoingFile> {
    vec![OutgoingFile {
        bytes: vec![7u8; size],
        mime: "image/jpeg".into(),
        name: "harbour.jpg".into(),
        width: 40,
        height: 30,
        ..OutgoingFile::default()
    }]
}

/// Waits until `phone` keeps file 0 of message (`author`, `id`).
async fn kept(phone: &Phone, author: [u8; 16], id: [u8; 16]) {
    timeout(Duration::from_secs(30), async {
        loop {
            if phone
                .core
                .stored_files()
                .await
                .unwrap()
                .iter()
                .any(|f| f.author == author && f.id == id)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the photo was never kept");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn storage_lists_and_frees_files_and_usage_counts_the_traffic() {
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

    // --- Network usage starts from a reset; messages count as they go and come. A send of
    // Ben's own start-up (keys, syncs) may land just after a reset and is rightly counted, so
    // the reset is made again until nothing is in flight (D-0320).
    let mut fresh = None;
    for _ in 0..10 {
        ben.core.reset_network_usage().await.unwrap();
        let u = ben.core.network_usage().await.unwrap();
        if (u.messages_sent, u.media_received, u.calls_sent) == (0, 0, 0) {
            fresh = Some(u);
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let fresh = match fresh {
        Some(u) => u,
        None => ben.core.network_usage().await.unwrap(),
    };
    assert_eq!(
        (fresh.messages_sent, fresh.media_received, fresh.calls_sent),
        (0, 0, 0)
    );
    assert!(fresh.since_ms > 0);
    ana.core
        .send_text(b.id, "hello ben".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    ben.core.accept_request(a.id).await.unwrap();

    // --- A photo downloads by itself and is kept, with its size, kind and name.
    let id = ana
        .core
        .send_files(b.id, photo(30_000), String::new())
        .await
        .unwrap()[0];
    kept(&ben, a.id, id).await;
    let files = ben.core.stored_files().await.unwrap();
    let f = files.iter().find(|f| f.id == id).unwrap();
    assert_eq!(
        (f.chat, f.idx, f.kind, f.name.as_str(), f.bytes, f.locked),
        (a.id, 0, StoredKind::Photo, "harbour.jpg", 30_000, false)
    );
    let usage = ben.core.network_usage().await.unwrap();
    assert!(usage.media_received >= 30_000, "{usage:?}");
    assert!(
        usage.messages_received > 0 && usage.messages_sent > 0,
        "{usage:?}"
    );
    assert!(usage.since_ms == fresh.since_ms, "{usage:?}");
    let sent = ana.core.network_usage().await.unwrap();
    assert!(sent.media_sent >= 30_000, "{sent:?}");

    // --- A locked chat's files stay, whoever asks.
    ben.core.set_locked(a.id, true).await.unwrap();
    assert!(
        ben.core
            .stored_files()
            .await
            .unwrap()
            .iter()
            .any(|f| f.id == id && f.locked)
    );
    let freed = ben
        .core
        .delete_stored_files(vec![(a.id, id, 0)])
        .await
        .unwrap();
    assert_eq!(freed, 0);
    ben.core.set_locked(a.id, false).await.unwrap();

    // --- Deleting frees it here; the message stays and says the file was removed, and asking
    // for it again is refused here, without a trip to a server that no longer has it.
    let freed = ben
        .core
        .delete_stored_files(vec![(a.id, id, 0)])
        .await
        .unwrap();
    assert_eq!(freed, 30_000);
    assert!(
        !ben.core
            .stored_files()
            .await
            .unwrap()
            .iter()
            .any(|f| f.id == id)
    );
    let m = ben.core.message(a.id, id).await.unwrap().unwrap();
    assert!(!m.downloaded && m.removed);
    assert!(matches!(
        ben.core.file(a.id, id, 0).await,
        Err(CoreError::Invalid(_))
    ));
    // The sender's own copy is untouched.
    assert_eq!(ana.core.file(a.id, id, 0).await.unwrap().len(), 30_000);

    // --- Reset starts again from zero.
    ben.core.reset_network_usage().await.unwrap();
    let after = ben.core.network_usage().await.unwrap();
    assert_eq!((after.media_received, after.messages_sent), (0, 0));
    assert!(after.since_ms >= fresh.since_ms);
}
