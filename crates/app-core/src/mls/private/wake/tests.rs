//! One device and the anonymous log it registers with.
use super::*;
use crate::{crypto::X25519Pair, mls::private::Class, session::Local};
use songbird_groups::roles::Policy;
use songbird_keys::push_token::{key_pair, open_wake};
use songbird_proto::{
    frame::{SendHints, SendStatus},
    private_group::KEYS_LEN,
};
use std::cell::{Cell, RefCell};

const G: Id = [7; 16];
const H: Id = [8; 16];
const HALF_MINUTE: Duration = Duration::from_secs(30);
const DAY: u64 = 86_400_000;

#[derive(Default)]
struct Service {
    /// Every registration asked for: group, revision, address.
    asked: RefCell<Vec<(Id, u64, Vec<u8>)>>,
    /// Every entry offered: whether it wakes anyone.
    entries: RefCell<Vec<bool>>,
    answer: Cell<u16>,
    /// Read hash and public keys of each group.
    created: RefCell<std::collections::BTreeMap<Id, Vec<u8>>>,
}

#[allow(
    clippy::unused_async_trait_impl,
    reason = "the trait's futures, all ready at once"
)]
impl Net for Service {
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
        let frame = rpc::Frame::parse(&body).unwrap();
        Ok(match frame.kind {
            rpc::CREATE => {
                let keys = frame.payload[..32 + KEYS_LEN].to_vec();
                self.created.borrow_mut().insert(frame.target, keys);
                (200, Vec::new())
            }
            rpc::HEAD => match self.created.borrow().get(&frame.target) {
                Some(keys) => (200, [&[0; 16 + 32], &keys[..]].concat()),
                None => (204, Vec::new()),
            },
            rpc::RECORD => (204, Vec::new()),
            rpc::POST | rpc::EDIT => {
                self.entries.borrow_mut().push(frame.notifies());
                return Err(Error::Network);
            }
            rpc::WAKE => {
                let mut r = Reader::new(frame.payload);
                let rev = r.u64()?;
                r.take(16)?;
                let asked = (frame.target, rev, r.rest().to_vec());
                self.asked.borrow_mut().push(asked);
                if self.answer.get() == 0 {
                    return Err(Error::Network);
                }
                (self.answer.get(), Vec::new())
            }
            _ => (503, Vec::new()),
        })
    }
}

fn run<T>(f: impl Future<Output = T>) -> T {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match std::pin::pin!(f).poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => unreachable!("the answer is ready"),
    }
}

fn phone(token: u8) -> Registration {
    Registration::Apns {
        token: vec![token; 32],
        voip: Some(vec![token; 32]),
    }
}

struct Phone {
    m: Messenger<Service>,
    secret: aws_lc_rs::agreement::PrivateKey,
    public: [u8; 32],
}

impl Phone {
    fn in_groups(groups: &[Id]) -> Self {
        let local = Local {
            account: [1; 16],
            device: [2; 16],
            identity: X25519Pair::generate().unwrap(),
        };
        let net = Service::default();
        net.answer.set(200);
        let mut m = Messenger::create(Store::memory(&[9; 32]).unwrap(), net, local, None).unwrap();
        for g in groups {
            run(m.create_private_with(*g, "Trip", &[], Policy::CHANNEL)).unwrap();
        }
        let (secret, public) = key_pair(&[0x42; 32]).unwrap();
        m.set_push_address(Some(&phone(5))).unwrap();
        Self { m, secret, public }
    }

    fn plan(&self, now: u64, renew: Renew) -> Option<u64> {
        self.plan_quiet(now, renew, |_| false)
    }

    fn plan_quiet(&self, now: u64, renew: Renew, quiet: impl Fn(&Id) -> bool) -> Option<u64> {
        self.m
            .plan_group_wakes(&self.public, quiet, now, HALF_MINUTE, renew)
            .unwrap()
    }

    /// Registers what is due at `now`.
    fn register(&self, now: u64) -> Vec<Registered> {
        let due = self.m.due_group_wakes(now).unwrap();
        due.into_iter()
            .map(|g| run(self.m.register_group_wake(g, now)).unwrap())
            .collect()
    }

    fn asked(&self) -> Vec<(Id, u64, Vec<u8>)> {
        self.m.net().asked.take()
    }

    /// This device verified a change of members: `g` is at `rev`.
    fn change(&self, g: Id, rev: u64) {
        let name = Checkpoint::store_key(g);
        let mut saved = self.m.store.secret(&name).unwrap().unwrap();
        saved[25..33].copy_from_slice(&rev.to_be_bytes());
        self.m.store.put_secret(&name, &saved).unwrap();
    }
}

