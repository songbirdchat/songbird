//! Two synthetic participants in a fresh private group.
#![allow(
    clippy::unwrap_used,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "isolated stack scenario"
)]
mod common;
use common::{
    phone::{Phone, hears_tone, tone},
    random_key, servers,
};
use songbird_session::{CallPhase, CoreEvent, Received};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn member_starts_and_removal_ends_the_room() {
    let Some(stack) = servers().await else { return };
    let data = tempfile::tempdir().unwrap();
    let (mut owner, ear) =
        Phone::with_media("owner", data.path().join("owner"), &stack.endpoint).await;
    let (mut member, mic) =
        Phone::with_media("member", data.path().join("member"), &stack.endpoint).await;
    let suffix = u32::from_le_bytes(random_key().first_chunk().copied().unwrap());
    let a = owner.register(&format!("anna{suffix:x}")).await;
    let b = member.register(&format!("ben{suffix:x}")).await;
    owner
        .core
        .set_profile("Owner".into(), String::new())
        .await
        .unwrap();
    member
        .core
        .set_profile("Member".into(), String::new())
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let first = member
        .core
        .send_text(a.id, "hello".into(), None)
        .await
        .unwrap();
    assert_eq!(owner.receives(b.id).await, first);
    owner.core.accept_request(b.id).await.unwrap();
    owner.core.send_text(b.id, "hi".into(), None).await.unwrap();
    member.receives(a.id).await;
    let g = owner
        .core
        .create_group("Calls".into(), vec![b.id])
        .await
        .unwrap();
    member
        .event(30, |e| {
            matches!(e,CoreEvent::Received(Received::GroupUpdated{group,..}) if *group==g)
                .then_some(())
        })
        .await;
    for phone in [&owner, &member] {
        phone.core.set_app_focused(true);
        phone.core.open_chat(g, 50).await.unwrap();
    }
    let mut policy = owner.core.group_info(g).await.unwrap().policy;
    for restricted in [true, false] {
        policy.admins_call = restricted;
        owner.core.set_group_policy(g, policy).await.unwrap();
        wait_policy(&member, g, policy).await;
        if restricted {
            assert!(member.core.start_group_call(g, true).await.is_err());
        }
    }
    // With only admins allowed to post, an ordinary member is a listener.
    policy.admins_send = true;
    owner.core.set_group_policy(g, policy).await.unwrap();
    wait_policy(&member, g, policy).await;
    assert!(member.core.start_group_call(g, true).await.is_err());
    let video = owner.core.start_group_call(g, true).await.unwrap();
    member
        .call_until(30, |s| {
            s.phase == CallPhase::Incoming && s.id == video && s.video
        })
        .await;
    member.core.answer_call().await.unwrap();
    member
        .call_until(30, |s| s.phase == CallPhase::Connected && s.muted)
        .await;
    member.core.set_muted(false).unwrap();
    assert!(member.core.call().get().unwrap().muted);
    assert!(mic.set_camera(true).await.is_err());
    let sound = tone(&ear);
    assert!(hears_tone(&mic, 15).await);
    sound.abort();
    verify_camera(&ear, &mic).await;
    policy.admins_send = false;
    owner.core.set_group_policy(g, policy).await.unwrap();
    for phone in [&owner, &member] {
        phone
            .call_until(30, |s| matches!(s.phase, CallPhase::Ended(_)))
            .await;
    }
    wait_policy(&member, g, policy).await;
    // Competing starters for one branch converge on a single room.
    let (one, two) = tokio::join!(
        member.core.start_group_call(g, false),
        owner.core.start_group_call(g, false)
    );
    let simultaneous = one.unwrap();
    assert_eq!(two.unwrap(), simultaneous);
    for phone in [&owner, &member] {
        phone
            .call_until(30, |s| {
                s.phase == CallPhase::Connected && s.id == simultaneous
            })
            .await;
    }
    policy.admins_call = true;
    owner.core.set_group_policy(g, policy).await.unwrap();
    for phone in [&owner, &member] {
        phone
            .call_until(30, |s| matches!(s.phase, CallPhase::Ended(_)))
            .await;
    }
    // Wait for the intermediate restriction too. Otherwise the old
    // policy matches the restored one before either change arrives.
    wait_policy(&member, g, policy).await;
    policy.admins_call = false;
    owner.core.set_group_policy(g, policy).await.unwrap();
    wait_policy(&member, g, policy).await;
    for phone in [&owner, &member] {
        assert!(
            phone
                .core
                .call()
                .get()
                .is_none_or(|s| matches!(s.phase, CallPhase::Ended(_)))
        );
    }
    let call = member.core.start_group_call(g, false).await.unwrap();
    owner
        .call_until(30, |s| {
            s.phase == CallPhase::Incoming && s.id == call && s.group == Some(g)
        })
        .await;
    owner.core.answer_call().await.unwrap();
    let x = owner
        .call_until(30, |s| {
            s.phase == CallPhase::Connected
                && s.participants.iter().any(|p| p.account == Some(b.id))
        })
        .await;
    let y = member
        .call_until(30, |s| {
            s.phase == CallPhase::Connected
                && s.participants.iter().any(|p| p.account == Some(a.id))
        })
        .await;
    assert!(x.code.is_some() && x.code == y.code);
    let sound = tone(&mic);
    let speaker = &x
        .participants
        .iter()
        .find(|p| p.account == Some(b.id))
        .unwrap()
        .identity;
    assert!(common::phone::hears_participant(&ear, 15, Some(speaker)).await);
    sound.abort();
    owner.core.remove_members(g, vec![b.id]).await.unwrap();
    for phone in [&owner, &member] {
        phone
            .call_until(30, |s| matches!(s.phase, CallPhase::Ended(_)))
            .await;
    }
    member
        .event(30, |e| {
            matches!(e,CoreEvent::Received(Received::RemovedFromGroup{group}) if *group==g)
                .then_some(())
        })
        .await;
    // A locally removed member should not briefly start phone call services.
    let previous = member.core.call().get().map(|state| state.id);
    assert!(member.core.start_group_call(g, false).await.is_err());
    assert!(
        member.core.call().get().map(|state| state.id) == previous,
        "an ineligible call published a fresh call state"
    );
}

