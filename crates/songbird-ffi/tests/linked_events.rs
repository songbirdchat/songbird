//! A primary and companion share a direct conversation. Switch the writer,
//! stop one core and replay its mailbox. Same loopback stack as linking.rs.
#![allow(
    clippy::assert_is_empty,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "isolated integration test, keep locations and account identifiers out of assertions"
)]

mod common;
use common::{phone::Phone, random_key, servers, until};
use songbird_session::{CoreEvent, Link, LinkStep, MessageBody, Received, Status};

async fn received(device: &mut Phone, id: [u8; 16]) {
    device
        .event(30, |e| {
            matches!(e,CoreEvent::Received(Received::Message(m)) if m.id == id).then_some(())
        })
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn direct_events_survive_a_companion_restart() {
    let Some(mut stack) = servers().await else {
        eprintln!("skipped: the compose stack's settings aren't in the environment");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let key = random_key();
    let dir = data.path().join("companion");
    let mut phone = Phone::start("phone", data.path().join("primary"), ep).await;
    let mut tablet = Phone::start_keyed("tablet", dir.clone(), ep, key).await;
    let mut peer = Phone::start("peer", data.path().join("peer"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let me = phone.register(&format!("ana{suffix}")).await.id;
    let them = peer.register(&format!("ben{suffix}")).await.id;
    let code = tablet.core.link_code().await.unwrap();
    let (a, b) = tokio::join!(tablet.core.accept_link(), phone.core.link_device(code));
    b.unwrap();
    assert!(matches!(a.unwrap(), LinkStep::Linked(_)));
    tablet
        .event(30, |e| (*e == CoreEvent::Published).then_some(()))
        .await;
    until(&mut tablet.core.link().changes(), 60, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
    // A message imported from the initial archive is already stored when its
    // live copy arrives, so it need not produce a second Received event.
    tablet.wait_for_history().await;
    let hello = phone
        .core
        .send_text(them, "hello".into(), None)
        .await
        .unwrap();
    received(&mut peer, hello).await;
    received(&mut tablet, hello).await;
    peer.core.accept_request(me).await.unwrap();
    let first = peer.core.send_text(me, "first".into(), None).await.unwrap();
    received(&mut phone, first).await;
    received(&mut tablet, first).await;
    let live = phone
        .core
        .start_live_location(them, 44.43, 26.10, 5., 900)
        .await
        .unwrap();
    received(&mut tablet, live).await;
    assert_eq!(tablet.core.live_shares_in(them).await.unwrap().len(), 1);
    assert!(tablet.core.live_shares_here().await.unwrap().is_empty());
    tablet.stop().await;

    phone.core.mark_read(them).await.unwrap();
    phone
        .core
        .react(them, them, first, "👍".into())
        .await
        .unwrap();
    phone.core.delete_for_everyone(them, hello).await.unwrap();
    phone.core.stop_live_location(live).await.unwrap();
    phone
        .core
        .pin(them, them, first, 86_400, false)
        .await
        .unwrap();
    phone.core.set_timer(them, 86_400).await.unwrap();
    let last = peer.core.send_text(me, "last".into(), None).await.unwrap();
    received(&mut phone, last).await;
    let mut tablet = Phone::start_keyed("tablet", dir.clone(), ep, key).await;
    // The later message is a barrier in the companion's ordered mailbox.
    received(&mut tablet, last).await;
    let seen = tablet.core.message(them, first).await.unwrap().unwrap();
    let deleted = tablet.core.message(me, hello).await.unwrap().unwrap();
    let stopped = tablet.core.live_shares_in(them).await.unwrap().is_empty();
    let checks = [
        seen.status == Status::Read,
        seen.reactions.iter().any(|r| r.mine && r.emoji == "👍"),
        matches!(deleted.body, MessageBody::Deleted),
        stopped,
        tablet
            .core
            .message(them, last)
            .await
            .unwrap()
            .unwrap()
            .status
            != Status::Read,
    ];
    assert_eq!(
        checks, [true; 5],
        "read, reaction, deletion, live stop, later unread"
    );
    tablet
        .chats_until(|chats| {
            chats
                .iter()
                .any(|c| c.id == them && c.unread == 1)
                .then_some(())
        })
        .await;

    assert!(seen.pinned);
    tablet
        .chats_until(|chats| {
            chats
                .iter()
                .any(|c| c.id == them && c.timer_secs == 86_400)
                .then_some(())
        })
        .await;
    tablet.core.pin(them, them, first, 0, true).await.unwrap();
    tablet.core.set_timer(them, 0).await.unwrap();
    // Turning off external read receipts must not prevent this account's private badge sync.
    let mut settings = tablet.core.settings().get();
    settings.read_receipts = false;
    tablet.core.set_settings(settings).await.unwrap();
    tablet.core.mark_read(them).await.unwrap();
    tablet
        .core
        .react(them, them, first, String::new())
        .await
        .unwrap();
    let answer = tablet
        .core
        .send_text(them, "answer".into(), None)
        .await
        .unwrap();
    received(&mut phone, answer).await;
    assert!(
        phone
            .core
            .message(them, first)
            .await
            .unwrap()
            .unwrap()
            .reactions
            .is_empty()
    );
    assert_eq!(
        phone
            .core
            .message(them, last)
            .await
            .unwrap()
            .unwrap()
            .status,
        Status::Read
    );
    phone
        .chats_until(|chats| {
            chats
                .iter()
                .any(|c| c.id == them && c.unread == 0)
                .then_some(())
        })
        .await;
    assert!(
        !phone
            .core
            .message(them, first)
            .await
            .unwrap()
            .unwrap()
            .pinned
    );
    received(&mut peer, answer).await;
    assert_ne!(
        peer.core.message(them, last).await.unwrap().unwrap().status,
        Status::Read
    );
    tablet
        .core
        .edit(them, answer, "edited".into())
        .await
        .unwrap();
    phone
        .event(30, |e| {
            matches!(e,CoreEvent::Received(Received::Edited{id,..}) if *id==answer).then_some(())
        })
        .await;
    assert!(
        phone
            .core
            .message(me, answer)
            .await
            .unwrap()
            .unwrap()
            .edited
    );
    let mut settings = tablet.core.settings().get();
    settings.read_receipts = true;
    tablet.core.set_settings(settings).await.unwrap();
    // The remote reader may send Read before this account's delayed sent copy arrives.
    let rush = phone
        .core
        .send_text(them, "race".into(), None)
        .await
        .unwrap();
    received(&mut peer, rush).await;
    peer.core.mark_read(me).await.unwrap();
    received(&mut tablet, rush).await;
    phone
        .event(30, |e| {
            matches!(e,CoreEvent::Received(Received::Status{id,status:Status::Read}) if *id==rush)
                .then_some(())
        })
        .await;
    tokio::time::timeout(std::time::Duration::from_secs(8), async {
        loop {
            if tablet.core.message(me, rush).await.unwrap().unwrap().status == Status::Read {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("a read that raced the sent copy must survive");
    // Mark an incoming message on the companion with delivery actually
    // stopped. Kill the reader before restoring connectivity, then verify
    // that the persisted private mark is sent at the next cold reconnect.
    let queued = peer
        .core
        .send_text(me, "offline".into(), None)
        .await
        .unwrap();
    received(&mut phone, queued).await;
    received(&mut tablet, queued).await;
    let mut settings = tablet.core.settings().get();
    settings.read_receipts = false;
    tablet.core.set_settings(settings).await.unwrap();
    tablet.core.go_offline().unwrap();
    phone.core.go_offline().unwrap();
    peer.core.go_offline().unwrap();
    stack.stop_lab();
    tablet.core.mark_read(them).await.unwrap();
    tablet.stop().await;
    stack.launch_all().await;
    phone.core.reconnect().unwrap();
    let tablet = Phone::start_keyed("tablet", dir, &stack.endpoint, key).await;
    phone
        .event(30, |e| {
            matches!(e, CoreEvent::Received(Received::ReadSynced)).then_some(())
        })
        .await;
    assert_eq!(
        phone
            .core
            .message(them, queued)
            .await
            .unwrap()
            .unwrap()
            .status,
        Status::Read
    );
    tablet.stop().await;
    phone.stop().await;
    peer.stop().await;
}
