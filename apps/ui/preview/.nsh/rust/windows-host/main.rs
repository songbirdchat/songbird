//! The Windows development host with `nsh/base` and the app's Rust components.

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "windows")]
    nsh_platform_windows::set_ui_sets(vec![nsh_base::registry(), set_app_nsh_app_songbird()]);
    #[cfg(target_os = "windows")]
    nsh_platform_windows::set_components(app_components);
    #[cfg(target_os = "windows")]
    nsh_platform_windows::set_root(app_root);
    nsh_windows_host::main()
}

/// The UI set of the crate nsh-app-songbird: the entry `#[native_module("…")]` makes in it.
#[cfg(target_os = "windows")]
fn set_app_nsh_app_songbird() -> nsh_core::element::Registry {
    #[allow(unused_imports)]
    use app_nsh_app_songbird::*;
    __nsh_native_module() // the crate nsh-app-songbird (nsh.json "rust")
}

// Without the entry: nsh's stand-in, which fails the build saying what to add.
#[cfg(target_os = "windows")]
#[allow(unused_imports)]
use nsh_core::element::__private::no_native_module as __nsh_native_module;

/// The app's native components on this platform: what `#[native_components(windows)]` registers in its crates.
#[cfg(target_os = "windows")]
fn app_components(__nsh_components: &nsh_platform_windows::Components) {
    {
        #[allow(unused_imports)]
        use app_nsh_app_songbird::*;
        __nsh_native_components_windows(__nsh_components); // the crate nsh-app-songbird (nsh.json "rust")
    }
}

// Without the entry: nsh's stand-in, which registers nothing.
#[cfg(target_os = "windows")]
#[allow(unused_imports)]
use nsh_core::element::__private::no_native_components as __nsh_native_components_windows;

/// The app's root (`nsh.json` `"root"`), with its theme, appearance and
/// status bar.
#[cfg(target_os = "windows")]
fn app_root() -> nsh_core::element::Root {
    nsh_core::element::Root::of::<app_nsh_app_songbird::features::gallery::ExtrasPreview>()
        .tokens(
            nsh_base::Theme::from_json(include_str!("/Users/radudiaconu/Desktop/Code/Rust/songbird/apps/ui/theme.json"))
                .expect("nsh.json: theme")
                .into_tokens(),
        )
        .app_id("chat.songbird.extras-preview")
}
