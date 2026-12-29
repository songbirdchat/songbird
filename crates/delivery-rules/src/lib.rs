//! The delivery decisions, as pure state machines: what the delivery service and the client
//! decide about order, duplicates, acknowledgements and retries.
//!
//! Each module was moved out of the code that uses it, which now calls it here; there is
//! one copy of every rule. Nothing here reads a clock, draws a random number or does I/O: callers
//! pass times and jitter in. That is what lets the same source run natively in the services and
//! the apps, and as WebAssembly in the website's simulator.
//!
//! | Module | Used by |
//! | --- | --- |
//! | [`ordering`] | `services/delivery` (re-exported as `songbird_delivery::ordering`) |
//! | [`window`] | `services/delivery`'s session |
//! | [`handover`] | `services/delivery`, after a session |
//! | [`inbound`] | `crates/client` |
//! | [`backoff`] | `crates/client` (which adds the OS's randomness) |
//! | [`send_log`] | `crates/client` |
//! | [`outbox`] | `crates/session` |
//! | [`limits`] | `crates/mailbox` (re-exported) |
//!
//! Nothing here depends on the simulator, and nothing here knows it exists.
#![forbid(unsafe_code)]

pub mod backoff;
pub mod handover;
pub mod inbound;
pub mod limits;
pub mod ordering;
pub mod outbox;
pub mod send_log;
pub mod window;
