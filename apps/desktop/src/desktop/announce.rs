//! Announcements (SH-12): a sentence a screen reader says as it happens, without moving the
//! keyboard or the reader's place: a toast, how many results a search found. One helper for
//! the whole app: `announce` says it, and each window carries one unseen live region that
//! the platform's reader (VoiceOver, Narrator and NVDA, Orca) is told about.

use std::time::Duration;

use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Global, SharedString, Styled as _, Window,
    prelude::*,
};

/// How long a sentence stays in the region: long enough to be read out, then the region is
/// empty again, so the same sentence can be said a second time.
const STAYS: Duration = Duration::from_millis(2000);

/// What is being said now.
#[derive(Default)]
pub struct Announcements {
    text: Option<SharedString>,
    count: u64,
    /// Every sentence said since the app started, for the development driver.
    #[cfg(feature = "dev-tls")]
    said: Vec<SharedString>,
}

struct Shared(Entity<Announcements>);

impl Global for Shared {}

/// The announcements' state, for a window's root to observe.
pub fn state(cx: &mut App) -> Entity<Announcements> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let state = cx.new(|_| Announcements::default());
    cx.set_global(Shared(state.clone()));
    state
}

pub fn install(cx: &mut App) {
    drop(state(cx));
}

/// Says `message` to a screen reader, politely: it waits for what is being read.
pub fn say(message: impl Into<SharedString>, cx: &mut App) {
    let message: SharedString = message.into();
    if message.is_empty() {
        return;
    }
    state(cx).update(cx, |state, cx: &mut Context<Announcements>| {
        state.count += 1;
        state.text = Some(message.clone());
        #[cfg(feature = "dev-tls")]
        state.said.push(message);
        let count = state.count;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _gone = this.update(cx, |state, cx| {
                if state.count == count {
                    state.text = None;
                    cx.notify();
                }
            });
        })
        .detach();
    });
    // Every window draws again, so the one in front carries the sentence.
    cx.defer(|cx| {
        for window in cx.windows() {
            let _closed = window.update(cx, |_, window, _| window.refresh());
        }
    });
}

/// The live region of `window`: nothing to see, and the sentence being said for a screen
/// reader. Only the window in front carries it (the main one when none is), so a sentence is
/// said once.
pub fn region(window: &Window, cx: &mut App) -> Option<AnyElement> {
    let (text, count) = {
        let state = state(cx);
        let state = state.read(cx);
        (state.text.clone()?, state.count)
    };
    let in_front = match cx.active_window() {
        Some(active) => active == window.window_handle(),
        None => super::shell::main_window(cx) == Some(window.window_handle()),
    };
    if !in_front {
        return None;
    }
    // A new id each time: a new node, announced even when the words are the same as before.
    Some(
        LiveRegion::new(("announcement", count), text)
            .absolute()
            .size_0()
            .overflow_hidden()
            .into_any_element(),
    )
}

/// The sentences said so far, for the development driver.
#[cfg(feature = "dev-tls")]
pub fn said(cx: &mut App) -> Vec<SharedString> {
    state(cx).read(cx).said.clone()
}
