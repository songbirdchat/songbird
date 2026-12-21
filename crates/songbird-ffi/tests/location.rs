//! Location requests and live locations between real cores, against the real
//! `songbird-api` and `songbird-delivery` on the compose stack: someone asks a contact or a group
//! where they are; the person asked answers once or live, or declines; everyone sharing in a chat
//! shows on its one live map, moving as they move, until they stop.
//!
//! Needs the stack and its settings in the environment (see `common`); skipped without them
//! unless `SONGBIRD_REQUIRE_STACK` is set.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::float_cmp,
    reason = "tests"
)]

mod common;

use common::phone::Phone;
use common::{listed, random_key, servers};
use songbird_session::{
    CoreError, CoreEvent, LocationAnswer, LocationReply, MessageBody, MessageItem, Received,
};
use std::time::Duration;
use tokio::time::timeout;

/// A request's answers as a message shows them, or `None` when it isn't the request.
fn replies(m: &MessageItem, request: [u8; 16]) -> Option<Vec<LocationReply>> {
    match &m.body {
        MessageBody::LocationRequest { replies, .. } if m.id == request => Some(replies.clone()),
        _ => None,
    }
}

/// Polls `chat`'s live shares on `phone` until `pick` takes them (shares change without a
/// message to say so).
async fn shares_until<R>(
    phone: &Phone,
    chat: [u8; 16],
    mut pick: impl FnMut(&[songbird_session::LiveShare]) -> Option<R>,
) -> R {
    timeout(Duration::from_secs(30), async {
        loop {
            let now = phone.core.live_shares_in(chat).await.unwrap();
            if let Some(r) = pick(&now) {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the live shares didn't come to that")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn people_ask_for_locations_and_see_everyone_sharing_on_one_map() {
    let Some(stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let mut ana = Phone::start("ana", data.path().join("ana"), ep).await;
    let mut ben = Phone::start("ben", data.path().join("ben"), ep).await;
    let mut cy = Phone::start("cy", data.path().join("cy"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("ana{suffix}")).await;
    let b = ben.register(&format!("ben{suffix}")).await;
    let c = cy.register(&format!("cy{suffix}")).await;
    ana.core.find(format!("ben{suffix}")).await.unwrap();
    let hello = ana.core.send_text(b.id, "hi".into(), None).await.unwrap();
    assert_eq!(ben.receives(a.id).await, hello);
    ben.core.accept_request(a.id).await.unwrap();

    // --- 1:1: Ana asks where Ben is. Ben sees the request, open for a day, with no answers.
    let asked = ana.core.request_location(b.id).await.unwrap();
    let got = ben.receives(a.id).await;
    assert_eq!(got, asked);
    let notice = ben
        .event(30, |e| match e {
            CoreEvent::Notice(n) if n.chat == a.id => Some(n.body.clone()),
            _ => None,
        })
        .await;
    assert_eq!(notice, "Location request");
    ben.core.open_chat(a.id, 50).await.unwrap();
    let open_until = ben
        .conversation_until(|m| {
            m.iter().find_map(|x| match &x.body {
                MessageBody::LocationRequest {
                    open_until_ms,
                    replies,
                } if x.id == asked && replies.is_empty() => Some(*open_until_ms),
                _ => None,
            })
        })
        .await;
    let now = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    assert!(open_until > now + 23 * 3_600_000 && open_until <= now + 24 * 3_600_000 + 60_000);
    // Ana can't answer her own request, nor decline it.
    assert!(matches!(
        ana.core
            .answer_location_request(b.id, a.id, asked, 1.0, 2.0, 5.0, 0, String::new())
            .await,
        Err(CoreError::Invalid(_))
    ));
    assert!(matches!(
        ana.core.decline_location_request(b.id, a.id, asked).await,
        Err(CoreError::Invalid(_))
    ));
    // Nor is a request answered in another chat.
    assert!(matches!(
        ben.core
            .answer_location_request(c.id, a.id, asked, 1.0, 2.0, 5.0, 0, String::new())
            .await,
        Err(CoreError::Invalid(_))
    ));

    // Ben answers with his live location for 15 minutes, in one call.
    let bens = ben
        .core
        .answer_location_request(a.id, a.id, asked, 44.4268, 26.1025, 8.0, 900, String::new())
        .await
        .unwrap();
    assert_eq!(ana.receives(b.id).await, bens);
    ana.core.open_chat(b.id, 50).await.unwrap();
    let answered = ana
        .conversation_until(|m| {
            m.iter()
                .find_map(|x| replies(x, asked))
                .filter(|r| !r.is_empty())
        })
        .await;
    assert_eq!(
        answered,
        vec![LocationReply {
            who: b.id,
            answer: LocationAnswer::Live,
            reply: Some(bens),
        }]
    );
    // Ben's own device shows his answer on the card too.
    ben.conversation_until(|m| {
        m.iter()
            .find_map(|x| replies(x, asked))
            .filter(|r| r.iter().any(|r| r.who == b.id))
    })
    .await;

    // --- One map: Ana shares back; both see both of them, each with this device's own marked.
    let anas = ana
        .core
        .start_live_location(b.id, 44.4300, 26.1000, 5.0, 3_600)
        .await
        .unwrap();
    assert_eq!(ben.receives(a.id).await, anas);
    for (phone, me) in [(&ana, a.id), (&ben, b.id)] {
        let chat = if me == a.id { b.id } else { a.id };
        let both = shares_until(phone, chat, |s| (s.len() == 2).then(|| s.to_vec())).await;
        for s in &both {
            assert_eq!(
                s.here,
                s.author == me,
                "only this device's own share is its to stop"
            );
        }
        let ben_share = both.iter().find(|s| s.author == b.id).unwrap();
        assert_eq!((ben_share.lat, ben_share.lon), (44.4268, 26.1025));
        assert!(ben_share.ends_ms > ben_share.updated_ms);
    }
    // Ben moves 300 m: Ana's map moves him (a move goes at least 10 s after the last).
    tokio::time::sleep(Duration::from_millis(10_500)).await;
    let running = ben
        .core
        .live_location_moved(44.4295, 26.1025, 6.0)
        .await
        .unwrap();
    assert_eq!(running, 1);
    ana.event(30, |e| {
        matches!(e, CoreEvent::Received(Received::LiveLocation { author, .. }) if *author == b.id)
            .then_some(())
    })
    .await;
    shares_until(&ana, b.id, |s| {
        s.iter()
            .any(|s| s.author == b.id && (s.lat - 44.4295).abs() < 1e-6)
            .then_some(())
    })
    .await;
    // Ben stops: he leaves Ana's map at once; Ana is still on it.
    ben.core.stop_live_location(bens).await.unwrap();
    let left = shares_until(&ana, b.id, |s| (s.len() == 1).then(|| s.to_vec())).await;
    assert_eq!(left[0].author, a.id);
    // Ana shares again in the same chat: her first share ends, and she stays one pin.
    let again = ana
        .core
        .start_live_location(b.id, 44.4310, 26.1010, 5.0, 900)
        .await
        .unwrap();
    let here: Vec<_> = ana
        .core
        .live_shares_here()
        .await
        .unwrap()
        .iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(here, vec![again]);
    shares_until(&ben, a.id, |s| {
        (s.len() == 1 && s[0].id == again).then_some(())
    })
    .await;
    ana.core.stop_live_location(again).await.unwrap();
    shares_until(&ben, a.id, |s| s.is_empty().then_some(())).await;

    // --- A group: Cy asks everyone. Ben sends where he is once; Ana declines. Everyone's card
    // shows both answers.
    cy.core.find(format!("ana{suffix}")).await.unwrap();
    ana.core.find(format!("cy{suffix}")).await.unwrap();
    common::phone::group_contacts(&mut ana, &mut ben, &mut cy).await;
    let gid = listed(|| ana.core.create_group("Trip".into(), vec![b.id, c.id])).await;
    for phone in [&mut ben, &mut cy] {
        phone
            .event(30, |e| {
                matches!(e, CoreEvent::Received(Received::GroupUpdated { group, .. }) if *group == gid)
                    .then_some(())
            })
            .await;
    }
    let cys = cy.core.request_location(gid).await.unwrap();
    for phone in [&ana, &ben] {
        phone.core.open_chat(gid, 50).await.unwrap();
        phone
            .conversation_until(|m| m.iter().find_map(|x| replies(x, cys)))
            .await;
    }
    let place = ben
        .core
        .answer_location_request(
            gid,
            c.id,
            cys,
            45.6427,
            25.5887,
            12.0,
            0,
            "Piața Sfatului".into(),
        )
        .await
        .unwrap();
    ana.core
        .decline_location_request(gid, c.id, cys)
        .await
        .unwrap();
    cy.core.open_chat(gid, 50).await.unwrap();
    let card = cy
        .conversation_until(|m| {
            m.iter()
                .find_map(|x| replies(x, cys))
                .filter(|r| r.len() == 2)
        })
        .await;
    assert!(card.contains(&LocationReply {
        who: b.id,
        answer: LocationAnswer::Place,
        reply: Some(place),
    }));
    assert!(card.contains(&LocationReply {
        who: a.id,
        answer: LocationAnswer::Declined,
        reply: None,
    }));
    // Ben's answer is an ordinary place in the chat, named as he sent it.
    cy.conversation_until(|m| {
        m.iter()
            .any(|x| {
                x.id == place
                    && matches!(&x.body, MessageBody::Location { label, live: None, .. } if label == "Piața Sfatului")
            })
            .then_some(())
    })
    .await;
    // Ana changes her mind and shares after all: her later answer replaces the decline.
    let late = ana
        .core
        .answer_location_request(gid, c.id, cys, 45.64, 25.59, 20.0, 0, String::new())
        .await
        .unwrap();
    cy.conversation_until(|m| {
        m.iter().find_map(|x| replies(x, cys)).filter(|r| {
            r.contains(&LocationReply {
                who: a.id,
                answer: LocationAnswer::Place,
                reply: Some(late),
            })
        })
    })
    .await;

    ana.stop().await;
    ben.stop().await;
    cy.stop().await;
}
