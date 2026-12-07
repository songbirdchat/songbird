//! Asking for the passcode: the six cells, the line under them, and the core's answer to
//! each try (right, wrong, or a wait). The lock screen, Turn off app lock and the check
//! before something private all ask the same way.

use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, Context, Entity, FontWeight, SharedString, Subscription, Window, div, prelude::*,
};
use songbird_design_tokens as dt;
use songbird_session::{CoreError, Unlock};

use super::parts::{cells, clear, passcode_field, run_in, status_line, wait_words, whole};
use crate::core::model::run;
use crate::design::{look, text};

/// What a right passcode does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Try {
    /// Only checks it.
    Check,
    /// Turns the app lock off and erases the passcode.
    TurnOff,
}

/// What runs once the passcode was right.
type Opened = Box<dyn Fn(&mut Window, &mut App)>;

/// The passcode being asked for.
pub struct Entry {
    field: Entity<InputState>,
    action: Try,
    /// What the line says while nothing is wrong.
    idle: SharedString,
    /// The last passcode tried was wrong.
    wrong: bool,
    /// The passcode couldn't be checked at all.
    failed: bool,
    /// Until when no passcode may be tried.
    wait_until: Option<Instant>,
    /// What a screen reader hears for the wait, once.
    wait_said: SharedString,
    /// The core is checking a passcode.
    checking: bool,
    /// The core has said whether a wait is owed.
    ready: bool,
    opened: Opened,
    _subscriptions: Vec<Subscription>,
}

impl Entry {
    /// `idle` is what to do, in a sentence; `opened` runs when the passcode was right.
    pub fn new(
        action: Try,
        idle: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
        opened: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        let field = passcode_field(window, cx);
        let subscriptions = vec![cx.subscribe_in(
            &field,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.typed(window, cx);
                }
            },
        )];
        // A wait earned earlier, even before Songbird was last closed, is still owed.
        run(
            cx,
            |core| async move { core.app_lock_status().await },
            |this: &mut Self, status, cx| {
                if let Ok(status) = status {
                    this.wait(status.wait_ms, cx);
                }
                this.ready = true;
                cx.notify();
            },
        );
        Self {
            field,
            action,
            idle: idle.into(),
            wrong: false,
            failed: false,
            wait_until: None,
            wait_said: SharedString::default(),
            checking: false,
            ready: false,
            opened: Box::new(opened),
            _subscriptions: subscriptions,
        }
    }

    /// Gives the passcode the keyboard, once what is being drawn now is on the screen.
    pub fn focus(entry: &Entity<Self>, window: &Window, cx: &mut App) {
        let field = entry.read(cx).field.clone();
        window.defer(cx, move |window, cx| {
            field.update(cx, |field, cx| field.focus(window, cx))
        });
    }

    /// Whether the core has said if a wait is owed.
    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// The wait left before the next try.
    pub fn wait_left(&self) -> Option<Duration> {
        self.wait_until
            .map(|until| until.saturating_duration_since(Instant::now()))
            .filter(|left| !left.is_zero())
    }

    /// Starts a wait, and counts it down.
    fn wait(&mut self, wait_ms: u64, cx: &mut Context<Self>) {
        if wait_ms == 0 {
            return;
        }
        let counting = self.wait_until.is_some();
        self.wait_until = Some(Instant::now() + Duration::from_millis(wait_ms));
        self.wait_said = wait_sentence(wait_ms).into();
        cx.notify();
        if counting {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let waiting = this.update(cx, |this, cx| {
                    if this.wait_left().is_none() {
                        this.wait_until = None;
                        this.wrong = false;
                    }
                    cx.notify();
                    this.wait_until.is_some()
                });
                if !waiting.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// A digit was typed or taken back: the sixth one tries the passcode.
    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if self.wait_left().is_some() {
            clear(&self.field, window, cx);
            return;
        }
        if !self.field.read(cx).value().is_empty() {
            self.wrong = false;
            self.failed = false;
        }
        let Some(code) = whole(&self.field, cx) else {
            return;
        };
        if self.checking {
            return;
        }
        self.checking = true;
        let action = self.action;
        run_in(
            window,
            cx,
            move |core| async move {
                match action {
                    Try::Check => core.check_app_passcode(code).await,
                    Try::TurnOff => core.turn_off_app_lock(code).await,
                }
            },
            |this, answer: Result<Unlock, CoreError>, window, cx| {
                this.checking = false;
                cx.notify();
                clear(&this.field, window, cx);
                match answer {
                    Ok(Unlock::Opened) => (this.opened)(window, cx),
                    Ok(Unlock::Wrong { wait_ms, .. }) => {
                        this.wrong = true;
                        this.wait(wait_ms, cx);
                    }
                    Ok(Unlock::Waiting { wait_ms }) => this.wait(wait_ms, cx),
                    Err(e) => {
                        log::warn!("the passcode couldn't be checked: {e}");
                        this.failed = true;
                    }
                }
            },
        );
    }
}

impl Render for Entry {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let wait = self.wait_left();
        let (status, problem): (SharedString, bool) = if let Some(left) = wait {
            let left = u64::try_from(left.as_millis()).unwrap_or(u64::MAX);
            (wait_sentence(left).into(), true)
        } else if self.wrong {
            ("That passcode isn't right.".into(), true)
        } else if self.failed {
            (
                "Songbird couldn't check the passcode. Try again.".into(),
                true,
            )
        } else {
            (self.idle.clone(), false)
        };
        let once = wait.map(|_| self.wait_said.clone());
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(
                text("Passcode", dt::font::SMALL, 18., l.p.muted_foreground)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(cells(&self.field, "Passcode", self.wrong, l, window, cx))
            .child(
                div()
                    .pt_2()
                    .child(status_line("passcode-status", status, once, problem, l)),
            )
    }
}

/// What the line says during a wait.
fn wait_sentence(wait_ms: u64) -> String {
    format!("Too many tries. Try again in {}.", wait_words(wait_ms))
}
