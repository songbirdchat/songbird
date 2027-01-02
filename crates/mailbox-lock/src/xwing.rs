//! X-Wing (draft-connolly-cfrg-xwing-kem-06): ML-KEM-768 and X25519 together, so a message stays
//! locked unless both are broken. The same construction as `crates/app-core/src/mls/crypto.rs`;
//! checked against the independent `x-wing` crate.

use aws_lc_rs::agreement::{PrivateKey, UnparsedPublicKey, X25519, agree};
use aws_lc_rs::kem::{Ciphertext, DecapsulationKey, EncapsulationKey, ML_KEM_768};
use aws_lc_rs::{digest, rand};
use zeroize::Zeroizing;

/// A public key: ML-KEM-768, then X25519.
pub const PUBLIC: usize = 1184 + 32;
/// A ciphertext: ML-KEM-768, then the sender's X25519 key.
pub const CIPHERTEXT: usize = 1088 + 32;

const ML_KEM_PUBLIC: usize = 1184;
const ML_KEM_CIPHERTEXT: usize = 1088;
const LABEL: &[u8] = b"\\.//^\\";

/// A key was not one, or the library failed. Says nothing else: it is about key material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("key operation failed")]
pub struct Failed;

fn failed<E>(_: E) -> Failed {
    Failed
}

fn private(sk: &[u8]) -> Result<PrivateKey, Failed> {
    PrivateKey::from_private_key(&X25519, sk).map_err(failed)
}

fn public(sk: &PrivateKey) -> Result<[u8; 32], Failed> {
    let p = sk.compute_public_key().map_err(failed)?;
    p.as_ref().try_into().map_err(failed)
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "signature required by AWS-LC agreement callbacks"
)]
fn combine(
    ml_kem: &[u8],
    x25519: &[u8],
    ct_x: &[u8],
    pk_x: &[u8],
) -> Result<Zeroizing<[u8; 32]>, Failed> {
    let mut c = digest::Context::new(&digest::SHA3_256);
    for part in [ml_kem, x25519, ct_x, pk_x, LABEL] {
        c.update(part);
    }
    let mut out = Zeroizing::new([0; 32]);
    out.copy_from_slice(c.finish().as_ref());
    Ok(out)
}

/// A shared secret for the holder of `pk`, and what they need to work it out.
///
/// # Errors
/// [`Failed`]: `pk` is no honest X-Wing key.
pub fn encapsulate(pk: &[u8]) -> Result<(Vec<u8>, Zeroizing<[u8; 32]>), Failed> {
    if !songbird_keys::kem::xwing_public_key_ok(pk) {
        return Err(Failed);
    }
    let (pk_m, pk_x) = pk.split_at(ML_KEM_PUBLIC);
    let (ct_m, ss_m) = EncapsulationKey::new(&ML_KEM_768, pk_m)
        .map_err(failed)?
        .encapsulate()
        .map_err(failed)?;
    let mut once = Zeroizing::new([0; 32]);
    rand::fill(once.as_mut()).map_err(failed)?;
    let once = private(once.as_ref())?;
    let ct_x = public(&once)?;
    let ss = agree(
        &once,
        UnparsedPublicKey::new(&X25519, pk_x),
        Failed,
        |ss_x| combine(ss_m.as_ref(), ss_x, &ct_x, pk_x),
    )?;
    Ok(([ct_m.as_ref(), &ct_x].concat(), ss))
}

/// A private key. It never leaves the device.
#[derive(Clone)]
pub struct Secret {
    seed: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secret").finish_non_exhaustive()
    }
}

struct Expanded {
    dk_m: Zeroizing<Vec<u8>>,
    pk_m: Vec<u8>,
    sk_x: PrivateKey,
    pk_x: [u8; 32],
}

impl Secret {
    #[must_use]
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Self {
            seed: Zeroizing::new(*seed),
        }
    }
    /// A new one.
    ///
    /// # Errors
    /// [`Failed`]: no randomness.
    pub fn generate() -> Result<Self, Failed> {
        let mut seed = Zeroizing::new([0; 32]);
        rand::fill(seed.as_mut()).map_err(failed)?;
        Ok(Self { seed })
    }

    fn expand(&self) -> Result<Expanded, Failed> {
        let mut e = Zeroizing::new([0; 96]);
        songbird_aws_lc_ext::shake256(self.seed.as_ref(), e.as_mut()).map_err(failed)?;
        let (head, tail) = e.split_at(64);
        let head = Zeroizing::new(<[u8; 64]>::try_from(head).map_err(failed)?);
        let (dk, pk_m) = songbird_aws_lc_ext::ml_kem_768_from_seed(&head).map_err(failed)?;
        let sk_x = private(tail)?;
        Ok(Expanded {
            dk_m: Zeroizing::new(dk),
            pk_m,
            pk_x: public(&sk_x)?,
            sk_x,
        })
    }

    /// The public key.
    ///
    /// # Errors
    /// [`Failed`]: the library failed.
    pub fn public(&self) -> Result<Vec<u8>, Failed> {
        let e = self.expand()?;
        Ok([e.pk_m.as_slice(), &e.pk_x].concat())
    }

    /// The shared secret in `ct`.
    ///
    /// # Errors
    /// [`Failed`]: `ct` is malformed. A ciphertext for another key gives another secret.
    pub fn decapsulate(&self, ct: &[u8]) -> Result<Zeroizing<[u8; 32]>, Failed> {
        if ct.len() != CIPHERTEXT {
            return Err(Failed);
        }
        let e = self.expand()?;
        let (ct_m, ct_x) = ct.split_at(ML_KEM_CIPHERTEXT);
        let ss_m = DecapsulationKey::new(&ML_KEM_768, &e.dk_m)
            .map_err(failed)?
            .decapsulate(Ciphertext::from(ct_m))
            .map_err(failed)?;
        agree(
            &e.sk_x,
            UnparsedPublicKey::new(&X25519, ct_x),
            Failed,
            |ss_x| combine(ss_m.as_ref(), ss_x, ct_x, &e.pk_x),
        )
    }
}
