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
    way::Way,
};
use songbird_session::{
    CallPhase, CallState, CoreEvent, Endpoint, Link, NoticeKind, Received, SendTarget,
};
use std::time::Duration;

type Token = [u8; 32];

/// The queue of the push service is one for the whole machine: one test at a time reads it.
static QUEUE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Pair {
    _stack: common::Servers,
    push: PushService,
    ana: Phone,
    ben: Phone,
    a: [u8; 16],
    b: [u8; 16],
    /// Where a push reaches Ben.
    token: Token,
    /// And where a call does.
    voip: Token,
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
    let (mut ana, _) = Phone::with_media("ana", data.path().join("a"), &stack.endpoint).await;
    let mut ben = Phone::start("ben", data.path().join("b"), &endpoint).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("anna{suffix}")).await.id;
    let b = ben.register(&format!("benn{suffix}")).await.id;
    let token = random_key();
    let voip = random_key();
    for (p, token, voip) in [(&ana, random_key(), random_key()), (&ben, token, voip)] {
        p.core
            .set_apns_tokens(token.to_vec(), Some(voip.to_vec()))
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
        voip,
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
    p.way.loses(true);
    let text = "dinner at eight".to_owned();
    p.ana.core.send_text(p.b, text, None).await.unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(p.push.count(p.token), before, "the phone looked connected");
    let ben = p.ben.close().await;
    p.way.loses(false);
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
    p.way.loses(true);
    let text = "or at nine".to_owned();
    p.ana.core.send_text(p.b, text, None).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    ben.core.go_offline().unwrap();
    p.way.loses(false);
    ben.core.reconnect().unwrap();
    ben.receives(p.a).await;
    tokio::time::sleep(Duration::from_secs(8)).await;
    p.push.settles().await;
    assert_eq!(p.push.count(p.token), before, "the app was there");
    p.ana.stop().await;
    ben.stop().await;
}

fn rings(call: Option<&CallState>) -> bool {
    call.is_some_and(|c| c.phase == CallPhase::Incoming)
}

/// A contact calls as the app closes: the offer is written to its connection and never read. The
/// call rings on its own push, whatever the phone looked like to the server, and the offer waits
/// in the mailbox. So the phone rings, both in the app that the push starts (iOS) and in a pass
/// (Android).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_lost_with_the_closing_app_still_rings() {
    let Some(p) = pair().await else { return };
    let (ana, mut ben) = (p.ana, p.ben);
    // Ben's profile key came with his answer: Ana is a contact, whose calls may wake him.
    for pass in [false, true] {
        let before = p.push.count(p.voip);
        p.way.loses(true);
        let call = ana.core.start_call(p.b, false).await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(
            !rings(ben.core.call().get().as_ref()),
            "the app never read it"
        );
        let closed = ben.close().await;
        p.way.loses(false);
        p.push.wakes(p.voip, before, 10).await;
        if pass {
            let found = closed.pass(&p.endpoint).await.unwrap().notices;
            assert!(
                matches!(found.as_slice(), [n] if n.notice.kind == NoticeKind::Call),
                "{found:?}"
            );
        }
        ben = closed.open(&p.endpoint).await;
        if !pass {
            until(&mut ben.core.call().changes(), 15, |c| {
                (rings(c.as_ref()) && c.as_ref().is_some_and(|c| c.id == call)).then_some(())
            })
            .await;
        }
        ana.core.hang_up().unwrap();
        until(&mut ben.core.call().changes(), 30, |c| {
            (!rings(c.as_ref())).then_some(())
        })
        .await;
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    ana.stop().await;
    ben.stop().await;
}
