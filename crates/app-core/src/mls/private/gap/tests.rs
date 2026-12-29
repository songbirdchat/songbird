//! A log that forgets, as the server does after 30 days, and one device's view of it.
use super::*;
use crate::{
    crypto::X25519Pair,
    mls::private::delivery::Next,
    session::Local,
    store::{Status, Store},
};
use songbird_groups::roles::Policy;
use songbird_proto::{
    frame::{SendHints, SendStatus},
    private_group::POST_RECORD,
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
};

const G: Id = [7; 16];

#[derive(Default)]
struct ForgetfulLog {
    /// The group's read hash and public keys, as it was created.
    created: RefCell<Vec<u8>>,
    /// Entries still kept, by place.
    kept: RefCell<BTreeMap<u64, Vec<u8>>>,
    last: Cell<u64>,
    /// Members changed: the old read key opens nothing any more.
    moved: Cell<bool>,
    down: Cell<bool>,
    /// The connection breaks right after the next write is stored.
    breaks: Cell<bool>,
    heads: Cell<u32>,
    reads: Cell<u32>,
}

impl ForgetfulLog {
    /// Someone writes, and only what is `kept` can still be read.
    fn write(&self, n: u64, kept: u64) {
        for i in 1..=n {
            let place = self.last.get() + 1;
            self.last.set(place);
            if i > n - kept {
                self.kept.borrow_mut().insert(place, b"later".to_vec());
            }
        }
    }
}

#[allow(
    clippy::unused_async_trait_impl,
    reason = "the trait's futures, all ready at once"
)]
impl Net for ForgetfulLog {
    async fn api(&self, _: &str, _: &str, _: Vec<u8>) -> Result<(u16, Vec<u8>)> {
        Err(Error::Network)
    }
    async fn upload(&self, _: &str, _: &str, _: Vec<u8>) -> Result<(u16, Vec<u8>)> {
        Err(Error::Network)
    }
    async fn fetch(&self, _: &str) -> Result<(u16, Vec<u8>, Option<String>)> {
        Err(Error::Network)
    }
    async fn fetch_post(&self, _: &str) -> Result<u16> {
        Err(Error::Network)
    }
    async fn ephemeral(&self, _: Id, _: Vec<u8>) -> Result<()> {
        Err(Error::Network)
    }
    async fn attention(&self, _: Id, _: Vec<u8>) -> Result<()> {
        Err(Error::Network)
    }
    async fn send(&self, _: Id, _: SendHints, _: Vec<(Id, Vec<u8>)>) -> Result<SendStatus> {
        Err(Error::Network)
    }
    async fn private_log(&self, body: Vec<u8>) -> Result<(u16, Vec<u8>)> {
        if self.down.get() {
            return Err(Error::Network);
        }
        let frame = rpc::Frame::parse(&body).unwrap();
        let mut r = Reader::new(frame.payload);
        Ok(match frame.kind {
            rpc::CREATE => {
                *self.created.borrow_mut() = r.take(32 + 160)?.to_vec();
                (200, Vec::new())
            }
            rpc::HEAD => {
                self.heads.set(self.heads.get() + 1);
                let created = self.created.borrow();
                if self.moved.get() || created.is_empty() {
                    (204, Vec::new())
                } else {
                    // Epoch and revision 0, and no change of members yet.
                    (200, [&[0; 16 + 32], created.as_slice()].concat())
                }
            }
            rpc::RECORD => {
                self.reads.set(self.reads.get() + 1);
                let place = (r.u64()?, r.u64()?).1;
                self.kept
                    .borrow()
                    .get(&place)
                    .map_or((204, Vec::new()), |e| (200, e.clone()))
            }
            rpc::POST | rpc::EDIT => {
                let after = (r.u64()?, r.u64()?, r.u64()?, r.u8()?).2;
                if self.moved.get() || after != self.last.get() {
                    (409, Vec::new())
                } else {
                    self.last.set(after + 1);
                    let entry = [POST_RECORD, r.rest()].concat();
                    self.kept.borrow_mut().insert(after + 1, entry);
                    if self.breaks.take() {
                        self.down.set(true);
                        return Err(Error::Network);
                    }
                    (200, Vec::new())
                }
            }
            _ => (503, Vec::new()),
        })
    }
}

