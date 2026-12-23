//! An eager thumbnail, manual open and larger preview may race for the same
//! attachment. Each must still read it when the first download is confirmed.
#![allow(
    clippy::indexing_slicing,
    clippy::manual_assert_eq,
    clippy::assert_is_empty,
    reason = "fixed fixture positions and assertions that must not print keys, identifiers or media"
)]
#![allow(clippy::unwrap_used, reason = "live fixture assertions")]

#[allow(clippy::too_many_lines, reason = "shared local service fixture")]
mod common;

use common::{phone::Phone, random_key, servers};
use futures_util::{StreamExt as _, future::join_all, stream::FuturesUnordered};
use songbird_session::{CoreError, OutgoingFile};
use std::time::Duration;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn overlapping_downloads_keep_the_last_recipients_file() {
    let Some(stack) = servers().await else { return };
    let data = tempfile::tempdir().unwrap();
    let mut sender = Phone::start("sender", data.path().join("a"), &stack.endpoint).await;
    let mut reader = Phone::start("reader", data.path().join("b"), &stack.endpoint).await;
    let suffix = u32::from_le_bytes(random_key()[..4].try_into().unwrap());
    let a = sender.register(&format!("sender{suffix:x}")).await.id;
    let b = reader.register(&format!("reader{suffix:x}")).await.id;
    sender
        .core
        .send_text(b, "start".into(), None)
        .await
        .unwrap();
    reader.receives(a).await;
    reader.core.accept_request(a).await.unwrap();
    reader
        .core
        .send_text(a, "accepted".into(), None)
        .await
        .unwrap();
    sender.receives(b).await;
    for auto in [false, true] {
        let c = &reader.core;
        let mut settings = c.settings().get();
        settings.auto_photos = (auto, auto);
        c.set_settings(settings).await.unwrap();
        for n in 1..=4 {
            let bytes = vec![n; 16_384];
            let photo = OutgoingFile {
                bytes: bytes.clone(),
                mime: "image/jpeg".into(),
                width: 40,
                height: 30,
                ..OutgoingFile::default()
            };
            let id = sender
                .core
                .send_files(b, vec![photo], "Ridge".into())
                .await
                .unwrap()[0];
            assert!(reader.receives(a).await == id);
            let c = &reader.core;
            if n == 4 {
                // Delete at the first successful open, with the other 39
                // requests outstanding. A reader may already have the bytes
                // or observe the deletion, but must never store them again.
                let mut pending = (0..40)
                    .map(|_| c.file(a, id, 0))
                    .collect::<FuturesUnordered<_>>();
                assert!(pending.next().await.unwrap().unwrap() == bytes);
                assert_eq!(pending.len(), 39);
                assert_eq!(
                    c.delete_stored_files(vec![(a, id, 0)]).await.unwrap(),
                    16_384
                );
                while let Some(read) = pending.next().await {
                    match read {
                        Ok(got) => assert!(got == bytes),
                        Err(err) => assert!(matches!(
                            err,
                            CoreError::Invalid(
                                "this file was deleted from this device to free space"
                            )
                        )),
                    }
                }
            } else {
                let reads = join_all((0..40).map(|delay| async move {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    c.file(a, id, 0).await
                }))
                .await;
                for read in reads {
                    assert!(read.unwrap() == bytes, "wrong file, auto={auto}");
                }
                assert_eq!(
                    c.delete_stored_files(vec![(a, id, 0)]).await.unwrap(),
                    16_384
                );
            }
            assert!(c.stored_files().await.unwrap().iter().all(|f| f.id != id));
            assert!(c.file(a, id, 0).await.is_err());
        }
    }
    reader.stop().await;
    sender.stop().await;
}
