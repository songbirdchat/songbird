//! The outbox tried again while connected (D-0322).
//!
//! A send the server refuses for now (busy, or rate limiting, with its own wait) or that loses
//! one request leaves its message in the outbox. Before D-0322 only the next connect sent it
//! again, and a connection that stayed up kept the message waiting indefinitely, silently. The
//! messenger now says when a send leaves a message waiting; this task then tries the outbox again
//! after the server's wait, doubling it while messages still wait (up to two minutes), for as
//! long as the link is up. Offline, it stops: the next connect flushes the outbox itself.
//!
//! A send that meets a device with no keys yet (linked moments ago) waits the same way, and so
//! do the delivered receipts waiting for one: they go with the outbox, not at the next minute's
//! tick (D-0351).

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;

use crate::actor::WeakActor;
use crate::delivery::Link;
use crate::observable::Observable;

/// The shortest and longest waits between tries.
const MIN_WAIT: Duration = Duration::from_millis(500);
const MAX_WAIT: Duration = Duration::from_secs(120);

/// Tries the outbox again each time `told` says a send left a message waiting, after the wait
/// it gives (milliseconds). Ends with the messenger (which holds the sender) or the actor.
pub(crate) fn start(
    handle: &tokio::runtime::Handle,
    actor: WeakActor,
    link: Arc<Observable<Link>>,
    mut told: mpsc::UnboundedReceiver<u32>,
) {
    handle.spawn(async move {
        while let Some(ms) = told.recv().await {
            let mut wait = Duration::from_millis(u64::from(ms)).clamp(MIN_WAIT, MAX_WAIT);
            loop {
                tokio::time::sleep(wait).await;
                // What the sends meanwhile said is this same wait, already under way.
                while told.try_recv().is_ok() {}
                if link.get() != Link::Connected {
                    break;
                }
                let Some(actor) = actor.upgrade() else {
                    return;
                };
                log::info!("the outbox is tried again");
                let waits = actor
                    .run(|m| {
                        Box::pin(async move {
                            if let Err(e) = m.flush_queued().await {
                                log::info!("the outbox didn't empty: {e}");
                            }
                            if m.receipts_waiting().unwrap_or(false)
                                && let Err(e) = m.flush_receipts().await
                            {
                                log::info!("delivered receipts wait to go again: {e}");
                            }
                            m.outbox_waits().unwrap_or(false)
                                || m.receipts_waiting().unwrap_or(false)
                        })
                    })
                    .await;
                match waits {
                    Ok(true) => wait = wait.saturating_mul(2).min(MAX_WAIT),
                    Ok(false) => break,
                    Err(_) => return,
                }
            }
        }
    });
}