/// The log above answers at once, so every future is ready at its first poll.
fn run<T>(f: impl Future<Output = T>) -> T {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match std::pin::pin!(f).poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => unreachable!("the answer is ready"),
    }
}

fn device() -> Messenger<ForgetfulLog> {
    let local = Local {
        account: [1; 16],
        device: [2; 16],
        identity: X25519Pair::generate().unwrap(),
    };
    let store = Store::memory(&[9; 32]).unwrap();
    let mut m = Messenger::create(store, ForgetfulLog::default(), local, None).unwrap();
    run(m.create_private_with(G, "Trip", &[], Policy::CHANNEL)).unwrap();
    assert!(matches!(run(m.sync_native(G, false)), Ok(Next::Idle)));
    m
}

fn last_up_to_date(m: &Messenger<ForgetfulLog>, days_ago: u64) {
    m.store
        .put_secret(&seen_name(G), &(now_ms() - days_ago * DAY).to_be_bytes())
        .unwrap();
}

/// The chat's notices: `true` for messages that are certainly missing.
fn notices(m: &Messenger<ForgetfulLog>) -> Vec<bool> {
    m.store
        .chat_notices(&G, 0)
        .unwrap()
        .into_iter()
        .filter(|(_, kind, ..)| *kind == NOTICE_MISSED)
        .map(|(_, _, count, _)| count == 1)
        .collect()
}

#[test]
fn a_change_of_members_deleted_unread_is_found() {
    let m = device();
    m.net().moved.set(true);
    last_up_to_date(&m, 40);
    assert!(matches!(run(m.sync_native(G, false)), Ok(Next::Missed)));
    assert_eq!(m.private_gap(G).unwrap(), Some(Gap::Certain));
    assert_eq!(notices(&m), [true]);
    // The verified state stays, and it is said once.
    assert!(m.has_private_group(G).unwrap());
    assert!(matches!(run(m.sync_native(G, false)), Ok(Next::Missed)));
    assert_eq!(notices(&m), [true]);
}

#[test]
fn messages_deleted_unread_are_found_by_the_later_ones() {
    for (written, kept) in [(2, 1), (30, 12), (900, 450), (60_000, 30_000)] {
        let m = device();
        m.net().write(written, kept);
        last_up_to_date(&m, 31);
        let before = m.net().reads.get();
        assert!(
            matches!(run(m.sync_native(G, false)), Ok(Next::Missed)),
            "{written} written, {kept} kept"
        );
        assert!(m.net().reads.get() - before < 40, "a bounded search");
        assert_eq!(notices(&m), [true]);
    }
}

#[test]
fn away_too_long_to_know_says_it_may_be_missing_until_it_knows() {
    let mut m = device();
    last_up_to_date(&m, 31);
    // Nobody wrote, or everything is gone.
    assert!(matches!(run(m.sync_native(G, false)), Ok(Next::Idle)));
    assert_eq!(m.private_gap(G).unwrap(), Some(Gap::Possible));
    assert_eq!(notices(&m), [false]);
    // It doesn't look again at every poll.
    let heads = m.net().heads.get();
    assert!(matches!(run(m.sync_native(G, false)), Ok(Next::Idle)));
    assert_eq!(m.net().heads.get(), heads);
    // Its own message takes the very next place, so nothing was missed.
    let id = run(m.send_group_text(&G, "hello")).unwrap();
    let _ = run(m.sync_native(G, true));
    assert_eq!(m.private_gap(G).unwrap(), None);
    assert_eq!(notices(&m), Vec::<bool>::new());
    let sent = m.store.message(&m.local.account, &id).unwrap().unwrap();
    assert_eq!(sent.status, Status::Sent);
}

