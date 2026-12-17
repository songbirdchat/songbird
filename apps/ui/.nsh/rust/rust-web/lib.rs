//! The Rust app's web runtime: its root, which `nsh.js` runs, with the
//! `nsh/base` and the app's components; no QuickJS. `nsh/base` is its
//! core part: the app makes its components by type, which links
//! only those it uses.

#[cfg(target_arch = "wasm32")]
nsh_platform_web::rust_app!(vec![nsh_base::registry_of([nsh_base::parts::core as nsh_base::parts::Part]), set_app_nsh_app_songbird(), set_app_nsh_extra()], app_root());

// Off WebAssembly it is empty, as nsh-platform-web is.
#[cfg(not(target_arch = "wasm32"))]
use nsh_core as _;
#[cfg(not(target_arch = "wasm32"))]
use nsh_base as _;

/// The UI set of the crate nsh-app-songbird: the entry `#[native_module("…")]` makes in it.
#[cfg(target_arch = "wasm32")]
fn set_app_nsh_app_songbird() -> nsh_core::element::Registry {
    #[allow(unused_imports)]
    use app_nsh_app_songbird::*;
    __nsh_native_module() // the crate nsh-app-songbird (nsh.json "rust")
}

/// The UI set of the crate nsh-extra: the entry `#[native_module("…")]` makes in it.
#[cfg(target_arch = "wasm32")]
fn set_app_nsh_extra() -> nsh_core::element::Registry {
    #[allow(unused_imports)]
    use app_nsh_extra::*;
    __nsh_native_module() // the crate nsh-extra (nsh.json "dependencies", from nsh)
}

// Without the entry: nsh's stand-in, which fails the build saying what to add.
#[cfg(target_arch = "wasm32")]
#[allow(unused_imports)]
use nsh_core::element::__private::no_native_module as __nsh_native_module;

/// The app's root (`nsh.json` `"root"`), with its theme, appearance and
/// status bar.
#[cfg(target_arch = "wasm32")]
fn app_root() -> nsh_core::element::Root {
    nsh_core::element::Root::of::<app_nsh_app_songbird::App>()
        .app_id("chat.songbird.app")
        .app_info_json("{\"id\":\"chat.songbird.app\",\"name\":\"Songbird\",\"version\":\"0.1.0\",\"build\":1,\"development\":false}")
}
