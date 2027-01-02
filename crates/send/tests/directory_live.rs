//! Following the registry's directory across two processes' worth of handles. Runs when
//! `SONGBIRD_TEST_SURREALDB` (`host:port`) and `SONGBIRD_TEST_SURREALDB_PASS` are set, the notice
//! tests also need `SONGBIRD_TEST_VALKEY`; with `SONGBIRD_REQUIRE_SURREALDB=1` or
//! `SONGBIRD_REQUIRE_VALKEY=1` a missing server fails instead of skipping. Every test uses a
//! database of its own.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "tests"
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use songbird_accounts::{Db, Registry};
use songbird_send::directory::{Directory, LiveDirectory, follow_registry};
use songbird_send::notices;
use songbird_types::{AccountId, DeviceId};
use songbird_valkey::ValkeyConn;
use tokio::sync::watch;

/// Far longer than a test waits: a change seen under it came by a notice.
const NEVER: Duration = Duration::from_hours(1);

fn setting(name: &str, required: &str) -> Option<String> {
    let value = std::env::var(name).ok();
    assert!(
        value.is_some() || std::env::var(required).is_err(),
        "{required} is set but {name} is not"
    );
    value
}

fn valkey() -> Option<redis::Client> {
    setting("SONGBIRD_TEST_VALKEY", "SONGBIRD_REQUIRE_VALKEY")
        .map(|url| redis::Client::open(url).unwrap())
}

/// Two handles on one new registry: the node that changes it and the node that follows it.
async fn registries() -> Option<(Arc<Registry>, Arc<Registry>)> {
    let addr = setting("SONGBIRD_TEST_SURREALDB", "SONGBIRD_REQUIRE_SURREALDB")?;
    let cfg = songbird_surreal::Config {
        addr,
        host: "localhost".into(),
        tls: None,
        user: std::env::var("SONGBIRD_TEST_SURREALDB_USER").unwrap_or_else(|_| "root".into()),
        pass: std::env::var("SONGBIRD_TEST_SURREALDB_PASS").expect("SONGBIRD_TEST_SURREALDB_PASS"),
        namespace: "test".into(),
        database: format!("dir_{}", DeviceId::random().unwrap().to_hex_unredacted()),
        timeout: Duration::from_secs(30),
        max_message_bytes: 16 << 20,
    };
    let open = async |cfg| {
        Arc::new(
            Registry::connect(Db::connect(cfg).await.unwrap())
                .await
                .unwrap(),
        )
    };
    Some((open(cfg.clone()).await, open(cfg).await))
}

struct Follower {
    live: Arc<LiveDirectory>,
    generation: Arc<AtomicU64>,
    stop: watch::Sender<bool>,
}

impl Follower {
    async fn start(registry: &Arc<Registry>, every: Duration) -> Self {
        let live = Arc::new(LiveDirectory::from(
            Directory::from_registry(registry).await.unwrap(),
        ));
        let generation = Arc::new(AtomicU64::new(0));
        let (stop, stopped) = watch::channel(false);
        tokio::spawn(follow_registry(
            Arc::clone(registry),
            Arc::clone(&live),
            Arc::clone(&generation),
            every,
            stopped,
        ));
        let f = Self {
            live,
            generation,
            stop,
        };
        // Its first look, made at once whatever `every` is.
        f.until("the first look", |_| {
            f.generation.load(Ordering::Acquire) > 0
        })
        .await;
        f
    }

    async fn until(&self, what: &str, seen: impl Fn(&Directory) -> bool) {
        tokio::time::timeout(Duration::from_secs(10), async {
            while !seen(&self.live.load()) {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("never seen: {what}"));
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}

async fn account(registry: &Registry) -> (AccountId, DeviceId) {
    let (a, d) = (AccountId::random().unwrap(), DeviceId::random().unwrap());
    registry.create_account(&a, &[(d, [7; 32])]).await.unwrap();
    (a, d)
}

#[tokio::test]
async fn a_change_elsewhere_arrives_by_notice() {
    let (Some((api, delivery)), Some(valkey)) = (registries().await, valkey()) else {
        return;
    };
    let (old, kept) = account(&api).await;
    let f = Follower::start(&delivery, NEVER).await;
    let conn = ValkeyConn::connect(valkey.clone()).await.unwrap();
    tokio::spawn(notices::announce(
        Arc::clone(&api),
        conn,
        f.stop.subscribe(),
    ));
    tokio::spawn(notices::listen(
        valkey.clone(),
        Arc::clone(&f.live),
        f.stop.subscribe(),
    ));
    // The first change may race the subscription; subscribing looks again, so it is not lost.
    let (_, new) = account(&api).await;
    f.until("a new device", |d| d.contains(&new)).await;
    api.set_requests_off(&old, true).await.unwrap();
    f.until("a new setting", |d| d.access(&old).requests_off)
        .await;
    assert!(f.live.load().contains(&kept));

    // Valkey drops every subscription: listening resumes, and what changed meanwhile is found.
    let mut admin = valkey.get_multiplexed_async_connection().await.unwrap();
    let _: i64 = redis::cmd("CLIENT")
        .arg(&["KILL", "TYPE", "pubsub"])
        .query_async(&mut admin)
        .await
        .unwrap();
    let (_, later) = account(&api).await;
    f.until("a device made while the subscription was down", |d| {
        d.contains(&later)
    })
    .await;
}

#[tokio::test]
async fn a_process_follows_its_own_changes_without_valkey() {
    let Some((api, _)) = registries().await else {
        return;
    };
    let f = Follower::start(&api, NEVER).await;
    let (_, d) = account(&api).await;
    f.until("its own change", |dir| dir.contains(&d)).await;
}

#[tokio::test]
async fn without_notices_the_poll_finds_every_change() {
    let Some((api, delivery)) = registries().await else {
        return;
    };
    let f = Follower::start(&delivery, Duration::from_millis(50)).await;
    let (a, d) = account(&api).await;
    f.until("a new device", |dir| dir.contains(&d)).await;
    let job = songbird_jobs::Job {
        id: songbird_types::JobId::random().unwrap(),
        work: songbird_jobs::Work::DeleteAccount { account: a },
        attempt: 0,
    };
    assert!(api.begin_account_deletion(&a, &job).await.unwrap());
    f.until("the device's end", |dir| !dir.contains(&d)).await;
}

#[tokio::test]
async fn a_change_the_log_does_not_name_and_a_restore_load_everything() {
    let Some((api, delivery)) = registries().await else {
        return;
    };
    let (a, d) = account(&api).await;
    let f = Follower::start(&delivery, Duration::from_millis(50)).await;
    let exec = async |sql: &str| {
        let vars = vec![(
            "a".to_owned(),
            songbird_surreal::Value::Bytes(a.as_bytes().to_vec().into()),
        )];
        api.db().exec(sql, vars).await.unwrap();
    };
    // Written by something that raises the version without logging.
    exec("UPDATE account:[$a] SET requests_off = true; UPDATE directory:v SET version += 1;").await;
    f.until("an unlogged change", |dir| dir.access(&a).requests_off)
        .await;
    // A restore: other contents under the very version the follower already has.
    exec("UPDATE account:[$a] SET requests_off = false;").await;
    let restored = api.bump_store_generation().await.unwrap();
    f.until("the restored contents", |dir| !dir.access(&a).requests_off)
        .await;
    assert_eq!(f.generation.load(Ordering::Acquire), restored);
    assert!(f.live.load().contains(&d));
}
