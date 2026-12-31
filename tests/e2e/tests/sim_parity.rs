//! The simulator against what it simulates: the same faults through the real delivery
//! service, the real client and the app's real `SQLCipher` store, compared by what happened, not
//! by timing.
//!
//! The mailbox here is `MemoryMailbox` unless `SONGBIRD_TEST_SURREALDB`
//! is set, as in `invariants.rs`: in memory, these tests say nothing about durability.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "tests"
)]

use std::collections::BTreeSet;
use std::future::poll_fn;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use bytes::Bytes;
use futures_core::Stream as _;
use futures_sink::Sink as _;
use sockudo_ws::client::WebSocketClient;
use sockudo_ws::{Http1, Message, WebSocketStream};
use songbird_app_core::store::{MessageRow, Status as StoreStatus, Store};
use songbird_client::{Event, ResumeState, State};
use songbird_content::state::status::{Level, Outgoing, Status};
use songbird_e2e::{SERVER_NAME, TestServer, key, next_event, start_with, test_mailbox, to};
use songbird_mailbox::{AnyMailbox, Mailbox, MailboxError, StoreOutcome, StoreRequest, Stored};
use songbird_proto::frame::SendStatus;
use songbird_proto::{ClientFrame, CloseCode, Limits, ServerFrame, control};
use songbird_sim_core::engine::settings;
use songbird_sim_core::{Kind, Run, Scenario};
use songbird_types::DeviceId;
use tokio::net::TcpStream;

/// The configured mailbox, losing the next `drop_acks` acknowledgements before they apply: the
/// simulator's `before_mailbox_ack_apply`.
struct LosesAcks {
    inner: AnyMailbox,
    drop_acks: AtomicU32,
    lost: AtomicU32,
}

impl Mailbox for LosesAcks {
    async fn store(&self, req: StoreRequest) -> Result<StoreOutcome, MailboxError> {
        self.inner.store(req).await
    }
    async fn fetch_after(
        &self,
        d: &DeviceId,
        after: u64,
        limit: usize,
    ) -> Result<Vec<Stored>, MailboxError> {
        self.inner.fetch_after(d, after, limit).await
    }
    async fn ack_up_to(&self, d: &DeviceId, up_to: u64) -> Result<(), MailboxError> {
        let take = self
            .drop_acks
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
        if take.is_ok() {
            self.lost.fetch_add(1, Ordering::SeqCst);
            return Ok(());
        }
        self.inner.ack_up_to(d, up_to).await
    }
    async fn expire_older_than(&self, age: Duration) -> Result<u64, MailboxError> {
        self.inner.expire_older_than(age).await
    }
    async fn store_generation(&self) -> Result<u64, MailboxError> {
        self.inner.store_generation().await
    }
    async fn count_pending(&self, d: &DeviceId) -> Result<u64, MailboxError> {
        self.inner.count_pending(d).await
    }
    async fn forget(&self, d: &[DeviceId]) -> Result<(), MailboxError> {
        self.inner.forget(d).await
    }
    async fn knows(&self, d: &DeviceId) -> Result<bool, MailboxError> {
        self.inner.knows(d).await
    }
}

/// What a lost ACK led to, however it was observed.
#[derive(Debug, PartialEq, Eq)]
struct Seen {
    acks_lost: u64,
    offers: u64,
    handed_to_the_app: u64,
    bubbles: u64,
    copies_dropped: u64,
    left_in_the_mailbox: u64,
}

fn message(id: &[u8]) -> MessageRow {
    MessageRow {
        edit_revision: 0,
        chat: [1; 16],
        author: [2; 16],
        id: id.try_into().unwrap(),
        sent_ms: 1,
        stored_ms: 2,
        text: String::new(),
        content: Vec::new(),
        status: StoreStatus::Delivered,
    }
}

