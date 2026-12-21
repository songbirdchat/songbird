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

/// What a group add may need to carry: the `Group-Add-Access-Key` header (the XOR of
/// the access keys of every added account that takes adds from contacts only) and the
/// `Group-Add-Approval` header (a parent's approvals for supervised children:
/// comma-separated hex of `expires_s u64 | signature [64]`, at most 8).
#[derive(Debug, Clone, Default)]
pub struct AddProofs {
    /// The combined access key.
    pub add_key: Option<[u8; 16]>,
    /// Approvals: expiry and signature.
    pub approvals: Vec<(u64, [u8; 64])>,
}

impl AddProofs {
    /// Parses the approvals header (malformed entries are ignored: they approve nothing).
    #[must_use]
    pub fn approvals_from(header: Option<&str>) -> Vec<(u64, [u8; 64])> {
        header
            .map(|h| {
                h.split(',')
                    .take(8)
                    .filter_map(|x| hex::decode(x.trim()).ok())
                    .filter_map(|b| songbird_proto::supervision::split_approval(&b).ok())
                    .collect()
            })
            .unwrap_or_default()
    }
}
impl super::Groups {
    /// A fan-out key only servers can derive: HMAC over a length-framed kind, the group and
    /// `data` (the epoch for commits and Welcomes, the message's hash for proposals).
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
