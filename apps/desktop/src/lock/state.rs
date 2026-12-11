//! The lock's state: whether Songbird is locked, when it left the front, what covers its
//! windows, and whether they are kept out of screen capture.
//!
//! The passcode, its wrong tries and their waits are the core's (`applock.rs`): its verifier
//! lives in the encrypted store, never in a file of the app's. This file decides when to
//! lock. A phone locks when the app comes back; a computer's window stays on the screen
//! while another app is in front, so here the lock also falls by itself once Songbird has
//! been away for the chosen time, on the wall clock (LK-1).

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, Entity, Global, Keystroke,
    Subscription, Window, WindowControlArea, div, prelude::*, px,
};
use songbird_device::biometrics::{Failure, Kind};
use songbird_session::{Lifecycle, LockAfter, LockStatus};

use super::screen::Screen;
use crate::core::model::{AppModel, core, model, run};
use crate::design::{Icon, Look, c, hero_icon, look, overlay, said};
use crate::shell::root::pane_top;

/// How long after a window leaves the front before asking whether Songbird itself did:
/// another of its windows usually takes the front in the same moment.
const SETTLE: Duration = Duration::from_millis(150);
/// The longest the lock waits between looks at the clock while Songbird is away: the steady
/// clock it waits on stops while the computer sleeps, the wall clock it also checks doesn't.
const WATCH: Duration = Duration::from_secs(30);
/// How long before asking the core again for a lock it couldn't read.
const AGAIN: Duration = Duration::from_millis(500);

/// The lock of the app, one for all its windows.
pub struct Lock {
    /// The account whose lock this is.
    account: Option<[u8; 16]>,
    /// The core has said whether this account's lock is on. Until then nothing is shown.
    known: bool,
    locked: bool,
    /// Songbird is in front.
    active: bool,
    /// When Songbird left the front: on the wall clock and on the steady one.
    away: Option<(SystemTime, Instant)>,
    /// The clock is being watched while Songbird is away.
    watching: bool,
    /// A prompt of the system's (Touch ID, Windows Hello) is up: it takes the front from the
    /// window, and that isn't leaving.
    prompting: bool,
    /// What the device can check a person by.
    biometric: Option<Kind>,
    /// The windows are kept out of screen capture.
    protecting: bool,
    /// How many windows were open when they were last put out of screen capture.
    protected: usize,
    /// Each window's lock screen, while locked.
    screens: HashMap<AnyWindowHandle, Entity<Screen>>,
    _subscriptions: Vec<Subscription>,
}

struct Shared(Entity<Lock>);

impl Global for Shared {}

/// The lock.
pub fn lock(cx: &App) -> Entity<Lock> {
    cx.global::<Shared>().0.clone()
}

pub fn install(cx: &mut App) {
    let model = model(cx);
    let lock = cx.new(|cx| Lock {
        account: None,
        known: false,
        locked: false,
        active: true,
        away: None,
        watching: false,
        prompting: false,
        biometric: None,
        protecting: false,
        protected: 0,
        screens: HashMap::new(),
        _subscriptions: vec![cx.observe(&model, |this: &mut Lock, model, cx| {
            this.follow(&model, cx);
        })],
    });
    cx.set_global(Shared(lock.clone()));
    lock.update(cx, |lock, cx| lock.follow(&model, cx));
    find_biometric(cx);
    // The lid closing is leaving; opening it is coming back, when Songbird was in front.
    cx.on_system_sleep({
        let lock = lock.clone();
        move |cx| lock.update(cx, |lock, cx| lock.away_from_now(cx))
    })
    .detach();
    cx.on_system_wake(move |cx| {
        lock.update(cx, |lock, cx| {
            if lock.active {
                lock.came_back(cx);
            } else {
                lock.look(cx);
            }
        });
    })
    .detach();
    // While locked the keyboard reaches the passcode and nothing else: no shortcut opens a
    // page or a sheet over the lock.
    cx.intercept_keystrokes(|event, _, cx| {
        #[cfg(feature = "dev-tls")]
        if dev::door(&event.keystroke, cx) {
            cx.stop_propagation();
            return;
        }
        if is_locked(cx) && !reaches_the_lock(&event.keystroke) {
            cx.stop_propagation();
        }
    })
    .detach();
}

