//! Several real phones and a server, in memory: every phone runs the whole messenger over its own
//! encrypted store, and a phone can be killed at any single request. The server keeps to the
//! rules the real one has (exact places, one read key per epoch, a mailbox per device) and
//! checks no signatures: the phones do.
use super::Reader;
use crate::{
    Error, Result,
    crypto::{X25519Pair, sha256},
    messenger::{DeviceList, Messenger, Net, hex, now_ms},
    session::Local,
    store::Store,
};
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
use songbird_proto::{
    envelope::Stamp,
    frame::{SendHints, SendStatus},
    private_group::{
        ADD_RECORD, ASK_RECORD, EDIT_RECORD, KEYS_LEN, MEMBERS_RECORD, POST_RECORD, WELCOME,
        post_commitment, rpc,
    },
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, VecDeque},
    rc::Rc,
};

pub(super) type Id = [u8; 16];
pub(super) const G: Id = [7; 16];

/// Everything answers at once, so every future is ready at its first poll.
pub(super) fn run<T>(f: impl Future<Output = T>) -> T {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match std::pin::pin!(f).poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => unreachable!("the answer is ready"),
    }
}

struct Head {
    epoch: u64,
    rev: u64,
    seq: u64,
    read: [u8; 32],
    roles: Vec<u8>,
}

/// An entry can be read with the key of the epoch it was written in.
struct Entry {
    epoch: u64,
    read: [u8; 32],
    body: Vec<u8>,
}

struct Keys {
    bundle: Vec<u8>,
    packages: VecDeque<Vec<u8>>,
}

type Hook = (u8, Box<dyn FnOnce()>);

#[derive(Default)]
pub(super) struct Server {
    lists: RefCell<BTreeMap<Id, (Vec<u8>, [u8; 32])>>,
    owners: RefCell<BTreeMap<Id, Id>>,
    keys: RefCell<BTreeMap<Id, Keys>>,
    heads: RefCell<BTreeMap<Id, Head>>,
    log: RefCell<BTreeMap<(Id, u64), Entry>>,
    mail: RefCell<BTreeMap<Id, VecDeque<Vec<u8>>>>,
    /// Who asks to join, by link, and the group of each link.
    asking: RefCell<Vec<(Id, Vec<u8>)>>,
    /// Every packet taken, with the place of the group's log it came at.
    pub packets: RefCell<Vec<(Id, u64, Vec<u8>)>>,
    /// Devices whose packets are refused, or can't be stored.
    pub refuses: RefCell<BTreeSet<Id>>,
    pub full: RefCell<BTreeSet<Id>>,
    /// Runs once, right before the next request of that kind is handled.
    hook: RefCell<VecDeque<Hook>>,
    /// The kinds of the requests handled, in order.
    pub seen: RefCell<Vec<u8>>,
}

impl Server {
    pub(super) fn before(&self, kind: u8, f: impl FnOnce() + 'static) {
        self.hook.borrow_mut().push_back((kind, Box::new(f)));
    }

    pub(super) fn head(&self) -> (u64, u64) {
        let heads = self.heads.borrow();
        (heads[&G].epoch, heads[&G].seq)
    }

    /// The last entry of the group's log.
    pub(super) fn last(&self) -> Vec<u8> {
        let place = self.head().1;
        self.log.borrow()[&(G, place)].body.clone()
    }

