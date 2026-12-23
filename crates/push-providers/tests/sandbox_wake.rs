//! Explicit opt-in only. Use a disposable simulator token and the development
//! key for the same topic. Provider acceptance alone does not establish receipt.
#![cfg(unix)]
#![forbid(unsafe_code)]

use songbird_push_providers::apns::{Apns, ApnsConfig, SANDBOX};
use songbird_push_providers::{Outcome, Provider, Target};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use zeroize::Zeroizing;

fn private_input(path: &Path, limit: u64) -> Result<Zeroizing<Vec<u8>>, &'static str> {
    let bad = "expected a private, bounded regular file";
    let before = path.symlink_metadata().map_err(|_| bad)?;
    if !before.is_file() || before.mode() & 0o077 != 0 || before.nlink() != 1 {
        return Err(bad);
    }
    let file = std::fs::File::open(path).map_err(|_| bad)?;
    let opened = file.metadata().map_err(|_| bad)?;
    if before.ino() != opened.ino() || before.dev() != opened.dev() || opened.len() > limit {
        return Err(bad);
    }
    let mut value = Zeroizing::new(Vec::new());
    let size = file
        .take(limit + 1)
        .read_to_end(&mut value)
        .map_err(|_| bad)?;
    if size == 0 || u64::try_from(size).map_err(|_| bad)? > limit {
        return Err(bad);
    }
    Ok(value)
}

#[tokio::test]
#[ignore = "one real APNs sandbox alert, only for an authorized disposable simulator"]
async fn simulator_wake() -> Result<(), &'static str> {
    let read = |name| std::env::var(name).map_err(|_| "missing sandbox configuration");
    if read("SONGBIRD_APNS_LAB")? != "disposable-simulator" {
        return Err("sandbox opt-in required");
    }
    let mut cfg = ApnsConfig::new(
        &read("SONGBIRD_APNS_TEAM_ID")?,
        &read("SONGBIRD_APNS_KEY_ID")?,
        "chat.songbird.app",
    );
    cfg.base_url = SANDBOX.to_owned();
    let raw = private_input(Path::new(&read("SONGBIRD_APNS_SIM_TOKEN_FILE")?), 200)?;
    let token = hex::decode(&*raw).map_err(|_| "expected a hex simulator token")?;
    let pem = private_input(Path::new(&read("SONGBIRD_APNS_KEY")?), 4096)?;
    let provider = Apns::new(cfg, &pem).map_err(|_| "invalid sandbox configuration")?;
    match provider.send(&Target::Apns { token, voip: false }).await {
        Outcome::Delivered => Ok(()),
        Outcome::Unregistered => Err("sandbox registration no longer valid"),
        Outcome::Retry { .. } => Err("sandbox temporarily unavailable"),
        Outcome::Failed => Err("sandbox rejected the request"),
    }
}
