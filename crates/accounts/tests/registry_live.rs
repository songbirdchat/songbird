//! The registry against a real SurrealDB. Runs when `SONGBIRD_TEST_SURREALDB` (`host:port`) and
//! `SONGBIRD_TEST_SURREALDB_PASS` are set; with `SONGBIRD_REQUIRE_SURREALDB=1` a missing server
//! fails instead of skipping. Every test uses a database of its own.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::assert_is_empty,
    clippy::many_single_char_names,
    reason = "tests"
)]

use std::time::Duration;

use songbird_accounts::{Db, Grant, PushStore, Registry, RegistryError, push_index};
use songbird_jobs::{Job, ObjectKey, Outbox as _, Work};
use songbird_types::{AccountId, DeviceId};

async fn registry() -> Option<Registry> {
    Some(
        Registry::connect(Db::connect(db_config("accounts")?).await.unwrap())
            .await
            .unwrap(),
    )
}

/// A push registration store in a database of its own.
async fn push_store() -> Option<PushStore> {
    Some(
        PushStore::connect(Db::connect(db_config("push")?).await.unwrap())
            .await
            .unwrap(),
    )
}

fn db_config(prefix: &str) -> Option<songbird_surreal::Config> {
    let Ok(addr) = std::env::var("SONGBIRD_TEST_SURREALDB") else {
        assert!(
            std::env::var("SONGBIRD_REQUIRE_SURREALDB").is_err(),
            "SONGBIRD_REQUIRE_SURREALDB is set but SONGBIRD_TEST_SURREALDB is not"
        );
        return None;
    };
    let cfg = songbird_surreal::Config {
        addr,
        host: "localhost".into(),
        tls: None,
        user: std::env::var("SONGBIRD_TEST_SURREALDB_USER").unwrap_or_else(|_| "root".into()),
        pass: std::env::var("SONGBIRD_TEST_SURREALDB_PASS").expect("SONGBIRD_TEST_SURREALDB_PASS"),
        namespace: "test".into(),
        database: format!(
            "{prefix}_{}",
            DeviceId::random().unwrap().to_hex_unredacted()
        ),
        // Generous: CI's shared SurrealDB also serves the prekey gate's 400 concurrent claims.
        timeout: Duration::from_secs(30),
        max_message_bytes: 16 << 20,
    };
    Some(cfg)
}

fn dev(b: u8) -> (DeviceId, [u8; 32]) {
    (DeviceId::random().unwrap(), [b; 32])
}

#[tokio::test]
async fn replicas_install_the_registry_together_on_a_fresh_database() {
    let Some(cfg) = db_config("startup") else {
        return;
    };
    let (a, b) = tokio::join!(Db::connect(cfg.clone()), Db::connect(cfg));
    let (left, right) = tokio::join!(Registry::connect(a.unwrap()), Registry::connect(b.unwrap()));
    let left = left.unwrap();
    let right = right.unwrap();
    let account = AccountId::random().unwrap();
    left.create_account(&account, &[dev(1)]).await.unwrap();
    assert_eq!(right.account_devices(&account).await.unwrap().len(), 1);
}

#[tokio::test]
async fn the_change_log_names_what_changed_and_nothing_else() {
    use songbird_accounts::{DirectoryRow, DirectoryStep};
    let Some(r) = registry().await else { return };
    let [a, b, idle] = [(); 3].map(|()| AccountId::random().unwrap());
    let (d1, d2, d3) = (dev(1), dev(2), dev(3));
    r.create_account(&idle, &[d3]).await.unwrap();
    let start = r.directory_version().await.unwrap();
    assert_eq!(
        r.directory_changes(start).await.unwrap().step,
        DirectoryStep::Unchanged
    );
    let mut told = r.directory_changed_here();
    r.create_account(&a, &[d1]).await.unwrap();
    r.create_account(&b, &[d2]).await.unwrap();
    r.set_requests_off(&a, true).await.unwrap();
    assert!(told.has_changed().unwrap(), "this process is told");
    told.mark_unchanged();
    let poll = r.directory_changes(start).await.unwrap();
    assert_eq!(poll.version, r.directory_version().await.unwrap());
    assert_eq!(poll.generation, r.store_generation().await.unwrap());
    let DirectoryStep::Changed {
        accounts,
        devices,
        access,
    } = poll.step
    else {
        panic!("three changes are in the log")
    };
    // `a` changed twice and is named once; `idle` is not named.
    assert_eq!(accounts, [a, b]);
    let row = |d: (DeviceId, [u8; 32]), account| DirectoryRow {
        device: d.0,
        account,
        key: d.1,
        pending: false,
    };
    assert_eq!(devices.len(), 2);
    assert!(devices.contains(&row(d1, a)) && devices.contains(&row(d2, b)));
    assert_eq!(access.len(), 2);
    assert!(access.iter().all(|x| x.requests_off == (x.account == a)));

    // A deleted account is named, with nothing left.
    let job = Job {
        id: songbird_types::JobId::random().unwrap(),
        work: Work::DeleteAccount { account: b },
        attempt: 0,
    };
    assert!(r.begin_account_deletion(&b, &job).await.unwrap());
    let poll = r.directory_changes(poll.version).await.unwrap();
    assert_eq!(
        poll.step,
        DirectoryStep::Changed {
            accounts: vec![b],
            devices: Vec::new(),
            access: Vec::new(),
        }
    );
    // Once its rows go, the log no longer names it, and a node that missed its end is told to
    // load everything.
    r.delete_account_rows(&b).await.unwrap();
    assert_eq!(r.remnants(&b, &[d2.0]).await.unwrap().account, 0);
    let step = r.directory_changes(start).await.unwrap().step;
    assert_eq!(step, DirectoryStep::Unknown);
    let poll = r.directory_changes(poll.version).await.unwrap();
    assert!(
        matches!(&poll.step, DirectoryStep::Changed { accounts, .. } if accounts.is_empty()),
        "nothing left to do for a node that saw it"
    );
    // A refused change is not one.
    told.mark_unchanged();
    assert!(r.create_account(&a, &[d1]).await.is_err());
    assert!(!told.has_changed().unwrap());

    // A version with no row (written by something that does not log), one from the future (a
    // registry restored from a backup) and one older than the log all ask for a full load.
    r.db()
        .exec("UPDATE directory:v SET version += 1;", Vec::new())
        .await
        .unwrap();
    for since in [poll.version, poll.version + 9, poll.version - 5_000] {
        let step = r.directory_changes(since).await.unwrap().step;
        assert_eq!(step, DirectoryStep::Unknown, "since {since}");
    }
}

#[tokio::test]
async fn the_change_log_keeps_a_bounded_tail() {
    let Some(r) = registry().await else { return };
    let a = AccountId::random().unwrap();
    r.create_account(&a, &[dev(1)]).await.unwrap();
    // Near the end of the log's reach, without a thousand transactions.
    r.db()
        .exec("UPDATE directory:v SET version += 1022;", Vec::new())
        .await
        .unwrap();
    let rows = async || {
        let v = r
            .db()
            .query1("RETURN count(SELECT id FROM dirlog);", Vec::new())
            .await
            .unwrap();
        v.as_i64().unwrap()
    };
    r.set_requests_off(&a, true).await.unwrap();
    assert_eq!(rows().await, 2);
    r.set_requests_off(&a, false).await.unwrap();
    assert_eq!(rows().await, 2, "the oldest row left as the newest came");
}

#[tokio::test]
async fn accounts_devices_and_the_directory() {
    let Some(r) = registry().await else { return };
    let v0 = r.directory_version().await.unwrap();
    let a = AccountId::random().unwrap();
    let (d1, d2) = (dev(1), dev(2));
    r.create_account(&a, &[d1, d2]).await.unwrap();
    assert!(r.directory_version().await.unwrap() > v0);
    // Neither the account nor a device can be created twice.
    assert!(matches!(
        r.create_account(&a, &[dev(3)]).await,
        Err(RegistryError::Exists)
    ));
    let b = AccountId::random().unwrap();
    assert!(matches!(
        r.create_account(&b, &[d1]).await,
        Err(RegistryError::Exists)
    ));
    // The failed transaction left nothing behind.
    assert!(r.account_devices(&b).await.unwrap().is_empty());

    let row = r.device(&d1.0).await.unwrap().unwrap();
    assert_eq!(row.account, a);
    assert_eq!(row.key, [1; 32]);
    assert!(!row.disabled);
    assert!(
        r.device(&DeviceId::random().unwrap())
            .await
            .unwrap()
            .is_none()
    );
    let mut dir = r.load_directory().await.unwrap();
    dir.sort_by_key(|r| *r.device.as_bytes());
    assert_eq!(dir.len(), 2);
    let mut devs = r.account_devices(&a).await.unwrap();
    devs.sort_by_key(|d| *d.as_bytes());
    let mut want = vec![d1.0, d2.0];
    want.sort_by_key(|d| *d.as_bytes());
    assert_eq!(devs, want);
}

#[tokio::test]
async fn deletion_disables_writes_the_outbox_and_leaves_nothing() {
    let Some(r) = registry().await else { return };
    let Some(p) = push_store().await else { return };
    let secret = [7u8; 32];
    let a = AccountId::random().unwrap();
    let (d1, d2) = (dev(1), dev(2));
    r.create_account(&a, &[d1, d2]).await.unwrap();
    let other = AccountId::random().unwrap();
    let d3 = dev(3);
    r.create_account(&other, &[d3]).await.unwrap();
    for d in [d1.0, d2.0, d3.0] {
        p.put(&push_index(&secret, &d), b"sealed").await.unwrap();
    }
    let obj = ObjectKey::random().unwrap();
    r.create_grant(
        &obj,
        &Grant {
            device: d1.0,
            size: 4096,
            fetches: 2,
        },
        Duration::from_secs(3600),
    )
    .await
    .unwrap();

    let v = r.directory_version().await.unwrap();
    let job = Job::new(Work::DeleteAccount { account: a }).unwrap();
    assert!(r.begin_account_deletion(&a, &job).await.unwrap());
    assert!(r.directory_version().await.unwrap() > v);
    assert!(r.device(&d1.0).await.unwrap().unwrap().disabled);
    // Disabled devices leave the directory at once; the other account stays.
    let dir = r.load_directory().await.unwrap();
    assert_eq!(dir.len(), 1);
    assert_eq!(dir[0].device, d3.0);
    // The job is in the outbox, exactly once even if deletion is asked twice.
    assert!(r.begin_account_deletion(&a, &job).await.unwrap());
    let jobs = r.take(10).await.unwrap();
    assert_eq!(jobs, vec![job.clone()]);
    r.remove(&[job.id]).await.unwrap();
    assert!(r.take(10).await.unwrap().is_empty());
    assert!(
        !r.begin_account_deletion(&AccountId::random().unwrap(), &job)
            .await
            .unwrap()
    );

    // The worker's steps.
    let devices = r.account_devices(&a).await.unwrap();
    let index: Vec<[u8; 32]> = devices.iter().map(|d| push_index(&secret, d)).collect();
    let before = r.remnants(&a, &devices).await.unwrap();
    // Its row, and the change log's three: created, and deletion asked for twice.
    assert_eq!(before.account, 1 + 3);
    assert_eq!(before.devices, 2);
    assert_eq!(p.count(&index).await.unwrap(), 2);
    assert_eq!(before.grants, 1);
    p.delete(&index).await.unwrap();
    for g in r.grants_of(&devices).await.unwrap() {
        r.delete_grant(&g).await.unwrap();
    }
    r.delete_account_rows(&a).await.unwrap();
    assert!(r.remnants(&a, &devices).await.unwrap().is_empty());
    assert_eq!(p.count(&index).await.unwrap(), 0);
    // The other account is untouched.
    assert!(r.device(&d3.0).await.unwrap().is_some());
    assert!(p.get(&push_index(&secret, &d3.0)).await.unwrap().is_some());
}

