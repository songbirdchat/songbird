//! Cross-node routing without a broker: nodes ask each other over node links.
//!
//! - **Whoever holds the session answers.** A send looks for the device here, then on the node it
//!   was last found on, then on the remaining nodes. Durable delivery never relies on a
//!   lease. Sealed ephemeral batches can use a short-lived `FoundationDB` directory to group
//!   events by destination. Each owner checks its own live table before queuing anything.
//! - **Attached before drained.** A session attaches here, and every node confirms it gave the
//!   device up, before the session drains its mailbox: an envelope stored meanwhile is fetched by
//!   the drain or announced to the new session (invariants 2 and 4).
//! - **Nothing is forgotten, only late.** While a node does not answer nobody waits for it: this
//!   node notes which devices' announcements it may have missed. When it answers again it is told
//!   which devices are held here now, then to drain those it missed. A node met for the first
//!   time is told to drain everything, which covers sends made before this node knew of it.
//! - **Valkey only introduces nodes.** Members renew an entry in a set and read who else is in
//!   it. With Valkey gone, nodes that know each other keep routing.
//! - **Who may ask what.** Links are mutual TLS from the internal CA. Delivery nodes may ask
//!   everything; services that only send (`api.`) may announce, find and ask for a drain, and
//!   can neither close a session nor take a device over. Valkey sees no device and no traffic.
//!
//! `docs/RUNBOOKS/delivery.md` has the failure modes.

mod batch;
#[cfg(feature = "compio-links")]
mod completion;
#[cfg(feature = "fdb-owners")]
mod leases;
mod peer;
use futures_util::FutureExt as _;
pub mod wire;

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use arc_swap::ArcSwap;
use bytes::Bytes;
use futures_util::StreamExt as _;
use futures_util::stream::FuturesUnordered;
use songbird_link::{Admit, Handler, LinkStats, LinkTls};
use songbird_types::DeviceId;
use songbird_valkey::{ValkeyConn, members};
use tokio::sync::watch;

use self::peer::{Missed, Peer, Routes, State};
use self::wire::{Holding, MAX_ITEMS, Reply, Request};
use crate::{Inbox, InboxSizes, Live, LocalRouter, Opened, Routed, Router, Yielded};

/// Longest a send, or a connecting device, waits for one node. A node that takes longer counts as
/// down until it answers a ping.
const ASK_TIMEOUT: Duration = Duration::from_millis(500);
/// Longest a node that is being greeted may take per request.
const GREET_TIMEOUT: Duration = Duration::from_secs(3);
/// How often the members are read, and this node's entry renewed.
const REFRESH: Duration = Duration::from_millis(500);
/// An entry not renewed for this long lapses.
const MEMBER_TTL: Duration = Duration::from_secs(3);
/// An idle node is pinged this often, so a dead one is found before a send finds it.
const PING_EVERY: Duration = Duration::from_secs(2);
/// First and longest wait between two attempts to reach a node.
const RETRY: (Duration, Duration) = (Duration::from_millis(50), Duration::from_secs(1));
/// Longest start-up waits to have greeted the nodes that are up.
const MEET_TIMEOUT: Duration = Duration::from_secs(3);
/// With no idea where a device is, an envelope larger than this is not sent to every node: they
/// are asked first who has the device.
const ASK_FIRST_ABOVE: usize = 4 * 1024;
/// Most devices whose last known node is remembered; past it the memory starts over.
const MAX_HINTS: usize = 1 << 20;

/// Why the router could not start.
#[derive(Debug, thiserror::Error)]
pub enum DirectRouterError {
    /// Valkey refused or failed.
    #[error("valkey: {0}")]
    Valkey(String),
    /// The listener could not be bound.
    #[error("route listener: {0}")]
    Listen(#[from] std::io::Error),
}

impl From<redis::RedisError> for DirectRouterError {
    fn from(e: redis::RedisError) -> Self {
        // The kind only: the error may quote the URL, which holds credentials.
        Self::Valkey(format!("{:?}", e.kind()))
    }
}

/// Isolate discovery by mailbox, including when components contain delimiters.
#[must_use]
pub fn members_key(ns: &str, db: &str) -> String {
    format!(
        "songbird-surreal:{}:{}:routes",
        hex::encode(ns),
        hex::encode(db)
    )
}

/// A node's certificate name and where its route listener is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// `delivery.<host>.songbird.internal`.
    pub name: String,
    /// `host:port`.
    pub addr: SocketAddr,
}

