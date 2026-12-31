//! One other node, as this one sees it: a link, whether it answers, and what it was not told.

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use crate::Notify;
use songbird_link::{LinkClient, LinkTls};
use songbird_types::DeviceId;
use tokio::sync::watch;

use super::Address;
use super::wire::{MAX_ITEMS, Reply, Request};

/// Whether a node can be asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    /// It did not answer, or has not been asked yet: nothing waits for it.
    Down,
    /// It answers, and is being told which devices are held here: takeovers go to it, sends not
    /// yet.
    Greeting,
    /// It is asked about every send.
    Up,
}

impl State {
    const fn code(self) -> u8 {
        match self {
            Self::Down => 0,
            Self::Greeting => 1,
            Self::Up => 2,
        }
    }

    const fn from_code(code: u8) -> Self {
        match code {
            2 => Self::Up,
            1 => Self::Greeting,
            _ => Self::Down,
        }
    }
}

/// What a node should have been asked while it could not be.
#[derive(Debug)]
pub(super) struct Missed {
    /// Devices whose announcement it may not have: their sessions there must drain.
    pub(super) routes: Routes,
    /// Deleted devices whose sessions there must close.
    pub(super) closes: HashSet<DeviceId>,
}

/// Devices with announcements a node may not have.
#[derive(Debug)]
pub(super) enum Routes {
    /// These.
    Some(HashSet<DeviceId>),
    /// Too many to name, or unknown (a node just met).
    All,
}

impl Default for Missed {
    fn default() -> Self {
        Self {
            routes: Routes::Some(HashSet::new()),
            closes: HashSet::new(),
        }
    }
}

impl Missed {
    fn route(&mut self, device: DeviceId) {
        if let Routes::Some(devices) = &mut self.routes {
            devices.insert(device);
            if devices.len() > MAX_ITEMS {
                self.routes = Routes::All;
            }
        }
    }

    fn merge(&mut self, earlier: Self) {
        match earlier.routes {
            Routes::All => self.routes = Routes::All,
            Routes::Some(devices) => devices.into_iter().for_each(|d| self.route(d)),
        }
        self.closes.extend(earlier.closes);
    }
}

enum Transport {
    Tokio(LinkClient),
    #[cfg(feature = "compio-links")]
    Compio(songbird_link::completion::Client),
}

pub(super) struct Peer {
    pub(super) id: u64,
    pub(super) address: Address,
    pub(super) directory: std::sync::atomic::AtomicBool,
    link: Transport,
    /// Written under `missed`, so "not up, note it" and "up, take the notes" exclude each other.
    state: AtomicU8,
    missed: Mutex<Missed>,
    /// Wakes the task that tends this peer.
    pub(super) failed: Notify,
    /// Whether the last list of members named it.
    pub(super) listed: watch::Sender<bool>,
}

impl std::fmt::Debug for Peer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Peer")
            .field("state", &self.state())
            .finish_non_exhaustive()
    }
}

impl Peer {
    pub(super) fn new(address: Address, tls: LinkTls, native: bool) -> Self {
        let link = if native {
            #[cfg(feature = "compio-links")]
            {
                Transport::Compio(songbird_link::completion::Client::new(
                    address.addr,
                    address.name.clone(),
                    tls,
                ))
            }
            #[cfg(not(feature = "compio-links"))]
            {
                Transport::Tokio(LinkClient::new(address.addr, &address.name, tls))
            }
        } else {
            Transport::Tokio(LinkClient::new(address.addr, &address.name, tls))
        };
        Self {
            id: address.id(),
            directory: false.into(),
            link,
            address,
            state: AtomicU8::new(State::Down.code()),
            // Sends made before this node knew the peer may have been for devices there.
            missed: Mutex::new(Missed {
                routes: Routes::All,
                closes: HashSet::new(),
            }),
            failed: Notify::default(),
            listed: watch::Sender::new(true),
        }
    }

