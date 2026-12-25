//! Sessions with remote devices: this device's identity and prekeys, one ratchet session
//! per remote device, and whole envelopes in and out.
//!
//! - **Prekeys** are generated here and uploaded in the server's format (PROTOCOL §4.4); one-time
//!   keys leave this store when a message uses them, the signed and last-resort keys are kept
//!   with their predecessor so messages begun against a rotated key still open.
//! - **Sessions**: libsignal manages the active and archived states for each remote
//!   device, including simultaneous starts and retransmitted initiations.
//! - **Who sent**: [`Sessions::open`] returns the sealed layer's claim; the caller resolves the
//!   claimed device's identity key from the sender's signed device list and passes it to
//!   [`Sessions::decrypt`], which refuses a prekey message from any other identity and a session
//!   message that does not authenticate under the session's keys.

mod signal;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use zeroize::Zeroizing;

use crate::crypto::envelope::{self, Inner, Kind};
use crate::crypto::pqxdh::Bundle;
use crate::crypto::{KemPair, Reader, X25519Pair, serialize_x25519};
use crate::{Error, Result};

/// One-time keys of each kind the server holds at most (PROTOCOL §4.4).
pub const MAX_ONE_TIME: usize = 200;
/// One-time keys per upload at most.
pub const MAX_PER_UPLOAD: usize = 100;

/// This device.
#[derive(Debug, Clone)]
pub struct Local {
    /// The account.
    pub account: [u8; 16],
    /// This device.
    pub device: [u8; 16],
    /// The device identity key (PQXDH's `IK`).
    pub identity: X25519Pair,
}

/// This device's prekeys.
#[derive(Debug, Default, Clone)]
pub struct Prekeys {
    next_id: u32,
    signed: Vec<(u32, X25519Pair)>,
    kem: Vec<(u32, KemPair)>,
    one_time: BTreeMap<u32, X25519Pair>,
    one_time_kem: BTreeMap<u32, KemPair>,
    uploaded_identity: bool,
    // Last-resort keys survive a successful initiation. Keep libsignal's
    // (KEM id, signed key id, base key) replay markers for their lifetime.
    seen: BTreeSet<(u32, u32, [u8; 32])>,
}

