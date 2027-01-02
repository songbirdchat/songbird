//! A report (`docs/PROTOCOL.md` §5.14): what a recipient sends to show the server that someone
//! wrote to it, and, only if they choose to, what they wrote.
//!
//! ```text
//! POST /v1/reports:
//! version u8 (2) | kind u8 | key_id [8] | commitment [32] | stamped_at_ms u64 | tag [32]
//!   | sender [16]
//! kind 0: nothing more
//! kind 1: | reason u8 | franking_key [32] | content_len u32 | content [content_len]
//! ```
//!
//! The stamp fields are the ones the reporter's app kept from the franked envelope
//! ([`crate::envelope::Stamp`]); `sender` is the account the app decrypted the message from. The
//! server's own stamp binds the time, the sender and the reporter, so kind 0 proves the message
//! without its content. Kind 1 adds the encoded `Content` exactly as received (1 to 61,440 bytes)
//! and the key from its plaintext, which open the stamp's commitment: the words a moderator reads.

use bytes::{BufMut as _, BytesMut};

use crate::envelope::{STAMP_LEN, Stamp};

/// The format version.
pub const VERSION: u8 = 2;
/// Largest reported content (the content limit of `songbird_content`).
pub const MAX_CONTENT: usize = 61_440;
/// A report that shows no message.
pub const PROOF_LEN: usize = 1 + 1 + STAMP_LEN + 16;
/// Bytes before the content of a report that shows one.
pub const HEADER_LEN: usize = PROOF_LEN + 1 + 32 + 4;
/// Largest report.
pub const MAX_LEN: usize = HEADER_LEN + MAX_CONTENT;

const PROOF: u8 = 0;
const SHOWN: u8 = 1;

/// Why the message is reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Unwanted bulk or commercial messages.
    Spam,
    /// Harassment or threats.
    Harassment,
    /// Content that may be illegal.
    Illegal,
    /// Pretending to be someone else.
    Impersonation,
    /// Anything else.
    Other,
}

impl Reason {
    /// Wire value.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Spam => 1,
            Self::Harassment => 2,
            Self::Illegal => 3,
            Self::Impersonation => 4,
            Self::Other => 5,
        }
    }

    /// From a wire value; unknown values are refused (a report is acted on by people).
    #[must_use]
    pub const fn from_code(c: u8) -> Option<Self> {
        match c {
            1 => Some(Self::Spam),
            2 => Some(Self::Harassment),
            3 => Some(Self::Illegal),
            4 => Some(Self::Impersonation),
            5 => Some(Self::Other),
            _ => None,
        }
    }

    /// A name for moderators.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Spam => "spam",
            Self::Harassment => "harassment",
            Self::Illegal => "illegal",
            Self::Impersonation => "impersonation",
            Self::Other => "other",
        }
    }
}

/// The message itself, shown because the reporter chose to.
#[derive(Clone, PartialEq, Eq)]
pub struct Shown {
    /// Why it is reported, for the moderator who reads it.
    pub reason: Reason,
    /// The franking key from the message's plaintext.
    pub franking_key: [u8; 32],
    /// The encoded content, exactly as received.
    pub content: Vec<u8>,
}

impl std::fmt::Debug for Shown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shown")
            .field("reason", &self.reason)
            .field("content_len", &self.content.len())
            .finish_non_exhaustive()
    }
}

/// A decoded report. `Debug` shows only the reason and sizes.
#[derive(Clone, PartialEq, Eq)]
pub struct Report {
    /// The stamp from the franked envelope.
    pub stamp: Stamp,
    /// The account the message came from, as the reporter's app saw it.
    pub sender: [u8; 16],
    /// The message, if the reporter chose to show it.
    pub shown: Option<Shown>,
}

impl std::fmt::Debug for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Report")
            .field("shown", &self.shown)
            .finish_non_exhaustive()
    }
}

/// Why bytes are not a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReportError {
    /// Too long, too short, trailing bytes, or an empty or oversized content.
    #[error("report malformed")]
    Malformed,
    /// Another version.
    #[error("unknown report version")]
    Version,
    /// An unknown reason.
    #[error("unknown report reason")]
    Reason,
}

fn split<const N: usize>(b: &mut &[u8]) -> Result<[u8; N], ReportError> {
    let (head, rest) = b.split_first_chunk().ok_or(ReportError::Malformed)?;
    *b = rest;
    Ok(*head)
}

