//! Locks a stored envelope so that only its device opens it.
//!
//! A **chain** starts with one X-Wing encapsulation to the device's public key, stored beside the
//! messages. The server keeps the chain's current key in memory only. For each message
//!
//! ```text
//! message key = HMAC(chain key, 1)      next chain key = HMAC(chain key, 2)
//! ```
//!
//! and both the message key and the old chain key are gone before the message is stored. So
//! nothing the server has then, on disk or in memory, opens a message it has stored: the way
//! back is the device's private key. A node that restarts begins new chains and loses nothing.
//!
//! The device replaces its key when its mailbox is empty ([`Phone`]), so its own old keys do not
//! open what was once stored either.

use std::collections::HashMap;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use aws_lc_rs::{digest, hmac, rand};
use zeroize::Zeroizing;

use crate::xwing::{self, Failed, Secret};

/// Messages per chain: the most steps a device takes to reach one.
pub const STEPS: u32 = 1_024;
const TAG: usize = 16;
const ID: usize = 16;
/// Chain ID, step, the tag of the content.
const OVERHEAD: usize = ID + 4 + TAG;
/// A locked 32-byte key.
const LOCKED_KEY: usize = OVERHEAD + 32;

/// The envelope itself is locked.
const WHOLE: u8 = 0;
/// A key is locked, and the envelope, which others share, is sealed with it.
const BY_KEY: u8 = 1;

/// Names a device's public key.
pub type KeyId = [u8; 8];
/// Names a chain.
pub type ChainId = [u8; ID];

type Key = Zeroizing<[u8; 32]>;

fn hash<const N: usize>(b: &[u8]) -> [u8; N] {
    let mut out = [0; N];
    for (target, byte) in out
        .iter_mut()
        .zip(digest::digest(&digest::SHA256, b).as_ref())
    {
        *target = *byte;
    }
    out
}

#[must_use]
pub fn key_id(public: &[u8]) -> KeyId {
    hash(public)
}

fn mac(key: &[u8; 32], parts: &[&[u8]]) -> Key {
    let mut c = hmac::Context::with_key(&hmac::Key::new(hmac::HMAC_SHA256, key));
    for p in parts {
        c.update(p);
    }
    let mut out = Zeroizing::new([0; 32]);
    out.copy_from_slice(c.sign().as_ref());
    out
}

fn first_key(secret: &[u8; 32], id: &ChainId) -> Key {
    mac(secret, &[b"songbird mailbox chain v1", id])
}

/// The key of this step, and the chain's next one.
fn step(chain: &[u8; 32]) -> (Key, Key) {
    (mac(chain, &[&[1]]), mac(chain, &[&[2]]))
}

/// Seals with a key used once, hence the constant nonce.
fn seal(key: &[u8; 32], bound: &[u8], plain: &[u8], out: &mut Vec<u8>) -> Result<(), Failed> {
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).map_err(|_| Failed)?);
    let at = out.len();
    out.extend_from_slice(plain);
    let nonce = Nonce::assume_unique_for_key([0; NONCE_LEN]);
    let tag = key
        .seal_in_place_separate_tag(nonce, Aad::from(bound), out.get_mut(at..).ok_or(Failed)?)
        .map_err(|_| Failed)?;
    out.extend_from_slice(tag.as_ref());
    Ok(())
}

fn open(key: &[u8; 32], bound: &[u8], sealed: &[u8]) -> Result<Vec<u8>, Failed> {
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).map_err(|_| Failed)?);
    let mut out = sealed.to_vec();
    let nonce = Nonce::assume_unique_for_key([0; NONCE_LEN]);
    let len = key
        .open_in_place(nonce, Aad::from(bound), &mut out)
        .map_err(|_| Failed)?
        .len();
    out.truncate(len);
    Ok(out)
}

/// The server's end of a chain.
pub struct Chain {
    pub id: ChainId,
    /// The device key it was made for.
    pub to: KeyId,
    /// What the device needs to begin, until it is known to be stored.
    pub unstored: Option<Vec<u8>>,
    key: Key,
    next: u32,
}

impl Chain {
    pub fn begin(public: &[u8]) -> Result<Self, Failed> {
        let (start, secret) = xwing::encapsulate(public)?;
        let id = hash(&start);
        Ok(Self {
            key: first_key(&secret, &id),
            id,
            to: key_id(public),
            unstored: Some(start),
            next: 0,
        })
    }

