//! Incoming calls through the system's call screen on iOS (PushKit and CallKit, D-0176).
//!
//! A ring's VoIP push shows a call from "Songbird" at once (iOS requires it); this module ties it
//! to the offer, whichever comes first ([`bind`], naming the caller), answers or ends the
//! call from the system's screen, and ends the system's call when no offer came within 30
//! seconds, or when the call ends in the app.

use std::{cell::RefCell, time::Duration};

use nsh_core::prelude::*;
use songbird_device::callkit::{self, Ended, Event};

/// How long a ring's push waits for its offer.
const OFFER_WAIT: Duration = Duration::from_secs(30);

#[derive(Default)]
struct State {
    /// A call the system shows, its offer not here yet; answered there already?
    pending: Option<([u8; 16], bool)>,
    /// The system's call and the app's call it is.
    bound: Option<(u64, [u8; 16])>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// The system's call events, held from launch until the app's engine runs to take them.
static EARLY: std::sync::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<Event>>> =
    std::sync::Mutex::new(None);

/// Starts PushKit and CallKit at launch (iOS; once per run, from any thread). iOS launches the
/// app in the background for a VoIP push, with no window, and NSH starts the app's engine only
/// with its window: PushKit must be there at `didFinishLaunching` all the same, or the push is
/// lost and no call shows. Its events wait here for [`install`].
pub fn start() {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Event>();
    if callkit::install(Box::new(move |e| {
        let _ = tx.send(e);
    })) && let Ok(mut early) = EARLY.lock()
    {
        *early = Some(rx);
    }
}

/// Takes the system's call events on the app's engine (once per run): those since launch,
/// then each as it comes.
pub fn install() {
    start();
    let Some(mut rx) = EARLY.lock().ok().and_then(|mut e| e.take()) else {
        return;
    };
    Owner::detached().run(|| {
        spawn(async move {
            while let Some(e) = rx.recv().await {
                handle(e);
            }
        });
    });
}

fn handle(e: Event) {
    match e {
        Event::Token(t) => super::push::voip_token(t),
        Event::Ring(id) => {
            // The push carries nothing (PROTOCOL §9), and with the app open the connection often
            // brings the offer first: a call already ringing here is the one the push is for (as
            // Signal ties a VoIP push to the call its socket already has). One already answered
            // or going on here leaves nothing for the system to show.
            use crate::features::calls::live;
            if STATE.with_borrow(|s| s.bound.is_none())
                && let Some(ui) = live::ringing()
            {
                STATE.with_borrow_mut(|s| s.pending = Some((id, false)));
                bind(ui);
                return;
            }
            if live::busy() {
                callkit::ended(id, Ended::AnsweredElsewhere);
                return;
            }
            STATE.with_borrow_mut(|s| s.pending = Some((id, false)));
            set_timeout(OFFER_WAIT, move || {
                let stale = STATE.with_borrow_mut(|s| {
                    let stale = s.pending.is_some_and(|(p, _)| p == id);
                    if stale {
                        s.pending = None;
                    }
                    stale
                });
                if stale {
                    callkit::ended(id, Ended::Failed);
                }
            });
        }
        Event::Answer(id) => {
            let bound = STATE.with_borrow_mut(|s| {
                if let Some((p, answered)) = s.pending.as_mut().filter(|(p, _)| *p == id) {
                    let _ = p;
                    *answered = true;
                }
                s.bound.filter(|(_, b)| *b == id).map(|(ui, _)| ui)
            });
            if let Some(ui) = bound {
                crate::features::calls::live::system_answer(ui);
            }
        }
        Event::End(id) => {
            let bound = STATE.with_borrow_mut(|s| {
                if s.pending.is_some_and(|(p, _)| p == id) {
                    s.pending = None;
                }
                let b = s.bound.filter(|(_, b)| *b == id).map(|(ui, _)| ui);
                if b.is_some() {
                    s.bound = None;
                }
                b
            });
            if let Some(ui) = bound {
                crate::features::calls::live::system_end(ui);
            }
        }
        Event::Mute(id, muted) => {
            let bound = STATE.with_borrow(|s| s.bound.filter(|(_, b)| *b == id).map(|(ui, _)| ui));
            if let Some(ui) = bound {
                crate::features::calls::live::system_mute(ui, muted);
            }
        }
    }
}

/// An offer rang the app's call `ui`: if the system shows a call for a ring, it becomes this
/// call, named; answered there already, it is answered now.
pub fn bind(ui: u64) {
    let Some((id, answered)) = STATE.with_borrow_mut(|s| {
        let p = s.pending.take()?;
        s.bound = Some((ui, p.0));
        Some(p)
    }) else {
        return;
    };
    let (title, video) =
        crate::features::calls::live::with(ui, |c| (c.title.clone(), c.video)).unwrap_or_default();
    callkit::update(id, &title, video);
    if answered {
        crate::features::calls::live::system_answer(ui);
    }
}

/// Call `ui` was answered in the app: the system's screen goes away.
pub fn answered_in_app(ui: u64) {
    if let Some(id) = take(ui) {
        callkit::ended(id, Ended::AnsweredElsewhere);
    }
}

/// Call `ui` ended in the app (or the other side ended it).
pub fn call_closed(ui: u64, unanswered: bool) {
    if let Some(id) = take(ui) {
        callkit::ended(
            id,
            if unanswered {
                Ended::Unanswered
            } else {
                Ended::Remote
            },
        );
    }
}

fn take(ui: u64) -> Option<[u8; 16]> {
    STATE.with_borrow_mut(|s| {
        let id = s.bound.filter(|(u, _)| *u == ui).map(|(_, id)| id)?;
        s.bound = None;
        Some(id)
    })
}