impl Report {
    /// Encodes the report.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let shown = self.shown.as_ref();
        let mut b =
            BytesMut::with_capacity(shown.map_or(PROOF_LEN, |m| HEADER_LEN + m.content.len()));
        b.put_u8(VERSION);
        b.put_u8(if shown.is_some() { SHOWN } else { PROOF });
        b.put_slice(&self.stamp.to_bytes());
        b.put_slice(&self.sender);
        if let Some(m) = shown {
            b.put_u8(m.reason.code());
            b.put_slice(&m.franking_key);
            b.put_u32(u32::try_from(m.content.len()).unwrap_or(u32::MAX));
            b.put_slice(&m.content);
        }
        b.to_vec()
    }

    /// Decodes a report: the length is checked before anything is copied, and trailing bytes are
    /// refused.
    ///
    /// # Errors
    /// [`ReportError`].
    pub fn decode(b: &[u8]) -> Result<Self, ReportError> {
        if b.len() < PROOF_LEN || b.len() > MAX_LEN {
            return Err(ReportError::Malformed);
        }
        let mut r = b;
        if split(&mut r)? != [VERSION] {
            return Err(ReportError::Version);
        }
        let [kind] = split(&mut r)?;
        let stamp = Stamp::from_bytes(&split(&mut r)?);
        let sender = split(&mut r)?;
        let shown = match kind {
            PROOF if r.is_empty() => None,
            SHOWN => {
                let [reason] = split(&mut r)?;
                let reason = Reason::from_code(reason).ok_or(ReportError::Reason)?;
                let franking_key = split(&mut r)?;
                let len = u32::from_be_bytes(split(&mut r)?);
                if r.is_empty() || usize::try_from(len).ok() != Some(r.len()) {
                    return Err(ReportError::Malformed);
                }
                Some(Shown {
                    reason,
                    franking_key,
                    content: r.to_vec(),
                })
            }
            _ => return Err(ReportError::Malformed),
        };
        Ok(Self {
            stamp,
            sender,
            shown,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]
mod tests {
    use super::*;

    fn proof() -> Report {
        Report {
            stamp: Stamp {
                key_id: [1; 8],
                commitment: [2; 32],
                stamped_at_ms: 1_800_000_000_000,
                tag: [3; 32],
            },
            sender: [4; 16],
            shown: None,
        }
    }

    fn shown() -> Report {
        Report {
            shown: Some(Shown {
                reason: Reason::Harassment,
                franking_key: [5; 32],
                content: b"content".to_vec(),
            }),
            ..proof()
        }
    }

    #[test]
    fn reports_round_trip_and_decode_strictly() {
        for (r, len) in [(proof(), PROOF_LEN), (shown(), HEADER_LEN + 7)] {
            let b = r.encode();
            assert_eq!(b.len(), len);
            assert_eq!(Report::decode(&b).unwrap(), r);
            for cut in 0..b.len() {
                assert!(Report::decode(&b[..cut]).is_err(), "cut {cut}");
            }
            let mut long = b.clone();
            long.push(0);
            assert_eq!(Report::decode(&long), Err(ReportError::Malformed));
            for version in [0, 1, 3] {
                let mut v = b.clone();
                v[0] = version;
                assert_eq!(Report::decode(&v), Err(ReportError::Version));
            }
            // Neither kind passes for the other, nor does one this version doesn't know.
            for kind in (0..=u8::MAX).filter(|k| *k != b[1]) {
                let mut v = b.clone();
                v[1] = kind;
                assert_eq!(Report::decode(&v), Err(ReportError::Malformed), "{kind}");
            }
        }
        let mut v = shown().encode();
        v[PROOF_LEN] = 9;
        assert_eq!(Report::decode(&v), Err(ReportError::Reason));
        for size in [0, MAX_CONTENT + 1] {
            let mut bad = shown();
            bad.shown.as_mut().unwrap().content = vec![0; size];
            assert_eq!(Report::decode(&bad.encode()), Err(ReportError::Malformed));
        }
        assert!(!format!("{:?}", shown()).contains("content\""));
    }

    #[test]
    fn a_proof_holds_the_stamp_and_the_sender_only() {
        let b = proof().encode();
        let mut want = vec![2, 0];
        want.extend([1; 8]);
        want.extend([2; 32]);
        want.extend(1_800_000_000_000u64.to_be_bytes());
        want.extend([3; 32]);
        want.extend([4; 16]);
        assert_eq!(b, want);
    }
}
