//! An authenticated, store-only link from the HTTP service to delivery.
//! The caller already checked authorization, stamped the envelopes and
//! will route the returned sequences. Only the Send frame is admitted.
use super::{MailboxError, Payload, StoreOutcome, StoreRequest, StoreSend, store_request};
use bytes::{BufMut as _, Bytes, BytesMut};
use songbird_link::{Handler, LinkClient};
use songbird_proto::{
    ClientFrame, Limits,
    envelope::FRANKED_HEADER_LEN,
    frame::{Recipient, SendFrame, SendPayload},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

/// One submission per call. After a lost reply the application retries
/// the same logical send, possibly through a different delivery node.
pub struct Submitter {
    peers: Vec<LinkClient>,
    next: AtomicUsize,
    timeout: Duration,
}

impl std::fmt::Debug for Submitter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Submitter")
            .field("peers", &self.peers.len())
            .finish_non_exhaustive()
    }
}

impl Submitter {
    /// Configure mutually authenticated, private delivery endpoints.
    #[must_use]
    pub fn new(peers: Vec<LinkClient>, timeout: Duration) -> Self {
        Self {
            peers,
            next: AtomicUsize::new(0),
            timeout,
        }
    }
}
impl StoreSend for Submitter {
    async fn store_send(&self, req: StoreRequest) -> Result<StoreOutcome, MailboxError> {
        let index = self.next.fetch_add(1, Ordering::Relaxed) % self.peers.len().max(1);
        let peer = self.peers.get(index).ok_or(MailboxError::Unavailable)?;
        let n = req.payload.len();
        let data = encode(req).ok_or(MailboxError::Unavailable)?;
        let reply = tokio::time::timeout(self.timeout, peer.call(&data, self.timeout))
            .await
            .map_err(|_| MailboxError::Unavailable)?
            .map_err(|_| MailboxError::Unavailable)?;
        decode_reply(&reply, n)
    }
}

fn encode(req: StoreRequest) -> Option<Bytes> {
    if req.mls.is_some() || u16::try_from(req.payload.len()).is_err() || req.payload.is_empty() {
        return None;
    }
    let mut frame = SendFrame::per_device(0, req.idempotency_key?, Vec::new());
    // Blocked sends claim the idempotency key with an immediately
    // expired entry. Public Send frames deliberately disallow a zero TTL.
    let expired = req.expires_after == Some(Duration::ZERO);
    if let Some(duration) = req.expires_after.filter(|t| !t.is_zero()) {
        if duration.subsec_nanos() != 0 {
            return None;
        }
        frame.hints.expire_after_s = Some(u32::try_from(duration.as_secs()).ok()?);
    }
    frame.payload = match req.payload {
        Payload::PerDevice(rows) => SendPayload::PerDevice(
            rows.into_iter()
                .map(|r| Recipient {
                    device: r.device,
                    envelope: r.envelope,
                })
                .collect(),
        ),
        Payload::Shared { devices, body } => SendPayload::Shared { devices, body },
    };
    let mut out = BytesMut::new();
    out.put_u8(u8::from(expired));
    ClientFrame::Send(frame).encode(&mut out);
    Some(out.freeze())
}

fn encode_reply(value: Result<StoreOutcome, MailboxError>) -> Bytes {
    match value {
        Ok(v) => {
            let mut out = BytesMut::with_capacity(1 + 8 * v.seqs.len());
            out.put_u8(u8::from(v.replayed));
            for seq in v.seqs {
                out.put_u64(seq);
            }
            out.freeze()
        }
        Err(e) => Bytes::from(vec![match e {
            MailboxError::Unavailable => 2,
            MailboxError::Full => 3,
            MailboxError::IdempotencyConflict => 4,
            MailboxError::StaleEpoch => 5,
        }]),
    }
}
fn decode_reply(data: &[u8], count: usize) -> Result<StoreOutcome, MailboxError> {
    match data {
        [3] => Err(MailboxError::Full),
        [4] => Err(MailboxError::IdempotencyConflict),
        [5] => Err(MailboxError::StaleEpoch),
        [flag @ (0 | 1), rows @ ..] if rows.len() == count.saturating_mul(8) => Ok(StoreOutcome {
            replayed: *flag == 1,
            seqs: rows
                .as_chunks::<8>()
                .0
                .iter()
                .copied()
                .map(u64::from_be_bytes)
                .collect(),
        }),
        _ => Err(MailboxError::Unavailable),
    }
}

/// Install on an API-only link. Allow room for one server stamp per recipient.
pub fn handler<M: StoreSend>(mailbox: Arc<M>, mut limits: Limits) -> Handler {
    limits.max_envelope_bytes = limits.max_envelope_bytes.saturating_add(FRANKED_HEADER_LEN);
    limits.max_send_bytes = limits
        .max_send_bytes
        .saturating_add(limits.max_recipients.saturating_mul(FRANKED_HEADER_LEN));
    Arc::new(move |bytes| {
        let mailbox = mailbox.clone();
        Box::pin(async move {
            let Some(&mode @ (0 | 1)) = bytes.first() else {
                return encode_reply(Err(MailboxError::Unavailable));
            };
            let Ok(ClientFrame::Send(frame)) = ClientFrame::decode(&bytes.slice(1..), &limits)
            else {
                return encode_reply(Err(MailboxError::Unavailable));
            };
            let mut request = store_request(&frame);
            if mode == 1 {
                request.expires_after = Some(Duration::ZERO);
            }
            encode_reply(mailbox.store_send(request).await)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use songbird_mailbox::{Mailbox, memory::MemoryMailbox};
    use songbird_types::DeviceId;
    #[tokio::test]
    async fn api_retries_share_the_delivery_inbox() {
        let db = Arc::new(MemoryMailbox::new(100, 1));
        let f = handler(db.clone(), Limits::DEFAULT);
        let d = DeviceId::from_bytes([7; 16]);
        let request = StoreRequest {
            payload: Payload::Shared {
                devices: vec![d],
                body: Bytes::from_static(b"body"),
            },
            idempotency_key: Some([3; 16]),
            mls: None,
            expires_after: Some(Duration::from_secs(60)),
        };
        let Some(input) = encode(request.clone()) else {
            panic!("expected valid frame")
        };
        let outcome = decode_reply(&f(input).await, 1);
        assert!(outcome.is_ok_and(|v| v.seqs == [1] && !v.replayed));
        assert!(db.store(request.clone()).await.is_ok_and(|v| v.replayed));
        let mut blocked = request;
        blocked.idempotency_key = Some([4; 16]);
        blocked.expires_after = Some(Duration::ZERO);
        let Some(input) = encode(blocked.clone()) else {
            panic!("missing suppressed send")
        };
        assert!(decode_reply(&f(input).await, 1).is_ok());
        assert!(db.store(blocked).await.is_ok_and(|v| v.replayed));
        assert_eq!(db.fetch_after(&d, 0, 10).await.unwrap().len(), 1);
        assert!(decode_reply(&f(Bytes::new()).await, 1).is_err());
        assert!(decode_reply(&[0, 1], 1).is_err());
    }
}