/// Push registrations live in their own database: the registry's database holds none,
/// and rows a registry still holds from before are moved once, never over a newer registration.
#[tokio::test]
async fn push_registrations_live_apart_and_old_rows_move_once() {
    let Some(r) = registry().await else { return };
    let Some(p) = push_store().await else { return };
    // Rows written by the registry before  (same table name, in the registry database).
    let (old, newer) = ([0x0a; 32], [0x0b; 32]);
    for (i, sealed) in [(old, b"old-a".as_slice()), (newer, b"old-b")] {
        r.db()
            .query(
                "UPSERT push_token:[$p] SET sealed = $s RETURN NONE;",
                vec![
                    (
                        "p".into(),
                        songbird_surreal::Value::Bytes(i.to_vec().into()),
                    ),
                    (
                        "s".into(),
                        songbird_surreal::Value::Bytes(sealed.to_vec().into()),
                    ),
                ],
            )
            .await
            .unwrap();
    }
    // The device behind `newer` registered again since, in the new store.
    p.put(&newer, b"new-b").await.unwrap();
    // Until moved, a deletion finds and removes rows in the registry too.
    assert_eq!(PushStore::count_legacy(&r, &[old, newer]).await.unwrap(), 2);
    // Two `api` instances moving at once: both succeed, neither overwrites the newer row.
    let q = PushStore::connect(Db::connect(p.db().config_clone().unwrap()).await.unwrap())
        .await
        .unwrap();
    let (a, b) = tokio::join!(p.move_from_registry(&r), q.move_from_registry(&r));
    assert!(a.unwrap() + b.unwrap() >= 2);
    assert_eq!(
        p.get(&old).await.unwrap().as_deref(),
        Some(b"old-a".as_slice())
    );
    assert_eq!(
        p.get(&newer).await.unwrap().as_deref(),
        Some(b"new-b".as_slice())
    );
    // Nothing is left in the registry's database, and a second run moves nothing.
    let left = r
        .db()
        .query1("RETURN count(SELECT id FROM push_token);", Vec::new())
        .await
        .unwrap();
    assert_eq!(left, songbird_surreal::Value::Int(0));
    assert_eq!(p.move_from_registry(&r).await.unwrap(), 0);
    assert_eq!(PushStore::count_legacy(&r, &[old, newer]).await.unwrap(), 0);
    // A legacy row deleted with its device is gone and never moved back.
    r.db()
        .query(
            "UPSERT push_token:[$p] SET sealed = $s RETURN NONE;",
            vec![
                (
                    "p".into(),
                    songbird_surreal::Value::Bytes([0x0c; 32].to_vec().into()),
                ),
                (
                    "s".into(),
                    songbird_surreal::Value::Bytes(b"gone".to_vec().into()),
                ),
            ],
        )
        .await
        .unwrap();
    PushStore::delete_legacy(&r, &[[0x0c; 32]]).await.unwrap();
    assert_eq!(p.move_from_registry(&r).await.unwrap(), 0);
    assert!(p.get(&[0x0c; 32]).await.unwrap().is_none());
}

#[tokio::test]
async fn grants_become_attachments_and_fetches_count_down() {
    let Some(r) = registry().await else { return };
    let d = DeviceId::random().unwrap();
    let obj = ObjectKey::random().unwrap();
    let g = Grant {
        device: d,
        size: 1 << 20,
        fetches: 2,
    };
    r.create_grant(&obj, &g, Duration::from_secs(60))
        .await
        .unwrap();
    assert_eq!(r.grant(&obj).await.unwrap(), Some(g));
    assert!(r.attachment(&obj).await.unwrap().is_none());
    assert!(r.complete_upload(&obj).await.unwrap());
    // A grant is used once.
    assert!(!r.complete_upload(&obj).await.unwrap());
    assert!(r.grant(&obj).await.unwrap().is_none());
    let at = r.attachment(&obj).await.unwrap().unwrap();
    assert_eq!((at.size, at.left), (1 << 20, 2));
    assert_eq!(r.count_fetch(&obj).await.unwrap(), Some(1));
    assert_eq!(r.count_fetch(&obj).await.unwrap(), Some(0));
    assert_eq!(r.count_fetch(&obj).await.unwrap(), None);
    assert!(r.attachment(&obj).await.unwrap().is_none());
    // Fully fetched attachments are swept.
    assert_eq!(r.expired_attachments(10).await.unwrap(), vec![obj]);
    r.delete_attachment(&obj).await.unwrap();
    assert!(r.expired_attachments(10).await.unwrap().is_empty());

    // Expired grants are listed and refused.
    let old = ObjectKey::random().unwrap();
    r.create_grant(&old, &g, Duration::ZERO).await.unwrap();
    assert!(r.grant(&old).await.unwrap().is_none());
    assert_eq!(r.expired_grants(10).await.unwrap(), vec![old]);
}

#[tokio::test]
async fn store_generation_only_grows_past_anything_issued() {
    let Some(r) = registry().await else { return };
    assert_eq!(r.store_generation().await.unwrap(), 1);
    let now = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let g1 = r.bump_store_generation().await.unwrap();
    assert!(g1 >= now, "jumps to at least the current time");
    let g2 = r.bump_store_generation().await.unwrap();
    assert!(g2 > g1);
    assert_eq!(r.store_generation().await.unwrap(), g2);
    // A restore (later than a millisecond) brings back an older value; the next bump still
    // passes every value issued.
    tokio::time::sleep(Duration::from_millis(5)).await;
    r.db()
        .exec("UPDATE store:g SET generation = 5 RETURN NONE;", Vec::new())
        .await
        .unwrap();
    assert!(r.bump_store_generation().await.unwrap() > g2);
}

// ----- registration and invites -----

use songbird_accounts::NewAccount;

fn new_account(allowance: u32) -> NewAccount {
    NewAccount {
        account: AccountId::random().unwrap(),
        identity: [9; 32],
        device: DeviceId::random().unwrap(),
        auth_key: [10; 32],
        allowance,
    }
}

fn code() -> [u8; 32] {
    let mut c = [0u8; 32];
    getrandom::fill(&mut c).unwrap();
    c
}

#[tokio::test]
async fn registration_creates_the_account_its_device_and_bumps_the_directory() {
    let Some(r) = registry().await else { return };
    let v0 = r.directory_version().await.unwrap();
    let n = new_account(5);
    r.register(&n, None).await.unwrap();
    assert!(r.directory_version().await.unwrap() > v0);
    let d = r.device(&n.device).await.unwrap().unwrap();
    assert_eq!(
        (d.account, d.key, d.disabled),
        (n.account, n.auth_key, false)
    );
    assert_eq!(r.identity_key(&n.account).await.unwrap(), Some(n.identity));
    assert_eq!(r.invite_allowance(&n.account).await.unwrap(), 5);
    // Taken IDs are refused, so the caller draws new ones.
    assert!(matches!(
        r.register(&n, None).await,
        Err(RegistryError::Exists)
    ));
}

#[tokio::test]
async fn invites_valid_expired_used_up_unknown_and_revoked() {
    let Some(r) = registry().await else { return };
    let (single, multi, short, revoked) = (code(), code(), code(), code());
    r.create_invites(&[single], 1, Duration::from_secs(3600))
        .await
        .unwrap();
    r.create_invites(&[multi], 3, Duration::from_secs(3600))
        .await
        .unwrap();
    r.create_invites(&[short], 1, Duration::from_secs(1))
        .await
        .unwrap();
    r.create_invites(&[revoked], 1, Duration::from_secs(3600))
        .await
        .unwrap();
    // A hash already stored is refused (a collision of 256-bit hashes means a reused code).
    assert!(matches!(
        r.create_invites(&[single], 1, Duration::from_secs(3600))
            .await,
        Err(RegistryError::Exists)
    ));

    // Valid, then reused.
    r.register(&new_account(0), Some(&single)).await.unwrap();
    assert_eq!(r.invite_uses(&single).await.unwrap(), None);
    assert!(matches!(
        r.register(&new_account(0), Some(&single)).await,
        Err(RegistryError::Invite)
    ));
    // Multi-use: exactly three.
    for left in [2, 1] {
        r.register(&new_account(0), Some(&multi)).await.unwrap();
        assert_eq!(r.invite_uses(&multi).await.unwrap(), Some(left));
    }
    r.register(&new_account(0), Some(&multi)).await.unwrap();
    assert!(matches!(
        r.register(&new_account(0), Some(&multi)).await,
        Err(RegistryError::Invite)
    ));
    // Expired (the row is still there until the sweep).
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let refused = new_account(0);
    assert!(matches!(
        r.register(&refused, Some(&short)).await,
        Err(RegistryError::Invite)
    ));
    // A refused registration creates nothing.
    assert_eq!(r.device(&refused.device).await.unwrap(), None);
    // Unknown, and revoked.
    assert!(matches!(
        r.register(&new_account(0), Some(&code())).await,
        Err(RegistryError::Invite)
    ));
    r.revoke_invite(&revoked).await.unwrap();
    assert!(matches!(
        r.register(&new_account(0), Some(&revoked)).await,
        Err(RegistryError::Invite)
    ));
    // The sweep removes the expired row.
    assert!(r.delete_expired_invites(100).await.unwrap() >= 1);
    let v = r
        .db()
        .query1("SELECT VALUE count() FROM invite GROUP ALL;", Vec::new())
        .await
        .unwrap();
    let left = match v {
        songbird_surreal::Value::Array(a) => a
            .first()
            .and_then(songbird_surreal::Value::as_i64)
            .unwrap_or(0),
        other => panic!("{other:?}"),
    };
    assert_eq!(left, 0);
}

