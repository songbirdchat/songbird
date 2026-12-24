//! Cargo only reads nested configuration when launched inside that directory.
//! Keep Apple link flags on the final targets even with --manifest-path.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        // WebRTC's Objective-C categories live in a static archive.
        println!("cargo:rustc-link-arg=-ObjC");
        // The device crate's Swift passkeys use the system runtime via @rpath.
        println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    }
}
