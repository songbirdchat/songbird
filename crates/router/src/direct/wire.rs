//! What nodes ask each other about sessions, over node links (mutual TLS, `songbird-link`).
//!
//! ```text
//! Live      = 1 | device 16 | seq u64 | envelope
//! Ephemeral = 2 | device 16 | payload
//! Find      = 3 | device 16
//! LagSome   = 4 | n × device 16
//! LagAll    = 5
//! Takeover  = 6 | origin u64 | n × (device 16 | opened_ms u64)
//! Close     = 7 | n × device 16
//! Ping      = 8
//! Distribute = 9 | (device 16 | len u16 | tagged payload)* (sender to one node)
//! Deliver    = 10 | same (node to owner, never forwarded)
//! Directory  = 11 (capability probe)
//! ```
//!
//! A reply starts with one byte ([`Reply`]). `Count` appends one u16.
//! `Taken` appends `kept u16`, that many
//! `(device 16 | opened_ms u64)`, and `n × device 16` for the sessions closed.
//! Other lists carry no count: their length must be a whole number of items, at most [`MAX_ITEMS`].

use bytes::{BufMut as _, Bytes, BytesMut};
use songbird_types::DeviceId;

use crate::Live;

/// Most devices one request may name.
pub const MAX_ITEMS: usize = 4_096;

const LIVE: u8 = 1;
const EPHEMERAL: u8 = 2;
const FIND: u8 = 3;
const LAG_SOME: u8 = 4;
const LAG_ALL: u8 = 5;
const TAKEOVER: u8 = 6;
const CLOSE: u8 = 7;
const PING: u8 = 8;

const DISTRIBUTE: u8 = 9;
const DELIVER: u8 = 10;
const DIRECTORY: u8 = 11;
pub(super) fn is_distribution(raw: &Bytes) -> bool {
    raw.first() == Some(&DISTRIBUTE)
}
const COUNT: u8 = 6;
/// Sealed batch limits, allowing the additional class byte per recipient.
pub(super) const BATCH_LIMIT: usize = 1024;
const BATCH_BYTES: usize = 512 * 1024 + BATCH_LIMIT;
const TAGGED_LIMIT: usize = 4097;

const ABSENT: u8 = 0;
const QUEUED: u8 = 1;
const LAGGED: u8 = 2;
const DONE: u8 = 3;
const TAKEN: u8 = 4;
const REFUSED: u8 = 5;

const DEVICE: usize = 16;
const HOLDING: usize = DEVICE + 8;

/// A device and when its connection was opened, by the clock of the node that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Holding {
    /// The device.
    pub device: DeviceId,
    /// Milliseconds since the Unix epoch.
    pub opened_ms: u64,
}

/// A request to another node.
#[derive(Debug, Clone)]
pub enum Request {
    /// Announce a stored envelope to the device's session.
    Live(DeviceId, Live),
    /// Hand an ephemeral event to the device's session.
    Ephemeral(DeviceId, Bytes),
    /// Whether the device has a session there.
    Find(DeviceId),
    /// These devices may have missed announcements: their sessions drain their mailboxes.
    LagSome(Vec<DeviceId>),
    /// Any device may have missed one.
    LagAll,
    /// The asking node (`origin`, its `node_id`) holds these devices now.
    Takeover {
        /// Who asks.
        origin: u64,
        /// What it holds.
        holdings: Vec<Holding>,
    },
    /// Close these devices' sessions (the devices were deleted).
    Close(Vec<DeviceId>),
    /// Only sender-only nodes may request distribution.
    Distribute(Vec<(DeviceId, Bytes)>),
    /// Delivery to the local table only. Never recursive.
    Deliver(Vec<(DeviceId, Bytes)>),
    /// Is this node using the ownership directory?
    Directory,
    /// Is anyone there?
    Ping,
}