/// Codes are redeemed atomically: however many registrations race for one code, and however slow
/// the database is, each use makes one account and nothing else does. A racer may be answered
/// `Busy` (its write conflicts outlasted the registry's budget, which a slow database makes
/// likely): that one took no use and left no account.
#[tokio::test]
async fn racing_registrations_never_exceed_a_codes_uses() {
    let Some(r) = registry().await else { return };
    let r = std::sync::Arc::new(r);
    for uses in [1u32, 5] {
        let c = code();
        r.create_invites(&[c], uses, Duration::from_secs(3600))
            .await
            .unwrap();
        let tasks: Vec<_> = (0..24)
            .map(|_| {
                let r = std::sync::Arc::clone(&r);
                tokio::spawn(async move {
                    let new = new_account(0);
                    let answer = r.register(&new, Some(&c)).await;
                    (new.account, answer)
                })
            })
            .collect();
        let (mut registered, mut busy) = (0u32, 0u32);
        for t in tasks {
            let (account, answer) = t.await.unwrap();
            let made = !r.account_devices(&account).await.unwrap().is_empty();
            match answer {
                Ok(()) => registered += 1,
                Err(RegistryError::Invite) => {}
                Err(RegistryError::Busy) => busy += 1,
                Err(e) => panic!("unexpected {e:?}"),
            }
            assert_eq!(made, matches!(answer, Ok(())), "{answer:?}");
        }
        let left = r.invite_uses(&c).await.unwrap().unwrap_or(0);
        assert_eq!(registered + left, uses, "{busy} were answered busy");
        // A refusal for a used-up code is only right once it is used up.
        assert!(left == 0 || busy > 0);
        // What the busy ones didn't take is still there, to the last use and no further.
        for _ in 0..left {
            r.register(&new_account(0), Some(&c)).await.unwrap();
        }
        assert!(matches!(
            r.register(&new_account(0), Some(&c)).await,
            Err(RegistryError::Invite)
        ));
        assert_eq!(r.invite_uses(&c).await.unwrap(), None);
    }
}

#[tokio::test]
async fn user_invites_spend_the_allowance_and_record_no_issuer() {
    let Some(r) = registry().await else { return };
    let n = new_account(2);
    r.register(&n, None).await.unwrap();
    let (a, b) = (code(), code());
    r.create_user_invite(&n.account, &a, Duration::from_secs(3600))
        .await
        .unwrap();
    r.create_user_invite(&n.account, &b, Duration::from_secs(3600))
        .await
        .unwrap();
    assert!(matches!(
        r.create_user_invite(&n.account, &code(), Duration::from_secs(3600))
            .await,
        Err(RegistryError::Allowance)
    ));
    assert_eq!(r.invite_allowance(&n.account).await.unwrap(), 0);
    // An account the admin link created has no allowance.
    let legacy = AccountId::random().unwrap();
    r.create_account(&legacy, &[dev(3)]).await.unwrap();
    assert!(matches!(
        r.create_user_invite(&legacy, &code(), Duration::from_secs(3600))
            .await,
        Err(RegistryError::Allowance)
    ));
    assert!(r.add_invite_allowance(&legacy, 1).await.unwrap());
    r.create_user_invite(&legacy, &code(), Duration::from_secs(3600))
        .await
        .unwrap();
    assert!(
        !r.add_invite_allowance(&AccountId::random().unwrap(), 1)
            .await
            .unwrap()
    );
    // The invite row holds only uses and expiry: nothing names the account that made it.
    let row = r
        .db()
        .query1(
            "SELECT * FROM ONLY invite:[$c];",
            vec![(
                "c".into(),
                songbird_surreal::Value::Bytes(bytes::Bytes::copy_from_slice(&a)),
            )],
        )
        .await
        .unwrap();
    let mut fields: Vec<String> = match row {
        songbird_surreal::Value::Map(m) => m.into_iter().map(|(k, _)| k).collect(),
        other => panic!("{other:?}"),
    };
    fields.sort();
    assert_eq!(fields, ["expires", "id", "uses"]);
    // Its single use, by someone else; then the inviter's account is deleted and nothing of the
    // invitee changes.
    let invitee = new_account(0);
    r.register(&invitee, Some(&a)).await.unwrap();
    r.delete_account_rows(&n.account).await.unwrap();
    assert!(r.device(&invitee.device).await.unwrap().is_some());
}

// ----- usernames -----

fn uname() -> [u8; 32] {
    code()
}

/// A claim whose stored value is the hash itself: the registry does not care how `api` keys it
/// (that is `api`'s `usernames` and `songbird-keys`' tests).
fn claim(hash: [u8; 32]) -> songbird_accounts::UsernameClaim {
    songbird_accounts::UsernameClaim { stored: hash, hash }
}

async fn registered(r: &Registry) -> NewAccount {
    let n = new_account(0);
    r.register(&n, None).await.unwrap();
    n
}

#[tokio::test]
async fn usernames_are_unique_held_after_release_and_swept() {
    let Some(r) = registry().await else { return };
    let (a, b) = (registered(&r).await, registered(&r).await);
    let (h1, h2) = (uname(), uname());
    assert_eq!(r.lookup_username(&h1).await.unwrap(), None);
    r.set_username(&a.account, &claim(h1)).await.unwrap();
    // Setting it again changes nothing; another account cannot take it.
    r.set_username(&a.account, &claim(h1)).await.unwrap();
    assert!(matches!(
        r.set_username(&b.account, &claim(h1)).await,
        Err(RegistryError::Taken)
    ));
    let row = r.lookup_username(&h1).await.unwrap().unwrap();
    assert_eq!((row.account, row.key), (a.account, None));
    assert_eq!(r.username_of(&a.account).await.unwrap(), Some(h1));
    // A changes to h2: h1 is held, for everyone (A included) and found by nobody.
    r.set_username(&a.account, &claim(h2)).await.unwrap();
    assert_eq!(r.lookup_username(&h1).await.unwrap(), None);
    assert!(matches!(
        r.set_username(&b.account, &claim(h1)).await,
        Err(RegistryError::Taken)
    ));
    assert!(matches!(
        r.set_username(&a.account, &claim(h1)).await,
        Err(RegistryError::Taken)
    ));
    // The held row names nobody.
    let held = r
        .db()
        .query1(
            "SELECT VALUE account FROM ONLY username:[$h];",
            vec![(
                "h".into(),
                songbird_surreal::Value::Bytes(bytes::Bytes::copy_from_slice(&h1)),
            )],
        )
        .await
        .unwrap();
    assert!(
        held.is_absent() || matches!(held, songbird_surreal::Value::Null),
        "{held:?}"
    );
    // Once the hold ends, B may take it, and the sweep removes ended holds.
    r.db()
        .exec(
            "UPDATE username:[$h] SET held_until = time::now() - 1s RETURN NONE;",
            vec![(
                "h".into(),
                songbird_surreal::Value::Bytes(bytes::Bytes::copy_from_slice(&h1)),
            )],
        )
        .await
        .unwrap();
    r.set_username(&b.account, &claim(h1)).await.unwrap();
    assert_eq!(
        r.lookup_username(&h1).await.unwrap().unwrap().account,
        b.account
    );
    // Delete: held again, then swept once ended.
    r.delete_username(&b.account).await.unwrap();
    assert_eq!(r.lookup_username(&h1).await.unwrap(), None);
    assert_eq!(r.username_of(&b.account).await.unwrap(), None);
    r.db()
        .exec(
            "UPDATE username SET held_until = time::now() - 1s WHERE account = NONE RETURN NONE;",
            Vec::new(),
        )
        .await
        .unwrap();
    // h1 (released by B) is the only held username; h2 is still A's.
    assert_eq!(r.delete_released_usernames(100).await.unwrap(), 1);
    assert_eq!(
        r.lookup_username(&h2).await.unwrap().unwrap().account,
        a.account
    );
}

#[tokio::test]
async fn racing_claims_for_one_username_give_it_to_one_account() {
    let Some(r) = registry().await else { return };
    let r = std::sync::Arc::new(r);
    let mut accounts = Vec::new();
    for _ in 0..16 {
        accounts.push(registered(&r).await.account);
    }
    let h = uname();
    let tasks: Vec<_> = accounts
        .iter()
        .map(|a| {
            let (r, a) = (std::sync::Arc::clone(&r), *a);
            tokio::spawn(async move { r.set_username(&a, &claim(h)).await.map(|()| a) })
        })
        .collect();
    let mut winners = Vec::new();
    for t in tasks {
        match t.await.unwrap() {
            Ok(a) => winners.push(a),
            Err(RegistryError::Taken) => {}
            Err(e) => panic!("unexpected {e:?}"),
        }
    }
    assert_eq!(winners.len(), 1);
    assert_eq!(
        r.lookup_username(&h).await.unwrap().unwrap().account,
        winners[0]
    );
}

#[tokio::test]
async fn keys_links_and_deletion() {
    let Some(r) = registry().await else { return };
    let a = registered(&r).await;
    // A link needs a username.
    assert!(matches!(
        r.put_username_link(&a.account, &[1; 16], b"ciphertext")
            .await,
        Err(RegistryError::NoUsername)
    ));
    let h = uname();
    r.set_username(&a.account, &claim(h)).await.unwrap();
    r.set_username_key(&a.account, Some(b"salt-and-verifier"))
        .await
        .unwrap();
    assert_eq!(
        r.lookup_username(&h).await.unwrap().unwrap().key.as_deref(),
        Some(&b"salt-and-verifier"[..])
    );
    r.put_username_link(&a.account, &[1; 16], b"first")
        .await
        .unwrap();
    assert_eq!(
        r.username_link(&[1; 16]).await.unwrap().as_deref(),
        Some(&b"first"[..])
    );
    // A reset: the old handle stops working.
    r.put_username_link(&a.account, &[2; 16], b"second")
        .await
        .unwrap();
    assert_eq!(r.username_link(&[1; 16]).await.unwrap(), None);
    assert_eq!(
        r.username_link(&[2; 16]).await.unwrap().as_deref(),
        Some(&b"second"[..])
    );
    // A username change drops the link (its ciphertext names the old username).
    r.set_username(&a.account, &claim(uname())).await.unwrap();
    assert_eq!(r.username_link(&[2; 16]).await.unwrap(), None);
    r.put_username_link(&a.account, &[3; 16], b"third")
        .await
        .unwrap();
    r.set_username_key(&a.account, None).await.unwrap();
    // Once deletion starts, nobody finds the account by its username.
    let current = r.username_of(&a.account).await.unwrap().unwrap();
    assert!(r.lookup_username(&current).await.unwrap().is_some());
    let job = Job::new(Work::DeleteAccount { account: a.account }).unwrap();
    assert!(r.begin_account_deletion(&a.account, &job).await.unwrap());
    assert_eq!(r.lookup_username(&current).await.unwrap(), None);
    // Deletion: nothing names the account any more.
    r.delete_account_rows(&a.account).await.unwrap();
    let left = r.remnants(&a.account, &[a.device]).await.unwrap();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(r.username_link(&[3; 16]).await.unwrap(), None);
}

// ----- the key directory -----

use songbird_accounts::KeysUpdate;

fn blob(tag: u8, id: u32, len: usize) -> Vec<u8> {
    let mut b = id.to_be_bytes().to_vec();
    b.resize(len, tag);
    b
}

fn full_update(ik: [u8; 33], first_id: u32, n: u32) -> KeysUpdate {
    KeysUpdate {
        identity: Some(ik),
        signed: Some(blob(1, 1, 101)),
        last_resort: Some(blob(2, 2, 1637)),
        one_time_ec: (first_id..first_id + n)
            .map(|i| (i, blob(3, i, 37)))
            .collect(),
        one_time_kem: (first_id..first_id + n)
            .map(|i| (i, blob(4, i, 1637)))
            .collect(),
    }
}

