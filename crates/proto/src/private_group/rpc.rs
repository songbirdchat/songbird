//! Anonymous v1 requests use a single fixed path and never carry a device authorization.
use super::{KEYS_LEN, MAX_ASK, MAX_ENTRY, MAX_POST, VERSION};
pub const PATH: &str = "/v1/log";
pub const MAX_WIRE: usize = MAX_ENTRY + 1024;
pub const HEAD: u8 = 1;
pub const RECORD: u8 = 2;
pub const POST: u8 = 3;
pub const EDIT: u8 = 4;
pub const ADD: u8 = 5;
pub const MEMBERS: u8 = 6;
pub const WAKE: u8 = 7;
pub const CREATE: u8 = 8;
pub const VOID: u8 = 9;
pub const LINK: u8 = 10;
pub const JOIN: u8 = 11;
pub const REQUESTS: u8 = 12;
pub const DECLINE: u8 = 13;
pub const ADMIT: u8 = 14;
pub const REPAIR: u8 = 15;
pub const WELCOME: u8 = 16;
pub const CALL: u8 = 17;
/// A request to the admins, by someone who may not write in the group.
pub const ASK: u8 = 18;
pub const CALL_LEN: usize = 177;
/// A device's sealed push address, padded so that every address has this length.
pub const ADDRESS_LEN: usize = 573;
/// A new entry nobody needs to see at once (a receipt, a reaction, an edit): it wakes no phone.
pub const QUIET: u8 = 0;
/// A new entry worth a notice: phones that are away and registered an address are woken.
pub const NOTIFY: u8 = 1;
/// Where the flag stands in a `POST` or `EDIT` payload: after the epoch, revision and sequence.
const FLAG_AT: usize = 24;
pub const LISTEN: u8 = 0;
pub const SPEAK: u8 = 1;
pub const AUDIO: u8 = 2;
pub const VIDEO: u8 = 3;

/// An admin may authorize the posting role for this permission generation.
/// A membership addition preserves these keys. A policy edit replaces them.
#[must_use]
pub fn call_permit(group: &[u8; 16], post: &[u8; 32]) -> Vec<u8> {
    [
        b"songbird private call starters v1\0".as_slice(),
        group,
        post,
    ]
    .concat()
}

/// The mode and room cannot be changed after authorization.
#[must_use]
pub fn call_input(group: &[u8; 16], epoch: u64, rev: u64, mode: u8, room: &[u8; 16]) -> Vec<u8> {
    [
        b"songbird private call ticket v1\0".as_slice(),
        group,
        &epoch.to_be_bytes(),
        &rev.to_be_bytes(),
        &[mode],
        room,
    ]
    .concat()
}

pub const CREATE_PREFIX: &[u8] = b"songbird private create v1\0";

pub struct Frame<'a> {
    pub kind: u8,
    pub target: [u8; 16],
    pub payload: &'a [u8],
}
impl std::fmt::Debug for Frame<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Frame([redacted])")
    }
}
impl<'a> Frame<'a> {
    /// All byte lengths are checked before service dispatch. Target is a link
    /// handle for JOIN, a recipient for WELCOME and a group ID otherwise.
    #[must_use]
    pub fn parse(wire: &'a [u8]) -> Option<Self> {
        let ([VERSION, kind], rest) = wire.split_first_chunk::<2>()? else {
            return None;
        };
        let (target, payload) = rest.split_first_chunk::<16>()?;
        let n = payload.len();
        let valid = match *kind {
            CALL => n == CALL_LEN,
            HEAD => n == 16,
            RECORD => n == 32,
            POST | EDIT => {
                (90..=89 + MAX_POST).contains(&n)
                    && matches!(payload.get(FLAG_AT), Some(&(QUIET | NOTIFY)))
            }
            ASK => (89..=88 + MAX_ASK).contains(&n),
            ADD => (121 + KEYS_LEN..=120 + KEYS_LEN + MAX_ENTRY).contains(&n),
            MEMBERS => (185 + KEYS_LEN..=184 + KEYS_LEN + MAX_ENTRY).contains(&n),
            CREATE => n == 96 + KEYS_LEN,
            WAKE => n == 24 + ADDRESS_LEN,
            VOID => n == 96,
            LINK => n == 133,
            JOIN => (132..=16416).contains(&n),
            REQUESTS => n == 88,
            DECLINE => n == 120,
            ADMIT => (234 + KEYS_LEN..=297 + KEYS_LEN + MAX_ENTRY).contains(&n),
            REPAIR => (193 + KEYS_LEN..=192 + KEYS_LEN + MAX_ENTRY).contains(&n),
            WELCOME => (3..=super::MAX_SEALED + 90).contains(&n),
            _ => false,
        };
        (valid && *target != [0; 16]).then_some(Self {
            kind: *kind,
            target: *target,
            payload,
        })
    }

