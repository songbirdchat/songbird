use aws_lc_rs::{digest, hkdf, hmac};

pub(super) fn derive(secret: &[u8; 32], label: &[u8]) -> Option<zeroize::Zeroizing<[u8; 32]>> {
    let mut key = zeroize::Zeroizing::new([0; 32]);
    hkdf::Salt::new(hkdf::HKDF_SHA256, b"songbird.v1/groups")
        .extract(secret)
        .expand(&[label], hkdf::HKDF_SHA256)
        .ok()?
        .fill(key.as_mut())
        .ok()?;
    Some(key)
}

/// Proofs for one private Welcome addressed to one device.
#[derive(Debug, Clone, Default)]
pub struct AddProofs {
    /// Recipient access key.
    pub add_key: Option<[u8; 16]>,
    /// Optional parent approval over this exact Welcome.
    pub approval: Option<(u64, [u8; 64])>,
}

impl super::Groups {
    /// Derive the retry key from the Welcome domain, device and ciphertext hash.
    pub(super) fn idempotency_of(&self, kind: &[u8], group: &[u8; 16], data: &[u8]) -> [u8; 16] {
        let mut ctx = hmac::Context::with_key(&self.key);
        ctx.update(&[u8::try_from(kind.len()).unwrap_or(u8::MAX)]);
        ctx.update(kind);
        ctx.update(group);
        ctx.update(data);
        let tag = ctx.sign();
        let mut out = [0u8; 16];
        out.copy_from_slice(tag.as_ref().get(..16).unwrap_or(&[0; 16]));
        out
    }
}

pub(super) fn sha256(b: &[u8]) -> [u8; 32] {
    let d = digest::digest(&digest::SHA256, b);
    let mut out = [0u8; 32];
    out.copy_from_slice(d.as_ref());
    out
}
