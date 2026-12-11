//! A call link's call (D-0153, D-0223), against the real api, delivery and LiveKit on the
//! compose stack: the link's maker joins straight in; a stranger waits in its lobby until the
//! maker lets them in; each side's sender key comes from the device the other's card names, so
//! each side's audio decrypts at the other and each is named by their account; a raised hand
//! and the link's name arrive sealed on the data channel; someone turned away from the lobby
//! hears so; a revoked link can't be joined.
//!
//! Needs the stack, as `two_cores.rs` says.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    reason = "tests"
)]

mod common;

use common::phone::{Phone, hears_tone, tone};
use common::{random_key, servers};
use songbird_session::{CallError, CallPhase, CoreError, EndReason};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_link_call_lets_strangers_in_from_its_lobby_with_their_own_keys() {
    let Some(stack) = servers().await else {
        eprintln!("call_links: no stack, skipped");
        return;
    };
    let ep = &stack.endpoint;
    let data = tempfile::tempdir().unwrap();
    let suffix = format!(
        "{:x}",
        u32::from_le_bytes(random_key()[..4].try_into().unwrap())
    );
    let (mut ana, ana_media) = Phone::with_media("ana", data.path().join("ana"), ep).await;
    let (mut ben, ben_media) = Phone::with_media("ben", data.path().join("ben"), ep).await;
    let (mut cy, _cy_media) = Phone::with_media("cy", data.path().join("cy"), ep).await;
    let a = ana.register(&format!("kana{suffix}")).await;
    let b = ben.register(&format!("kben{suffix}")).await;
    cy.register(&format!("kcy{suffix}")).await;
    ana.core
        .set_profile("Ana".into(), String::new())
        .await
        .unwrap();
    ben.core
        .set_profile("Ben".into(), String::new())
        .await
        .unwrap();
    cy.core
        .set_profile("Cy".into(), String::new())
        .await
        .unwrap();

    // --- The maker joins its own link straight in.
    let link = ana
        .core
        .create_call_link("Standup".into(), false, true)
        .await
        .unwrap();
    let tones = [tone(&ana_media), tone(&ben_media)];
    let call = ana.core.join_call_link(link.url.clone()).await.unwrap();
    let at_ana = ana
        .call_until(30, |s| s.id == call && s.phase == CallPhase::Connected)
        .await;
    let l = at_ana.link.expect("a link call");
    assert!(l.admin && l.lobby);
    assert_eq!(l.title, "Standup");
    assert_eq!(at_ana.code, None, "a link call has no shared code");

    // --- A stranger waits in the lobby; the maker sees their card and lets them in.
    let waiting = ben.core.join_call_link(link.url.clone()).await.unwrap();
    assert_ne!(waiting, call, "the lobby's id is a placeholder");
    assert_eq!(
        ben.core.call().get().map(|s| s.phase),
        Some(CallPhase::Lobby)
    );
    let guest = ana
        .call_until(30, |s| {
            s.link.as_ref().is_some_and(|l| !l.waiting.is_empty())
        })
        .await
        .link
        .unwrap()
        .waiting
        .remove(0);
    assert_eq!((guest.account, guest.name.as_str()), (b.id, "Ben"));
    ana.core.admit(guest.handle, true).await.unwrap();

    // --- In: each is named by the account whose device sent their key, and the link's name
    // came from its maker.
    let at_ben = ben
        .call_until(30, |s| {
            s.id == call
                && s.phase == CallPhase::Connected
                && s.participants.iter().any(|p| p.account == Some(a.id))
                && s.link.as_ref().is_some_and(|l| l.title == "Standup")
        })
        .await;
    let ana_there = at_ben
        .participants
        .iter()
        .find(|p| p.account == Some(a.id))
        .unwrap();
    assert_eq!(ana_there.name.as_deref(), Some("Ana"));
    assert!(!at_ben.link.unwrap().admin);
    ana.call_until(30, |s| {
        s.participants
            .iter()
            .any(|p| p.account == Some(b.id) && p.name.as_deref() == Some("Ben"))
    })
    .await;
    assert!(
        hears_tone(&ben_media, 30).await,
        "ben didn't hear ana's audio"
    );
    assert!(
        hears_tone(&ana_media, 30).await,
        "ana didn't hear ben's audio"
    );

    // --- A raised hand, sealed under the link.
    ben.core.set_hand(true).unwrap();
    ana.call_until(30, |s| {
        s.participants
            .iter()
            .any(|p| p.account == Some(b.id) && p.hand)
    })
    .await;

    // --- Someone turned away from the lobby hears so.
    cy.core.join_call_link(link.url.clone()).await.unwrap();
    let guest = ana
        .call_until(30, |s| {
            s.link.as_ref().is_some_and(|l| !l.waiting.is_empty())
        })
        .await
        .link
        .unwrap()
        .waiting
        .remove(0);
    assert_eq!(guest.name, "Cy");
    ana.core.admit(guest.handle, false).await.unwrap();
    assert_eq!(
        cy.call_until(30, |s| matches!(s.phase, CallPhase::Ended(_)))
            .await
            .phase,
        CallPhase::Ended(EndReason::NotAdmitted)
    );

    // --- Ben leaves; ana sees it.
    ben.core.hang_up().unwrap();
    ana.call_until(30, |s| s.participants.is_empty()).await;
    ana.core.hang_up().unwrap();
    for t in tones {
        t.abort();
    }

    // --- A revoked link can't be joined.
    ana.core.revoke_call_link(link.url.clone()).await.unwrap();
    let gone = ben.core.join_call_link(link.url).await;
    assert!(
        matches!(gone, Err(CoreError::Call(CallError::LinkGone))),
        "{gone:?}"
    );
    for p in [ana, ben, cy] {
        p.stop().await;
    }
}
