//! From a stored entry to the job queue: who is woken, when, and what the queue learns.
use super::{Ed25519KeyPair, Registry, SERVER, Stack, stack_with};
use aws_lc_rs::signature::KeyPair as _;
use songbird_accounts::private_log::{Change, Keys, Position};
use songbird_accounts::push_token::{Registration, open_wake, seal_wake, wake_context};
use songbird_api::client::unsigned_body;
use songbird_api::group_wake::{Dispatcher, GroupWaker, SPREAD};
use songbird_jobs::{Job, Outcome, Queue, QueueConfig, Stream, Work};
use songbird_proto::private_group::{Class, VERSION, rpc, statement};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::time::Instant;

const G: [u8; 16] = [0xb7; 16];
const READ: [u8; 16] = [33; 16];
const WINDOW: Duration = Duration::from_millis(2500);

fn signer(n: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[n; 32]).unwrap()
}

fn keys(read: [u8; 16]) -> Keys {
    let public = |n| signer(n).public_key().as_ref().try_into().unwrap();
    Keys {
        read: Keys::read_hash(&read),
        post: public(1),
        edit: public(2),
        add: public(3),
        members: public(4),
        ask: public(6),
        admin: public(5),
    }
}

fn message(class: Class, n: u8) -> Vec<u8> {
    let mut m = vec![0, 1, 0, 2, 16];
    m.extend(G);
    m.extend(0u64.to_be_bytes());
    m.push(class.content_type());
    if class == Class::Post {
        m.extend([34, VERSION, class.code()]);
        m.extend([42; 32]);
        m.extend([1, 1, 1, n]);
    } else {
        m.extend([2, VERSION, class.code(), 1, 1, 1, n]);
    }
    m
}

/// A job queue that can be cut off, with a database of its own.
struct Jobs {
    queue: Arc<Queue>,
    cut: Arc<AtomicBool>,
}

impl Jobs {
    async fn new(database: u8) -> Option<Self> {
        let url = super::env("SONGBIRD_TEST_VALKEY_JOBS")?;
        let (login, server) = url.rsplit_once('@').unwrap();
        let server = server.trim_end_matches('/').to_owned();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let cut = Arc::new(AtomicBool::new(false));
        let is_cut = Arc::clone(&cut);
        tokio::spawn(async move {
            while let Ok((mut a, _)) = listener.accept().await {
                if is_cut.load(Ordering::Relaxed) {
                    continue;
                }
                let (server, is_cut) = (server.clone(), Arc::clone(&is_cut));
                tokio::spawn(async move {
                    let mut b = tokio::net::TcpStream::connect(server).await.unwrap();
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut a, &mut b) => {}
                        () = async {
                            while !is_cut.load(Ordering::Relaxed) {
                                tokio::time::sleep(Duration::from_millis(20)).await;
                            }
                        } => {}
                    }
                });
            }
        });
        let client = redis::Client::open(format!("{login}@127.0.0.1:{port}/{database}")).unwrap();
        let mut c = client.get_multiplexed_async_connection().await.unwrap();
        let _: () = redis::cmd("FLUSHDB").query_async(&mut c).await.unwrap();
        let queue = Queue::connect(client, &[3; 32], QueueConfig::new("wake-test".into()))
            .await
            .unwrap();
        queue.ensure_groups(&[Stream::Push]).await.unwrap();
        Some(Self {
            queue: Arc::new(queue),
            cut,
        })
    }

    /// The jobs that start within `wait`.
    async fn within(&self, wait: Duration) -> Vec<Job> {
        let until = Instant::now() + wait;
        let mut jobs = Vec::new();
        while Instant::now() < until {
            let _ = self.queue.promote(Stream::Push).await;
            for d in self.queue.read(Stream::Push, 64).await.unwrap_or_default() {
                self.queue.finish(&d, Outcome::Done).await.unwrap();
                jobs.push(d.job);
            }
        }
        jobs
    }
}

struct Fixture {
    s: Stack,
    jobs: Jobs,
    stop: tokio::sync::watch::Sender<bool>,
    rx: Option<tokio::sync::mpsc::Receiver<[u8; 16]>>,
    seq: u64,
}

