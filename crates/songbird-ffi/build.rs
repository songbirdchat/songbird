// Keep WebRTC's Objective-C categories in test executables and the dynamic library.
// The iOS app passes the same flag when it links the static library.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        println!("cargo:rustc-link-arg=-ObjC");
    }
}