impl Address {
    fn encode(&self) -> String {
        format!("{}|{}", self.name, self.addr)
    }

    /// `None` for anything but a delivery node at a usable address.
    fn decode(s: &str) -> Option<Self> {
        let (name, addr) = s.split_once('|')?;
        let addr: SocketAddr = addr.parse().ok()?;
        (name.starts_with("delivery.") && addr.port() != 0).then(|| Self {
            name: name.to_owned(),
            addr,
        })
    }

    fn id(&self) -> u64 {
        node_id(&self.encode())
    }
}

/// How a node names itself in a takeover: a hash of its member entry.
fn node_id(member: &str) -> u64 {
    aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, member.as_bytes())
        .as_ref()
        .first_chunk::<8>()
        .map_or(0, |b| u64::from_be_bytes(*b))
}

/// How a delivery node joins.
#[derive(Debug)]
pub struct NodeConfig {
    /// Where the route listener binds.
    pub listen: SocketAddr,
    /// This node, as the others reach it.
    pub advertise: Address,
    /// Its certificate, key and the internal CA.
    pub tls: LinkTls,
    /// Certificate-name prefixes of services that only send (`api.`).
    pub senders: Vec<String>,
    /// The members set in Valkey: the same on every node of a cluster.
    pub members_key: String,
}

/// Counters.
#[derive(Debug, Default)]
pub struct DirectRouterStats {
    /// Announcements and events another node's session took.
    pub routed: AtomicU64,
    /// Directory operations that failed.
    pub directory_errors: AtomicU64,
    /// Transient write failures seen by the ownership workers.
    pub directory_retries: AtomicU64,
    /// Queued and in-flight ownership updates.
    pub pending_leases: AtomicU64,
    /// Grouped inter-node deliveries.
    pub batches: AtomicU64,
    /// Device lookups performed in the ownership directory.
    pub lookups: AtomicU64,
    /// Requests a node did not answer in time.
    pub unanswered: AtomicU64,
    /// Requests from other nodes refused: malformed, or not theirs to make.
    pub refused: AtomicU64,
    /// Times a node was greeted, after meeting it or losing touch.
    pub greeted: AtomicU64,
    /// Sessions closed because the device connected on another node.
    pub evicted: AtomicU64,
}

/// What a kind of peer may ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rights {
    /// A delivery node: everything.
    Node,
    /// A service that only sends.
    Sender,
}

struct Inner {
    native: bool,
    next_batch: AtomicU64,
    #[cfg(feature = "fdb-owners")]
    leases: Option<leases::Leases>,
    local: LocalRouter,
    /// The other delivery nodes known. Read on every send, replaced when one comes or goes.
    peers: ArcSwap<Vec<Arc<Peer>>>,
    /// Where each device was last found.
    hints: papaya::HashMap<DeviceId, Arc<Peer>>,
    tls: LinkTls,
    /// This node's member entry; none for a service that only sends.
    me: Option<String>,
    stats: Arc<DirectRouterStats>,
}

/// Routes across nodes over node links; within the node through [`LocalRouter`].
pub struct DirectRouter {
    inner: Arc<Inner>,
    valkey: Option<Arc<ValkeyConn>>,
    #[cfg(feature = "compio-links")]
    finished: Option<flume::Receiver<()>>,
    members_key: Arc<str>,
    stop: watch::Sender<bool>,
}

impl std::fmt::Debug for DirectRouter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DirectRouter")
            .field("peers", &self.inner.peers.load().len())
            .finish_non_exhaustive()
    }
}

impl DirectRouter {
    /// Joins as a delivery node: listens, registers, and greets the nodes that are up. Its tasks
    /// run on the current runtime.
    ///
    /// # Errors
    /// [`DirectRouterError`]: the listener could not be bound, or Valkey is unreachable.
    pub async fn node(cfg: NodeConfig, valkey: redis::Client) -> Result<Self, DirectRouterError> {
        let listener = tokio::net::TcpListener::bind(cfg.listen).await?;
        let router = Self::new(
            cfg.tls.clone(),
            Some(cfg.advertise.encode()),
            &cfg.members_key,
            valkey,
        )
        .await?;
        let admit = std::iter::once(("delivery.".to_owned(), Rights::Node))
            .chain(
                cfg.senders
                    .into_iter()
                    .filter(|p| p != "delivery.")
                    .map(|p| (p, Rights::Sender)),
            )
            .map(|(prefix, rights)| Admit {
                prefix,
                handler: handler(&router.inner, rights),
            })
            .collect();
        tokio::spawn(songbird_link::serve_admitting(
            listener,
            cfg.tls,
            admit,
            Arc::new(LinkStats::default()),
            router.stop.subscribe(),
        ));
        router.join().await?;
        Ok(router)
    }

