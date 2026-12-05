//! Songbird for macOS, Windows and Linux (D-0190): GPUI over the Rust core.
//!
//! M0 holds what the accessibility gate needed and M5 builds on:
//! - [`theme`]: today's tokens (`songbird-design-tokens`) as GPUI colours, in the skin each
//!   desktop gets (Apple on macOS, Fluent on Windows, Adwaita on Linux; CO-2);
//! - [`chats`]: the chat list and a conversation, wired to AccessKit through GPUI's roles,
//!   labels, states and actions, so VoiceOver, NVDA and Orca read and drive them.
//!
//! The views take their data from the caller; the core (M1) will feed them.

pub mod chats;
pub mod theme;
