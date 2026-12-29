//! Who is calling: the name behind an account comes with their encrypted profile, and the
//! lookup of it has to survive a missing key, a failed request, a message taken while the app
//! was closed, and a call that comes before any message. The real session against a loopback
//! api that serves one sealed profile.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use songbird_app_core::calls::Signal;
use songbird_app_core::messenger::Received;
use songbird_app_core::store::{MessageRow, Status};
use songbird_content::profile::{self as sealed, ProfilePlain};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::super::CoreEvent;
use super::{Account, Core, Lifecycle, config, item, keep_linked, keychain, settled};
use crate::contacts::SavedContact;
use crate::notify::{Notice, NoticeKind};
use crate::services::Hooks;
use crate::wire;

const ME: [u8; 16] = [1; 16];
const KEY: [u8; 32] = [4; 32];

/// The api: answers `/v1/profile/fetch` with Ana's profile sealed under the key and version it
/// was told, and fails or stalls when told to. Anything else is refused.
struct Api {
    addr: std::net::SocketAddr,
    /// Requests for a profile so far.
    asked: Arc<AtomicU32>,
    /// How many of the next ones fail with a 503.
    failing: Arc<AtomicU32>,
    /// No answer while set.
    stalled: Arc<AtomicBool>,
    profile: Arc<Mutex<([u8; 32], u64, String)>>,
}

impl Api {
    async fn start(name: &str) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = Self {
            addr: listener.local_addr().unwrap(),
            asked: Arc::default(),
            failing: Arc::default(),
            stalled: Arc::default(),
            profile: Arc::new(Mutex::new((KEY, 1, name.to_owned()))),
        };
        let (asked, failing, stalled, profile) = (
            Arc::clone(&api.asked),
            Arc::clone(&api.failing),
            Arc::clone(&api.stalled),
            Arc::clone(&api.profile),
        );
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let (asked, failing, stalled, profile) = (
                    Arc::clone(&asked),
                    Arc::clone(&failing),
                    Arc::clone(&stalled),
                    Arc::clone(&profile),
                );
                tokio::spawn(async move {
                    answer(tcp, &asked, &failing, &stalled, &profile).await;
                });
            }
        });
        api
    }

    fn asked(&self) -> u32 {
        self.asked.load(Ordering::SeqCst)
    }

    fn publish(&self, key: [u8; 32], version: u64, name: &str) {
        *self.profile.lock().unwrap() = (key, version, name.to_owned());
    }
}

async fn answer(
    mut tcp: tokio::net::TcpStream,
    asked: &AtomicU32,
    failing: &AtomicU32,
    stalled: &AtomicBool,
    profile: &Mutex<([u8; 32], u64, String)>,
) {
    let mut seen: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        // One request: its head, then as much body as the head says.
        let (path, body) = loop {
            if let Some(end) = seen.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&seen[..end]).to_ascii_lowercase();
                let length = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .map_or(0, |v| v.trim().parse::<usize>().unwrap());
                if seen.len() >= end + 4 + length {
                    let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
                    let body = seen[end + 4..end + 4 + length].to_vec();
                    seen.drain(..end + 4 + length);
                    break (path, body);
                }
            }
            match tcp.read(&mut buf).await {
                Ok(n) if n > 0 => seen.extend_from_slice(&buf[..n]),
                _ => return,
            }
        };
        let (status, json) = if path.ends_with("/v1/profile/fetch") && !body.is_empty() {
            asked.fetch_add(1, Ordering::SeqCst);
            while stalled.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let fails = failing
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                .is_ok();
            if fails {
                ("503 Service Unavailable", String::new())
            } else {
                let (key, version, name) = profile.lock().unwrap().clone();
                let plain = ProfilePlain {
                    name,
                    ..ProfilePlain::default()
                };
                let blob = sealed::seal(&key, version, &plain).unwrap();
                let json = serde_json::json!({"version": version, "profile": wire::hex(&blob)});
                ("200 OK", json.to_string())
            }
        } else {
            ("503 Service Unavailable", String::new())
        };
        let reply = format!(
            "HTTP/1.1 {status}\r\ncontent-length: {}\r\n\r\n{json}",
            json.len()
        );
        if tcp.write_all(reply.as_bytes()).await.is_err() {
            return;
        }
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