    /// A router that only sends (`api`): it holds no sessions and is no member;
    /// [`Router::attach`] on it must not be used.
    ///
    /// # Errors
    /// [`DirectRouterError::Valkey`]: Valkey is unreachable.
    pub async fn sender(
        tls: LinkTls,
        members_key: &str,
        valkey: redis::Client,
    ) -> Result<Self, DirectRouterError> {
        let router = Self::new(tls, None, members_key, valkey).await?;
        router.join().await?;
        Ok(router)
    }

    async fn new(
        tls: LinkTls,
        me: Option<String>,
        members_key: &str,
        valkey: redis::Client,
    ) -> Result<Self, DirectRouterError> {
        Ok(Self {
            inner: Arc::new(Inner {
                native: false,
                next_batch: AtomicU64::default(),
                #[cfg(feature = "fdb-owners")]
                leases: None,
                local: LocalRouter::new(),
                peers: ArcSwap::from_pointee(Vec::new()),
                hints: papaya::HashMap::new(),
                tls,
                me,
                stats: Arc::default(),
            }),
            valkey: Some(Arc::new(ValkeyConn::connect(valkey).await?)),
            #[cfg(feature = "compio-links")]
            finished: None,
            members_key: Arc::from(members_key),
            stop: watch::Sender::new(false),
        })
    }

    /// Reads the members (registering first, if this node is one), waits a moment to have greeted
    /// them, and keeps doing the former.
    async fn join(&self) -> Result<(), DirectRouterError> {
        let Some(conn) = &self.valkey else {
            return Ok(());
        };
        let listed = self.inner.read_members(conn, &self.members_key).await?;
        self.inner.meet(&listed, &self.stop);
        let peers = self.inner.peers.load_full();
        let met = async {
            while peers.iter().any(|p| p.state() != State::Up) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        // One that is down keeps nobody from starting: it is greeted when it answers.
        let _ = tokio::time::timeout(MEET_TIMEOUT, met).await;
        let (inner, valkey, key, stop) = (
            Arc::clone(&self.inner),
            Arc::clone(conn),
            Arc::clone(&self.members_key),
            self.stop.clone(),
        );
        tokio::spawn(async move {
            let mut stopped = stop.subscribe();
            let mut tick = tokio::time::interval(REFRESH);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    _ = tick.tick() => {}
                    _ = stopped.wait_for(|s| *s) => return,
                }
                // Valkey unreachable: the nodes known stay known.
                if let Ok(listed) = inner.read_members(&valkey, &key).await {
                    inner.meet(&listed, &stop);
                }
            }
        });
        Ok(())
    }

    /// Counters.
    #[must_use]
    pub fn stats(&self) -> Arc<DirectRouterStats> {
        Arc::clone(&self.inner.stats)
    }

    /// The other delivery nodes that answer.
    #[must_use]
    pub fn peers_up(&self) -> usize {
        let peers = self.inner.peers.load();
        peers.iter().filter(|p| p.state() == State::Up).count()
    }

    /// Leaves at a planned stop, after the last session ended, so the others stop asking at once.
    pub async fn leave(&self) {
        let _ = self.stop.send(true);
        #[cfg(feature = "compio-links")]
        if let Some(done) = &self.finished {
            let _ = done.recv_async().await;
        }
        if let (Some(me), Some(valkey)) = (&self.inner.me, &self.valkey) {
            // Best effort: the entry lapses by itself.
            let _ = members::leave(valkey, &self.members_key, me).await;
        }
    }
}

impl Drop for DirectRouter {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}

/// What asking one node about a device came to.
enum Asked {
    Took(Routed),
    Absent,
    Unanswered,
}

