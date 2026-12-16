//! The app's headless runner (`nsh test`): its test files and the apps
//! they open, with `nsh/base` and the app's Rust components.

fn main() -> std::process::ExitCode {
    nsh_testing::runner(vec![nsh_base::registry(), set_app_nsh_app_songbird()], Some(app_root))
}

/// The UI set of the crate nsh-app-songbird: the entry `#[native_module("…")]` makes in it.
fn set_app_nsh_app_songbird() -> nsh_core::element::Registry {
    #[allow(unused_imports)]
    use app_nsh_app_songbird::*;
    __nsh_native_module() // the crate nsh-app-songbird (nsh.json "rust")
}

// Without the entry: nsh's stand-in, which fails the build saying what to add.
#[allow(unused_imports)]
use nsh_core::element::__private::no_native_module as __nsh_native_module;

/// The app's root (`nsh.json` `"root"`), with its theme, appearance and
/// status bar.
fn app_root() -> nsh_core::element::Root {
    nsh_core::element::Root::of::<app_nsh_app_songbird::features::gallery::ExtrasPreview>()
        .tokens(
            nsh_base::Theme::from_json(include_str!("/Users/radudiaconu/Desktop/Code/Rust/songbird/apps/ui/theme.json"))
                .expect("nsh.json: theme")
                .into_tokens(),
        )
        .app_id("chat.songbird.extras-preview")
}
