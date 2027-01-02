//! Routing stored envelopes to the session holding a device.
//!
//! Routing is an optimisation over the mailbox, never a source of truth (invariant 2): a notification may be dropped at any point and the session recovers it from
//! the mailbox. That is what lets every queue here be bounded and every send non-blocking
//! (invariant 5: a slow client never slows anyone else).
//!
//! - [`Router::attach`] claims a device for a session, replacing (and signalling) any older
//!   session for it (invariant 4). Sessions attach **before** draining their mailbox, so an
//!   envelope stored during the drain is either fetched by it or routed live afterwards.
//! - [`Router::route`] hands a stored envelope to the device's session without blocking. If the
//!   session's inbox is full the notification is dropped and the session is marked lagged; it
//!   then drains from the mailbox.
//! - Ephemeral events go through a separate, smaller lane and are simply dropped when it is full.
//!
//! [`LocalRouter`] is process-local. Behind the same trait, several nodes reach each other's
//! sessions directly over node links ([`direct`]) or through Valkey pub/sub ([`valkey`]).
#![forbid(unsafe_code)]

pub mod conn {
    //! The self-healing Valkey connection, now shared from `songbird-valkey`.
    pub use songbird_valkey::conn::ValkeyConn;
}
pub mod direct;
pub mod valkey;

use std::future::{Future, ready};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use bytes::Bytes;
#[cfg(feature = "portable-inbox")]
use portable::{Notify, mpsc};
use songbird_types::DeviceId;
#[cfg(not(feature = "portable-inbox"))]
use tokio::sync::{Notify, mpsc};
#[cfg(feature = "portable-inbox")]
mod portable;

/// Single-consumer lane used by a delivery session.
pub type Lane<T> = mpsc::Receiver<T>;

/// A stored envelope, announced to the session that holds its device.
#[derive(Clone)]
pub struct Live {
    /// The envelope's per-device sequence number.
    pub seq: u64,
    /// The envelope (shared, never copied per recipient).
    pub envelope: Bytes,
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Live")
            .field("seq", &self.seq)
            .field("len", &self.envelope.len())
            .finish()
    }
}

/// Out-of-band signals from the router to a session. Lock-free flags plus one wake-up.
#[derive(Debug, Default)]
pub struct Signals {
    lagged: AtomicBool,
    replaced: AtomicBool,
    notify: Notify,
}

impl Signals {
    /// Whether at least one notification was dropped since the last call; clears the flag.
    pub fn take_lagged(&self) -> bool {
        self.lagged.swap(false, Ordering::AcqRel)
    }

    /// Whether a newer session took over this device.
    pub fn is_replaced(&self) -> bool {
        self.replaced.load(Ordering::Acquire)
    }

    /// Resolves after a signal was raised (or immediately if one is pending).
    pub async fn notified(&self) {
        self.notify.notified().await;
    }

    fn lag(&self) {
        self.lagged.store(true, Ordering::Release);
        self.notify.notify_one();
    }

    fn replace(&self) {
        self.replaced.store(true, Ordering::Release);
        self.notify.notify_one();
    }
}

/// The class of an event in the ephemeral lane. The server writes it in front of each
/// payload it routes, so the receiving session hands an attention event (a nudge, which passed
/// the attention budgets and blocks) to the client in its own frame, and an event a client sent
/// as an ordinary ephemeral can never pass for one. Clients never write it.
pub mod class {
    use bytes::{BufMut as _, Bytes, BytesMut};

    /// An ordinary ephemeral event (typing, presence).
    pub const EPHEMERAL: u8 = 0;
    /// An attention event.
    pub const ATTENTION: u8 = 1;

    /// `payload` with its class in front, for the lane.
    #[must_use]
    pub fn tag(class: u8, payload: &[u8]) -> Bytes {
        let mut b = BytesMut::with_capacity(1 + payload.len());
        b.put_u8(class);
        b.put_slice(payload);
        b.freeze()
    }

    /// The class and the payload of what the lane carried (`None`: nothing after the class).
    #[must_use]
    pub fn untag(b: &Bytes) -> Option<(u8, Bytes)> {
        let c = *b.first()?;
        let payload = b.slice(1..);
        (!payload.is_empty()).then_some((c, payload))
    }
}

/// Inbox sizes for one session.
#[derive(Debug, Clone, Copy)]
pub struct InboxSizes {
    /// Stored-envelope notifications.
    pub live: usize,
    /// Ephemeral events.
    pub ephemeral: usize,
}