impl Fixture {
    async fn new(database: u8) -> Option<Self> {
        let jobs = Jobs::new(database).await?;
        let (waker, rx) = GroupWaker::new(songbird_send::PushMetrics::default());
        let s = stack_with(Some(waker)).await?;
        let read = keys(READ);
        s.app.registry.new_private_group(&G, &read).await.unwrap();
        Some(Self {
            s,
            jobs,
            stop: tokio::sync::watch::channel(false).0,
            rx: Some(rx),
            seq: 0,
        })
    }

    fn start(&mut self) -> tokio::task::JoinHandle<()> {
        let dispatcher = Arc::new(Dispatcher {
            registry: Arc::clone(&self.s.app.registry),
            queue: Arc::clone(&self.jobs.queue),
            metrics: songbird_send::PushMetrics::default(),
        });
        let rx = self.rx.take().unwrap();
        tokio::spawn(dispatcher.run(rx, WINDOW, self.stop.subscribe()))
    }

    async fn send(&self, body: Vec<u8>) -> u16 {
        unsigned_body(self.s.addr, SERVER, "POST", rpc::PATH, &[], body.into())
            .await
            .unwrap()
            .0
    }

    async fn register(&self, rev: u64, read: [u8; 16], phone: u8) {
        assert_eq!(self.register_status(rev, read, phone).await, 200);
    }

    async fn register_status(&self, rev: u64, read: [u8; 16], phone: u8) -> u16 {
        let reg = Registration::Fcm {
            token: format!("phone-{phone}"),
        };
        let a = seal_wake(&self.s.app.push_public, &wake_context(&G, rev), &reg).unwrap();
        let wire = rpc::wake(G, rev, &read, &a);
        let first = self.send(wire.clone()).await;
        assert_eq!(
            self.send(wire).await,
            first,
            "again, as after a lost answer"
        );
        first
    }

    async fn post(&mut self, notify: bool) {
        let body = message(Class::Post, u8::try_from(self.seq).unwrap());
        let sig = signer(1).sign(&statement(&G, 0, 0, self.seq + 1, Class::Post, &body));
        let slot = rpc::Slot {
            epoch: 0,
            rev: 0,
            seq: self.seq,
            notify,
        };
        let sig = sig.as_ref().try_into().unwrap();
        let wire = rpc::entry(rpc::POST, G, slot, sig, &body);
        assert_eq!(self.send(wire).await, 200);
        self.seq += 1;
    }

    async fn ask(&mut self) -> u16 {
        let body = message(Class::Ask, 1);
        let sig = signer(6).sign(&statement(&G, 0, 0, self.seq + 1, Class::Ask, &body));
        let slot = rpc::Slot {
            epoch: 0,
            rev: 0,
            seq: self.seq,
            notify: true,
        };
        let status = self
            .send(rpc::ask(G, slot, sig.as_ref().try_into().unwrap(), &body))
            .await;
        if status == 200 {
            self.seq += 1;
        }
        status
    }

    /// Someone joins: revision 1, read key [34; 16].
    async fn change(&self) {
        let body = message(Class::Add, 9);
        let change = Change {
            class: Class::Add,
            next: keys([34; 16]),
            body: &body,
        };
        let pos = Position {
            epoch: 0,
            rev: 0,
            seq: self.seq,
        };
        let sig = signer(3).sign(&change.statement(&G, pos).unwrap());
        let sig = sig.as_ref().try_into().unwrap();
        let registry: &Registry = &self.s.app.registry;
        registry
            .private_commit(&G, pos, &change, &sig, None)
            .await
            .unwrap();
    }