impl Prekeys {
    fn id(&mut self) -> u32 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.next_id
    }

    /// A new upload (PROTOCOL §4.4): the identity on the first one, a new signed and last-resort
    /// KEM prekey when `rotate` (always on the first), and `ec`/`kem` one-time keys (each at most
    /// [`MAX_PER_UPLOAD`]). The new private keys are kept; call it again after a failed upload.
    pub fn upload(
        &mut self,
        local: &Local,
        rotate: bool,
        ec: usize,
        kem: usize,
    ) -> Result<Vec<u8>> {
        let first = !self.uploaded_identity;
        let rotate = rotate || first || self.signed.is_empty();
        let ec = ec
            .min(MAX_PER_UPLOAD)
            .min(MAX_ONE_TIME.saturating_sub(self.one_time.len()));
        let kem = kem
            .min(MAX_PER_UPLOAD)
            .min(MAX_ONE_TIME.saturating_sub(self.one_time_kem.len()));
        let mut flags = 0u8;
        let mut o = vec![1, 0];
        if first {
            flags |= 1;
            o.extend_from_slice(&serialize_x25519(&local.identity.public()));
        }
        if rotate {
            flags |= 2 | 4;
            let id = self.id();
            let k = X25519Pair::generate()?;
            let ser = serialize_x25519(&k.public());
            o.extend_from_slice(&id.to_be_bytes());
            o.extend_from_slice(&ser);
            o.extend_from_slice(&local.identity.sign(&ser)?);
            self.signed.insert(0, (id, k));
            self.signed.truncate(2);
            let id = self.id();
            let k = KemPair::generate()?;
            let ser = kem_serialized(&k);
            o.extend_from_slice(&id.to_be_bytes());
            o.extend_from_slice(&ser);
            o.extend_from_slice(&local.identity.sign(&ser)?);
            self.kem.insert(0, (id, k));
            self.kem.truncate(2);
            self.seen.retain(|(kem, signed, _)| {
                self.kem.iter().any(|(i, _)| i == kem)
                    && self.signed.iter().any(|(i, _)| i == signed)
            });
        }
        if let Some(f) = o.get_mut(1) {
            *f = flags;
        }
        o.extend_from_slice(
            &u16::try_from(ec)
                .map_err(|_| Error::Malformed)?
                .to_be_bytes(),
        );
        for _ in 0..ec {
            let id = self.id();
            let k = X25519Pair::generate()?;
            o.extend_from_slice(&id.to_be_bytes());
            o.extend_from_slice(&serialize_x25519(&k.public()));
            self.one_time.insert(id, k);
        }
        o.extend_from_slice(
            &u16::try_from(kem)
                .map_err(|_| Error::Malformed)?
                .to_be_bytes(),
        );
        for _ in 0..kem {
            let id = self.id();
            let k = KemPair::generate()?;
            let ser = kem_serialized(&k);
            o.extend_from_slice(&id.to_be_bytes());
            o.extend_from_slice(&ser);
            o.extend_from_slice(&local.identity.sign(&ser)?);
            self.one_time_kem.insert(id, k);
        }
        Ok(o)
    }

    /// The server stored the last upload (the identity is set once).
    pub fn uploaded(&mut self) {
        self.uploaded_identity = true;
    }

    /// One-time keys of each kind held.
    #[must_use]
    pub fn counts(&self) -> (usize, usize) {
        (self.one_time.len(), self.one_time_kem.len())
    }

    fn signed(&self, id: u32) -> Option<&X25519Pair> {
        self.signed.iter().find(|(i, _)| *i == id).map(|(_, k)| k)
    }

    fn kem(&self, id: u32) -> Option<&KemPair> {
        self.kem
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, k)| k)
            .or_else(|| self.one_time_kem.get(&id))
    }

    /// Serialized for the encrypted store.
    pub fn encode(&self) -> Result<Zeroizing<Vec<u8>>> {
        let mut o = Zeroizing::new(vec![2]);
        o.extend_from_slice(&self.next_id.to_be_bytes());
        o.push(u8::from(self.uploaded_identity));
        let put_ec =
            |o: &mut Vec<u8>, list: &mut dyn Iterator<Item = (&u32, &X25519Pair)>, n: usize| {
                o.extend_from_slice(&u32::try_from(n).unwrap_or(0).to_be_bytes());
                for (id, k) in list {
                    o.extend_from_slice(&id.to_be_bytes());
                    o.extend_from_slice(k.secret());
                }
            };
        put_ec(
            &mut o,
            &mut self.signed.iter().map(|(i, k)| (i, k)),
            self.signed.len(),
        );
        put_ec(&mut o, &mut self.one_time.iter(), self.one_time.len());
        for list in [
            self.kem.iter().map(|(i, k)| (*i, k)).collect::<Vec<_>>(),
            self.one_time_kem.iter().map(|(i, k)| (*i, k)).collect(),
        ] {
            o.extend_from_slice(
                &u32::try_from(list.len())
                    .map_err(|_| Error::Malformed)?
                    .to_be_bytes(),
            );
            for (id, k) in list {
                o.extend_from_slice(&id.to_be_bytes());
                crate::crypto::put_bytes32(&mut o, k.secret())?;
                crate::crypto::put_bytes32(&mut o, k.public())?;
            }
        }
        for (kem, signed, base) in &self.seen {
            o.extend_from_slice(&kem.to_be_bytes());
            o.extend_from_slice(&signed.to_be_bytes());
            o.extend_from_slice(base);
        }
        Ok(o)
    }

    /// Reads what [`Self::encode`] wrote.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader::new(bytes);
        let version = r.u8()?;
        if !matches!(version, 1 | 2) {
            return Err(Error::Malformed);
        }
        let next_id = r.u32()?;
        let uploaded_identity = r.u8()? == 1;
        let ec = |r: &mut Reader<'_>, max: usize| -> Result<Vec<(u32, X25519Pair)>> {
            let n = usize::try_from(r.u32()?).map_err(|_| Error::Malformed)?;
            if n > max {
                return Err(Error::Malformed);
            }
            (0..n)
                .map(|_| Ok((r.u32()?, X25519Pair::from_secret(&r.array()?)?)))
                .collect()
        };
        let signed = ec(&mut r, 2)?;
        let one_time = ec(&mut r, MAX_ONE_TIME)?.into_iter().collect();
        let kems = |r: &mut Reader<'_>, max: usize| -> Result<Vec<(u32, KemPair)>> {
            let n = usize::try_from(r.u32()?).map_err(|_| Error::Malformed)?;
            if n > max {
                return Err(Error::Malformed);
            }
            (0..n)
                .map(|_| {
                    let id = r.u32()?;
                    let s = r.bytes32(4096)?.to_vec();
                    let p = r.bytes32(songbird_keys::kem::KEY_LEN)?.to_vec();
                    Ok((id, KemPair::from_parts(s, p)?))
                })
                .collect()
        };
        let kem = kems(&mut r, 2)?;
        let one_time_kem = kems(&mut r, MAX_ONE_TIME)?.into_iter().collect();
        let mut seen = BTreeSet::new();
        if version == 2 {
            let (markers, tail) = r.rest().as_chunks::<40>();
            for bytes in markers {
                let mut marker = Reader::new(bytes);
                seen.insert((marker.u32()?, marker.u32()?, marker.array()?));
            }
            if !tail.is_empty() {
                return Err(Error::Malformed);
            }
        }
        r.finish()?;
        Ok(Self {
            next_id,
            signed,
            kem,
            one_time,
            one_time_kem,
            uploaded_identity,
            seen,
        })
    }
}

