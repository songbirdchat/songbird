//! The per-device ordering rule of a session (invariant 2).
//!
//! It lives in `songbird-delivery-rules`, so the website's simulator runs the same
//! source; this path keeps its public API.

pub use songbird_delivery_rules::ordering::{Cursor, LiveAction};