/// A core whose account exists already and whose api is `api`.
fn phone(dir: &std::path::Path, api: &Api) -> Core {
    let mut c = config(dir);
    c.endpoint.api = format!("http://{}", api.addr);
    c.endpoint.billing.clone_from(&c.endpoint.api);
    c.endpoint.ws_addr = "127.0.0.1:0".into();
    c.endpoint.ws_name = "localhost".into();
    c.endpoint.content_relay = None;
    let core = Core::start(keychain(Ok([7; 32])), c).unwrap();
    assert_eq!(settled(&core), Some(Lifecycle::Ready));
    let vault = core.shared_arc().vault().unwrap();
    if vault.get(item::ACCOUNT).is_none() {
        vault.put(item::PUBLISHED, &[1]).unwrap();
        let account = Account {
            id: ME,
            device: [9; 16],
        };
        core.handle()
            .block_on(keep_linked(
                &core.shared_arc(),
                account,
                &[7; 32],
                &[8; 32],
                None,
            ))
            .unwrap();
    }
    core
}

/// What the core's inbox does after something came, as the delivery connection has it.
fn hooks(core: &Core) -> Hooks {
    let shared = core.shared_arc();
    let s = core.session().unwrap();
    Hooks {
        headless: false,
        collected: None,
        history_dir: shared.data_dir().to_path_buf(),
        views: Arc::clone(&shared.views),
        records: Arc::clone(&s.records),
        net: s.net.clone(),
        actor: s.actor.clone(),
        events: shared.events.clone(),
    }
}

/// `who`'s key is in the store, as a notification pass leaves it.
async fn stored_key(core: &Core, who: [u8; 16], key: [u8; 32]) {
    core.session()
        .unwrap()
        .actor
        .with(move |m| {
            m.store.set_accepted(&who).unwrap();
            assert!(m.store.set_profile_key(&who, &key).unwrap());
        })
        .await
        .unwrap();
}

/// Something from `who` brings their key while the app runs, as the inbox hands it on.
async fn has_key(core: &Core, who: [u8; 16], key: [u8; 32]) {
    stored_key(core, who, key).await;
    hooks(core).new_profile_keys(vec![who]);
}

/// A message from `who` is stored and handed on, as after a delivery.
async fn message(core: &Core, who: [u8; 16], n: u8) {
    let row = stored_message(core, who, n).await;
    hooks(core).received(&Received::Message(row));
}

async fn stored_message(core: &Core, who: [u8; 16], n: u8) -> MessageRow {
    let row = MessageRow {
        chat: who,
        author: who,
        id: [n; 16],
        sent_ms: wire::now_ms(),
        stored_ms: wire::now_ms(),
        content: vec![],
        text: "hi".into(),
        status: Status::Delivered,
        edit_revision: 0,
    };
    let kept = row.clone();
    core.session()
        .unwrap()
        .actor
        .with(move |m| m.store.insert_message(&kept, true).unwrap())
        .await
        .unwrap();
    row
}

fn title(core: &Core, who: [u8; 16]) -> Option<String> {
    core.chats()
        .get()
        .into_iter()
        .find(|c| c.id == who)
        .map(|c| c.title)
}

