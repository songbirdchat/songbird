//! Makes a failing scenario as small as it goes while the same property still breaks first.

use songbird_sim_checks::Outcome;
use songbird_sim_core::engine::Defect;
use songbird_sim_core::{Command, Scenario};

use crate::play;

/// What a reduction did.
#[derive(Debug, Clone)]
pub struct Reduced {
    /// The smallest scenario found.
    pub scenario: Scenario,
    /// The property it still breaks.
    pub invariant: String,
    /// Runs it took.
    pub tries: u32,
}

/// The property a scenario breaks first, if it fails.
#[must_use]
pub fn broken(s: &Scenario, planted: Option<Defect>) -> Option<String> {
    let (r, _) = play(s, planted);
    (r.report.outcome == Outcome::Failed)
        .then(|| {
            r.report
                .because
                .split_once(": expected")
                .map(|(i, _)| i.to_owned())
        })
        .flatten()
}

/// Reduces `s`. `None` when it doesn't fail.
#[must_use]
pub fn reduce(s: &Scenario, planted: Option<Defect>) -> Option<Reduced> {
    let invariant = broken(s, planted)?;
    let mut best = s.clone();
    let mut tries = 1;
    let mut keeps = |c: &Scenario| {
        tries += 1;
        broken(c, planted).as_deref() == Some(&invariant)
    };
    loop {
        let before = best.clone();
        // Whole runs of actions first, then single ones.
        let mut size = best.actions.len().div_ceil(2);
        while size > 0 {
            let mut at = 0;
            while at < best.actions.len() {
                let mut c = best.clone();
                let end = (at + size).min(c.actions.len());
                c.actions.drain(at..end);
                if keeps(&c) {
                    best = c;
                } else {
                    at += size;
                }
            }
            size /= 2;
        }
        // Then a simpler world, shorter waits and milder links.
        for world in ["two-connected-phones", "linked-pair"] {
            let mut c = best.clone();
            c.world = world.into();
            let fits = c
                .world()
                .is_ok_and(|w| c.actions.iter().all(|a| a.command.check(&w).is_ok()));
            if fits && c.world != best.world && keeps(&c) {
                best = c;
            }
        }
        for i in 0..best.actions.len() {
            let floor = i
                .checked_sub(1)
                .and_then(|p| best.actions.get(p))
                .map_or(0, |a| a.at_ms);
            let gap = best.actions[i].at_ms - floor;
            for shorter in [gap, gap / 2, gap / 10] {
                let mut c = best.clone();
                for a in c.actions.iter_mut().skip(i) {
                    a.at_ms = a.at_ms.saturating_sub(shorter).max(floor);
                }
                if shorter > 0 && keeps(&c) {
                    best = c;
                    break;
                }
            }
            if let Command::Link {
                device,
                loss_percent,
                ..
            } = best.actions[i].command.clone()
            {
                let mut c = best.clone();
                c.actions[i].command = Command::Link {
                    device,
                    latency_ms: 40,
                    jitter_ms: 0,
                    loss_percent,
                    kbps: None,
                };
                if c != best && keeps(&c) {
                    best = c;
                }
            }
        }
        if best == before {
            break;
        }
    }
    best.id = format!("{}-reduced", s.id.trim_end_matches("-reduced"));
    Some(Reduced {
        scenario: best,
        invariant,
        tries,
    })
}
