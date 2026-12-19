//! Wire shapes from services/api/src/{requests,devices,kt,gifs}.rs.
//! Synthetic opaque bytes exercise serialization only. They are never used as credentials.
use crate::codec::{blob, optional_blob};
use prost::Message;
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Message, Serialize, Deserialize)]
pub struct Policy {
    #[prost(string, tag = "1")]
    pub from: String,
}

#[derive(Clone, PartialEq, Message, Serialize, Deserialize)]
pub struct Keys {
    #[prost(bytes = "vec", tag = "1")]
    #[serde(with = "blob")]
    pub vrf: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    #[serde(with = "blob")]
    pub log: Vec<u8>,
}

#[derive(Clone, PartialEq, Message, Serialize, Deserialize)]
pub struct Lookup {
    #[prost(bytes = "vec", tag = "1")]
    #[serde(with = "blob")]
    pub salt: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    #[serde(with = "blob")]
    pub head: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    #[serde(with = "blob")]
    pub proof: Vec<u8>,
}

#[derive(Clone, PartialEq, Message, Serialize, Deserialize)]
pub struct Audit {
    #[prost(bytes = "vec", tag = "1")]
    #[serde(with = "blob")]
    pub proof: Vec<u8>,
}

#[derive(Clone, PartialEq, Message, Serialize, Deserialize)]
pub struct Device {
    #[prost(bytes = "vec", tag = "1")]
    #[serde(with = "blob")]
    device: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    #[serde(with = "blob")]
    auth_key: Vec<u8>,
    #[prost(bytes = "vec", optional, tag = "3")]
    #[serde(with = "optional_blob")]
    identity_key: Option<Vec<u8>>,
    #[prost(bool, tag = "4")]
    primary: bool,
    #[prost(bool, tag = "5")]
    pending: bool,
    #[prost(bytes = "vec", optional, tag = "6")]
    #[serde(with = "optional_blob")]
    confirm: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message, Serialize, Deserialize)]
pub struct Devices {
    #[prost(message, repeated, tag = "1")]
    devices: Vec<Device>,
    #[prost(uint64, optional, tag = "2")]
    list_version: Option<u64>,
}

#[derive(Clone, PartialEq, Message, Serialize, Deserialize)]
pub struct Gif {
    #[prost(string, tag = "1")]
    id: String,
    #[prost(uint32, tag = "2")]
    width: u32,
    #[prost(uint32, tag = "3")]
    height: u32,
    #[prost(string, tag = "4")]
    gif: String,
    #[prost(string, optional, tag = "5")]
    still: Option<String>,
    #[prost(string, optional, tag = "6")]
    mp4: Option<String>,
}

#[derive(Clone, PartialEq, Message, Serialize, Deserialize)]
pub struct Gifs {
    #[prost(message, repeated, tag = "1")]
    gifs: Vec<Gif>,
    #[prost(uint32, optional, tag = "2")]
    next: Option<u32>,
}

fn data(seed: u32, n: usize) -> Vec<u8> {
    let mut x = seed;
    (0..n)
        .map(|_| {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            (x >> 24) as u8
        })
        .collect()
}

pub fn keys() -> Keys {
    Keys {
        vrf: data(1, 32),
        log: data(2, 32),
    }
}

pub fn lookup(n: usize) -> Lookup {
    Lookup {
        salt: data(3, 32),
        head: data(4, 113),
        proof: data(5, n),
    }
}

pub fn audit() -> Audit {
    Audit {
        proof: data(6, 65536),
    }
}

pub fn devices() -> Devices {
    Devices {
        devices: (0..4)
            .map(|i| Device {
                device: data(10 + i, 16),
                auth_key: data(20 + i, 32),
                identity_key: Some(data(30 + i, 33)),
                primary: i == 0,
                pending: false,
                confirm: None,
            })
            .collect(),
        list_version: Some(42),
    }
}

pub fn gifs() -> Gifs {
    // All formats retain the URLs verbatim, including hex tokens.
    let url = |i| format!("/v1/gifs/media/{}", hex::encode(data(i, 96)));
    Gifs {
        gifs: (0..24)
            .map(|i| Gif {
                id: format!("example-{i:04}"),
                width: 480,
                height: 320,
                gif: url(i),
                still: Some(url(i + 24)),
                mp4: (i % 3 != 0).then(|| url(i + 48)),
            })
            .collect(),
        next: Some(24),
    }
}
