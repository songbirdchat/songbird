//! Short-lived delivery hints. No account IDs or contact status, and a
//! separate keyed namespace from the durable inbox. A lease is never a
//! credential. The target node still checks its live connection table.
use super::{
    DeviceId, FdbError, FdbMailbox, Inner, MailboxError, Tag, Transaction, TransactionOption,
    now_ms, rows, try_join_all, unavailable,
};
use std::sync::Arc;

/// One renewal transaction, including expiry index updates.
pub const RENEW_BATCH: usize = 256;
/// Allow two missed renewal ticks before a crash makes the hint disappear.
pub const RENEW_SECONDS: u64 = 30;
const TTL_MS: u64 = RENEW_SECONDS * 3_000;

/// Node ID and a connection ID scoped to a random process incarnation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Owner {
    /// Hash of the advertised node address.
    pub node: u64,
    /// Unique across restarts of that node.
    pub incarnation: u64,
    /// Monotonic within a process.
    pub conn: u64,
}

/// Narrow handle to the mailbox cluster. No second database or client network.
#[derive(Clone)]
pub struct Owners(Arc<Inner>);

impl std::fmt::Debug for Owners {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Owners").finish_non_exhaustive()
    }
}

impl FdbMailbox {
    /// Device ownership directory for direct routing.
    #[must_use]
    pub fn owners(&self) -> Owners {
        Owners(self.inner.clone())
    }
}

impl Inner {
    fn owner_tag(&self, d: &DeviceId) -> Tag {
        self.secrets.owner(d.as_bytes())
    }

    fn expiry(&self, deadline: u64, tag: &Tag) -> Vec<u8> {
        self.layout.key(b'Y', &[&deadline.to_be_bytes(), tag])
    }

    fn read_owner(&self, key: &[u8], value: &[u8]) -> Option<(Owner, u64)> {
        let v = self.secrets.open(key, value).ok()?;
        let ([node, incarnation, conn, deadline], []) = v.as_chunks::<8>() else {
            return None;
        };
        Some((
            Owner {
                node: u64::from_be_bytes(*node),
                incarnation: u64::from_be_bytes(*incarnation),
                conn: u64::from_be_bytes(*conn),
            },
            u64::from_be_bytes(*deadline),
        ))
    }

    pub(super) async fn clear_owner(
        &self,
        trx: &Transaction,
        d: &DeviceId,
    ) -> Result<(), FdbError> {
        let tag = self.owner_tag(d);
        let key = self.layout.key(b'O', &[&tag]);
        if let Some((_, expires)) = trx
            .get(&key, false)
            .await?
            .and_then(|v| self.read_owner(&key, &v))
        {
            trx.clear(&self.expiry(expires, &tag));
        }
        trx.clear(&key);
        Ok(())
    }
}

impl Owners {
    fn begin(&self) -> Result<Transaction, FdbError> {
        let trx = self.0.begin()?;
        trx.set_option(TransactionOption::Timeout(300))?;
        Ok(trx)
    }

    /// Resolve a batch at a single read version, in input order.
    /// # Errors
    /// The caller should fall back to live peer discovery on a failed read.
    pub async fn lookup(&self, devices: &[DeviceId]) -> Result<Vec<Option<u64>>, MailboxError> {
        let inner = &self.0;
        let trx = self.begin().map_err(unavailable)?;
        let now = now_ms();
        let reads = devices.iter().map(|d| {
            let key = inner.layout.key(b'O', &[&inner.owner_tag(d)]);
            let tx = &trx;
            async move {
                let v = tx.get(&key, true).await?;
                Ok::<_, FdbError>(
                    v.and_then(|v| inner.read_owner(&key, &v))
                        .filter(|(_, end)| *end > now)
                        .map(|(owner, _)| owner.node),
                )
            }
        });
        try_join_all(reads).await.map_err(unavailable)
    }

    /// Reconcile one latest attachment change per device against the
    /// authoritative local table. A delayed change cannot evict a successor.
    /// # Errors
    /// The directory could not be updated.
    pub async fn reconcile(
        &self,
        changes: &[(DeviceId, Owner)],
        current: impl Fn(&DeviceId, u64) -> bool + Sync,
    ) -> Result<(), MailboxError> {
        for batch in changes.chunks(RENEW_BATCH) {
            self.write(batch, true, &current).await?;
        }
        Ok(())
    }

