//! Crash reports, opt-in and scrubbed on the device (D-0170, SET-2, SET-9, BE-21). Carried
//! over from the NSH app's `backend/crash.rs`, so every app reports the same way.
//!
//! When the core panics, a hook writes one report to this device: the app's version and
//! platform, the panic's message and place, and the names of Songbird's own functions on the
//! stack, each **scrubbed** first ([`crate::applog::scrub`]: IDs, numbers, quoted text,
//! addresses, usernames, URLs and paths become markers, so no message, name or key can ride
//! along). A crash the platform saw (the app's own code, outside the core: iOS's `MetricKit`)
//! is kept the same way, from what the app hands over, scrubbed again here.
//!
//! Once the session is open, if the person turned crash reports on, the waiting report goes to
//! support as an **unsigned** ticket of kind `crash`, sealed to the support team's key (the
//! server stores ciphertext and never learns the account or device); either way the file is
//! deleted. Nothing is sent while the setting is off.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};
use songbird_keys::provisioning::{Domain, ProvisioningKey, seal_with};

use crate::applog::scrub;
use crate::core::{Core, CoreError, Session, Shared};
use crate::wire;

const FILE: &str = "songbird-crash.json";
/// The most of each field kept.
const MAX_FIELD: usize = 2048;
/// Stack frames kept.
const MAX_FRAMES: usize = 40;
/// How long after the session opens the waiting report is looked at: the synced settings
/// (where "Crash reports" is kept) have arrived by then.
const FIRST_LOOK: Duration = Duration::from_secs(20);

/// Where the report goes, found once at start: a panic on any thread can write it.
static PATH: OnceLock<PathBuf> = OnceLock::new();

/// Cuts `text` to [`MAX_FIELD`] bytes, on a character boundary.
fn cut(mut text: String) -> String {
    if text.len() > MAX_FIELD {
        let mut end = MAX_FIELD;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

/// Songbird's own functions on the stack, by name only (no addresses, no arguments).
fn frames(bt: &str) -> Vec<String> {
    bt.lines()
        .map(str::trim)
        .filter_map(|l| {
            let name = l.split_once(": ").map_or(l, |(n, rest)| {
                if n.chars().all(|c| c.is_ascii_digit()) {
                    rest
                } else {
                    l
                }
            });
            let name = name.split(" at ").next().unwrap_or(name).trim();
            let ours = name.starts_with("songbird") || name.starts_with("<songbird");
            ours.then(|| {
                // `…::h0123abcd` hashes go.
                let n = name.rsplit_once("::h").map_or(name, |(a, b)| {
                    if b.len() == 16 && b.chars().all(|c| c.is_ascii_hexdigit()) {
                        a
                    } else {
                        name
                    }
                });
                cut(scrub(n))
            })
        })
        .take(MAX_FRAMES)
        .collect()
}

/// What every report says about where it came from: the version, the platform and the day
/// (not the time).
fn header() -> Value {
    json!({
        "app": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "day": wire::now_ms() / 86_400_000,
    })
}

/// The report for a panic: what a crash report holds, already scrubbed.
#[must_use]
pub(crate) fn report(message: &str, place: Option<(&str, u32)>, backtrace: &str) -> Value {
    let mut r = header();
    if let Some(o) = r.as_object_mut() {
        o.insert("panic".into(), Value::String(cut(scrub(message))));
        o.insert(
            "at".into(),
            place.map_or(Value::Null, |(f, l)| {
                Value::String(scrub(&format!("{f}:{l}")))
            }),
        );
        o.insert("frames".into(), json!(frames(backtrace)));
    }
    r
}

/// Installs the panic hook, once per process, writing into `data_dir`. The previous hook
/// still runs after.
pub(crate) fn install(data_dir: &Path) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let _ = PATH.set(data_dir.join(FILE));
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let message = info
                .payload()
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_default();
            let place = info.location().map(|l| (l.file(), l.line()));
            let bt = std::backtrace::Backtrace::force_capture().to_string();
            if let Some(p) = PATH.get() {
                let _ = std::fs::write(p, report(&message, place, &bt).to_string());
            }
            previous(info);
        }));
    });
}

