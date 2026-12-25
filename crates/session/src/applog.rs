//! In-memory support log bounded by [`MAX_LINES`] and a 24-hour retention window.
//!
//! Signal protocol diagnostics are excluded. Other records at info level or above are kept: its time, level, module and message.
//! Songbird logs no message content; anything else that could identify someone (email
//! addresses, phone numbers, @usernames, IP addresses, ids, tokens, URLs, paths, quoted text,
//! long numbers) is replaced by [`scrub`] on this device before storage or debug output, and only
//! that scrubbed form is ever attached, with their consent.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock, PoisonError};

/// Lines kept at most.
pub(crate) const MAX_LINES: usize = 2_000;
/// Longest message kept per line (longer ones are omitted).
const MAX_MESSAGE: usize = 300;
/// How long a line is kept.
const KEEP_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone)]
struct Line {
    at_ms: u64,
    level: log::Level,
    target: String,
    message: String,
}

fn lines() -> &'static Mutex<VecDeque<Line>> {
    static LINES: OnceLock<Mutex<VecDeque<Line>>> = OnceLock::new();
    LINES.get_or_init(|| Mutex::new(VecDeque::with_capacity(256)))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Keeps one record (also from other threads).
fn keep(at_ms: u64, level: log::Level, target: &str, message: &str) {
    // Cutting the input can leave the beginning of a quoted value or a token
    // unrecognisable to the scrubber. Do not retain partial oversized records.
    let clean = |s: &str| {
        if s.len() > MAX_MESSAGE {
            return String::from("[omitted]…");
        }
        let text = scrub(s);
        if text.len() > MAX_MESSAGE {
            return String::from("[omitted]…");
        }
        text.replace(['\r', '\n'], " ")
    };
    let message = clean(message);
    let target = clean(target);
    #[cfg(debug_assertions)]
    {
        #[allow(clippy::print_stderr, reason = "scrubbed debug output only")]
        {
            eprintln!("{level:<5} {target}: {message}");
        }
    }
    let mut l = lines().lock().unwrap_or_else(PoisonError::into_inner);
    while l
        .front()
        .is_some_and(|x| at_ms.saturating_sub(x.at_ms) > KEEP_MS)
        || l.len() >= MAX_LINES
    {
        l.pop_front();
    }
    l.push_back(Line {
        at_ms,
        level,
        target,
        message,
    });
}

/// The logger: the in-memory log of info and above. Debug builds also print each line for the
/// developer; release builds print nothing (a phone's console is readable by any Mac it is
/// plugged into).
struct AppLog;

impl log::Log for AppLog {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        // Upstream diagnostics can contain device addresses and key material.
        metadata.level() <= log::Level::Info
            && !metadata.target().starts_with("libsignal")
            && !metadata.target().starts_with("signal_crypto")
            && !metadata.target().starts_with("spqr")
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        keep(
            now_ms(),
            record.level(),
            record.target(),
            &record.args().to_string(),
        );
    }

    fn flush(&self) {}
}