    fn log(&self, frame: &rpc::Frame<'_>) -> (u16, Vec<u8>) {
        let due = self
            .hook
            .borrow()
            .front()
            .is_some_and(|(k, _)| *k == frame.kind);
        if due {
            let hook = self.hook.borrow_mut().pop_front();
            if let Some((_, f)) = hook {
                f();
            }
        }
        self.seen.borrow_mut().push(frame.kind);
        let g = frame.target;
        let mut r = Reader::new(frame.payload);
        let mut position = || (r.u64().unwrap(), r.u64().unwrap(), r.u64().unwrap());
        match frame.kind {
            rpc::WELCOME => {
                if self.refuses.borrow().contains(&g) {
                    return (404, Vec::new());
                }
                if self.full.borrow().contains(&g) {
                    return (503, Vec::new());
                }
                let access = usize::from(frame.payload[0]) * 16 + 2;
                let sealed = [WELCOME.as_slice(), &frame.payload[access..]].concat();
                let place = self.heads.borrow().get(&G).map_or(0, |h| h.seq);
                self.packets.borrow_mut().push((g, place, sealed.clone()));
                let mut mail = self.mail.borrow_mut();
                let queue = mail.entry(g).or_default();
                if !queue.contains(&sealed) {
                    queue.push_back(sealed);
                }
                (204, Vec::new())
            }
            rpc::CREATE => {
                let head = Head {
                    epoch: 0,
                    rev: 0,
                    seq: 0,
                    read: frame.payload[..32].try_into().unwrap(),
                    roles: frame.payload[32..32 + KEYS_LEN].to_vec(),
                };
                self.heads.borrow_mut().insert(g, head);
                (200, Vec::new())
            }
            rpc::HEAD => match self.heads.borrow().get(&g) {
                Some(h) if h.read == sha256(&[frame.payload]) => {
                    let mut out = h.epoch.to_be_bytes().to_vec();
                    out.extend(h.rev.to_be_bytes());
                    out.extend([0; 32]);
                    out.extend(h.read);
                    out.extend(&h.roles);
                    (200, out)
                }
                _ => (204, Vec::new()),
            },
            rpc::RECORD => {
                let (epoch, seq) = (r.u64().unwrap(), r.u64().unwrap());
                let key = sha256(&[r.rest()]);
                match self.log.borrow().get(&(g, seq)) {
                    Some(e) if e.epoch == epoch && e.read == key => (200, e.body.clone()),
                    _ => (204, Vec::new()),
                }
            }
            rpc::POST | rpc::EDIT | rpc::ASK => {
                let at = position();
                let mut heads = self.heads.borrow_mut();
                let h = heads.get_mut(&g).unwrap();
                if at != (h.epoch, h.rev, h.seq) {
                    return (409, Vec::new());
                }
                // A request has no word on waking phones.
                let (tag, from) = match frame.kind {
                    rpc::POST => (POST_RECORD, 25),
                    rpc::EDIT => (EDIT_RECORD, 25),
                    _ => (ASK_RECORD, 24),
                };
                h.seq += 1;
                let signed = [tag, &frame.payload[from..]].concat();
                // A message is stamped, so that it can be reported (its commitment is inside).
                let body = match post_commitment(&frame.payload[from + 64..]) {
                    Some(commitment) if frame.kind == rpc::POST => Stamp {
                        key_id: [1; 8],
                        commitment: *commitment,
                        stamped_at_ms: now_ms(),
                        tag: [2; 32],
                    }
                    .prepend(&signed)
                    .to_vec(),
                    _ => signed,
                };
                let entry = Entry {
                    epoch: h.epoch,
                    read: h.read,
                    body,
                };
                self.log.borrow_mut().insert((g, h.seq), entry);
                (200, Vec::new())
            }
            rpc::LINK => (200, Vec::new()),
            rpc::JOIN => {
                let request = frame.payload[32..].to_vec();
                self.asking.borrow_mut().push((g, request));
                (200, Vec::new())
            }
            rpc::REQUESTS => {
                let mut out = Vec::new();
                for (_, request) in self.asking.borrow().iter() {
                    out.extend(u16::try_from(request.len()).unwrap().to_be_bytes());
                    out.extend(request);
                }
                (200, out)
            }
            rpc::ADD | rpc::MEMBERS | rpc::ADMIT => {
                let at = position();
                let (sig, read) = (r.take(64).unwrap(), r.array::<32>().unwrap());
                let roles = r.take(KEYS_LEN).unwrap().to_vec();
                if frame.kind == rpc::ADMIT {
                    // Handle, request, and the proofs: an approval only if it needs one.
                    let approved = r.take(16 + 32 + 1).unwrap()[48] == 1;
                    r.take(if approved { 128 } else { 64 }).unwrap();
                }
                let rest = r.rest();
                let mut heads = self.heads.borrow_mut();
                let h = heads.get_mut(&g).unwrap();
                let rev = at.1.to_be_bytes();
                let body = if frame.kind == rpc::MEMBERS {
                    let (proof, body) = rest.split_at(64);
                    [
                        MEMBERS_RECORD.as_slice(),
                        &rev,
                        &read,
                        sig,
                        proof,
                        &roles,
                        body,
                    ]
                    .concat()
                } else {
                    [ADD_RECORD.as_slice(), &rev, &read, sig, rest].concat()
                };
                if at != (h.epoch, h.rev, h.seq) {
                    // The same change again is answered as the first time.
                    let same = self
                        .log
                        .borrow()
                        .get(&(g, at.2 + 1))
                        .is_some_and(|e| e.body == body);
                    return (if same { 200 } else { 409 }, Vec::new());
                }
                let entry = Entry {
                    epoch: h.epoch,
                    read: h.read,
                    body,
                };
                if frame.kind == rpc::ADMIT {
                    self.asking.borrow_mut().clear();
                }
                *h = Head {
                    epoch: h.epoch + 1,
                    rev: h.rev + 1,
                    seq: h.seq + 1,
                    read,
                    roles,
                };
                self.log.borrow_mut().insert((g, h.seq), entry);
                (200, Vec::new())
            }
            _ => (503, Vec::new()),
        }
    }

