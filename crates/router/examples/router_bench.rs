//! Cross-node routing: Valkey pub/sub against node links, three nodes in one process.
//!
//! ```sh
//! SONGBIRD_BENCH_VALKEY=redis://:pass@127.0.0.1:6379/ \
//!     cargo run --release -p songbird-router --example router_bench -- [valkey|direct]...
//! ```
//!
//! One node sends; the devices are attached to the other two. For each backend it prints, at
//! fixed rates, the time from `route` to the envelope in the device's inbox and to `route`'s
//! answer; the most sends per second with 256 in flight; and what a send to a device that is
//! offline and an attachment cost. Direct links use mutual TLS as in a deployment. Valkey is
//! spoken to in plain text here, which a deployment does not allow: its numbers are flattered.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::indexing_slicing,
    reason = "a benchmark"
)]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::{BufMut as _, Bytes, BytesMut};
use rcgen::{BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair};
use songbird_link::LinkTls;
use songbird_router::direct::{Address, DirectRouter, NodeConfig, members_key};
use songbird_router::valkey::{ValkeyRouter, ValkeyRouterConfig};
use songbird_router::{AnyRouter, InboxSizes, Live, Routed, Router as _};
use songbird_types::DeviceId;
use tokio::runtime::Runtime;

const DEVICES: usize = 10_000;
const ENVELOPE: usize = 1024;
const RATES: [u64; 3] = [1_000, 5_000, 20_000];
/// Reaches every device once in [`RATE_TIME`].
const WARM_UP_RATE: u64 = 2_500;
const RATE_TIME: Duration = Duration::from_secs(5);
const IN_FLIGHT: usize = 256;
const SATURATE_TIME: Duration = Duration::from_secs(5);
const ONE_AT_A_TIME: usize = 2_000;
const SIZES: InboxSizes = InboxSizes {
    live: 256,
    ephemeral: 16,
};

struct Bench {
    /// One runtime per node, as separate processes would have.
    runtimes: Vec<Runtime>,
    nodes: Vec<Arc<AnyRouter>>,
    start: Instant,
    /// Nanoseconds from `route` to the inbox.
    arrivals: Arc<Mutex<Vec<u64>>>,
    arrived: Arc<AtomicU64>,
    devices: Arc<Vec<DeviceId>>,
}

fn quantiles(mut ns: Vec<u64>) -> String {
    ns.sort_unstable();
    let at = |permille: usize| {
        let i = (ns.len() * permille / 1000).min(ns.len() - 1);
        Duration::from_nanos(ns[i]).as_secs_f64() * 1e3
    };
    format!(
        "p50 {:.3}  p99 {:.3}  p99.9 {:.3}  max {:.3} ms",
        at(500),
        at(990),
        at(999),
        at(1000)
    )
}

fn nanos(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap()
}

async fn valkey_node(url: &str, node_id: u64) -> AnyRouter {
    let cfg = ValkeyRouterConfig {
        url: url.to_owned(),
        tls_ca_pem: None,
        tls_client: None,
        cluster_secret: [7; 32],
        subscribers: 4,
        node_id,
    };
    AnyRouter::Valkey(Box::new(ValkeyRouter::connect(cfg).await.unwrap()))
}

struct Ca {
    pem: String,
    issuer: Issuer<'static, KeyPair>,
}

fn ca() -> Ca {
    let key = KeyPair::generate().unwrap();
    let mut p = CertificateParams::new(Vec::<String>::new()).unwrap();
    p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    let pem = p.self_signed(&key).unwrap().pem();
    Ca {
        pem,
        issuer: Issuer::new(p, key),
    }
}

