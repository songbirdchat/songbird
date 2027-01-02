//! The direct router: several nodes on loopback over real mutual TLS, introduced by a real
//! Valkey, each behind a proxy that can cut it off. Runs when `SONGBIRD_TEST_VALKEY` (a
//! `redis://` URL with credentials) is set; with `SONGBIRD_REQUIRE_VALKEY=1` a missing server
//! fails instead of skipping.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "tests"
)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bytes::Bytes;
use rcgen::{
    BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    PKCS_ECDSA_P256_SHA256,
};
use songbird_link::{LinkClient, LinkTls};
use songbird_router::direct::wire::{Reply, Request};
use songbird_router::direct::{Address, DirectRouter, NodeConfig};
use songbird_router::{Inbox, InboxSizes, Live, Routed, Router};
use songbird_types::DeviceId;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

const SIZES: InboxSizes = InboxSizes {
    live: 16,
    ephemeral: 4,
};
const SOON: Duration = Duration::from_secs(10);

/// One cluster: its own CA and members set, so tests run side by side.
struct Cluster {
    url: String,
    members_key: String,
    ca: String,
    issuer: Issuer<'static, KeyPair>,
}

impl Cluster {
    fn new() -> Option<Self> {
        let url = std::env::var("SONGBIRD_TEST_VALKEY").ok();
        assert!(
            url.is_some() || std::env::var("SONGBIRD_REQUIRE_VALKEY").is_err(),
            "SONGBIRD_REQUIRE_VALKEY is set but SONGBIRD_TEST_VALKEY is not"
        );
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let mut p = CertificateParams::new(Vec::<String>::new()).unwrap();
        p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        let ca = p.self_signed(&key).unwrap().pem();
        let test = DeviceId::random().unwrap().to_hex_unredacted();
        Some(Self {
            url: url?,
            members_key: format!("songbird:test-{test}:routes"),
            ca,
            issuer: Issuer::new(p, key),
        })
    }

    fn valkey(&self) -> redis::Client {
        redis::Client::open(self.url.as_str()).unwrap()
    }

    fn tls(&self, name: &str) -> LinkTls {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let mut p = CertificateParams::new(vec![name.to_owned()]).unwrap();
        p.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let cert = p.signed_by(&key, &self.issuer).unwrap();
        LinkTls::from_pem(
            cert.pem().as_bytes(),
            key.serialize_pem().as_bytes(),
            self.ca.as_bytes(),
            name,
        )
        .unwrap()
    }

    async fn node(&self, host: &str) -> Node {
        let listen = free_port().await;
        let (reachable, cut) = watch::channel(true);
        let addr = proxy(listen, cut).await;
        let name = format!("delivery.{host}.songbird.internal");
        let cfg = NodeConfig {
            listen,
            advertise: Address {
                name: name.clone(),
                addr,
            },
            tls: self.tls(&name),
            senders: vec!["api.".to_owned()],
            members_key: self.members_key.clone(),
        };
        #[cfg(feature = "compio-links")]
        let router = DirectRouter::compio_node(cfg, self.valkey()).await.unwrap();
        #[cfg(not(feature = "compio-links"))]
        let router = DirectRouter::node(cfg, self.valkey()).await.unwrap();
        Node {
            router: Arc::new(router),
            name,
            addr,
            reachable,
        }
    }

    async fn sender(&self) -> DirectRouter {
        let tls = self.tls("api.x.songbird.internal");
        DirectRouter::sender(tls, &self.members_key, self.valkey())
            .await
            .unwrap()
    }
}

struct Node {
    router: Arc<DirectRouter>,
    name: String,
    addr: SocketAddr,
    /// False: the others cannot reach it, on open connections either. It still reaches them.
    reachable: watch::Sender<bool>,
}

async fn free_port() -> SocketAddr {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    l.local_addr().unwrap()
}

/// Forwards to `to` while `up`; cutting it closes what is open and refuses what comes.
async fn proxy(to: SocketAddr, up: watch::Receiver<bool>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut from, _)) = listener.accept().await {
            let mut up = up.clone();
            tokio::spawn(async move {
                if !*up.borrow() {
                    return;
                }
                let Ok(mut dest) = TcpStream::connect(to).await else {
                    return;
                };
                let _ = from.set_nodelay(true);
                let _ = dest.set_nodelay(true);
                tokio::select! {
                    _ = tokio::io::copy_bidirectional(&mut from, &mut dest) => {}
                    _ = up.wait_for(|up| !*up) => {}
                }
            });
        }
    });
    addr
}

fn live(seq: u64, body: &'static [u8]) -> Live {
    Live {
        seq,
        envelope: Bytes::from_static(body),
    }
}