    /// Whether this is a new entry that wakes the phones that are away.
    #[must_use]
    pub fn notifies(&self) -> bool {
        matches!(self.kind, POST | EDIT) && self.payload.get(FLAG_AT) == Some(&NOTIFY)
    }

    /// Whether this changes the group's revision, which ends the addresses registered under it.
    #[must_use]
    pub const fn revises(&self) -> bool {
        matches!(self.kind, ADD | MEMBERS | ADMIT | VOID | REPAIR)
    }
}

#[must_use]
pub fn encode(kind: u8, target: [u8; 16], fields: &[&[u8]]) -> Vec<u8> {
    let mut out = vec![VERSION, kind];
    out.extend(target);
    for field in fields {
        out.extend_from_slice(field);
    }
    out
}
#[must_use]
pub fn record(g: [u8; 16], epoch: u64, seq: u64, key: &[u8; 16]) -> Vec<u8> {
    encode(RECORD, g, &[&epoch.to_be_bytes(), &seq.to_be_bytes(), key])
}
/// What a new entry follows, and whether it wakes the phones that are away.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub epoch: u64,
    pub rev: u64,
    pub seq: u64,
    pub notify: bool,
}

/// A `POST` or `EDIT` of the encrypted `body`. The flag is for the service alone: it is not
/// signed, stored or passed on.
#[must_use]
pub fn entry(kind: u8, g: [u8; 16], slot: Slot, sig: &[u8; 64], body: &[u8]) -> Vec<u8> {
    encode(
        kind,
        g,
        &[
            &slot.epoch.to_be_bytes(),
            &slot.rev.to_be_bytes(),
            &slot.seq.to_be_bytes(),
            &[if slot.notify { NOTIFY } else { QUIET }],
            sig,
            body,
        ],
    )
}

/// A request to the admins. It never wakes a phone, so it says nothing about that.
#[must_use]
pub fn ask(g: [u8; 16], slot: Slot, sig: &[u8; 64], body: &[u8]) -> Vec<u8> {
    let place = [slot.epoch, slot.rev, slot.seq].map(u64::to_be_bytes);
    encode(ASK, g, &[place.as_flattened(), sig, body])
}

/// Registers a sealed push address for the group's current revision.
#[must_use]
pub fn wake(g: [u8; 16], rev: u64, key: &[u8; 16], address: &[u8]) -> Vec<u8> {
    encode(WAKE, g, &[&rev.to_be_bytes(), key, address])
}

#[cfg(test)]
mod tests {
    use super::*;
    // Literal wire examples, independent of the client encoder. The signature
    // and ciphertext here are opaque framing fixtures, not a valid signed post.
    #[test]
    fn v1_request_bytes() {
        let target = std::array::from_fn(|i| u8::try_from(i).unwrap());
        let epoch = 0x0102_0304_0506_0708;
        let seq = 0x8182_8384_8586_8788;
        assert_eq!(
            hex::encode(record(target, epoch, seq, &[0xaa; 16])),
            concat!(
                "0102000102030405060708090a0b0c0d0e0f",
                "01020304050607088182838485868788",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            )
        );
        assert_eq!(
            hex::encode(entry(
                POST,
                target,
                Slot {
                    epoch,
                    rev: 9,
                    seq,
                    notify: true
                },
                &[0xbb; 64],
                &[0, 255]
            )),
            concat!(
                "0103000102030405060708090a0b0c0d0e0f",
                "01020304050607080000000000000009818283848586878801",
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb00ff"
            )
        );
    }

