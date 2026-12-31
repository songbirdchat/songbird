//! Optional trial diagnostics. No keys, identifiers or message contents.
//! Keep samples in RAM so a trace write cannot delay a commit under test.
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static TRACE: OnceLock<Mutex<Vec<Sample>>> = OnceLock::new();

/// Collect one sample per transaction attempt until the next drain.
pub fn enable() {
    TRACE.get_or_init(Mutex::default);
}

/// A bounded set of samples in microseconds, attributed to the end of each attempt.
#[derive(Debug)]
pub struct Sample {
    pub end_ms: u64,
    pub queued_us: u64,
    pub prepare_us: u64,
    pub commit_us: u64,
    pub total_us: u64,
    pub jobs: usize,
    pub error: i32,
}
/// Remove all accumulated samples, including those from both application instances.
pub fn drain() -> Vec<Sample> {
    TRACE.get().map_or_else(Vec::new, |samples| {
        std::mem::take(
            &mut *samples
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    })
}
pub(crate) fn start() -> Option<Instant> {
    TRACE.get().map(|_| Instant::now())
}
fn us(duration: Duration) -> u64 {
    duration.as_micros().try_into().unwrap_or(u64::MAX)
}
pub(crate) fn finish(
    enqueued: Option<Instant>,
    first: Option<Instant>,
    attempt: Option<Instant>,
    commit: Option<Instant>,
    jobs: usize,
    error: i32,
) {
    if let (Some(t), Some(enqueued), Some(first), Some(attempt)) =
        (TRACE.get(), enqueued, first, attempt)
    {
        let end = Instant::now();
        let sample = Sample {
            end_ms: super::now_ms(),
            queued_us: us(first.duration_since(enqueued)),
            prepare_us: us(commit.unwrap_or(end).duration_since(attempt)),
            commit_us: us(end.duration_since(commit.unwrap_or(end))),
            total_us: us(end.duration_since(enqueued)),
            jobs,
            error,
        };
        let mut samples = t.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if samples.len() < 1_000_000 {
            samples.push(sample);
        }
    }
}