/// The answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// No session for the device there.
    Absent,
    /// Its session has it (or, for `Find`, it has a session).
    Queued,
    /// Its session's inbox is full.
    Lagged,
    /// Done.
    Done,
    /// Number successfully queued in this batch.
    Count(u16),
    /// The answer to a takeover.
    Taken {
        /// These connections there are newer, and stay.
        kept: Vec<Holding>,
        /// These devices had an older session there, closed now. It may have been handed
        /// announcements the new session never saw.
        closed: Vec<DeviceId>,
    },
    /// Malformed, or not for this peer to ask.
    Refused,
}

fn devices(b: &[u8]) -> Option<Vec<DeviceId>> {
    let (items, rest) = b.as_chunks::<DEVICE>();
    (rest.is_empty() && items.len() <= MAX_ITEMS)
        .then(|| items.iter().map(|d| DeviceId::from_bytes(*d)).collect())
}

fn holdings(b: &[u8]) -> Option<Vec<Holding>> {
    let (items, rest) = b.as_chunks::<HOLDING>();
    if !rest.is_empty() || items.len() > MAX_ITEMS {
        return None;
    }
    items
        .iter()
        .map(|item| {
            let (device, opened) = item.split_first_chunk::<DEVICE>()?;
            Some(Holding {
                device: DeviceId::from_bytes(*device),
                opened_ms: u64::from_be_bytes(opened.try_into().ok()?),
            })
        })
        .collect()
}

fn put_holdings(b: &mut BytesMut, holdings: &[Holding]) {
    for h in holdings {
        b.put_slice(h.device.as_bytes());
        b.put_u64(h.opened_ms);
    }
}

impl Request {
    /// Encodes the request.
    #[must_use]
    pub fn encode(&self) -> Bytes {
        let size = match self {
            Self::Live(_, l) => DEVICE + 8 + l.envelope.len(),
            Self::Ephemeral(_, p) => DEVICE + p.len(),
            Self::Find(_) => DEVICE,
            Self::LagSome(d) | Self::Close(d) => d.len() * DEVICE,
            Self::Takeover { holdings, .. } => 8 + holdings.len() * HOLDING,
            Self::LagAll | Self::Ping | Self::Directory => 0,
            Self::Distribute(e) | Self::Deliver(e) => {
                e.iter().map(|(_, b)| DEVICE + 2 + b.len()).sum()
            }
        };
        if let Self::Distribute(e) | Self::Deliver(e) = self
            && (e.is_empty() || e.len() > BATCH_LIMIT || size > BATCH_BYTES)
        {
            return Bytes::new();
        }
        let mut b = BytesMut::with_capacity(1 + size);
        match self {
            Self::Live(d, l) => {
                b.put_u8(LIVE);
                b.put_slice(d.as_bytes());
                b.put_u64(l.seq);
                b.put_slice(&l.envelope);
            }
            Self::Ephemeral(d, p) => {
                b.put_u8(EPHEMERAL);
                b.put_slice(d.as_bytes());
                b.put_slice(p);
            }
            Self::Find(d) => {
                b.put_u8(FIND);
                b.put_slice(d.as_bytes());
            }
            Self::LagSome(ds) | Self::Close(ds) => {
                b.put_u8(if matches!(self, Self::Close(_)) {
                    CLOSE
                } else {
                    LAG_SOME
                });
                for d in ds {
                    b.put_slice(d.as_bytes());
                }
            }
            Self::LagAll => b.put_u8(LAG_ALL),
            Self::Takeover { origin, holdings } => {
                b.put_u8(TAKEOVER);
                b.put_u64(*origin);
                put_holdings(&mut b, holdings);
            }
            Self::Directory => b.put_u8(DIRECTORY),
            Self::Distribute(e) | Self::Deliver(e) => {
                b.put_u8(if matches!(self, Self::Deliver(_)) {
                    DELIVER
                } else {
                    DISTRIBUTE
                });
                for (d, p) in e {
                    if p.is_empty() || p.len() > TAGGED_LIMIT {
                        return Bytes::new();
                    }
                    b.put_slice(d.as_bytes());
                    b.put_u16(u16::try_from(p.len()).unwrap_or_default());
                    b.put_slice(p);
                }
            }
            Self::Ping => b.put_u8(PING),
        }
        b.freeze()
    }