impl Inner {
    async fn read_members(
        &self,
        valkey: &ValkeyConn,
        key: &str,
    ) -> redis::RedisResult<Vec<String>> {
        match &self.me {
            Some(me) => members::beat(valkey, key, me, MEMBER_TTL)
                .await
                .map(|(_, listed)| listed),
            None => members::list(valkey, key).await,
        }
    }

    /// Takes in a list of members: new ones are met; ones no longer listed are let go once they
    /// stop answering, not before (Valkey losing its data disconnects nobody).
    fn meet(self: &Arc<Self>, listed: &[String], stop: &watch::Sender<bool>) {
        let known = self.peers.load_full();
        for p in known.iter() {
            let is_listed = listed.contains(&p.address.encode());
            p.listed.send_if_modified(|was| {
                let changed = *was != is_listed;
                *was = is_listed;
                changed
            });
        }
        let new: Vec<Arc<Peer>> = listed
            .iter()
            .filter(|m| Some(*m) != self.me.as_ref())
            .filter_map(|m| Address::decode(m))
            .filter(|a| known.iter().all(|p| p.address != *a))
            .map(|a| Arc::new(Peer::new(a, self.tls.clone(), self.native)))
            .collect();
        if new.is_empty() {
            return;
        }
        self.peers.rcu(|peers| {
            let mut next = Vec::clone(peers);
            next.extend(new.iter().cloned());
            next
        });
        for p in new {
            #[cfg(feature = "compio-links")]
            if self.native {
                compio::runtime::spawn(Arc::clone(self).tend(
                    p,
                    stop.subscribe(),
                    compio::time::sleep,
                ))
                .detach();
                continue;
            }
            tokio::spawn(Arc::clone(self).tend(p, stop.subscribe(), tokio::time::sleep));
        }
    }

    /// Keep a peer greeted until it is unlisted and no longer answers.
    async fn tend<F: Future<Output = ()>>(
        self: Arc<Self>,
        peer: Arc<Peer>,
        mut stop: watch::Receiver<bool>,
        sleep: impl Fn(Duration) -> F,
    ) {
        let mut wait = RETRY.0;
        let stopped = async {
            let _ = stop.wait_for(|s| *s).await;
        }
        .fuse();
        let mut stopped = std::pin::pin!(stopped);
        loop {
            let greeted = futures_util::select_biased! {
                ()=stopped=>return,
                g=self.greet(&peer).fuse()=>g,
            };
            if greeted {
                wait = RETRY.0;
                self.stats.greeted.fetch_add(1, Ordering::Relaxed);
                futures_util::select_biased! {
                    ()=stopped=>return,
                    ()=Self::watch(&peer,&sleep).fuse()=>{},
                }
            }
            peer.hang_up().await;
            if !*peer.listed.borrow() {
                break;
            }
            futures_util::select_biased! {
                ()=stopped=>return,
                ()=sleep(wait).fuse()=>{},
            }
            wait = (wait * 2).min(RETRY.1);
        }
        self.peers.rcu(|peers| {
            let mut next = Vec::clone(peers);
            next.retain(|p| !Arc::ptr_eq(p, &peer));
            next
        });
        self.hints.pin().retain(|_, p| !Arc::ptr_eq(p, &peer));
    }

    /// Returns when a node stopped answering.
    async fn watch<F: Future<Output = ()>>(peer: &Peer, sleep: &impl Fn(Duration) -> F) {
        while peer.state() == State::Up {
            let silent = futures_util::select_biased! {
                ()=peer.failed.notified().fuse()=>false,
                ()=sleep(PING_EVERY).fuse()=>true,
            };
            if silent && peer.tell(&Request::Ping, GREET_TIMEOUT).await != Some(Reply::Done) {
                peer.lower(Missed::default());
            }
        }
    }

    /// Brings a node up to date and into use; false if it stopped answering on the way.
    async fn greet(&self, peer: &Peer) -> bool {
        if peer.tell(&Request::Ping, GREET_TIMEOUT).await != Some(Reply::Done) {
            return false;
        }
        // From here connecting devices tell it themselves; the ones already here are listed.
        peer.directory.store(
            self.native && peer.tell(&Request::Directory, GREET_TIMEOUT).await == Some(Reply::Done),
            Ordering::Release,
        );
        peer.greet();
        for holdings in self.local.holdings().chunks(MAX_ITEMS) {
            let Some(closed) = self.take_over(peer, holdings, GREET_TIMEOUT).await else {
                peer.lower(Missed::default());
                return false;
            };
            // While the two could not talk, sends may have gone to the older sessions there.
            for d in &closed {
                self.local.lag(d);
            }
        }
        // From here sends ask it; what was sent before is what it missed.
        let missed = peer.raise();
        if self.tell_missed(peer, &missed).await {
            true
        } else {
            peer.lower(missed);
            false
        }
    }