/// Asks the device what it can check a person by, off the main thread (Windows answers
/// slowly), and keeps the answer.
pub fn find_biometric(cx: &mut App) {
    let lock = lock(cx);
    let found = cx.background_spawn(async { device_biometric() });
    cx.spawn(async move |cx| {
        let kind = found.await;
        cx.update(|cx| {
            lock.update(cx, |lock, cx| {
                if lock.biometric != kind {
                    lock.biometric = kind;
                    cx.notify();
                }
            });
        });
    })
    .detach();
}

fn device_biometric() -> Option<Kind> {
    // A development run under the driver has nobody to answer the system's prompt.
    #[cfg(feature = "dev-tls")]
    if std::env::var_os("SONGBIRD_DEV_NO_BIOMETRICS").is_some() {
        return None;
    }
    songbird_device::biometrics::available()
}

/// What the device can check a person by, as last asked.
pub fn biometric(cx: &App) -> Option<Kind> {
    lock(cx).read(cx).biometric
}

/// Shows the system's prompt (Touch ID, Windows Hello) with `reason`; `then` hears how it
/// ended, on the main thread, in `window`.
pub fn authenticate(
    reason: &str,
    window: AnyWindowHandle,
    cx: &mut App,
    then: impl FnOnce(Result<(), Failure>, &mut Window, &mut App) + 'static,
) {
    let lock = lock(cx);
    lock.update(cx, |lock, _| lock.prompting = true);
    let (answer, answered) = tokio::sync::oneshot::channel();
    songbird_device::biometrics::authenticate(
        reason,
        Box::new(move |result| {
            let _gone = answer.send(result);
        }),
    );
    cx.spawn(async move |cx| {
        let result = answered.await.unwrap_or(Err(Failure::Unavailable));
        cx.update(|cx| {
            lock.update(cx, |lock, _| lock.prompting = false);
            let _closed = window.update(cx, |_, window, cx| then(result, window, cx));
        });
    })
    .detach();
}

impl Lock {
    /// The account or its settings changed.
    fn follow(&mut self, model: &Entity<AppModel>, cx: &mut Context<Self>) {
        let (account, block) = {
            let m = model.read(cx);
            (m.me(), m.settings.block_screenshots)
        };
        if account != self.account {
            self.account = account;
            self.known = false;
            self.locked = false;
            self.away = None;
            self.screens.clear();
            if account.is_some() {
                self.read(cx);
            }
            cx.refresh_windows();
            cx.notify();
        }
        self.protect(block, cx);
    }

