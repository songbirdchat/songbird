//! Random workloads. Each step picks something that makes sense in the state the world is in
//! now, so races are found where they can happen: a change of members while messages fan out, an
//! app killed while it saves, a phone put away with an ACK owed.

use songbird_sim_core::rng::Stream;
use songbird_sim_core::scenario::{Action, Finish, SCHEMA};
use songbird_sim_core::{Command, Effect, Hook, Run, Scenario, Service, World};

/// Longest recovery a campaign allows: past the client's 30 s backoff cap, the outbox's doubling
/// waits, the 60 s idle timeout and a safety sweep.
pub const DRAIN_MS: u64 = 400_000;

const WORLDS: [&str; 6] = [
    "platform-six",
    "linked-pair",
    "new-laptop",
    "platform-six",
    "two-connected-phones",
    "notice-board",
];

/// A random scenario from `seed`, ending in recovery and a fresh probe. In one run out of three
/// a device stays faulty through the recovery, and everyone else must still make progress.
#[must_use]
pub fn scenario(seed: u64, steps: u64) -> Scenario {
    let mut pick = Stream::new(seed, "workload");
    let world = WORLDS[usize::try_from(pick.below(6)).unwrap_or(0) % WORLDS.len()];
    let mut s = Scenario {
        schema: SCHEMA,
        id: format!("campaign-{seed}"),
        seed: seed.to_string(),
        world: world.into(),
        actions: Vec::new(),
        finish: Finish {
            heal_after_hook: false,
            drain_budget_ms: DRAIN_MS,
            max_events: 400_000,
        },
        expect: std::collections::BTreeMap::new(),
    };
    let Some(w) = World::preset(world) else {
        return s;
    };
    let mut run = Run::new(w.clone(), seed);
    let mut messages = 0;
    let mut calls = 0;
    let give = |run: &mut Run, s: &mut Scenario, c: Command| -> bool {
        let at_ms = run.engine().now();
        let ok = run.give(&c).is_ok();
        if ok {
            s.actions.push(Action { at_ms, command: c });
        }
        ok
    };
    for _ in 0..steps {
        let c = if pick.chance(28) {
            choose_more(&mut pick, &w, &mut messages, &mut calls)
        } else {
            choose(&mut pick, &w, &mut messages)
        };
        give(&mut run, &mut s, c);
        // Short waits land inside a send's flight; long ones let it finish.
        let wait = match pick.below(10) {
            0..=4 => pick.below(120),
            5..=7 => pick.below(2_000),
            8 => pick.below(20_000),
            _ => pick.below(90_000),
        };
        let t = run.engine().now() + wait;
        run.advance_until(t, 100_000);
    }
    let faulty = pick.chance(33).then(|| {
        usize::try_from(pick.below(u64::try_from(w.devices.len()).unwrap_or(1))).unwrap_or(0)
    });
    // Or it ends put away, and its wake-ups must find it.
    let asleep =
        faulty.is_some_and(|f| w.devices[f].platform.is_woken_by_push()) && pick.chance(50);
    recover(&mut run, &mut s, &w, faulty, asleep, give);
    s
}

