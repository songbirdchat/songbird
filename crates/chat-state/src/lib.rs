//! Portable chat semantics, moved out of `songbird-content`, which re-exports them at
//! their old paths. No schema, cryptography or I/O, so the same source runs in the browser
//! simulator.
#![forbid(unsafe_code)]

pub mod calls;
pub mod receipts;
pub mod status;

/// An account ID.
pub type Account = [u8; 16];
/// A message ID (16 random bytes, PROTOCOL §5.1).
pub type MessageId = [u8; 16];