    /// Asks the core whether this account's lock is on: Songbird opens locked when it is.
    /// A lock that couldn't be read is asked for again, never taken as off.
    fn read(&mut self, cx: &mut Context<Self>) {
        let account = self.account;
        run(
            cx,
            |core| async move { core.app_lock_status().await },
            move |this, status, cx| {
                if this.account != account || this.known {
                    return;
                }
                match status {
                    Ok(LockStatus { on, .. }) => {
                        this.known = true;
                        this.locked = on;
                        cx.refresh_windows();
                        cx.notify();
                    }
                    Err(e) => {
                        log::warn!("the app lock couldn't be read: {e}");
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(AGAIN).await;
                            let _gone = this.update(cx, |this, cx| {
                                if this.account == account && !this.known {
                                    this.read(cx);
                                }
                            });
                        })
                        .detach();
                    }
                }
            },
        );
    }

    /// Whether the chosen time away has passed, on either clock. The steady clock stops
    /// while the computer sleeps and the wall clock can be set back, so either one saying
    /// so is enough, and a wall clock that went backwards counts as time passed.
    fn due(&self, cx: &App) -> bool {
        let Some((wall, steady)) = self.away else {
            return false;
        };
        let m = model(cx);
        let settings = &m.read(cx).settings;
        if !settings.app_lock || !self.known {
            return false;
        }
        let delay = Duration::from_secs(match settings.app_lock_after {
            LockAfter::Immediately => 0,
            LockAfter::Minute => 60,
            LockAfter::Hour => 3600,
        });
        steady.elapsed() >= delay
            || SystemTime::now()
                .duration_since(wall)
                .map_or(true, |d| d >= delay)
    }

    /// Songbird left the front.
    fn left(&mut self, cx: &mut Context<Self>) {
        if self.prompting {
            return;
        }
        self.active = false;
        self.away_from_now(cx);
        // A locked chat asks for the device's check again once Songbird was left.
        cx.defer(crate::desktop::close_locked_chats);
        cx.refresh_windows();
    }

    /// Starts counting the time away, if it isn't counted already.
    fn away_from_now(&mut self, cx: &mut Context<Self>) {
        if self.away.is_none() {
            self.away = Some((SystemTime::now(), Instant::now()));
            core(cx).app_went_away();
        }
        self.look(cx);
        self.watch(cx);
    }

    /// Songbird is in front again.
    fn came_back(&mut self, cx: &mut Context<Self>) {
        let core_says = core(cx).app_came_back();
        let due = core_says || self.due(cx);
        self.active = true;
        self.away = None;
        if due && self.known && !self.locked {
            self.lock_now(cx);
        } else if self.locked {
            for screen in self.screens.values() {
                screen.update(cx, |screen, cx| screen.in_front(cx));
            }
        }
        cx.refresh_windows();
    }

    /// Locks if the time away has passed.
    fn look(&mut self, cx: &mut Context<Self>) {
        if !self.locked && self.due(cx) {
            self.lock_now(cx);
        }
    }

    /// Watches the clock while Songbird is away, so the lock falls on a window nobody came
    /// back to. It wakes when the time away should be up, and at least every [`WATCH`] so a
    /// sleep (which stops the steady clock) is noticed; without the app lock there is nothing
    /// to watch.
    fn watch(&mut self, cx: &mut Context<Self>) {
        if self.watching || self.left_to_wait(cx).is_none() {
            return;
        }
        self.watching = true;
        cx.spawn(async move |this, cx| {
            let mut wait = Duration::ZERO;
            loop {
                cx.background_executor().timer(wait.min(WATCH)).await;
                let next = this.update(cx, |this, cx| {
                    this.look(cx);
                    let next = if this.away.is_some() && !this.locked {
                        this.left_to_wait(cx)
                    } else {
                        None
                    };
                    this.watching = next.is_some();
                    next
                });
                match next {
                    Ok(Some(left)) => wait = left,
                    _ => break,
                }
            }
        })
        .detach();
    }

    /// How long until the time away is up by the steady clock; `None` when the app lock is
    /// off or nothing is being counted.
    fn left_to_wait(&self, cx: &App) -> Option<Duration> {
        let (_, steady) = self.away?;
        let settings = &model(cx).read(cx).settings;
        if !settings.app_lock {
            return None;
        }
        let delay = Duration::from_secs(match settings.app_lock_after {
            LockAfter::Immediately => 0,
            LockAfter::Minute => 60,
            LockAfter::Hour => 3600,
        });
        Some(
            delay
                .saturating_sub(steady.elapsed())
                .max(Duration::from_millis(250)),
        )
    }

    fn lock_now(&mut self, cx: &mut Context<Self>) {
        self.locked = true;
        // A sheet or a menu is drawn over the lock: nothing stays open under it.
        cx.defer(|cx| {
            for handle in cx.windows() {
                let _closed = handle.update(cx, |_, window, cx| overlay::close_sheet(window, cx));
            }
        });
        cx.refresh_windows();
        // Observers of the lock (the tray's count) follow it.
        cx.notify();
    }

    /// The passcode was right, or the device knew the person.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.locked = false;
        self.screens.clear();
        // The time away so far is spent; a window still behind another starts counting anew.
        let _due = core(cx).app_came_back();
        self.away = None;
        if !self.active {
            self.away_from_now(cx);
        }
        cx.refresh_windows();
        cx.notify();
    }

    /// Whether Songbird is in front, as far as the lock knows.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Keeps the windows out of screenshots and recordings, or lets them in again, as the
    /// Privacy setting says (macOS and Windows; Linux has nothing for it).
    fn protect(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.protecting {
            return;
        }
        self.protecting = on;
        self.protected = cx.windows().len();
        // Every window opens through the shell, which calls `protect_opened`, and every draw
        // of the lock's layer checks the count again: no timer is needed to catch new ones.
        songbird_device::screen::protect(on);
    }

    /// Keeps windows opened since the last check out of capture too: called on every draw of
    /// the lock's layer.
    fn protect_new(&mut self, cx: &App) {
        let open = cx.windows().len();
        if self.protecting && open != self.protected {
            self.protected = open;
            songbird_device::screen::protect(true);
        }
    }

    /// The app just opened a window: covered now, whatever the count says (a window closed
    /// and another opened between two checks leave it unchanged).
    fn protect_opened(&mut self, cx: &App) {
        if self.protecting {
            self.protected = cx.windows().len();
            songbird_device::screen::protect(true);
        }
    }
}