    async fn tell_missed(&self, peer: &Peer, missed: &Missed) -> bool {
        let mut requests = Vec::new();
        match &missed.routes {
            Routes::All => requests.push(Request::LagAll),
            Routes::Some(d) if d.is_empty() => {}
            Routes::Some(d) => requests.push(Request::LagSome(d.iter().copied().collect())),
        }
        // Owed by delivery nodes only: a sender closes nothing.
        if !missed.closes.is_empty() {
            requests.push(Request::Close(missed.closes.iter().copied().collect()));
        }
        for r in requests {
            if peer.tell(&r, GREET_TIMEOUT).await != Some(Reply::Done) {
                return false;
            }
        }
        true
    }

    /// Tells a node which devices are held here; ones it holds by newer connections are given up
    /// here. Answers the devices whose older session it closed; `None` if it did not answer.
    async fn take_over(
        &self,
        peer: &Peer,
        holdings: &[Holding],
        timeout: Duration,
    ) -> Option<Vec<DeviceId>> {
        let Some(me) = &self.me else {
            return Some(Vec::new());
        };
        let request = Request::Takeover {
            origin: node_id(me),
            holdings: holdings.to_vec(),
        };
        let Some(Reply::Taken { kept, closed }) = peer.tell(&request, timeout).await else {
            return None;
        };
        for k in kept {
            if self.local.yield_to(&k.device, k.opened_ms) == Yielded::Closed {
                self.stats.evicted.fetch_add(1, Ordering::Relaxed);
            }
        }
        Some(closed)
    }

    fn remember(&self, device: DeviceId, peer: &Arc<Peer>) {
        let hints = self.hints.pin();
        if hints.get(&device).is_some_and(|p| Arc::ptr_eq(p, peer)) {
            return;
        }
        if hints.len() >= MAX_HINTS {
            hints.clear();
        }
        hints.insert(device, Arc::clone(peer));
    }

    /// Asks one node to take an announcement or event.
    async fn ask(&self, peer: &Arc<Peer>, device: &DeviceId, request: &[u8]) -> Asked {
        if !peer.up_or_note(device) {
            return Asked::Unanswered;
        }
        match peer.ask(request, ASK_TIMEOUT).await {
            Some(Reply::Queued) => Asked::Took(Routed::Queued),
            Some(Reply::Lagged) => Asked::Took(Routed::Lagged),
            Some(Reply::Absent) => Asked::Absent,
            _ => {
                self.stats.unanswered.fetch_add(1, Ordering::Relaxed);
                peer.missed_route(device);
                Asked::Unanswered
            }
        }
    }

