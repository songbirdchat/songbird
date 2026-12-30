//! The checks prove themselves: each property is shown a history that breaks it and must say so,
//! naming that property. The histories start from a real run that passes.
#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

use songbird_sim_checks::{Outcome, Report, check, check_service_view};
use songbird_sim_core::scenario::Expect;
use songbird_sim_core::{Command, Event, Kind, Run, RunEnd, World};

fn world() -> World {
    World::preset("platform-six").unwrap()
}

/// Everyone gets m1, and Lia d1 by herself; Lia's signal goes and comes back twice; Noa leaves;
/// everyone else gets m2 and reads it. Mara writes m3 with no signal, Noa joins again meanwhile,
/// and m3 waits until Mara says it may go to her too.
fn good() -> Vec<Event> {
    let mut run = Run::new(world(), 11);
    let send = |from: &str, to: &str, id: &str| Command::Send {
        from: from.into(),
        to: to.into(),
        fixture: "platform-4".into(),
        id: id.into(),
    };
    let member = |add: bool| {
        let (by, group, person) = ("mara.phone".into(), GROUP.into(), "noa".into());
        if add {
            Command::Add { by, group, person }
        } else {
            Command::Remove { by, group, person }
        }
    };
    give(&mut run, &send("mara.phone", GROUP, "m1"), 8_000);
    give(&mut run, &send("mara.phone", "lia", "d1"), 4_000);
    for _ in 0..2 {
        let device = || "lia.phone".into();
        give(&mut run, &Command::Disconnect { device: device() }, 1_000);
        give(&mut run, &Command::Reconnect { device: device() }, 5_000);
    }
    give(&mut run, &member(false), 9_000);
    give(&mut run, &send("mara.phone", GROUP, "m2"), 9_000);
    for device in ["lia.phone", "sami.phone"] {
        let (device, chat) = (device.into(), GROUP.into());
        give(&mut run, &Command::Open { device, chat }, 9_000);
    }
    let laptop = || "mara.laptop".into();
    give(&mut run, &Command::Disconnect { device: laptop() }, 100);
    give(&mut run, &send("mara.laptop", GROUP, "m3"), 100);
    give(&mut run, &member(true), 9_000);
    give(&mut run, &Command::Reconnect { device: laptop() }, 60_000);
    let (device, id) = (laptop(), "m3".into());
    let review = Command::Review {
        device,
        id,
        send: true,
    };
    give(&mut run, &review, 30_000);
    let from = || "mara.phone".to_owned();
    let photo = Command::SendFile {
        from: from(),
        to: GROUP.into(),
        fixture: "platform-sign".into(),
        id: "photo".into(),
        bytes: 40_000_000,
    };
    give(&mut run, &photo, 40_000);
    let call = Command::Call {
        from: from(),
        to: GROUP.into(),
        video: true,
        id: "call".into(),
    };
    give(&mut run, &call, 3_000);
    let device = || "lia.phone".to_owned();
    give(&mut run, &Command::Answer { device: device() }, 5_000);
    give(&mut run, &Command::HangUp { device: device() }, 1_000);
    give(&mut run, &Command::HangUp { device: from() }, 90_000);
    run.engine().events().to_vec()
}

const GROUP: &str = "platform-six";

fn give(run: &mut Run, c: &Command, wait: u64) {
    run.give(c).unwrap();
    run.advance_until(run.engine().now() + wait, u64::MAX);
}

fn judge(events: &[Event]) -> Report {
    check(&world(), events, RunEnd::Settled, &Expect::new())
}

fn find(events: &[Event], kind: Kind, item: &str, device: &str) -> usize {
    events
        .iter()
        .position(|e| {
            e.kind == kind
                && (item.is_empty() || e.item.as_deref() == Some(item))
                && (device.is_empty() || e.actor == device || e.device.as_deref() == Some(device))
        })
        .unwrap_or_else(|| panic!("no {kind:?} of {item} at {device}"))
}

fn red(property: &str, events: &[Event]) {
    let r = judge(events);
    assert_eq!(r.outcome, Outcome::Failed, "{property}: {}", r.because);
    assert!(
        r.findings.iter().any(|f| f.invariant == property),
        "{property} not named in {:?}",
        r.findings
    );
}

#[test]
fn the_real_history_passes_and_exercises_the_checks() {
    let r = judge(&good());
    assert_eq!(r.outcome, Outcome::Passed, "{:?}", r.findings);
    let idle: Vec<_> = r
        .checks
        .iter()
        .filter(|c| c.checked == 0 && c.invariant != WOKEN)
        .map(|c| c.invariant.as_str())
        .collect();
    assert!(idle.is_empty(), "never tested: {idle:?}");
    assert_eq!((r.counts.messages, r.counts.held), (5, 1));
}

