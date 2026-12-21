//! Require canonical roles, log entries and link proofs. Exercise group loading.
#![no_main]
use libfuzzer_sys::fuzz_target;
use songbird_groups::links::LinkProof;
use songbird_groups::roles::Roles;
use songbird_groups::wire::LogEntry;
use songbird_groups::{Group, Record};

fuzz_target!(|data: &[u8]| {
    if let Ok(r) = Roles::decode(data) {
        assert_eq!(r.encode(), data);
    }
    if let Ok(e) = LogEntry::parse(data) {
        assert_eq!(LogEntry::encode(e.ciphertext, e.signature), data);
    }
    if let Ok(p) = LinkProof::parse(data) {
        assert_eq!(LinkProof::encode(p.handle, p.signature), data);
    }
    if let Ok(rec) = Record::decode(data) {
        let _ = Group::load(rec);
    }
});