async fn direct_node(url: &str, ca: &Ca, members: &str, host: usize) -> AnyRouter {
    let name = format!("delivery.{host}.songbird.internal");
    let key = KeyPair::generate().unwrap();
    let mut p = CertificateParams::new(vec![name.clone()]).unwrap();
    p.extended_key_usages = vec![
        ExtendedKeyUsagePurpose::ServerAuth,
        ExtendedKeyUsagePurpose::ClientAuth,
    ];
    let cert = p.signed_by(&key, &ca.issuer).unwrap().pem();
    let key = key.serialize_pem();
    let tls = LinkTls::from_pem(cert.as_bytes(), key.as_bytes(), ca.pem.as_bytes(), &name).unwrap();
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr: SocketAddr = free.local_addr().unwrap();
    drop(free);
    let cfg = NodeConfig {
        listen: addr,
        advertise: Address { name, addr },
        tls,
        senders: Vec::new(),
        members_key: members.to_owned(),
    };
    let valkey = redis::Client::open(url).unwrap();
    AnyRouter::Direct(DirectRouter::node(cfg, valkey).await.unwrap())
}

impl Bench {
    fn new(backend: &str, url: &str) -> Self {
        let runtimes: Vec<Runtime> = (0..3)
            .map(|_| {
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .unwrap()
            })
            .collect();
        let ca = ca();
        let members = members_key("bench", &DeviceId::random().unwrap().to_hex_unredacted());
        let nodes: Vec<Arc<AnyRouter>> = runtimes
            .iter()
            .enumerate()
            .map(|(i, rt)| {
                let id = u64::try_from(i).unwrap() + 1;
                Arc::new(rt.block_on(async {
                    match backend {
                        "valkey" => valkey_node(url, id).await,
                        _ => direct_node(url, &ca, &members, i).await,
                    }
                }))
            })
            .collect();
        // Every node knows every other.
        std::thread::sleep(Duration::from_secs(1));
        Self {
            runtimes,
            nodes,
            start: Instant::now(),
            arrivals: Arc::default(),
            arrived: Arc::default(),
            devices: Arc::new((0..DEVICES).map(|_| DeviceId::random().unwrap()).collect()),
        }
    }

    /// Attaches the devices to the second and third node; answers what each attachment took.
    fn attach(&self) -> Vec<u64> {
        let mut took = Vec::with_capacity(DEVICES);
        for (i, d) in self.devices.iter().enumerate() {
            let n = 1 + i % 2;
            let (router, start) = (Arc::clone(&self.nodes[n]), self.start);
            let (arrivals, arrived) = (Arc::clone(&self.arrivals), Arc::clone(&self.arrived));
            let d = *d;
            took.push(self.runtimes[n].block_on(async move {
                let begin = Instant::now();
                let mut inbox = router.attach(d, SIZES).await;
                let took = nanos(begin.elapsed());
                tokio::spawn(async move {
                    while let Some(l) = inbox.live.recv().await {
                        let sent = u64::from_be_bytes(l.envelope[..8].try_into().unwrap());
                        let ns = nanos(start.elapsed()) - sent;
                        arrivals.lock().unwrap().push(ns);
                        arrived.fetch_add(1, Ordering::Relaxed);
                    }
                });
                took
            }));
        }
        took
    }

    fn envelope(start: Instant) -> Bytes {
        let mut b = BytesMut::with_capacity(ENVELOPE);
        b.put_u64(nanos(start.elapsed()));
        b.resize(ENVELOPE, 7);
        b.freeze()
    }

    fn take_arrivals(&self) -> Vec<u64> {
        std::thread::sleep(Duration::from_millis(300));
        std::mem::take(&mut *self.arrivals.lock().unwrap())
    }

