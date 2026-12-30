//! The browser boundary, version 1.
//!
//! JSON in, UTF-8 JSON bytes out (the worker transfers the buffer). 64-bit seeds travel as
//! decimal strings; every other number fits a double exactly. Inputs are bounded and parsed by
//! the same code the command line uses. The planted defects are not in this build.
#![forbid(unsafe_code)]

mod player;

use serde::Serialize;
use songbird_sim_core::scenario::{ENGINE, SCHEMA};
use songbird_sim_core::{Command, Scenario, World};
use wasm_bindgen::prelude::wasm_bindgen;

pub use player::Player;

/// This interface's version.
pub const INTERFACE: u32 = 1;
/// Longest command.
const MAX_COMMAND: usize = 4 * 1024;

fn bytes(v: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(v).unwrap_or_default()
}

/// A world the page can operate.
#[derive(Debug)]
#[wasm_bindgen]
pub struct Sim(Player);

#[wasm_bindgen]
impl Sim {
    /// Opens a preset world with a seed.
    ///
    /// # Errors
    /// Why not, in words.
    #[wasm_bindgen(constructor)]
    pub fn new(world: &str, seed: &str) -> Result<Sim, String> {
        let w = World::preset(world).ok_or_else(|| format!("no world `{world}`"))?;
        let seed = seed
            .parse()
            .map_err(|_| "the seed must be a whole number".to_owned())?;
        Ok(Self(Player::new(w, seed)))
    }

    /// Opens a scenario: its commands wait for their times.
    ///
    /// # Errors
    /// Why not, in words.
    pub fn open(scenario: &str) -> Result<Sim, String> {
        let s = Scenario::parse(scenario).map_err(|e| e.to_string())?;
        Player::open(&s).map(Self).map_err(|e| e.to_string())
    }

    /// Gives a command now. Answers `{"ok":event}` or `{"refused":why}`.
    pub fn give(&mut self, command: &str) -> Vec<u8> {
        #[derive(Serialize)]
        #[serde(rename_all = "snake_case")]
        enum Answer {
            Ok(u64),
            Refused(String),
        }
        let answer = if command.len() > MAX_COMMAND {
            Err("that command is too long".to_owned())
        } else {
            serde_json::from_str::<Command>(command)
                .map_err(|e| e.to_string())
                .and_then(|c| self.0.give(&c).map_err(|e| e.to_string()))
        };
        bytes(&answer.map_or_else(Answer::Refused, Answer::Ok))
    }

    /// Drops the commands still waiting: the visitor has taken over.
    pub fn take_over(&mut self) {
        self.0.take_over();
    }

    /// Runs to a virtual time, doing at most `budget` steps. `false`: call again.
    pub fn advance(&mut self, to_ms: f64, budget: u32) -> bool {
        self.0.advance(whole(to_ms), u64::from(budget))
    }

    /// Runs to the next observation. Its number, or 0 when nothing more is coming soon.
    pub fn next_event(&mut self) -> f64 {
        double(self.0.next_event().unwrap_or(0))
    }

    /// Goes to the moment just after an event. Later commands wait for their times again, until
    /// `take_over` drops them.
    pub fn back_to(&mut self, event: f64) {
        self.0.back_to(whole(event));
    }

    /// Goes back to a virtual time.
    pub fn back_to_time(&mut self, ms: f64) {
        self.0.back_to_time(whole(ms));
    }

    /// Virtual time.
    #[must_use]
    pub fn now(&self) -> f64 {
        double(self.0.engine().now())
    }

    /// How many events there are.
    #[must_use]
    pub fn count(&self) -> f64 {
        double(u64::try_from(self.0.engine().events().len()).unwrap_or(0))
    }

    /// Whether nothing is on its way.
    #[must_use]
    pub fn quiet(&self) -> bool {
        self.0.quiet()
    }

    /// Where a long wait for the next command may be cut short to, or 0.
    #[must_use]
    pub fn lull(&self) -> f64 {
        double(self.0.lull().unwrap_or(0))
    }

    /// Commands still waiting for their times.
    #[must_use]
    pub fn scripted(&self) -> u32 {
        u32::try_from(self.0.scripted()).unwrap_or(u32::MAX)
    }

    /// The events after number `after`, at most `limit`.
    #[must_use]
    pub fn events(&self, after: f64, limit: u32) -> Vec<u8> {
        let from = usize::try_from(whole(after)).unwrap_or(usize::MAX);
        let all = self.0.engine().events();
        let some = all.get(from.min(all.len())..).unwrap_or_default();
        let n = usize::try_from(limit).unwrap_or(0).min(some.len());
        bytes(&some.get(..n).unwrap_or_default())
    }

    /// Everything on the stage, for the teaching view.
    #[must_use]
    pub fn snapshot(&self) -> Vec<u8> {
        bytes(&self.0.engine().snapshot())
    }