fn recover(
    run: &mut Run,
    s: &mut Scenario,
    w: &World,
    faulty: Option<usize>,
    asleep: bool,
    give: impl Fn(&mut Run, &mut Scenario, Command) -> bool,
) {
    if let Some(f) = faulty {
        // Everything but one device: that one ends without a signal.
        for service in [
            Service::Store,
            Service::Delivery,
            Service::Objects,
            Service::Push,
            Service::Media,
        ] {
            give(run, s, Command::Service { service, up: true });
        }
        for (i, d) in w.devices.iter().enumerate() {
            let device = d.alias.clone();
            if i == f && !asleep {
                give(run, s, Command::Disconnect { device });
                continue;
            }
            give(
                run,
                s,
                Command::Link {
                    device: device.clone(),
                    latency_ms: 40,
                    jitter_ms: 15,
                    loss_percent: 0,
                    kbps: None,
                },
            );
            give(
                run,
                s,
                Command::Stall {
                    device: device.clone(),
                    on: false,
                },
            );
            give(
                run,
                s,
                Command::Reconnect {
                    device: device.clone(),
                },
            );
            give(
                run,
                s,
                Command::Start {
                    device: device.clone(),
                },
            );
            give(run, s, Command::Resume { device });
        }
    } else {
        give(run, s, Command::Heal {});
    }
    give(run, s, Command::Directory { lag_ms: 0 });
    // The probe comes from someone healthy, once they have had time to connect.
    run.advance_until(run.engine().now() + 35_000, 200_000);
    if let Some(f) = faulty.filter(|_| asleep) {
        let device = w.devices[f].alias.clone();
        give(run, s, Command::Suspend { device });
        run.advance_until(run.engine().now() + 5_000, 200_000);
    }
    let from = (0..w.devices.len())
        .find(|d| Some(*d) != faulty)
        .unwrap_or(0);
    let to = w.groups.first().map_or_else(
        || w.people[1 - w.devices[from].person.min(1)].alias.clone(),
        |g| g.alias.clone(),
    );
    give(
        run,
        s,
        Command::Send {
            from: w.devices[from].alias.clone(),
            to,
            fixture: "probe".into(),
            id: "probe".into(),
        },
    );
}

fn choose(pick: &mut Stream, w: &World, messages: &mut u64) -> Command {
    let any = |pick: &mut Stream, n: usize| {
        usize::try_from(pick.below(u64::try_from(n).unwrap_or(1))).unwrap_or(0)
    };
    let d = any(pick, w.devices.len());
    let device = w.devices[d].alias.clone();
    let other = w.people[any(pick, w.people.len())].alias.clone();
    let group = w.groups.first().map(|g| g.alias.clone());
    match pick.below(100) {
        0..=37 => {
            *messages += 1;
            let to = group.filter(|_| pick.chance(70)).unwrap_or(other);
            Command::Send {
                from: device,
                to,
                fixture: "campaign".into(),
                id: format!("m{messages}"),
            }
        }
        38..=46 => Command::Disconnect { device },
        47..=57 => Command::Reconnect { device },
        58..=61 => Command::Crash { device },
        62..=66 => Command::Start { device },
        67..=69 if pick.chance(25) && !w.devices[d].platform.is_woken_by_push() => {
            Command::Background { device }
        }
        67..=69 => Command::Suspend { device },
        70 => Command::Look { device },
        71..=73 => Command::Resume { device },
        74..=78 => Command::Open {
            device,
            chat: group.filter(|_| pick.chance(70)).unwrap_or(other),
        },
        79 => Command::ReadReceipts {
            person: other,
            on: pick.chance(50),
        },
        80..=81 => Command::Stall {
            device,
            on: pick.chance(50),
        },
        82..=84 => Command::Link {
            device,
            latency_ms: u32::try_from(pick.below(2_001)).unwrap_or(0),
            jitter_ms: u32::try_from(pick.below(501)).unwrap_or(0),
            loss_percent: u8::try_from(pick.below(60)).unwrap_or(0),
            kbps: None,
        },
        85..=87 => Command::Service {
            service: if pick.chance(50) {
                Service::Store
            } else {
                Service::Delivery
            },
            up: pick.chance(65),
        },
        88..=91 => match group {
            Some(group) => {
                let by = w.devices[w.people[w.groups[0].members[0]].devices[0]]
                    .alias
                    .clone();
                if pick.chance(55) {
                    Command::Remove {
                        by,
                        group,
                        person: other,
                    }
                } else {
                    Command::Add {
                        by,
                        group,
                        person: other,
                    }
                }
            }
            None => Command::Close { device },
        },
        // The author of a message that waits because someone joined; refused when none does.
        92 => Command::Review {
            device,
            id: format!("m{}", 1 + pick.below((*messages).max(1))),
            send: pick.chance(75),
        },
        _ => {
            let (hook, effect) = FAULTS[any(pick, FAULTS.len())];
            Command::Arm {
                hook,
                device,
                covers: None,
                times: 1,
                effect,
                delay_ms: (effect == Effect::Delay)
                    .then(|| u32::try_from(pick.below(3_000)).unwrap_or(0)),
            }
        }
    }
}

