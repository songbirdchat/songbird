//! After a connection ended: whether the device still owes a confirmation, and its wake-up.
//!
//! The rule is [`songbird_delivery_rules::handover`]. The mailbox answers it: mail that is still
//! there wasn't confirmed, and the server's own stamp on it says when it came, and that it is
//! something people see (receipts and the like carry none, and never wake anyone). The mail is
//! then routed once more, as any resend is: a device that is back, on whichever node, gets it
//! and drops the duplicate, and one that isn't back is woken.
//!
//! A node that dies takes its waits with it. The mail stays in the mailbox, for the next wake-up
//! or the app's next look.

use std::time::Duration;

use songbird_delivery_rules::handover::{BACK_WITHIN, LOOKS, came_during};
use songbird_mailbox::{Mailbox, MailboxError};
use songbird_proto::envelope::Stamp;
use songbird_router::{Live, Routed, Router};
use songbird_types::DeviceId;
use tokio::sync::watch;

use crate::Shared;

/// The wait on a node that is stopping: its devices reconnect elsewhere at once.
const STOPPING: Duration = Duration::from_secs(2);
/// Pages of the mailbox read for one device. Whoever has more waiting was woken for it.
const PAGES: usize = 8;

/// A connection that ended.
#[derive(Clone, Copy)]
pub(crate) struct Left {
    pub(crate) device: DeviceId,
    /// The highest `seq` it confirmed.
    pub(crate) acked: u64,
    /// When it got the device, by this node's clock.
    pub(crate) attached_at_ms: u64,
}

/// Waits for the device to come back and confirm, and wakes it when it doesn't.
pub(crate) async fn settle<M: Mailbox, R: Router>(
    shared: &Shared<M, R>,
    left: Left,
    mut stopping: watch::Receiver<bool>,
) {
    settle_until(
        shared,
        left,
        async move {
            if stopping.wait_for(|s| *s).await.is_err() {
                std::future::pending::<()>().await;
            }
        },
        tokio::time::sleep,
    )
    .await;
}

/// Keep post-session work on the same executor as the session.
pub(crate) async fn settle_until<M: Mailbox, R: Router, F: Future<Output = ()>>(
    shared: &Shared<M, R>,
    left: Left,
    stopping: impl Future<Output = ()>,
    sleep: impl Fn(Duration) -> F,
) {
    use futures_util::FutureExt as _;
    let mut stopping = std::pin::pin!(stopping.fuse());
    if !shared.push.is_enabled() {
        return;
    }
    for _ in 0..LOOKS {
        let last = futures_util::select_biased! {
            () = sleep(BACK_WITHIN).fuse() => false,
            () = stopping => {
                sleep(STOPPING).await;
                true
            }
        };
        match unconfirmed(shared, &left).await {
            Ok(None) => return,
            Ok(Some(mail)) => {
                if shared.router.route(&left.device, mail).await == Routed::Offline {
                    shared.metrics.handover_wakes.inc();
                    shared.push.offline(left.device);
                    return;
                }
            }
            Err(_) => shared.metrics.mailbox_errors.inc(),
        }
        if last {
            return;
        }
    }
}

/// The first mail that came during the connection, is something people see, and wasn't confirmed.
async fn unconfirmed<M: Mailbox, R: Router>(
    shared: &Shared<M, R>,
    left: &Left,
) -> Result<Option<Live>, MailboxError> {
    if shared.mailbox.device_locked() {
        // Never route the stored lock as live plaintext. An empty internal
        // notification asks a reattached session to drain from its own cursor.
        return Ok(shared
            .mailbox
            .wake_seq(&left.device, left.acked, left.attached_at_ms)
            .await?
            .map(|seq| Live {
                seq,
                envelope: bytes::Bytes::new(),
            }));
    }
    let page = shared.config.session.drain_page.max(1);
    let mut after = left.acked;
    for _ in 0..PAGES {
        let batch = shared
            .mailbox
            .fetch_after(&left.device, after, page)
            .await?;
        let full = batch.len() == page;
        for mail in batch {
            after = mail.seq;
            let seen = Stamp::split(&mail.envelope)
                .is_ok_and(|(stamp, _)| came_during(stamp.stamped_at_ms, left.attached_at_ms));
            if seen {
                return Ok(Some(Live {
                    seq: mail.seq,
                    envelope: mail.envelope,
                }));
            }
        }
        if !full {
            break;
        }
    }
    Ok(None)
}

#[cfg(test)]
#[path = "handover/tests.rs"]
mod tests;
