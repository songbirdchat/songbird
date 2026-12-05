//! The work behind each benchmarked call, written once. Both binding crates (`bolt`, `uni`)
//! wrap these functions one to one, so a difference in a measurement is the binding's.
//!
//! The shapes are the core's (`PHX-plan.md`, "Architecture"):
//! - plain calls, with strings and lists of records (a chat list);
//! - async calls answered on the core's own tokio runtime;
//! - a stream of state (chat summaries as they change);
//! - callbacks into the platform (the platform trait: an event, the vault key);
//! - byte buffers for media frames, both ways.

#![forbid(unsafe_code)]

use std::sync::OnceLock;

/// A chat as the chat list shows it: the record that crosses most often.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: u64,
    pub title: String,
    pub preview: String,
    pub unread: u32,
    pub updated_ms: i64,
    pub pinned: bool,
}

/// A deterministic summary for `id`: a 12-character title and a 48-character preview, about
/// what the chat list carries.
#[must_use]
pub fn summary(id: u64) -> Summary {
    Summary {
        id,
        title: format!("Chat {id:07}"),
        preview: format!("The last message in chat {id:07}, cut to fit, ok"),
        unread: u32::try_from(id % 50).unwrap_or(0),
        updated_ms: 1_764_892_800_000_i64.saturating_add(i64::try_from(id).unwrap_or(0)),
        pinned: id % 7 == 0,
    }
}

/// The first `n` chats.
#[must_use]
pub fn chat_list(n: u32) -> Vec<Summary> {
    (0..u64::from(n)).map(summary).collect()
}

/// The core's runtime: one multi-threaded tokio runtime for the process, as the core will own.
///
/// # Panics
/// If the operating system refuses the runtime's threads at the first call.
pub fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("core")
            .build()
            .unwrap_or_else(|e| panic!("the core's runtime: {e}"))
    })
}

/// An async call answered on the core's runtime: the caller's executor awaits a task spawned
/// there, as every core service call will.
pub async fn fetch(id: u64) -> Summary {
    runtime()
        .spawn(async move { summary(id) })
        .await
        .unwrap_or_else(|_| summary(id))
}

/// A video frame of `width × height` RGBA pixels, every byte `seq`'s low byte: the work of
/// filling it is a `memset`, so the measurement is the crossing.
#[must_use]
pub fn frame(width: u32, height: u32, seq: u32) -> Vec<u8> {
    let len = usize::try_from(u64::from(width) * u64::from(height) * 4).unwrap_or(0);
    vec![seq.to_le_bytes()[0]; len]
}

/// What the core does with a frame it receives: reads it (every 4096th byte, so the cost is
/// the crossing, not the read).
#[must_use]
pub fn checksum(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .step_by(4096)
        .fold(0u32, |acc, b| acc.wrapping_add(u32::from(*b)))
        .wrapping_add(u32::try_from(bytes.len()).unwrap_or(u32::MAX))
}

/// The bytes the platform's vault key is checked against (32, a key's length).
pub const KEY_LEN: usize = 32;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summaries_are_deterministic_and_sized_like_the_chat_list() {
        let s = summary(42);
        assert_eq!(s, summary(42));
        assert_eq!(s.title.len(), 12);
        assert_eq!(s.preview.len(), 48);
        assert!(summary(7).pinned && !summary(8).pinned);
        assert_eq!(chat_list(1000).len(), 1000);
    }

    #[test]
    fn fetch_answers_on_the_runtime() {
        let got = runtime().block_on(fetch(9));
        assert_eq!(got, summary(9));
    }

    #[test]
    fn frames_have_their_size_and_checksums_see_them() {
        let f = frame(1280, 720, 0x1_02);
        assert_eq!(f.len(), 1280 * 720 * 4);
        assert!(f.iter().all(|b| *b == 2));
        assert_eq!(checksum(&f), checksum(&frame(1280, 720, 2)));
        assert_ne!(checksum(&f), checksum(&frame(1280, 720, 3)));
    }
}