    #[must_use]
    pub fn left(&self) -> u32 {
        STEPS - self.next
    }

    /// Locks `plain` as the device's message `seq`. The key is gone when this returns.
    fn lock(&mut self, seq: u64, kind: u8, plain: &[u8]) -> Result<Vec<u8>, Failed> {
        if self.left() == 0 {
            return Err(Failed);
        }
        let (message, next) = step(&self.key);
        self.key = next;
        let mut out = Vec::with_capacity(OVERHEAD + plain.len());
        out.extend_from_slice(&self.id);
        out.extend_from_slice(&self.next.to_be_bytes());
        self.next += 1;
        seal(&message, &bound(seq, kind), plain, &mut out)?;
        Ok(out)
    }

    pub fn lock_envelope(&mut self, seq: u64, envelope: &[u8]) -> Result<Vec<u8>, Failed> {
        self.lock(seq, WHOLE, envelope)
    }

    pub fn lock_key(&mut self, seq: u64, key: &BodyKey) -> Result<Vec<u8>, Failed> {
        self.lock(seq, BY_KEY, key.0.as_ref())
    }
}

fn bound(seq: u64, kind: u8) -> [u8; 9] {
    let mut b = [kind; 9];
    b[..8].copy_from_slice(&seq.to_be_bytes());
    b
}

/// The key of a body that several devices share. Locked for each, then gone.
pub struct BodyKey(Key);

impl BodyKey {
    pub fn generate() -> Result<Self, Failed> {
        let mut k = Zeroizing::new([0; 32]);
        rand::fill(k.as_mut()).map_err(|_| Failed)?;
        Ok(Self(k))
    }

    pub fn seal(&self, body: &[u8]) -> Result<Vec<u8>, Failed> {
        let mut out = Vec::with_capacity(body.len() + TAG);
        seal(&self.0, b"body", body, &mut out)?;
        Ok(out)
    }
}

/// What a device is sent instead of the envelope.
#[must_use]
pub fn whole(lock: &[u8]) -> Vec<u8> {
    [&[WHOLE], lock].concat()
}

/// As [`whole`], for a shared body.
#[must_use]
pub fn by_key(lock: &[u8], body: &[u8]) -> Vec<u8> {
    [&[BY_KEY], lock, body].concat()
}

/// The device's end: what the app would do.
pub struct Phone {
    current: Secret,
    /// The key before, and the last `seq` that may need it.
    before: Option<(Secret, u64)>,
    chains: HashMap<ChainId, (Key, u32)>,
}

impl Phone {
    #[must_use]
    pub fn from_secret(current: Secret) -> Self {
        Self {
            current,
            before: None,
            chains: HashMap::new(),
        }
    }
    pub fn open_delivery(&mut self, seq: u64, packet: &[u8]) -> Result<Vec<u8>, Failed> {
        let (start, message) = packet.split_at_checked(xwing::CIPHERTEXT).ok_or(Failed)?;
        let id = message
            .get(1..1 + ID)
            .ok_or(Failed)?
            .try_into()
            .map_err(|_| Failed)?;
        self.open(seq, message, &HashMap::from([(id, start.to_vec())]))
    }
    /// A device with its first key.
    ///
    /// # Errors
    /// [`Failed`]: no randomness.
    pub fn new() -> Result<Self, Failed> {
        Ok(Self {
            current: Secret::generate()?,
            before: None,
            chains: HashMap::new(),
        })
    }

    /// The key to give the server.
    ///
    /// # Errors
    /// [`Failed`]: the library failed.
    pub fn public(&self) -> Result<Vec<u8>, Failed> {
        self.current.public()
    }

    /// Takes up `next`, which the server has used for every message after `since`.
    pub fn rotated(&mut self, next: Secret, since: u64) {
        let old = std::mem::replace(&mut self.current, next);
        self.before = Some((old, since));
    }

    /// Everything up to `seq` is acknowledged: keys nothing needs any more are deleted.
    pub fn acknowledged(&mut self, seq: u64) {
        if self.before.as_ref().is_some_and(|(_, since)| *since <= seq) {
            self.before = None;
            self.chains.clear();
        }
    }