async fn eventually(what: &str, check: impl Fn() -> bool) {
    let start = Instant::now();
    while !check() {
        assert!(start.elapsed() < SOON, "never: {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn met(nodes: &[&Node]) {
    for n in nodes {
        eventually("the nodes met", || n.router.peers_up() == nodes.len() - 1).await;
    }
}

async fn next_live(inbox: &mut Inbox) -> Live {
    tokio::time::timeout(SOON, inbox.live.recv())
        .await
        .expect("nothing arrived")
        .unwrap()
}

/// Forgets the "drain everything" a node is told when it is first met.
async fn settled(nodes: &[&Node], inbox: &Inbox) {
    met(nodes).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    inbox.signals.take_lagged();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn routes_across_nodes_and_reports_offline() {
    let Some(cluster) = Cluster::new() else {
        return;
    };
    let (a, b) = (cluster.node("a").await, cluster.node("b").await);
    met(&[&a, &b]).await;
    let dev = DeviceId::random().unwrap();
    let mut inbox = b.router.attach(dev, SIZES).await;
    assert_eq!(
        a.router.route(&dev, live(7, b"sealed")).await,
        Routed::Queued
    );
    let got = next_live(&mut inbox).await;
    assert_eq!((got.seq, got.envelope.as_ref()), (7, b"sealed".as_slice()));
    let typing = Bytes::from_static(b"typing");
    assert_eq!(
        a.router.route_ephemeral(&dev, typing.clone()).await,
        Routed::Queued
    );
    assert_eq!(inbox.ephemeral.recv().await.unwrap(), typing);
    let nobody = DeviceId::random().unwrap();
    assert_eq!(
        a.router.route(&nobody, live(1, b"x")).await,
        Routed::Offline
    );
    // Gone the moment it detaches: there is nothing to unsubscribe.
    b.router.detach(&dev, inbox.conn).await;
    assert_eq!(a.router.route(&dev, live(8, b"y")).await, Routed::Offline);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_full_inbox_is_lagged_and_large_envelopes_arrive() {
    let Some(cluster) = Cluster::new() else {
        return;
    };
    let (a, b, c) = (
        cluster.node("a").await,
        cluster.node("b").await,
        cluster.node("c").await,
    );
    met(&[&a, &b, &c]).await;
    let dev = DeviceId::random().unwrap();
    let mut inbox = b.router.attach(dev, SIZES).await;
    settled(&[&a, &b, &c], &inbox).await;
    // Too large to send to every node: whoever has the device is found first.
    let envelope = Bytes::from(vec![7; 200_000]);
    let large = Live {
        seq: 1,
        envelope: envelope.clone(),
    };
    assert_eq!(a.router.route(&dev, large).await, Routed::Queued);
    assert_eq!(next_live(&mut inbox).await.envelope, envelope);
    for seq in 2..18 {
        assert_eq!(a.router.route(&dev, live(seq, b"x")).await, Routed::Queued);
    }
    assert!(!inbox.signals.take_lagged());
    assert_eq!(a.router.route(&dev, live(18, b"x")).await, Routed::Lagged);
    assert!(inbox.signals.take_lagged());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_connection_on_another_node_has_replaced_the_old_one_when_it_attaches() {
    let Some(cluster) = Cluster::new() else {
        return;
    };
    let (a, b, c) = (
        cluster.node("a").await,
        cluster.node("b").await,
        cluster.node("c").await,
    );
    met(&[&a, &b, &c]).await;
    let dev = DeviceId::random().unwrap();
    let old = b.router.attach(dev, SIZES).await;
    // C now knows the device as B's.
    assert_eq!(c.router.route(&dev, live(1, b"old")).await, Routed::Queued);
    let mut new = a.router.attach(dev, SIZES).await;
    // No waiting: it was replaced before the new session drains (invariant 4).
    assert!(old.signals.is_replaced());
    assert_eq!(b.router.stats().evicted.load(Ordering::Relaxed), 1);
    assert_eq!(c.router.route(&dev, live(2, b"new")).await, Routed::Queued);
    assert_eq!(next_live(&mut new).await.seq, 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_older_connection_on_another_node_gives_way_to_the_newer_one() {
    let Some(cluster) = Cluster::new() else {
        return;
    };
    let (a, b) = (cluster.node("a").await, cluster.node("b").await);
    met(&[&a, &b]).await;
    let dev = DeviceId::random().unwrap();
    let early = b.router.open();
    // Past the margin within which two nodes' clocks can't be told apart.
    let margin = songbird_router::CLOCK_MARGIN_MS + 100;
    tokio::time::sleep(Duration::from_millis(margin)).await;
    let mut newer = a.router.attach(dev, SIZES).await;
    let late = b.router.attach_opened(dev, SIZES, early).await;
    assert!(late.signals.is_replaced());
    b.router.detach(&dev, late.conn).await;
    assert!(!newer.signals.is_replaced(), "the newer one stays");
    assert_eq!(b.router.route(&dev, live(1, b"x")).await, Routed::Queued);
    assert_eq!(next_live(&mut newer).await.seq, 1);
}

/// What a node could not be told while it was cut off, it is told when it is back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_node_that_was_cut_off_drains_what_it_missed_and_holds_nobody_up() {
    let Some(cluster) = Cluster::new() else {
        return;
    };
    let (a, b) = (cluster.node("a").await, cluster.node("b").await);
    met(&[&a, &b]).await;
    let (dev, other) = (DeviceId::random().unwrap(), DeviceId::random().unwrap());
    let inbox = b.router.attach(dev, SIZES).await;
    let untouched = b.router.attach(other, SIZES).await;
    settled(&[&a, &b], &inbox).await;
    untouched.signals.take_lagged();
    b.reachable.send(false).unwrap();
    assert_eq!(a.router.route(&dev, live(1, b"x")).await, Routed::Offline);
    // Known to be down: nobody waits for it any more.
    let start = Instant::now();
    for seq in 2..102 {
        assert_eq!(a.router.route(&dev, live(seq, b"x")).await, Routed::Offline);
    }
    assert!(start.elapsed() < Duration::from_millis(400));
    assert!(!inbox.signals.take_lagged());
    b.reachable.send(true).unwrap();
    eventually("the session drains", || inbox.signals.take_lagged()).await;
    met(&[&a, &b]).await;
    assert!(
        !untouched.signals.take_lagged(),
        "a device nobody wrote to drained"
    );
    assert_eq!(a.router.route(&dev, live(102, b"x")).await, Routed::Queued);
}

/// A device that moved while its old node was cut off: the old session closes when the node is
/// back, and the new one drains, since sends may have gone to the old one meanwhile.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_left_on_a_cut_off_node_closes_and_the_new_one_drains() {
    let Some(cluster) = Cluster::new() else {
        return;
    };
    let (a, b) = (cluster.node("a").await, cluster.node("b").await);
    met(&[&a, &b]).await;
    let dev = DeviceId::random().unwrap();
    let old = b.router.attach(dev, SIZES).await;
    settled(&[&a, &b], &old).await;
    b.reachable.send(false).unwrap();
    let new = a.router.attach(dev, SIZES).await;
    assert!(!old.signals.is_replaced(), "it could not be told");
    // The drain a session does when it attaches is behind it.
    new.signals.take_lagged();
    b.reachable.send(true).unwrap();
    eventually("the old session closes", || old.signals.is_replaced()).await;
    eventually("the new session drains", || new.signals.take_lagged()).await;
    assert!(!new.signals.is_replaced());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deleted_device_is_closed_everywhere_and_later_where_it_could_not_be() {
    let Some(cluster) = Cluster::new() else {
        return;
    };
    let (a, b, c) = (
        cluster.node("a").await,
        cluster.node("b").await,
        cluster.node("c").await,
    );
    met(&[&a, &b, &c]).await;
    let (one, two) = (DeviceId::random().unwrap(), DeviceId::random().unwrap());
    let on_b = b.router.attach(one, SIZES).await;
    a.router.close_everywhere(&one).await;
    assert!(on_b.signals.is_replaced());
    let on_c = c.router.attach(two, SIZES).await;
    c.reachable.send(false).unwrap();
    a.router.close_everywhere(&two).await;
    assert!(!on_c.signals.is_replaced());
    c.reachable.send(true).unwrap();
    eventually("the owed close arrives", || on_c.signals.is_replaced()).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_service_that_only_sends_reaches_devices_and_can_take_none() {
    let Some(cluster) = Cluster::new() else {
        return;
    };
    let (a, b) = (cluster.node("a").await, cluster.node("b").await);
    met(&[&a, &b]).await;
    let dev = DeviceId::random().unwrap();
    let mut inbox = b.router.attach(dev, SIZES).await;
    let api = cluster.sender().await;
    assert_eq!(api.route(&dev, live(1, b"x")).await, Routed::Queued);
    assert_eq!(next_live(&mut inbox).await.seq, 1);
    // It is no member, so nobody routes to it.
    assert_eq!(a.router.peers_up(), 1);
    let link = LinkClient::new(b.addr, &b.name, cluster.tls("api.x.songbird.internal"));
    let takeover = Request::Takeover {
        origin: 1,
        holdings: vec![songbird_router::direct::wire::Holding {
            device: dev,
            opened_ms: u64::MAX,
        }],
    };
    for request in [takeover, Request::Close(vec![dev])] {
        let answer = link.call(&request.encode(), SOON).await.unwrap();
        assert_eq!(Reply::decode(&answer), Some(Reply::Refused));
    }
    assert!(!inbox.signals.is_replaced());
    assert_eq!(b.router.stats().refused.load(Ordering::Relaxed), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nodes_that_know_each_other_need_no_valkey() {
    let Some(cluster) = Cluster::new() else {
        return;
    };
    let (a, b) = (cluster.node("a").await, cluster.node("b").await);
    met(&[&a, &b]).await;
    let dev = DeviceId::random().unwrap();
    let mut inbox = b.router.attach(dev, SIZES).await;
    // Valkey answers, and has lost everything; keep it so past several refreshes.
    // (A connection that heals: another suite may be dropping every client's.)
    let valkey = songbird_router::conn::ValkeyConn::connect(cluster.valkey())
        .await
        .unwrap();
    for seq in 0..100 {
        let _: redis::RedisResult<i64> = valkey
            .query(redis::cmd("DEL").arg(&cluster.members_key))
            .await;
        assert_eq!(a.router.route(&dev, live(seq, b"x")).await, Routed::Queued);
        assert_eq!(next_live(&mut inbox).await.seq, seq);
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stopped_node_is_let_go_and_a_new_one_is_met() {
    let Some(cluster) = Cluster::new() else {
        return;
    };
    let (a, b) = (cluster.node("a").await, cluster.node("b").await);
    met(&[&a, &b]).await;
    b.router.leave().await;
    b.reachable.send(false).unwrap();
    eventually("the stopped node is let go", || a.router.peers_up() == 0).await;
    let c = cluster.node("c").await;
    // It met A before it was ready, so it takes no device A does not hear of.
    assert_eq!(c.router.peers_up(), 1);
    met(&[&a, &c]).await;
}

/// The property everything above serves: whatever a device's connections do, the session it ends
/// up with has seen every envelope, announced or drained (invariant 2).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_device_that_keeps_moving_misses_nothing() {
    let Some(cluster) = Cluster::new() else {
        return;
    };
    let nodes = [
        cluster.node("a").await,
        cluster.node("b").await,
        cluster.node("c").await,
    ];
    met(&[&nodes[0], &nodes[1], &nodes[2]]).await;
    let dev = DeviceId::random().unwrap();
    // The mailbox: every sequence number up to this one is stored.
    let stored = Arc::new(AtomicU64::new(0));
    let (done, stop) = watch::channel(false);
    let sending: Vec<_> = nodes
        .iter()
        .map(|n| {
            let (router, stored, stop) = (Arc::clone(&n.router), Arc::clone(&stored), stop.clone());
            tokio::spawn(async move {
                while !*stop.borrow() {
                    // Stored before it is announced (invariant 1).
                    let seq = stored.fetch_add(1, Ordering::SeqCst) + 1;
                    router.route(&dev, live(seq, b"x")).await;
                    tokio::time::sleep(Duration::from_micros(300)).await;
                }
            })
        })
        .collect();
    let mut session = nodes[0].router.attach(dev, SIZES).await;
    let mut seen = 0;
    let mut cut = 0;
    for hop in 1..240_usize {
        // Now and then a node is cut off for a moment.
        if hop % 40 == 0 {
            nodes[cut].reachable.send(true).unwrap();
            cut = (cut + 1) % 3;
            nodes[cut].reachable.send(false).unwrap();
        }
        let next = nodes[hop % 3].router.attach(dev, SIZES).await;
        session = next;
        seen = stored.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(u64::try_from(hop % 7).unwrap())).await;
    }
    nodes[cut].reachable.send(true).unwrap();
    met(&[&nodes[0], &nodes[1], &nodes[2]]).await;
    done.send(true).unwrap();
    for s in sending {
        s.await.unwrap();
    }
    let last = stored.load(Ordering::SeqCst);
    // The session: announcements in order extend what it has seen, a gap or a lag drains.
    let start = Instant::now();
    while seen < last {
        assert!(start.elapsed() < SOON, "saw {seen} of {last}");
        if session.signals.take_lagged() {
            seen = stored.load(Ordering::SeqCst);
        }
        while let Ok(l) = session.live.try_recv() {
            if l.seq > seen + 1 {
                seen = stored.load(Ordering::SeqCst);
            } else {
                seen = seen.max(l.seq);
            }
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(!session.signals.is_replaced(), "the last session stays");
    assert!(last > 100, "the senders sent");
}