fn kem_serialized(k: &KemPair) -> Vec<u8> {
    let mut v = vec![songbird_keys::kem::TYPE_ML_KEM_1024];
    v.extend_from_slice(k.public());
    v
}

/// One libsignal session record, including its archived states.
#[derive(Debug, Clone)]
pub struct Session {
    /// The remote device's identity key.
    pub remote_identity: [u8; 32],
    state: signal::Record,
}

impl Session {
    /// The opaque libsignal record for encrypted local storage.
    #[must_use]
    pub fn encode(&self) -> &[u8] {
        self.state.bytes()
    }

    /// Restore and validate the session's identity and ratchet suite.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        signal::Record::decode(bytes)
    }
}

/// An address: (account, device).
pub type Address = ([u8; 16], [u8; 16]);

/// What a received envelope turned out to be.
#[derive(Debug, PartialEq, Eq)]
pub struct Decrypted {
    /// Sender account.
    pub account: [u8; 16],
    /// Sender device.
    pub device: [u8; 16],
    /// The padded plaintext (PROTOCOL §5.1).
    pub plaintext: Zeroizing<Vec<u8>>,
    /// Whether this message started a new session.
    pub new_session: bool,
}

/// One record per remote device.
#[derive(Debug, Default, Clone)]
pub struct Sessions {
    map: HashMap<Address, Session>,
}

impl Sessions {
    /// Whether there is a session with `to` we can send on.
    #[must_use]
    pub fn has(&self, to: &Address) -> bool {
        self.map.get(to).is_some_and(|s| s.state.can_send())
    }

    /// The remote identity of the current session with `to`.
    #[must_use]
    pub fn identity(&self, to: &Address) -> Option<[u8; 32]> {
        self.map.get(to).map(|s| s.remote_identity)
    }