    /// Opens message `seq`. `starts` is what the server stored of each chain.
    ///
    /// # Errors
    /// [`Failed`]: it is not for this device, or was changed.
    pub fn open(
        &mut self,
        seq: u64,
        message: &[u8],
        starts: &HashMap<ChainId, Vec<u8>>,
    ) -> Result<Vec<u8>, Failed> {
        let (kind, rest) = message.split_first().ok_or(Failed)?;
        let (lock, body) = match *kind {
            WHOLE => (rest, None),
            BY_KEY => rest
                .split_at_checked(LOCKED_KEY)
                .map(|(l, b)| (l, Some(b)))
                .ok_or(Failed)?,
            _ => return Err(Failed),
        };
        let (id, rest) = lock.split_first_chunk::<ID>().ok_or(Failed)?;
        let (at, sealed) = rest.split_first_chunk::<4>().ok_or(Failed)?;
        let at = u32::from_be_bytes(*at);
        if at >= STEPS {
            return Err(Failed);
        }
        let start = starts.get(id).ok_or(Failed)?;
        if start.len() != xwing::CIPHERTEXT || hash::<ID>(start) != *id {
            return Err(Failed);
        }
        let secrets = std::iter::once(&self.current).chain(self.before.iter().map(|(s, _)| s));
        for secret in secrets {
            // A message sent again is behind the chain: begin at its start.
            let known = self.chains.get(id).filter(|(_, next)| *next <= at);
            let (mut chain, mut next) = match known {
                Some((k, n)) => (k.clone(), *n),
                None => (first_key(&*secret.decapsulate(start)?, id), 0),
            };
            let message_key = loop {
                let (message, following) = step(&chain);
                chain = following;
                next += 1;
                if next > at {
                    break message;
                }
            };
            let Ok(plain) = open(&message_key, &bound(seq, *kind), sealed) else {
                continue;
            };
            if self.chains.len() >= 64 {
                self.chains.clear();
            }
            self.chains.insert(*id, (chain, next));
            let Some(body) = body else {
                return Ok(plain);
            };
            let key = Zeroizing::new(<[u8; 32]>::try_from(plain).map_err(|_| Failed)?);
            return open(&key, b"body", body);
        }
        Err(Failed)
    }
}

/// What each step costs on this machine, as `(what, mean)`; `rounds` of each.
///
/// # Errors
/// [`Failed`]: the library failed.
pub fn costs(rounds: u32) -> Result<Vec<(&'static str, std::time::Duration)>, Failed> {
    let time = |work: &mut dyn FnMut() -> Result<(), Failed>| {
        let began = std::time::Instant::now();
        (0..rounds).try_for_each(|_| work())?;
        Ok(began.elapsed() / rounds)
    };
    let public = Phone::new()?.public()?;
    let begin = time(&mut || Chain::begin(&public).map(drop))?;
    let mut chain = Chain::begin(&public)?;
    let lock = time(&mut || {
        if chain.left() == 0 {
            chain.next = 0;
        }
        chain.lock_envelope(1, &[7; 1024]).map(drop)
    })?;
    // The first message of a chain, and the last one, for a phone that has just connected.
    let phone = Phone::new()?;
    let public = phone.public()?;
    let mut chain = Chain::begin(&public)?;
    let start = chain.unstored.clone().ok_or(Failed)?;
    let starts = HashMap::from([(chain.id, start)]);
    let first = whole(&chain.lock_envelope(1, &[7; 1024])?);
    chain = (2..STEPS).try_fold(chain, |mut c, _| {
        c.lock_envelope(1, &[7; 1024])?;
        Ok::<_, Failed>(c)
    })?;
    let last = whole(&chain.lock_envelope(1, &[7; 1024])?);
    let connect = |message: &[u8]| {
        let mut phone = Phone {
            current: phone.current.clone(),
            before: None,
            chains: HashMap::new(),
        };
        phone.open(1, message, &starts).map(drop)
    };
    Ok(vec![
        ("server: begin a chain", begin),
        ("server: lock 1 KiB", lock),
        (
            "phone: first message of a chain",
            time(&mut || connect(&first))?,
        ),
        (
            "phone: message 1,024 of a chain",
            time(&mut || connect(&last))?,
        ),
    ])
}

impl std::fmt::Debug for Phone {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("Phone").finish_non_exhaustive()
    }
}
impl std::fmt::Debug for Chain {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("Chain").finish_non_exhaustive()
    }
}
impl std::fmt::Debug for BodyKey {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("BodyKey").finish_non_exhaustive()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn starts(c: &Chain) -> HashMap<ChainId, Vec<u8>> {
        HashMap::from([(c.id, c.unstored.clone().unwrap())])
    }

    /// The server's memory at some moment.
    fn seized(c: &Chain) -> (Key, u32) {
        (c.key.clone(), c.next)
    }

