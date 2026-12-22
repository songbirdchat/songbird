//! Today's app icons cross to the native apps byte for byte: the main icon and its Night, Paper and Lavender alternates.
#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers fail the test loudly"
)]

use std::fs;
use std::path::Path;

use songbird_gen_tokens::repo_root;

fn same(root: &Path, from: &str, to: &str) {
    let a = fs::read(root.join(from)).unwrap_or_else(|e| panic!("{from}: {e}"));
    let b = fs::read(root.join(to)).unwrap_or_else(|e| panic!("{to}: {e}"));
    assert!(a == b, "{to} differs from {from}");
}

#[test]
fn ios_has_all_icons_unchanged() {
    let root = repo_root();
    for (set, icon) in [
        ("AppIcon", "songbird"),
        ("Night", "night"),
        ("Paper", "paper"),
        ("Lavender", "lavender"),
        ("Aurora", "aurora"),
        ("Ember", "ember"),
        ("Glacier", "glacier"),
        ("Bloom", "bloom"),
        ("Lagoon", "lagoon"),
        ("Iris", "iris"),
        ("Honey", "honey"),
        ("Mint", "mint"),
        ("Sky", "sky"),
        ("Blush", "blush"),
        ("Graphite", "graphite"),
    ] {
        same(
            &root,
            &format!("design/icon/{icon}-1024.png"),
            &format!("apps/ios-native/Songbird/Assets.xcassets/{set}.appiconset/{icon}-1024.png"),
        );
    }
}

#[test]
fn android_has_all_adaptive_icons_unchanged() {
    let root = repo_root();
    let mut files = vec!["values/icon_colors.xml".to_owned()];
    for icon in [
        "songbird", "night", "paper", "lavender", "aurora", "ember", "glacier", "bloom", "lagoon",
        "iris", "honey", "mint", "sky", "blush", "graphite",
    ] {
        if !matches!(icon, "songbird" | "night" | "paper" | "lavender") {
            files.push(format!("drawable/icon_ground_{icon}.xml"));
        }
        files.push(format!("drawable/icon_feather_{icon}.xml"));
        files.push(format!("mipmap-anydpi-v26/icon_{icon}.xml"));
    }
    for file in files {
        same(
            &root,
            &format!("design/icon/android/{file}"),
            &format!("apps/android-native/app/src/main/res/{file}"),
        );
    }
}

#[test]
fn desktop_has_every_icon_unchanged() {
    let root = repo_root();
    let entries = fs::read_dir(root.join("design/icon")).expect("design/icon");
    let mut count = 0;
    for entry in entries {
        let entry = entry.expect("an icon");
        // `android/` holds Android's adaptive icons, checked above.
        if entry.file_type().expect("an icon's type").is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        same(
            &root,
            &format!("design/icon/{name}"),
            &format!("apps/desktop/assets/icon/{name}"),
        );
        count += 1;
    }
    assert!(count >= 14, "design/icon has {count} files");
}
