//! Switching a live call to another device (D-0319), with real cores, media and servers: Ana's
//! phone and her linked desktop, and Ben. Ben calls Ana; both her devices ring; the phone
//! answers, and the desktop says so, naming it. The desktop is offered the call, carries it on
//! with its own keys, and the phone leaves by itself, saying where the call went: Ben's call
//! never ends, he hears the desktop, and he never sees Ana twice. Then the desktop moves the call
//! back ("Move to…"): the phone is asked, picks it up, and the desktop leaves. Each device keeps
//! the call once in its history, saying where it went. When Ben hangs up, nobody is offered
//! the call any more.
//!
//! Needs the compose stack and its settings in the environment, as `two_cores.rs` does.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::too_many_lines,
    clippy::indexing_slicing,
    reason = "tests"
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::StreamExt as _;
use songbird_session::{CallPhase, CoreEvent, EndReason, Link, LinkStep, LiveElsewhere};
use tokio::time::timeout;

mod common;

use common::phone::{Phone, RATE, tone};
use common::{random_key, servers, until};

/// Whether the audio of the participant `who` names carries the tone within `secs`, from
/// `tracks` (each remote track as it arrives, with its participant's identity).
async fn hears_tone_from(
    tracks: &mut tokio::sync::mpsc::UnboundedReceiver<(String, songbird_calls_media::RemoteAudio)>,
    who: &str,
    secs: u64,
) -> bool {
    timeout(Duration::from_secs(secs), async {
        loop {
            let (identity, audio) = tracks.recv().await?;
            if identity != who {
                continue;
            }
            let mut frames = Box::pin(audio.frames(RATE, 1));
            let mut skip = 100;
            while let Some(f) = frames.next().await {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                if f.samples.iter().any(|s| s.unsigned_abs() > 4000) {
                    return Some(());
                }
            }
        }
    })
    .await
    .ok()
    .flatten()
    .is_some()
}

