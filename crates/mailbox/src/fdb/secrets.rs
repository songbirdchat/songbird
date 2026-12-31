//! What the store must not learn: device and group IDs, idempotency keys, ciphertexts.

use crate::MailboxError;
use aws_lc_rs::aead::{AES_256_GCM_SIV, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use aws_lc_rs::{hmac, rand};

use super::layout::Tag;

/// Keys derived from the master secret, one per use.
pub(crate) struct Secrets {
    tags: hmac::Key,
    seal: LessSafeKey,
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secrets").finish_non_exhaustive()
    }
}

fn first<const N: usize>(tag: &hmac::Tag) -> [u8; N] {
    let mut out = [0; N];
    for (dst, b) in out.iter_mut().zip(tag.as_ref()) {
        *dst = *b;
    }
    out
}

impl Secrets {
    pub(crate) fn new(master: &[u8; 32]) -> Result<Self, MailboxError> {
        let root = hmac::Key::new(hmac::HMAC_SHA256, master);
        let derive = |purpose: &str| first::<32>(&hmac::sign(&root, purpose.as_bytes()));
        let seal = UnboundKey::new(&AES_256_GCM_SIV, &derive("songbird fdb seal v1"))
            .map_err(|_| MailboxError::Unavailable)?;
        Ok(Self {
            tags: hmac::Key::new(hmac::HMAC_SHA256, &derive("songbird fdb tags v1")),
            seal: LessSafeKey::new(seal),
        })
    }

    fn keyed<const N: usize>(&self, what: u8, bytes: &[u8]) -> [u8; N] {
        let mut ctx = hmac::Context::with_key(&self.tags);
        ctx.update(&[what]);
        ctx.update(bytes);
        first(&ctx.sign())
    }

    pub(crate) fn device(&self, id: &[u8; 16]) -> Tag {
        self.keyed(b'd', id)
    }

    pub(crate) fn owner(&self, id: &[u8; 16]) -> Tag {
        self.keyed(b'o', id)
    }

    pub(crate) fn group(&self, id: &[u8; 16]) -> [u8; 16] {
        self.keyed(b'g', id)
    }

    pub(crate) fn idempotency(&self, key: &[u8; 16]) -> [u8; 32] {
        self.keyed(b'i', key)
    }

    /// Which devices, in which order.
    pub(crate) fn recipients(&self, tags: &[Tag]) -> [u8; 32] {
        self.keyed(b'r', &tags.concat())
    }

    /// Seals `plain` for `place` (its key in the store): it opens nowhere else.
    pub(crate) fn seal(&self, place: &[u8], plain: &[u8]) -> Result<Vec<u8>, MailboxError> {
        let mut nonce = [0; NONCE_LEN];
        rand::fill(&mut nonce).map_err(|_| MailboxError::Unavailable)?;
        let mut out = Vec::with_capacity(NONCE_LEN + plain.len() + 16);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(plain);
        let tag = self
            .seal
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(place),
                out.get_mut(NONCE_LEN..).ok_or(MailboxError::Unavailable)?,
            )
            .map_err(|_| MailboxError::Unavailable)?;
        out.extend_from_slice(tag.as_ref());
        Ok(out)
    }

    pub(crate) fn open(&self, place: &[u8], sealed: &[u8]) -> Result<Vec<u8>, MailboxError> {
        let (nonce, sealed) = sealed
            .split_first_chunk::<NONCE_LEN>()
            .ok_or(MailboxError::Unavailable)?;
        let mut out = sealed.to_vec();
        let len = self
            .seal
            .open_in_place(
                Nonce::assume_unique_for_key(*nonce),
                Aad::from(place),
                &mut out,
            )
            .map_err(|_| MailboxError::Unavailable)?
            .len();
        out.truncate(len);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_value_opens_in_its_place_only() {
        let s = Secrets::new(&[1; 32]).unwrap();
        let sealed = s.seal(b"here", b"text").unwrap();
        assert!(!sealed.windows(4).any(|w| w == b"text"));
        assert_eq!(s.open(b"here", &sealed).unwrap(), b"text");
        assert!(s.open(b"there", &sealed).is_err());
        assert!(
            Secrets::new(&[2; 32])
                .unwrap()
                .open(b"here", &sealed)
                .is_err()
        );
        assert!(s.open(b"here", &sealed[..5]).is_err());
    }
}