    /// Every address with a session.
    pub fn addresses(&self) -> impl Iterator<Item = &Address> {
        self.map.keys()
    }

    /// Forget every session with `to` (a removed device).
    pub fn remove(&mut self, to: &Address) {
        self.map.remove(to);
    }

    /// The record for the store.
    #[must_use]
    pub fn get(&self, to: &Address) -> Option<&Session> {
        self.map.get(to)
    }

    /// Restores a record read from the store.
    pub fn put(&mut self, to: Address, session: Session) {
        self.map.insert(to, session);
    }

    /// Start a session after verifying both prekey signatures.
    pub fn start(&mut self, local: &Local, account: [u8; 16], bundle: &Bundle) -> Result<()> {
        let addr = (account, bundle.device);
        let remote_identity = bundle.identity;
        let prior = self
            .get(&addr)
            .filter(|s| s.remote_identity == remote_identity);
        let state = signal::start(local, bundle, prior.map(|s| &s.state))?;
        self.put(
            addr,
            Session {
                remote_identity,
                state,
            },
        );
        Ok(())
    }

    /// Advance the sender chain only after sealing succeeds.
    pub fn encrypt(&mut self, local: &Local, to: &Address, plaintext: &[u8]) -> Result<Vec<u8>> {
        let session = self.map.get_mut(to).ok_or(Error::NoSession)?;
        let (next, kind, body) = signal::encrypt(
            local,
            to,
            &session.remote_identity,
            &session.state,
            plaintext,
        )?;
        let envelope = envelope::seal_to(
            &session.remote_identity,
            &Inner {
                account: local.account,
                device: local.device,
                kind,
                body,
            },
        )?;
        session.state = next;
        Ok(envelope)
    }

    /// Opens the sealed layer: who claims to have sent it.
    pub fn open(local: &Local, envelope: &[u8]) -> Result<Inner> {
        envelope::open_with(&local.identity, envelope)
    }

