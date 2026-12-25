//! Songbird's directory format for libsignal PQXDH prekey bundles.

use super::{parse_x25519, serialize_x25519};
use crate::{Error, Result};

/// One device's bundle as `POST /v1/keys/fetch` answers it (PROTOCOL §4.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bundle {
    /// The device.
    pub device: [u8; 16],
    /// Its identity key (`u`).
    pub identity: [u8; 32],
    /// Signed prekey: id, key, signature.
    pub signed_id: u32,
    /// The signed prekey (`u`).
    pub signed: [u8; 32],
    /// Its XEdDSA signature over `0x05 || u`.
    pub signed_sig: [u8; 64],
    /// A one-time X25519 prekey, if one was left.
    pub one_time: Option<(u32, [u8; 32])>,
    /// The KEM prekey id.
    pub kem_id: u32,
    /// `0x0A || key` (1,569 bytes).
    pub kem: Vec<u8>,
    /// Its signature over those bytes.
    pub kem_sig: [u8; 64],
    /// Whether the KEM key is one-time (else last-resort).
    pub kem_one_time: bool,
}

impl Bundle {
    /// Parses a fetch answer: `version u8 (1) | n u8 | n × bundle`.
    pub fn parse_all(bytes: &[u8]) -> Result<Vec<Self>> {
        let mut r = super::Reader::new(bytes);
        if r.u8()? != 1 {
            return Err(Error::Malformed);
        }
        let n = r.u8()?;
        let mut out = Vec::with_capacity(usize::from(n));
        for _ in 0..n {
            let device = r.array()?;
            let identity = parse_x25519(r.take(33)?)?;
            let signed_id = r.u32()?;
            let signed = parse_x25519(r.take(33)?)?;
            let signed_sig = r.array()?;
            let flags = r.u8()?;
            if flags & !3 != 0 {
                return Err(Error::Malformed);
            }
            let one_time = if flags & 1 == 1 {
                Some((r.u32()?, parse_x25519(r.take(33)?)?))
            } else {
                None
            };
            let kem_id = r.u32()?;
            let kem = r.take(songbird_keys::kem::SERIALIZED_LEN)?.to_vec();
            let kem_sig = r.array()?;
            out.push(Self {
                device,
                identity,
                signed_id,
                signed,
                signed_sig,
                one_time,
                kem_id,
                kem,
                kem_sig,
                kem_one_time: flags & 2 == 2,
            });
        }
        r.finish()?;
        Ok(out)
    }

    /// Both prekey signatures verify under the identity key, and the KEM key is ML-KEM-1024.
    pub fn verify(&self) -> Result<()> {
        let ok = songbird_keys::xeddsa::verify(
            &self.identity,
            &serialize_x25519(&self.signed),
            &self.signed_sig,
        ) && songbird_keys::xeddsa::verify(&self.identity, &self.kem, &self.kem_sig)
            && songbird_keys::kem::public_key_ok(&self.kem);
        if ok { Ok(()) } else { Err(Error::Verify) }
    }
}
#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]

    use super::*;
    use crate::crypto::{KemPair, X25519Pair};

    /// A responder's keys and the bundle the server would serve for them.
    pub(crate) struct Responder {
        pub(crate) identity: X25519Pair,
        pub(crate) signed: X25519Pair,
        pub(crate) kem: KemPair,
        pub(crate) one_time: X25519Pair,
    }

    impl Responder {
        pub(crate) fn new() -> Self {
            Self {
                identity: X25519Pair::generate().unwrap(),
                signed: X25519Pair::generate().unwrap(),
                kem: KemPair::generate().unwrap(),
                one_time: X25519Pair::generate().unwrap(),
            }
        }

        pub(crate) fn bundle(&self, with_one_time: bool) -> Bundle {
            let mut kem = vec![songbird_keys::kem::TYPE_ML_KEM_1024];
            kem.extend_from_slice(self.kem.public());
            Bundle {
                device: [7; 16],
                identity: self.identity.public(),
                signed_id: 1,
                signed: self.signed.public(),
                signed_sig: self
                    .identity
                    .sign(&serialize_x25519(&self.signed.public()))
                    .unwrap(),
                one_time: with_one_time.then(|| (9, self.one_time.public())),
                kem_id: 2,
                kem_sig: self.identity.sign(&kem).unwrap(),
                kem,
                kem_one_time: false,
            }
        }
    }

    #[test]
    fn a_forged_prekey_signature_is_refused() {
        let b = Responder::new();
        let mut bundle = b.bundle(true);
        bundle.signed = X25519Pair::generate().unwrap().public();
        assert_eq!(bundle.verify().unwrap_err(), Error::Verify);
        let mut bundle = b.bundle(true);
        bundle.kem_sig[0] ^= 1;
        assert!(bundle.verify().is_err());
    }

    #[test]
    fn fetch_answers_parse() {
        let b = Responder::new();
        let bundle = b.bundle(true);
        let mut bytes = vec![1, 1];
        bytes.extend_from_slice(&bundle.device);
        bytes.extend_from_slice(&serialize_x25519(&bundle.identity));
        bytes.extend_from_slice(&bundle.signed_id.to_be_bytes());
        bytes.extend_from_slice(&serialize_x25519(&bundle.signed));
        bytes.extend_from_slice(&bundle.signed_sig);
        bytes.push(1);
        bytes.extend_from_slice(&9u32.to_be_bytes());
        bytes.extend_from_slice(&serialize_x25519(&b.one_time.public()));
        bytes.extend_from_slice(&bundle.kem_id.to_be_bytes());
        bytes.extend_from_slice(&bundle.kem);
        bytes.extend_from_slice(&bundle.kem_sig);
        let parsed = Bundle::parse_all(&bytes).unwrap();
        assert_eq!(parsed, vec![bundle]);
        parsed[0].verify().unwrap();
        bytes.push(0);
        assert!(Bundle::parse_all(&bytes).is_err());
    }
}
