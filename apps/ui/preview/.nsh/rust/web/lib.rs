//! The app's web runtime: `nsh.wasm` with `nsh/base` and the app's
//! Rust components.

#[cfg(target_arch = "wasm32")]
nsh_platform_web::rust_app!(vec![nsh_base::registry(), set_app_nsh_app_songbird()], app_root());

/// The UI set of the crate nsh-app-songbird: the entry `#[native_module("…")]` makes in it.
#[cfg(target_arch = "wasm32")]
fn set_app_nsh_app_songbird() -> nsh_core::element::Registry {
    #[allow(unused_imports)]
    use app_nsh_app_songbird::*;
    __nsh_native_module() // the crate nsh-app-songbird (nsh.json "rust")
}

// Without the entry: nsh's stand-in, which fails the build saying what to add.
#[cfg(target_arch = "wasm32")]
#[allow(unused_imports)]
use nsh_core::element::__private::no_native_module as __nsh_native_module;

/// The app's root (`nsh.json` `"root"`), with its theme, appearance and
/// status bar.
#[cfg(target_arch = "wasm32")]
fn app_root() -> nsh_core::element::Root {
    nsh_core::element::Root::of::<app_nsh_app_songbird::features::gallery::ExtrasPreview>()
        .tokens(
            nsh_base::Theme::from_json(include_str!("/Users/radudiaconu/Desktop/Code/Rust/songbird/apps/ui/theme.json"))
                .expect("nsh.json: theme")
                .into_tokens(),
        )
        .app_id("chat.songbird.extras-preview")
}

// Off WebAssembly it is empty, as nsh-platform-web is.
#[cfg(not(target_arch = "wasm32"))]
use nsh_core as _;
#[cfg(not(target_arch = "wasm32"))]
use nsh_base as _;
