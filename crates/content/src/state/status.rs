//! Message status (PROTOCOL §5.6): sending, sent, delivered, read, played, failed.
//!
//! It lives in `songbird-chat-state`, so the website's simulator runs the same source;
//! this path keeps its public API.

pub use songbird_chat_state::status::{Level, Local, Outgoing, Status};
