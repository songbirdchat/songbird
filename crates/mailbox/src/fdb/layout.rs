//! Keys and values.
//!
//! Every key starts with the mailbox's prefix. A device appears only as a keyed hash.
//!
//! | Key | Value |
//! | --- | --- |
//! | `C` device | last `seq` allocated, last one with a shared body, ID of the device's key, last `seq` before that key |
//! | `P` device | the device's public key, ID of the one before |
//! | `K` device key chain | what the device needs to begin a chain of message keys |
//! | `F` device | last `seq` acknowledged |
//! | `M` device seq | stored ms, deadline ms, sealed: the locked envelope, or the ID of a shared body and its locked key |
//! | `S` device seq | ID of the shared body (shared entries only: what an ACK must release) |
//! | `B` body | sealed shared body |
//! | `R` body | entries that still refer to it |
//! | `I` keyed hash of the idempotency key | expiry ms, recipients' fingerprint and `seq`s in device tag order |
//! | `J` expiry ms, same hash | nothing (finds expired `I`) |
//! | `E` keyed hash of the MLS group | epoch |
//! | `T` hour, device | nothing (which devices were written to in that hour) |
//! | `D` deadline ms, device, seq | nothing (entries with their own deadline) |
//! | `L` device seq | deadline, for removal of D |
//! | `H` device hour | reverse index for T |
//! | `N` device seq | sealed handover timestamp and expiry of a visible message |
//! | `X` | global erasure epoch |
//! | `V` | sealed store identity pinned in the registry |
//! | `W` writer | number of the last batch it committed |
//! | `O` routing tag | sealed owner and connection lease |
//! | `Y` expiry ms, routing tag | expiry index for O |
//! | `G` | store generation |

/// A device's keyed hash.
pub(crate) type Tag = [u8; 16];
/// A shared body's random ID.
pub(crate) type BodyId = [u8; 16];

use super::lock::KeyId;

/// No deadline of its own.
pub(crate) const NEVER: u64 = u64::MAX;

const INLINE: u8 = 0;
const SHARED: u8 = 1;

/// Builds keys under one prefix.
#[derive(Debug, Clone)]
pub(crate) struct Layout {
    prefix: Vec<u8>,
}

impl Layout {
    pub(crate) fn new(prefix: &[u8]) -> Self {
        Self {
            prefix: prefix.to_vec(),
        }
    }

    pub(crate) fn key(&self, kind: u8, parts: &[&[u8]]) -> Vec<u8> {
        let len = parts.iter().map(|p| p.len()).sum::<usize>();
        let mut k = Vec::with_capacity(self.prefix.len() + 1 + len);
        k.extend_from_slice(&self.prefix);
        k.push(kind);
        for p in parts {
            k.extend_from_slice(p);
        }
        k
    }

    /// Every key of the mailbox.
    #[cfg(feature = "fdb-trial")]
    pub(crate) fn everything(&self) -> (Vec<u8>, Vec<u8>) {
        (self.key(0, &[]), self.key(0xFF, &[]))
    }

    /// The keys of `kind` for `device` with `after < seq <= up_to`.
    pub(crate) fn seqs(
        &self,
        kind: u8,
        device: &Tag,
        after: u64,
        up_to: u64,
    ) -> (Vec<u8>, Vec<u8>) {
        let first = after.saturating_add(1).to_be_bytes();
        let mut end = self.key(kind, &[device, &up_to.to_be_bytes()]);
        // Just past the last key.
        end.push(0);
        (self.key(kind, &[device, &first]), end)
    }

    /// Every key of `kind` for `device`.
    pub(crate) fn all(&self, kind: u8, device: &Tag) -> (Vec<u8>, Vec<u8>) {
        let mut end = self.key(kind, &[device]);
        end.extend_from_slice(&[0xFF; 64]);
        (self.key(kind, &[device]), end)
    }

    /// The `seq` at the end of an `M`, `S` or `D` key.
    pub(crate) fn seq_of(key: &[u8]) -> Option<u64> {
        key.last_chunk::<8>().map(|b| u64::from_be_bytes(*b))
    }

    /// The device and `seq` at the end of a `D` key.
    pub(crate) fn device_seq_of(key: &[u8]) -> Option<(Tag, u64)> {
        let (tag, seq) = key.last_chunk::<24>()?.split_first_chunk::<16>()?;
        Some((*tag, u64::from_be_bytes(seq.try_into().ok()?)))
    }
}

/// A number stored as `FoundationDB`'s atomic add reads it.
pub(crate) fn number(b: &[u8]) -> Option<u64> {
    b.try_into().ok().map(u64::from_le_bytes)
}

/// The value of a `C` key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Counter {
    pub(crate) last: u64,
    /// So an ACK looks for shared bodies only where there are some.
    pub(crate) last_shared: u64,
    /// The device key in use.
    pub(crate) key: KeyId,
    /// Messages after this one are locked for it.
    pub(crate) key_since: u64,
}