    /// The phones `jobs` wake at `rev`. No job tells the queue, or the push service, the group.
    fn phones(&self, rev: u64, jobs: &[Job]) -> Vec<String> {
        let mut phones: Vec<String> = jobs
            .iter()
            .map(|job| {
                let Work::Wake { bind, address } = &job.work else {
                    panic!("only group wake-ups")
                };
                assert!(!bind.windows(16).any(|w| w == G));
                assert!(!address.sealed().windows(16).any(|w| w == G));
                assert_eq!(*bind, wake_context(&G, rev));
                match open_wake(&self.s.push_private, bind, address.sealed()).unwrap() {
                    Registration::Fcm { token } => token,
                    _ => unreachable!(),
                }
            })
            .collect();
        phones.sort();
        phones
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn entries_worth_a_notice_wake_every_address_once_now_and_once_after_a_burst() {
    let Some(mut f) = Fixture::new(5).await else {
        return;
    };
    let task = f.start();
    for phone in [1, 2, 3] {
        f.register(0, READ, phone).await;
    }
    // A receipt, a reaction or an edit wakes nobody.
    f.post(false).await;
    assert!(f.jobs.within(SPREAD).await.is_empty());
    // A burst: one wake-up each at once, one each at its end.
    for _ in 0..8 {
        f.post(true).await;
    }
    let all = ["phone-1", "phone-2", "phone-3"];
    let first = f.jobs.within(SPREAD + Duration::from_millis(200)).await;
    assert_eq!(f.phones(0, &first), all);
    let second = f.jobs.within(WINDOW + SPREAD).await;
    assert_eq!(f.phones(0, &second), all);
    assert!(f.jobs.within(WINDOW).await.is_empty());

    // The queue is away: the wake-up waits for it instead of getting lost.
    f.jobs.cut.store(true, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(100)).await;
    f.post(true).await;
    tokio::time::sleep(WINDOW + Duration::from_millis(500)).await;
    f.jobs.cut.store(false, Ordering::Relaxed);
    let late = f.jobs.within(WINDOW * 2 + SPREAD * 2).await;
    assert_eq!(f.phones(0, &late), all);

    // A service that stops for an update sends what still waited for the burst's end.
    f.post(true).await;
    f.post(true).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    f.stop.send(true).unwrap();
    task.await.unwrap();
    let rest = f.jobs.within(SPREAD + Duration::from_millis(500)).await;
    assert_eq!(rest.len(), 6, "at once, and the rest of the burst");
}

/// Everyone in the group can write a request, so it wakes nobody and takes nothing from others.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn requests_wake_nobody_and_have_a_small_budget_of_their_own() {
    let Some(mut f) = Fixture::new(9).await else {
        return;
    };
    let task = f.start();
    f.register(0, READ, 1).await;
    let mut taken = 0;
    while f.ask().await == 200 {
        taken += 1;
        assert!(taken < 80, "there is no end to it");
    }
    assert!((60..80).contains(&taken), "{taken} at once");
    assert_eq!(f.ask().await, 429);
    assert!(f.jobs.within(SPREAD).await.is_empty());
    f.post(true).await;
    let woken = f.jobs.within(SPREAD + Duration::from_millis(200)).await;
    assert_eq!(f.phones(0, &woken), ["phone-1"]);
    f.stop.send(true).unwrap();
    task.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_member_change_wakes_every_address_a_last_time_even_across_a_restart() {
    let Some(mut f) = Fixture::new(6).await else {
        return;
    };
    for phone in [1, 2] {
        f.register(0, READ, phone).await;
    }
    // The service stops right after storing the change, and starts later.
    f.change().await;
    assert!(f.jobs.within(Duration::from_millis(300)).await.is_empty());
    f.jobs.cut.store(true, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let task = f.start();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(f.s.app.registry.last_wakes(8).await.unwrap().len(), 1);
    f.jobs.cut.store(false, Ordering::Relaxed);
    let last = f.jobs.within(Duration::from_secs(6)).await;
    let mut woken = f.phones(0, &last);
    woken.dedup();
    assert_eq!(woken, ["phone-1", "phone-2"]);
    assert!(f.s.app.registry.last_wakes(8).await.unwrap().is_empty());
    // One phone read the change and registered again; the other left the group.
    f.register(1, [34; 16], 2).await;
    let old = f.register_status(0, READ, 1).await;
    assert_eq!(old, 409, "the removed member's key registers nothing");
    let wakes = f.s.app.registry.private_wakes(&G).await.unwrap().unwrap();
    assert_eq!(wakes.addresses.len(), 1);
    f.stop.send(true).unwrap();
    task.await.unwrap();
}