#[test]
fn every_group_gets_its_own_sealed_address_at_a_random_moment() {
    let mut moments = std::collections::BTreeSet::new();
    for _ in 0..16 {
        let p = Phone::in_groups(&[G, H]);
        let first = p.plan(1_000, Renew::No).unwrap();
        assert!((1_000..31_000).contains(&first));
        moments.insert(first);
        assert_eq!(p.register(first - 1), [], "not before its moment");
        assert_eq!(p.register(31_000), [Registered::Yes; 2]);
        let mut asked = p.asked();
        asked.sort();
        assert_eq!((asked[0].0, asked[1].0), (G, H));
        assert_ne!(asked[0].2, asked[1].2);
        for (g, rev, sealed) in asked {
            let open = open_wake(&p.secret, &wake_context(&g, rev), &sealed).unwrap();
            let Registration::Apns { token, voip } = open else {
                unreachable!()
            };
            assert_eq!(
                (token, voip),
                (vec![5; 32], None),
                "and never the call token"
            );
        }
        assert_eq!(p.plan(40_000, Renew::No), None, "once");
    }
    assert!(moments.len() > 8, "members don't answer a change together");
}

#[test]
fn a_change_of_members_registers_again_and_a_lost_answer_repeats_the_same_bytes() {
    let p = Phone::in_groups(&[G]);
    p.plan(0, Renew::No);
    p.m.net().answer.set(0);
    assert_eq!(p.register(30_000), [Registered::Later]);
    // Planning again (or a restart, which only has the store) moves nothing forward.
    for _ in 0..50 {
        let due = p.plan(30_001, Renew::No).unwrap();
        assert!((30_000..90_000).contains(&due));
        assert_eq!(due, p.plan(30_002, Renew::No).unwrap());
    }
    // Except on the way out, when there may be no later.
    let now = Duration::ZERO;
    let due = (p.m).plan_group_wakes(&p.public, |_| false, 30_003, now, Renew::No);
    assert_eq!(due.unwrap(), Some(30_003));
    p.m.net().answer.set(200);
    assert_eq!(p.register(90_000), [Registered::Yes]);
    let asked = p.asked();
    assert_eq!(asked[0], asked[1]);
    p.change(G, 1);
    assert!(p.plan(100_000, Renew::No).is_some());
    p.register(130_000);
    let again = p.asked();
    assert_eq!((again.len(), again[0].1), (1, 1));
    assert_ne!(again[0].2, asked[0].2);
}

#[test]
fn a_refusal_waits_for_the_group_to_be_read_and_asks_less_and_less() {
    let p = Phone::in_groups(&[G]);
    p.plan(0, Renew::No);
    p.m.net().answer.set(409);
    let mut now = 30_000;
    let mut waits = Vec::new();
    for _ in 0..12 {
        assert_eq!(p.register(now), [Registered::Stale]);
        let due = p.plan(now, Renew::No).unwrap();
        assert!(due - now <= 900_000);
        waits.push(due - now);
        now = due;
    }
    assert!(waits.iter().skip(5).sum::<u64>() > 900_000, "{waits:?}");
    // The change it had not read yet: registered for the new revision, soon.
    p.m.net().answer.set(200);
    p.change(G, 1);
    assert!(p.plan(now, Renew::No).unwrap() < now + 30_000);
    // Changed between the plan and the moment: nothing is sent for the old one.
    p.asked();
    p.change(G, 2);
    assert_eq!(p.register(now + 30_000), [Registered::Stale]);
    assert_eq!(p.asked(), []);
}

#[test]
fn a_muted_group_registers_nothing_until_it_is_unmuted() {
    let p = Phone::in_groups(&[G, H]);
    let muted = |g: &Id| *g == G;
    p.plan_quiet(0, Renew::No, muted);
    p.register(30_000);
    assert_eq!(p.asked().iter().map(|a| a.0).collect::<Vec<_>>(), [H]);
    // Muted between the plan and the moment.
    p.plan(40_000, Renew::No);
    assert_eq!(p.plan_quiet(40_000, Renew::No, muted), None);
    p.plan(50_000, Renew::No);
    p.register(80_000);
    assert_eq!(p.asked().iter().map(|a| a.0).collect::<Vec<_>>(), [G]);
    // Muted and unmuted within one revision: the service has it still.
    assert_eq!(p.plan_quiet(90_000, Renew::No, muted), None);
    assert_eq!(p.plan(100_000, Renew::No), None);
    p.change(G, 1);
    assert_eq!(p.plan_quiet(110_000, Renew::Opened, muted), None);
}