async fn elsewhere_until(
    phone: &Phone,
    secs: u64,
    mut pick: impl FnMut(&Option<LiveElsewhere>) -> bool,
) -> Option<LiveElsewhere> {
    until(&mut phone.core.live_elsewhere().changes(), secs, |e| {
        pick(e).then(|| e.clone())
    })
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_live_call_moves_between_this_accounts_devices_and_back() {
    let Some(stack) = servers().await else {
        eprintln!("call_switch: no stack, skipped");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let (mut ana, ana_media) = Phone::with_media("ana", data.path().join("ana"), ep).await;
    let (mut desk, desk_media) =
        Phone::with_media("ana's desktop", data.path().join("desk"), ep).await;
    let (mut ben, ben_media) = Phone::with_media("ben", data.path().join("ben"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("ana{suffix}")).await;
    let b = ben.register(&format!("ben{suffix}")).await;

    // Contacts both ways: Ben may ring Ana.
    ana.core
        .send_text(b.id, "hi ben".into(), None)
        .await
        .unwrap();
    ben.receives(a.id).await;
    ben.core.accept_request(a.id).await.unwrap();
    ben.core
        .send_text(a.id, "hi ana".into(), None)
        .await
        .unwrap();
    ana.receives(b.id).await;

    // Ana's desktop is linked by her phone.
    let code = desk.core.link_code().await.unwrap();
    let (accepted, linked) = tokio::join!(desk.core.accept_link(), ana.core.link_device(code));
    linked.unwrap();
    let LinkStep::Linked(d) = accepted.unwrap() else {
        panic!("the desktop wasn't linked");
    };
    assert_eq!(d.id, a.id);
    desk.event(30, |e| (*e == CoreEvent::Published).then_some(()))
        .await;
    until(&mut desk.core.link().changes(), 60, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
    // A message after the link, so the desktop has Ben's chat too (history from before a
    // link doesn't reach it). Until the delivery server reloads its directory the new desktop
    // is still pending there, and copies to it are refused: sent again until one lands.
    let mut landed = false;
    for _ in 0..30 {
        ana.core
            .send_text(b.id, "on my desktop too".into(), None)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(2)).await;
        if !desk.core.is_request(b.id).await.unwrap() {
            landed = true;
            break;
        }
    }
    assert!(landed, "ana's desktop never got her chat with ben");
    ana.core.set_device_name("Ana's iPhone");
    desk.core.set_device_name("Ana's MacBook");
    // Each names the other before any call: the name goes to this account's devices as it's
    // set (D-0319).
    let mut named = false;
    for _ in 0..30 {
        let devices = desk.core.devices().await.unwrap();
        if devices
            .iter()
            .any(|d| !d.this_device && d.name == "Ana's iPhone")
        {
            named = true;
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    assert!(named, "the desktop never learned the phone's name");

    // Ben's view of the call, all along: it never ends, and Ana is never shown twice.
    let ended_at_ben = Arc::new(AtomicBool::new(false));
    let most_anas = Arc::new(AtomicUsize::new(0));
    {
        let (ended, most) = (Arc::clone(&ended_at_ben), Arc::clone(&most_anas));
        let mut changes = ben.core.call().changes();
        tokio::spawn(async move {
            while let Some(s) = changes.next().await {
                let Some(s) = s else { continue };
                if matches!(s.phase, CallPhase::Ended(_)) {
                    ended.store(true, Ordering::SeqCst);
                }
                let anas = s
                    .participants
                    .iter()
                    .filter(|p| p.account == Some(a.id))
                    .count();
                most.fetch_max(anas, Ordering::SeqCst);
            }
        });
    }
    let mut ben_tracks = ben_media.remote_audio().unwrap();
    let mut desk_tracks = desk_media.remote_audio().unwrap();
    let tones = [tone(&ana_media), tone(&desk_media), tone(&ben_media)];

    // --- Ben calls; both of Ana's devices ring; the phone answers.
    let call = ben.core.start_call(a.id, false).await.unwrap();
    ana.call_until(30, |s| s.id == call && s.phase == CallPhase::Incoming)
        .await;
    desk.call_until(30, |s| s.id == call && s.phase == CallPhase::Incoming)
        .await;
    ana.core.answer_call().await.unwrap();
    // The desktop stops ringing and says where it was answered.
    let at_desk = desk
        .call_until(30, |s| matches!(s.phase, CallPhase::Ended(_)))
        .await;
    assert_eq!(
        (at_desk.phase, at_desk.elsewhere.as_deref()),
        (
            CallPhase::Ended(EndReason::AnsweredElsewhere),
            Some("Ana's iPhone")
        )
    );
    ana.call_until(30, |s| {
        s.phase == CallPhase::Connected && s.participants.iter().any(|p| p.account == Some(b.id))
    })
    .await;
    let ben_sees_phone = ben
        .call_until(30, |s| {
            s.phase == CallPhase::Connected
                && s.participants.iter().any(|p| p.account == Some(a.id))
        })
        .await;
    let phone_identity = ben_sees_phone.participants[0].identity.clone();

    // --- The desktop is offered the call, naming the phone and the person.
    let offered = elsewhere_until(&desk, 30, |e| e.as_ref().is_some_and(|e| e.call == call))
        .await
        .unwrap();
    assert_eq!(offered.device, a.device);
    assert_eq!(offered.device_name, "Ana's iPhone");
    assert_eq!(offered.peer, Some(b.id));
    assert!(!offered.asked);
    // Ben's devices learn nothing of it: only Ana's own devices are told.
    assert_eq!(ben.core.live_elsewhere().get(), None);

    // --- Switch here: the desktop joins with its own keys; the phone leaves by itself.
    assert_eq!(desk.core.switch_here().await.unwrap(), call);
    let at_phone = ana
        .call_until(60, |s| matches!(s.phase, CallPhase::Ended(_)))
        .await;
    assert_eq!(
        (at_phone.phase, at_phone.elsewhere.as_deref()),
        (CallPhase::Ended(EndReason::Moved), Some("Ana's MacBook"))
    );
    let at_desk = desk
        .call_until(30, |s| {
            s.id == call
                && s.phase == CallPhase::Connected
                && s.participants.iter().any(|p| p.account == Some(b.id))
        })
        .await;
    assert_eq!(at_desk.carried_from.as_deref(), Some("Ana's iPhone"));
    assert_eq!(at_desk.code, ben_sees_phone.code, "one call, one code");
    // Ben sees Ana once, now the desktop, and hears it; the desktop hears Ben.
    let ben_sees_desk = ben
        .call_until(30, |s| {
            s.participants.len() == 1
                && s.participants[0].account == Some(a.id)
                && s.participants[0].identity != phone_identity
        })
        .await;
    assert!(
        hears_tone_from(&mut ben_tracks, &ben_sees_desk.participants[0].identity, 30).await,
        "ben didn't hear ana's desktop"
    );
    let ben_identity = at_desk
        .participants
        .iter()
        .find(|p| p.account == Some(b.id))
        .unwrap()
        .identity
        .clone();
    assert!(
        hears_tone_from(&mut desk_tracks, &ben_identity, 30).await,
        "ana's desktop didn't hear ben"
    );
    // The phone now offers the call back.
    let back = elsewhere_until(&ana, 30, |e| e.as_ref().is_some_and(|e| e.call == call))
        .await
        .unwrap();
    assert_eq!(back.device_name, "Ana's MacBook");

    // --- Move to…: the desktop asks the phone, which rings softly and picks it up.
    desk.core.move_call_to(a.device).await.unwrap();
    assert_eq!(
        desk.core.call().get().and_then(|s| s.moving_to),
        Some("Ana's iPhone".to_owned()),
        "the desktop names the phone as the phone named itself"
    );
    elsewhere_until(&ana, 30, |e| e.as_ref().is_some_and(|e| e.asked))
        .await
        .unwrap();
    assert_eq!(ana.core.switch_here().await.unwrap(), call);
    let left_desk = desk
        .call_until(60, |s| matches!(s.phase, CallPhase::Ended(_)))
        .await;
    assert_eq!(
        (left_desk.phase, left_desk.elsewhere.as_deref()),
        (CallPhase::Ended(EndReason::Moved), Some("Ana's iPhone"))
    );
    ana.call_until(30, |s| {
        s.id == call
            && s.phase == CallPhase::Connected
            && s.participants.iter().any(|p| p.account == Some(b.id))
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        !ended_at_ben.load(Ordering::SeqCst),
        "ben's call ended while it moved"
    );
    assert_eq!(
        most_anas.load(Ordering::SeqCst),
        1,
        "ben saw ana more than once"
    );

    // --- Ben hangs up: the call ends on the phone, and nobody is offered it any more.
    ben.core.hang_up().unwrap();
    ana.call_until(30, |s| {
        matches!(s.phase, CallPhase::Ended(EndReason::Hangup))
    })
    .await;
    elsewhere_until(&desk, 30, Option::is_none).await;
    elsewhere_until(&ana, 30, Option::is_none).await;

    // --- One entry a call on each device, saying where it went.
    let on_phone = until(&mut ana.core.call_history().changes(), 10, |h| {
        h.iter()
            .find(|r| r.id == call && r.elsewhere.is_none())
            .cloned()
    })
    .await;
    assert!(
        on_phone.secs >= 1,
        "the phone's entry counts the whole call"
    );
    assert_eq!(
        ana.core
            .call_history()
            .get()
            .iter()
            .filter(|r| r.id == call)
            .count(),
        1
    );
    // One history across the devices: the phone held the call to its end, so the desktop's
    // entry becomes the phone's, with the whole call's length (not the desktop's share).
    let on_desk = until(&mut desk.core.call_history().changes(), 20, |h| {
        h.iter()
            .find(|r| r.id == call && r.secs >= on_phone.secs.saturating_sub(1))
            .cloned()
    })
    .await;
    assert_eq!(on_desk.elsewhere.as_deref(), Some("Ana's iPhone"));
    assert_eq!(on_desk.direction, on_phone.direction);
    assert_eq!(
        desk.core
            .call_history()
            .get()
            .iter()
            .filter(|r| r.id == call)
            .count(),
        1
    );

    // Clearing it on one device clears it on the other.
    ana.core.clear_call_history(Some(vec![call])).await.unwrap();
    until(&mut desk.core.call_history().changes(), 20, |h| {
        (!h.iter().any(|r| r.id == call)).then_some(())
    })
    .await;
    for t in tones {
        t.abort();
    }
    for p in [ana, desk, ben] {
        p.stop().await;
    }
}

/// A call link's call moves too (D-0319): Ana's phone made the link and is in its call with
/// Ben; her linked desktop carries it on with the link's grant and its own keys. Ben sees Ana
/// once throughout, never an unidentified tile for a moment (a newcomer waits for its hello),
/// and the phone leaves by itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_link_call_moves_in_place_with_no_one_shown_twice() {
    let Some(stack) = servers().await else {
        eprintln!("call_switch: no stack, skipped");
        return;
    };
    let data = tempfile::tempdir().unwrap();
    let ep = &stack.endpoint;
    let (mut ana, ana_media) = Phone::with_media("ana", data.path().join("ana"), ep).await;
    let (mut desk, desk_media) =
        Phone::with_media("ana's desktop", data.path().join("desk"), ep).await;
    let (mut ben, ben_media) = Phone::with_media("ben", data.path().join("ben"), ep).await;
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let a = ana.register(&format!("lana{suffix}")).await;
    ben.register(&format!("lben{suffix}")).await;
    ana.core
        .set_profile("Ana".into(), String::new())
        .await
        .unwrap();
    ben.core
        .set_profile("Ben".into(), String::new())
        .await
        .unwrap();
    let code = desk.core.link_code().await.unwrap();
    let (accepted, linked) = tokio::join!(desk.core.accept_link(), ana.core.link_device(code));
    linked.unwrap();
    let LinkStep::Linked(_) = accepted.unwrap() else {
        panic!("the desktop wasn't linked");
    };
    desk.event(30, |e| (*e == CoreEvent::Published).then_some(()))
        .await;
    until(&mut desk.core.link().changes(), 60, |l| {
        (*l == Link::Connected).then_some(())
    })
    .await;
    ana.core.set_device_name("Ana's iPhone");
    desk.core.set_device_name("Ana's ThinkPad");
    let tones = [tone(&ana_media), tone(&desk_media), tone(&ben_media)];

    // Ana's phone opens its link's call; Ben comes in from the lobby.
    let link = ana
        .core
        .create_call_link("Standup".into(), false, true)
        .await
        .unwrap();
    let call = ana.core.join_call_link(link.url.clone()).await.unwrap();
    ana.call_until(30, |s| s.id == call && s.phase == CallPhase::Connected)
        .await;
    ben.core.join_call_link(link.url.clone()).await.unwrap();
    let guest = ana
        .call_until(30, |s| {
            s.link.as_ref().is_some_and(|l| !l.waiting.is_empty())
        })
        .await
        .link
        .unwrap()
        .waiting
        .remove(0);
    ana.core.admit(guest.handle, true).await.unwrap();
    ben.call_until(30, |s| {
        s.id == call && s.participants.iter().any(|p| p.account == Some(a.id))
    })
    .await;

    // From here on, Ben's view: Ana at most once, and no one unidentified.
    let most_anas = Arc::new(AtomicUsize::new(0));
    let unknown = Arc::new(AtomicBool::new(false));
    {
        let (most, unknown) = (Arc::clone(&most_anas), Arc::clone(&unknown));
        let mut changes = ben.core.call().changes();
        tokio::spawn(async move {
            while let Some(s) = changes.next().await {
                let Some(s) = s else { continue };
                let anas = s
                    .participants
                    .iter()
                    .filter(|p| p.account == Some(a.id))
                    .count();
                most.fetch_max(anas, Ordering::SeqCst);
                if s.participants.iter().any(|p| p.account.is_none()) {
                    unknown.store(true, Ordering::SeqCst);
                }
            }
        });
    }

    // The desktop is offered the link's call and carries it on; the phone leaves by itself.
    let offer = elsewhere_until(&desk, 30, Option::is_some).await.unwrap();
    assert_eq!(offer.device_name, "Ana's iPhone");
    desk.core.switch_here().await.unwrap();
    desk.call_until(30, |s| s.id == call && s.phase == CallPhase::Connected)
        .await;
    let moved = ana
        .call_until(30, |s| matches!(s.phase, CallPhase::Ended(_)))
        .await;
    assert_eq!(moved.phase, CallPhase::Ended(EndReason::Moved));
    assert_eq!(moved.elsewhere.as_deref(), Some("Ana's ThinkPad"));
    // Ben still has his call, with Ana (now her desktop) in it once.
    tokio::time::sleep(Duration::from_secs(5)).await;
    let at_ben = ben.core.call().get().unwrap();
    assert_eq!(at_ben.phase, CallPhase::Connected);
    assert_eq!(
        at_ben
            .participants
            .iter()
            .filter(|p| p.account == Some(a.id))
            .count(),
        1
    );
    assert_eq!(most_anas.load(Ordering::SeqCst), 1, "ben saw ana twice");
    assert!(
        !unknown.load(Ordering::SeqCst),
        "ben saw an unidentified tile while the call moved"
    );
    ben.core.hang_up().unwrap();
    desk.core.hang_up().unwrap();
    for t in tones {
        t.abort();
    }
    for p in [ana, desk, ben] {
        p.stop().await;
    }
}
