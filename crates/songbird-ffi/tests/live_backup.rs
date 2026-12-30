//! Run only with scripts/test-live-backup.sh on an authorized Unix host.
//! All three profiles are fresh. Never accept a path to an existing account.
//! Cleanup needs the account's day pass, so remove the backup before its owner.
#![cfg(unix)]
#![forbid(unsafe_code)]
#![allow(
    clippy::print_stderr,
    reason = "only constant stage markers for coordinating the AVD"
)]

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt as _;
use songbird_session::{
    Account, BackupConfig, BackupDestination, Config, Core, CoreError, CoreEvent, Endpoint,
    Lifecycle, Link, MessageBody, Platform, PlatformError, RegisterError, VaultKey,
};
use tokio::time::{sleep, timeout};
use zeroize::Zeroizing;

type Check<T = ()> = Result<T, &'static str>;
type Id = [u8; 16];
type Secret = Zeroizing<String>;

fn require(ok: bool, failure: &'static str) -> Check {
    if ok { Ok(()) } else { Err(failure) }
}

fn private_file(path: &Path, max: u64) -> Check<Secret> {
    let bad = "expected a private, bounded, regular 0600 file";
    let before = path.symlink_metadata().map_err(|_| bad)?;
    require(
        before.is_file() && before.mode() & 0o777 == 0o600 && before.nlink() == 1,
        bad,
    )?;
    let file = File::open(path).map_err(|_| bad)?;
    let m = file.metadata().map_err(|_| bad)?;
    require(
        m.dev() == before.dev() && m.ino() == before.ino() && m.len() <= max,
        bad,
    )?;
    let mut value = Secret::default();
    let n = file
        .take(max + 1)
        .read_to_string(&mut value)
        .map_err(|_| bad)?;
    require(n > 0 && u64::try_from(n).is_ok_and(|n| n <= max), bad)?;
    Ok(value)
}

fn read_invites(path: &Path) -> Check<[Secret; 2]> {
    let bad = "expected two distinct standard Songbird invitation codes, one per line";
    let file = private_file(path, 132)?;
    let mut lines = file.lines();
    let code = |line: Option<&str>| -> Check<Secret> {
        let line = line.ok_or(bad)?;
        let value = Secret::new(line.chars().filter(|c| *c != '-').collect());
        require(
            line.len() <= 64
                && value.len() == 24
                && value
                    .bytes()
                    .all(|b| b"0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(&b)),
            bad,
        )?;
        Ok(value)
    };
    let a = code(lines.next())?;
    let b = code(lines.next())?;
    require(a != b && lines.next().is_none(), bad)?;
    Ok([a, b])
}

fn fcm_token(opt_in: Option<&str>, file: Option<&Path>) -> Check<Option<Secret>> {
    match (opt_in, file) {
        (None, None) => Ok(None),
        (Some("disposable-avd"), Some(path)) => {
            let raw = private_file(path, 4098)?;
            let token = raw.trim_end_matches(['\r', '\n']);
            require(
                (1..=4096).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic()),
                "invalid FCM token file",
            )?;
            Ok(Some(Secret::new(token.to_owned())))
        }
        _ => Err("FCM needs both explicit opt-in and a QA token file"),
    }
}

#[test]
fn rejects_shared_or_reused_invites() -> Check {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().map_err(|_| "temporary directory")?;
    let path = dir.path().join("invites");
    let two = "0000-0000-0000-0000-0000-0000\n1111-1111-1111-1111-1111-1111\n";
    fs::write(&path, two).map_err(|_| "write test input")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).map_err(|_| "permissions")?;
    assert!(read_invites(&path).is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(|_| "permissions")?;
    assert!(read_invites(&path).is_ok());
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&path, &link).map_err(|_| "symlink")?;
    assert!(read_invites(&link).is_err());
    for invalid in [two.replace('1', "0"), two.repeat(2), "short\nsecond".into()] {
        fs::write(&path, invalid).map_err(|_| "write test input")?;
        assert!(read_invites(&path).is_err());
    }
    assert!(fcm_token(None, None)?.is_none());
    assert!(fcm_token(None, Some(&path)).is_err());
    assert!(fcm_token(Some("disposable-avd"), None).is_err());
    assert!(fcm_token(Some("disposable-avd"), Some(&path)).is_err());
    Ok(())
}