/// The router's side of a session.
#[derive(Debug, Clone)]
struct Handle {
    opened: Opened,
    live: mpsc::Sender<Live>,
    ephemeral: mpsc::Sender<Bytes>,
    signals: Arc<Signals>,
}

/// The session's side: what it receives.
#[derive(Debug)]
pub struct Inbox {
    /// Identifies this attachment (for [`Router::detach`]).
    pub conn: u64,
    /// Stored-envelope notifications.
    pub live: mpsc::Receiver<Live>,
    /// Ephemeral events.
    pub ephemeral: mpsc::Receiver<Bytes>,
    /// Lag and replacement signals.
    pub signals: Arc<Signals>,
}

/// Result of routing one envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Routed {
    /// Queued for the device's session.
    Queued,
    /// The session's inbox was full: dropped, session marked lagged (it drains the mailbox).
    Lagged,
    /// No session holds the device: it is offline (a push job will be queued).
    Offline,
}

/// When a connection was opened, taken before its `Hello` is sent. A client answers a `Hello` it
/// has read, so a connection it made later was opened later, however late an older one's `Auth`
/// arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opened {
    /// This node's order: unique, and rising with each connection.
    order: u64,
    /// This node's clock, for comparing with other nodes.
    at_ms: u64,
}

impl Opened {
    /// Whether this connection is older than one another node opened at `other_ms`, by more than
    /// the nodes' clocks may differ.
    #[must_use]
    pub const fn newer_than_remote(self, other_ms: u64) -> bool {
        self.at_ms > other_ms.saturating_add(CLOCK_MARGIN_MS)
    }
}

/// How far apart two nodes' clocks may be before the order of a device's connections to them is
/// in doubt; in doubt, the one that authenticated last wins.
pub const CLOCK_MARGIN_MS: u64 = 2_000;

/// Routes notifications to sessions.
pub trait Router: Send + Sync + 'static {
    /// Notes that a connection opens now. Call it before `Hello`.
    fn open(&self) -> Opened;

    /// Claims `device` for the session of a connection opened at `opened`, and returns its inbox.
    /// Any older connection's session is signalled to close (invariant 4). When a newer
    /// connection already holds the device, that one stays and the returned inbox is itself
    /// signalled replaced: its `Auth` came late.
    fn attach_opened(
        &self,
        device: DeviceId,
        sizes: InboxSizes,
        opened: Opened,
    ) -> impl Future<Output = Inbox> + Send;

    /// [`Router::attach_opened`] for a connection opened now.
    fn attach(&self, device: DeviceId, sizes: InboxSizes) -> impl Future<Output = Inbox> + Send {
        self.attach_opened(device, sizes, self.open())
    }

    /// Releases `device` if attachment `conn` still holds it.
    fn detach(&self, device: &DeviceId, conn: u64) -> impl Future<Output = ()> + Send;

    /// Announces a stored envelope. Never blocks on the recipient.
    fn route(&self, device: &DeviceId, live: Live) -> impl Future<Output = Routed> + Send;

    /// Delivers an ephemeral event if the device is connected and its lane has room.
    fn route_ephemeral(
        &self,
        device: &DeviceId,
        payload: Bytes,
    ) -> impl Future<Output = Routed> + Send;

    /// Deliver independent best-effort events with bounded concurrency.
    fn route_batch(&self, events: Vec<(DeviceId, Bytes)>) -> impl Future<Output = usize> + Send {
        bounded_batch(self, events)
    }

    /// Closes the device's session wherever it is (the device was deleted).
    fn close_everywhere(&self, device: &DeviceId) -> impl Future<Output = ()> + Send;
}

async fn bounded_batch<R: Router + ?Sized>(router: &R, events: Vec<(DeviceId, Bytes)>) -> usize {
    use futures_util::{StreamExt as _, stream};
    stream::iter(events)
        .map(|(d, p)| async move { router.route_ephemeral(&d, p).await })
        .buffer_unordered(32)
        .filter(|r| ready(*r == Routed::Queued))
        .count()
        .await
}

/// A shared router is a router (several services in one process share one in tests).
impl<R: Router> Router for Arc<R> {
    fn open(&self) -> Opened {
        R::open(self)
    }

    fn attach_opened(
        &self,
        device: DeviceId,
        sizes: InboxSizes,
        opened: Opened,
    ) -> impl Future<Output = Inbox> + Send {
        R::attach_opened(self, device, sizes, opened)
    }

    fn detach(&self, device: &DeviceId, conn: u64) -> impl Future<Output = ()> + Send {
        R::detach(self, device, conn)
    }

    fn route(&self, device: &DeviceId, live: Live) -> impl Future<Output = Routed> + Send {
        R::route(self, device, live)
    }

