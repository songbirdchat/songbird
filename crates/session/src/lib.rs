//! The client core (D-0190): one per process, started by the app at launch, with or without
//! a screen. SwiftUI and Compose reach it through `songbird-ffi`; GPUI uses it directly.
//!
//! - [`Core`] owns the tokio runtime the core's work runs on, the vault (sealed with the
//!   platform's vault key) and, once there is an account, its session;
//! - the session is app-core's one `Messenger`, run as an [`Actor`] on a thread of its own
//!   (its futures aren't `Send`), the [`Delivery`] connection, and the call controller
//!   ([`Calls`]), which joins rooms through [`CallMedia`] when the process has one;
//! - [`Http`] is the core's one HTTP client: hyper over rustls on aws-lc-rs, never OpenSSL;
//! - [`Observable`] is how the core shows state: a snapshot now and a stream of changes,
//!   which Swift sees as an `AsyncSequence`, Kotlin as a `Flow` and GPUI as itself;
//! - [`Platform`] is what the core asks of the app: only what the platform alone can do.

mod account;
mod actor;
mod calls;
mod core;
mod delivery;
mod endpoint;
mod http;
mod net;
mod observable;
mod platform;
mod vault;
mod wire;

pub use crate::account::RegisterError;
pub use crate::actor::{Actor, Stopped};
pub use crate::calls::{
    CallError, CallMedia, CallPhase, CallState, Calls, EndReason, KeySource, MediaError,
    Participant, Room, RoomEvent,
};
pub use crate::core::{
    Account, Config, Core, CoreError, CoreEvent, Failure, Lifecycle, StartError,
};
pub use crate::delivery::{Delivery, Link};
pub use crate::endpoint::{Endpoint, EndpointError};
pub use crate::http::{Http, HttpError};
pub use crate::observable::{Changes, Observable};
pub use crate::platform::{Platform, PlatformError, VaultKey};
pub use crate::vault::VaultError;
/// What app-core gives the app, as the core passes it on.
pub use songbird_app_core::Error as MessengerError;
pub use songbird_app_core::calls::HELLO_TOPIC;
pub use songbird_app_core::messenger::Received;
pub use songbird_app_core::store::{ChatRow, MessageRow, Status};
