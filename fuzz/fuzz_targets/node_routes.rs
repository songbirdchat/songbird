//! What nodes ask each other about sessions (`songbird-router`'s direct router): requests and
//! replies never panic, are bounded, and whatever decodes re-encodes byte for byte.
#![no_main]
use bytes::Bytes;
use libfuzzer_sys::fuzz_target;
use songbird_router::direct::wire::{MAX_ITEMS, Reply, Request};

fuzz_target!(|data: &[u8]| {
    if let Some(r) = Request::decode(&Bytes::copy_from_slice(data)) {
        assert_eq!(r.encode(), data);
        match r {
            Request::LagSome(d) | Request::Close(d) => assert!(d.len() <= MAX_ITEMS),
            Request::Takeover { holdings, .. } => assert!(holdings.len() <= MAX_ITEMS),
            _ => {}
        }
    }
    if let Some(r) = Reply::decode(data) {
        assert_eq!(r.encode(), data);
    }
});
