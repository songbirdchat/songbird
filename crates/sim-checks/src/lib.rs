//! Judges a history.
//!
//! The input is what was observed (events) and who was there at the start (the world). Who
//! should have received what is worked out here again, from the group changes in the trace; it is
//! never read from the engine, and none of the shared production rules are used, so a mistake in
//! them shows up as a finding rather than as an expectation.
//!
//! A run passes only if every check holds, at least one relevant check ran, every fault it asked
//! for fired, and what recovery owed was paid in time.
#![forbid(unsafe_code)]

mod history;
mod verdict;

use serde::{Deserialize, Serialize};
use songbird_sim_core::scenario::Expect;
use songbird_sim_core::{Event, Run, RunEnd, Scenario, World};

pub use history::{INVARIANTS, Invariant};
pub use verdict::check_service_view;

/// How a run is judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Every relevant check held.
    Passed,
    /// One did not.
    Failed,
    /// It could not start.
    Blocked,
    /// It ran and proves nothing either way.
    Inconclusive,
    /// It was stopped.
    Cancelled,
    /// This build can't run it.
    Unsupported,
}

/// One broken property.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// Which: an ID of [`INVARIANTS`].
    pub invariant: String,
    /// The first event that broke it.
    pub event: Option<u64>,
    /// Where.
    pub actor: String,
    /// The message, if one.
    pub item: Option<String>,
    /// What should be so.
    pub expected: String,
    /// What is.
    pub actual: String,
    /// The events that matter to it, in order.
    pub history: Vec<u64>,
}

/// How often a property was put to the test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    /// Its ID.
    pub invariant: String,
    /// Times checked.
    pub checked: u64,
    /// Times broken.
    pub broken: u64,
}

/// What was counted, each on its own: people, devices, copies and attempts are different things.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// Messages people sent.
    pub messages: u64,
    /// Of those, stored by the service.
    pub accepted: u64,
    /// Envelopes stored in mailboxes: one per device, receipts and group keys included.
    pub envelopes: u64,
    /// Entries appended to groups' logs, receipts and changes included.
    pub entries: u64,
    /// Writes that found their slot taken, and went for the next.
    pub slots_lost: u64,
    /// Messages that waited for their author because someone had joined.
    pub held: u64,
    /// Times a device rang.
    pub rings: u64,
    /// Calls someone answered.
    pub calls_answered: u64,
    /// Files that opened on a recipient's device.
    pub files_opened: u64,
    /// Files that came altered, or not at all, and were not shown.
    pub files_refused: u64,
    /// Sends the service refused because they named other devices than the list.
    pub lists_refused: u64,
    /// Wake-ups sent.
    pub wake_ups: u64,
    /// Requests that devices made to send.
    pub requests: u64,
    /// Envelopes written to connections.
    pub offers: u64,
    /// Offers that reached a device.
    pub received: u64,
    /// Bubbles that appeared, on every device.
    pub shown: u64,
    /// Arrivals dropped as repeats, by number or by message ID.
    pub repeats_dropped: u64,
    /// Router notices that came out of turn: the session read the mailbox instead.
    pub gaps: u64,
    /// Router notices for something already sent.
    pub notices_repeated: u64,
    /// Receipts sent.
    pub receipts: u64,
    /// Envelopes still waiting for a device that could take them.
    pub outstanding: u64,
    /// Envelopes waiting for a device that is away.
    pub waiting_for_absent: u64,
    /// Envelopes a device has saved and the service has not deleted yet.
    pub saved_not_deleted: u64,
    /// Devices that can't follow a group because whoever changed its members went away before
    /// sending them the keys.
    pub waiting_for_admin: u64,
    /// Chats that said that messages of their group are missing, or may be.
    pub gaps_told: u64,
    /// Faults that fired.
    pub hook_hits: u64,
}

/// The judgement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// The outcome.
    pub outcome: Outcome,
    /// Why, in a sentence.
    pub because: String,
    /// Broken properties, first broken first.
    pub findings: Vec<Finding>,
    /// Every property and how often it was tested.
    pub checks: Vec<Tally>,
    /// Counts.
    pub counts: Counts,
}

/// Judges a history that ended as `end`, against what the scenario expects.
#[must_use]
pub fn check(world: &World, events: &[Event], end: RunEnd, expect: &Expect) -> Report {
    let mut h = history::History::new(world);
    for e in events {
        h.take(e);
    }
    h.finish(end);
    verdict::judge(world, h, end, expect)
}

/// A run that never started.
#[must_use]
pub fn blocked(why: impl Into<String>) -> Report {
    Report {
        outcome: Outcome::Blocked,
        because: why.into(),
        findings: Vec::new(),
        checks: Vec::new(),
        counts: Counts::default(),
    }
}

/// What a run says about itself: the same fields natively and in the browser, so the two can be
/// compared byte for byte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunResult {
    /// The scenario.
    pub scenario: String,
    /// The seed.
    pub seed: String,
    /// The trace's digest; two targets that agree give the same one.
    pub digest: String,
    /// Events in the trace.
    pub events: u64,
    /// Scheduler steps.
    pub steps: u64,
    /// Virtual time covered.
    pub virtual_ms: u64,
    /// The judgement.
    pub report: Report,
}

/// Judges a finished run of a scenario.
#[must_use]
pub fn result(s: &Scenario, run: &Run, end: RunEnd) -> RunResult {
    let e = run.engine();
    RunResult {
        scenario: s.id.clone(),
        seed: s.seed.clone(),
        digest: run.digest(),
        events: u64::try_from(e.events().len()).unwrap_or(u64::MAX),
        steps: e.steps(),
        virtual_ms: e.now(),
        report: check(e.world(), e.events(), end, &s.expect),
    }
}

/// A scenario that could not run.
#[must_use]
pub fn not_run(s: &Scenario, why: impl Into<String>) -> RunResult {
    RunResult {
        scenario: s.id.clone(),
        seed: s.seed.clone(),
        digest: String::new(),
        events: 0,
        steps: 0,
        virtual_ms: 0,
        report: blocked(why),
    }
}

/// Plays and judges a scenario.
#[must_use]
pub fn play(s: &Scenario) -> RunResult {
    match Run::play(s) {
        Ok((run, end)) => result(s, &run, end),
        Err(e) => not_run(s, e.to_string()),
    }
}