#[test]
fn an_old_registration_is_confirmed_again_after_a_wake_up_without_news() {
    let p = Phone::in_groups(&[G]);
    p.plan(0, Renew::No);
    p.register(30_000);
    let first = p.asked();
    for (after, renew, again) in [
        (DAY / 2, Renew::Woken, false),
        (DAY + 60_000, Renew::Opened, false),
        (DAY + 60_000, Renew::No, false),
        (DAY + 60_000, Renew::Woken, true),
    ] {
        assert_eq!(p.plan(after, renew).is_some(), again, "{after} {renew:?}");
    }
    p.register(DAY + 120_000);
    assert_eq!(p.asked(), first, "the same address, so none is added");
    assert!(p.plan(9 * DAY, Renew::Opened).is_some());
}

#[test]
fn a_new_token_replaces_the_old_everywhere_and_none_stops() {
    let p = Phone::in_groups(&[G]);
    p.plan(0, Renew::No);
    p.register(30_000);
    p.asked();
    assert!(!p.m.set_push_address(Some(&phone(5))).unwrap());
    let calls = Registration::Apns {
        token: vec![5; 32],
        voip: None,
    };
    assert!(!p.m.set_push_address(Some(&calls)).unwrap());
    assert_eq!(p.plan(40_000, Renew::No), None);
    assert!(p.m.set_push_address(Some(&phone(6))).unwrap());
    assert!(p.plan(40_000, Renew::No).is_some());
    // Notifications turned off for the app before the moment came.
    assert!(p.m.set_push_address(None).unwrap());
    assert_eq!(p.plan(50_000, Renew::No), None);
    assert_eq!(p.register(90_000), []);
    assert_eq!(p.asked(), []);
}

#[test]
fn an_address_too_long_to_hide_among_others_stays_unregistered() {
    let p = Phone::in_groups(&[G]);
    let long = Registration::WebPush {
        endpoint: format!("https://push.example/{}", "x".repeat(600)),
        p256dh: [4; 65],
        auth: [1; 16],
    };
    p.m.set_push_address(Some(&long)).unwrap();
    assert_eq!(p.plan(0, Renew::No), None);
}

#[test]
fn a_group_being_left_registers_nothing() {
    let p = Phone::in_groups(&[G]);
    p.plan(0, Renew::No);
    let leaving = format!("pg1-leaving-{}", hex(&G));
    p.m.store.put_secret(&leaving, &[1; 32]).unwrap();
    assert_eq!(p.plan(1, Renew::No), None);
    assert_eq!(p.register(30_000), []);
}

#[test]
fn only_messages_and_starting_calls_wake_phones() {
    use crate::mls::private::client::{content_class, worth_a_notice};
    use songbird_content::schema::{
        CallHangup, CallMessage, CallOffer, Content, DataMessage, Delete, Edit, GroupReceipt,
        GroupUpdate, Message, PollVote, Reaction, call_message, content::Body, data_message::Kind,
    };
    let data = |kind| {
        Body::Data(DataMessage {
            kind: Some(kind),
            ..Default::default()
        })
    };
    let call = |kind| {
        Body::Call(CallMessage {
            kind: Some(kind),
            ..Default::default()
        })
    };
    let wakes = |body| {
        let content = Content {
            body: Some(body),
            ..Default::default()
        };
        assert!(content_class(&content) == Class::Post || !worth_a_notice(&content));
        worth_a_notice(&content)
    };
    assert!(wakes(data(Kind::Message(Message::default()))));
    assert!(wakes(call(call_message::Kind::Offer(CallOffer::default()))));
    for quiet in [
        data(Kind::Reaction(Reaction::default())),
        data(Kind::Edit(Edit::default())),
        data(Kind::Delete(Delete::default())),
        data(Kind::PollVote(PollVote::default())),
        data(Kind::GroupUpdate(GroupUpdate::default())),
        Body::GroupReceipt(GroupReceipt::default()),
        call(call_message::Kind::Hangup(CallHangup::default())),
    ] {
        assert!(!wakes(quiet));
    }
    // And the flag reaches the service, also when the same entry is offered again.
    let mut p = Phone::in_groups(&[G]);
    let _ = run(p.m.send_group_text(&G, "hello"));
    let _ = run(p.m.read_group(G));
    let offered = p.m.net().entries.take();
    assert!(!offered.is_empty() && offered.iter().all(|wakes| *wakes));
}

#[test]
fn a_look_at_a_group_sends_nothing_that_waits() {
    let mut p = Phone::in_groups(&[G]);
    let _ = run(p.m.send_group_text(&G, "hello"));
    p.m.net().entries.take();
    assert!(!run(p.m.look_at_private_group(G)).unwrap());
    assert_eq!(p.m.net().entries.take(), [false; 0]);
    // It still waits, and goes when the group is read as usual.
    let _ = run(p.m.read_group(G));
    assert_ne!(p.m.net().entries.take(), [false; 0]);
}