#[tokio::test]
async fn uploads_keep_the_identity_bound_the_store_and_refuse_duplicates() {
    let Some(r) = registry().await else { return };
    let a = registered(&r).await;
    // A first upload without its identity key and prekeys is incomplete.
    let partial = KeysUpdate {
        one_time_ec: vec![(1, blob(3, 1, 37))],
        ..KeysUpdate::default()
    };
    assert!(matches!(
        r.put_keys(&a.device, &partial, 200).await,
        Err(RegistryError::Incomplete)
    ));
    r.put_keys(&a.device, &full_update([5; 33], 0, 10), 200)
        .await
        .unwrap();
    assert_eq!(r.prekey_counts(&a.device).await.unwrap(), (10, 10));
    let keys = r.device_keys(&a.device).await.unwrap();
    assert_eq!(keys.identity, Some([5; 33]));
    // The identity key is never replaced; the same one is accepted.
    assert!(matches!(
        r.put_keys(&a.device, &full_update([6; 33], 100, 1), 200)
            .await,
        Err(RegistryError::IdentityMismatch)
    ));
    r.put_keys(&a.device, &full_update([5; 33], 100, 1), 200)
        .await
        .unwrap();
    // A duplicate ID; the bound per kind.
    assert!(matches!(
        r.put_keys(&a.device, &full_update([5; 33], 100, 1), 200)
            .await,
        Err(RegistryError::Duplicate)
    ));
    assert!(matches!(
        r.put_keys(&a.device, &full_update([5; 33], 1000, 190), 200)
            .await,
        Err(RegistryError::Full)
    ));
    // A refused upload changes nothing.
    assert_eq!(r.prekey_counts(&a.device).await.unwrap(), (11, 11));
    // Prekeys alone (no identity) once the device is complete.
    let more = KeysUpdate {
        one_time_ec: vec![(500, blob(3, 500, 37))],
        ..KeysUpdate::default()
    };
    r.put_keys(&a.device, &more, 200).await.unwrap();
    assert_eq!(r.prekey_counts(&a.device).await.unwrap(), (12, 11));
}

#[tokio::test]
async fn bundles_claim_one_time_keys_skip_the_requester_and_fall_back_to_last_resort() {
    let Some(r) = registry().await else { return };
    let alice = registered(&r).await;
    let bob = registered(&r).await;
    r.put_keys(&alice.device, &full_update([5; 33], 0, 1), 200)
        .await
        .unwrap();
    // Alice's own device is skipped.
    assert!(
        r.claim_bundles(&alice.account, None, &alice.device, true)
            .await
            .unwrap()
            .is_empty()
    );
    let b = r
        .claim_bundles(&alice.account, None, &bob.device, true)
        .await
        .unwrap();
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].one_time_ec.as_deref(), Some(&blob(3, 0, 37)[..]));
    assert!(b[0].kem_one_time);
    // Nothing one-time left: no X25519 one, the last-resort ML-KEM one.
    let b = r
        .claim_bundles(&alice.account, None, &bob.device, true)
        .await
        .unwrap();
    assert_eq!(b[0].one_time_ec, None);
    assert!(!b[0].kem_one_time);
    assert_eq!(&b[0].kem[..], &blob(2, 2, 1637)[..]);
    // `one_time = false` (the target's budget spent) claims nothing.
    r.put_keys(&alice.device, &full_update([5; 33], 10, 1), 200)
        .await
        .unwrap();
    let b = r
        .claim_bundles(&alice.account, None, &bob.device, false)
        .await
        .unwrap();
    assert!(b[0].one_time_ec.is_none() && !b[0].kem_one_time);
    assert_eq!(r.prekey_counts(&alice.device).await.unwrap(), (1, 1));
    // Deletion leaves no prekey behind.
    r.delete_account_rows(&alice.account).await.unwrap();
    let left = r.remnants(&alice.account, &[alice.device]).await.unwrap();
    assert!(left.is_empty(), "{left:?}");
}

/// No one-time prekey is ever served twice under parallel claims. 400
/// claims at once, from eight independent database connections, against 200 one-time keys of
/// each kind, three rounds: every served key is distinct, and served plus still stored is
/// always exactly what was uploaded (nothing served twice, nothing lost).
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn no_one_time_prekey_is_ever_served_twice_under_parallel_claims() {
    let Some(first) = registry().await else {
        return;
    };
    let target = registered(&first).await;
    let requester = registered(&first).await;
    // Eight registries on eight connections to the same database.
    let mut conns = vec![std::sync::Arc::new(first)];
    for _ in 1..8 {
        let db = conns[0].db().config_clone().unwrap();
        conns.push(std::sync::Arc::new(
            Registry::connect(Db::connect(db).await.unwrap())
                .await
                .unwrap(),
        ));
    }
    let mut next_id = 0u32;
    for round in 0..3 {
        // 200 of each kind, in two uploads of 100.
        for _ in 0..2 {
            conns[0]
                .put_keys(&target.device, &full_update([5; 33], next_id, 100), 200)
                .await
                .unwrap();
            next_id += 100;
        }
        let tasks: Vec<_> = (0..400)
            .map(|i| {
                let r = std::sync::Arc::clone(&conns[i % conns.len()]);
                let (account, device) = (target.account, requester.device);
                tokio::spawn(async move {
                    r.claim_bundles(&account, None, &device, true)
                        .await
                        .unwrap()
                })
            })
            .collect();
        let mut ec = std::collections::HashSet::new();
        let mut kem = std::collections::HashSet::new();
        let (mut ec_served, mut kem_served) = (0u64, 0u64);
        for t in tasks {
            for b in t.await.unwrap() {
                if let Some(k) = b.one_time_ec {
                    ec_served += 1;
                    assert!(ec.insert(k), "round {round}: an X25519 prekey served twice");
                }
                if b.kem_one_time {
                    kem_served += 1;
                    assert!(
                        kem.insert(b.kem),
                        "round {round}: an ML-KEM prekey served twice"
                    );
                }
            }
        }
        let (ec_left, kem_left) = conns[0].prekey_counts(&target.device).await.unwrap();
        println!(
            "round {round}: served {ec_served} X25519 and {kem_served} ML-KEM one-time prekeys of 200 each; {ec_left} and {kem_left} left"
        );
        assert_eq!(
            ec_served + ec_left,
            200,
            "round {round}: X25519 conservation"
        );
        assert_eq!(
            kem_served + kem_left,
            200,
            "round {round}: ML-KEM conservation"
        );
        // 400 claims for 200 keys: under contention a claim may give up and serve none, but
        // nearly all keys go out.
        assert!(
            ec_served >= 190 && kem_served >= 190,
            "round {round}: too few served"
        );
        // Drain what is left so the next round starts from 200.
        while conns[0]
            .claim_bundles(&target.account, None, &requester.device, true)
            .await
            .unwrap()
            .iter()
            .any(|b| b.one_time_ec.is_some() || b.kem_one_time)
        {}
    }
}

// ----- MLS KeyPackages -----

use songbird_accounts::StoredKeyPackage;

// Production checks expiration against time::now() in SurrealDB. After
// host sleep the container clock may lag well beyond the 10 s test offset.
async fn package_factory(r: &Registry) -> impl Fn(u32, i64) -> StoredKeyPackage + use<> {
    let seconds = r
        .db()
        .query1("RETURN time::unix(time::now());", Vec::new())
        .await
        .unwrap()
        .as_i64()
        .unwrap();
    let now = u64::try_from(seconds).unwrap();
    move |tag, valid_for| {
        let mut reference = [0u8; 32];
        reference[..4].copy_from_slice(&tag.to_be_bytes());
        reference[4] = 0xAB;
        StoredKeyPackage {
            reference,
            package: blob(9, tag, 300),
            not_after: now.checked_add_signed(valid_for).unwrap(),
        }
    }
}

#[tokio::test]
async fn key_packages_are_single_use_expire_and_fall_back_to_last_resort() {
    let Some(r) = registry().await else { return };
    let alice = registered(&r).await;
    let bob = registered(&r).await;
    let kp = package_factory(&r).await;
    // Nothing yet: Alice's device is left out.
    assert!(
        r.claim_key_packages(&alice.account, None, &bob.device, true)
            .await
            .unwrap()
            .is_empty()
    );
    r.put_key_packages(
        &alice.device,
        &[kp(1, 3600), kp(2, -10)],
        Some(&kp(100, 3600)),
        10,
    )
    .await
    .unwrap();
    // The expired one is never served or counted.
    assert_eq!(
        r.key_package_counts(&alice.device).await.unwrap(),
        (1, true)
    );
    let c = r
        .claim_key_packages(&alice.account, None, &bob.device, true)
        .await
        .unwrap();
    assert_eq!((c.len(), c[0].one_time), (1, true));
    assert_eq!(&c[0].package[..], &kp(1, 0).package[..]);
    // Then the last-resort one, again and again.
    for _ in 0..2 {
        let c = r
            .claim_key_packages(&alice.account, None, &bob.device, true)
            .await
            .unwrap();
        assert!(!c[0].one_time);
        assert_eq!(&c[0].package[..], &kp(100, 0).package[..]);
    }
    // Duplicates by reference; the bound.
    r.put_key_packages(&alice.device, &[kp(3, 3600)], None, 10)
        .await
        .unwrap();
    assert!(matches!(
        r.put_key_packages(&alice.device, &[kp(3, 3600)], None, 10)
            .await,
        Err(RegistryError::Duplicate)
    ));
    let many: Vec<_> = (10..20).map(|i| kp(i, 3600)).collect();
    assert!(matches!(
        r.put_key_packages(&alice.device, &many, None, 10).await,
        Err(RegistryError::Full)
    ));
    // `one_time = false`: the last-resort one even with single-use ones left.
    let c = r
        .claim_key_packages(&alice.account, None, &bob.device, false)
        .await
        .unwrap();
    assert!(!c[0].one_time);
    // The sweep removes the expired row; deletion removes the rest.
    assert!(r.delete_expired_key_packages(100).await.unwrap() >= 1);
    r.delete_account_rows(&alice.account).await.unwrap();
    let left = r.remnants(&alice.account, &[alice.device]).await.unwrap();
    assert!(left.is_empty(), "{left:?}");
}

/// The same gate for KeyPackages: 400 concurrent claims over eight connections against 200
/// single-use packages, two rounds: each served once, none twice, none lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn no_key_package_is_ever_served_twice_under_parallel_claims() {
    let Some(first) = registry().await else {
        return;
    };
    let kp = package_factory(&first).await;
    let target = registered(&first).await;
    let requester = registered(&first).await;
    let mut conns = vec![std::sync::Arc::new(first)];
    for _ in 1..8 {
        let db = conns[0].db().config_clone().unwrap();
        conns.push(std::sync::Arc::new(
            Registry::connect(Db::connect(db).await.unwrap())
                .await
                .unwrap(),
        ));
    }
    conns[0]
        .put_key_packages(&target.device, &[], Some(&kp(0, 3600)), 200)
        .await
        .unwrap();
    let mut next = 1u32;
    for round in 0..2 {
        for _ in 0..2 {
            let batch: Vec<_> = (next..next + 100).map(|i| kp(i, 3600)).collect();
            conns[0]
                .put_key_packages(&target.device, &batch, None, 200)
                .await
                .unwrap();
            next += 100;
        }
        let tasks: Vec<_> = (0..400)
            .map(|i| {
                let r = std::sync::Arc::clone(&conns[i % conns.len()]);
                let (account, device) = (target.account, requester.device);
                tokio::spawn(async move {
                    r.claim_key_packages(&account, None, &device, true)
                        .await
                        .unwrap()
                })
            })
            .collect();
        let mut seen = std::collections::HashSet::new();
        let mut served = 0u64;
        for t in tasks {
            for c in t.await.unwrap() {
                if c.one_time {
                    served += 1;
                    assert!(
                        seen.insert(c.package),
                        "round {round}: a KeyPackage served twice"
                    );
                }
            }
        }
        let (left, _) = conns[0].key_package_counts(&target.device).await.unwrap();
        println!("round {round}: served {served} single-use KeyPackages of 200; {left} left");
        assert_eq!(served + left, 200, "round {round}: conservation");
        assert!(served >= 190, "round {round}: too few served");
        while conns[0]
            .claim_key_packages(&target.account, None, &requester.device, true)
            .await
            .unwrap()
            .iter()
            .any(|c| c.one_time)
        {}
    }
}

