//! Many seeds on a bounded pool. Each seed runs alone on one thread, so the pool's size changes
//! nothing but the time it takes.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use songbird_sim_checks::{Outcome, Tally};
use songbird_sim_core::engine::Defect;
use songbird_sim_core::{Command, Kind, Run, Scenario};

use crate::{play, workload};

/// What a campaign covered and found.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    /// The first seed.
    pub first_seed: u64,
    /// Seeds asked for.
    pub seeds: u64,
    /// Seeds that ran.
    pub ran: u64,
    /// Passed.
    pub passed: u64,
    /// Failed.
    pub failed: u64,
    /// Failed on a property listed in `known-issues.json`: open problems in the product, counted
    /// apart so a new one stands out. They are not passes.
    pub known: std::collections::BTreeMap<String, u64>,
    /// Proved nothing.
    pub inconclusive: u64,
    /// Any other outcome.
    pub other: u64,
    /// Seeds in which one device stayed faulty to the end.
    pub one_left_faulty: u64,
    /// Worker threads.
    pub jobs: usize,
    /// Wall-clock milliseconds.
    pub wall_ms: u64,
    /// Seeds a second.
    pub seeds_per_s: u64,
    /// Events a second.
    pub events_per_s: u64,
    /// Events.
    pub events: u64,
    /// Virtual time, in hours.
    pub virtual_hours: u64,
    /// The same in milliseconds.
    pub virtual_ms: u64,
    /// Kinds of event reached, of how many.
    pub kinds: (usize, usize),
    /// Kinds never reached.
    pub kinds_missed: Vec<&'static str>,
    /// Different steps from one kind of event to the one it caused.
    pub transitions: usize,
    /// Faults that fired, of how many there are.
    pub faults: (usize, usize),
    /// Different pairs of faults that fired in one run.
    pub fault_pairs: usize,
    /// How often each property was tested.
    pub checks: Vec<Tally>,
    /// The first failures: seed and why.
    pub failures: Vec<(u64, String)>,
    /// One digest over every seed's trace digest, in seed order.
    pub digest: String,
}

#[derive(Default)]
struct Seen {
    kinds: BTreeSet<Kind>,
    transitions: BTreeSet<(Kind, Kind)>,
    faults: BTreeSet<String>,
    pairs: BTreeSet<(String, String)>,
    digests: Vec<(u64, String)>,
    sum: Summary,
}

/// The scenario of one campaign seed, without the faults that never fired in it: an armed fault
/// that is never reached proves nothing, so it is taken out rather than counted.
#[must_use]
pub fn seed_scenario(seed: u64, steps: u64) -> Scenario {
    let mut s = workload::scenario(seed, steps);
    let (_, run) = play(&s, None);
    let Some(run) = run else {
        return s;
    };
    let events = run.engine().events();
    let fired: BTreeSet<u64> = events
        .iter()
        .filter(|e| e.kind == Kind::HookHit)
        .flat_map(|e| e.parents.clone())
        .collect();
    let mut armed = events
        .iter()
        .filter(|e| e.kind == Kind::HookArmed)
        .map(|e| fired.contains(&e.id));
    s.actions
        .retain(|a| !matches!(a.command, Command::Arm { .. }) || armed.next().unwrap_or(true));
    s
}

/// What a part of a campaign reached, in names, so that parts can be put together.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cover {
    /// Kinds of event.
    pub kinds: BTreeSet<String>,
    /// From one kind of event to the one it caused.
    pub transitions: BTreeSet<String>,
    /// Faults that fired.
    pub faults: BTreeSet<String>,
    /// Pairs of faults that fired in one run.
    pub pairs: BTreeSet<String>,
}

impl Cover {
    /// Adds what another part reached.
    pub fn add(&mut self, other: Self) {
        self.kinds.extend(other.kinds);
        self.transitions.extend(other.transitions);
        self.faults.extend(other.faults);
        self.pairs.extend(other.pairs);
    }
}

/// Runs `seeds` seeds from `first` on `jobs` threads.
#[must_use]
pub fn run(
    first: u64,
    seeds: u64,
    jobs: usize,
    steps: u64,
    planted: Option<Defect>,
    known: &[String],
) -> Summary {
    part(first, seeds, jobs, steps, planted, known).0
}