/// Lia's phone comes back after 31 days: one entry of the group is gone, a later one isn't.
fn after_a_month() -> Vec<Event> {
    const DAY: u64 = 86_400_000;
    let mut run = Run::new(world(), 82);
    let lia = || "lia.phone".to_owned();
    let say = |id: &str, fixture: &str| Command::Send {
        from: "mara.phone".into(),
        to: GROUP.into(),
        fixture: fixture.into(),
        id: id.into(),
    };
    give(&mut run, &Command::Disconnect { device: lia() }, 1_000);
    give(&mut run, &say("early", "platform-4"), 30 * DAY + 100_000);
    give(&mut run, &say("late", "under-the-clock"), DAY);
    give(&mut run, &Command::Reconnect { device: lia() }, 60_000);
    run.engine().events().to_vec()
}

const WOKEN: &str = "closed-phone-woken";

/// Lia's app is closed, and a wake-up brings her a group message.
#[test]
fn a_closed_phone_that_nobody_wakes() {
    let mut run = Run::new(world(), 84);
    let device = "lia.phone".to_owned();
    give(&mut run, &Command::Suspend { device }, 5_000);
    let send = Command::Send {
        from: "mara.phone".into(),
        to: GROUP.into(),
        fixture: "platform-4".into(),
        id: "m1".into(),
    };
    give(&mut run, &send, 60_000);
    let mut events = run.engine().events().to_vec();
    let r = judge(&events);
    assert_eq!(r.outcome, Outcome::Passed, "{:?}", r.findings);
    assert!(
        r.checks
            .iter()
            .any(|c| c.invariant == WOKEN && c.checked > 0)
    );

    let push = events[find(&events, Kind::PushSent, "", "lia.phone")].id;
    events.retain(|e| {
        e.id < push || e.actor != "lia.phone" && e.device.as_deref() != Some("lia.phone")
    });
    red(WOKEN, &events);
}

#[test]
fn messages_are_gone_and_nobody_says_so() {
    let mut events = after_a_month();
    assert_eq!(judge(&events).outcome, Outcome::Passed);
    events.retain(|e| e.kind != Kind::Missed);
    red("no-silent-gap", &events);
}

#[test]
fn messages_are_said_to_be_gone_and_are_not() {
    let mut events = good();
    let mut e = events[find(&events, Kind::Applied, "", "lia.phone")].clone();
    e.id = events.last().map_or(0, |l| l.id + 1);
    e.t = events.last().map_or(0, |l| l.t);
    e.kind = Kind::Missed;
    e.outcome = Some("certain".into());
    events.push(e);
    red("no-silent-gap", &events);
}

#[test]
fn accepted_before_it_is_stored() {
    let mut h = good();
    let at = find(&h, Kind::Accepted, "m1", "mara.phone");
    let early = h.remove(at);
    let store = find(&h, Kind::Appended, "m1", "");
    h.insert(store, early);
    red("store-first", &h);

    let mut h = good();
    let at = find(&h, Kind::Accepted, "d1", "mara.phone");
    let early = h.remove(at);
    let store = find(&h, Kind::Stored, "d1", "");
    h.insert(store, early);
    red("store-first", &h);
}

#[test]
fn a_bubble_shown_twice() {
    let mut h = good();
    let at = find(&h, Kind::Shown, "m1", "lia.phone");
    let again = h[at].clone();
    h.insert(at + 1, again);
    red("one-copy", &h);
}

#[test]
fn an_eligible_message_missing_after_healing() {
    let mut h = good();
    h.retain(|e| {
        !(e.item.as_deref() == Some("d1") && e.actor == "lia.phone"
            || e.kind == Kind::AckApplied && e.device.as_deref() == Some("lia.phone")
            || e.kind == Kind::AckSent && e.actor == "lia.phone")
    });
    red("progress", &h);

    // In a group: the log's last entries never read.
    let mut h = good();
    let at = find(&h, Kind::Appended, "m3", "");
    let rest = h.split_off(at + 1);
    h.extend(rest.into_iter().filter(|e| e.actor != "sami.phone"));
    red("progress", &h);
}

#[test]
fn read_when_nobody_opened_it() {
    let mut h = good();
    h.retain(|e| e.kind != Kind::Opened);
    red("honest-status", &h);
}

#[test]
fn delivered_when_someone_never_got_it() {
    let mut h = good();
    h.retain(|e| !(e.kind == Kind::Shown && e.actor == "lia.phone"));
    red("honest-status", &h);
}

