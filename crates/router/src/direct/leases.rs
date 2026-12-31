//! The local table is authoritative. A failed lease write must not reject a
//! connection, and renewal must not steal a newer connection on another node.
use super::{Arc, DeviceId, Duration, Inner, Ordering};
use songbird_mailbox::fdb::owners::{Owner, Owners, RENEW_BATCH, RENEW_SECONDS};
use std::time::Instant;

// Independent, bounded FIFO lanes. Changes to one device never overtake
// each other and a replicated commit never stalls a WebSocket handshake.
type Change = (DeviceId, u64);
type Lane = (flume::Sender<Change>, flume::Receiver<Change>);
const LANES: usize = 4;
pub(super) struct Leases {
    lanes: [Lane; LANES],
    pub(super) store: Owners,
    identity: Owner,
    // Both hits and misses are brief routing hints, never visibility or authorization.
    cache: papaya::HashMap<DeviceId, (Instant, Option<u64>)>,
}

impl Leases {
    pub(super) fn new(store: Owners, node: u64) -> std::io::Result<Self> {
        let mut bytes = [0; 8];
        aws_lc_rs::rand::fill(&mut bytes)
            .map_err(|_| std::io::Error::other("router incarnation"))?;
        Ok(Self {
            store,
            lanes: std::array::from_fn(|_| flume::bounded(4096)),
            cache: papaya::HashMap::new(),
            identity: Owner {
                node,
                incarnation: u64::from_be_bytes(bytes),
                conn: 0,
            },
        })
    }
    pub(super) fn note(&self, device: DeviceId, owner: Option<u64>, at: Instant) {
        let map = self.cache.pin();
        if map.len() >= super::MAX_HINTS {
            map.clear();
        }
        // A takeover racing an old read must win.
        map.compute(device, |old| {
            if old.is_some_and(|(_, v)| v.0 > at) {
                papaya::Operation::Abort(())
            } else {
                papaya::Operation::Insert((at, owner))
            }
        });
    }

    pub(super) async fn lookup(
        &self,
        inner: &Inner,
        devices: &[DeviceId],
    ) -> Option<Vec<Option<u64>>> {
        let at = Instant::now();
        let mut missing = Vec::new();
        let mut positions = Vec::new();
        let mut result = Vec::with_capacity(devices.len());
        {
            let cache = self.cache.pin();
            for (i, d) in devices.iter().enumerate() {
                if let Some((since, node)) = cache.get(d)
                    && at.saturating_duration_since(*since)
                        < Duration::from_secs(if node.is_some() { 10 } else { 2 })
                {
                    result.push(*node);
                } else {
                    positions.push(i);
                    missing.push(*d);
                    result.push(None);
                }
            }
        }
        if !missing.is_empty() {
            inner.stats.lookups.fetch_add(
                u64::try_from(missing.len()).unwrap_or_default(),
                Ordering::Relaxed,
            );
            let Ok(found) = self.store.lookup(&missing).await else {
                inner.stats.directory_errors.fetch_add(1, Ordering::Relaxed);
                return None;
            };
            for ((d, i), owner) in missing.into_iter().zip(positions).zip(found) {
                self.note(d, owner, at);
                if let Some(slot) = result.get_mut(i) {
                    *slot = owner;
                }
            }
        }
        Some(result)
    }

    fn owner(&self, conn: u64) -> Owner {
        Owner {
            conn,
            ..self.identity
        }
    }
    fn current(inner: &Inner, d: &DeviceId, conn: u64) -> bool {
        inner
            .local
            .sessions
            .pin()
            .get(d)
            .is_some_and(|h| h.opened.order == conn)
    }
    pub(super) fn changed(&self, inner: &Inner, d: DeviceId, conn: u64) {
        let index = usize::from(d.as_bytes().first().copied().unwrap_or_default()) % LANES;
        let Some((tx, _)) = self.lanes.get(index) else {
            return;
        };
        inner.stats.pending_leases.fetch_add(1, Ordering::Relaxed);
        if tx.try_send((d, conn)).is_err() {
            // The next renewal repairs missed claims. Disconnects age out.
            inner.stats.pending_leases.fetch_sub(1, Ordering::Relaxed);
            inner.stats.directory_errors.fetch_add(1, Ordering::Relaxed);
        }
    }

    async fn writer(inner: Arc<Inner>, rx: flume::Receiver<Change>) {
        let Some(leases) = &inner.leases else { return };
        while let Ok(first) = rx.recv_async().await {
            let mut latest = std::collections::HashMap::<DeviceId, u64>::new();
            let mut count = 0;
            for (d, conn) in std::iter::once(first)
                .chain(rx.try_iter())
                .take(RENEW_BATCH)
            {
                count += 1;
                latest
                    .entry(d)
                    .and_modify(|c| *c = (*c).max(conn))
                    .or_insert(conn);
            }
            let changes: Vec<_> = latest
                .into_iter()
                .map(|(d, c)| (d, leases.owner(c)))
                .collect();
            for attempt in 0..3 {
                if leases
                    .store
                    .reconcile(&changes, |d, c| Self::current(&inner, d, c))
                    .await
                    .is_ok()
                {
                    break;
                }
                inner
                    .stats
                    .directory_retries
                    .fetch_add(1, Ordering::Relaxed);
                if attempt == 2 {
                    inner.stats.directory_errors.fetch_add(1, Ordering::Relaxed);
                } else {
                    compio::time::sleep(Duration::from_millis(10)).await;
                }
            }
            inner
                .stats
                .pending_leases
                .fetch_sub(count, Ordering::Release);
        }
    }

    pub(super) async fn maintain(inner: Arc<Inner>) {
        let Some(leases) = &inner.leases else { return };
        for (_, rx) in &leases.lanes {
            compio::runtime::spawn(Self::writer(inner.clone(), rx.clone())).detach();
        }
        loop {
            compio::time::sleep(Duration::from_secs(RENEW_SECONDS)).await;
            leases
                .cache
                .pin()
                .retain(|_, entry| entry.0.elapsed() < Duration::from_secs(10));
            let sessions: Vec<_> = inner
                .local
                .sessions
                .pin()
                .iter()
                .map(|(d, h)| (*d, leases.owner(h.opened.order)))
                .collect();
            for batch in sessions.chunks(RENEW_BATCH) {
                if leases
                    .store
                    .renew(batch, |d, conn| Self::current(&inner, d, conn))
                    .await
                    .is_err()
                {
                    inner.stats.directory_errors.fetch_add(1, Ordering::Relaxed);
                    break;
                }
            }
            // Limit catch-up traffic after an outage.
            for _ in 0..16 {
                match leases.store.sweep().await {
                    Ok(RENEW_BATCH) => {}
                    Ok(_) => break,
                    Err(_) => {
                        inner.stats.directory_errors.fetch_add(1, Ordering::Relaxed);
                        break;
                    }
                }
            }
        }
    }
}