/// Installs the logger once; it does nothing when the process already has one (a test
/// harness's, or the app's own).
pub fn install_app_log() {
    static LOGGER: AppLog = AppLog;
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

/// The log as the person previews it before anything is attached: one line per event, oldest
/// first, every line scrubbed on this device. Empty when nothing was logged yet.
#[must_use]
pub fn support_log() -> String {
    let now = now_ms();
    let l = lines().lock().unwrap_or_else(PoisonError::into_inner);
    l.iter()
        .filter(|x| now.saturating_sub(x.at_ms) <= KEEP_MS)
        .map(|x| {
            let secs = (x.at_ms / 1000) % 86_400;
            format!(
                "{:02}:{:02}:{:02} {:<5} {}: {}",
                secs / 3600,
                (secs / 60) % 60,
                secs % 60,
                x.level,
                x.target.rsplit("::").next().unwrap_or(&x.target),
                x.message
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Replaces anything that could identify someone or carry their content with a marker in
/// brackets: `[email]`, `[phone]`, `@[user]`, `[ip]`, `[id]`, `[token]`, `[url]`, `[path]`,
/// `[n]`, and quoted text with `"…"`.
#[must_use]
pub(crate) fn scrub(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let at = |i: usize| chars.get(i).copied();
    let digit_at = |i: usize| at(i).is_some_and(|c| c.is_ascii_digit());
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(c) = at(i) {
        // Quoted text: what someone wrote, a name, a value.
        if matches!(c, '"' | '\'' | '`')
            && let Some(n) = chars
                .get(i + 1..)
                .and_then(|rest| rest.iter().position(|x| *x == c))
        {
            out.push(c);
            out.push('…');
            out.push(c);
            i += n + 2;
            continue;
        }
        // A phone number spans several words: "+40 721 555 123".
        if c == '+' && digit_at(i + 1) {
            let mut j = i + 1;
            let mut digits = 0;
            while let Some(d) = at(j) {
                if d.is_ascii_digit() {
                    digits += 1;
                    j += 1;
                } else if matches!(d, ' ' | '-') && digit_at(j + 1) {
                    j += 1;
                } else {
                    break;
                }
            }
            if digits >= 6 {
                out.push_str("[phone]");
                i = j;
                continue;
            }
        }
        if is_word_char(c) {
            let start = i;
            while at(i).is_some_and(|x| is_word_char(x) || matches!(x, '%' | '=' | '?' | '&' | '#'))
            {
                i += 1;
            }
            // Recognise scoped, mapped and compressed addresses before
            // trimming punctuation, including the final colons of "2001:db8::".
            if chars.get(start..i).is_some_and(|word| word.contains(&':')) {
                let candidate: String = chars.get(start..i).unwrap_or_default().iter().collect();
                let address = candidate
                    .split('%')
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches('.');
                if address.parse::<std::net::Ipv6Addr>().is_ok() {
                    out.push_str("[ip]");
                    continue;
                }
            }
            // A sentence's full stop or a list's colon isn't part of the word.
            let mut end = i;
            while end > start + 1 && at(end - 1).is_some_and(|x| matches!(x, '.' | ':' | '-')) {
                end -= 1;
            }
            let word: String = chars.get(start..end).unwrap_or_default().iter().collect();
            out.push_str(&scrub_word(&word));
            out.extend(chars.get(end..i).unwrap_or_default());
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '@' | '/' | ':' | '.' | '_' | '-' | '\\' | '~' | '+')
}

fn scrub_word(w: &str) -> String {
    let lower = w.to_ascii_lowercase();
    if lower.contains("://") || lower.starts_with("www.") {
        return "[url]".into();
    }
    if let Some(at) = w.find('@') {
        return if at == 0 && w.len() > 1 {
            "@[user]".into()
        } else if at > 0 {
            "[email]".into()
        } else {
            w.into()
        };
    }
    if w.contains('/') || w.contains('\\') {
        // A path: only a Rust source file's name, which says where, not whose.
        let name = w.rsplit(['/', '\\']).next().unwrap_or_default();
        let (file, rest) = name.split_once(':').unwrap_or((name, ""));
        return if std::path::Path::new(file)
            .extension()
            .is_some_and(|e| e == "rs")
        {
            let line: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if line.is_empty() {
                file.to_owned()
            } else {
                format!("{file}:{line}")
            }
        } else {
            "[path]".into()
        };
    }
    // An IPv4 address (with or without a port), or an IPv6 one.
    let host = w
        .rsplit_once(':')
        .filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit()))
        .map_or(w, |(h, _)| h);
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit()))
    {
        return "[ip]".into();
    }
    if w.matches(':').count() >= 2 && w.chars().all(|c| c.is_ascii_hexdigit() || c == ':') {
        return "[ip]".into();
    }
    let hexish = w.chars().filter(char::is_ascii_hexdigit).count();
    if hexish >= 8
        && w.chars()
            .all(|c| c.is_ascii_hexdigit() || c == 'x' || c == '-')
    {
        return "[id]".into();
    }
    let digits = w.chars().filter(char::is_ascii_digit).count();
    if digits >= 5 {
        return "[n]".into();
    }
    // Long tokens of mixed letters and digits (keys, base64) are not words.
    if w.len() >= 20 && digits > 0 {
        return "[token]".into();
    }
    w.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_diagnostics_never_reach_support_logs() {
        use log::Log as _;
        let enabled = |target| {
            AppLog.enabled(
                &log::Metadata::builder()
                    .level(log::Level::Error)
                    .target(target)
                    .build(),
            )
        };
        assert!(!enabled("libsignal_protocol::session_management"));
        assert!(!enabled("signal_crypto"));
        assert!(!enabled("spqr::chain"));
        assert!(enabled("songbird::receive"));
    }

    #[test]
    fn nothing_identifying_survives() {
        let log = "net: connected to eu-1.songbird.chat from 81.196.44.12:443\n\
            devices: device 7f3a9c21e4b05d88 registered for radu@example.com\n\
            push: token 4b8e1f0a9c7d2e3f6a5b refreshed\n\
            chat: delivered 3 envelopes to @mihai (+40 721 555 123).\n\
            calls: joined room 9c1d2e7f as participant 52aa, said \"meet at 8\"\n\
            backup: wrote /Users/radu/x.txt via https://s3.example.org/b?k=1 key dGhpcyBpcyBhIGtleTEyMzQ1Ng 1234567 fe80::1ff:fe23:4567:890a";
        let s = scrub(log);
        for leak in [
            "81.196",
            "7f3a9c21",
            "radu@",
            "4b8e1f0a",
            "mihai",
            "721",
            "555 123",
            "9c1d2e7f",
            "meet at 8",
            "/Users",
            "s3.example",
            "dGhpcyBp",
            "1234567",
            "fe80",
        ] {
            assert!(!s.contains(leak), "{leak} in {s}");
        }
        for kept in [
            "[ip]",
            "[id]",
            "[email]",
            "@[user]",
            "([phone]).",
            "[path]",
            "[url]",
            "[token]",
            "[n]",
            "\"…\"",
            "delivered 3 envelopes",
        ] {
            assert!(s.contains(kept), "{kept} not in {s}");
        }
    }

    #[test]
    fn address_variants_are_scrubbed() {
        for address in ["::ffff:1.2.3.4", "fe80::a%en0", "1.2.3.4", "2001:db8::"] {
            assert_eq!(scrub(address), "[ip]");
        }
    }

    #[test]
    fn source_files_keep_their_name_only() {
        assert_eq!(
            scrub("at /Users/radu/songbird/crates/session/src/net.rs:812:5"),
            "at net.rs:812"
        );
    }

    #[test]
    fn lines_are_bounded_cut_and_scrubbed() {
        let now = now_ms();
        keep(
            now - KEEP_MS - 1,
            log::Level::Info,
            "songbird_session::old",
            "gone",
        );
        for i in 0..(MAX_LINES + 5) {
            keep(
                now,
                log::Level::Info,
                "songbird_session::net",
                &format!("line {i} from 10.0.0.1"),
            );
        }
        keep(
            now,
            log::Level::Warn,
            "songbird_session::net",
            &format!("quoted \"private canary {}\"", "x".repeat(MAX_MESSAGE + 50)),
        );
        let out = support_log();
        assert!(!out.contains("private canary"));
        let lines = lines().lock().unwrap_or_else(PoisonError::into_inner);
        assert!(lines.iter().all(|l| !l.message.contains("10.0.0.1")));
        let rows: Vec<&str> = out.lines().collect();
        assert_eq!(rows.len(), MAX_LINES);
        assert!(!out.contains("gone") && !out.contains("10.0.0.1"));
        assert!(rows[0].contains("net: line") && rows[0].contains("[ip]"));
        assert!(
            rows.last()
                .is_some_and(|r| r.contains("WARN") && r.ends_with('…'))
        );
    }
}
