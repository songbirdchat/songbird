//! Development TLS, against the real api and delivery on the compose stack:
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
    // which then crashes.
    cy.stop().await;
    ana.stop().await;
    ben.stop().await;
}

/// The backend `scripts/dev-app-backend.sh --lan` runs, on this Mac's LAN address, with the CA
/// and certificate `songbird-admin ca dev-lan` made (name-constrained to private ranges): set
/// `SONGBIRD_TEST_DEV_ENDPOINT` to its `target/dev-tls/endpoint.json`. Skipped otherwise: CI
/// has no LAN backend. For invite-only registration, set `SONGBIRD_TEST_DEV_INVITES`
/// to a private file containing two fresh development codes, one per line.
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
    let invites = std::env::var_os("SONGBIRD_TEST_DEV_INVITES")
        .map(|path| std::fs::read_to_string(path).unwrap());
    let mut codes = invites.as_deref().unwrap_or_default().split_whitespace();
    if invites.is_some() {
        assert_eq!(codes.clone().count(), 2, "expected two development invites");
    }
    let a = ana
        .register_invited(&format!("lana{suffix}"), codes.next().map(str::to_owned))
        .await;
    let b = ben
        .register_invited(&format!("lben{suffix}"), codes.next().map(str::to_owned))
        .await;
    let id = ana
        .core
        .send_text(b.id, "over the LAN".into(), None)
        .await
        .unwrap();
    assert_eq!(ben.receives(a.id).await, id);

    // Link previews through the content relay the script runs beside them: a public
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

/// Opt-in. Use two disposable accounts on the private development server.
/// No compiled pass key means the test cannot run even on a debug build.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires two invitations and an isolated TLS server, run scripts/test-pinned-backup.sh"]
async fn pinned_server_backup_restores_on_a_new_phone() {
    use songbird_session::BackupConfig;
    let path = std::env::var_os("SONGBIRD_TEST_PINNED_BACKUP").expect("missing test invitations");
    let (Some(endpoint), Some(key_pin)) = (
        option_env!("SONGBIRD_DEV_ENDPOINT"),
        option_env!("SONGBIRD_DEV_TOKEN_KEY"),
    ) else {
        panic!(
            "run scripts/test-pinned-backup.sh to embed the private test endpoint and public key"
        )
    };
    let ep = songbird_session::Endpoint::from_json(endpoint.as_bytes()).unwrap();
    ep.validate().unwrap();
    assert!(ep.dev_ca.is_some() && !ep.dev_hosts().is_empty());
    assert_eq!(key_pin.len(), 64);
    let invites = std::fs::read_to_string(path).unwrap();
    let mut codes = invites.split_whitespace();
    assert_eq!(codes.clone().count(), 2);
    let data = tempfile::tempdir().unwrap();
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let mut sender = Phone::start("main", data.path().join("main"), &ep).await;
    let mut peer = Phone::start("peer", data.path().join("peer"), &ep).await;
    let a = sender
        .register_invited(&format!("main{suffix}"), codes.next().map(str::to_owned))
        .await;
    let b = peer
        .register_invited(&format!("peer{suffix}"), codes.next().map(str::to_owned))
        .await;
    let id = sender
        .core
        .send_text(b.id, "before backup".into(), None)
        .await
        .unwrap();
    assert_eq!(peer.receives(a.id).await, id);
    let config = BackupConfig {
        on: true,
        include_media: true,
        ..BackupConfig::default()
    };
    sender.core.set_backup_config(config.clone()).await.unwrap();
    let key = sender.core.recovery_key().unwrap();
    for _ in 0..2 {
        let run = sender.core.back_up_now().await.unwrap();
        assert!(run.records > 0);
        let state = sender.core.backup_status().get();
        assert!(state.last_ms > 0 && state.problem.is_none() && state.running.is_none());
    }
    sender.stop().await;
    let restored = Phone::start("new", data.path().join("new"), &ep).await;
    let summary = restored
        .core
        .restore_backup(config, key, None)
        .await
        .unwrap();
    assert!(summary.account_recovered && summary.messages > 0);
    assert!(restored.core.account().get().unwrap().id.eq(&a.id));
    let message = restored.core.message(a.id, id).await.unwrap().unwrap();
    assert_eq!(text(&message), "before backup");
    restored.stop().await;
    peer.stop().await;
}

/// Delay every forwarded delivery chunk, leaving HTTP and the identity of
/// both TLS endpoints unchanged. The test bridge never logs payloads.
async fn delayed_copy(
    mut source: tokio::net::tcp::OwnedReadHalf,
    mut destination: tokio::net::tcp::OwnedWriteHalf,
) -> std::io::Result<()> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut buffer = vec![0; 65536];
    loop {
        let n = source.read(&mut buffer).await?;
        if n == 0 {
            return destination.shutdown().await;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        destination
            .write_all(buffer.get(..n).expect("read within buffer"))
            .await?;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delayed_message_request_survives_reconnect() {
    use songbird_session::Link;
    use tokio::net::{TcpListener, TcpStream};
    let Some(stack) = servers_with(true).await else {
        return;
    };
    let mut delayed = stack.endpoint.clone();
    let upstream = delayed.ws_addr.parse::<std::net::SocketAddr>().unwrap();
    assert!(upstream.ip().is_loopback());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    delayed.ws_addr = listener.local_addr().unwrap().to_string();
    let bridge = tokio::spawn(async move {
        let mut active = tokio::task::JoinSet::new();
        loop {
            let (downstream, _) = listener.accept().await.unwrap();
            active.spawn(async move {
                let (server_in, server_out) = TcpStream::connect(upstream).await?.into_split();
                let (client_in, client_out) = downstream.into_split();
                tokio::try_join!(
                    delayed_copy(client_in, server_out),
                    delayed_copy(server_in, client_out)
                )
            });
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let mut a = Phone::start("a", dir.path().join("a"), &stack.endpoint).await;
    let mut b = Phone::start("b", dir.path().join("b"), &delayed).await;
    let suffix = u32::from_le_bytes(random_key().first_chunk().copied().unwrap());
    let alice = a.register(&format!("tana{suffix:x}")).await;
    let bob = b.register(&format!("tben{suffix:x}")).await;
    b.core.set_app_focused(true);
    let id = a
        .core
        .send_text(bob.id, "Delayed request".into(), None)
        .await
        .unwrap();
    assert_eq!(b.receives(alice.id).await, id);
    b.chats_until(|rows| {
        rows.iter()
            .any(|r| r.request && r.id == alice.id)
            .then_some(())
    })
    .await;
    assert_eq!(b.core.link().get(), Link::Connected);
    b.core.go_offline().unwrap();
    b.core.reconnect().unwrap();
    common::until(&mut b.core.link().changes(), 30, |link| {
        (*link == Link::Connected).then_some(())
    })
    .await;
    let rows = b.core.messages(alice.id, None, 50).await.unwrap();
    assert_eq!(rows.iter().filter(|row| row.id == id).count(), 1);
    assert!(b.core.is_request(alice.id).await.unwrap());
    b.stop().await;
    a.stop().await;
    bridge.abort();
}