    fn missed(&self) -> std::sync::MutexGuard<'_, Missed> {
        self.missed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn state(&self) -> State {
        State::from_code(self.state.load(Ordering::Acquire))
    }

    fn set(&self, state: State) {
        self.state.store(state.code(), Ordering::Release);
    }

    /// Takeovers go to it from here on; sends are still noted.
    pub(super) fn greet(&self) {
        let _missed = self.missed();
        self.set(State::Greeting);
    }

    /// Whether a device that just attached here must be told to it now. If not, the device is in
    /// the list of holdings read when it is greeted: the lock orders this after the attachment
    /// and [`Peer::greet`] before that read, so one of the two always sees the other.
    pub(super) fn wants_takeovers(&self) -> bool {
        let _missed = self.missed();
        self.state() != State::Down
    }

    /// Sends go to it from here on; answers what it missed until now.
    pub(super) fn raise(&self) -> Missed {
        let mut missed = self.missed();
        self.set(State::Up);
        std::mem::take(&mut missed)
    }

    /// It failed: nothing waits for it until it answers again.
    pub(super) fn lower(&self, untold: Missed) {
        let mut missed = self.missed();
        missed.merge(untold);
        self.set(State::Down);
        drop(missed);
        self.failed.notify_one();
    }

    /// Whether it is up; if not, notes that `device` may have an announcement waiting.
    pub(super) fn up_or_note(&self, device: &DeviceId) -> bool {
        if self.state() == State::Up {
            return true;
        }
        let mut missed = self.missed();
        // It may have come up since.
        let up = self.state() == State::Up;
        if !up {
            missed.route(*device);
        }
        up
    }

    /// An announcement for `device` got no answer.
    pub(super) fn missed_route(&self, device: &DeviceId) {
        let mut untold = Missed::default();
        untold.route(*device);
        self.lower(untold);
    }

    /// Notes that `device`'s session there must close, for when it answers again.
    pub(super) fn owe_close(&self, device: &DeviceId) {
        let mut missed = self.missed();
        // Deletions are rare; past the bound the session ends at its next authentication.
        if missed.closes.len() < MAX_ITEMS {
            missed.closes.insert(*device);
        }
    }

    /// Asks it; `None` if it did not answer in time. The caller decides what that means.
    pub(super) async fn ask(&self, request: &[u8], timeout: Duration) -> Option<Reply> {
        // The timeout covers connecting too.
        let answer = match &self.link {
            Transport::Tokio(link) => tokio::time::timeout(timeout, link.call(request, timeout))
                .await
                .ok()?
                .ok()?,
            #[cfg(feature = "compio-links")]
            Transport::Compio(link) => link.call(request, timeout).await?,
        };
        Reply::decode(&answer)
    }

    pub(super) async fn tell(&self, request: &Request, timeout: Duration) -> Option<Reply> {
        self.ask(&request.encode(), timeout).await
    }

    /// Drops the connection, so the next request opens a new one.
    pub(super) async fn hang_up(&self) {
        match &self.link {
            Transport::Tokio(link) => link.disconnect().await,
            #[cfg(feature = "compio-links")]
            Transport::Compio(link) => link.disconnect().await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(n: u32) -> DeviceId {
        let mut b = [0; 16];
        b[..4].copy_from_slice(&n.to_be_bytes());
        DeviceId::from_bytes(b)
    }

    #[test]
    fn missed_routes_are_named_until_there_are_too_many() {
        let mut m = Missed::default();
        let most = u32::try_from(MAX_ITEMS).unwrap();
        for n in 0..most {
            m.route(d(n));
            m.route(d(n));
        }
        assert!(matches!(&m.routes, Routes::Some(x) if x.len() == MAX_ITEMS));
        m.route(d(most));
        assert!(matches!(m.routes, Routes::All));
        let mut later = Missed::default();
        later.route(d(1));
        later.merge(m);
        assert!(matches!(later.routes, Routes::All));
    }
}
