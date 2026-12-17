//! Development TLS (D-0215, D-0221), against the real api and delivery on the compose stack:
//! both serve TLS with a certificate from a development CA, and cores built with `dev-tls`
//! reach them with that CA pinned to the backend's address. Without the CA, the same backend is
//! refused: no core falls back to plain connections or to trusting it.
//!
//! Runs only with `--features dev-tls` (CI's core job runs it so); needs the stack, as
//! `two_cores.rs` says.
#![cfg(feature = "dev-tls")]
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
use common::{random_key, servers_with};
use songbird_session::{CoreEvent, MessageBody, OutgoingFile, Received};
use tokio::time::timeout;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cores_reach_a_development_backend_over_its_pinned_ca() {
    let Some(stack) = servers_with(true).await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let ep = &stack.endpoint;
    assert!(ep.api.starts_with("https://") && ep.delivery_tls());
    let data = tempfile::tempdir().unwrap();
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );

    // Registration (the api over TLS), then delivery's connection (TLS, the exporter signed).
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), ep).await;
    let a = ana.register(&format!("tana{suffix}")).await;
    let b = ben.register(&format!("tben{suffix}")).await;

    let hello = ana
        .core
        .send_text(b.id, "over development TLS".into(), None)
        .await
        .unwrap();
    assert_eq!(ben.receives(a.id).await, hello);
    let got = ben.core.message(a.id, hello).await.unwrap().unwrap();
    assert_eq!(text(&got), "over development TLS");

    // A file: uploaded and downloaded through the api's TLS.
    let bytes: Vec<u8> = (0..50_000u32)
        .map(|i| u8::try_from(i % 251).unwrap())
        .collect();
    let ids = ana
        .core
        .send_files(
            b.id,
            vec![OutgoingFile {
                bytes: bytes.clone(),
                mime: "application/octet-stream".into(),
                name: "notes.bin".into(),
                ..OutgoingFile::default()
            }],
            String::new(),
        )
        .await
        .unwrap();
    ben.event(30, |e| match e {
        CoreEvent::Received(Received::Message(m)) if m.id == ids[0] => Some(()),
        _ => None,
    })
    .await;
    timeout(Duration::from_secs(30), async {
        while !ben
            .core
            .message(a.id, ids[0])
            .await
            .unwrap()
            .unwrap()
            .downloaded
        {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the file never downloaded over TLS");

    // The same backend without the CA: Mozilla's roots refuse its certificate, and nothing
    // falls back.
    let mut bare = ep.clone();
    bare.dev_ca = None;
    let cy = Phone::start("cy", data.path().join("cy"), &bare).await;
    assert!(
        cy.core
            .register_with_username(None, format!("tcy{suffix}"))
            .await
            .is_err(),
        "a core without the development CA reached the backend"
    );

    // Stopped, not dropped: a dropped core's threads can still run as the process exits,
    // which then crashes (D-0320).
    cy.stop().await;
    ana.stop().await;
    ben.stop().await;
}

/// The backend `scripts/dev-app-backend.sh --lan` runs, on this Mac's LAN address, with the CA
/// and certificate `songbird-admin ca dev-lan` made (name-constrained to private ranges): set
/// `SONGBIRD_TEST_DEV_ENDPOINT` to its `target/dev-tls/endpoint.json`. Skipped otherwise: CI
/// has no LAN backend.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_core_reaches_the_lan_backend_the_script_runs() {
    let Some(path) = std::env::var_os("SONGBIRD_TEST_DEV_ENDPOINT") else {
        eprintln!("skipped: SONGBIRD_TEST_DEV_ENDPOINT isn't set");
        return;
    };
    let ep = songbird_session::Endpoint::from_json(&std::fs::read(path).unwrap()).unwrap();
    assert!(ep.dev_ca.is_some() && !ep.dev_hosts().is_empty());
    let data = tempfile::tempdir().unwrap();
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let mut ana = Phone::start("ana", data.path().join("ana"), &ep).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), &ep).await;
    let a = ana.register(&format!("lana{suffix}")).await;
    let b = ben.register(&format!("lben{suffix}")).await;
    let id = ana
        .core
        .send_text(b.id, "over the LAN".into(), None)
        .await
        .unwrap();
    assert_eq!(ben.receives(a.id).await, id);

    // Link previews through the content relay the script runs beside them (D-0222): a public
    // page, fetched with TLS end to end with the site, sent inside the message.
    if ep.content_relay.is_some() {
        let text = "look at https://www.rust-lang.org/ today".to_owned();
        let card = ana.core.link_preview(text.clone()).await.unwrap();
        let card = card.expect("no preview through the relay");
        assert_eq!(card.url, "https://www.rust-lang.org/");
        assert!(card.title.contains("Rust"), "{card:?}");
        let id = ana.core.send_text(b.id, text, None).await.unwrap();
        assert_eq!(ben.receives(a.id).await, id);
        let got = ben.core.message(a.id, id).await.unwrap().unwrap();
        assert!(
            matches!(&got.body, MessageBody::Text { link: Some(l), .. } if *l == card),
            "{:?}",
            got.body
        );
    }
    ana.stop().await;
    ben.stop().await;
}