    fn route_ephemeral(
        &self,
        device: &DeviceId,
        payload: Bytes,
    ) -> impl Future<Output = Routed> + Send {
        R::route_ephemeral(self, device, payload)
    }

    fn route_batch(&self, events: Vec<(DeviceId, Bytes)>) -> impl Future<Output = usize> + Send {
        R::route_batch(self, events)
    }

    fn close_everywhere(&self, device: &DeviceId) -> impl Future<Output = ()> + Send {
        R::close_everywhere(self, device)
    }
}

/// Routes within one process, across all its cores.
///
/// The device directory is a lock-free concurrent map (`papaya`, of papaya, scc and
/// dashmap the fastest and with the best p99 lookup from 4 to 16 threads; a `Mutex<HashMap>`
/// collapsed to 4.8 M operations/s with a 31 µs p99 at 16 threads). Routing reads the session's
/// handle under the map's guard and sends to its inbox without cloning it, so the hot path takes
/// no lock and touches no shared reference count.
#[derive(Debug, Default)]
pub struct LocalRouter {
    sessions: papaya::HashMap<DeviceId, Handle>,
    next_conn: AtomicU64,
}

impl LocalRouter {
    /// An empty router.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Devices currently attached.
    #[must_use]
    pub fn attached(&self) -> usize {
        self.sessions.len()
    }

    /// Whether a session holds `device` here.
    #[must_use]
    pub fn holds(&self, device: &DeviceId) -> bool {
        self.sessions.pin().contains_key(device)
    }

    /// Drops this node's session for `device` (a newer one connected on another node): it is
    /// signalled to close as replaced (invariant 4). Returns whether one was held.
    pub fn evict(&self, device: &DeviceId) -> bool {
        match self.sessions.pin().remove(device) {
            Some(h) => {
                h.signals.replace();
                true
            }
            None => false,
        }
    }

    /// Marks every session lagged so each drains its mailbox (after routing may have lost
    /// notifications, e.g. a Valkey reconnect).
    pub fn lag_all(&self) {
        for (_, h) in &self.sessions.pin() {
            h.signals.lag();
        }
    }

    /// Marks `device`'s session lagged, if it is here, so it drains its mailbox.
    pub fn lag(&self, device: &DeviceId) {
        if let Some(h) = self.sessions.pin().get(device) {
            h.signals.lag();
        }
    }

    /// Every device held here, and when its connection was opened.
    #[must_use]
    pub fn holdings(&self) -> Vec<direct::wire::Holding> {
        self.sessions
            .pin()
            .iter()
            .map(|(device, h)| direct::wire::Holding {
                device: *device,
                opened_ms: h.opened.at_ms,
            })
            .collect()
    }

    /// Whether a connection opened after `opened` holds `device` here.
    #[must_use]
    pub fn holds_newer(&self, device: &DeviceId, opened: Opened) -> bool {
        self.sessions
            .pin()
            .get(device)
            .is_some_and(|h| h.opened.order > opened.order)
    }

    /// Another node's connection for `device`, opened at `other_ms`, takes over, unless the one
    /// held here is surely newer: then it stays, and its opening time is answered so the caller
    /// can tell the other node.
    pub fn yield_to(&self, device: &DeviceId, other_ms: u64) -> Yielded {
        let map = self.sessions.pin();
        let kept = map.compute(*device, |held| match held {
            None => papaya::Operation::Abort(Yielded::Nothing),
            Some((_, h)) if h.opened.newer_than_remote(other_ms) => {
                papaya::Operation::Abort(Yielded::Kept(h.opened.at_ms))
            }
            Some(_) => papaya::Operation::Remove,
        });
        match kept {
            papaya::Compute::Removed(_, h) => {
                h.signals.replace();
                Yielded::Closed
            }
            papaya::Compute::Aborted(y) => y,
            _ => Yielded::Nothing,
        }
    }

    pub(crate) fn route_now(&self, device: &DeviceId, live: Live) -> Routed {
        let map = self.sessions.pin();
        match map.get(device) {
            None => Routed::Offline,
            Some(h) => match h.live.try_send(live) {
                Ok(()) => Routed::Queued,
                Err(mpsc::error::TrySendError::Full(_)) => {
                    h.signals.lag();
                    Routed::Lagged
                }
                // The session ended between lookup and send: it will detach; treat as offline.
                Err(_) => Routed::Offline,
            },
        }
    }

