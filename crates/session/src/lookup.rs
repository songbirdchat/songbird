//! Whose name is missing, and asking for it until it is here.
//!
//! A contact's name comes with their encrypted profile, which takes their profile key and a
//! request that goes through. Either can be missing the first time: the key comes with a later
//! message, the network fails, or the message was taken by a notification pass, which asks for
//! nothing. So a lookup counts as done only when the profile opened, and what is still owed is
//! read from the store ([`crate::profile::owed`]), where it survives a restart.
//!
//! - One lookup an account at a time. A failed one goes again by itself, waiting longer each
//!   time; asking again meanwhile (a call, a reconnect, a new key) goes at once.
//! - A message asks once a session, not each time: the server isn't told who a sealed message is
//!   from, and a request for the sender's profile beside every message would say it.
//! - One that can't work yet (no key, a key their profile doesn't open with, no profile) isn't
//!   repeated by the clock: a new key, their notice, a call from someone still without a name,
//!   or the next connection asks again.
//! - Nothing waits for a lookup: a call rings with the name this device has.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::{Notify, Semaphore};

use crate::actor::{Actor, WeakActor};
use crate::core::CoreEvent;
use crate::net::CoreNet;
use crate::profile::{self, Lookup};
use crate::views::Views;
use crate::wire;

/// The first wait after a failed lookup, doubled each time up to [`LONGEST`].
const FIRST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_mins(5);
/// How often one lookup goes by the clock before it waits for the next connection.
const TRIES: u32 = 12;
/// Lookups on their way at once after a connect. One for a call ringing here isn't held.
const AT_ONCE: usize = 2;

/// What a lookup needs besides the account.
#[derive(Debug, Clone)]
pub(crate) struct Asker {
    actor: WeakActor,
    net: CoreNet,
    views: Arc<Views>,
    events: tokio::sync::broadcast::Sender<CoreEvent>,
}

impl Asker {
    pub(crate) fn new(
        actor: &Actor,
        net: &CoreNet,
        views: &Arc<Views>,
        events: &tokio::sync::broadcast::Sender<CoreEvent>,
    ) -> Self {
        Self {
            actor: actor.downgrade(),
            net: net.clone(),
            views: Arc::clone(views),
            events: events.clone(),
        }
    }
}

/// A lookup on its way.
#[derive(Debug)]
struct Asking {
    /// Ends the wait between two tries.
    now: Arc<Notify>,
    /// Asked for again meanwhile: what is being fetched may be older than what is wanted.
    again: bool,
}

#[derive(Debug, Default)]
struct State {
    asking: HashMap<[u8; 16], Asking>,
    /// Accounts that wrote since this session began.
    met: HashSet<[u8; 16]>,
}

/// The lookups of one session.
#[derive(Debug)]
pub(crate) struct Lookups {
    state: Mutex<State>,
    slots: Semaphore,
}

impl Default for Lookups {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            slots: Semaphore::new(AT_ONCE),
        }
    }
}

impl Lookups {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets the session's lookups (signed out); one on its way ends with its actor.
    pub(crate) fn reset(&self) {
        *self.state() = State::default();
    }

    /// Whether this is the first message from `account` since this session began.
    pub(crate) fn meets(&self, account: [u8; 16]) -> bool {
        self.state().met.insert(account)
    }
}

/// Why a profile is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Why {
    /// They wrote: one lookup on its way already is enough.
    Wrote,
    /// Another key or version, or a new connection: what is on its way may miss it.
    News,
    /// They ring here without a name: it waits for no other lookup.
    Rings,
}

/// Asks for `account`'s profile now.
pub(crate) fn ask(asker: &Asker, account: [u8; 16], why: Why) {
    let now = Arc::new(Notify::new());
    {
        let mut state = asker.views.lookups.state();
        if let Some(on) = state.asking.get_mut(&account) {
            if why != Why::Wrote {
                on.again = true;
                on.now.notify_one();
            }
            return;
        }
        state.asking.insert(
            account,
            Asking {
                now: Arc::clone(&now),
                again: false,
            },
        );
    }
    let asker = asker.clone();
    tokio::spawn(async move { run(asker, account, why, now).await });
}

/// Asks for every profile this device still owes itself (after a connect).
pub(crate) async fn ask_owed(asker: &Asker) {
    let Some(actor) = asker.actor.upgrade() else {
        return;
    };
    let owed = actor.with(|m| profile::owed(m)).await.unwrap_or_default();
    drop(actor);
    for account in owed {
        ask(asker, account, Why::News);
    }
}

async fn run(asker: Asker, account: [u8; 16], why: Why, now: Arc<Notify>) {
    let lookups = &asker.views.lookups;
    let (mut wait, mut tries) = (FIRST, 0u32);
    loop {
        let slot = if why == Why::Rings {
            None
        } else {
            tokio::select! {
                slot = lookups.slots.acquire() => slot.ok(),
                // Wanted now: it no longer waits for its turn.
                () = now.notified() => None,
            }
        };
        // What was asked for up to here, this try answers.
        if let Some(on) = lookups.state().asking.get_mut(&account) {
            on.again = false;
        }
        let outcome = match asker.actor.upgrade() {
            Some(actor) => profile::refresh(&actor, &asker.net, account).await,
            None => return,
        };
        drop(slot);
        tries += 1;
        if outcome == Lookup::Opened {
            let _ = asker.events.send(CoreEvent::ProfileRefreshed(account));
            asker.views.touch();
        }
        if outcome == Lookup::Failed && tries < TRIES {
            // Between half the wait and all of it, so many don't come back together.
            let [draw] = wire::random::<1>();
            let part = wait / 2 + (wait / 2) * u32::from(draw) / 255;
            tokio::select! {
                () = tokio::time::sleep(part) => wait = (wait * 2).min(LONGEST),
                () = now.notified() => (wait, tries) = (FIRST, 0),
            }
            continue;
        }
        let mut state = lookups.state();
        match state.asking.get_mut(&account) {
            // Another session's by now.
            Some(on) if !Arc::ptr_eq(&on.now, &now) => return,
            Some(on) if on.again => (wait, tries) = (FIRST, 0),
            _ => {
                state.asking.remove(&account);
                return;
            }
        }
    }
}