    /// Asks `peers` at once; the first that has the device wins.
    async fn ask_each<'a>(
        &self,
        peers: impl Iterator<Item = &'a Arc<Peer>>,
        device: &DeviceId,
        request: &[u8],
    ) -> Option<(&'a Arc<Peer>, Routed)> {
        let mut asked: FuturesUnordered<_> = peers
            .map(|p| async move { (p, self.ask(p, device, request).await) })
            .collect();
        while let Some((peer, answer)) = asked.next().await {
            if let Asked::Took(routed) = answer {
                return Some((peer, routed));
            }
        }
        None
    }

    async fn route_away(&self, device: &DeviceId, request: Request) -> Routed {
        let bytes = request.encode();
        let hint = self.hints.pin().get(device).cloned();
        if let Some(peer) = &hint {
            match self.ask(peer, device, &bytes).await {
                Asked::Took(routed) => {
                    self.stats.routed.fetch_add(1, Ordering::Relaxed);
                    return routed;
                }
                Asked::Absent => {
                    let _ = self
                        .hints
                        .pin()
                        .remove_if(device, |_, p| Arc::ptr_eq(p, peer));
                }
                Asked::Unanswered => {}
            }
        }
        let peers = self.peers.load_full();
        let others = || {
            peers
                .iter()
                .filter(|p| hint.as_ref().is_none_or(|h| !Arc::ptr_eq(h, p)))
        };
        let found = if bytes.len() > ASK_FIRST_ABOVE && others().nth(1).is_some() {
            let find = Request::Find(*device).encode();
            match self.ask_each(others(), device, &find).await {
                None => None,
                Some((peer, _)) => match self.ask(peer, device, &bytes).await {
                    Asked::Took(routed) => Some((peer, routed)),
                    _ => None,
                },
            }
        } else {
            self.ask_each(others(), device, &bytes).await
        };
        let Some((peer, routed)) = found else {
            return Routed::Offline;
        };
        self.remember(*device, peer);
        self.stats.routed.fetch_add(1, Ordering::Relaxed);
        routed
    }

    /// Answers another node.
    fn serve(&self, raw: &Bytes, rights: Rights) -> Reply {
        let refused = || {
            self.stats.refused.fetch_add(1, Ordering::Relaxed);
            Reply::Refused
        };
        let taken = |routed| match routed {
            Routed::Queued => Reply::Queued,
            Routed::Lagged => Reply::Lagged,
            Routed::Offline => Reply::Absent,
        };
        match (Request::decode(raw), rights) {
            (Some(Request::Directory), _) => {
                if self.has_directory() {
                    Reply::Done
                } else {
                    Reply::Absent
                }
            }
            (Some(Request::Deliver(events)), Rights::Node) => {
                let mut n = 0;
                for (d, p) in events {
                    // A slow socket must not pin the entire peer frame.
                    if self
                        .local
                        .route_ephemeral_now(&d, Bytes::copy_from_slice(&p))
                        == Routed::Queued
                    {
                        n += 1;
                    }
                }
                Reply::Count(n)
            }
            (Some(Request::Distribute(_) | Request::Deliver(_)), _) => refused(),
            (Some(Request::Live(device, live)), _) => taken(self.local.route_now(&device, live)),
            (Some(Request::Ephemeral(device, payload)), _) => {
                taken(self.local.route_ephemeral_now(&device, payload))
            }
            (Some(Request::Find(device)), _) => taken(if self.local.holds(&device) {
                Routed::Queued
            } else {
                Routed::Offline
            }),
            (Some(Request::LagSome(devices)), _) => {
                for d in &devices {
                    self.local.lag(d);
                }
                Reply::Done
            }
            (Some(Request::LagAll), _) => {
                self.local.lag_all();
                Reply::Done
            }
            (Some(Request::Ping), _) => Reply::Done,
            (Some(Request::Takeover { origin, holdings }), Rights::Node) => {
                self.yield_all(origin, &holdings)
            }
            (Some(Request::Close(devices)), Rights::Node) => {
                for d in &devices {
                    self.local.evict(d);
                }
                Reply::Done
            }
            (Some(Request::Takeover { .. } | Request::Close(_)), Rights::Sender) | (None, _) => {
                refused()
            }
        }
    }

    /// Gives up the devices another node holds now, except those with a newer connection here.
    fn yield_all(&self, origin: u64, holdings: &[Holding]) -> Reply {
        let peers = self.peers.load();
        let from = peers.iter().find(|p| p.id == origin);
        let (mut kept, mut closed) = (Vec::new(), Vec::new());
        for h in holdings {
            match self.local.yield_to(&h.device, h.opened_ms) {
                Yielded::Kept(opened_ms) => {
                    kept.push(Holding {
                        device: h.device,
                        opened_ms,
                    });
                    continue;
                }
                Yielded::Closed => {
                    closed.push(h.device);
                    self.stats.evicted.fetch_add(1, Ordering::Relaxed);
                }
                Yielded::Nothing => {}
            }
            if let Some(peer) = from {
                self.remember(h.device, peer);
                #[cfg(feature = "fdb-owners")]
                if let Some(leases) = &self.leases {
                    leases.note(h.device, Some(origin), std::time::Instant::now());
                }
            }
        }
        Reply::Taken { kept, closed }
    }
}

fn handler(inner: &Arc<Inner>, rights: Rights) -> Handler {
    let inner = Arc::clone(inner);
    Arc::new(move |raw: Bytes| {
        if rights == Rights::Sender
            && inner.has_directory()
            && wire::is_distribution(&raw)
            && let Some(Request::Distribute(events)) = Request::decode(&raw)
        {
            let router = inner.clone();
            return Box::pin(async move {
                Reply::Count(u16::try_from(router.distribute(events).await).unwrap_or_default())
                    .encode()
            });
        }
        let reply = inner.serve(&raw, rights).encode();
        Box::pin(std::future::ready(reply))
    })
}

