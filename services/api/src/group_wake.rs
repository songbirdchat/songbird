//! Wakes the phones that registered an address for a private group.
//!
//! - **A new entry worth a notice**: the request is answered first; the group is then put in a
//!   bounded channel ([`GroupWaker::entry`]), which never holds up a sender. One task coalesces
//!   per group, so a burst is one wake-up at once and one at its end, and queues one job per
//!   address, each to start at a random moment within [`SPREAD`].
//! - **A change of members** ends the addresses. The change's own transaction left them owed
//!   one last wake-up ([`Registry::last_wakes`]); the same task queues it and only then forgets
//!   them, so a crash or an unreachable queue delays it and a repeat is harmless.
//!
//! A job holds the sealed address and the hash it is bound to, never the group. Nothing here is
//! logged or counted per group.
use std::sync::Arc;
use std::time::Duration;

use songbird_accounts::Registry;
use songbird_accounts::private_log::wake::Wakes;
use songbird_jobs::{Job, Queue, Stream, WakeAddress, Work};
use songbird_send::PushMetrics;
use songbird_send::push::Coalescer;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

/// How far apart the members of one group are woken.
pub const SPREAD: Duration = Duration::from_secs(2);
/// How often ended addresses are looked for.
const LAST_EVERY: Duration = Duration::from_secs(2);
/// Groups waiting for the task.
const BUFFER: usize = 16_384;
/// Groups looked up at once.
const AT_ONCE: usize = 32;
/// Ended sets read at once (each holds up to 1,024 addresses).
const LAST_BATCH: u32 = 8;
/// What a stopping service still queues.
const STOP_GRACE: Duration = Duration::from_secs(2);

type Group = [u8; 16];

/// The request handler's side. Cheap to clone.
#[derive(Clone)]
pub struct GroupWaker {
    tx: mpsc::Sender<Group>,
    metrics: PushMetrics,
}

impl std::fmt::Debug for GroupWaker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GroupWaker(..)")
    }
}

impl GroupWaker {
    /// A waker for the task ([`Dispatcher::run`]) with the returned receiver.
    #[must_use]
    pub fn new(metrics: PushMetrics) -> (Self, mpsc::Receiver<Group>) {
        let (tx, rx) = mpsc::channel(BUFFER);
        (Self { tx, metrics }, rx)
    }

    /// A stored entry of `group` is worth a notice. Never blocks: past the buffer the wake-up is
    /// dropped and counted, and the entry waits in the log for the phones' next look.
    pub fn entry(&self, group: Group) {
        if self.tx.try_send(group).is_err() {
            self.metrics.dropped.inc();
        }
    }
}

/// The task's stores and counters.
#[derive(Debug)]
pub struct Dispatcher {
    /// The addresses.
    pub registry: Arc<Registry>,
    /// Where the wake-ups go.
    pub queue: Arc<Queue>,
    /// Shared with direct messages' wake-ups.
    pub metrics: PushMetrics,
}

impl Dispatcher {
    /// Runs until `stop`; `window` is the shortest time between two wake-ups for one group.
    pub async fn run(
        self: Arc<Self>,
        mut rx: mpsc::Receiver<Group>,
        window: Duration,
        mut stop: watch::Receiver<bool>,
    ) {
        let mut groups = Coalescer::new(window);
        let mut last = tokio::time::interval(LAST_EVERY);
        last.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let due = groups.next_due();
            let mut ready = Vec::new();
            tokio::select! {
                group = rx.recv() => {
                    let Some(group) = group else { return };
                    let now = Instant::now();
                    let mut next = Some(group);
                    while let Some(g) = next {
                        if groups.offer(g, now) {
                            ready.push(g);
                        }
                        next = (ready.len() < AT_ONCE).then(|| rx.try_recv().ok()).flatten();
                    }
                }
                () = async { tokio::time::sleep_until(due.unwrap_or_else(Instant::now)).await },
                    if due.is_some() => ready = groups.take_due(Instant::now(), AT_ONCE),
                _ = last.tick() => self.last().await,
                _ = stop.changed() => break,
            }
            for group in self.entries(ready).await {
                // Again at the window's end, until the store and the queue are back.
                groups.offer(group, Instant::now());
            }
            groups.prune(Instant::now());
        }
        // Stopping for an update: what waited for its window's end goes now.
        rx.close();
        let mut rest = groups.take_waiting();
        while let Ok(group) = rx.try_recv() {
            if !rest.contains(&group) && rest.len() < AT_ONCE * 32 {
                rest.push(group);
            }
        }
        let _ = tokio::time::timeout(STOP_GRACE, async {
            for some in rest.chunks(AT_ONCE) {
                self.entries(some.to_vec()).await;
            }
        })
        .await;
    }

    /// Wakes the phones of `groups`; the ones to try again come back.
    async fn entries(self: &Arc<Self>, groups: Vec<Group>) -> Vec<Group> {
        let mut tasks = tokio::task::JoinSet::new();
        for group in groups {
            let this = Arc::clone(self);
            tasks.spawn(async move { (!this.entry(&group).await).then_some(group) });
        }
        let mut again = Vec::new();
        while let Some(done) = tasks.join_next().await {
            again.extend(done.ok().flatten());
        }
        again
    }

    /// Whether the phones of `group` are taken care of.
    async fn entry(&self, group: &Group) -> bool {
        match self.registry.private_wakes(group).await {
            Ok(None) => true,
            Ok(Some(wakes)) => self.enqueue(&wakes).await,
            Err(_) => {
                tracing::warn!("private group addresses unavailable; wake-ups wait");
                false
            }
        }
    }

    /// Queues the last wake-ups owed. What cannot be queued stays for the next round.
    async fn last(&self) {
        loop {
            let Ok(owed) = self.registry.last_wakes(LAST_BATCH).await else {
                tracing::warn!("ended private group addresses unavailable; read again soon");
                return;
            };
            for wakes in &owed {
                if !self.enqueue(wakes).await
                    || self.registry.last_wakes_sent(&wakes.bind).await.is_err()
                {
                    return;
                }
            }
            if owed.len() < usize::try_from(LAST_BATCH).unwrap_or(usize::MAX) {
                return;
            }
        }
    }

    async fn enqueue(&self, wakes: &Wakes) -> bool {
        let jobs: Vec<Job> = wakes
            .addresses
            .iter()
            .filter_map(|a| {
                Job::new(Work::Wake {
                    bind: wakes.bind,
                    address: WakeAddress::new(a)?,
                })
                .ok()
            })
            .collect();
        match self.queue.enqueue_spread(Stream::Push, &jobs, SPREAD).await {
            Ok(()) => {
                self.metrics
                    .jobs
                    .inc_by(u64::try_from(jobs.len()).unwrap_or(u64::MAX));
                true
            }
            Err(e) => {
                tracing::warn!(error = %e, "job queue unavailable; private group wake-ups wait");
                false
            }
        }
    }
}