async fn wait_policy(phone: &Phone, g: [u8; 16], expected: songbird_session::GroupPolicy) {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        while !phone
            .core
            .group_info(g)
            .await
            .is_ok_and(|info| info.policy == expected)
        {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
}

async fn verify_camera(
    sender: &songbird_ffi::media::LiveKitMedia,
    receiver: &songbird_ffi::media::LiveKitMedia,
) {
    use songbird_ffi::media::MediaEvent;
    use std::time::Duration;
    let mut events = receiver.media_events().unwrap();
    sender.set_camera(true).await.unwrap();
    let mut timer = tokio::time::interval(Duration::from_millis(80));
    let mut ts = 1_000_000;
    let mut y = vec![40u8; 320 * 240];
    for line in y.as_chunks_mut::<320>().0 {
        line.split_at_mut(160).1.fill(210);
    }
    let uv = vec![128u8; 320 * 120];
    tokio::time::timeout(Duration::from_secs(20),async{
        loop {
            tokio::select!{
                _=timer.tick()=>{
                    ts+=80_000;
                    let _=sender.send_camera((320,240),(&y,320),(&uv,320),0,ts);
                }
                event=events.recv()=>{
                    if let MediaEvent::Frame{screen:false,width,height,pixels,..}=event.unwrap() {
                        let w=usize::try_from(width).unwrap();
                        let h=usize::try_from(height).unwrap();
                        assert_eq!(pixels.len(),w*h*4);
                        let mid=w*(h/2)*4;
                        if pixels.get(mid+w).is_some_and(|v|*v<90) && pixels.get(mid+3*w).is_some_and(|v|*v>150){break}
                    }
                }
            }
        }
    }).await.unwrap();
    sender.set_camera(false).await.unwrap();
}