/// Files, what is done to a message, devices and calls.
fn choose_more(pick: &mut Stream, w: &World, messages: &mut u64, calls: &mut u64) -> Command {
    let any = |pick: &mut Stream, n: usize| {
        usize::try_from(pick.below(u64::try_from(n).unwrap_or(1))).unwrap_or(0)
    };
    let d = any(pick, w.devices.len());
    let device = w.devices[d].alias.clone();
    let first = w.devices[w.people[w.devices[d].person].devices[0]]
        .alias
        .clone();
    let other = w.people[any(pick, w.people.len())].alias.clone();
    let group = w.groups.first().map(|g| g.alias.clone());
    let to = group
        .clone()
        .filter(|_| pick.chance(60))
        .unwrap_or_else(|| other.clone());
    let earlier = format!("m{}", 1 + pick.below((*messages).max(1)));
    match pick.below(100) {
        0..=17 => {
            *messages += 1;
            Command::SendFile {
                from: device,
                to,
                fixture: "campaign".into(),
                id: format!("m{messages}"),
                bytes: 1 + pick.below(60_000_000),
            }
        }
        18..=19 => Command::AlterFile { id: earlier },
        20..=26 => Command::React {
            device,
            id: earlier,
            reaction: "heart".into(),
        },
        27..=32 => Command::Edit {
            device,
            id: earlier,
            fixture: "campaign-edit".into(),
        },
        33..=37 => Command::Play {
            device,
            id: earlier,
        },
        38..=44 => Command::LinkDevice { by: first, device },
        45..=47 => Command::Revoke { by: first, device },
        48..=53 => match group {
            Some(group) => Command::Invite {
                by: w.devices[w.people[w.groups[0].members[0]].devices[0]]
                    .alias
                    .clone(),
                group,
                device,
            },
            None => Command::Close { device },
        },
        54..=55 => Command::Directory {
            lag_ms: u32::try_from(pick.below(8_000)).unwrap_or(0),
        },
        56..=65 => {
            *calls += 1;
            Command::Call {
                from: device,
                to,
                video: pick.chance(50),
                id: format!("call{calls}"),
            }
        }
        66..=77 => Command::Answer { device },
        78..=81 => Command::HangUp { device },
        82..=83 => Command::Mute {
            device,
            on: pick.chance(50),
        },
        84..=85 => Command::Camera {
            device,
            on: pick.chance(50),
        },
        86..=89 => Command::SwitchHere { device },
        90..=92 => Command::Link {
            device,
            latency_ms: 80,
            jitter_ms: 20,
            loss_percent: 0,
            kbps: Some(300 + u32::try_from(pick.below(20_000)).unwrap_or(0)),
        },
        _ => Command::Service {
            service: [Service::Objects, Service::Push, Service::Media][any(pick, 3)],
            up: pick.chance(60),
        },
    }
}

/// Every fault a campaign can plant.
pub const FAULTS: [(Hook, Effect); 11] = [
    (Hook::BeforeMailboxAckApply, Effect::Drop),
    (Hook::BeforeMailboxAckApply, Effect::DropAndDisconnect),
    (Hook::BeforeStoreCommit, Effect::Refuse),
    (Hook::BeforeSendReply, Effect::Drop),
    (Hook::BeforeSendReply, Effect::DropAndDisconnect),
    (Hook::BeforeRouterNotice, Effect::Drop),
    (Hook::BeforeRouterNotice, Effect::Duplicate),
    (Hook::BeforeRouterNotice, Effect::Delay),
    (Hook::BeforeLocalSave, Effect::Crash),
    (Hook::BeforeLocalSave, Effect::Delay),
    (Hook::AfterLocalSave, Effect::Crash),
];
