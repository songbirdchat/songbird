//! A batch of ephemeral events sent sealed (`PUT /v1/ephemeral/sealed`, PROTOCOL §10.5; Prompt 9,
//! M3, D-0104): presence and last seen to every allowed contact's devices in one request,
//! authorized by the recipients' access keys, carrying no sender.
//!
//! ```text
//! version u8 (1) | n u16 (1..=1024) | (device [16] | len u16 (1..=4096) | payload) * n
//! version u8 (2) | group [16] | epoch u64 | n u16 | (device [16] | len u16 | payload) * n
//! ```
//!
//! Version 2 (D-0332) is a group's batch (typing): authorized by the group access key of that
//! epoch (D-0331) instead of the recipients' access keys, and only for the group's devices.
//!
//! No device appears twice. The answer is always 204 (or a refusal of the whole batch), never
//! which devices were online.

use songbird_types::DeviceId;
use songbird_types::id::ID_LEN;

/// Format version.
pub const VERSION: u8 = 1;
/// The version of a group's batch (D-0332).
pub const VERSION_GROUP: u8 = 2;
/// Most devices one batch addresses.
pub const MAX_DEVICES: usize = 1024;
/// Largest payload per device (the ephemeral frame's limit, PROTOCOL §1.3).
pub const MAX_PAYLOAD: usize = 4096;
/// Largest batch body.
pub const MAX_BODY: usize = 512 * 1024;

/// Why bytes did not decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("malformed ephemeral batch")]
pub struct BatchError;

/// One batch: a payload per device.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedBatch {
    /// The group and its epoch, for a group's batch (version 2).
    pub group: Option<([u8; 16], u64)>,
    /// `(device, payload)`, each device once.
    pub events: Vec<(DeviceId, Vec<u8>)>,
}

impl std::fmt::Debug for SealedBatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SealedBatch")
            .field("group", &self.group.is_some())
            .field("events", &self.events.len())
            .finish()
    }
}

impl SealedBatch {
    /// The wire form.
    ///
    /// # Errors
    /// [`BatchError`] for an empty or oversized batch, a payload out of bounds, or a device twice.
    pub fn encode(&self) -> Result<Vec<u8>, BatchError> {
        self.check()?;
        let mut b = Vec::with_capacity(
            3 + self
                .events
                .iter()
                .map(|(_, p)| ID_LEN + 2 + p.len())
                .sum::<usize>(),
        );
        match self.group {
            None => b.push(VERSION),
            Some((group, epoch)) => {
                b.push(VERSION_GROUP);
                b.extend_from_slice(&group);
                b.extend_from_slice(&epoch.to_be_bytes());
            }
        }
        b.extend_from_slice(
            &u16::try_from(self.events.len())
                .map_err(|_| BatchError)?
                .to_be_bytes(),
        );
        for (d, p) in &self.events {
            b.extend_from_slice(d.as_bytes());
            b.extend_from_slice(
                &u16::try_from(p.len())
                    .map_err(|_| BatchError)?
                    .to_be_bytes(),
            );
            b.extend_from_slice(p);
        }
        if b.len() > MAX_BODY {
            return Err(BatchError);
        }
        Ok(b)
    }

    fn check(&self) -> Result<(), BatchError> {
        if self.events.is_empty()
            || self.events.len() > MAX_DEVICES
            || self
                .events
                .iter()
                .any(|(_, p)| p.is_empty() || p.len() > MAX_PAYLOAD)
        {
            return Err(BatchError);
        }
        let mut ds: Vec<&DeviceId> = self.events.iter().map(|(d, _)| d).collect();
        ds.sort_unstable_by_key(|d| *d.as_bytes());
        if ds.windows(2).any(|w| w.first() == w.get(1)) {
            return Err(BatchError);
        }
        Ok(())
    }