/// Parallel upload requests can land on different API replicas.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_parts_share_one_upload_and_an_exact_write_budget() {
    let Some(a) = registry().await else { return };
    let replica = async || {
        let db = Db::connect(a.db().config_clone().unwrap()).await.unwrap();
        Registry::connect(db).await.unwrap()
    };
    let b = replica().await;
    let c = replica().await;
    let grant = Grant {
        device: DeviceId::random().unwrap(),
        size: 11 << 20,
        fetches: 2,
    };
    let ttl = Duration::from_secs(60);
    for _ in 0..4 {
        let obj = ObjectKey::random().unwrap();
        a.create_grant(&obj, &grant, ttl).await.unwrap();
        let (one, two, three) = tokio::join!(
            a.set_grant_upload(&obj, "first"),
            b.set_grant_upload(&obj, "second"),
            c.set_grant_upload(&obj, "third"),
        );
        let winner = one.unwrap().unwrap();
        assert_eq!(two.unwrap().unwrap(), winner);
        assert_eq!(three.unwrap().unwrap(), winner);
        let (x, y, z) = tokio::join!(
            a.spend_part(&obj, 2),
            b.spend_part(&obj, 2),
            c.spend_part(&obj, 2),
        );
        assert_eq!(
            [x, y, z]
                .into_iter()
                .map(Result::unwrap)
                .filter(|v| *v)
                .count(),
            2
        );
        let (x, y, z) = tokio::join!(
            a.touch_grant(&obj, ttl),
            b.touch_grant(&obj, ttl),
            c.touch_grant(&obj, ttl),
        );
        x.unwrap();
        y.unwrap();
        z.unwrap();
        assert!(!b.spend_part(&obj, 2).await.unwrap());
        assert_eq!(
            c.pending_upload(&obj).await.unwrap().unwrap().upload,
            Some(winner)
        );
    }
}

/// Resumable grants: two racing first parts record one multipart upload;
/// parts keep the grant alive, but never past its deadline; completion still uses it once.
#[tokio::test]
async fn resumable_grants_record_one_upload_and_slide_to_a_deadline() {
    let Some(r) = registry().await else { return };
    let obj = ObjectKey::random().unwrap();
    let g = Grant {
        device: DeviceId::random().unwrap(),
        size: 20 << 20,
        fetches: 1,
    };
    r.create_grant(&obj, &g, Duration::from_secs(2))
        .await
        .unwrap();
    let p = r.pending_upload(&obj).await.unwrap().unwrap();
    assert_eq!((p.grant, p.upload.clone()), (g, None));
    assert!(!format!("{p:?}").contains("upload-"));
    let (a, b) = tokio::join!(
        r.set_grant_upload(&obj, "upload-a"),
        r.set_grant_upload(&obj, "upload-b")
    );
    let (a, b) = (a.unwrap().unwrap(), b.unwrap().unwrap());
    assert_eq!(a, b, "one upload wins and both see it");
    assert_eq!(
        r.pending_upload(&obj)
            .await
            .unwrap()
            .unwrap()
            .upload
            .as_deref(),
        Some(a.as_str())
    );
    // Sliding: touched past its first expiry, the grant lives on.
    r.touch_grant(&obj, Duration::from_secs(60)).await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(r.grant(&obj).await.unwrap().is_some());
    // An expired grant cannot be touched back to life or given an upload.
    let gone = ObjectKey::random().unwrap();
    r.create_grant(&gone, &g, Duration::ZERO).await.unwrap();
    r.touch_grant(&gone, Duration::from_secs(60)).await.unwrap();
    assert!(r.grant(&gone).await.unwrap().is_none());
    assert_eq!(r.set_grant_upload(&gone, "x").await.unwrap(), None);
    assert!(r.complete_upload(&obj).await.unwrap());
    assert!(r.pending_upload(&obj).await.unwrap().is_none());
    // A retried completion finds the attachment: never "gone", so the caller keeps the object;
    // an expired grant cannot complete.
    assert_eq!(
        r.finish_upload(&obj).await.unwrap(),
        songbird_accounts::UploadEnd::Attached
    );
    let late = ObjectKey::random().unwrap();
    r.create_grant(&late, &g, Duration::ZERO).await.unwrap();
    assert_eq!(
        r.finish_upload(&late).await.unwrap(),
        songbird_accounts::UploadEnd::Gone
    );
    // Part writes are counted: retries allowed, endless rewrites not.
    let counted = ObjectKey::random().unwrap();
    r.create_grant(&counted, &g, Duration::from_secs(60))
        .await
        .unwrap();
    for _ in 0..3 {
        assert!(r.spend_part(&counted, 3).await.unwrap());
    }
    assert!(!r.spend_part(&counted, 3).await.unwrap());
    assert!(!r.spend_part(&late, 3).await.unwrap(), "expired");
}

// ----- times to the day, no push time, keyed usernames -----

fn bytes_var(name: &str, b: &[u8]) -> (String, songbird_surreal::Value) {
    (
        name.into(),
        songbird_surreal::Value::Bytes(b.to_vec().into()),
    )
}

/// The registry's database as it was before exact times, a push registration's time.
/// Opening the registry over it floors the times once and drops the push time.
#[tokio::test]
async fn times_are_kept_to_the_day_and_push_rows_have_none() {
    let Some(cfg) = db_config("accounts") else {
        return;
    };
    let db = Db::connect(cfg.clone()).await.unwrap();
    db.exec(
        "DEFINE TABLE account SCHEMAFULL;
         DEFINE FIELD at ON account TYPE datetime;
         DEFINE FIELD deleting ON account TYPE bool;
         DEFINE FIELD last_seen ON account TYPE option<datetime>;
         DEFINE TABLE device SCHEMAFULL;
         DEFINE FIELD account ON device TYPE bytes;
         DEFINE FIELD key ON device TYPE bytes;
         DEFINE FIELD disabled ON device TYPE bool;
         DEFINE FIELD at ON device TYPE datetime;
         DEFINE TABLE push_token SCHEMAFULL;
         DEFINE FIELD sealed ON push_token TYPE bytes;
         DEFINE FIELD at ON push_token TYPE datetime;
         CREATE account:[$a] SET at = d'2026-03-04T05:06:07.891Z', deleting = false,
           last_seen = d'2026-03-05T22:23:24.5Z';
         CREATE device:[$d] SET account = $a, key = $a, disabled = false,
           at = d'2026-03-04T05:06:07.891Z';
         CREATE push_token:[$p] SET sealed = $p, at = d'2026-03-06T07:08:09.1Z';",
        vec![
            bytes_var("a", &[1; 16]),
            bytes_var("d", &[2; 16]),
            bytes_var("p", &[3; 32]),
        ],
    )
    .await
    .unwrap();
    let r = Registry::connect(db).await.unwrap();
    let read = |sql: &'static str| {
        let r = &r;
        async move {
            r.db()
                .query1(
                    sql,
                    vec![
                        bytes_var("a", &[1; 16]),
                        bytes_var("d", &[2; 16]),
                        bytes_var("p", &[3; 32]),
                    ],
                )
                .await
                .unwrap()
        }
    };
    let yes = songbird_surreal::Value::Bool(true);
    assert_eq!(
        read("RETURN account:[$a].at = d'2026-03-04T00:00:00Z';").await,
        yes
    );
    assert_eq!(
        read("RETURN account:[$a].last_seen = d'2026-03-05T00:00:00Z';").await,
        yes
    );
    assert_eq!(
        read("RETURN device:[$d].at = d'2026-03-04T00:00:00Z';").await,
        yes
    );
    assert_eq!(
        read("RETURN push_token:[$p].at = NONE AND push_token:[$p].sealed != NONE;").await,
        yes,
        "the push time is gone, the registration stays"
    );
    // Opening again changes nothing (the step is marked done) and fails nowhere.
    let again = Registry::connect(Db::connect(cfg).await.unwrap())
        .await
        .unwrap();
    let v = again
        .db()
        .query1(
            "RETURN account:[$a].at = d'2026-03-04T00:00:00Z';",
            vec![bytes_var("a", &[1; 16])],
        )
        .await
        .unwrap();
    assert_eq!(v, yes);
}

/// New rows: whatever a query sends, a day is what is kept (floored, and recent), and a push
/// time can no longer be written at all.
#[tokio::test]
async fn new_rows_keep_only_the_day() {
    let Some(r) = registry().await else { return };
    let yes = songbird_surreal::Value::Bool(true);
    let n = registered(&r).await;
    r.touch(&n.account).await.unwrap();
    for (sql, what) in [
        (
            "LET $t = account:[$a].at; RETURN $t = time::floor($t, 1d) AND $t > time::now() - 2d;",
            "account",
        ),
        (
            "LET $t = account:[$a].last_seen; RETURN $t = time::floor($t, 1d) AND $t > time::now() - 2d;",
            "last use",
        ),
        (
            "LET $t = device:[$d].at; RETURN $t = time::floor($t, 1d) AND $t > time::now() - 2d;",
            "device",
        ),
    ] {
        let v = r
            .db()
            .query(
                sql,
                vec![
                    bytes_var("a", n.account.as_bytes()),
                    bytes_var("d", n.device.as_bytes()),
                ],
            )
            .await
            .unwrap();
        assert_eq!(v.last(), Some(&yes), "{what}");
    }
    // A push time can no longer be written at all.
    assert!(
        r.db()
            .query(
                "UPSERT push_token:[$p] SET sealed = $p, at = time::now();",
                vec![bytes_var("p", &[4; 32])],
            )
            .await
            .is_err()
    );
}