#[test]
fn an_entry_that_is_still_there_proves_that_nothing_was_missed() {
    let mut m = device();
    // Stored, and never read back: the phone goes off for a month.
    m.net().breaks.set(true);
    let id = run(m.send_group_text(&G, "hello")).unwrap();
    let _ = run(m.sync_native(G, true));
    assert!(m.net().down.get(), "it was written");
    m.net().down.set(false);
    last_up_to_date(&m, 31);
    let _ = run(m.sync_native(G, true));
    let sent = m.store.message(&m.local.account, &id).unwrap().unwrap();
    assert_eq!(sent.status, Status::Sent);
    // Entries go oldest first, so what came after it would be there too.
    assert!(matches!(run(m.sync_native(G, false)), Ok(Next::Idle)));
    assert_eq!(m.private_gap(G).unwrap(), None);
    assert_eq!(notices(&m), Vec::<bool>::new());
}

#[test]
fn a_refused_send_proves_it_whatever_the_clock_says() {
    let mut m = device();
    // Written and deleted meanwhile, although this device believes it is up to date.
    m.net().write(3, 0);
    let id = run(m.send_group_text(&G, "hello"));
    let _ = run(m.sync_native(G, true));
    assert_eq!(m.private_gap(G).unwrap(), Some(Gap::Certain));
    assert_eq!(notices(&m), [true]);
    if let Ok(id) = id {
        let row = m.store.message(&m.local.account, &id).unwrap().unwrap();
        assert_eq!(
            row.status,
            Status::Failed,
            "it doesn't look like it is still going"
        );
    }
}

#[test]
fn a_possible_gap_becomes_certain_once() {
    let mut m = device();
    last_up_to_date(&m, 31);
    run(m.sync_native(G, false)).unwrap();
    assert_eq!(notices(&m), [false]);
    m.net().write(3, 0);
    let _ = run(m.send_group_text(&G, "hello"));
    let _ = run(m.sync_native(G, true));
    assert_eq!(notices(&m), [true], "one line, not two");
}

#[test]
fn a_device_that_kept_up_asks_once_a_day() {
    let m = device();
    let heads = m.net().heads.get();
    for _ in 0..50 {
        assert!(matches!(run(m.sync_native(G, false)), Ok(Next::Idle)));
    }
    assert_eq!(m.net().heads.get(), heads);
    last_up_to_date(&m, 2);
    for _ in 0..50 {
        assert!(matches!(run(m.sync_native(G, false)), Ok(Next::Idle)));
    }
    assert_eq!(m.net().heads.get(), heads + 1);
    assert_eq!(notices(&m), Vec::<bool>::new());
}

#[test]
fn no_answer_is_not_a_gap() {
    let m = device();
    last_up_to_date(&m, 40);
    m.net().down.set(true);
    assert!(run(m.sync_native(G, false)).is_err());
    assert_eq!(m.private_gap(G).unwrap(), None);
    // Back: it is found then.
    m.net().down.set(false);
    m.net().moved.set(true);
    assert!(matches!(run(m.sync_native(G, false)), Ok(Next::Missed)));
}

#[test]
fn a_clock_set_back_does_not_hide_it() {
    let m = device();
    m.net().write(4, 2);
    let ahead = now_ms() + 90 * DAY;
    m.store
        .put_secret(&seen_name(G), &ahead.to_be_bytes())
        .unwrap();
    assert!(matches!(run(m.sync_native(G, false)), Ok(Next::Missed)));
}

#[test]
fn a_gap_outlives_a_restart_and_the_group_can_be_left() {
    let mut m = device();
    m.net().moved.set(true);
    last_up_to_date(&m, 40);
    run(m.sync_native(G, false)).unwrap();
    // Everything it knows is in the store.
    assert_eq!(found(&m.store, G).unwrap(), Some(Gap::Certain));
    run(m.private_depart(G)).unwrap();
    assert!(m.private_left(G).unwrap() && !m.has_private_group(G).unwrap());
    assert_eq!(m.private_gap(G).unwrap(), None);
    assert_eq!(notices(&m), [true], "the history still says what it lacks");
}