/// Mara sends one message to an offline device; it connects, saves, and its ACK is lost with its
/// connection; then it comes back as its platform does.
async fn native(restarts_client: bool) -> Seen {
    let s = start_with(
        LosesAcks {
            inner: test_mailbox().await,
            drop_acks: AtomicU32::new(1),
            lost: AtomicU32::new(0),
        },
        2,
        |_| {},
    )
    .await;
    let (mara, _m) = s.connect(0).await;
    let id = key();
    let sent = mara
        .send(key(), vec![to(s.device(1), id.to_vec())])
        .await
        .unwrap();
    assert_eq!(sent, SendStatus::Accepted);

    // The app's real encrypted store: what makes a second copy invisible.
    let mut store = Store::memory(&[7; 32]).unwrap();
    let (mut handed, mut bubbles, mut copies) = (0, 0, 0);
    let mut save = |env: &Bytes| {
        handed += 1;
        if store.insert_message(&message(env), true).unwrap() {
            bubbles += 1;
        } else {
            copies += 1;
        }
    };

    let (lia, mut ev) = s.connect(1).await;
    let Event::Deliver { seq, envelope } = next_event(&mut ev).await else {
        panic!("a delivery");
    };
    save(&envelope);
    lia.ack(seq).await.unwrap();
    wait(|| s.shared.mailbox.lost.load(Ordering::SeqCst) == 1).await;
    lia.abort_connection().await.unwrap();
    if restarts_client {
        // A phone: `Core::reconnect` starts a client with `ResumeState::default()`.
        drop((lia, ev));
        let (again, mut ev) = s
            .connect_with(1, s.client_config(), ResumeState::default())
            .await;
        let Event::Deliver { seq, envelope } = next_event(&mut ev).await else {
            panic!("the same message again");
        };
        save(&envelope);
        again.ack(seq).await.unwrap();
        s.wait_pending(1, 0).await;
    } else {
        // A computer: the same client backs off and reconnects.
        s.wait_pending(1, 0).await;
        while let Ok(Some(e)) = tokio::time::timeout(Duration::from_millis(300), ev.recv()).await {
            if let Event::Deliver { envelope, .. } = e {
                save(&envelope);
            }
        }
    }
    let m = &s.shared.metrics;
    Seen {
        acks_lost: u64::from(s.shared.mailbox.lost.load(Ordering::SeqCst)),
        offers: m.delivered_live.get() + m.delivered_drained.get(),
        handed_to_the_app: handed,
        bubbles,
        copies_dropped: copies,
        left_in_the_mailbox: s.pending(1).await,
    }
}

async fn wait(mut done: impl FnMut() -> bool) {
    for _ in 0..1_000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("timed out");
}

