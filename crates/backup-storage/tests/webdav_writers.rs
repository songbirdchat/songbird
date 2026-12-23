//! Exercise concurrent manifest writes through one adapter without requiring Apache.
#![allow(clippy::unwrap_used, reason = "test fixtures")]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use songbird_backup_format::{OsRng, RecoveryKey, object, schema::Manifest};
use songbird_backup_storage::http::{Http, Request, Response};
use songbird_backup_storage::store::{BackupStore, StoreError};
use songbird_backup_storage::webdav::{WebDavConfig, WebDavStore};
use zeroize::Zeroizing;

#[derive(Default)]
struct Dav {
    locked: Mutex<bool>,
    object: Mutex<Option<Vec<u8>>>,
}

#[async_trait]
impl Http for Dav {
    async fn send(&self, req: Request) -> Result<Response, StoreError> {
        let mut headers = Vec::new();
        let mut body = Vec::new();
        let status = match req.method.as_str() {
            "LOCK" => {
                if std::mem::replace(&mut *self.locked.lock().unwrap(), true) {
                    return Err(StoreError::Unavailable { status: 500 });
                }
                tokio::task::yield_now().await;
                headers.push(("lock-token".to_owned(), "<test>".to_owned()));
                200
            }
            "PUT" => {
                let mut saved = self.object.lock().unwrap();
                if saved.is_some() {
                    412
                } else {
                    *saved = Some(req.body);
                    201
                }
            }
            "GET" => {
                body = self.object.lock().unwrap().clone().unwrap();
                200
            }
            "UNLOCK" => {
                *self.locked.lock().unwrap() = false;
                204
            }
            _ => 400,
        };
        Ok(Response {
            status,
            headers,
            body,
        })
    }
}

#[tokio::test]
async fn one_adapter_serializes_manifest_swaps_and_preserves_remote_errors() {
    let server = Arc::new(Dav::default());
    let store = WebDavStore::new(
        server.clone(),
        &WebDavConfig {
            url: "https://example.test/backup/".into(),
            user: "test".into(),
            password: Zeroizing::new("test".into()),
        },
    )
    .unwrap();
    let keys = RecoveryKey::generate(&mut OsRng).unwrap().derive().unwrap();
    let data = object::seal_manifest(&keys, 1, &Manifest::default(), &mut OsRng).unwrap();
    let (a, b) = tokio::join!(
        store.swap_manifest(0, data.clone()),
        store.swap_manifest(0, data.clone())
    );
    assert!(
        matches!(
            (&a, &b),
            (Ok(()), Err(StoreError::Conflict { current: 1 }))
                | (Err(StoreError::Conflict { current: 1 }), Ok(()))
        ),
        "{a:?} {b:?}"
    );
    assert!(!*server.locked.lock().unwrap());
    assert_eq!(store.manifest().await.unwrap().as_ref(), Some(&data));
    *server.locked.lock().unwrap() = true;
    assert!(matches!(
        store.swap_manifest(0, data).await,
        Err(StoreError::Unavailable { status: 500 })
    ));
}