/// The push store's database before rows with a time lose it when the store opens.
#[tokio::test]
async fn push_store_rows_lose_their_time() {
    let Some(cfg) = db_config("push") else { return };
    let db = Db::connect(cfg).await.unwrap();
    db.exec(
        "DEFINE TABLE push_token SCHEMAFULL;
         DEFINE FIELD sealed ON push_token TYPE bytes;
         DEFINE FIELD at ON push_token TYPE datetime;
         CREATE push_token:[$p] SET sealed = $p, at = time::now();",
        vec![bytes_var("p", &[5; 32])],
    )
    .await
    .unwrap();
    let p = PushStore::connect(db).await.unwrap();
    let row = p
        .db()
        .query1(
            "SELECT * FROM ONLY push_token:[$p];",
            vec![bytes_var("p", &[5; 32])],
        )
        .await
        .unwrap();
    let songbird_surreal::Value::Map(fields) = row else {
        panic!("a row")
    };
    let names: Vec<&str> = fields.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(names.len(), 2, "id and sealed only: {names:?}");
    assert!(names.contains(&"sealed") && !names.contains(&"at"));
    p.put(&[6; 32], b"new").await.unwrap();
    assert_eq!(
        p.get(&[6; 32]).await.unwrap().as_deref(),
        Some(b"new".as_slice())
    );
}

/// Username rows from before  (the ID the client's hash) are keyed once: the row moves to
/// its stored value, the account names it, and the directory gets the commitment.
#[tokio::test]
async fn rows_from_before_d0191_are_keyed_once() {
    let Some(r) = registry().await else { return };
    let a = registered(&r).await;
    let (held, owned) = (uname(), uname());
    // Written as before no `kv`, the account naming the hash itself.
    r.db()
        .query(
            "CREATE username:[$o] SET account = $a, held_until = NONE RETURN NONE;
             UPDATE account:[$a] SET username = $o RETURN NONE;
             CREATE username:[$h] SET account = NONE,
               held_until = time::now() + 1d RETURN NONE;",
            vec![
                bytes_var("a", a.account.as_bytes()),
                bytes_var("o", &owned),
                bytes_var("h", &held),
            ],
        )
        .await
        .unwrap();
    // Stand-in for `k·hash` (api's key; `songbird-keys` tests the real one).
    let key = |h: &[u8; 32]| Some(h.map(|b| b ^ 0xA5));
    let before = r.kt_pending(100).await.unwrap();
    assert_eq!(r.key_usernames(key).await.unwrap(), 2);
    let stored = key(&owned).unwrap();
    assert_eq!(r.username_of(&a.account).await.unwrap(), Some(stored));
    assert_eq!(
        r.lookup_username(&stored).await.unwrap().unwrap().account,
        a.account
    );
    assert_eq!(
        r.lookup_username(&owned).await.unwrap(),
        None,
        "no row under the hash"
    );
    // The held one stays held, under its stored value: nobody can claim it.
    let other = registered(&r).await;
    assert!(matches!(
        r.set_username(
            &other.account,
            &songbird_accounts::UsernameClaim {
                stored: key(&held).unwrap(),
                hash: held
            }
        )
        .await,
        Err(RegistryError::Taken)
    ));
    // The directory publishes the commitment, under the account's salt.
    let pending = r.kt_pending(100).await.unwrap();
    let mine = pending.iter().find(|p| p.account == a.account).unwrap();
    assert!(mine.changes.contains(&(
        songbird_accounts::kt::KtKind::Username,
        songbird_accounts::kt::username_commitment(&mine.salt, &owned)
    )));
    assert!(
        before
            .iter()
            .all(|p| p.account != a.account || p.generation < mine.generation)
    );
    // Again: nothing left to key, nothing keyed twice.
    assert_eq!(r.key_usernames(key).await.unwrap(), 0);
    assert_eq!(r.username_of(&a.account).await.unwrap(), Some(stored));
}

#[cfg(feature = "private-groups")]
mod private_log {
    mod reset;
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
    use songbird_accounts::private_log::{Head, Keys, Position, ResultOfWrite};
    use songbird_proto::private_group::{Class, statement};

