//! The client core (D-0190): one per process, started by the app at launch, with or without
//! a screen. SwiftUI and Compose reach it through `songbird-ffi`; GPUI uses it directly.
//!
//! M0 holds the parts every later piece hangs on:
//! - [`Core`] owns the tokio runtime the core's work runs on;
//! - [`Observable`] is how the core shows state: a snapshot now and a stream of changes,
//!   which Swift sees as an `AsyncSequence`, Kotlin as a `Flow` and GPUI as itself;
//! - [`Platform`] is what the core asks of the app: only what the platform alone can do.
//!
//! M1 adds the store, the vault, HTTP, delivery and the `Messenger` actor (PHX-plan.md).

mod core;
mod observable;
mod platform;

pub use crate::core::{Core, Lifecycle, StartError};
pub use crate::observable::{Changes, Observable};
pub use crate::platform::{Platform, PlatformError, VaultKey};