impl Counter {
    pub(crate) fn encode(self) -> Vec<u8> {
        let mut v = Vec::with_capacity(32);
        v.extend_from_slice(&self.last.to_be_bytes());
        v.extend_from_slice(&self.last_shared.to_be_bytes());
        v.extend_from_slice(&self.key);
        v.extend_from_slice(&self.key_since.to_be_bytes());
        v
    }

    pub(crate) fn decode(b: &[u8]) -> Option<Self> {
        let ([last, shared, key, since], []) = b.as_chunks::<8>() else {
            return None;
        };
        Some(Self {
            last: u64::from_be_bytes(*last),
            last_shared: u64::from_be_bytes(*shared),
            key: *key,
            key_since: u64::from_be_bytes(*since),
        })
    }
}

/// The value of an `M` key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry<'a> {
    pub(crate) stored_ms: u64,
    pub(crate) deadline_ms: u64,
    pub(crate) body: Body<'a>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Body<'a> {
    Sealed(&'a [u8]),
    /// The body, and its key: locked for this device, then sealed.
    Shared(BodyId, &'a [u8]),
}

impl<'a> Entry<'a> {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let (kind, id, body): (u8, &[u8], &[u8]) = match &self.body {
            Body::Sealed(b) => (INLINE, &[], b),
            Body::Shared(id, key) => (SHARED, id, key),
        };
        let mut v = Vec::with_capacity(17 + id.len() + body.len());
        v.push(kind);
        v.extend_from_slice(&self.stored_ms.to_be_bytes());
        v.extend_from_slice(&self.deadline_ms.to_be_bytes());
        v.extend_from_slice(id);
        v.extend_from_slice(body);
        v
    }

    pub(crate) fn decode(b: &'a [u8]) -> Option<Self> {
        let (kind, b) = b.split_first()?;
        let (stored, b) = b.split_first_chunk::<8>()?;
        let (deadline, b) = b.split_first_chunk::<8>()?;
        let body = match *kind {
            INLINE => Body::Sealed(b),
            SHARED => {
                let (id, key) = b.split_first_chunk::<16>()?;
                Body::Shared(*id, key)
            }
            _ => return None,
        };
        Some(Self {
            stored_ms: u64::from_be_bytes(*stored),
            deadline_ms: u64::from_be_bytes(*deadline),
            body,
        })
    }
}

/// The value of an `I` key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sent {
    pub(crate) expires_ms: u64,
    pub(crate) recipients: [u8; 32],
    pub(crate) seqs: Vec<u64>,
}

impl Sent {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(40 + self.seqs.len() * 8);
        v.extend_from_slice(&self.expires_ms.to_be_bytes());
        v.extend_from_slice(&self.recipients);
        for s in &self.seqs {
            v.extend_from_slice(&s.to_be_bytes());
        }
        v
    }

    pub(crate) fn decode(b: &[u8]) -> Option<Self> {
        let (expires, b) = b.split_first_chunk::<8>()?;
        let (recipients, b) = b.split_first_chunk::<32>()?;
        let (seqs, rest) = b.as_chunks::<8>();
        rest.is_empty().then(|| Self {
            expires_ms: u64::from_be_bytes(*expires),
            recipients: *recipients,
            seqs: seqs.iter().map(|s| u64::from_be_bytes(*s)).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_survive() {
        for body in [Body::Sealed(b"sealed"), Body::Shared([7; 16], b"key")] {
            let e = Entry {
                stored_ms: 5,
                deadline_ms: NEVER,
                body,
            };
            assert_eq!(Entry::decode(&e.encode()), Some(e.clone()));
        }
        let s = Sent {
            expires_ms: 9,
            recipients: [3; 32],
            seqs: vec![1, u64::MAX],
        };
        assert_eq!(Sent::decode(&s.encode()), Some(s));
        let c = Counter {
            last: 8,
            last_shared: 3,
            key: [5; 8],
            key_since: 2,
        };
        assert_eq!(Counter::decode(&c.encode()), Some(c));
        assert_eq!(Entry::decode(&[SHARED; 20]), None);
        assert_eq!(Sent::decode(&[0; 41]), None);
    }

    #[test]
    fn a_range_holds_exactly_its_seqs() {
        let l = Layout::new(b"p");
        let key = |seq: u64| l.key(b'M', &[&[1; 16], &seq.to_be_bytes()]);
        let (from, to) = l.seqs(b'M', &[1; 16], 3, 5);
        let within: Vec<u64> = (0..9).filter(|s| key(*s) >= from && key(*s) < to).collect();
        assert_eq!(within, vec![4, 5]);
        let (_, to) = l.seqs(b'M', &[1; 16], 0, u64::MAX);
        assert!(key(u64::MAX) < to && to < l.key(b'M', &[&[2; 16]]));
        assert_eq!(Layout::seq_of(&key(8)), Some(8));
    }
}
