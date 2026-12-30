//! The native side of the simulator: runs scenarios, explores seeds, and turns a failure into the
//! smallest scenario that still fails the same way.
#![forbid(unsafe_code)]
#![allow(
    clippy::indexing_slicing,
    reason = "a developer tool: indices come from the lists they index"
)]

pub mod bundle;
pub mod campaign;
pub mod export;
pub mod reduce;
pub mod workload;

pub use songbird_sim_checks::RunResult as Result;
use songbird_sim_checks::{not_run, result};
use songbird_sim_core::engine::Defect;
use songbird_sim_core::{Engine, Run, Scenario};

/// The names of the mistakes that can be planted.
pub const DEFECTS: [&str; 12] = [
    "shows-copies",
    "acks-before-saving",
    "replies-before-storing",
    "takes-old-lists",
    "opens-altered-files",
    "rings-whenever",
    "keeps-old-rooms",
    "trusts-silence",
    "forgets-addresses",
    "keys-come-after",
    "forgets-closing",
    "waits-as-it-closes",
];

/// A defect by its name on the command line.
#[must_use]
pub fn defect(name: &str) -> Option<Defect> {
    match name {
        "shows-copies" => Some(Defect::ShowsCopies),
        "acks-before-saving" => Some(Defect::AcksBeforeSaving),
        "replies-before-storing" => Some(Defect::RepliesBeforeStoring),
        "takes-old-lists" => Some(Defect::TakesOldLists),
        "opens-altered-files" => Some(Defect::OpensAlteredFiles),
        "rings-whenever" => Some(Defect::RingsWhenever),
        "keeps-old-rooms" => Some(Defect::KeepsOldRooms),
        "trusts-silence" => Some(Defect::TrustsSilence),
        "forgets-addresses" => Some(Defect::ForgetsAddresses),
        "keys-come-after" => Some(Defect::KeysComeAfter),
        "forgets-closing" => Some(Defect::ForgetsClosing),
        "waits-as-it-closes" => Some(Defect::WaitsAsItCloses),
        _ => None,
    }
}

/// Plays and judges a scenario, with a planted defect if one is named.
#[must_use]
pub fn play(s: &Scenario, planted: Option<Defect>) -> (Result, Option<Run>) {
    let (world, seed) = match (s.world(), s.seed()) {
        (Ok(w), Ok(n)) => (w, n),
        (Err(e), _) | (_, Err(e)) => return (not_run(s, e.to_string()), None),
    };
    let mut engine = Engine::new(world, seed);
    if let Some(d) = planted {
        engine.plant(d);
    }
    match Run::from_engine(engine, seed).play_on(s) {
        Err(e) => (not_run(s, e.to_string()), None),
        Ok((run, end)) => (result(s, &run, end), Some(run)),
    }
}