    /// Whether any key that follows from the seized memory opens `lock`.
    fn opens(memory: &(Key, u32), seq: u64, lock: &[u8]) -> bool {
        let mut chain = memory.0.clone();
        (memory.1..=STEPS).any(|_| {
            let (message, next) = step(&chain);
            chain = next;
            open(&message, &bound(seq, WHOLE), &lock[ID + 4..]).is_ok()
        })
    }

    #[test]
    fn our_x_wing_is_the_x_wing() {
        use x_wing::{Decapsulate as _, Decapsulator as _, KeyExport as _};
        // Theirs opens ours.
        let theirs = x_wing::DecapsulationKey::from([7; 32]);
        let their_public = theirs.encapsulation_key().to_bytes();
        let (ct, ss) = xwing::encapsulate(their_public.as_slice()).unwrap();
        let got = theirs.decapsulate(&ct.as_slice().try_into().unwrap());
        assert_eq!(got.as_slice(), ss.as_slice());
        // Ours opens theirs.
        let ours = Secret::generate().unwrap();
        let public = ours.public().unwrap();
        let theirs = x_wing::EncapsulationKey::try_from(public.as_slice()).unwrap();
        let (ct, ss) = theirs.encapsulate_deterministic(&[9; 64].into());
        assert_eq!(
            ours.decapsulate(ct.as_slice()).unwrap().as_slice(),
            ss.as_slice()
        );
    }

    #[test]
    fn a_seized_server_opens_nothing_it_has_stored() {
        let phone = Phone::new().unwrap();
        let mut chain = Chain::begin(&phone.public().unwrap()).unwrap();
        let before = seized(&chain);
        let lock = chain.lock_envelope(1, b"text").unwrap();
        // The attack works on memory taken before the message, so it is a real one.
        assert!(opens(&before, 1, &lock));
        assert!(!opens(&seized(&chain), 1, &lock));
    }

    #[test]
    fn the_device_opens_each_message_in_any_order_and_nothing_altered() {
        let mut phone = Phone::new().unwrap();
        let mut chain = Chain::begin(&phone.public().unwrap()).unwrap();
        let starts = starts(&chain);
        let one = whole(&chain.lock_envelope(1, b"one").unwrap());
        let key = BodyKey::generate().unwrap();
        let body = key.seal(b"two").unwrap();
        let two = by_key(&chain.lock_key(2, &key).unwrap(), &body);
        assert_eq!(phone.open(2, &two, &starts).unwrap(), b"two");
        assert_eq!(phone.open(1, &one, &starts).unwrap(), b"one");
        assert_eq!(phone.open(2, &two, &starts).unwrap(), b"two");
        // Another place in the mailbox, another device, any changed or missing byte.
        assert!(phone.open(3, &one, &starts).is_err());
        assert!(Phone::new().unwrap().open(1, &one, &starts).is_err());
        for (seq, m) in [(1, &one), (2, &two)] {
            for i in 0..m.len() {
                let mut bad = m.clone();
                bad[i] ^= 1;
                assert!(phone.open(seq, &bad, &starts).is_err(), "byte {i}");
                assert!(phone.open(seq, &m[..i], &starts).is_err(), "cut at {i}");
            }
        }
    }

    #[test]
    fn a_chain_ends() {
        let mut phone = Phone::new().unwrap();
        let mut chain = Chain::begin(&phone.public().unwrap()).unwrap();
        let starts = starts(&chain);
        for n in 1..u64::from(STEPS) {
            chain.lock_envelope(n, b"x").unwrap();
        }
        let last = whole(&chain.lock_envelope(9, b"last").unwrap());
        assert_eq!(phone.open(9, &last, &starts).unwrap(), b"last");
        assert!(chain.lock_envelope(10, b"x").is_err());
    }

    #[test]
    fn a_device_that_changed_its_key_cannot_open_what_the_old_one_could() {
        let mut phone = Phone::new().unwrap();
        let mut chain = Chain::begin(&phone.public().unwrap()).unwrap();
        let starts = starts(&chain);
        let m = whole(&chain.lock_envelope(4, b"old").unwrap());
        phone.rotated(Secret::generate().unwrap(), 4);
        phone.acknowledged(3);
        assert_eq!(phone.open(4, &m, &starts).unwrap(), b"old");
        phone.acknowledged(4);
        assert!(phone.open(4, &m, &starts).is_err());
    }
}
