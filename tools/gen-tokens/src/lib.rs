//! The design-token generator (D-0190, `PHX-plan.md` "The design system, once").
//!
//! The tokens live in `design/theme.json` and a few of the NSH app's Rust files, copied byte for
//! byte into `design/source` when the NSH app was removed (D-0306); they stay the one source and
//! are never edited (the owner's condition: the same colour scheme). This
//! crate reads them ([`source`]) and writes them for the three native UIs ([`emit`]):
//!
//! - Rust for the GPUI desktop: `crates/design-tokens/src/generated.rs`;
//! - Swift for iOS: `apps/ios-native/Songbird/Design/Tokens.swift`;
//! - Kotlin for Android: `apps/android-native/app/src/main/java/chat/songbird/design/Tokens.kt`.
//!
//! `tests/drift.rs` fails when any generated value differs from the source.

pub mod emit;
pub mod source;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Where each generated file lives, under the repository root.
pub const RUST_OUT: &str = "crates/design-tokens/src/generated.rs";
pub const SWIFT_OUT: &str = "apps/ios-native/Songbird/Design/Tokens.swift";
pub const KOTLIN_OUT: &str = "apps/android-native/app/src/main/java/chat/songbird/design/Tokens.kt";

/// The repository root: two levels above this crate.
#[must_use]
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The SHA-256 of `theme.json`, as lower-case hex, written into every file's header.
pub fn theme_sha256(root: &Path) -> Result<String> {
    let bytes = std::fs::read(root.join(source::THEME_JSON)).context("reading theme.json")?;
    Ok(hex::encode(aws_lc_rs::digest::digest(
        &aws_lc_rs::digest::SHA256,
        &bytes,
    )))
}

/// `theme.json`'s SHA-256 at `beb237e`, pinned in `PHX-features.md` CO-1. The file must not
/// change (the owner's condition); a change fails the drift test and needs the owner.
pub const THEME_SHA256: &str = "cd1520543797b8015584da7711b0ab556ac215b32f5d354b2a33e7cd40387d63";

/// The three files' paths and contents, generated from the sources under `root`.
pub fn generate(root: &Path) -> Result<[(&'static str, String); 3]> {
    let s = source::Source::read(root)?;
    let sha = &theme_sha256(root)?;
    Ok([
        (RUST_OUT, emit::rust(&s, sha)),
        (SWIFT_OUT, emit::swift(&s, sha)),
        (KOTLIN_OUT, emit::kotlin(&s, sha)),
    ])
}
