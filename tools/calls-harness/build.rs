//! Keeps WebRTC's Objective-C categories, as the apps do: without them the program stops on a Mac
//! as it asks for the video codecs.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        println!("cargo:rustc-link-arg=-ObjC");
    }
}