    /// Decodes a request; `None` for anything malformed. An envelope or payload shares `b`.
    #[must_use]
    pub fn decode(b: &Bytes) -> Option<Self> {
        let (&op, rest) = b.split_first()?;
        let one = || {
            rest.split_first_chunk::<DEVICE>()
                .map(|(d, rest)| (DeviceId::from_bytes(*d), rest))
        };
        match op {
            LIVE => {
                let (device, rest) = one()?;
                let (seq, envelope) = rest.split_first_chunk::<8>()?;
                let live = Live {
                    seq: u64::from_be_bytes(*seq),
                    envelope: b.slice_ref(envelope),
                };
                Some(Self::Live(device, live))
            }
            EPHEMERAL => {
                let (device, payload) = one()?;
                Some(Self::Ephemeral(device, b.slice_ref(payload)))
            }
            FIND => {
                let (device, rest) = one()?;
                rest.is_empty().then_some(Self::Find(device))
            }
            LAG_SOME => devices(rest).map(Self::LagSome),
            LAG_ALL => rest.is_empty().then_some(Self::LagAll),
            TAKEOVER => {
                let (origin, rest) = rest.split_first_chunk::<8>()?;
                Some(Self::Takeover {
                    origin: u64::from_be_bytes(*origin),
                    holdings: holdings(rest)?,
                })
            }
            CLOSE => devices(rest).map(Self::Close),
            DIRECTORY => rest.is_empty().then_some(Self::Directory),
            DISTRIBUTE | DELIVER if !rest.is_empty() && rest.len() <= BATCH_BYTES => {
                let mut events = Vec::new();
                let mut tail = rest;
                while !tail.is_empty() {
                    let (d, r) = tail.split_first_chunk::<DEVICE>()?;
                    let (len, r) = r.split_first_chunk::<2>()?;
                    let len = usize::from(u16::from_be_bytes(*len));
                    if len == 0 || len > TAGGED_LIMIT || events.len() >= BATCH_LIMIT {
                        return None;
                    }
                    let (p, r) = r.split_at_checked(len)?;
                    events.push((DeviceId::from_bytes(*d), b.slice_ref(p)));
                    tail = r;
                }
                Some(if op == DISTRIBUTE {
                    Self::Distribute(events)
                } else {
                    Self::Deliver(events)
                })
            }
            PING => rest.is_empty().then_some(Self::Ping),
            _ => None,
        }
    }
}

impl Reply {
    /// Encodes the reply.
    #[must_use]
    pub fn encode(&self) -> Bytes {
        match self {
            Self::Absent => Bytes::from_static(&[ABSENT]),
            Self::Queued => Bytes::from_static(&[QUEUED]),
            Self::Lagged => Bytes::from_static(&[LAGGED]),
            Self::Done => Bytes::from_static(&[DONE]),
            Self::Count(n) => {
                let [a, b] = n.to_be_bytes();
                Bytes::copy_from_slice(&[COUNT, a, b])
            }
            Self::Refused => Bytes::from_static(&[REFUSED]),
            Self::Taken { kept, closed } => {
                // Both lists answer one request, so together they hold at most `MAX_ITEMS`.
                let count = u16::try_from(kept.len()).unwrap_or(u16::MAX);
                let size = 3 + kept.len() * HOLDING + closed.len() * DEVICE;
                let mut b = BytesMut::with_capacity(size);
                b.put_u8(TAKEN);
                b.put_u16(count);
                put_holdings(&mut b, kept);
                for d in closed {
                    b.put_slice(d.as_bytes());
                }
                b.freeze()
            }
        }
    }