#[test]
fn stored_for_someone_who_had_left() {
    let mut h = good();
    let at = find(&h, Kind::Queued, "d1", "");
    let mut extra = h[at].clone();
    extra.device = Some("noa.phone".into());
    extra.seq = Some(999);
    h.insert(at + 1, extra);
    red("only-listed-devices", &h);

    // In a group: an entry read by someone who was out when it was written.
    let mut h = good();
    let at = find(&h, Kind::Applied, "m2", "lia.phone");
    let mut leak = h[at].clone();
    leak.actor = "noa.phone".into();
    h.insert(at + 1, leak);
    red("right-audience", &h);
}

#[test]
fn a_message_that_reaches_someone_who_joined_after_it() {
    let mut h = good();
    h.retain(|e| e.kind != Kind::Approved);
    red("no-wider-audience", &h);
}

#[test]
fn a_log_with_a_gap_a_second_entry_or_a_skipped_one() {
    let mut h = good();
    let at = find(&h, Kind::Appended, "m2", "");
    h[at].seq = h[at].seq.map(|s| s + 1);
    red("one-entry-per-slot", &h);

    let mut h = good();
    let at = find(&h, Kind::Applied, "m2", "lia.phone");
    h[at].item = Some("m1".into());
    red("one-entry-per-slot", &h);

    let mut h = good();
    let at = find(&h, Kind::Applied, "m2", "lia.phone");
    h.remove(at);
    red("log-in-order", &h);
}

#[test]
fn an_older_connection_that_takes_over() {
    let mut h = good();
    let opens: Vec<usize> = (0..h.len())
        .filter(|i| h[*i].kind == Kind::SessionOpen && h[*i].device.as_deref() == Some("lia.phone"))
        .collect();
    let [first, second] = opens[..2] else {
        panic!("two connections")
    };
    let (a, b) = (h[first].parents.clone(), h[second].parents.clone());
    h[first].parents = b;
    h[second].parents = a;
    red("newest-connection-wins", &h);
}

#[test]
fn shown_to_someone_who_had_left() {
    let mut h = good();
    let at = find(&h, Kind::Shown, "m2", "lia.phone");
    let mut leak = h[at].clone();
    leak.actor = "noa.phone".into();
    h.insert(at + 1, leak);
    red("shown-to-members", &h);
}

#[test]
fn someone_in_the_chat_left_out() {
    let mut h = good();
    let at = find(&h, Kind::Queued, "d1", "lia.phone");
    h.remove(at);
    red("only-listed-devices", &h);
}

#[test]
fn acknowledged_before_it_is_saved() {
    let mut h = good();
    let at = find(&h, Kind::AckSent, "", "lia.phone");
    let early = h.remove(at);
    let saved = find(&h, Kind::Saved, "d1", "lia.phone");
    h.insert(saved, early);
    red("ack-saved", &h);
}

#[test]
fn acknowledged_past_what_was_sent() {
    let mut h = good();
    let at = find(&h, Kind::AckApplied, "", "lia.phone");
    h[at].seq = Some(500);
    red("ack-within-sent", &h);
}

#[test]
fn numbering_order_epoch_status_window_and_retention() {
    let mut h = good();
    let at = find(&h, Kind::Queued, "d1", "lia.phone");
    h[at].seq = Some(7);
    red("seq-without-gaps", &h);

    let mut h = good();
    let at = find(&h, Kind::Saved, "d1", "lia.phone");
    let again = h[at].clone();
    h.insert(at + 1, again);
    red("saved-in-order", &h);

    let mut h = good();
    let at = find(&h, Kind::GroupChanged, "", "noa");
    h[at].n = Some(4);
    red("one-change-per-epoch", &h);

    let mut h = good();
    let mut back = h[find(&h, Kind::Status, "m1", "mara.phone")].clone();
    back.outcome = Some("failed".into());
    h.push(back);
    red("status-forward", &h);

    let mut h = good();
    let at = find(&h, Kind::Offered, "d1", "lia.phone");
    h[at].seq = Some(5_000);
    red("bounded-in-flight", &h);

    let mut h = good();
    let at = find(&h, Kind::Offered, "d1", "lia.phone");
    h[at].t = 31 * 24 * 3_600_000;
    red("retention", &h);
}

#[test]
fn a_read_receipt_from_someone_who_turned_them_off() {
    let mut h = good();
    let mut off = h[find(&h, Kind::Command, "", "")].clone();
    off.device = Some("lia".into());
    off.outcome = Some("read_receipts".into());
    off.n = Some(0);
    h.insert(0, off);
    red("read-receipts-off", &h);
}