#[test]
fn separate_opt_in_for_push() -> Check {
    let dir = tempfile::tempdir().map_err(|_| "temporary directory")?;
    let path = dir.path().join("token");
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|_| "create test token file")?;
    file.write_all(b"synthetic-token\n")
        .map_err(|_| "write test token")?;
    assert!(fcm_token(Some("disposable-avd"), Some(&path))?.is_some());
    assert!(fcm_token(Some("yes"), Some(&path)).is_err());
    file.set_len(5000).map_err(|_| "extend test token")?;
    assert!(fcm_token(Some("disposable-avd"), Some(&path)).is_err());
    let ep = endpoint()?;
    assert!(ep.content_relay.is_none() && ep.api == ep.billing);
    Ok(())
}

fn endpoint() -> Check<Endpoint> {
    let mut ep = Endpoint::public("songbird.chat");
    ep.content_relay = None;
    // No billing operations. Limit even the unused URL to the approved API origin.
    ep.billing.clone_from(&ep.api);
    require(
        ep.api == "https://api.songbird.chat"
            && ep.api_name == "api.songbird.chat"
            && ep.ws_addr == "ws.songbird.chat:443"
            && ep.ws_name == "ws.songbird.chat"
            && ep.dev_ca.is_none()
            && ep.proxy.is_none()
            && ep.delivery_tls()
            && ep.validate().is_ok(),
        "unexpected public endpoint",
    )?;
    Ok(ep)
}

struct Key(VaultKey);

impl Platform for Key {
    fn vault_key(&self) -> Result<VaultKey, PlatformError> {
        Ok(self.0.clone())
    }
}

// Disposable keychain kept only inside the new 0700 recovery directory. Persist
// before registration so even an interrupted test leaves a recoverable vault.
fn start(root: &Path, label: &str) -> Check<Core> {
    let mut key = VaultKey::default();
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(key.as_mut()))
        .map_err(|_| "OS randomness unavailable")?;
    let mut file = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(root.join(format!("{label}.key")))
        .map_err(|_| "cannot create QA keychain")?;
    file.write_all(key.as_ref())
        .and_then(|()| file.sync_all())
        .map_err(|_| "cannot persist QA keychain")?;
    Core::start(
        Arc::new(Key(key)),
        Config {
            data_dir: root.join(label),
            endpoint: endpoint()?,
            media: None,
            runs: songbird_session::Runs::Phone,
            connect: true,
        },
    )
    .map_err(|_| "cannot start core")
}