    #[test]
    fn v1_envelope_boundaries() {
        // Payload lengths, excluding the 18-byte header. The dispatcher
        // separately validates fields, authorizations and variable lengths.
        let bounds = [
            (HEAD, 16, 16),
            (RECORD, 32, 32),
            (POST, 90, 262_233),
            (EDIT, 90, 262_233),
            (ADD, 313, 4_194_616),
            (MEMBERS, 377, 4_194_680),
            (WAKE, 597, 597),
            (CREATE, 288, 288),
            (VOID, 96, 96),
            (LINK, 133, 133),
            (JOIN, 132, 16_416),
            (REQUESTS, 88, 88),
            (DECLINE, 120, 120),
            (ADMIT, 426, 4_194_793),
            (REPAIR, 385, 4_194_688),
            (WELCOME, 3, 65_618),
            (CALL, 177, 177),
            (ASK, 89, 24_664),
        ];
        let mut wire = vec![0; MAX_WIRE + 1];
        wire[0] = VERSION;
        for (index, (kind, min, max)) in bounds.into_iter().enumerate() {
            assert_eq!(usize::from(kind), index + 1);
            wire[1] = kind;
            wire[2] = 0;
            assert!(Frame::parse(&wire[..18 + min]).is_none());
            wire[2] = 1;
            for (size, valid) in [(min - 1, false), (min, true), (max, true), (max + 1, false)] {
                assert_eq!(
                    Frame::parse(&wire[..18 + size]).is_some(),
                    valid,
                    "kind={kind} size={size}"
                );
            }
        }
    }

    #[test]
    fn exact_read_and_signed_posts_only() {
        let wire = record([1; 16], 7, 8, &[2; 16]);
        assert_eq!(wire.len(), 50);
        for n in 0..wire.len() {
            assert!(Frame::parse(&wire[..n]).is_none());
        }
        let mut bad = wire.clone();
        bad.push(0);
        assert!(Frame::parse(&bad).is_none());
        bad = wire.clone();
        bad[0] = 2;
        assert!(Frame::parse(&bad).is_none());
        bad[0] = 3;
        assert!(Frame::parse(&bad).is_none());
        bad[0] = 1;
        bad[1] = 255;
        assert!(Frame::parse(&bad).is_none());
        assert_eq!(Frame::parse(&wire).unwrap().target, [1; 16]);
        assert!(Frame::parse(&vec![0; MAX_WIRE + 1]).is_none());
    }

    #[test]
    fn one_byte_says_whether_an_entry_wakes_anyone() {
        let slot = |notify| Slot {
            epoch: 7,
            rev: 0,
            seq: 8,
            notify,
        };
        for kind in [POST, EDIT] {
            for notify in [false, true] {
                let mut wire = entry(kind, [1; 16], slot(notify), &[3; 64], b"sample");
                let f = Frame::parse(&wire).unwrap();
                assert_eq!((f.kind, f.notifies(), f.revises()), (kind, notify, false));
                assert!(Frame::parse(&wire[..107]).is_none(), "an entry has a body");
                wire[18 + FLAG_AT] = 2;
                assert!(Frame::parse(&wire).is_none(), "no other flag exists");
            }
        }
        let request = ask([1; 16], slot(true), &[3; 64], b"sample");
        let f = Frame::parse(&request).unwrap();
        assert!(!f.notifies() && !f.revises(), "a request wakes nobody");
        let address = wake([1; 16], 8, &[2; 16], &[4; ADDRESS_LEN]);
        let f = Frame::parse(&address).unwrap();
        assert!(!f.notifies() && !f.revises());
        for n in [ADDRESS_LEN - 1, ADDRESS_LEN + 1] {
            let other = wake([1; 16], 8, &[2; 16], &vec![4; n]);
            assert!(Frame::parse(&other).is_none(), "one length for every phone");
        }
    }
}
