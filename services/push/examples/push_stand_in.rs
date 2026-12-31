//! The push service with a stand-in for Apple, for the app core's end-to-end tests
//! (`group_notifications.rs` and `closed_phone.rs` in `crates/songbird-ffi/tests`), which are a workspace of their own and
//! start it as they start the other servers. The consumer, the keys and the queue are the real
//! ones; only the provider at the end isn't. Prints `ready`, then one line for each push the
//! stand-in got: the device token it went to, and whether it was the constant wake-up or the
//! empty push that rings a phone.
//!
//! Everything comes from the environment: `SB_STAND_IN_VALKEY` (a `redis://` URL),
//! `SB_STAND_IN_JOBS`, `SB_STAND_IN_PUSH_KEY` and `SB_STAND_IN_INDEX` (32 bytes in hex), and
//! SurrealDB as `SB_STAND_IN_SURREAL`, `_USER`, `_PASS` and `_DATABASE`.
#![allow(clippy::print_stdout, reason = "the tests read it")]

use std::io::Write as _;
use std::sync::Arc;
use std::time::Duration;

use songbird_accounts::{Db, PushStore};
use songbird_jobs::{ConsumeConfig, Queue, QueueConfig, Stream};
use songbird_push::{Handler, Providers, PushMetrics};
use songbird_push_providers::apns::{Apns, ApnsConfig, VOIP_BODY};
use songbird_push_providers::test_support::{MockServer, TestCa, p256_pkcs8};

type Failure = Box<dyn std::error::Error>;

/// All a push may say, whatever it is for.
const CONSTANT: &[u8] =
    br#"{"aps":{"alert":{"body":"New message","title":"Songbird"},"mutable-content":1}}"#;

fn var(name: &str) -> Result<String, Failure> {
    std::env::var(format!("SB_STAND_IN_{name}"))
        .map_err(|_| format!("SB_STAND_IN_{name} is missing").into())
}

fn key(name: &str) -> Result<[u8; 32], Failure> {
    let bytes = hex::decode(var(name)?.trim())?;
    <[u8; 32]>::try_from(bytes).map_err(|_| "a key that isn't 32 bytes".into())
}

fn say(line: &str) -> Result<(), Failure> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{line}")?;
    out.flush()?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Failure> {
    let db = Db::connect(songbird_surreal::Config {
        addr: var("SURREAL")?,
        host: "localhost".into(),
        tls: None,
        user: var("USER")?,
        pass: var("PASS")?,
        namespace: "songbird".into(),
        database: var("DATABASE")?,
        timeout: Duration::from_secs(30),
        max_message_bytes: 16 << 20,
    })
    .await?;
    let ca = TestCa::new();
    let apple = MockServer::apns(&ca).await;
    let mut apns = ApnsConfig::new("TEAM123456", "KEYID12345", "chat.songbird.app");
    apns.base_url = apple.url();
    apns.http = ca.http_config();
    let handler = Handler::new(
        Arc::new(PushStore::connect(db).await?),
        &key("INDEX")?,
        &key("PUSH_KEY")?,
        Providers {
            apns: Some(Apns::with_pkcs8_der(apns, &p256_pkcs8())?),
            fcm: None,
            webpush: None,
        },
        Duration::from_secs(1),
        PushMetrics::default(),
    )?;
    let client = redis::Client::open(var("VALKEY")?)?;
    let queue = Queue::connect(client, &key("JOBS")?, QueueConfig::new("stand-in".into())).await?;
    queue.ensure_groups(&[Stream::Push, Stream::Ring]).await?;
    let _running = songbird_push::spawn(
        Arc::new(queue),
        Arc::new(handler),
        ConsumeConfig::default(),
        ConsumeConfig::default(),
    );
    say("ready")?;
    let mut said = 0;
    loop {
        let all = apple.requests();
        for r in all.iter().skip(said) {
            let token = r.path.rsplit('/').next().unwrap_or_default();
            let what = if r.body == CONSTANT || r.body == VOIP_BODY.as_bytes() {
                "constant"
            } else {
                "other"
            };
            say(&format!("{token} {what}"))?;
        }
        said = all.len();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