/// [`run`], with what it reached.
#[must_use]
pub fn part(
    first: u64,
    seeds: u64,
    jobs: usize,
    steps: u64,
    planted: Option<Defect>,
    known: &[String],
) -> (Summary, Cover) {
    let next = AtomicU64::new(0);
    let seen = Mutex::new(Seen::default());
    let start = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..jobs.max(1) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= seeds {
                        return;
                    }
                    let number = first.wrapping_add(i);
                    let s = seed_scenario(number, steps);
                    let (r, run) = play(&s, planted);
                    let mut g = seen
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    note(&mut g, number, &s, &r, run.as_ref(), known);
                }
            });
        }
    });
    let mut g = seen
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let wall = start.elapsed();
    g.digests.sort();
    let mut d = songbird_sim_core::rng::Digest::default();
    for (_, x) in &g.digests {
        d.add(x.as_bytes());
    }
    let mut sum = g.sum;
    sum.failures.sort();
    sum.failures.truncate(10);
    sum.digest = d.hex();
    sum.first_seed = first;
    sum.seeds = seeds;
    sum.jobs = jobs;
    sum.wall_ms = u64::try_from(wall.as_millis()).unwrap_or(u64::MAX).max(1);
    sum.seeds_per_s = sum.ran.saturating_mul(1_000) / sum.wall_ms;
    sum.events_per_s = sum.events.saturating_mul(1_000) / sum.wall_ms;
    sum.virtual_hours = sum.virtual_ms / 3_600_000;
    sum.kinds = (g.kinds.len(), Kind::ALL.len());
    sum.kinds_missed = Kind::ALL
        .iter()
        .filter(|k| !g.kinds.contains(k))
        .map(|k| k.wire())
        .collect();
    sum.transitions = g.transitions.len();
    sum.faults = (g.faults.len(), workload::FAULTS.len());
    sum.fault_pairs = g.pairs.len();
    let cover = Cover {
        kinds: g.kinds.iter().map(|k| k.wire().to_owned()).collect(),
        transitions: g
            .transitions
            .iter()
            .map(|(a, b)| format!("{} > {}", a.wire(), b.wire()))
            .collect(),
        faults: g.faults,
        pairs: g
            .pairs
            .into_iter()
            .map(|(a, b)| format!("{a} + {b}"))
            .collect(),
    };
    (sum, cover)
}

fn note(
    g: &mut Seen,
    seed: u64,
    s: &Scenario,
    r: &crate::Result,
    run: Option<&Run>,
    known: &[String],
) {
    let sum = &mut g.sum;
    sum.ran += 1;
    match r.report.outcome {
        Outcome::Passed => sum.passed += 1,
        Outcome::Failed => {
            let first = r.report.because.split_once(": expected").map(|(i, _)| i);
            if let Some(k) = first.filter(|i| known.iter().any(|k| k == i)) {
                *sum.known.entry(k.to_owned()).or_default() += 1;
            } else {
                sum.failed += 1;
                sum.failures.push((seed, r.report.because.clone()));
            }
        }
        Outcome::Inconclusive => sum.inconclusive += 1,
        _ => sum.other += 1,
    }
    sum.events += r.events;
    sum.virtual_ms += r.virtual_ms;
    if !s.actions.iter().any(|a| a.command == Command::Heal {}) {
        sum.one_left_faulty += 1;
    }
    if sum.checks.is_empty() {
        sum.checks.clone_from(&r.report.checks);
    } else {
        for (a, b) in sum.checks.iter_mut().zip(&r.report.checks) {
            a.checked += b.checked;
            a.broken += b.broken;
        }
    }
    g.digests.push((seed, r.digest.clone()));
    let Some(run) = run else {
        return;
    };
    let events = run.engine().events();
    for e in events {
        g.kinds.insert(e.kind);
        for p in &e.parents {
            if let Some(p) = usize::try_from(*p)
                .ok()
                .and_then(|p| events.get(p.checked_sub(1)?))
            {
                g.transitions.insert((p.kind, e.kind));
            }
        }
    }
    let armed: Vec<String> = s
        .actions
        .iter()
        .filter_map(|a| match &a.command {
            Command::Arm { hook, effect, .. } => Some(format!("{hook:?}/{effect:?}")),
            _ => None,
        })
        .collect();
    for (i, a) in armed.iter().enumerate() {
        g.faults.insert(a.clone());
        for b in armed.iter().skip(i + 1) {
            let pair = if a <= b { (a, b) } else { (b, a) };
            g.pairs.insert((pair.0.clone(), pair.1.clone()));
        }
    }
}