    fn api(&self, device: Id, path: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let account = || -> Id {
            let v: serde_json::Value = serde_json::from_slice(body).unwrap();
            let text = v["account"].as_str().unwrap();
            std::array::from_fn(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap())
        };
        let devices = |a: Id| -> Vec<Id> {
            let owners = self.owners.borrow();
            owners
                .iter()
                .filter(|(_, o)| **o == a)
                .map(|(d, _)| *d)
                .collect()
        };
        match path {
            "/v1/devices/identity" => {
                let key = hex(&self.lists.borrow()[&account()].1);
                (200, format!("{{\"identity_key\":\"{key}\"}}").into_bytes())
            }
            "/v1/devices/list/fetch" => (200, self.lists.borrow()[&account()].0.clone()),
            "/v1/keys" => {
                // Identity, signed prekey and last-resort KEM key: the one-time ones aren't kept.
                let mut r = Reader::new(&body[2..]);
                let mut bundle = r.take(33 + 4 + 33 + 64).unwrap().to_vec();
                bundle.push(0);
                bundle.extend(r.take(4 + songbird_keys::kem::SERIALIZED_LEN + 64).unwrap());
                let keys = Keys {
                    bundle,
                    packages: VecDeque::new(),
                };
                self.keys.borrow_mut().insert(device, keys);
                (204, Vec::new())
            }
            "/v1/keypackages" => {
                let mut r = Reader::new(&body[2..]);
                while let Ok(n) = r.u16() {
                    let kp = r.take(usize::from(n)).unwrap().to_vec();
                    let mut keys = self.keys.borrow_mut();
                    keys.get_mut(&device).unwrap().packages.push_back(kp);
                }
                (204, Vec::new())
            }
            "/v1/keys/fetch" => {
                let list = devices(account());
                let mut out = vec![1, u8::try_from(list.len()).unwrap()];
                for d in list {
                    out.extend(d);
                    out.extend(&self.keys.borrow()[&d].bundle);
                }
                (200, out)
            }
            "/v1/keypackages/fetch" => {
                let list = devices(account());
                let list: Vec<_> = list.into_iter().filter(|d| *d != device).collect();
                let mut out = vec![1, u8::try_from(list.len()).unwrap()];
                for d in list {
                    let kp = self
                        .keys
                        .borrow_mut()
                        .get_mut(&d)
                        .unwrap()
                        .packages
                        .pop_front()
                        .unwrap();
                    out.extend(d);
                    out.push(0);
                    out.extend(u16::try_from(kp.len()).unwrap().to_be_bytes());
                    out.extend(kp);
                }
                (200, out)
            }
            _ => (503, Vec::new()),
        }
    }
}

/// One phone's connection.
pub(super) struct Client {
    server: Rc<Server>,
    device: Id,
    /// How many more requests get an answer. `None`: all.
    left: Cell<Option<u32>>,
    /// The request the connection breaks at reaches the server first.
    pub arrives: Cell<bool>,
    /// The connection breaks for good right before a request of this kind.
    until: Cell<u8>,
}

impl Client {
    pub(super) fn dies_after(&self, requests: u32, arrives: bool) {
        self.left.set(Some(requests));
        self.arrives.set(arrives);
    }

    pub(super) fn died(&self) -> bool {
        self.left.get() == Some(0)
    }

    pub(super) fn loses(&self, kind: u8) {
        self.until.set(kind);
    }

    fn answer<T>(&self, f: impl FnOnce() -> T) -> Result<T> {
        match self.left.get() {
            None => Ok(f()),
            Some(0) => Err(Error::Network),
            Some(n) => {
                self.left.set(Some(n - 1));
                if n > 1 {
                    return Ok(f());
                }
                if self.arrives.get() {
                    f();
                }
                Err(Error::Network)
            }
        }
    }
}

#[allow(
    clippy::unused_async_trait_impl,
    reason = "the trait's futures, all ready at once"
)]
impl Net for Client {
    async fn api(&self, _: &str, path: &str, body: Vec<u8>) -> Result<(u16, Vec<u8>)> {
        self.answer(|| self.server.api(self.device, path, &body))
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
        if frame.kind == self.until.get() {
            self.left.set(Some(0));
        }
        self.answer(|| self.server.log(&frame))
    }
}

/// A phone someone holds. It can be put down, killed and started again.
#[derive(Clone)]
pub(super) struct Phone {
    m: Rc<RefCell<Option<Messenger<Client>>>>,
    pub account: Id,
    pub device: Id,
    server: Rc<Server>,
}

impl Phone {
    pub(super) fn with<T>(&self, f: impl FnOnce(&mut Messenger<Client>) -> T) -> T {
        f(self.m.borrow_mut().as_mut().unwrap())
    }

