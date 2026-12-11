//! What the backup pages share: the destinations' words and glyphs, how often, sizes, the
//! progress bar and the recovery key's rules (NSH's `features/backups/mod.rs` and
//! `store/ext_onboarding.rs`).

use gpui_kit::{Div, ElementId, Role, SharedString, Stateful, div, prelude::*, px};
use songbird_session::{BackupDestination, BackupFrequency};

use crate::design::{Icon, Look, c};

/// The destinations a computer offers, in the order shown. iCloud Drive only on a Mac.
pub fn destinations() -> Vec<BackupDestination> {
    use BackupDestination::*;
    let mut all = vec![Server, Folder];
    if cfg!(target_os = "macos") {
        all.push(ICloudDrive);
    }
    all.extend([GoogleDrive, OneDrive, Dropbox, Nextcloud, S3]);
    all
}

/// Where a second copy can go: nowhere that needs a sign-in of its own.
pub const SECOND: [BackupDestination; 2] = [BackupDestination::Server, BackupDestination::Folder];

pub fn label(d: BackupDestination) -> &'static str {
    use BackupDestination::*;
    match d {
        Server => "Songbird servers",
        Folder => "Encrypted file",
        ICloudDrive => "iCloud Drive",
        GoogleDrive => "Google Drive",
        OneDrive => "OneDrive",
        Dropbox => "Dropbox",
        Nextcloud => "Nextcloud (WebDAV)",
        S3 => "S3 bucket",
    }
}

/// A distinct generic glyph for each, never a provider's logo.
pub fn glyph(d: BackupDestination) -> Icon {
    use BackupDestination::*;
    match d {
        Server => Icon::Feather,
        Folder => Icon::File,
        ICloudDrive => Icon::Cloud,
        GoogleDrive => Icon::HardDrive,
        OneDrive => Icon::Inbox,
        Dropbox => Icon::Archive,
        Nextcloud => Icon::Server,
        S3 => Icon::Database,
    }
}

/// The line under a destination: what it is, or the core's reason it can't take backups yet
/// (GAP-7).
pub fn note(d: BackupDestination) -> &'static str {
    use BackupDestination::*;
    if let Some(reason) = d.unavailable_reason() {
        return reason;
    }
    match d {
        Server => "Kept by Songbird, which can't open it.",
        Folder => "A file you keep yourself, on a drive or a computer.",
        ICloudDrive => "Your iCloud Drive.",
        GoogleDrive => "Your Google Drive.",
        OneDrive => "Your OneDrive.",
        Dropbox => "Your Dropbox.",
        Nextcloud => "Your own server, over WebDAV.",
        S3 => "Any S3-compatible bucket.",
    }
}

pub const FREQUENCIES: [BackupFrequency; 3] = [
    BackupFrequency::Daily,
    BackupFrequency::Weekly,
    BackupFrequency::Monthly,
];

pub fn frequency(f: BackupFrequency) -> &'static str {
    match f {
        BackupFrequency::Daily => "Daily",
        BackupFrequency::Weekly => "Weekly",
        BackupFrequency::Monthly => "Monthly",
    }
}

/// A size in words: "820 KB", "1.5 MB".
pub fn size_words(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} bytes");
    }
    #[allow(clippy::cast_precision_loss)]
    let mut value = bytes as f64 / 1000.;
    let mut unit = 0;
    while value >= 1000. && unit + 1 < UNITS.len() {
        value /= 1000.;
        unit += 1;
    }
    if value < 10. {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

/// A count with thousands marked: "12,480".
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}

/// A bar filling as work is done; `fraction` from 0 to 1. A screen reader hears `label` and
/// the percentage.
pub fn progress_bar(
    id: impl Into<ElementId>,
    label: &str,
    fraction: f32,
    l: Look,
) -> Stateful<Div> {
    let fraction = fraction.clamp(0., 1.);
    let percent = (fraction * 100.).round();
    div()
        .id(id)
        .role(Role::ProgressIndicator)
        .aria_label(SharedString::from(label.to_owned()))
        .aria_numeric_value(f64::from(percent))
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(100.)
        .w_full()
        .h(px(6.))
        .rounded_full()
        .bg(c(l.p.muted))
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui_kit::relative(fraction))
                .rounded_full()
                .bg(c(l.p.primary)),
        )
}

/// The system's fixed-width face, for a recovery key.
pub const fn mono() -> &'static str {
    if cfg!(target_os = "macos") {
        "Menlo"
    } else if cfg!(target_os = "windows") {
        "Consolas"
    } else {
        "DejaVu Sans Mono"
    }
}

/// A recovery key's characters, without separators, upper case.
pub fn key_symbols(key: &str) -> String {
    key.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|ch| ch.to_ascii_uppercase())
        .collect()
}

/// Whether `typed` is the last group of four of `key`.
pub fn tail_matches(key: &str, typed: &str) -> bool {
    let key = key_symbols(key);
    let typed = key_symbols(typed);
    typed.len() == 4 && key.ends_with(&typed)
}

/// The key as typed, in dashed groups of four, at most 64 characters.
pub fn format_key(typed: &str) -> String {
    let symbols: Vec<char> = key_symbols(typed).chars().take(64).collect();
    symbols
        .chunks(4)
        .map(|group| group.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-")
}

/// The key's groups of four.
pub fn key_groups(key: &str) -> Vec<String> {
    let symbols: Vec<char> = key_symbols(key).chars().collect();
    symbols
        .chunks(4)
        .map(|group| group.iter().collect())
        .collect()
}

/// How long a copied recovery key stays on the clipboard.
const KEY_ON_CLIPBOARD: std::time::Duration = std::time::Duration::from_secs(60);

/// Puts the recovery key on the clipboard, says so, and takes it off again after a minute if
/// it is still there: GPUI can't mark a copy as concealed for clipboard managers, so it is kept
/// short instead (PHX-M6).
pub fn copy_key(key: &str, cx: &mut gpui_kit::App) {
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(key.to_owned()));
    crate::design::toast::show(
        "Recovery key copied. It leaves the clipboard in a minute.",
        cx,
    );
    let copied = zeroize::Zeroizing::new(key.to_owned());
    cx.spawn(async move |cx| {
        cx.background_executor().timer(KEY_ON_CLIPBOARD).await;
        cx.update(|cx| {
            let still = cx
                .read_from_clipboard()
                .and_then(|item| item.text())
                .map(zeroize::Zeroizing::new)
                .is_some_and(|text| *text == *copied);
            if still {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(String::new()));
            }
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{format_key, size_words, tail_matches, thousands};

    #[test]
    fn sizes_and_counts_read_plainly() {
        assert_eq!(size_words(512), "512 bytes");
        assert_eq!(size_words(820_000), "820 KB");
        assert_eq!(size_words(12_400_000), "12 MB");
        assert_eq!(size_words(1_500_000), "1.5 MB");
        assert_eq!(thousands(12_480), "12,480");
        assert_eq!(thousands(999), "999");
    }

    #[test]
    fn a_key_is_typed_in_groups_and_its_tail_checked() {
        assert_eq!(format_key("abcd efgh-ij"), "ABCD-EFGH-IJ");
        assert!(tail_matches("AAAA-BBBB-C7Q2", "c7q2"));
        assert!(!tail_matches("AAAA-BBBB-C7Q2", "C7Q"));
    }
}
