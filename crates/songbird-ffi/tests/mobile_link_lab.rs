//! Disposable primary and contact for the app-hosted `LinkedJourneys` tests.
//! No QR payload, account material, message contents or credentials in test output.
#![cfg(feature = "dev-tls")]
#![allow(
    clippy::unwrap_used,
    clippy::too_many_lines,
    clippy::manual_assert_eq,
    reason = "isolated integration fixture, do not print message identifiers in assertions"
)]

mod common;

use common::phone::Phone;
use songbird_session::{BackupConfig, BackupDestination, Endpoint, OutgoingFile};
use std::fs;
use std::path::Path;
use std::time::Duration;

async fn await_marker(root: &Path, marker: &str) {
    tokio::time::timeout(Duration::from_mins(30), async {
        while !root.join(marker).is_file() {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires loopback dev-tls, two local invites and a disposable simulator"]
async fn mobile_link_lab() {
    let lab = std::env::var("SONGBIRD_TEST_LINK_LAB").unwrap();
    let root = Path::new(&lab);
    assert!(
        root.is_dir() && !root.join("ready").exists(),
        "use a fresh private directory"
    );
    let platform = root.file_name().unwrap().to_str().unwrap();
    assert!(matches!(platform, "ios" | "android"));
    let username = if platform == "ios" {
        "qaapplelinkedc"
    } else {
        "qapixellinked"
    };
    let endpoint = std::env::var_os("SONGBIRD_TEST_DEV_ENDPOINT").unwrap();
    let ep = Endpoint::from_json(&fs::read(endpoint).unwrap()).unwrap();
    assert!(ep.dev_ca.is_some() && ep.proxy.is_none());
    assert!(ep.api.starts_with("https://127.0.0.1:"));
    assert!(ep.ws_addr.starts_with("127.0.0.1:"));
    assert!(ep.billing.starts_with("https://127.0.0.1:"));
    assert!(ep.dev_hosts().iter().all(std::net::IpAddr::is_loopback));
    let invites = fs::read_to_string(root.with_extension("invites")).unwrap();
    let mut codes = invites.split_whitespace();
    assert_eq!(codes.clone().count(), 2);
    let data = tempfile::tempdir().unwrap();
    let mut primary = Phone::start("primary", data.path().join("primary"), &ep).await;
    let mut peer = Phone::start("peer", data.path().join("peer"), &ep).await;
    let me = primary
        .register_invited(username, codes.next().map(str::to_owned))
        .await
        .id;
    let them = peer
        .register_invited(&format!("{username}peer"), codes.next().map(str::to_owned))
        .await
        .id;
    primary
        .core
        .set_profile("Sandpiper".into(), "Before handoff".into())
        .await
        .unwrap();
    peer.core
        .set_profile("Osprey".into(), String::new())
        .await
        .unwrap();
    let hello = primary
        .core
        .send_text(them, "First flight".into(), None)
        .await
        .unwrap();
    assert!(peer.receives(me).await == hello);
    peer.core.accept_request(me).await.unwrap();
    let reply = peer
        .core
        .send_text(me, "مرحبا שלום 🐦".repeat(12), None)
        .await
        .unwrap();
    assert!(primary.receives(them).await == reply);
    primary.core.set_app_focused(true);
    peer.core.set_app_focused(true);
    fs::write(root.join("ready"), []).unwrap();
    await_marker(root, "code").await;
    let code = fs::read_to_string(root.join("code")).unwrap();
    fs::remove_file(root.join("code")).unwrap();
    primary.core.link_device(code).await.unwrap();
    fs::write(root.join("paired"), []).unwrap();
    await_marker(root, "synced").await;
    let poll = peer
        .core
        .send_poll(
            me,
            "Pick one".into(),
            vec!["East".into(), "West".into()],
            false,
            Some(1),
        )
        .await
        .unwrap();
    assert!(primary.receives(them).await == poll);
    let place = peer
        .core
        .send_location(me, 40.125, -30.5, "Marker".into(), "Test address".into())
        .await
        .unwrap();
    assert!(primary.receives(them).await == place);
    let sticker = peer.core.send_sticker(me, None, 0).await.unwrap();
    assert!(primary.receives(them).await == sticker);
    let document = OutgoingFile {
        bytes: vec![42; 2048],
        name: "notes.bin".into(),
        mime: "application/octet-stream".into(),
        ..OutgoingFile::default()
    };
    let files = peer
        .core
        .send_files(me, vec![document], "Field notes".into())
        .await
        .unwrap();
    assert!(files.first() == Some(&primary.receives(them).await));
    let end = peer
        .core
        .send_text(me, "Ready to leave".into(), None)
        .await
        .unwrap();
    assert!(primary.receives(them).await == end);
    fs::write(root.join("seeded"), []).unwrap();
    await_marker(root, "offline").await;
    for n in 1..=4 {
        let id = peer
            .core
            .send_text(me, format!("Handoff {n}"), None)
            .await
            .unwrap();
        assert!(primary.receives(them).await == id);
    }
    primary
        .core
        .set_profile("Sandpiper".into(), "After handoff".into())
        .await
        .unwrap();
    // Flush the primary before signalling the parked companion to gather a
    // snapshot. The companion's records sync now has a deterministic change.
    primary
        .core
        .set_backup_config(BackupConfig {
            destination: BackupDestination::Folder,
            folder: data.path().join("snapshots").display().to_string(),
            ..BackupConfig::default()
        })
        .await
        .unwrap();
    primary.core.back_up_now().await.unwrap();
    fs::write(root.join("queued"), []).unwrap();
    await_marker(root, "finish").await;
    peer.stop().await;
    primary.stop().await;
}