pub fn window_opened(cx: &mut App) {
    // Before the lock is installed nothing is protected yet: `protect` covers every window.
    let Some(shared) = cx.try_global::<Shared>() else {
        return;
    };
    let lock = shared.0.clone();
    lock.update(cx, |lock, cx| lock.protect_opened(cx));
}

/// Calls `then` whenever the lock changes.
pub fn observe(cx: &mut App, then: impl Fn(&mut App) + 'static) -> Subscription {
    let lock = lock(cx);
    cx.observe(&lock, move |_, cx| then(cx))
}

pub fn window_active(active: bool, _window: &mut Window, cx: &mut App) {
    let lock = lock(cx);
    if active {
        lock.update(cx, |lock, cx| lock.came_back(cx));
        return;
    }
    // Another of Songbird's windows, or a dialog of its own, may be what took the front:
    // only the app leaving counts.
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SETTLE).await;
        cx.update(|cx| {
            if cx.active_window().is_none() {
                lock.update(cx, |lock, cx| lock.left(cx));
            }
        });
    })
    .detach();
}

/// Whether a signed-in Songbird is showing its screens (not starting, not failed).
fn showing(cx: &App) -> bool {
    let m = model(cx);
    let m = m.read(cx);
    m.account.is_some() && matches!(m.lifecycle, Lifecycle::Ready)
}

pub fn is_locked(cx: &mut App) -> bool {
    if !showing(cx) {
        return false;
    }
    let lock = lock(cx);
    let lock = lock.read(cx);
    lock.locked || !lock.known
}

pub fn layer(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if !showing(cx) {
        return None;
    }
    let l = look(window, cx);
    let lock = lock(cx);
    lock.update(cx, |lock, cx| lock.protect_new(cx));
    let (known, locked, active) = {
        let lock = lock.read(cx);
        (lock.known, lock.locked, lock.active)
    };
    if !known {
        // Not yet known whether to ask for the passcode: nothing shows, for a moment.
        return Some(plate(l, window).into_any_element());
    }
    if locked {
        let handle = window.window_handle();
        let screen = lock.read(cx).screens.get(&handle).cloned();
        let screen = screen.unwrap_or_else(|| {
            let screen = cx.new(|cx| Screen::new(window, cx));
            lock.update(cx, |lock, _| lock.screens.insert(handle, screen.clone()));
            screen
        });
        return Some(screen.into_any_element());
    }
    let covered = {
        let m = model(cx);
        let settings = &m.read(cx).settings;
        settings.app_lock && settings.hide_in_switcher && !active
    };
    covered.then(|| cover(l, window).into_any_element())
}