    /// Decodes a reply; `None` for anything malformed.
    #[must_use]
    pub fn decode(b: &[u8]) -> Option<Self> {
        match b.split_first()? {
            (&COUNT, [a, b]) => Some(Self::Count(u16::from_be_bytes([*a, *b]))),
            (&ABSENT, []) => Some(Self::Absent),
            (&QUEUED, []) => Some(Self::Queued),
            (&LAGGED, []) => Some(Self::Lagged),
            (&DONE, []) => Some(Self::Done),
            (&REFUSED, []) => Some(Self::Refused),
            (&TAKEN, rest) => {
                let (count, rest) = rest.split_first_chunk::<2>()?;
                let kept = usize::from(u16::from_be_bytes(*count)) * HOLDING;
                let (kept, closed) = rest.split_at_checked(kept)?;
                Some(Self::Taken {
                    kept: holdings(kept)?,
                    closed: devices(closed)?,
                })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(b: u8) -> DeviceId {
        DeviceId::from_bytes([b; 16])
    }

    fn held(b: u8) -> Holding {
        Holding {
            device: d(b),
            opened_ms: u64::from(b) << 40,
        }
    }

    #[test]
    fn requests_survive_the_wire() {
        let live = Live {
            seq: 7,
            envelope: Bytes::from_static(b"sealed"),
        };
        let all = [
            Request::Live(d(1), live),
            Request::Ephemeral(d(2), Bytes::from_static(b"typing")),
            Request::Find(d(3)),
            Request::LagSome(vec![d(4), d(5)]),
            Request::LagAll,
            Request::Takeover {
                origin: 99,
                holdings: vec![held(6), held(7)],
            },
            Request::Close(vec![d(8)]),
            Request::Ping,
            Request::Directory,
            Request::Distribute(vec![
                (d(9), Bytes::from_static(b"presence")),
                (d(10), Bytes::from_static(b"typing")),
            ]),
            Request::Deliver(vec![(d(11), Bytes::from_static(b"presence"))]),
        ];
        for r in all {
            let bytes = r.encode();
            let back = Request::decode(&bytes).unwrap();
            assert_eq!(format!("{back:?}"), format!("{r:?}"));
            assert_eq!(back.encode(), bytes);
        }
    }

    #[test]
    fn replies_survive_the_wire() {
        let all = [
            Reply::Absent,
            Reply::Count(1024),
            Reply::Queued,
            Reply::Lagged,
            Reply::Done,
            Reply::Refused,
            Reply::Taken {
                kept: vec![held(1), held(2)],
                closed: vec![d(3)],
            },
            Reply::Taken {
                kept: Vec::new(),
                closed: Vec::new(),
            },
        ];
        for r in all {
            assert_eq!(Reply::decode(&r.encode()), Some(r));
        }
    }

    #[test]
    fn malformed_and_oversized_requests_are_refused() {
        let valid = Request::Distribute(vec![(d(1), Bytes::from_static(b"test"))]).encode();
        for n in 0..valid.len() {
            assert!(Request::decode(&valid.slice(..n)).is_none());
        }
        assert!(
            Request::Deliver(vec![(d(1), Bytes::from_static(b"x")); BATCH_LIMIT + 1])
                .encode()
                .is_empty()
        );
        assert!(
            Request::Distribute(vec![(d(1), Bytes::from(vec![0; TAGGED_LIMIT + 1]))])
                .encode()
                .is_empty()
        );
        let bad: [&[u8]; 8] = [
            b"",
            &[0],
            &[LIVE; 24],
            &[FIND; 18],
            &[LAG_SOME; 18],
            &[LAG_ALL, 0],
            &[TAKEOVER; 8],
            &[PING, 1],
        ];
        for b in bad {
            assert!(
                Request::decode(&Bytes::copy_from_slice(b)).is_none(),
                "{b:?}"
            );
        }
        let most = Request::LagSome(vec![d(1); MAX_ITEMS]).encode();
        assert!(Request::decode(&most).is_some());
        let over = Request::LagSome(vec![d(1); MAX_ITEMS + 1]).encode();
        assert!(Request::decode(&over).is_none());
        assert_eq!(Reply::decode(&[]), None);
        assert_eq!(Reply::decode(&[TAKEN, 1]), None);
        assert_eq!(Reply::decode(&[TAKEN, 0, 1]), None);
        assert_eq!(Reply::decode(&[TAKEN, 0, 0, 9]), None);
        assert_eq!(Reply::decode(&[QUEUED, 1]), None);
    }
}