    const GROUP: [u8; 16] = [3; 16];
    fn signer(n: u8) -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[n; 32]).unwrap()
    }
    fn keys(n: u8) -> Keys {
        let public = |v| signer(v).public_key().as_ref().try_into().unwrap();
        Keys {
            read: Keys::read_hash(&[n; 16]),
            post: public(n),
            edit: public(n + 1),
            add: public(n + 2),
            members: public(n + 3),
            ask: public(n + 5),
            admin: public(n + 4),
        }
    }
    fn message(epoch: u64, class: Class, n: u8) -> Vec<u8> {
        let mut b = vec![0, 1, 0, 2, 16];
        b.extend(GROUP);
        b.extend(epoch.to_be_bytes());
        b.push(class.content_type());
        b.extend([
            2,
            songbird_proto::private_group::VERSION,
            class.code(),
            1,
            1,
            1,
            n,
        ]);
        if class == Class::Members {
            // What the members open. The service only sees that it is there.
            b = songbird_proto::private_group::with_sealed(&[7; 64], &b).unwrap();
        }
        b
    }
    fn sig(n: u8, statement: &[u8]) -> [u8; 64] {
        signer(n).sign(statement).as_ref().try_into().unwrap()
    }

    /// Everyone in a group has the key for requests, and it is good for nothing else.
    #[tokio::test]
    async fn the_key_for_requests_writes_requests_only() {
        let Some(r) = registry().await else { return };
        r.new_private_group(&GROUP, &keys(1)).await.unwrap();
        let start = Position::default();
        let ask = message(0, Class::Ask, 7);
        let place = |seq, class, body: &[u8]| statement(&GROUP, 0, 0, seq, class, body);
        let signed = place(1, Class::Ask, &ask);
        for wrong in 1..=5 {
            let proof = sig(wrong, &signed);
            let e = r.private_ask(&GROUP, start, &ask, &proof).await;
            assert!(e.is_err(), "key {wrong}");
        }
        for (class, n) in [(Class::Post, 8), (Class::Edit, 9)] {
            let body = message(0, class, n);
            let proof = sig(6, &place(1, class, &body));
            assert!(r.private_post(&GROUP, start, &body, &proof).await.is_err());
            assert!(r.private_edit(&GROUP, start, &body, &proof).await.is_err());
            assert!(r.private_ask(&GROUP, start, &body, &proof).await.is_err());
        }
        // One byte more than a request may have.
        let mut long = ask.clone();
        long.resize(songbird_proto::private_group::MAX_ASK + 1, 7);
        let proof = sig(6, &place(1, Class::Ask, &long));
        assert!(r.private_ask(&GROUP, start, &long, &proof).await.is_err());

        let proof = sig(6, &signed);
        let write = || r.private_ask(&GROUP, start, &ask, &proof);
        assert_eq!(write().await.unwrap(), ResultOfWrite::Stored);
        assert_eq!(
            write().await.unwrap(),
            ResultOfWrite::Replay,
            "again, as after a lost answer"
        );
        let entry = r.private_record(&GROUP, 0, 1, &[1; 16]).await.unwrap();
        let tag = songbird_proto::private_group::ASK_RECORD.as_slice();
        assert_eq!(entry.unwrap().as_ref(), [tag, &proof, &ask].concat());
        let inside = r.private_entry(&GROUP, 0, 1, &[1; 16]).await.unwrap();
        assert_eq!(inside.unwrap().as_ref(), ask);
        // It takes a place in the order like everything else, and the next one goes on.
        let second = message(0, Class::Post, 1);
        let proof = sig(1, &place(2, Class::Post, &second));
        assert!(
            r.private_post(&GROUP, start, &second, &proof)
                .await
                .is_err()
        );
        let next = Position { seq: 1, ..start };
        r.private_post(&GROUP, next, &second, &proof).await.unwrap();
    }

    #[tokio::test]
    async fn anonymous_log_scopes_authorization_and_orders_writes() {
        let Some(r) = registry().await else { return };
        let k = keys(1);
        r.new_private_group(&GROUP, &k).await.unwrap();
        assert!(r.new_private_group(&GROUP, &keys(11)).await.is_err());
        assert!(r.legacy_groups_empty().await.unwrap());
        assert!(r.private_head(&GROUP, &[2; 16]).await.unwrap().is_none());
        let pos = Position::default();
        let Head { position, .. } = r.private_head(&GROUP, &[1; 16]).await.unwrap().unwrap();
        assert_eq!(position, pos);
        let b = message(0, Class::Post, 7);
        let signed = statement(&GROUP, 0, 0, 1, Class::Post, &b);
        let ok = sig(1, &signed);
        let write = |s| r.private_post(&GROUP, pos, &b, s);
        let wrong = sig(3, &signed);
        assert!(write(&wrong).await.is_err());
        assert!(
            r.private_post(&GROUP, pos, &message(0, Class::Add, 8), &ok)
                .await
                .is_err()
        );
        assert!(
            r.private_post(&GROUP, pos, &message(1, Class::Post, 8), &ok)
                .await
                .is_err()
        );
        let second = message(0, Class::Post, 8);
        let other = sig(1, &statement(&GROUP, 0, 0, 1, Class::Post, &second));
        let (a, b2) = tokio::join!(write(&ok), r.private_post(&GROUP, pos, &second, &other));
        assert_ne!(a.is_ok(), b2.is_ok());
        let (body, signature) = if a.is_ok() {
            (&b, &ok)
        } else {
            (&second, &other)
        };
        assert_eq!(
            r.private_post(&GROUP, pos, body, signature).await.unwrap(),
            ResultOfWrite::Replay
        );
        assert_eq!(
            r.private_head(&GROUP, &[1; 16])
                .await
                .unwrap()
                .unwrap()
                .position
                .seq,
            1
        );
        assert_eq!(
            r.private_entry(&GROUP, 0, 1, &[1; 16])
                .await
                .unwrap()
                .unwrap()
                .as_ref(),
            body
        );
        assert!(
            r.private_entry(&GROUP, 0, 1, &[2; 16])
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            r.private_entry(&GROUP, 1, 1, &[1; 16])
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            r.private_entry(&GROUP, 0, 2, &[1; 16])
                .await
                .unwrap()
                .is_none()
        );
        r.db()
            .exec("UPDATE pg1_entry SET at = time::now() - 31d;", vec![])
            .await
            .unwrap();
        assert!(
            r.private_entry(&GROUP, 0, 1, &[1; 16])
                .await
                .unwrap()
                .is_none()
        );
        r.purge_private_groups().await.unwrap();
        assert_eq!(
            r.db()
                .query1("RETURN count(SELECT id FROM pg1_entry);", vec![])
                .await
                .unwrap()
                .as_i64(),
            Some(0)
        );
    }
    use songbird_accounts::private_log::Change;

    #[tokio::test]
    async fn private_log_rotation_never_delegates_admin_and_reopens_cleanly() {
        let Some(cfg) = db_config("private") else {
            return;
        };
        let r = Registry::connect(Db::connect(cfg.clone()).await.unwrap())
            .await
            .unwrap();
        let k = keys(1);
        r.new_private_group(&GROUP, &k).await.unwrap();
        let pos = Position::default();
        let add = message(0, Class::Add, 8);
        let b = message(0, Class::Add, 9);
        let next = Keys {
            read: Keys::read_hash(&[2; 16]),
            ..k
        };
        let first = Change {
            class: Class::Add,
            next,
            body: &add,
        };
        let second = Change {
            class: Class::Add,
            body: &b,
            ..first
        };
        let replace_admin = Change {
            next: keys(11),
            ..first
        };
        let sign = |c: Change<'_>| sig(3, &c.statement(&GROUP, pos).unwrap());
        assert!(
            r.private_commit(&GROUP, pos, &replace_admin, &sign(replace_admin), None)
                .await
                .is_err()
        );
        assert!(
            r.private_commit(&GROUP, pos, &first, &sign(second), None)
                .await
                .is_err()
        );
        let sa = sign(first);
        let sb = sign(second);
        let (a, b) = tokio::join!(
            r.private_commit(&GROUP, pos, &first, &sa, None),
            r.private_commit(&GROUP, pos, &second, &sb, None)
        );
        assert_ne!(a.is_ok(), b.is_ok());
        let (winner, proof) = if a.is_ok() { (first, sa) } else { (second, sb) };
        drop(r);
        let r = Registry::connect(Db::connect(cfg).await.unwrap())
            .await
            .unwrap();
        assert_eq!(
            r.private_commit(&GROUP, pos, &winner, &proof, None)
                .await
                .unwrap(),
            ResultOfWrite::Replay
        );
        assert!(r.private_head(&GROUP, &[1; 16]).await.unwrap().is_none());
        let head = r.private_head(&GROUP, &[2; 16]).await.unwrap().unwrap();
        assert_eq!(head.keys, next);
        assert_eq!(
            head.position,
            Position {
                epoch: 1,
                rev: 1,
                seq: 1
            }
        );
        assert_eq!(
            r.private_entry(&GROUP, 0, 1, &[1; 16])
                .await
                .unwrap()
                .unwrap()
                .as_ref(),
            winner.body
        );
        assert!(
            r.private_entry(&GROUP, 0, 1, &[2; 16])
                .await
                .unwrap()
                .is_none()
        );
        check_removal(&r, head.position, k).await;
    }

    async fn check_removal(r: &Registry, pos: Position, k: Keys) {
        let removal = message(1, Class::Members, 4);
        let change = Change {
            class: Class::Members,
            next: keys(11),
            body: &removal,
        };
        let payload = change.statement(&GROUP, pos).unwrap();
        let members = sig(4, &payload);
        let admin = sig(5, &payload);
        assert!(
            r.private_commit(&GROUP, pos, &change, &members, None)
                .await
                .is_err()
        );
        assert!(
            r.private_commit(&GROUP, pos, &change, &members, Some(&sig(15, &payload)))
                .await
                .is_err()
        );
        let reuse = Change {
            next: Keys {
                post: k.post,
                ..change.next
            },
            ..change
        };
        let p = reuse.statement(&GROUP, pos).unwrap();
        assert!(
            r.private_commit(&GROUP, pos, &reuse, &sig(4, &p), Some(&sig(5, &p)))
                .await
                .is_err()
        );
        assert_eq!(
            r.private_commit(&GROUP, pos, &change, &members, Some(&admin))
                .await
                .unwrap(),
            ResultOfWrite::Stored
        );
        let now = r.private_head(&GROUP, &[11; 16]).await.unwrap().unwrap();
        assert_eq!(now.position.epoch, 2);
        let m = message(2, Class::Post, 9);
        let p = statement(&GROUP, 2, 2, 3, Class::Post, &m);
        assert!(
            r.private_post(&GROUP, now.position, &m, &sig(1, &p))
                .await
                .is_err()
        );
        r.private_post(&GROUP, now.position, &m, &sig(11, &p))
            .await
            .unwrap();
        assert!(
            r.private_entry(&GROUP, 2, 3, &[2; 16])
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            r.private_entry(&GROUP, 2, 3, &[11; 16])
                .await
                .unwrap()
                .is_some()
        );
    }
    #[tokio::test]
    async fn private_log_rejects_stale_void_and_fences_old_proofs() {
        let Some(r) = registry().await else { return };
        let k = keys(1);
        r.new_private_group(&GROUP, &k).await.unwrap();
        let pos = Position::default();
        let body = message(0, Class::Add, 8);
        let change = Change {
            class: Class::Add,
            next: Keys {
                read: Keys::read_hash(&[2; 16]),
                ..k
            },
            body: &body,
        };
        let signed = sig(3, &change.statement(&GROUP, pos).unwrap());
        r.private_commit(&GROUP, pos, &change, &signed, None)
            .await
            .unwrap();
        let v = r
            .private_void_target(&GROUP, 0, 1, &[1; 16])
            .await
            .unwrap()
            .unwrap();
        assert!(
            r.private_void_target(&GROUP, 0, 1, &[2; 16])
                .await
                .unwrap()
                .is_none()
        );
        let payload = v.statement(&GROUP);
        let admin = sig(5, &payload);
        assert!(r.private_void(&GROUP, v, &sig(3, &payload)).await.is_err());
        r.private_wake(&GROUP, 1, &[2; 16], &[1; 573])
            .await
            .unwrap();
        r.private_void(&GROUP, v, &admin).await.unwrap();
        assert_ended(&r, 1).await;
        let h = r.private_head(&GROUP, &[1; 16]).await.unwrap().unwrap();
        assert_eq!(
            h.position,
            Position {
                epoch: 0,
                rev: 2,
                seq: 1
            }
        );
        assert!(r.private_head(&GROUP, &[2; 16]).await.unwrap().is_none());
        assert!(
            r.private_commit(&GROUP, pos, &change, &signed, None)
                .await
                .is_err()
        );
        assert!(r.private_void(&GROUP, v, &admin).await.is_err());
        let row = r
            .private_entry(&GROUP, 0, 1, &[1; 16])
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            row.as_ref(),
            [payload.as_slice(), admin.as_slice()].concat()
        );
        let signed = sig(3, &change.statement(&GROUP, h.position).unwrap());
        r.private_commit(&GROUP, h.position, &change, &signed, None)
            .await
            .unwrap();
        assert!(r.private_void(&GROUP, v, &admin).await.is_err());
        let head = r.private_head(&GROUP, &[2; 16]).await.unwrap().unwrap();
        assert_eq!(
            head.position,
            Position {
                epoch: 1,
                rev: 3,
                seq: 2
            }
        );
    }
    #[tokio::test]
    async fn private_log_never_voids_across_a_later_write() {
        let Some(r) = registry().await else { return };
        let k = keys(1);
        assert!(
            r.new_private_group(&GROUP, &Keys { edit: k.add, ..k })
                .await
                .is_err()
        );
        r.new_private_group(&GROUP, &k).await.unwrap();
        let pos = Position::default();
        let body = message(0, Class::Add, 8);
        let change = Change {
            class: Class::Add,
            next: Keys {
                read: Keys::read_hash(&[2; 16]),
                ..k
            },
            body: &body,
        };
        let signed = sig(3, &change.statement(&GROUP, pos).unwrap());
        r.private_commit(&GROUP, pos, &change, &signed, None)
            .await
            .unwrap();
        let v = r
            .private_void_target(&GROUP, 0, 1, &[1; 16])
            .await
            .unwrap()
            .unwrap();
        let pos = Position {
            epoch: 1,
            seq: 1,
            rev: 1,
        };
        let edit = message(1, Class::Edit, 4);
        let signed = statement(&GROUP, 1, 1, 2, Class::Edit, &edit);
        assert!(
            r.private_edit(&GROUP, pos, &edit, &sig(1, &signed))
                .await
                .is_err()
        );
        assert!(
            r.private_post(&GROUP, pos, &edit, &sig(2, &signed))
                .await
                .is_err()
        );
        r.private_edit(&GROUP, pos, &edit, &sig(2, &signed))
            .await
            .unwrap();
        let admin = sig(5, &v.statement(&GROUP));
        assert!(r.private_void(&GROUP, v, &admin).await.is_err());
        assert_eq!(
            r.private_entry(&GROUP, 1, 2, &[2; 16])
                .await
                .unwrap()
                .unwrap()
                .as_ref(),
            edit
        );
    }
    mod wakes {
        use super::*;
        use songbird_accounts::push_token::{Registration, open_wake, seal_wake, wake_context};
        use std::time::Duration;

        /// A push service's keys and the addresses sealed to them.
        struct Phones {
            secret: aws_lc_rs::agreement::PrivateKey,
            public: [u8; 32],
        }

        impl Phones {
            fn new() -> Self {
                let (secret, public) = songbird_accounts::push_token::key_pair(&[5; 32]).unwrap();
                Self { secret, public }
            }
            fn address(&self, rev: u64, phone: u8) -> Vec<u8> {
                let reg = Registration::Apns {
                    token: vec![phone; 32],
                    voip: None,
                };
                seal_wake(&self.public, &wake_context(&GROUP, rev), &reg).unwrap()
            }
            /// The phones a set wakes.
            fn opened(&self, set: &songbird_accounts::private_log::wake::Wakes) -> Vec<u8> {
                let mut phones: Vec<u8> = set
                    .addresses
                    .iter()
                    .map(|a| match open_wake(&self.secret, &set.bind, a).unwrap() {
                        Registration::Apns { token, .. } => token[0],
                        _ => unreachable!(),
                    })
                    .collect();
                phones.sort_unstable();
                phones
            }
        }

        async fn group() -> Option<(Registry, Keys)> {
            let r = registry().await?;
            let k = keys(1);
            r.new_private_group(&GROUP, &k).await.unwrap();
            Some((r, k))
        }

        /// Adds someone: revision 0 becomes revision 1.
        async fn add(r: &Registry, k: Keys) {
            let (pos, body) = (Position::default(), message(0, Class::Add, 8));
            let change = Change {
                class: Class::Add,
                next: Keys {
                    read: Keys::read_hash(&[2; 16]),
                    ..k
                },
                body: &body,
            };
            let signed = sig(3, &change.statement(&GROUP, pos).unwrap());
            for _ in 0..2 {
                // Repeated after a lost answer, it ends the same set once.
                r.private_commit(&GROUP, pos, &change, &signed, None)
                    .await
                    .unwrap();
            }
        }

        async fn owed(r: &Registry) -> Vec<songbird_accounts::private_log::wake::Wakes> {
            r.last_wakes(8).await.unwrap()
        }

        #[tokio::test]
        async fn an_address_is_kept_once_for_the_current_revision_and_members_only() {
            let Some((r, _)) = group().await else { return };
            let p = Phones::new();
            let (a, b) = (p.address(0, 7), p.address(0, 8));
            assert_eq!(r.private_wakes(&GROUP).await.unwrap(), None);
            let mut wrong = a.clone();
            wrong.push(0);
            for (rev, key, address) in [
                (0, [2; 16], &a),     // no member's key
                (1, [1; 16], &a),     // another revision
                (0, [1; 16], &wrong), // another length
            ] {
                assert!(r.private_wake(&GROUP, rev, &key, address).await.is_err());
            }
            for x in [&a, &a, &b] {
                r.private_wake(&GROUP, 0, &[1; 16], x).await.unwrap();
            }
            let set = r.private_wakes(&GROUP).await.unwrap().unwrap();
            assert_eq!(p.opened(&set), [7, 8]);
            assert_eq!(set.bind, wake_context(&GROUP, 0));
            assert!(owed(&r).await.is_empty());
        }

        #[tokio::test]
        async fn a_member_change_gives_each_address_one_last_wake() {
            let Some((r, k)) = group().await else { return };
            let p = Phones::new();
            for phone in [7, 8] {
                r.private_wake(&GROUP, 0, &[1; 16], &p.address(0, phone))
                    .await
                    .unwrap();
            }
            add(&r, k).await;
            // The old key registers no more, and new entries wake nobody yet.
            assert!(
                r.private_wake(&GROUP, 0, &[1; 16], &p.address(0, 9))
                    .await
                    .is_err()
            );
            assert_eq!(r.private_wakes(&GROUP).await.unwrap(), None);
            // Kept until they are queued, however long that takes, and once.
            for _ in 0..2 {
                let [last] = &owed(&r).await[..] else {
                    panic!("one ended set")
                };
                assert_eq!(p.opened(last), [7, 8]);
            }
            // A phone that read the change registers under the new revision meanwhile.
            r.private_wake(&GROUP, 1, &[2; 16], &p.address(1, 8))
                .await
                .unwrap();
            let bind = wake_context(&GROUP, 0);
            r.last_wakes_sent(&bind).await.unwrap();
            assert!(owed(&r).await.is_empty());
            let set = r.private_wakes(&GROUP).await.unwrap().unwrap();
            assert_eq!(p.opened(&set), [8], "the other had its last wake-up");
        }

        #[tokio::test]
        async fn a_change_in_a_group_without_addresses_owes_nothing() {
            let Some((r, k)) = group().await else { return };
            add(&r, k).await;
            assert!(owed(&r).await.is_empty());
        }

        #[tokio::test]
        async fn addresses_are_renewed_on_day_25_and_never_kept_past_day_30() {
            let Some((r, _)) = group().await else { return };
            let p = Phones::new();
            let a = p.address(0, 7);
            let age = |days: u8| {
                let (r, q) = (&r, format!("UPDATE pg1_wake SET at=time::now() - {days}d;"));
                async move { r.db().exec(&q, vec![]).await.unwrap() }
            };
            r.private_wake(&GROUP, 0, &[1; 16], &a).await.unwrap();
            age(24).await;
            r.purge_private_groups().await.unwrap();
            assert!(owed(&r).await.is_empty());
            assert!(r.private_wakes(&GROUP).await.unwrap().is_some());
            age(26).await;
            r.purge_private_groups().await.unwrap();
            assert_eq!(p.opened(&owed(&r).await[0]), [7]);
            assert_eq!(r.private_wakes(&GROUP).await.unwrap(), None);
            // Woken, the phone sends the same address again and is in for another 25 days.
            r.last_wakes_sent(&wake_context(&GROUP, 0)).await.unwrap();
            r.private_wake(&GROUP, 0, &[1; 16], &a).await.unwrap();
            r.purge_private_groups().await.unwrap();
            assert!(r.private_wakes(&GROUP).await.unwrap().is_some());
            // Nothing past 30 days is used, even before a sweep.
            age(31).await;
            assert_eq!(r.private_wakes(&GROUP).await.unwrap(), None);
            // Ended sets nobody could queue for a week go too.
            r.db()
                .exec(
                    "DELETE pg1_wake; CREATE pg1_last:[$b] SET handles=[$b], at=time::now() - 8d;",
                    vec![(
                        "b".to_owned(),
                        songbird_surreal::Value::Bytes(vec![1; 32].into()),
                    )],
                )
                .await
                .unwrap();
            r.purge_private_groups().await.unwrap();
            assert!(owed(&r).await.is_empty());
        }

        /// Registers as a phone does: one told that the registry is busy comes back later.
        async fn register_until_taken(r: &Registry, address: &[u8]) {
            const TRIES: usize = 10;
            for _ in 0..TRIES {
                match r.private_wake(&GROUP, 0, &[1; 16], address).await {
                    Err(RegistryError::Busy) => {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                    done => return done.unwrap(),
                }
            }
            panic!("still busy after {TRIES} tries");
        }

        /// Every member's phone reads a change within the same half minute.
        #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
        async fn a_crowd_registers_while_people_write() {
            let Some((r, _)) = group().await else { return };
            let (r, p) = (std::sync::Arc::new(r), Phones::new());
            let mut tasks = tokio::task::JoinSet::new();
            for phone in 0..120u8 {
                let (r, a) = (std::sync::Arc::clone(&r), p.address(0, phone));
                tasks.spawn(async move {
                    tokio::time::sleep(Duration::from_millis(u64::from(phone) * 25)).await;
                    register_until_taken(&r, &a).await;
                });
            }
            for seq in 0..20u64 {
                let (pos, body) = (
                    Position {
                        epoch: 0,
                        rev: 0,
                        seq,
                    },
                    message(0, Class::Post, 1),
                );
                let signed = sig(1, &statement(&GROUP, 0, 0, seq + 1, Class::Post, &body));
                r.private_post(&GROUP, pos, &body, &signed).await.unwrap();
            }
            while let Some(done) = tasks.join_next().await {
                done.unwrap();
            }
            let set = r.private_wakes(&GROUP).await.unwrap().unwrap();
            assert_eq!(p.opened(&set).len(), 120);
        }
    }

    /// The addresses of `rev` are owed one last wake-up and wake nobody else.
    async fn assert_ended(r: &Registry, rev: u64) {
        assert_eq!(r.private_wakes(&GROUP).await.unwrap(), None);
        let owed = r.last_wakes(8).await.unwrap();
        assert_eq!(owed.len(), 1);
        assert_eq!(
            owed[0].bind,
            songbird_accounts::push_token::wake_context(&GROUP, rev)
        );
    }

    #[tokio::test]
    async fn private_repair_survives_unknown_outcome_and_keeps_quarantined_writes() {
        let Some(r) = registry().await else { return };
        let k = keys(1);
        r.new_private_group(&GROUP, &k).await.unwrap();
        let p = Position::default();
        let body = message(0, Class::Add, 8);
        let add = Change {
            class: Class::Add,
            next: Keys {
                read: Keys::read_hash(&[2; 16]),
                ..k
            },
            body: &body,
        };
        r.private_commit(
            &GROUP,
            p,
            &add,
            &sig(3, &add.statement(&GROUP, p).unwrap()),
            None,
        )
        .await
        .unwrap();
        let early = r
            .private_repair_target(&GROUP, 0, 1, &[1; 16])
            .await
            .unwrap()
            .unwrap();
        let edit = message(1, Class::Edit, 9);
        let pos = Position {
            epoch: 1,
            rev: 1,
            seq: 1,
        };
        r.private_edit(
            &GROUP,
            pos,
            &edit,
            &sig(2, &statement(&GROUP, 1, 1, 2, Class::Edit, &edit)),
        )
        .await
        .unwrap();
        let fresh = message(0, Class::Members, 17);
        let repair = Change {
            class: Class::Members,
            next: keys(11),
            body: &fresh,
        };
        let bad = early.statement(&GROUP, &repair).unwrap();
        assert!(
            r.private_repair(&GROUP, early, &repair, &sig(4, &bad), &sig(5, &bad))
                .await
                .is_err()
        );
        assert!(
            r.private_repair_target(&GROUP, 0, 1, &[2; 16])
                .await
                .unwrap()
                .is_none()
        );
        let target = r
            .private_repair_target(&GROUP, 0, 1, &[1; 16])
            .await
            .unwrap()
            .unwrap();
        let input = target.statement(&GROUP, &repair).unwrap();
        assert!(
            r.private_repair(&GROUP, target, &repair, &sig(4, &input), &sig(3, &input))
                .await
                .is_err()
        );
        let apply = || async {
            r.private_repair(&GROUP, target, &repair, &sig(4, &input), &sig(5, &input))
                .await
                .unwrap()
        };
        r.private_wake(&GROUP, 1, &[2; 16], &[1; 573])
            .await
            .unwrap();
        assert_eq!(apply().await, ResultOfWrite::Stored);
        assert_eq!(apply().await, ResultOfWrite::Replay);
        assert_ended(&r, 1).await;
        verify_repaired_branch(&r, &input, &edit).await;
    }

    async fn verify_repaired_branch(r: &Registry, input: &[u8], edit: &[u8]) {
        assert!(r.private_head(&GROUP, &[2; 16]).await.unwrap().is_none());
        let head = r.private_head(&GROUP, &[11; 16]).await.unwrap().unwrap();
        assert_eq!(
            head.position,
            Position {
                epoch: 1,
                rev: 2,
                seq: 2
            }
        );
        assert_eq!(
            r.private_entry(&GROUP, 1, 2, &[2; 16])
                .await
                .unwrap()
                .unwrap()
                .as_ref(),
            edit
        );
        let marker = r
            .private_entry(&GROUP, 0, 1, &[1; 16])
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            marker.as_ref(),
            [input, &sig(4, input), &sig(5, input)].concat()
        );
        assert!(
            r.private_repair_target(&GROUP, 0, 1, &[1; 16])
                .await
                .unwrap()
                .is_none()
        );
        let post = message(1, Class::Post, 7);
        let proof = statement(&GROUP, 1, 2, 3, Class::Post, &post);
        assert!(
            r.private_post(&GROUP, head.position, &post, &sig(1, &proof))
                .await
                .is_err()
        );
        r.private_post(&GROUP, head.position, &post, &sig(11, &proof))
            .await
            .unwrap();
        assert!(
            r.private_entry(&GROUP, 1, 3, &[2; 16])
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    #[ignore = "bench/group-membership/restart.sh coordinates an isolated on-disk database restart"]
    async fn private_log_process_restart() {
        let mut cfg = db_config("restart").unwrap();
        assert!(cfg.addr.starts_with("127.0.0.1:"));
        let run = std::env::var("SONGBIRD_GROUP_RESTART_RUN").unwrap();
        assert!(run.len() == 32 && run.bytes().all(|v| v.is_ascii_hexdigit()));
        cfg.database = format!("restart_{run}");
        let r = Registry::connect(Db::connect(cfg).await.unwrap())
            .await
            .unwrap();
        let k = keys(1);
        let pos = Position::default();
        let body = message(0, Class::Add, 8);
        let change = Change {
            class: Class::Add,
            next: Keys {
                read: Keys::read_hash(&[2; 16]),
                ..k
            },
            body: &body,
        };
        let proof = sig(3, &change.statement(&GROUP, pos).unwrap());
        match std::env::var("SONGBIRD_GROUP_RESTART_PHASE")
            .unwrap()
            .as_str()
        {
            "write" => {
                r.new_private_group(&GROUP, &k).await.unwrap();
                assert_eq!(
                    r.private_commit(&GROUP, pos, &change, &proof, None)
                        .await
                        .unwrap(),
                    ResultOfWrite::Stored
                );
            }
            "read" => {
                let h = r.private_head(&GROUP, &[2; 16]).await.unwrap().unwrap();
                assert_eq!(
                    h.position,
                    Position {
                        epoch: 1,
                        seq: 1,
                        rev: 1
                    }
                );
                assert_eq!(
                    r.private_entry(&GROUP, 0, 1, &[1; 16])
                        .await
                        .unwrap()
                        .unwrap()
                        .as_ref(),
                    body
                );
                assert_eq!(
                    r.private_commit(&GROUP, pos, &change, &proof, None)
                        .await
                        .unwrap(),
                    ResultOfWrite::Replay
                );
                assert!(r.private_head(&GROUP, &[1; 16]).await.unwrap().is_none());
            }
            _ => panic!("invalid restart phase"),
        }
    }
}