    pub(crate) fn route_ephemeral_now(&self, device: &DeviceId, payload: Bytes) -> Routed {
        let map = self.sessions.pin();
        match map.get(device) {
            None => Routed::Offline,
            Some(h) => match h.ephemeral.try_send(payload) {
                Ok(()) => Routed::Queued,
                // Ephemeral events are dropped first under pressure and never trigger a drain.
                Err(mpsc::error::TrySendError::Full(_)) => Routed::Lagged,
                Err(_) => Routed::Offline,
            },
        }
    }

    fn attach_now(&self, device: DeviceId, sizes: InboxSizes, opened: Opened) -> Inbox {
        let (live_tx, live) = mpsc::channel(sizes.live.max(1));
        let (eph_tx, ephemeral) = mpsc::channel(sizes.ephemeral.max(1));
        let signals = Arc::new(Signals::default());
        let handle = Handle {
            opened,
            live: live_tx,
            ephemeral: eph_tx,
            signals: Arc::clone(&signals),
        };
        let map = self.sessions.pin();
        let claim = map.compute(device, |held| match held {
            Some((_, h)) if h.opened.order > opened.order => papaya::Operation::Abort(()),
            _ => papaya::Operation::Insert(handle.clone()),
        });
        match claim {
            papaya::Compute::Updated { old: (_, h), .. } => h.signals.replace(),
            papaya::Compute::Aborted(()) => signals.replace(),
            _ => {}
        }
        Inbox {
            conn: opened.order,
            live,
            ephemeral,
            signals,
        }
    }
}

// Everything here completes synchronously; each method returns a ready future.
impl Router for LocalRouter {
    fn open(&self) -> Opened {
        Opened {
            order: self.next_conn.fetch_add(1, Ordering::Relaxed),
            at_ms: now_ms(),
        }
    }

    fn attach_opened(
        &self,
        device: DeviceId,
        sizes: InboxSizes,
        opened: Opened,
    ) -> impl Future<Output = Inbox> + Send {
        ready(self.attach_now(device, sizes, opened))
    }

    fn detach(&self, device: &DeviceId, conn: u64) -> impl Future<Output = ()> + Send {
        // Only this attachment's entry: a newer session for the device stays.
        let _ = self
            .sessions
            .pin()
            .remove_if(device, |_, h| h.opened.order == conn);
        ready(())
    }

    fn route(&self, device: &DeviceId, live: Live) -> impl Future<Output = Routed> + Send {
        ready(self.route_now(device, live))
    }

    fn route_ephemeral(
        &self,
        device: &DeviceId,
        payload: Bytes,
    ) -> impl Future<Output = Routed> + Send {
        ready(self.route_ephemeral_now(device, payload))
    }

    fn close_everywhere(&self, device: &DeviceId) -> impl Future<Output = ()> + Send {
        self.evict(device);
        ready(())
    }
}

/// What [`LocalRouter::yield_to`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Yielded {
    /// Nothing was held.
    Nothing,
    /// The session here closes.
    Closed,
    /// The session here is newer and stays; when it was opened, by this node's clock.
    Kept(u64),
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The router chosen at start-up from configuration.
#[derive(Debug)]
pub enum AnyRouter {
    /// One node (development, tests, a single server).
    Local(LocalRouter),
    /// Several nodes over Valkey; boxed, it is much larger than the local router.
    Valkey(Box<valkey::ValkeyRouter>),
    /// Several nodes over node links.
    Direct(direct::DirectRouter),
}

impl AnyRouter {
    /// Tells the other nodes this one stops, after its last session ended.
    pub async fn leave(&self) {
        match self {
            // Subscriptions end with the connection.
            Self::Local(_) | Self::Valkey(_) => {}
            Self::Direct(r) => r.leave().await,
        }
    }
}

impl Router for AnyRouter {
    async fn route_batch(&self, events: Vec<(DeviceId, Bytes)>) -> usize {
        match self {
            Self::Direct(r) => r.route_batch(events).await,
            _ => bounded_batch(self, events).await,
        }
    }

    fn open(&self) -> Opened {
        match self {
            Self::Local(r) => r.open(),
            Self::Valkey(r) => r.open(),
            Self::Direct(r) => r.open(),
        }
    }

    async fn attach_opened(&self, device: DeviceId, sizes: InboxSizes, opened: Opened) -> Inbox {
        match self {
            Self::Local(r) => r.attach_opened(device, sizes, opened).await,
            Self::Valkey(r) => r.attach_opened(device, sizes, opened).await,
            Self::Direct(r) => r.attach_opened(device, sizes, opened).await,
        }
    }

