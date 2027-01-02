//! One authenticated sender request, one directory read version, at most
//! one local-only frame per remote owner. No API credentials for the store.
use super::{ASK_TIMEOUT, Bytes, DeviceId, Inner, Ordering, Reply, Request, Routed, State};
use futures_util::{StreamExt as _, stream};
use std::collections::HashMap;

type Events = Vec<(DeviceId, Bytes)>;

impl Inner {
    #[cfg_attr(
        not(feature = "fdb-owners"),
        expect(clippy::unused_self, reason = "only the FoundationDB build has one")
    )]
    pub(super) fn has_directory(&self) -> bool {
        #[cfg(feature = "fdb-owners")]
        {
            self.leases.is_some()
        }
        #[cfg(not(feature = "fdb-owners"))]
        {
            false
        }
    }

    #[cfg_attr(
        not(feature = "fdb-owners"),
        expect(
            clippy::unused_async,
            clippy::unused_async_trait_impl,
            reason = "only the FoundationDB build has anything to wait for"
        )
    )]
    async fn lookup(&self, devices: &[DeviceId]) -> Option<Vec<Option<u64>>> {
        #[cfg(not(feature = "fdb-owners"))]
        let _ = devices;
        #[cfg(feature = "fdb-owners")]
        if let Some(leases) = &self.leases {
            return leases.lookup(self, devices).await;
        }
        None
    }

    pub(super) async fn distribute(&self, events: Events) -> usize {
        let mut queued = 0;
        let mut remote = Vec::new();
        for (d, p) in events {
            if self.local.holds(&d) {
                queued += usize::from(
                    self.local
                        .route_ephemeral_now(&d, Bytes::copy_from_slice(&p))
                        == Routed::Queued,
                );
            } else {
                remote.push((d, p));
            }
        }
        if remote.is_empty() {
            return queued;
        }
        let peers = self.peers.load_full();
        let mixed = peers
            .iter()
            .any(|p| p.state() == State::Up && !p.directory.load(Ordering::Acquire));
        let devices: Vec<_> = remote.iter().map(|(d, _)| *d).collect();
        let owners = if mixed {
            None
        } else {
            self.lookup(&devices).await
        };
        let Some(owners) = owners else {
            // Old peers, or unavailable directory. Preserve best-effort delivery.
            return queued
                + stream::iter(remote)
                    .map(
                        |(d, p)| async move { self.route_away(&d, Request::Ephemeral(d, p)).await },
                    )
                    .buffer_unordered(32)
                    .filter(|r| std::future::ready(*r == Routed::Queued))
                    .count()
                    .await;
        };
        let mut grouped: HashMap<u64, Events> = HashMap::new();
        for (event, owner) in remote.into_iter().zip(owners) {
            if let Some(node) = owner {
                grouped.entry(node).or_default().push(event);
            }
        }
        let sends = grouped.into_iter().filter_map(|(id, events)| {
            let peer = peers
                .iter()
                .find(|p| p.id == id && p.state() == State::Up)?
                .clone();
            self.stats.batches.fetch_add(1, Ordering::Relaxed);
            Some(async move {
                if let Some(Reply::Count(n)) =
                    peer.tell(&Request::Deliver(events), ASK_TIMEOUT).await
                {
                    usize::from(n)
                } else {
                    self.stats.unanswered.fetch_add(1, Ordering::Relaxed);
                    0
                }
            })
        });
        stream::iter(sends)
            .buffer_unordered(16)
            .fold(queued, |a, n| std::future::ready(a + n))
            .await
    }
}