    /// Sends at a fixed rate whatever the answers do; answers what each `route` took.
    fn at_rate(&self, rate: u64) -> Vec<u64> {
        let answers: Arc<Mutex<Vec<u64>>> = Arc::default();
        self.runtimes[0].block_on(async {
            let mut tick = tokio::time::interval(Duration::from_millis(1));
            let begin = Instant::now();
            let mut sent = 0_u64;
            while begin.elapsed() < RATE_TIME {
                tick.tick().await;
                let due = nanos(begin.elapsed()) / 1000 * rate / 1_000_000;
                while sent < due {
                    let d = self.devices[usize::try_from(sent).unwrap() % DEVICES];
                    let (router, answers, start) =
                        (Arc::clone(&self.nodes[0]), Arc::clone(&answers), self.start);
                    tokio::spawn(async move {
                        let begin = Instant::now();
                        let envelope = Self::envelope(start);
                        let live = Live { seq: 1, envelope };
                        assert_eq!(router.route(&d, live).await, Routed::Queued);
                        answers.lock().unwrap().push(nanos(begin.elapsed()));
                    });
                    sent += 1;
                }
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        });
        std::mem::take(&mut *answers.lock().unwrap())
    }

    /// Sends as fast as `IN_FLIGHT` senders can; answers sends taken per second.
    fn saturate(&self) -> f64 {
        let next = Arc::new(AtomicUsize::new(0));
        let taken = Arc::new(AtomicU64::new(0));
        let begin = Instant::now();
        self.runtimes[0].block_on(async {
            let senders: Vec<_> = (0..IN_FLIGHT)
                .map(|_| {
                    let (router, devices) = (Arc::clone(&self.nodes[0]), Arc::clone(&self.devices));
                    let (next, taken) = (Arc::clone(&next), Arc::clone(&taken));
                    let start = self.start;
                    tokio::spawn(async move {
                        while begin.elapsed() < SATURATE_TIME {
                            let d = devices[next.fetch_add(1, Ordering::Relaxed) % DEVICES];
                            let envelope = Self::envelope(start);
                            let answer = router.route(&d, Live { seq: 1, envelope }).await;
                            assert_ne!(answer, Routed::Offline);
                            taken.fetch_add(1, Ordering::Relaxed);
                        }
                    })
                })
                .collect();
            for s in senders {
                s.await.unwrap();
            }
        });
        let count = u32::try_from(taken.load(Ordering::Relaxed)).unwrap();
        f64::from(count) / begin.elapsed().as_secs_f64()
    }

    fn offline(&self) -> Vec<u64> {
        self.runtimes[0].block_on(async {
            let mut took = Vec::with_capacity(ONE_AT_A_TIME);
            for _ in 0..ONE_AT_A_TIME {
                let d = DeviceId::random().unwrap();
                let envelope = Self::envelope(self.start);
                let begin = Instant::now();
                let routed = self.nodes[0].route(&d, Live { seq: 1, envelope }).await;
                took.push(nanos(begin.elapsed()));
                assert_eq!(routed, Routed::Offline);
            }
            took
        })
    }
}

fn main() {
    let url = std::env::var("SONGBIRD_BENCH_VALKEY").expect("SONGBIRD_BENCH_VALKEY");
    // nosemgrep: rust.lang.security.args.args
    let mut backends: Vec<String> = std::env::args().skip(1).collect();
    if backends.is_empty() {
        backends = vec!["valkey".to_owned(), "direct".to_owned()];
    }
    println!("3 nodes, {DEVICES} devices, {ENVELOPE}-byte envelopes");
    for backend in backends {
        let bench = Bench::new(&backend, &url);
        println!("{backend}: attach          {}", quantiles(bench.attach()));
        println!("{backend}: offline answer  {}", quantiles(bench.offline()));
        // Each device is found once before anything is timed.
        bench.at_rate(WARM_UP_RATE);
        bench.take_arrivals();
        for rate in RATES {
            let answers = bench.at_rate(rate);
            let arrivals = bench.take_arrivals();
            let sent = answers.len();
            println!("{backend}: {rate:>6}/s inbox   {}", quantiles(arrivals));
            println!(
                "{backend}: {rate:>6}/s answer  {}  ({sent} sent)",
                quantiles(answers)
            );
        }
        let before = bench.arrived.load(Ordering::Relaxed);
        let rate = bench.saturate();
        let arrivals = bench.take_arrivals();
        let arrived = bench.arrived.load(Ordering::Relaxed) - before;
        println!("{backend}: most {rate:.0}/s with {IN_FLIGHT} in flight ({arrived} arrived)");
        println!("{backend}:      inbox      {}", quantiles(arrivals));
        for rt in bench.runtimes {
            rt.shutdown_background();
        }
    }
}