/// The same story in the simulator. The device leaves long enough before the message that the
/// service has let its old session go, as in the native run, where it never had one.
fn simulated(world: &str, to: &str, device: &str) -> Seen {
    let s = Scenario::parse(&format!(
        r#"{{"schema":1,"id":"parity","seed":"4207","world":"{world}","actions":[
        {{"at_ms":0,"op":"disconnect","device":"{device}"}},
        {{"at_ms":70000,"op":"send","from":"mara.phone","to":"{to}","fixture":"platform-4","id":"m1"}},
        {{"at_ms":71000,"op":"arm","hook":"before_mailbox_ack_apply","device":"{device}","covers":"m1","times":1,"effect":"drop_and_disconnect"}},
        {{"at_ms":72000,"op":"reconnect","device":"{device}"}}],
        "finish":{{"heal_after_hook":true,"drain_budget_ms":120000,"max_events":50000}}}}"#
    ))
    .unwrap();
    let (run, _) = Run::play(&s).unwrap();
    let count = |k: Kind| {
        let n = run
            .engine()
            .events()
            .iter()
            .filter(|e| {
                e.kind == k
                    && e.item.as_deref() == Some("m1")
                    && (e.actor == device || e.device.as_deref() == Some(device))
            })
            .count();
        u64::try_from(n).unwrap()
    };
    let snapshot = run.engine().snapshot();
    let left = snapshot
        .devices
        .iter()
        .find(|d| d.alias == device)
        .unwrap()
        .waiting_total;
    Seen {
        acks_lost: count(Kind::AckLost),
        offers: count(Kind::Offered),
        handed_to_the_app: count(Kind::Received) - count(Kind::RepeatDropped),
        bubbles: count(Kind::Shown),
        copies_dropped: count(Kind::CopyDropped),
        left_in_the_mailbox: u64::try_from(left).unwrap(),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lost_ack_on_a_phone_offers_twice_and_shows_once() {
    let real = native(true).await;
    println!("native: {real:?}");
    assert_eq!(real, simulated("two-connected-phones", "lia", "lia.phone"));
    assert_eq!((real.offers, real.bubbles), (2, 1));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lost_ack_on_a_computer_is_repeated_by_its_next_auth() {
    let real = native(false).await;
    println!("native: {real:?}");
    assert_eq!(real, simulated("linked-pair", "noa", "noa.desktop"));
    assert_eq!((real.offers, real.bubbles), (1, 1));
}

/// The numbers the simulator runs with are the service's and the client's own.
#[test]
fn the_simulator_uses_the_services_settings() {
    let s = songbird_e2e::settings().session;
    assert_eq!(settings::MAX_UNACKED, s.max_unacked);
    assert_eq!(settings::LIVE_INBOX, s.live_inbox);
    assert_eq!(settings::DRAIN_PAGE, u64::try_from(s.drain_page).unwrap());
    assert_eq!(settings::SAFETY_SWEEP_MS, s.safety_sweep_secs * 1_000);
    assert_eq!(settings::WRITE_TIMEOUT_MS, s.write_timeout_ms);
    assert_eq!(
        settings::IDLE_TIMEOUT_MS,
        u64::from(s.idle_timeout_secs) * 1_000
    );
    let c = songbird_client::ClientConfig::new("x", "x");
    assert_eq!(Duration::from_millis(settings::ACK_DELAY_MS), c.ack_delay);
    assert_eq!(
        settings::NETWORK_RETRY_MS,
        songbird_app_core::messenger::NETWORK_RETRY_MS
    );
    assert_eq!(settings::RETRY_MS, songbird_send::RETRY_MS);
}

// ---------------------------------------------------------------- an older connection wins

type Raw = WebSocketStream<TcpStream>;

async fn raw_next(ws: &mut Raw) -> Option<Message> {
    tokio::time::timeout(
        Duration::from_secs(5),
        poll_fn(|cx| Pin::new(&mut *ws).poll_next(cx)),
    )
    .await
    .expect("read timeout")
    .and_then(Result::ok)
}

/// Dials and reads `Hello`, and goes no further: a connection whose `Auth` is still on its way.
async fn dial(s: &TestServer<impl Mailbox>) -> (Raw, control::Hello) {
    let tcp = TcpStream::connect(s.addr).await.unwrap();
    let (mut ws, _) = WebSocketClient::<Http1>::new(sockudo_ws::Config::default())
        .connect_raw(
            tcp,
            SERVER_NAME,
            songbird_proto::PATH,
            Some(songbird_proto::SUBPROTOCOL),
        )
        .await
        .unwrap();
    let Some(Message::Binary(b)) = raw_next(&mut ws).await else {
        panic!("Hello");
    };
    let ServerFrame::Hello(h) = ServerFrame::decode(&b, &Limits::DEFAULT).unwrap() else {
        panic!("Hello");
    };
    (ws, h)
}

/// An older connection whose `Auth` arrives after a newer one is live does not take the device
/// over: it is closed with 4001, and the one the app is using goes on. Before, it was
/// the other way round, and the client the app was using stopped for good. Found by the
/// simulator (campaign seed 8939, `newest-connection-wins`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_older_connections_late_auth_does_not_replace_a_newer_one() {
    let s = start_with(test_mailbox().await, 1, |_| {}).await;
    let (mut old, hello) = dial(&s).await;
    // The device gives up on it and connects again, successfully.
    let (newer, mut ev) = s.connect(0).await;
    // Now the first connection's Auth gets through.
    let k = s.key(0);
    let t = songbird_proto::auth::transcript(
        SERVER_NAME,
        &hello.nonce,
        &k.device(),
        1,
        &songbird_proto::auth::NO_CHANNEL_BINDING,
    )
    .unwrap();
    let auth = ClientFrame::Auth(control::Auth {
        device_id: k.device().as_bytes().to_vec(),
        signature: k.sign(&t).to_vec(),
        last_acked_seq: 0,
        client_version: "raw-test".into(),
        mailbox_key: vec![],
        next_mailbox_key: vec![],
        protocol_version: 1,
    });
    poll_fn(|cx| Pin::new(&mut old).poll_ready(cx))
        .await
        .unwrap();
    Pin::new(&mut old)
        .start_send(Message::Binary(auth.to_bytes()))
        .unwrap();
    poll_fn(|cx| Pin::new(&mut old).poll_flush(cx))
        .await
        .unwrap();
    let code = loop {
        match raw_next(&mut old).await {
            Some(Message::Close(r)) => break r.map(|r| r.code),
            Some(_) => {}
            None => break None,
        }
    };
    assert_eq!(code, Some(CloseCode::Replaced.code()));
    // The newer one still receives.
    let sent = newer
        .send(key(), vec![to(s.device(0), b"still here".to_vec())])
        .await;
    assert!(sent.is_ok());
    assert!(matches!(next_event(&mut ev).await, Event::Deliver { .. }));
    assert_eq!(newer.state(), State::Connected);
}

// ---------------------------------------------------------------- the two status rules

/// One step in a message's life, for both rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Accepted,
    Failed,
    Receipt(u8, Level),
}

