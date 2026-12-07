//! The settings pages about how the app behaves: Privacy (with presence and nudges),
//! Notifications, Appearance, Chats, Storage and data, Contacts (with lists), Broadcast
//! lists, Starred messages and WhatsApp chats. The You destination shows them.

use gpui_kit::{AnyView, App, Window};

use crate::you::Setting;

/// The page for one of this area's settings; `None` for a setting that isn't this area's.
pub fn page(setting: Setting, window: &mut Window, cx: &mut App) -> Option<AnyView> {
    pages::page(setting, window, cx)
}

/// Opens Presence and nudges (SET-20), which has no row of its own in the settings list:
/// the presence row on the You page and the Privacy page lead here.
pub fn open_presence(_window: &mut Window, cx: &mut App) {
    let view = privacy::presence(cx);
    crate::shell::nav::push("presence", view, cx);
}

/// Starts what the settings do by themselves on this computer: the chosen app icon is shown
/// at start-up and follows the setting and the plan (BE-22). Call once, after the core is
/// installed.
pub fn install(cx: &mut App) {
    appearance::install(cx);
}

/// Plays one of Songbird's tones by its name in the settings (a notice's tone, a ringtone),
/// in place of the one playing. Answers whether it started: `None` and unknown names have
/// no sound, and a computer may have nothing to play it on. Call it on the main thread.
pub fn play_tone(name: &str) -> bool {
    sound::play(name)
}

/// Stops the tone [`play_tone`] started.
pub fn stop_tone() {
    sound::stop();
}

mod appearance;
mod chats;
mod contacts;
mod notifications;
mod pages;
mod parts;
mod privacy;
mod sound;
mod storage;
