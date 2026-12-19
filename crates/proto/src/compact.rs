//! Opt-in HTTP response representations. Requests and their authentication are unchanged.
use bytes::Bytes;
use prost::Message as _;

/// Operations the native client can negotiate. Only Devices is authenticated.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Read {
    /// The caller's devices.
    Devices,
    /// Directory lookup.
    Lookup,
    /// Consecutive epoch roots.
    Roots,
    /// Append-only proof.
    Audit,
}

impl Read {
    /// Fixed HTTP verb and path.
    #[must_use]
    pub const fn route(self) -> (&'static str, &'static str) {
        match self {
            Self::Devices => ("GET", "/v1/devices"),
            Self::Lookup => ("POST", "/v1/kt/lookup"),
            Self::Roots => ("POST", "/v1/kt/roots"),
            Self::Audit => ("POST", "/v1/kt/audit"),
        }
    }

    /// The successful binary representation for this path.
    #[must_use]
    pub const fn mime(self) -> &'static str {
        match self {
            Self::Devices | Self::Lookup => "application/protobuf",
            Self::Roots | Self::Audit => "application/octet-stream",
        }
    }

    /// Also accept legacy JSON without a second request.
    #[must_use]
    pub const fn accept(self) -> &'static str {
        match self {
            Self::Devices | Self::Lookup => "application/protobuf, application/json;q=0.9",
            Self::Roots | Self::Audit => "application/octet-stream, application/json;q=0.9",
        }
    }

    /// Body limits including the larger JSON fallback envelopes.
    #[must_use]
    pub const fn limit(self, binary: bool) -> usize {
        let n = match self {
            Self::Devices => 4096,
            Self::Lookup => MAX_LOOKUP + 1024,
            Self::Roots => 1001 * 32,
            Self::Audit => MAX_AUDIT,
        };
        if binary {
            n
        } else if matches!(self, Self::Roots) {
            70_000
        } else {
            n * 2 + 1024
        }
    }
}

/// Maximum inner proof bytes.
pub const MAX_LOOKUP: usize = 4 << 20;
/// Maximum inner append-only proof bytes.
pub const MAX_AUDIT: usize = 64 << 20;

/// A lookup carries the existing signed head and the unmodified AKD proof.
#[derive(Clone, PartialEq, prost::Message)]
#[prost(skip_debug)]
pub struct Lookup {
    /// Account salt.
    #[prost(bytes = "bytes", tag = "1")]
    pub salt: Bytes,
    /// Signed head.
    #[prost(bytes = "bytes", tag = "2")]
    pub head: Bytes,
    /// Encoded lookup proof.
    #[prost(bytes = "bytes", tag = "3")]
    pub proof: Bytes,
}

/// The device registry response, distinct from the account-signed device list.
#[derive(Clone, PartialEq, prost::Message)]
#[prost(skip_debug)]
pub struct Devices {
    /// Enabled devices.
    #[prost(message, repeated, tag = "1")]
    pub devices: Vec<Device>,
    /// Absent until the primary publishes the first list.
    #[prost(uint64, optional, tag = "2")]
    pub list_version: Option<u64>,
}

/// One device, including pending link state.
#[derive(Clone, PartialEq, prost::Message)]
#[prost(skip_debug)]
pub struct Device {
    /// Device ID.
    #[prost(bytes = "vec", tag = "1")]
    pub device: Vec<u8>,
    /// Device authentication key.
    #[prost(bytes = "vec", tag = "2")]
    pub auth_key: Vec<u8>,
    /// Absent before key upload.
    #[prost(bytes = "vec", optional, tag = "3")]
    pub identity_key: Option<Vec<u8>>,
    /// Account primary.
    #[prost(bool, tag = "4")]
    pub primary: bool,
    /// Awaiting publication.
    #[prost(bool, tag = "5")]
    pub pending: bool,
    /// Pending link confirmation.
    #[prost(bytes = "vec", optional, tag = "6")]
    pub confirm: Option<Vec<u8>>,
}

macro_rules! redacted {
    ($t:ty) => {
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($t)).finish_non_exhaustive()
            }
        }
    };
}
redacted!(Device);
redacted!(Devices);
redacted!(Lookup);

impl Lookup {
    /// Encode the outer message without interpreting the proof.
    #[must_use]
    pub fn encode_body(&self) -> Bytes {
        self.encode_to_vec().into()
    }

    /// Bound the envelope first. The client must still verify the signed head and proof.
    #[must_use]
    pub fn parse(b: Bytes) -> Option<Self> {
        if b.len() > Read::Lookup.limit(true) {
            return None;
        }
        let v = Self::decode(b).ok()?;
        (v.salt.len() == 32 && v.head.len() == 113 && (1..=MAX_LOOKUP).contains(&v.proof.len()))
            .then_some(v)
    }
}

impl Devices {
    /// Encode the registered devices for their owner.
    #[must_use]
    pub fn encode_body(&self) -> Bytes {
        self.encode_to_vec().into()
    }

    /// Check the wire size before decoding and bound each key before use.
    #[must_use]
    pub fn parse(b: Bytes) -> Option<Self> {
        if b.len() > Read::Devices.limit(true) {
            return None;
        }
        let v = Self::decode(b).ok()?;
        ((1..=crate::devices::MAX_LIST_DEVICES).contains(&v.devices.len())
            && v.devices.iter().all(|d| {
                d.device.len() == 16
                    && d.auth_key.len() == 32
                    && d.identity_key.as_ref().is_none_or(|k| k.len() == 33)
                    && d.confirm.as_ref().is_none_or(|k| k.len() == 32)
            }))
        .then_some(v)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test fixtures")]
    use super::*;
    #[test]
    fn rejects_bad_lengths_and_unknown_wire_data() {
        let mut lookup = Lookup {
            salt: Bytes::from(vec![7; 32]),
            head: Bytes::from(vec![8; 113]),
            proof: Bytes::from_static(&[9]),
        };
        let encoded = lookup.encode_body();
        assert_eq!(Lookup::parse(encoded), Some(lookup.clone()));
        lookup.head = Bytes::new();
        assert!(Lookup::parse(lookup.encode_body()).is_none());
        assert!(Lookup::parse(Bytes::from_static(&[10, 255])).is_none());
        assert!(Devices::parse(Bytes::from(vec![0; 4097])).is_none());
        assert!(Devices::parse(Bytes::from_static(&[10, 0])).is_none());
    }
    #[test]
    fn preserves_optional_link_fields() {
        let mut list = Devices {
            list_version: None,
            devices: vec![Device {
                device: vec![1; 16],
                auth_key: vec![2; 32],
                identity_key: None,
                primary: true,
                pending: false,
                confirm: None,
            }],
        };
        assert_eq!(Devices::parse(list.encode_body()), Some(list.clone()));
        let mut d = list.devices.first().unwrap().clone();
        d.primary = false;
        d.device = vec![3; 16];
        d.pending = true;
        d.identity_key = Some(vec![5; 33]);
        d.confirm = Some(vec![8; 32]);
        list.devices.push(d);
        list.list_version = Some(0);
        assert_eq!(Devices::parse(list.encode_body()), Some(list.clone()));
        assert!(!format!("{list:?}").contains("auth_key"));
        list.devices.last_mut().unwrap().confirm = Some(vec![0; 31]);
        assert!(Devices::parse(list.encode_body()).is_none());
    }
}