    /// What the services hold, and nothing else.
    #[must_use]
    pub fn service_view(&self) -> Vec<u8> {
        bytes(&self.0.engine().service_view())
    }

    /// The independent checks on the run so far.
    #[must_use]
    pub fn judge(&self) -> Vec<u8> {
        bytes(&self.0.judge())
    }

    /// The run as a scenario: the preset, the seed and the commands given. It holds no words.
    #[must_use]
    pub fn replay(&self) -> Vec<u8> {
        bytes(&self.0.replay())
    }

    /// The trace's digest.
    #[must_use]
    pub fn digest(&self) -> String {
        self.0.digest()
    }
}

/// The starting world of a preset: people, devices and groups.
///
/// # Errors
/// There is no such world.
#[wasm_bindgen]
pub fn world(preset: &str) -> Result<Vec<u8>, String> {
    World::preset(preset)
        .map(|w| bytes(&w))
        .ok_or_else(|| format!("no world `{preset}`"))
}

/// Plays a scenario to its end and judges it: the same result the command line gives.
///
/// # Errors
/// The scenario can't be read.
#[wasm_bindgen]
pub fn play(scenario: &str) -> Result<Vec<u8>, String> {
    let s = Scenario::parse(scenario).map_err(|e| e.to_string())?;
    Ok(bytes(&songbird_sim_checks::play(&s)))
}

/// What runs here, part by part, and what doesn't.
#[wasm_bindgen]
#[must_use]
pub fn capabilities() -> Vec<u8> {
    bytes(&serde_json::json!({
        "interface": INTERFACE,
        "engine": ENGINE,
        "scenario_schema": SCHEMA,
        "components": COMPONENTS
            .iter()
            .map(|(name, mode, source, note)| serde_json::json!({
                "name": name, "mode": mode, "source": source, "note": note,
            }))
            .collect::<Vec<_>>(),
        "invariants": songbird_sim_checks::INVARIANTS
            .iter()
            .map(|i| serde_json::json!({ "id": i.id, "says": i.says }))
            .collect::<Vec<_>>(),
    }))
}

/// (what, how, where it comes from, what to know).
const COMPONENTS: &[(&str, &str, &str, &str)] = &[
    (
        "Order and gaps",
        "shared_rust",
        "crates/delivery-rules/src/ordering.rs",
        "The cursor the delivery service uses to decide what to send next.",
    ),
    (
        "Repeats and acknowledgements",
        "shared_rust",
        "crates/delivery-rules/src/inbound.rs",
        "How the app's client drops a repeated number and says what it has saved.",
    ),
    (
        "Reconnecting and retrying",
        "shared_rust",
        "crates/delivery-rules/src/{backoff,outbox}.rs",
        "The waits between tries. The random part comes from this run's seed.",
    ),
    (
        "Message status",
        "shared_rust",
        "crates/chat-state/src/status.rs",
        "Sending, sent, delivered and read. The apps keep the same thing with a second rule in SQL; a native test compares the two in 5,184 states and they agree.",
    ),
    (
        "Wire format",
        "shared_rust",
        "crates/proto/src/{frame,control,private_group/rpc}.rs",
        "Every simulated connection carries real frames, and every group request is in the real format. Keys and signatures in them are blank.",
    ),
    (
        "Private groups",
        "simulated",
        "crates/sim-core/src/groups.rs",
        "One log per group, read entry by entry, as the apps do. Who may read an entry is worked out from the members at that moment, not by opening anything.",
    ),
    (
        "Network, clock and storage",
        "simulated",
        "crates/sim-core/src/engine.rs",
        "Modelled from the services' behaviour and settings. Times are illustrative.",
    ),
    (
        "The app's outbox and history",
        "simulated",
        "crates/sim-core/src/engine.rs",
        "Modelled on the apps' core. A native test compares the lost-confirmation story with the real client and store.",
    ),
    (
        "When a phone may ring",
        "shared_rust",
        "crates/chat-state/src/calls.rs",
        "How long an offer still rings, by the caller's clock and this one's.",
    ),
    (
        "Devices, files and calls",
        "simulated",
        "crates/sim-core/src/{devices,files,calls}.rs",
        "Modelled on the services and the apps. No file is stored, no sound or picture is sent: a part, a room and a wake-up are entries in a table.",
    ),
    (
        "Encryption",
        "unavailable",
        "",
        "Nothing is encrypted here. An envelope is a numbered reference, not ciphertext. One page holds all the devices, so it isolates none of them.",
    ),
    (
        "Sign-in",
        "unavailable",
        "",
        "Every device starts signed in, or is linked by the person's main device.",
    ),
];

#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to what a double holds exactly"
)]
fn whole(v: f64) -> u64 {
    v.clamp(0.0, 9_007_199_254_740_991.0) as u64
}

#[allow(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "virtual times and counts stay below 2^53"
)]
fn double(v: u64) -> f64 {
    v as f64
}
