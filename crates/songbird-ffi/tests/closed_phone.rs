//! A closed phone and the messages between two people: what wakes it, and what it then shows.
//! Against the real API, delivery and push services; only Apple is a stand-in.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "synthetic test accounts"
)]
#[allow(clippy::too_many_lines, reason = "shared test stack startup")]
mod common;
use common::{
    phone::{Closed, Phone},
    push::PushService,
    random_key, servers, until,
};
use songbird_session::{CoreEvent, Endpoint, Link, Received, SendTarget};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

type Token = [u8; 32];

/// The queue of the push service is one for the whole machine: one test at a time reads it.
static QUEUE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The way from a phone to delivery. While it is `lost`, both ends take what is written to them,
/// and none of it arrives: what an app sees and says as its phone freezes it.
#[derive(Clone, Default)]
struct Way {
    lost: Arc<AtomicBool>,
}

impl Way {
    async fn to(&self, address: &str) -> String {
        let target: std::net::SocketAddr = address.parse().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let here = listener.local_addr().unwrap();
        let lost = Arc::clone(&self.lost);
        tokio::spawn(async move {
            while let Ok((mut phone, _)) = listener.accept().await {
                let lost = Arc::clone(&lost);
                tokio::spawn(async move {
                    let Ok(mut server) = TcpStream::connect(target).await else {
                        return;
                    };
                    let (phone_says, to_phone) = phone.split();
                    let (server_says, to_server) = server.split();
                    // The first end to close closes the other.
                    tokio::select! {
                        () = carry(phone_says, to_server, &lost) => {}
                        () = carry(server_says, to_phone, &lost) => {}
                    }
                });
            }
        });
        here.to_string()
    }
}

async fn carry(
    mut from: tokio::net::tcp::ReadHalf<'_>,
    mut to: tokio::net::tcp::WriteHalf<'_>,
    lost: &AtomicBool,
) {
    let mut buffer = [0; 8192];
    while let Ok(n @ 1..) = from.read(&mut buffer).await {
        if lost.load(Ordering::SeqCst) {
            continue;
        }
        if to.write_all(buffer.get(..n).unwrap()).await.is_err() {
            return;
        }
    }
}

struct Pair {
    _stack: common::Servers,
    push: PushService,
    ana: Phone,
    ben: Phone,
    a: [u8; 16],
    b: [u8; 16],
    /// Where a push reaches Ben.
    token: Token,
    /// Ben's way to delivery.
    way: Way,
    /// Ben's endpoint, over `way`.
    endpoint: Endpoint,
    _data: tempfile::TempDir,
    _turn: tokio::sync::MutexGuard<'static, ()>,
}

/// Ana and Ben, who know each other. Both apps are open.
async fn pair() -> Option<Pair> {
    let turn = QUEUE.lock().await;
    let stack = servers().await?;
    let push = PushService::start_registered(&stack).await?;
    let data = tempfile::tempdir().unwrap();
    let way = Way::default();
    let mut endpoint = stack.endpoint.clone();
    endpoint.ws_addr = way.to(&endpoint.ws_addr).await;
    let mut ana = Phone::start("ana", data.path().join("a"), &stack.endpoint).await;
    let mut ben = Phone::start("ben", data.path().join("b"), &endpoint).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("anna{suffix}")).await.id;
    let b = ben.register(&format!("benn{suffix}")).await.id;
    let token = random_key();
    for (p, token) in [(&ana, random_key()), (&ben, token)] {
        p.core
            .set_apns_tokens(token.to_vec(), Some(random_key().to_vec()))
            .await
            .unwrap();
        let name = p.name.to_owned();
        p.core.set_profile(name, String::new()).await.unwrap();
    }
    ana.core.send_text(b, "hello".into(), None).await.unwrap();
    ben.receives(a).await;
    ben.core.accept_request(a).await.unwrap();
    ben.core.send_text(a, "hi".into(), None).await.unwrap();
    ana.receives(b).await;
    push.settles().await;
    Some(Pair {
        _stack: stack,
        push,
        ana,
        ben,
        a,
        b,
        token,
        way,
        endpoint,
        _data: data,
        _turn: turn,
    })
}

