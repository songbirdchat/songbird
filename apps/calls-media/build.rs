//! Refuses to build without a verified libwebrtc: `webrtc-sys` would otherwise download
//! one unchecked. `scripts/fetch-libwebrtc.sh <platform>` checks the pinned SHA-256 and prints
//! the `LK_CUSTOM_WEBRTC` to export.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // This package's own test binaries also reach the Objective-C codec factories.
    // The FFI and desktop executables set their own final-link flags.
    if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        println!("cargo:rustc-link-arg=-ObjC");
    }

    println!("cargo:rerun-if-env-changed=LK_CUSTOM_WEBRTC");
    if std::env::var_os("LK_CUSTOM_WEBRTC").is_none() {
        println!(
            "cargo:warning=LK_CUSTOM_WEBRTC is not set: run `eval \"$(scripts/fetch-libwebrtc.sh <platform>)\"` first"
        );
        std::process::exit(1);
    }
}