impl Router for DirectRouter {
    fn open(&self) -> Opened {
        self.inner.local.open()
    }

    async fn attach_opened(&self, device: DeviceId, sizes: InboxSizes, opened: Opened) -> Inbox {
        let inner = &self.inner;
        // Here first: from now on whoever asks this node finds the session.
        let inbox = inner.local.attach_opened(device, sizes, opened).await;
        // A newer connection is here already: this one closes, and nobody is told.
        if inbox.signals.is_replaced() {
            return inbox;
        }
        inner.hints.pin().remove(&device);
        let holding = [Holding {
            device,
            opened_ms: opened.at_ms,
        }];
        let peers = inner.peers.load_full();
        let mut told: FuturesUnordered<_> = peers
            .iter()
            // One that is down is told when it is greeted.
            .filter(|p| p.wants_takeovers())
            .map(|p| async {
                // What an older session there was handed, the drain that follows fetches.
                if inner.take_over(p, &holding, ASK_TIMEOUT).await.is_none() {
                    inner.stats.unanswered.fetch_add(1, Ordering::Relaxed);
                    p.lower(Missed::default());
                }
            })
            .collect();
        while told.next().await.is_some() {}
        #[cfg(feature = "fdb-owners")]
        if let Some(leases) = &inner.leases {
            leases.changed(inner, device, inbox.conn);
        }
        inbox
    }

    async fn detach(&self, device: &DeviceId, conn: u64) {
        self.inner.local.detach(device, conn).await;
        #[cfg(feature = "fdb-owners")]
        if let Some(leases) = &self.inner.leases {
            leases.changed(&self.inner, *device, conn);
        }
    }

    async fn route(&self, device: &DeviceId, live: Live) -> Routed {
        if self.inner.local.holds(device) {
            return self.inner.local.route_now(device, live);
        }
        self.inner
            .route_away(device, Request::Live(*device, live))
            .await
    }

    async fn route_ephemeral(&self, device: &DeviceId, payload: Bytes) -> Routed {
        if self.inner.local.holds(device) {
            return self.inner.local.route_ephemeral_now(device, payload);
        }
        self.inner
            .route_away(device, Request::Ephemeral(*device, payload))
            .await
    }

    async fn route_batch(&self, events: Vec<(DeviceId, Bytes)>) -> usize {
        if events.is_empty() {
            return 0;
        }
        // For a small audience a single bounded round on the existing
        // links is cheaper than an extra hop and directory lookup.
        if events.len() <= 8 && self.inner.peers.load().len() <= 4 {
            return crate::bounded_batch(self, events).await;
        }
        if self.inner.has_directory() {
            return self.inner.distribute(events).await;
        }
        if self.inner.me.is_none() && self.inner.native {
            let peers = self.inner.peers.load_full();
            let available: Vec<_> = peers
                .iter()
                .filter(|p| p.state() == State::Up && p.directory.load(Ordering::Acquire))
                .collect();
            let turn = self.inner.next_batch.fetch_add(1, Ordering::Relaxed);
            if let Some(peer) =
                available.get(usize::try_from(turn).unwrap_or(0) % available.len().max(1))
            {
                let request = Request::Distribute(events.clone()).encode();
                if !request.is_empty() {
                    match peer.ask(&request, Duration::from_secs(2)).await {
                        Some(Reply::Count(n)) => return usize::from(n),
                        Some(Reply::Refused) => {}
                        // Unknown delivery outcome. Do not duplicate an ephemeral event.
                        _ => return 0,
                    }
                }
            }
        }
        crate::bounded_batch(self, events).await
    }

    async fn close_everywhere(&self, device: &DeviceId) {
        let inner = &self.inner;
        inner.local.evict(device);
        inner.hints.pin().remove(device);
        let close = Request::Close(vec![*device]).encode();
        let peers = inner.peers.load_full();
        let mut told: FuturesUnordered<_> = peers
            .iter()
            .map(|p| async {
                if p.state() != State::Down && p.ask(&close, ASK_TIMEOUT).await == Some(Reply::Done)
                {
                    return;
                }
                p.owe_close(device);
                p.lower(Missed::default());
            })
            .collect();
        while told.next().await.is_some() {}
    }
}