fn stored(l: Level) -> StoreStatus {
    match l {
        Level::Delivered => StoreStatus::Delivered,
        Level::Read => StoreStatus::Read,
        Level::Played => StoreStatus::Played,
    }
}

const fn same(a: Status, b: StoreStatus) -> bool {
    matches!(
        (a, b),
        (Status::Sending, StoreStatus::Sending)
            | (Status::Failed, StoreStatus::Failed)
            | (Status::Sent, StoreStatus::Sent)
            | (Status::Delivered, StoreStatus::Delivered)
            | (Status::Read, StoreStatus::Read)
            | (Status::Played, StoreStatus::Played)
    )
}

/// The rule the simulator shares (`content::state::status`) and the rule the apps run (SQL in
/// `app-core/src/store.rs`), over every sequence of up to four steps in a group of three: the
/// same status after each. They once differed in 1,912 of these 5,184 states: a group
/// message still sending, or marked failed, stayed so though a member had confirmed it.
#[test]
fn the_apps_stored_status_and_the_shared_rule_agree() {
    let (ana, ben) = ([5u8; 16], [6u8; 16]);
    let me = [2u8; 16];
    let steps = [
        Step::Accepted,
        Step::Failed,
        Step::Receipt(0, Level::Delivered),
        Step::Receipt(0, Level::Read),
        Step::Receipt(1, Level::Delivered),
        Step::Receipt(1, Level::Read),
    ];
    let now: BTreeSet<_> = [me, ana, ben].into();
    let mut compared = 0;
    let mut s = Store::memory(&[1; 32]).unwrap();
    let mut n = 0u32;
    for code in 0..6u32.pow(4) {
        let run: Vec<Step> = (0..4)
            .map(|i| steps[usize::try_from(code / 6u32.pow(i) % 6).unwrap()])
            .collect();
        n += 1;
        let mut id = [0; 16];
        id[..4].copy_from_slice(&n.to_be_bytes());
        let mut row = message(&id);
        row.author = me;
        row.status = StoreStatus::Sending;
        s.insert_message(&row, false).unwrap();
        s.set_audience(&me, &id, &[me, ana, ben]).unwrap();
        let mut o = Outgoing::new([ana, ben]);
        for (i, step) in run.iter().enumerate() {
            match *step {
                Step::Accepted => {
                    o.accepted();
                    s.advance(&me, &id, StoreStatus::Sent).unwrap();
                }
                Step::Failed => {
                    // The app gives up only on a message it is still sending.
                    o.failed();
                    s.advance(&me, &id, StoreStatus::Failed).unwrap();
                }
                Step::Receipt(who, level) => {
                    let who = if who == 0 { ana } else { ben };
                    o.receipt(who, level);
                    s.group_receipt(&me, &id, &who, stored(level), 1, &[me, ana, ben])
                        .unwrap();
                }
            }
            let (rule, app) = (
                o.status(&now, true),
                s.message(&me, &id).unwrap().unwrap().status,
            );
            compared += 1;
            assert!(
                same(rule, app),
                "{:?}: the rule says {rule:?}, the store {app:?}",
                &run[..=i]
            );
        }
    }
    assert_eq!(compared, 5_184);
}
