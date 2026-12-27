//! The brief's own regression fixture, and what makes a run repeatable.
#![allow(clippy::unwrap_used, clippy::print_stdout, reason = "tests")]

use songbird_sim_core::{Command, Kind, Run, RunEnd, Scenario, World};

const LOST_ACK: &str = include_str!("../../../tests/simulation/scenarios/lost-ack-one-copy.json");

#[test]
fn a_lost_ack_offers_twice_and_shows_once() {
    let s = Scenario::parse(LOST_ACK).unwrap();
    let (run, end) = Run::play(&s).unwrap();
    for e in run.engine().events() {
        println!(
            "{:>4} {:>7} {:<14} {:<12} {:<12} {:<14} seq={:?} n={:?} {:?} <- {:?}",
            e.id,
            e.t,
            e.kind.wire(),
            e.actor,
            e.device.as_deref().unwrap_or(""),
            e.item.as_deref().unwrap_or(""),
            e.seq,
            e.n,
            e.outcome,
            e.parents
        );
    }
    let on = |k: Kind, device: &str| {
        run.engine()
            .events()
            .iter()
            .filter(|e| {
                e.kind == k
                    && e.item.as_deref() == Some("m1")
                    && (e.actor == device || e.device.as_deref() == Some(device))
            })
            .count()
    };
    assert_eq!(end, RunEnd::Settled);
    assert_eq!(run.engine().hook_hits(), 1);
    // The first is written to the connection the tunnel had already killed: the service learns
    // that only from its idle timeout, or from Lia's next connection.
    assert_eq!(on(Kind::Offered, "lia.phone"), 3);
    assert_eq!(on(Kind::OfferLost, "lia.phone"), 1);
    assert_eq!(
        on(Kind::Received, "lia.phone"),
        2,
        "a phone's new client resumes from 0"
    );
    assert_eq!(
        on(Kind::CopyDropped, "lia.phone"),
        1,
        "the message ID stops the second"
    );
    assert_eq!(on(Kind::Shown, "lia.phone"), 1);
}

/// The same fault on a computer, whose client lives through it: its next `Auth` repeats the lost
/// ACK, so the service has nothing to offer again.
#[test]
fn a_desktop_repeats_its_ack_and_is_offered_nothing_again() {
    let s = Scenario::parse(
        r#"{"schema":1,"id":"desktop","seed":"4207","world":"linked-pair","actions":[
            {"at_ms":0,"op":"arm","hook":"before_mailbox_ack_apply","device":"noa.desktop","covers":"m1","times":1,"effect":"drop_and_disconnect"},
            {"at_ms":50,"op":"send","from":"mara.phone","to":"noa","fixture":"platform-4","id":"m1"},
            {"at_ms":2500,"op":"reconnect","device":"noa.desktop"}],
            "finish":{"drain_budget_ms":120000,"max_events":50000}}"#,
    )
    .unwrap();
    let (run, end) = Run::play(&s).unwrap();
    assert_eq!(end, RunEnd::Settled);
    let at = |k: Kind| {
        run.engine()
            .events()
            .iter()
            .filter(|e| {
                e.kind == k
                    && e.item.as_deref() == Some("m1")
                    && (e.actor == "noa.desktop" || e.device.as_deref() == Some("noa.desktop"))
            })
            .count()
    };
    assert_eq!(run.engine().hook_hits(), 1);
    assert_eq!((at(Kind::Offered), at(Kind::Shown)), (1, 1));
    assert!(run.engine().events().iter().any(|e| {
        e.kind == Kind::AckApplied
            && e.device.as_deref() == Some("noa.desktop")
            && e.outcome.as_deref() == Some("auth")
    }));
}

#[test]
fn the_same_seed_gives_the_same_trace_and_another_does_not() {
    let s = Scenario::parse(LOST_ACK).unwrap();
    let a = Run::play(&s).unwrap().0.digest();
    assert_eq!(a, Run::play(&s).unwrap().0.digest());
    let mut other = s;
    other.seed = "4208".into();
    assert_ne!(a, Run::play(&other).unwrap().0.digest());
}

#[test]
fn any_moment_can_be_reached_again_and_branched() {
    let mut run = Run::new(World::preset("platform-six").unwrap(), 7);
    let send = |id: &str| Command::Send {
        from: "mara.phone".into(),
        to: "platform-six".into(),
        fixture: "platform-4".into(),
        id: id.into(),
    };
    for i in 0..12 {
        run.give(&send(&format!("m{i}"))).unwrap();
        run.advance_until(run.engine().now() + 900, 1_000_000);
    }
    assert!(
        run.engine().steps() > 1_024,
        "checkpoints are in play: {}",
        run.engine().steps()
    );
    let whole = run.engine().events().to_vec();
    let all = u64::try_from(whole.len()).unwrap();
    for id in [1, 40, all / 3, all * 4 / 5, all] {
        let back = run.at_event(id);
        let n = back.engine().events().len();
        assert!(n >= usize::try_from(id).unwrap());
        assert_eq!(back.engine().events(), &whole[..n], "event {id}");
        // Playing on from there gives the same future.
        let mut again = back.clone();
        for i in run.inputs().iter().skip(again.inputs().len()) {
            again.advance_until(i.at_ms, u64::MAX);
            again.give(&i.command).unwrap();
        }
        again.advance_until(run.engine().now(), u64::MAX);
        assert_eq!(again.digest(), run.digest(), "event {id}");
        // A branch differs and leaves the original alone.
        let mut branch = back;
        branch
            .give(&Command::Disconnect {
                device: "lia.phone".into(),
            })
            .unwrap();
        branch.advance_until(run.engine().now(), u64::MAX);
        assert_ne!(branch.digest(), run.digest());
    }
    assert_eq!(run.engine().events(), &whole[..]);
}
