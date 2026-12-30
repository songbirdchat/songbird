#![allow(clippy::unwrap_used, reason = "tests")]
use super::*;
use crate::{DeliveryConfig, DeliveryMetrics, DeliverySettings, Directory, Pusher};
use bytes::Bytes;
use songbird_mailbox::memory::MemoryMailbox;
use songbird_mailbox::{NewEnvelope, Payload, StoreRequest};
use songbird_router::{InboxSizes, LocalRouter};
use tokio::sync::mpsc;
use tokio::time::Instant;

const SIZES: InboxSizes = InboxSizes {
    live: 8,
    ephemeral: 1,
};
/// The connection of every test began then.
const ATTACHED: u64 = 1_000_000;

fn settings() -> DeliverySettings {
    let text = "[common]\nenvironment = \"dev\"\n[delivery]\nlisten = \"127.0.0.1:0\"\nserver_name = \"test\"\n";
    let none = Vec::<(String, String)>::new();
    songbird_types::config::load_from_parts::<DeliveryConfig, _>(text, none, "SONGBIRD")
        .unwrap()
        .delivery
}

struct Node {
    shared: Shared<MemoryMailbox, LocalRouter>,
    woken: mpsc::Receiver<DeviceId>,
    device: DeviceId,
    stop: watch::Sender<bool>,
}

impl Node {
    fn new() -> Self {
        let (pusher, woken) = Pusher::new(songbird_send::PushMetrics::default());
        let shared = Shared::new(
            settings(),
            Directory::from_accounts([]),
            MemoryMailbox::new(10_000, 1),
            LocalRouter::new(),
            DeliveryMetrics::default(),
        )
        .with_push(pusher);
        Self {
            shared,
            woken,
            device: DeviceId::from_bytes([7; 16]),
            stop: watch::channel(false).0,
        }
    }

    async fn store(&self, envelope: Bytes) {
        self.shared
            .mailbox
            .store(StoreRequest {
                expires_after: None,
                idempotency_key: None,
                mls: None,
                payload: Payload::PerDevice(vec![NewEnvelope {
                    device: self.device,
                    envelope,
                }]),
            })
            .await
            .unwrap();
    }

    /// Something people see, taken in `after` ms into the connection.
    async fn message(&self, after: i64) {
        let stamp = Stamp {
            key_id: [1; 8],
            commitment: [2; 32],
            stamped_at_ms: ATTACHED.saturating_add_signed(after),
            tag: [3; 32],
        };
        self.store(stamp.prepend(b"message")).await;
    }

    async fn settle(&self, acked: u64) {
        let left = Left {
            device: self.device,
            acked,
            attached_at_ms: ATTACHED,
        };
        settle(&self.shared, left, self.stop.subscribe()).await;
    }

    fn wakes(&mut self) -> usize {
        std::iter::from_fn(|| self.woken.try_recv().ok())
            .inspect(|d| assert_eq!(*d, self.device))
            .count()
    }
}

#[tokio::test(start_paused = true)]
async fn mail_an_app_got_as_it_closed_wakes_its_phone_once() {
    let mut n = Node::new();
    n.message(10).await;
    n.message(20).await;
    let began = Instant::now();
    n.settle(0).await;
    assert_eq!(n.wakes(), 1);
    assert_eq!(began.elapsed(), BACK_WITHIN);
    assert_eq!(n.shared.metrics.handover_wakes.get(), 1);
}

#[tokio::test(start_paused = true)]
async fn what_was_confirmed_or_shows_nothing_wakes_nobody() {
    let mut n = Node::new();
    n.settle(0).await;
    n.message(10).await;
    n.settle(1).await;
    // A receipt carries no stamp.
    n.store(Bytes::from_static(b"receipt")).await;
    n.settle(1).await;
    // It came before the connection, and had its own wake-up.
    let mut before = Node::new();
    before.message(-60_000).await;
    before.settle(0).await;
    assert_eq!((n.wakes(), before.wakes()), (0, 0));
    // Something new behind both still counts.
    before.store(Bytes::from_static(b"receipt")).await;
    before.message(10).await;
    before.settle(0).await;
    assert_eq!(before.wakes(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_comes_back_is_left_alone_until_it_goes_again() {
    let mut n = Node::new();
    n.message(10).await;
    let mut back = n.shared.router.attach(n.device, SIZES).await;
    let (shared, device) = (&n.shared, n.device);
    let goes = async {
        // Offered again on the new connection, which drops the duplicate.
        assert_eq!(back.live.recv().await.unwrap().seq, 1);
        assert_eq!(back.live.recv().await.unwrap().seq, 1);
        shared.router.detach(&device, back.conn).await;
    };
    tokio::join!(n.settle(0), goes);
    assert_eq!(n.wakes(), 1, "gone again without confirming");
    // Back, and confirms this time.
    let mut n = Node::new();
    n.message(10).await;
    let mut back = n.shared.router.attach(n.device, SIZES).await;
    let shared = &n.shared;
    let confirms = async {
        back.live.recv().await.unwrap();
        shared.mailbox.ack_up_to(&device, 1).await.unwrap();
        shared.router.detach(&device, back.conn).await;
    };
    tokio::join!(n.settle(0), confirms);
    assert_eq!(n.wakes(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_stays_and_never_confirms_is_not_watched_for_ever() {
    let mut n = Node::new();
    n.message(10).await;
    let _back = n.shared.router.attach(n.device, SIZES).await;
    let began = Instant::now();
    n.settle(0).await;
    assert_eq!(n.wakes(), 0);
    assert_eq!(began.elapsed(), BACK_WITHIN * LOOKS);
}

#[tokio::test(start_paused = true)]
async fn a_stopping_node_decides_soon() {
    let mut n = Node::new();
    n.message(10).await;
    n.stop.send_replace(true);
    let began = Instant::now();
    n.settle(0).await;
    assert_eq!(n.wakes(), 1);
    assert_eq!(began.elapsed(), STOPPING);
    // Stopping while it waits.
    let stop = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        n.stop.send_replace(true);
    };
    n.stop.send_replace(false);
    let began = Instant::now();
    tokio::join!(n.settle(0), stop);
    assert_eq!(n.wakes(), 1);
    assert_eq!(began.elapsed(), STOPPING + Duration::from_secs(1));
}

#[tokio::test(start_paused = true)]
async fn without_wake_ups_nothing_waits() {
    let mut n = Node::new();
    n.shared.push = Pusher::disabled();
    n.message(10).await;
    let began = Instant::now();
    n.settle(0).await;
    assert_eq!(began.elapsed(), Duration::ZERO);
}
