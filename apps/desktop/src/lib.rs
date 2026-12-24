//! Songbird for macOS, Windows and Linux: GPUI over the Rust core, called directly.
//!
//! - [`core`]: starting the core and mirroring its state on the main thread;
//! - [`design`]: NSH's tokens, icons and controls, drawn with GPUI;
//! - [`shell`]: the main window: onboarding, then the floating panes;
//! - one module per area of the app, each behind the few functions its `mod.rs` names;
//! - [`gate`] and [`theme`]: accessibility testing's view, which the gate's
//!   checks still drive.

// GPUI's derive macros write `gpui::…`; the kit is GPUI under another name.
extern crate gpui_kit as gpui;

pub mod backups;
pub mod calls;
pub mod chat;
pub mod chats;
pub mod core;
pub mod design;
pub mod desktop;
#[cfg(feature = "dev-tls")]
pub mod dev;
pub mod gate;
pub mod help;
pub mod info;
pub mod lock;
pub mod onboarding;
pub mod plans;
pub mod prefs;
pub mod rich;
pub mod shell;
pub mod spaces;
pub mod theme;
pub mod you;

#[test]
#[cfg(target_os = "macos")]
fn webrtc_string_category_is_linked() {
    // WebRTC sends this selector while enumerating H.264 codecs on the first call.
    // Check it without starting a call or opening any media devices.
    assert!(
        objc2::class!(NSString)
            .class_method(objc2::sel!(stringForStdString:))
            .is_some()
    );
}