/// Whether the chat with `who` is titled `name` within `secs`.
async fn named(core: &Core, who: [u8; 16], name: &str, secs: u64) -> bool {
    tokio::time::timeout(Duration::from_secs(secs), async {
        while title(core, who).as_deref() != Some(name) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .is_ok()
}

async fn call_notice(
    events: &mut tokio::sync::broadcast::Receiver<CoreEvent>,
    secs: u64,
) -> Notice {
    tokio::time::timeout(Duration::from_secs(secs), async {
        loop {
            if let CoreEvent::Notice(n) = events.recv().await.unwrap()
                && n.kind == NoticeKind::Call
            {
                return n;
            }
        }
    })
    .await
    .expect("a call's notice")
}

async fn rings(core: &Core, who: [u8; 16]) {
    let offer = Signal::Offer {
        video: false,
        secret: vec![5; 32],
        group: None,
        ring_until_ms: wire::now_ms() + 20_000,
    };
    core.session()
        .unwrap()
        .calls
        .on_signal(who, None, [who[0]; 16], offer)
        .await;
}

#[test]
fn a_key_that_comes_after_the_first_message_still_brings_the_name() {
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let api = rt.block_on(Api::start("Ana Pop"));
    let core = phone(dir.path(), &api);
    let ana = [21; 16];
    rt.block_on(async {
        core.session()
            .unwrap()
            .actor
            .with(move |m| m.store.set_accepted(&ana).unwrap())
            .await
            .unwrap();
        message(&core, ana, 1).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(api.asked(), 0, "nothing to ask without their key");
        has_key(&core, ana, KEY).await;
        message(&core, ana, 2).await;
        assert!(
            named(&core, ana, "Ana Pop", 5).await,
            "{:?}",
            title(&core, ana)
        );
    });
    core.stop();
}

#[test]
fn a_lookup_that_fails_is_tried_again_by_itself() {
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let api = rt.block_on(Api::start("Ana Pop"));
    api.failing.store(2, Ordering::SeqCst);
    let core = phone(dir.path(), &api);
    let ana = [22; 16];
    rt.block_on(async {
        has_key(&core, ana, KEY).await;
        message(&core, ana, 1).await;
        assert!(
            named(&core, ana, "Ana Pop", 15).await,
            "asked {} times",
            api.asked()
        );
        assert_eq!(api.asked(), 3);
    });
    core.stop();
}

#[test]
fn a_message_taken_while_the_app_was_closed_brings_the_name_when_it_opens() {
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let api = rt.block_on(Api::start("Ana Pop"));
    let ana = [23; 16];
    let core = phone(dir.path(), &api);
    // What the notification pass leaves: the message and their key, and nobody asked.
    rt.block_on(async {
        stored_key(&core, ana, KEY).await;
        stored_message(&core, ana, 1).await;
    });
    assert!(core.stop());
    drop(core);
    let core = phone(dir.path(), &api);
    rt.block_on(async {
        hooks(&core).connected();
        assert!(
            named(&core, ana, "Ana Pop", 5).await,
            "{:?}",
            title(&core, ana)
        );
    });
    core.stop();
}

#[test]
fn a_first_call_rings_at_once_and_takes_the_name_while_it_rings() {
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let api = rt.block_on(Api::start("Ana Pop"));
    // The lookup hangs: the ring must not wait for it.
    api.stalled.store(true, Ordering::SeqCst);
    let core = phone(dir.path(), &api);
    let ana = [24; 16];
    rt.block_on(async {
        stored_key(&core, ana, KEY).await;
        let mut events = core.events();
        rings(&core, ana).await;
        let first = call_notice(&mut events, 2).await;
        assert_eq!(first.title, "Songbird user");
        assert_eq!(first.from, Some(ana));
        api.stalled.store(false, Ordering::SeqCst);
        let named_now = call_notice(&mut events, 5).await;
        assert_eq!(named_now.title, "Ana Pop");
        assert_eq!(named_now.from_name, "Ana Pop");
        assert!(named_now.silent, "a name alone makes no sound");
        assert_eq!(core.known(ana).await.unwrap().shown(), Some("Ana Pop"));
    });
    core.stop();
}

#[test]
fn a_name_saved_for_a_contact_comes_first_on_a_call() {
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let api = rt.block_on(Api::start("Ana Pop"));
    let core = phone(dir.path(), &api);
    let ana = [25; 16];
    rt.block_on(async {
        core.session()
            .unwrap()
            .actor
            .with(move |m| crate::profile::remember_username(m, &ana, "ana.p"))
            .await
            .unwrap();
        has_key(&core, ana, KEY).await;
        message(&core, ana, 1).await;
        assert!(named(&core, ana, "Ana Pop", 5).await);
        core.save_contact(SavedContact {
            name: "Sis".into(),
            username: "ana.p".into(),
            ..SavedContact::default()
        })
        .unwrap();
        assert!(named(&core, ana, "Sis", 5).await, "{:?}", title(&core, ana));
        let mut events = core.events();
        rings(&core, ana).await;
        assert_eq!(call_notice(&mut events, 2).await.title, "Sis");
    });
    core.stop();
}

#[test]
fn a_new_key_and_version_replace_the_name_kept() {
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let api = rt.block_on(Api::start("Ana Pop"));
    let core = phone(dir.path(), &api);
    let ana = [26; 16];
    rt.block_on(async {
        has_key(&core, ana, KEY).await;
        message(&core, ana, 1).await;
        assert!(named(&core, ana, "Ana Pop", 5).await);
        // She turned her key over: the notice comes before the message that carries the key.
        api.publish([5; 32], 2, "Ana Ionescu");
        hooks(&core).received(&Received::ProfileChanged {
            account: ana,
            version: 2,
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        has_key(&core, ana, [5; 32]).await;
        message(&core, ana, 2).await;
        assert!(
            named(&core, ana, "Ana Ionescu", 5).await,
            "{:?}",
            title(&core, ana)
        );
    });
    core.stop();
}

#[test]
fn messages_from_someone_whose_profile_doesnt_open_ask_once() {
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let api = rt.block_on(Api::start("Ana Pop"));
    api.publish([6; 32], 1, "Ana Pop");
    let core = phone(dir.path(), &api);
    let ana = [27; 16];
    rt.block_on(async {
        stored_key(&core, ana, KEY).await;
        for n in 1..=5 {
            message(&core, ana, n).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // One request a message would tell the server who each sealed message is from.
        assert_eq!(api.asked(), 1);
        assert_eq!(title(&core, ana).as_deref(), Some("Songbird user"));
    });
    core.stop();
}