    /// The app is killed and opened again: only its store is left.
    pub(super) fn restart(&self) {
        let Messenger { store, .. } = self.m.borrow_mut().take().unwrap();
        let net = client(&self.server, self.device);
        *self.m.borrow_mut() = Some(Messenger::open(store, net, None).unwrap());
    }

    pub(super) fn die_after(&self, requests: u32, arrives: bool) {
        self.with(|m| m.net().dies_after(requests, arrives));
    }

    pub(super) fn died(&self) -> bool {
        self.with(|m| m.net().died())
    }

    /// How many requests this phone made since [`Self::die_after`] `u32::MAX`.
    pub(super) fn requests(&self) -> u32 {
        self.with(|m| u32::MAX - m.net().left.get().unwrap())
    }

    /// Takes the mail, reads the group and sends what waits, as the running app does.
    pub(super) fn sync(&self) {
        let mail = self
            .server
            .mail
            .borrow_mut()
            .remove(&self.device)
            .unwrap_or_default();
        self.with(|m| {
            for envelope in mail {
                run(m.receive(&envelope)).unwrap();
            }
            for _ in 0..4 {
                let _ = run(m.flush_queued());
                if m.has_private_group(G).unwrap() {
                    let _ = run(m.refresh_private_group(G));
                }
            }
        });
    }

    pub(super) fn say(&self, text: &str) -> Result<Id> {
        self.with(|m| run(m.send_group_text(&G, text)))
    }

    pub(super) fn has_read(&self, text: &str) -> bool {
        self.with(|m| {
            let all = m.store.messages(&G, None, 100).unwrap();
            all.iter().any(|row| row.text == text)
        })
    }

    pub(super) fn in_group(&self) -> bool {
        self.with(|m| m.has_private_group(G).unwrap())
    }

    /// Who is in the group, as this phone knows it.
    pub(super) fn people(&self) -> BTreeSet<u8> {
        self.with(|m| {
            let (_, members) = m.private_members(G).unwrap();
            members.values().map(|a| a[0]).collect()
        })
    }
}

fn client(server: &Rc<Server>, device: Id) -> Client {
    Client {
        server: Rc::clone(server),
        device,
        left: Cell::new(None),
        arrives: Cell::new(false),
        until: Cell::new(0),
    }
}

pub(super) struct World {
    pub server: Rc<Server>,
    pub phones: Vec<Phone>,
}

impl World {
    /// `n` people with a phone each, who all know each other.
    pub(super) fn of(n: u8) -> Self {
        let server = Rc::new(Server::default());
        let phones: Vec<_> = (1..=n)
            .map(|i| {
                let local = Local {
                    account: [i; 16],
                    device: [0x40 + i; 16],
                    identity: X25519Pair::generate().unwrap(),
                };
                let (account, device) = (local.account, local.device);
                let key = Ed25519KeyPair::from_seed_unchecked(&[i; 32]).unwrap();
                let list = DeviceList {
                    version: 1,
                    devices: vec![(device, [0; 32], local.identity.public(), true)],
                };
                let signed = list.sign(&account, &key).unwrap();
                let public = key.public_key().as_ref().try_into().unwrap();
                server.lists.borrow_mut().insert(account, (signed, public));
                server.owners.borrow_mut().insert(device, account);
                let store = Store::memory(&[i; 32]).unwrap();
                let mut m = Messenger::create(store, client(&server, device), local, None).unwrap();
                // No one-time keys: the test server gives out none.
                let keys = m.prekeys.upload(&m.local, true, 0, 0).unwrap();
                m.prekeys.uploaded();
                m.store.save_prekeys(&m.prekeys).unwrap();
                assert_eq!(server.api(device, "/v1/keys", &keys).0, 204);
                run(m.publish_key_packages(4, false)).unwrap();
                Phone {
                    m: Rc::new(RefCell::new(Some(m))),
                    account,
                    device,
                    server: Rc::clone(&server),
                }
            })
            .collect();
        for p in &phones {
            for other in &phones {
                p.with(|m| run(m.devices_of(&other.account, true))).unwrap();
            }
        }
        Self { server, phones }
    }

    /// The first `inside` of `n` people are in a group; the first two run it.
    pub(super) fn group(n: u8, inside: usize) -> Self {
        let w = Self::of(n);
        let members: Vec<Id> = w.phones[1..inside].iter().map(|p| p.account).collect();
        let a = &w.phones[0];
        a.with(|m| run(m.create_group_with_id(G, "Trip", &members)))
            .unwrap();
        w.settle();
        if inside > 2 {
            let helper = w.phones[1].account;
            a.with(|m| run(m.set_role(&G, &helper, super::Role::Admin)))
                .unwrap();
            w.settle();
        }
        w
    }

    /// Everyone takes what waits for them, a few times over.
    pub(super) fn settle(&self) {
        for _ in 0..3 {
            for p in &self.phones {
                p.sync();
            }
        }
    }
}