    /// Decodes the whole input; counts and lengths are checked against the bytes left before
    /// anything proportional to them is allocated.
    ///
    /// # Errors
    /// [`BatchError`].
    pub fn decode(input: &[u8]) -> Result<Self, BatchError> {
        if input.len() > MAX_BODY {
            return Err(BatchError);
        }
        let (&version, rest) = input.split_first().ok_or(BatchError)?;
        let (group, rest) = match version {
            VERSION => (None, rest),
            VERSION_GROUP => {
                let (group, rest) = rest.split_first_chunk::<16>().ok_or(BatchError)?;
                let (epoch, rest) = rest.split_first_chunk::<8>().ok_or(BatchError)?;
                (Some((*group, u64::from_be_bytes(*epoch))), rest)
            }
            _ => return Err(BatchError),
        };
        let (count, mut rest) = rest.split_first_chunk::<2>().ok_or(BatchError)?;
        let count = usize::from(u16::from_be_bytes(*count));
        if count == 0 || count > MAX_DEVICES || count * (ID_LEN + 3) > rest.len() {
            return Err(BatchError);
        }
        let mut events = Vec::with_capacity(count);
        for _ in 0..count {
            let (device, after) = rest.split_first_chunk::<ID_LEN>().ok_or(BatchError)?;
            let (len, after) = after.split_first_chunk::<2>().ok_or(BatchError)?;
            let len = usize::from(u16::from_be_bytes(*len));
            let (payload, after) = after.split_at_checked(len).ok_or(BatchError)?;
            events.push((DeviceId::from_bytes(*device), payload.to_vec()));
            rest = after;
        }
        if !rest.is_empty() {
            return Err(BatchError);
        }
        let b = Self { group, events };
        b.check()?;
        Ok(b)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;
    use proptest::prelude::*;

    fn d(b: u8) -> DeviceId {
        DeviceId::from_bytes([b; 16])
    }

    #[test]
    fn batches_round_trip_and_decode_strictly() {
        let b = SealedBatch {
            group: None,
            events: vec![(d(1), vec![1; 100]), (d(2), vec![2; 4096])],
        };
        let w = b.encode().unwrap();
        assert_eq!(SealedBatch::decode(&w), Ok(b.clone()));
        for cut in 0..w.len() {
            assert!(SealedBatch::decode(&w[..cut]).is_err());
        }
        let mut long = w;
        long.push(0);
        assert!(SealedBatch::decode(&long).is_err());
        let twice = SealedBatch {
            group: None,
            events: vec![(d(1), vec![1]), (d(1), vec![2])],
        };
        assert!(twice.encode().is_err());
        let empty_payload = SealedBatch {
            group: None,
            events: vec![(d(1), Vec::new())],
        };
        assert!(empty_payload.encode().is_err());
        assert!(
            SealedBatch {
                group: None,
                events: Vec::new()
            }
            .encode()
            .is_err()
        );
    }

    /// D-0332: a group's batch names the group and epoch, and decodes as strictly.
    #[test]
    fn group_batches_round_trip_and_decode_strictly() {
        let b = SealedBatch {
            group: Some(([7; 16], 42)),
            events: vec![(d(1), vec![1; 10]), (d(2), vec![2; 20])],
        };
        let w = b.encode().unwrap();
        assert_eq!(w.first(), Some(&VERSION_GROUP));
        assert_eq!(w.get(1..17), Some(&[7u8; 16][..]));
        assert_eq!(w.get(17..25), Some(&42u64.to_be_bytes()[..]));
        assert_eq!(SealedBatch::decode(&w), Ok(b));
        for cut in 0..w.len() {
            assert!(SealedBatch::decode(&w[..cut]).is_err());
        }
        let mut other = w;
        if let Some(v) = other.first_mut() {
            *v = 3;
        }
        assert!(SealedBatch::decode(&other).is_err(), "an unknown version");
    }

    proptest! {
        #[test]
        fn the_decoder_never_panics(b in proptest::collection::vec(any::<u8>(), 0..4096)) {
            let _ = SealedBatch::decode(&b);
        }
    }
}