    async fn detach(&self, device: &DeviceId, conn: u64) {
        match self {
            Self::Local(r) => r.detach(device, conn).await,
            Self::Valkey(r) => r.detach(device, conn).await,
            Self::Direct(r) => r.detach(device, conn).await,
        }
    }

    async fn close_everywhere(&self, device: &DeviceId) {
        match self {
            Self::Local(r) => r.close_everywhere(device).await,
            Self::Valkey(r) => r.close_everywhere(device).await,
            Self::Direct(r) => r.close_everywhere(device).await,
        }
    }

    async fn route(&self, device: &DeviceId, live: Live) -> Routed {
        match self {
            Self::Local(r) => r.route(device, live).await,
            Self::Valkey(r) => r.route(device, live).await,
            Self::Direct(r) => r.route(device, live).await,
        }
    }

    async fn route_ephemeral(&self, device: &DeviceId, payload: Bytes) -> Routed {
        match self {
            Self::Local(r) => r.route_ephemeral(device, payload).await,
            Self::Valkey(r) => r.route_ephemeral(device, payload).await,
            Self::Direct(r) => r.route_ephemeral(device, payload).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: InboxSizes = InboxSizes {
        live: 2,
        ephemeral: 1,
    };

    fn d(b: u8) -> DeviceId {
        DeviceId::from_bytes([b; 16])
    }

    fn live(seq: u64) -> Live {
        Live {
            seq,
            envelope: Bytes::from_static(b"e"),
        }
    }

    #[tokio::test]
    async fn newer_attach_replaces_older() {
        let r = LocalRouter::new();
        let old = r.attach(d(1), SIZES).await;
        let new = r.attach(d(1), SIZES).await;
        assert!(old.signals.is_replaced());
        assert!(!new.signals.is_replaced());
        // The older session's detach must not remove the newer one.
        r.detach(&d(1), old.conn).await;
        assert_eq!(r.attached(), 1);
        r.detach(&d(1), new.conn).await;
        assert_eq!(r.attached(), 0);
    }

    #[tokio::test]
    async fn an_older_connection_that_authenticates_late_does_not_take_over() {
        let r = LocalRouter::new();
        let early = r.open();
        let newer = r.attach(d(1), SIZES).await;
        let late = r.attach_opened(d(1), SIZES, early).await;
        assert!(late.signals.is_replaced(), "the late one is told to close");
        assert!(!newer.signals.is_replaced());
        r.detach(&d(1), late.conn).await;
        assert_eq!(r.route(&d(1), live(1)).await, Routed::Queued);
        // A connection opened after both takes over as ever.
        let _third = r.attach(d(1), SIZES).await;
        assert!(newer.signals.is_replaced());
    }

    #[tokio::test]
    async fn another_nodes_connection_takes_over_unless_this_one_is_surely_newer() {
        let r = LocalRouter::new();
        assert_eq!(r.yield_to(&d(1), 0), Yielded::Nothing);
        let held = r.attach(d(1), SIZES).await;
        let Yielded::Kept(at) = r.yield_to(&d(1), 0) else {
            panic!("the other was opened long before");
        };
        assert!(!held.signals.is_replaced());
        // Within the margin the clocks decide nothing: the last to authenticate wins.
        assert_eq!(r.yield_to(&d(1), at - CLOCK_MARGIN_MS), Yielded::Closed);
        assert!(held.signals.is_replaced());
        assert_eq!(r.attached(), 0);
    }

    #[tokio::test]
    async fn full_inbox_drops_and_marks_lagged_without_blocking() {
        let r = LocalRouter::new();
        let mut inbox = r.attach(d(1), SIZES).await;
        assert_eq!(r.route(&d(1), live(1)).await, Routed::Queued);
        assert_eq!(r.route(&d(1), live(2)).await, Routed::Queued);
        assert_eq!(r.route(&d(1), live(3)).await, Routed::Lagged);
        assert!(inbox.signals.take_lagged());
        assert!(!inbox.signals.take_lagged(), "flag clears");
        assert_eq!(inbox.live.recv().await.unwrap().seq, 1);
        assert_eq!(r.route(&d(2), live(1)).await, Routed::Offline);
    }

    #[tokio::test]
    async fn ephemeral_lane_drops_when_full() {
        let r = LocalRouter::new();
        let inbox = r.attach(d(1), SIZES).await;
        let p = Bytes::from_static(b"typing");
        assert_eq!(r.route_ephemeral(&d(1), p.clone()).await, Routed::Queued);
        assert_eq!(r.route_ephemeral(&d(1), p).await, Routed::Lagged);
        assert!(
            !inbox.signals.take_lagged(),
            "ephemeral never triggers a drain"
        );
    }
}