async fn shows(phone: &Closed, endpoint: &Endpoint) -> Vec<String> {
    let pass = phone.pass(endpoint).await.unwrap();
    pass.notices.into_iter().map(|n| n.notice.body).collect()
}

/// A reply to a story is a message in the chat, and wakes a closed phone like one. A like is not
/// one: it waits until the app is opened.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reply_to_a_story_wakes_a_closed_phone_and_a_like_does_not() {
    let Some(p) = pair().await else { return };
    let (mut ana, ben) = (p.ana, p.ben);
    ben.core.set_close_friends(vec![p.a]).await.unwrap();
    ben.core.set_story_policy(2).await.unwrap();
    ana.core.set_story_delivery(p.b, 1).await.unwrap();
    let none = Vec::new();
    let text = "Early light".to_owned();
    let posted = ben
        .core
        .post_story(vec![p.a], text, 0, 0, String::new(), none)
        .await;
    assert_eq!(posted.unwrap(), 1);
    ana.event(15, |e| {
        matches!(e, CoreEvent::Received(Received::StoriesChanged)).then_some(())
    })
    .await;
    let story = ana.core.stories().await.unwrap().pop().unwrap();
    let ben = ben.close().await;
    p.push.settles().await;

    let before = p.push.count(p.token);
    ana.core.like_story(p.b, story.id, true).await.unwrap();
    p.push.settles().await;
    assert_eq!(p.push.count(p.token), before, "a like wakes nobody");

    let target = SendTarget::Story {
        author: p.b,
        id: story.id,
    };
    let reply = ana.core.send_text(target, "Such light".into(), None);
    reply.await.unwrap();
    p.push.wakes(p.token, before, 20).await;
    assert_eq!(
        shows(&ben, &p.endpoint).await,
        ["Replied to your story: Such light"]
    );
    p.push.settles().await;
    assert_eq!(p.push.count(p.token), before + 1, "one reply, one wake-up");
    ana.stop().await;
}

/// The message is written to the connection of an app that is being closed, and never read. The
/// server took the phone for connected and woke nobody.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_lost_with_the_closing_app_still_gives_a_notice() {
    let Some(p) = pair().await else { return };
    let before = p.push.count(p.token);
    p.way.lost.store(true, Ordering::SeqCst);
    let text = "dinner at eight".to_owned();
    p.ana.core.send_text(p.b, text, None).await.unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(p.push.count(p.token), before, "the phone looked connected");
    let ben = p.ben.close().await;
    p.way.lost.store(false, Ordering::SeqCst);
    p.push.wakes(p.token, before, 20).await;
    assert_eq!(shows(&ben, &p.endpoint).await, ["dinner at eight"]);
    p.push.settles().await;
    assert_eq!(p.push.count(p.token), before + 1, "one wake-up");

    // An app that is back at once takes the message itself, and nothing wakes the phone.
    let mut ben = ben.open(&p.endpoint).await;
    until(&mut ben.core.link().changes(), 30, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
    p.push.settles().await;
    let before = p.push.count(p.token);
    p.way.lost.store(true, Ordering::SeqCst);
    let text = "or at nine".to_owned();
    p.ana.core.send_text(p.b, text, None).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    ben.core.go_offline().unwrap();
    p.way.lost.store(false, Ordering::SeqCst);
    ben.core.reconnect().unwrap();
    ben.receives(p.a).await;
    tokio::time::sleep(Duration::from_secs(8)).await;
    p.push.settles().await;
    assert_eq!(p.push.count(p.token), before, "the app was there");
    p.ana.stop().await;
    ben.stop().await;
}