#[test]
fn a_name_in_the_service_view() {
    let run = Run::new(world(), 1);
    let mut v = serde_json::to_value(run.engine().service_view()).unwrap();
    assert_eq!(check_service_view(&v), Ok(()));
    v["logs"][0]["name"] = "Platform six".into();
    assert_eq!(check_service_view(&v), Err("/logs/0/name".into()));
    let mut v = serde_json::to_value(run.engine().service_view()).unwrap();
    v["sessions"][0]["device"] = "lia.phone".into();
    assert!(
        check_service_view(&v).is_err(),
        "an alias under a listed field"
    );
}

#[test]
fn nothing_happening_or_a_fault_that_never_fires_proves_nothing() {
    let r = check(&world(), &[], RunEnd::Finished, &Expect::new());
    assert_eq!(r.outcome, Outcome::Inconclusive);
    let mut run = Run::new(world(), 1);
    run.give(&Command::Arm {
        hook: songbird_sim_core::Hook::BeforeMailboxAckApply,
        device: "lia.phone".into(),
        covers: Some("never-sent".into()),
        times: 1,
        effect: songbird_sim_core::Effect::Drop,
        delay_ms: None,
    })
    .unwrap();
    run.give(&Command::Send {
        from: "mara.phone".into(),
        to: "lia".into(),
        fixture: "hello".into(),
        id: "m1".into(),
    })
    .unwrap();
    run.advance_until(20_000, u64::MAX);
    let r = judge(run.engine().events());
    assert_eq!(r.outcome, Outcome::Inconclusive, "{}", r.because);
    assert!(r.because.contains("0 of 1 armed faults fired"));
    let want = Expect::from([("hook_hits".into(), 1)]);
    let r = check(&world(), run.engine().events(), RunEnd::Settled, &want);
    assert_eq!(
        r.outcome,
        Outcome::Failed,
        "a required fault that never fired"
    );
}

#[test]
fn a_file_opened_with_a_part_missing_or_after_it_was_altered() {
    let mut h = good();
    let at = find(&h, Kind::PartStored, "photo", "");
    h.remove(at);
    red("only-whole-files-open", &h);

    let mut h = good();
    let at = find(&h, Kind::FileOpened, "photo", "lia.phone");
    let mut e = h[at].clone();
    e.kind = Kind::FileAltered;
    h.insert(at, e);
    red("only-whole-files-open", &h);
}

#[test]
fn a_message_stored_for_a_device_off_the_list() {
    let mut h = good();
    let at = find(&h, Kind::Queued, "d1", "lia.phone");
    let mut e = h[at].clone();
    e.device = Some("sami.phone".into());
    e.seq = Some(900);
    h.insert(at + 1, e);
    red("only-listed-devices", &h);

    // Lia gets another device, and the message was stored without it.
    let mut h = good();
    let mut e = h[find(&h, Kind::Accepted, "m1", "")].clone();
    e.kind = Kind::ListSigned;
    e.device = Some("lia.laptop".into());
    e.outcome = Some("linked".into());
    let mut f = e.clone();
    f.kind = Kind::ListInForce;
    f.device = Some("lia".into());
    let at = find(&h, Kind::Accepted, "m1", "");
    h.insert(at, f);
    h.insert(at, e);
    red("only-listed-devices", &h);
}

#[test]
fn a_ring_long_after_the_call_and_a_second_call_at_once() {
    let mut h = good();
    let at = find(&h, Kind::CallRinging, "call", "lia.phone");
    for e in &mut h[at..] {
        e.t += 200_000;
    }
    red("no-stale-ring", &h);

    let mut h = good();
    let at = find(&h, Kind::CallAnswered, "call", "lia.phone");
    let mut e = h[find(&h, Kind::CallRinging, "call", "lia.phone")].clone();
    e.item = Some("another".into());
    h.insert(at + 1, e);
    red("one-call-at-a-time", &h);
}

#[test]
fn someone_in_a_groups_call_who_isnt_in_the_group() {
    let mut h = good();
    let at = find(&h, Kind::RoomJoined, "call", "lia.phone");
    let mut e = h[at].clone();
    e.device = Some("stranger.phone".into());
    h.insert(at + 1, e);
    red("media-only-in-the-room", &h);

    let mut h = good();
    let at = find(&h, Kind::MediaFlows, "call", "");
    let mut e = h[at].clone();
    e.device = Some("noa.phone".into());
    h.insert(at + 1, e);
    red("media-only-in-the-room", &h);
}