/// What stands over the window's content: the app's background, edge to edge, taking every
/// click. On macOS its top band still moves the window.
pub fn plate(l: Look, window: &Window) -> gpui_kit::Stateful<gpui_kit::Div> {
    let band = (cfg!(target_os = "macos") && !window.is_fullscreen()).then(|| {
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(pane_top(window) - 2.))
            .window_control_area(WindowControlArea::Drag)
    });
    div()
        .id("lock-plate")
        .absolute()
        .inset_0()
        .occlude()
        .bg(c(l.p.background))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .children(band)
}

/// The privacy cover (LK-4): Songbird's name and nothing of its content, while another app
/// is in front. It never moves.
fn cover(l: Look, window: &Window) -> impl IntoElement {
    plate(l, window)
        .gap_4()
        .child(hero_icon(Icon::Lock, l))
        .child(said(
            "Songbird",
            songbird_design_tokens::font::TITLE,
            22.,
            l.p.foreground,
        ))
}

/// Whether a key may reach the lock screen: the passcode's digits, moving between its
/// controls and pressing them, and the system's own chores (quit, close, hide, paste).
fn reaches_the_lock(keystroke: &Keystroke) -> bool {
    let m = keystroke.modifiers;
    let key = keystroke.key.as_str();
    if !m.control && !m.alt && !m.platform && !m.function {
        return (key.len() == 1 && key.bytes().all(|b| b.is_ascii_digit()))
            || matches!(
                key,
                "backspace"
                    | "delete"
                    | "tab"
                    | "enter"
                    | "space"
                    | "left"
                    | "right"
                    | "home"
                    | "end"
            );
    }
    if cfg!(target_os = "macos") {
        m.platform && !m.control && !m.alt && matches!(key, "q" | "w" | "m" | "h" | "v" | "a")
    } else {
        (m.control && !m.alt && matches!(key, "q" | "w" | "v" | "a")) || (m.alt && key == "f4")
    }
}

pub fn confirm(
    reason: &str,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    super::confirm::confirm(reason, window, cx, then);
}

pub fn open_settings(window: &mut Window, cx: &mut App) {
    super::settings::open(window, cx);
}

/// The development driver's way to say "another app is in front" and "Songbird is in front
/// again": the Mac it runs on has its screen locked, so the system never says either. Only
/// in builds for the development backend; a release build has none of this.
#[cfg(feature = "dev-tls")]
mod dev {
    use gpui_kit::{App, Keystroke};

    use crate::core::model::{attempt, model};

    /// `ctrl-alt-shift-f1`: Songbird left the front. `ctrl-alt-shift-f2`: it is in front
    /// again. `ctrl-alt-shift-f3`: turns Privacy's "Block screenshots" on or off, the way
    /// its switch does.
    pub fn door(keystroke: &Keystroke, cx: &mut App) -> bool {
        let m = keystroke.modifiers;
        if !(m.control && m.alt && m.shift) || std::env::var_os("SONGBIRD_DEV_DRIVER").is_none() {
            return false;
        }
        let lock = super::lock(cx);
        match keystroke.key.as_str() {
            "f1" => lock.update(cx, |lock, cx| lock.left(cx)),
            "f2" => lock.update(cx, |lock, cx| lock.came_back(cx)),
            "f3" => {
                let mut next = model(cx).read(cx).settings.clone();
                next.block_screenshots = !next.block_screenshots;
                attempt(cx, "Couldn't change that setting.", |core| async move {
                    core.set_settings(next).await
                });
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::Keystroke;

    use super::reaches_the_lock;

    fn key(source: &'static str) -> Keystroke {
        Keystroke::parse(source).expect("a keystroke")
    }

    #[test]
    fn only_the_passcode_and_the_systems_chores_reach_the_lock() {
        for allowed in ["0", "9", "backspace", "tab", "shift-tab", "enter", "space"] {
            assert!(reaches_the_lock(&key(allowed)), "{allowed}");
        }
        for stopped in [
            "a", "escape", "cmd-k", "ctrl-k", "cmd-n", "cmd-1", "ctrl-1", "f1", "cmd-,",
        ] {
            assert!(!reaches_the_lock(&key(stopped)), "{stopped}");
        }
    }
}