async fn wait(condition: impl Fn() -> bool, stage: &'static str) -> Check {
    timeout(Duration::from_secs(60), async {
        while !condition() {
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .map_err(|_| stage)
}

async fn register(core: &Core, invite: Secret, uncertain: &mut bool) -> Check<Account> {
    let mut events = core.events();
    *uncertain = true;
    let account = match core.register(Some(invite.to_string())).await {
        Ok(a) => a,
        Err(CoreError::Register(RegisterError::Refused { .. } | RegisterError::Invite)) => {
            *uncertain = false;
            return Err("registration refused");
        }
        Err(_) => return Err("registration interrupted"),
    };
    *uncertain = false;
    timeout(Duration::from_secs(60), async {
        while let Ok(event) = events.recv().await {
            if event == CoreEvent::Published {
                return Ok(());
            }
        }
        Err("publication interrupted")
    })
    .await
    .map_err(|_| "publication timeout")??;
    wait(
        || core.link().get() == Link::Connected,
        "delivery did not connect",
    )
    .await?;
    core.set_app_focused(true);
    Ok(account)
}

async fn confirm(peer: &Core, author: Id, id: Id, expected: &str) -> Check {
    timeout(Duration::from_secs(60), async {
        loop {
            if let Some(message) = peer.message(author, id).await.map_err(|_| "read message")? {
                return require(message.author == author && message.id == id &&
                    matches!(message.body, MessageBody::Text { text, .. } if text == expected),
                    "message mismatch");
            }
            sleep(Duration::from_millis(200)).await;
        }
    }).await.map_err(|_| "delivery timed out")?
}

async fn backup(core: &Core, stage: &'static str) -> Check {
    let run = core.back_up_now().await.map_err(|_| stage)?;
    let status = core.backup_status().get();
    require(
        run.records > 0
            && run.uploaded > 0
            && status.last_ms > 0
            && status.last_bytes > 0
            && status.running.is_none()
            && status.problem.is_none(),
        stage,
    )
}

#[derive(Default)]
struct Pending {
    sender: bool,
    peer: bool,
    push: bool,
    backup: Option<Secret>,
}

async fn prepare_peer(peer: &Core, fcm: Option<Secret>, pending: &mut Pending) -> Check {
    if let Some(token) = fcm {
        pending.push = true;
        peer.set_fcm_token(token.to_string())
            .await
            .map_err(|_| "register QA push token")?;
        peer.set_app_focused(false);
        peer.go_offline().map_err(|_| "suspend peer")?;
        sleep(Duration::from_secs(3)).await;
        require(peer.link().get() == Link::Off, "peer still online")?;
    }
    Ok(())
}

async fn verify_fresh(profiles: [&Core; 3]) -> Check {
    for core in profiles {
        wait(
            || core.lifecycle().get() != Lifecycle::Starting,
            "core startup timed out",
        )
        .await?;
        require(
            core.lifecycle().get() == Lifecycle::Ready && core.account().get().is_none(),
            "expected a new profile",
        )?;
    }
    Ok(())
}

async fn smoke(
    source: &Core,
    peer: &Core,
    fresh: &Core,
    pending: &mut Pending,
    [first, second]: [Secret; 2],
    fcm: Option<Secret>,
) -> Check {
    verify_fresh([source, peer, fresh]).await?;
    let a = register(source, first, &mut pending.sender).await?;
    let b = register(peer, second, &mut pending.peer).await?;
    require(a.id != b.id, "expected distinct accounts")?;
    let texts = ["QA first generation", "QA second generation"];
    let [one, two] = texts;
    let first_id = source
        .send_text(b.id, one.into(), None)
        .await
        .map_err(|_| "first send")?;
    confirm(peer, a.id, first_id, one).await?;
    peer.accept_request(a.id)
        .await
        .map_err(|_| "accept request")?;
    let config = BackupConfig {
        destination: BackupDestination::Server,
        ..BackupConfig::default()
    };
    source
        .set_backup_config(config.clone())
        .await
        .map_err(|_| "configure vault")?;
    pending.backup = Some(Secret::new(
        source.recovery_key().map_err(|_| "create recovery key")?,
    ));
    backup(source, "first backup").await?;
    eprintln!("First message received and accepted. First backup complete.");
    prepare_peer(peer, fcm, pending).await?;
    let second_id = source
        .send_text(b.id, two.into(), None)
        .await
        .map_err(|_| "second send")?;
    if pending.push {
        eprintln!("Offline send started. Check the QA emulator for a wake-up.");
        sleep(Duration::from_secs(25)).await;
        require(
            peer.link().get() == Link::Off
                && peer
                    .message(a.id, second_id)
                    .await
                    .map_err(|_| "read offline peer")?
                    .is_none(),
            "peer did not stay offline",
        )?;
        peer.reconnect().map_err(|_| "resume peer")?;
    }
    confirm(peer, a.id, second_id, two).await?;
    if pending.push {
        peer.clear_push().await.map_err(|_| "clear QA push token")?;
        pending.push = false;
    }
    backup(source, "second backup").await?;
    eprintln!("Second message received. Second backup complete.");
    source
        .go_offline()
        .map_err(|_| "put original profile offline")?;
    let key = pending.backup.as_ref().ok_or("recovery key unavailable")?;
    let restored = fresh
        .restore_backup(config, key.to_string(), None)
        .await
        .map_err(|_| "restore on fresh profile")?;
    require(
        restored.account_recovered
            && restored.messages == 2
            && fresh.is_main_device()
            && fresh
                .account()
                .get()
                .is_some_and(|c| c.id == a.id && c.device != a.device),
        "recovered profile mismatch",
    )?;
    let rows = fresh
        .messages(b.id, None, 10)
        .await
        .map_err(|_| "read restored history")?;
    require(
        rows.len() == 2
            && rows
                .iter()
                .zip([first_id, second_id].into_iter().zip(texts))
                .all(|(m, (id, value))| {
                    m.id == id
                        && m.author == a.id
                        && m.chat == b.id
                        && m.mine
                        && matches!(&m.body, MessageBody::Text { text, .. } if text == value)
                }),
        "restored history mismatch",
    )
}

async fn cleanup_sender(source: &Core, fresh: &Core, pending: &Pending) -> Check {
    let owner = if let Some(recovered) = fresh.account().get() {
        require(
            source.account().get().is_some_and(|s| s.id == recovered.id),
            "unexpected recovered account",
        )?;
        fresh
    } else {
        source
    };
    if owner.account().get().is_none() {
        return require(
            !pending.sender && pending.backup.is_none(),
            "sender registration uncertain",
        );
    }
    if let Some(expected) = &pending.backup {
        // A restore can fail after moving the account but before storing its key.
        let key = Secret::new(owner.recovery_key().map_err(|_| "read backup key")?);
        require(&key == expected, "backup owner key changed")?;
        owner
            .set_backup_config(BackupConfig::default())
            .await
            .map_err(|_| "disable scheduled backup")?;
        owner
            .delete_backup()
            .await
            .map_err(|_| "backup deletion failed, keeping account for retry")?;
    }
    owner
        .delete_account()
        .await
        .map_err(|_| "sender deletion failed")
}

async fn cleanup_peer(peer: &Core, pending: &Pending) -> Check {
    if peer.account().get().is_none() {
        return require(!pending.peer, "peer registration uncertain");
    }
    if pending.push {
        // Even if clearing the token fails, deleting the account removes the device.
        let _ = peer.clear_push().await;
    }
    peer.delete_account()
        .await
        .map_err(|_| "peer deletion failed")
}

async fn guarded(work: impl Future<Output = Check>) -> Check {
    AssertUnwindSafe(work)
        .catch_unwind()
        .await
        .map_err(|_| "core interrupted")?
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires explicit authorization and two disposable accounts via scripts/test-live-backup.sh"]
async fn live_backup() -> Check {
    require(
        cfg!(all(
            feature = "testflight",
            not(feature = "dev-tls"),
            not(debug_assertions)
        )) && std::env::var("SONGBIRD_LIVE_BACKUP").as_deref()
            == Ok("api.songbird.chat+ws.songbird.chat"),
        "requires an explicitly authorized release-configured test",
    )?;
    let invites = read_invites(&PathBuf::from(
        std::env::var_os("SONGBIRD_LIVE_INVITES").ok_or("missing invitation file")?,
    ))?;
    let token_path = std::env::var_os("SONGBIRD_LIVE_FCM_FILE").map(PathBuf::from);
    let opt = std::env::var("SONGBIRD_LIVE_FCM").ok();
    let token = fcm_token(opt.as_deref(), token_path.as_deref())?;
    let root =
        PathBuf::from(std::env::var_os("SONGBIRD_LIVE_STATE").ok_or("missing recovery path")?);
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&root)
        .map_err(|_| "cannot create new private recovery directory, check for a previous run")?;
    let source = start(&root, "sender")?;
    let peer = start(&root, "peer")?;
    let fresh = start(&root, "restored")?;
    let mut pending = Pending::default();
    let result = Box::pin(guarded(smoke(
        &source,
        &peer,
        &fresh,
        &mut pending,
        invites,
        token,
    )))
    .await;
    let sender_result = guarded(cleanup_sender(&source, &fresh, &pending)).await;
    let peer_result = guarded(cleanup_peer(&peer, &pending)).await;
    let mut closed = true;
    for core in [fresh, peer, source] {
        closed &= tokio::task::spawn_blocking(move || core.stop())
            .await
            .unwrap_or(false);
    }
    require(closed, "store did not close")?;
    for failure in [result, sender_result, peer_result]
        .into_iter()
        .filter_map(Result::err)
    {
        eprintln!("{failure}");
    }
    require(
        sender_result.is_ok() && peer_result.is_ok(),
        "cleanup incomplete, keep private recovery directory",
    )?;
    fs::remove_dir_all(&root)
        .map_err(|_| "remote cleanup succeeded, remove local recovery directory")?;
    eprintln!("Cleanup confirmed. Disposable profiles removed.");
    result
}