    /// Refresh matching leases, recovering absent or expired entries after an outage.
    /// # Errors
    /// The directory could not be updated.
    pub async fn renew(
        &self,
        sessions: &[(DeviceId, Owner)],
        current: impl Fn(&DeviceId, u64) -> bool + Sync,
    ) -> Result<(), MailboxError> {
        for batch in sessions.chunks(RENEW_BATCH) {
            self.write(batch, false, &current).await?;
        }
        Ok(())
    }

    async fn write(
        &self,
        sessions: &[(DeviceId, Owner)],
        claim: bool,
        current: impl Fn(&DeviceId, u64) -> bool + Sync,
    ) -> Result<(), MailboxError> {
        let inner = &self.0;
        transact!(self, |trx| {
            let now = now_ms();
            let end = now.saturating_add(TTL_MS);
            let reads = sessions.iter().map(|(device, _)| {
                let tag = inner.owner_tag(device);
                let key = inner.layout.key(b'O', &[&tag]);
                async move {
                    let old = trx
                        .get(&key, false)
                        .await?
                        .and_then(|v| inner.read_owner(&key, &v));
                    Ok::<_, FdbError>((tag, key, old))
                }
            });
            for ((device, owner), (tag, key, old)) in
                sessions.iter().zip(try_join_all(reads).await?)
            {
                if !current(device, owner.conn) {
                    // This connection has already left. A later disconnect
                    // also supersedes earlier changes coalesced in this batch.
                    if claim
                        && let Some((previous, expires)) = old
                        && previous.node == owner.node
                        && previous.incarnation == owner.incarnation
                        && previous.conn <= owner.conn
                    {
                        trx.clear(&key);
                        trx.clear(&inner.expiry(expires, &tag));
                    }
                    continue;
                }
                if let Some((previous, expires)) = old {
                    if !claim && previous != *owner && expires > now {
                        continue;
                    }
                    trx.clear(&inner.expiry(expires, &tag));
                }
                let plain = [
                    owner.node.to_be_bytes(),
                    owner.incarnation.to_be_bytes(),
                    owner.conn.to_be_bytes(),
                    end.to_be_bytes(),
                ]
                .concat();
                let Ok(sealed) = inner.secrets.seal(&key, &plain) else {
                    return Ok(false);
                };
                trx.set(&key, &sealed);
                trx.set(&inner.expiry(end, &tag), &[]);
            }
            Ok(true)
        })
        .and_then(|ok| ok.then_some(()).ok_or(MailboxError::Unavailable))
    }

    /// Remove one bounded page of abandoned leases. Concurrent renewals conflict.
    /// # Errors
    /// The directory could not be scanned.
    pub async fn sweep(&self) -> Result<usize, MailboxError> {
        self.sweep_at(now_ms()).await
    }

    #[cfg(feature = "fdb-trial")]
    /// Simulate a crash timeout in the live test without sleeping.
    /// # Errors
    /// The directory could not be scanned.
    pub async fn expire_for_trial(&self) -> Result<usize, MailboxError> {
        self.sweep_at(now_ms() + TTL_MS + 1).await
    }

    async fn sweep_at(&self, now: u64) -> Result<usize, MailboxError> {
        let inner = &self.0;
        let start = inner.layout.key(b'Y', &[]);
        let end = inner.layout.key(b'Y', &[&now.to_be_bytes()]);
        transact!(self, |trx| {
            let expired = rows(trx, &start, &end, RENEW_BATCH, false).await?;
            let reads = expired.iter().map(|(k, _)| async move {
                if let Some(tag) = k.last_chunk::<16>() {
                    let key = inner.layout.key(b'O', &[tag]);
                    if let Some((_, expires)) = trx
                        .get(&key, false)
                        .await?
                        .and_then(|v| inner.read_owner(&key, &v))
                        && expires < now
                    {
                        trx.clear(&key);
                    }
                }
                trx.clear(k);
                Ok::<_, FdbError>(())
            });
            try_join_all(reads).await?;
            Ok(expired.len())
        })
    }
}
