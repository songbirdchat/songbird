//! A deterministic simulator of Songbird's delivery.
//!
//! **Shared Rust.** Order, duplicates, ACKs, the un-acked window, backoff, outbox waits, receipt
//! waits and message status are decided by `songbird-delivery-rules` and `songbird-chat-state`,
//! the crates the services and apps run. Every simulated connection carries real frames, encoded
//! and decoded by `songbird-proto`.
//!
//! **Modelled here.** Time, links, the mailbox store, the router, the send path's checks, the
//! app's outbox and message store. The model follows the code it names, and native tests compare
//! the two (`tools/songbird-sim`).
//!
//! **Not here.** Encryption: an envelope is an opaque reference, never pretend ciphertext.
//! Device signatures and TLS too. A photo is a size and a number of parts, a call's media is
//! frames counted by time; neither has content.
//!
//! One seed gives one trace, on every target: integer virtual time; a queue ordered by (time,
//! phase, insertion); ordered maps only; random streams by name; no clock, threads or OS.
#![forbid(unsafe_code)]
#![allow(
    clippy::many_single_char_names,
    clippy::struct_excessive_bools,
    clippy::too_many_lines,
    reason = "one table of commands and one of kinds, and a row of independent switches, read better whole"
)]
#![allow(
    clippy::indexing_slicing,
    reason = "indices come from the engine's own tables, checked when a command is accepted; a simulator may stop on its own bug"
)]

mod calls;
mod devices;
pub mod engine;
pub mod event;
mod files;
mod groups;
pub mod rng;
pub mod run;
pub mod scenario;
pub mod view;
pub mod world;

pub use engine::Engine;
pub use event::{Event, Kind, Scope};
pub use run::{Run, RunEnd};
pub use scenario::{Action, Command, Effect, Hook, Scenario, ScenarioError, Service};
pub use world::World;