    /// Decrypts an opened envelope. `sender_identity` is the identity key the sender's signed
    /// device list gives the claimed device; `None` when the device list has no such device
    /// (then only an existing session can authenticate it).
    #[allow(
        clippy::needless_pass_by_value,
        reason = "the opened envelope is used up here"
    )]
    pub fn decrypt(
        &mut self,
        local: &Local,
        prekeys: &mut Prekeys,
        inner: Inner,
        sender_identity: Option<[u8; 32]>,
    ) -> Result<Decrypted> {
        self.receive_signal(local, prekeys, &inner, sender_identity)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]

    use super::*;

    struct Dev {
        local: Local,
        prekeys: Prekeys,
        sessions: Sessions,
    }

    impl Dev {
        fn new(account: u8, device: u8) -> Self {
            Self {
                local: Local {
                    account: [account; 16],
                    device: [device; 16],
                    identity: X25519Pair::generate().unwrap(),
                },
                prekeys: Prekeys::default(),
                sessions: Sessions::default(),
            }
        }

        /// What the server would serve from this device's upload (taking one of each one-time key).
        fn bundle(&mut self) -> Bundle {
            let upload = self.prekeys.upload(&self.local, false, 2, 2).unwrap();
            self.prekeys.uploaded();
            let mut r = Reader::new(&upload);
            assert_eq!(r.u8().unwrap(), 1);
            let flags = r.u8().unwrap();
            assert_eq!(flags, 7);
            let identity = crate::crypto::parse_x25519(r.take(33).unwrap()).unwrap();
            let signed_id = r.u32().unwrap();
            let signed = crate::crypto::parse_x25519(r.take(33).unwrap()).unwrap();
            let signed_sig = r.array().unwrap();
            let _kem_id = r.u32().unwrap();
            let _ = r.take(1569 + 64).unwrap();
            assert_eq!(r.u16().unwrap(), 2);
            let ot_id = r.u32().unwrap();
            let ot = crate::crypto::parse_x25519(r.take(33).unwrap()).unwrap();
            let _ = r.take(37).unwrap();
            assert_eq!(r.u16().unwrap(), 2);
            let kem_id = r.u32().unwrap();
            let kem = r.take(1569).unwrap().to_vec();
            let kem_sig = r.array().unwrap();
            Bundle {
                device: self.local.device,
                identity,
                signed_id,
                signed,
                signed_sig,
                one_time: Some((ot_id, ot)),
                kem_id,
                kem,
                kem_sig,
                kem_one_time: true,
            }
        }

        fn send(&mut self, to: &Dev, text: &[u8]) -> Vec<u8> {
            self.sessions
                .encrypt(&self.local, &(to.local.account, to.local.device), text)
                .unwrap()
        }

        fn recv(&mut self, from: &Dev, env: &[u8]) -> Result<Decrypted> {
            let inner = Sessions::open(&self.local, env)?;
            assert_eq!(
                (inner.account, inner.device),
                (from.local.account, from.local.device)
            );
            self.sessions.decrypt(
                &self.local,
                &mut self.prekeys,
                inner,
                Some(from.local.identity.public()),
            )
        }
    }

    #[test]
    fn a_first_message_starts_a_session_and_one_time_keys_are_used_once() {
        let mut a = Dev::new(1, 1);
        let mut b = Dev::new(2, 2);
        let bundle = b.bundle();
        a.sessions
            .start(&a.local, b.local.account, &bundle)
            .unwrap();
        let e1 = a.send(&b, b"hi");
        let e2 = a.send(&b, b"again");
        assert_eq!(b.prekeys.counts(), (2, 2));
        let d = b.recv(&a, &e1).unwrap();
        assert!(d.new_session);
        assert_eq!(&*d.plaintext, b"hi");
        assert_eq!(b.prekeys.counts(), (1, 1));
        // The repeated initiation lands in the same session.
        let d = b.recv(&a, &e2).unwrap();
        assert!(!d.new_session);
        assert_eq!(&*d.plaintext, b"again");
        let r = b.send(&a, b"hello");
        assert_eq!(&*a.recv(&b, &r).unwrap().plaintext, b"hello");
        // a stops repeating its initiation once answered.
        let e3 = a.send(&b, b"3");
        assert_eq!(Sessions::open(&b.local, &e3).unwrap().kind, Kind::Message);
        assert_eq!(&*b.recv(&a, &e3).unwrap().plaintext, b"3");
    }

    #[test]
    fn replay_is_distinct_from_missing_session_and_does_not_consume_a_new_message() {
        let mut a = Dev::new(1, 1);
        let mut b = Dev::new(2, 2);
        let bundle = b.bundle();
        a.sessions
            .start(&a.local, b.local.account, &bundle)
            .unwrap();
        let first = a.send(&b, b"first");
        b.recv(&a, &first).unwrap();
        let counts = b.prekeys.counts();
        assert_eq!(b.recv(&a, &first).unwrap_err(), Error::Duplicate);
        assert_eq!(b.prekeys.counts(), counts);
        let ack = b.send(&a, b"ack");
        a.recv(&b, &ack).unwrap();
        let msg = a.send(&b, b"next");
        b.recv(&a, &msg).unwrap();
        assert_eq!(b.recv(&a, &msg).unwrap_err(), Error::Duplicate);
        let last = a.send(&b, b"last");
        assert_eq!(&*b.recv(&a, &last).unwrap().plaintext, b"last");
        b.sessions.remove(&(a.local.account, a.local.device));
        assert_eq!(b.recv(&a, &last).unwrap_err(), Error::NoSession);
    }

    #[test]
    fn a_prekey_message_from_another_identity_is_refused() {
        let mut a = Dev::new(1, 1);
        let mut b = Dev::new(2, 2);
        let bundle = b.bundle();
        a.sessions
            .start(&a.local, b.local.account, &bundle)
            .unwrap();
        let e = a.send(&b, b"hi");
        let inner = Sessions::open(&b.local, &e).unwrap();
        let other = X25519Pair::generate().unwrap().public();
        assert_eq!(
            b.sessions
                .decrypt(&b.local, &mut b.prekeys, inner, Some(other))
                .unwrap_err(),
            Error::Verify
        );
        assert_eq!(b.prekeys.counts(), (2, 2));
    }

    #[test]
    #[allow(clippy::many_single_char_names, reason = "two devices")]
    fn simultaneous_starts_converge() {
        let mut a = Dev::new(1, 1);
        let mut b = Dev::new(2, 2);
        let ba = a.bundle();
        let bb = b.bundle();
        a.sessions.start(&a.local, b.local.account, &bb).unwrap();
        b.sessions.start(&b.local, a.local.account, &ba).unwrap();
        let x = a.send(&b, b"from a");
        let y = b.send(&a, b"from b");
        assert_eq!(&*b.recv(&a, &x).unwrap().plaintext, b"from a");
        assert_eq!(&*a.recv(&b, &y).unwrap().plaintext, b"from b");
        for i in 0..3u8 {
            let m = a.send(&b, &[i]);
            assert_eq!(&*b.recv(&a, &m).unwrap().plaintext, &[i]);
            let m = b.send(&a, &[i]);
            assert_eq!(&*a.recv(&b, &m).unwrap().plaintext, &[i]);
        }
    }

    #[test]
    fn everything_survives_the_store() {
        let mut a = Dev::new(1, 1);
        let mut b = Dev::new(2, 2);
        let bundle = b.bundle();
        a.sessions
            .start(&a.local, b.local.account, &bundle)
            .unwrap();
        let e = a.send(&b, b"hi");
        b.prekeys = Prekeys::decode(&b.prekeys.encode().unwrap()).unwrap();
        b.recv(&a, &e).unwrap();
        let addr = (a.local.account, a.local.device);
        let stored = b.sessions.get(&addr).unwrap().encode();
        let mut fresh = Sessions::default();
        fresh.put(addr, Session::decode(stored).unwrap());
        b.sessions = fresh;
        let r = b.send(&a, b"back");
        assert_eq!(&*a.recv(&b, &r).unwrap().plaintext, b"back");
    }

    #[test]
    fn lost_first_message_and_reordered_delivery_survive_restart() {
        let mut a = Dev::new(1, 1);
        let mut b = Dev::new(2, 2);
        let bundle = b.bundle();
        a.sessions
            .start(&a.local, b.local.account, &bundle)
            .unwrap();
        let first = a.send(&b, b"one");
        let second = a.send(&b, b"two");
        assert!(b.recv(&a, &second).unwrap().new_session);
        let addr = (a.local.account, a.local.device);
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("client.db");
        let store = crate::store::Store::open(&db, &[9; 32]).unwrap();
        store
            .save_received(&b.sessions, &addr, Some(&b.prekeys))
            .unwrap();
        drop(store);
        let store = crate::store::Store::open(&db, &[9; 32]).unwrap();
        b.sessions = store.sessions().unwrap();
        b.prekeys = store.prekeys().unwrap();
        let delayed = Sessions::open(&b.local, &first).unwrap();
        let opened = b
            .sessions
            .decrypt(&b.local, &mut b.prekeys, delayed, None)
            .unwrap();
        assert_eq!(&*opened.plaintext, b"one");
        assert!(!opened.new_session);
        assert_eq!(b.prekeys.counts(), (1, 1));
        let reply = b.send(&a, b"reply");
        a.recv(&b, &reply).unwrap();
        let early = a.send(&b, b"early");
        let late = a.send(&b, b"late");
        assert_eq!(&*b.recv(&a, &late).unwrap().plaintext, b"late");
        assert_eq!(&*b.recv(&a, &early).unwrap().plaintext, b"early");
    }

    #[test]
    fn unauthenticated_starts_leave_no_state() {
        let mut a = Dev::new(1, 1);
        let mut b = Dev::new(2, 2);
        let bundle = b.bundle();
        a.sessions
            .start(&a.local, b.local.account, &bundle)
            .unwrap();
        let first = a.send(&b, b"one");
        let mut inner = Sessions::open(&b.local, &first).unwrap();
        assert_eq!(
            b.sessions
                .decrypt(&b.local, &mut b.prekeys, inner.clone(), None)
                .unwrap_err(),
            Error::Verify
        );
        let wire =
            libsignal_protocol::PreKeySignalMessage::try_from(inner.body.as_slice()).unwrap();
        assert_ne!(wire.message().pq_ratchet().as_slice(), [0u8; 0]);
        // Damage the embedded SignalMessage, keeping the outer prekey fields intact.
        let embedded = wire.message().serialized();
        let pos = inner
            .body
            .windows(embedded.len())
            .position(|w| w == embedded)
            .unwrap();
        inner.body[pos + embedded.len() - 1] ^= 1;
        assert!(
            b.sessions
                .decrypt(
                    &b.local,
                    &mut b.prekeys,
                    inner,
                    Some(a.local.identity.public())
                )
                .is_err()
        );
        assert_eq!(b.prekeys.counts(), (2, 2));
        assert_eq!(b.sessions.addresses().count(), 0);
        assert!(b.recv(&a, &first).unwrap().new_session);
    }

    #[test]
    fn last_resort_replay_marker_survives_session_removal_and_rotation() {
        let mut a = Dev::new(1, 1);
        let mut b = Dev::new(2, 2);
        let mut bundle = b.bundle();
        bundle.one_time = None;
        let (id, key) = &b.prekeys.kem[0];
        bundle.kem_id = *id;
        bundle.kem = kem_serialized(key);
        bundle.kem_sig = b.local.identity.sign(&bundle.kem).unwrap();
        bundle.kem_one_time = false;
        a.sessions
            .start(&a.local, b.local.account, &bundle)
            .unwrap();
        let first = a.send(&b, b"first");
        assert!(b.recv(&a, &first).unwrap().new_session);
        b.sessions.remove(&(a.local.account, a.local.device));
        b.prekeys.upload(&b.local, true, 0, 0).unwrap();
        b.prekeys = Prekeys::decode(&b.prekeys.encode().unwrap()).unwrap();
        assert_eq!(b.recv(&a, &first).unwrap_err(), Error::Duplicate);
        a.sessions
            .start(&a.local, b.local.account, &bundle)
            .unwrap();
        let next = a.send(&b, b"second");
        assert!(b.recv(&a, &next).unwrap().new_session);
        assert_eq!(b.prekeys.counts(), (2, 2));
        b.prekeys.upload(&b.local, true, 0, 0).unwrap();
        assert!(b.prekeys.seen.is_empty());
    }
    #[test]
    fn pairwise_wire_size() {
        let mut a = Dev::new(1, 1);
        let mut b = Dev::new(2, 2);
        let bundle = b.bundle();
        a.sessions
            .start(&a.local, b.local.account, &bundle)
            .unwrap();
        let body = [42; 256];
        let first = a.send(&b, &body);
        b.recv(&a, &first).unwrap();
        let mut total = 0;
        for _ in 0..50 {
            let reply = b.send(&a, &body);
            assert_eq!(a.recv(&b, &reply).unwrap().plaintext.as_slice(), body);
            let next = a.send(&b, &body);
            assert_eq!(b.recv(&a, &next).unwrap().plaintext.as_slice(), body);
            total += reply.len() + next.len();
        }
        // Include the sealed envelope. The former format used 266,700
        // bytes for the same 100 alternating messages after setup.
        assert!(first.len() < 2500);
        assert!(total < 50_000, "{total} bytes");
    }
}