/// Looks at the waiting report once the session has settled.
pub(crate) fn schedule(shared: &Arc<Shared>) {
    let Some(session) = shared.current_session() else {
        return;
    };
    let session = Arc::downgrade(&session);
    let views = Arc::clone(&shared.views);
    shared.handle.spawn(async move {
        tokio::time::sleep(FIRST_LOOK).await;
        let Some(s) = session.upgrade() else { return };
        let on = views.settings.get().crash_reports;
        flush(&s, on).await;
    });
}

/// Sends the waiting report if crash reports are `on`, and deletes it either way.
async fn flush(s: &Session, on: bool) {
    let Some(p) = PATH.get() else { return };
    let Ok(text) = std::fs::read_to_string(p) else {
        return;
    };
    let _ = std::fs::remove_file(p);
    if !on {
        return;
    }
    if let Err(e) = send(s, &text).await {
        log::info!("the crash report wasn't sent: {e}");
    }
}

/// One report to support: unsigned, sealed to the support key.
async fn send(s: &Session, text: &str) -> Result<(), CoreError> {
    let key = crate::plans::support_key(s).await?;
    // Nobody reads replies to a crash report; the key is only what a ticket must carry.
    let reply = ProvisioningKey::from_private(&wire::random::<32>())
        .map_err(|_| CoreError::Invalid("couldn't make a key"))?;
    let sealed = seal_with(Domain::Support, &key, text.as_bytes())
        .map_err(|_| CoreError::Invalid("the server's support key isn't usable"))?;
    let body = json!({
        "kind": "crash",
        "reply_key": wire::hex(&reply.public()),
        "sealed": wire::hex(&sealed),
    })
    .to_string()
    .into_bytes();
    // Unsigned: a crash report names no account and no device.
    let r = s
        .net
        .api()
        .unsigned(
            "POST",
            "/v1/support/tickets",
            Some(("application/json", body)),
            crate::net::api_deadline(0),
        )
        .await
        .map_err(|_| CoreError::Messenger(songbird_app_core::Error::Network))?;
    crate::answers::ok_json(&r).map(drop)
}

impl Core {
    /// Keeps a crash the platform saw in the app's own code (on iOS, a `MetricKit` diagnostic
    /// the app reduced to its kind, signal and the names of the binaries on the stack). It is
    /// scrubbed here again, kept like a panic's report (one at a time: a waiting report is
    /// not replaced), and sent now if crash reports are on.
    pub fn record_platform_crash(&self, text: &str) {
        let Some(p) = PATH.get() else { return };
        if p.exists() {
            return;
        }
        let mut r = header();
        if let Some(o) = r.as_object_mut() {
            o.insert("platform".into(), Value::String(cut(scrub(text))));
        }
        if std::fs::write(p, r.to_string()).is_err() {
            return;
        }
        let shared = self.shared();
        let Some(s) = shared.current_session() else {
            return; // the next session sends it
        };
        let on = shared.views.settings.get().crash_reports;
        shared.handle.spawn(async move { flush(&s, on).await });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_carry_no_ids_names_text_or_paths() {
        let msg = r#"called `Result::unwrap()` on an `Err` value: chat 3f2a9c0d11e24b5f for @maria.k said "meet at 8" at /Users/radu/x.txt https://songbird.chat/u#abc 1234567 ana@example.org dGhpcyBpcyBhIGtleTEyMzQ1Ng"#;
        let s = scrub(msg);
        for leak in [
            "3f2a9c0d",
            "maria",
            "meet at 8",
            "radu",
            "songbird.chat",
            "1234567",
            "ana@",
            "dGhpcyBp",
            "Err value",
        ] {
            assert!(!s.contains(leak), "{leak} in {s}");
        }
        let r = report(
            msg,
            Some(("/Users/radu/songbird/crates/session/src/chats.rs", 812)),
            "  12: songbird_app_core::messenger::Messenger::receive::h0123456789abcdef\n             at /Users/radu/songbird/crates/app-core/src/messenger.rs:900:5\n  13: std::rt::lang_start\n  14: songbird_session::chats::receive::{{closure}}",
        );
        assert_eq!(r["at"], "chats.rs:812");
        assert_eq!(
            r["frames"],
            json!([
                "songbird_app_core::messenger::Messenger::receive",
                "songbird_session::chats::receive::{{closure}}"
            ])
        );
        assert!(!r.to_string().contains("radu"));
    }
}
