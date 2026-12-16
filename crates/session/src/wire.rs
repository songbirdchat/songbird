//! The bytes the backend expects, built with the backend's own crates (`songbird-proto`,
//! `songbird-pow`), so the core and the server can never disagree. Carried over from the NSH
//! app's `backend/wire.rs`.

use aws_lc_rs::digest;
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
use songbird_proto::registration::{self, DEVICE_CONTEXT, IDENTITY_CONTEXT, RegisterRequest};

/// The api's request-signing domain (`services/api/src/auth.rs`).
const API_DOMAIN: &[u8] = b"songbird-api-v1\0";

/// Lowercase hex, as the api checks it.
#[must_use]
pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        for nibble in [b >> 4, b & 15] {
            if let Some(&d) = DIGITS.get(usize::from(nibble)) {
                s.push(char::from(d));
            }
        }
    }
    s
}

/// Bytes from hex (either case); `None` on anything else.
#[must_use]
pub(crate) fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// `N` bytes of hex, exactly.
#[must_use]
pub(crate) fn unhex_array<const N: usize>(s: &str) -> Option<[u8; N]> {
    unhex(s)?.try_into().ok()
}

/// `N` random bytes from the system's source. Without one nothing is safe to sign or seal, so
/// this stops the process rather than return predictable bytes.
#[must_use]
pub(crate) fn random<const N: usize>() -> [u8; N] {
    match aws_lc_rs::rand::generate::<[u8; N]>(&SystemRandom::new()) {
        Ok(bytes) => bytes.expose(),
        Err(_) => std::process::abort(),
    }
}

/// An Ed25519 key from its 32-byte seed.
#[must_use]
pub(crate) fn ed25519(seed: &[u8; 32]) -> Option<Ed25519KeyPair> {
    Ed25519KeyPair::from_seed_unchecked(seed).ok()
}

/// A key's 32-byte public half.
pub(crate) fn public(key: &Ed25519KeyPair) -> Option<[u8; 32]> {
    key.public_key().as_ref().try_into().ok()
}

fn sha256(body: &[u8]) -> [u8; 32] {
    let d = digest::digest(&digest::SHA256, body);
    let mut out = [0u8; 32];
    out.copy_from_slice(d.as_ref());
    out
}

/// The transcript a signed api request covers (`services/api/src/auth.rs`).
fn api_transcript(
    server_name: &str,
    method: &str,
    path: &str,
    ts_ms: u64,
    nonce: &[u8; 16],
    device: &[u8; 16],
    body_sha256: &[u8; 32],
) -> Vec<u8> {
    let mut t = Vec::with_capacity(API_DOMAIN.len() + server_name.len() + path.len() + 96);
    t.extend_from_slice(API_DOMAIN);
    t.extend_from_slice(server_name.as_bytes());
    t.push(0);
    t.extend_from_slice(method.as_bytes());
    t.push(0);
    t.extend_from_slice(path.as_bytes());
    t.push(0);
    t.extend_from_slice(&ts_ms.to_be_bytes());
    t.extend_from_slice(nonce);
    t.extend_from_slice(device);
    t.extend_from_slice(body_sha256);
    t
}

/// The `authorization` header and, for a body, the `x-songbird-content-sha256` header of a
/// request signed by this device.
#[must_use]
pub(crate) fn sign_request(
    key: &Ed25519KeyPair,
    device: &[u8; 16],
    server_name: &str,
    method: &str,
    path: &str,
    ts_ms: u64,
    body: Option<&[u8]>,
) -> (String, Option<String>) {
    let nonce: [u8; 16] = random();
    let hash = body.map(sha256);
    let t = api_transcript(
        server_name,
        method,
        path,
        ts_ms,
        &nonce,
        device,
        &hash.unwrap_or([0; 32]),
    );
    let sig = key.sign(&t);
    let header = format!(
        "Songbird {}.{}.{}.{}",
        hex(device),
        ts_ms,
        hex(&nonce),
        hex(sig.as_ref())
    );
    (header, hash.map(|h| hex(&h)))
}

/// Why a registration request could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuildError {
    /// The challenge is not one.
    Challenge,
    /// The invite code is not in the server's format.
    Invite,
    /// The server name is not one the transcript takes.
    ServerName,
    /// A key could not be made from its seed.
    Keys,
}

/// The registration request for `challenge` (with its proof-of-work `solutions`), signed by
/// both new keys (`crates/proto/src/registration.rs`).
pub(crate) fn registration(
    server_name: &str,
    challenge: &[u8],
    solutions: Vec<u32>,
    invite: Option<&str>,
    identity_seed: &[u8; 32],
    device_seed: &[u8; 32],
) -> Result<Vec<u8>, BuildError> {
    let challenge: [u8; songbird_pow::CHALLENGE_LEN] =
        challenge.try_into().map_err(|_| BuildError::Challenge)?;
    let invite = match invite.map(str::trim).filter(|s| !s.is_empty()) {
        Some(text) => Some(registration::invite::parse(text).ok_or(BuildError::Invite)?),
        None => None,
    };
    let identity = ed25519(identity_seed).ok_or(BuildError::Keys)?;
    let device = ed25519(device_seed).ok_or(BuildError::Keys)?;
    let identity_key = public(&identity).ok_or(BuildError::Keys)?;
    let auth_key = public(&device).ok_or(BuildError::Keys)?;
    let signed = |context| {
        registration::transcript(context, server_name, &challenge, &identity_key, &auth_key)
            .map_err(|_| BuildError::ServerName)
    };
    let identity_sig: [u8; 64] = identity
        .sign(&signed(IDENTITY_CONTEXT)?)
        .as_ref()
        .try_into()
        .map_err(|_| BuildError::Keys)?;
    let auth_sig: [u8; 64] = device
        .sign(&signed(DEVICE_CONTEXT)?)
        .as_ref()
        .try_into()
        .map_err(|_| BuildError::Keys)?;
    Ok(RegisterRequest {
        challenge,
        solutions,
        invite,
        identity_key,
        auth_key,
        identity_sig,
        auth_sig,
    }
    .encode())
}

/// Milliseconds since the Unix epoch (0 before it, which a working clock never is).
#[must_use]
pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips() {
        assert_eq!(hex(&[0, 0xab, 0x10]), "00ab10");
        assert_eq!(unhex("00AB10"), Some(vec![0, 0xab, 0x10]));
        assert_eq!(unhex("0"), None);
        assert_eq!(unhex("zz"), None);
        assert_eq!(unhex_array::<2>("0102"), Some([1, 2]));
        assert_eq!(unhex_array::<2>("010203"), None);
    }

    #[test]
    fn transcript_matches_the_api_layout() {
        let t = api_transcript(
            "api.localhost",
            "GET",
            "/v1/devices",
            7,
            &random(),
            &random(),
            &[0; 32],
        );
        assert!(t.starts_with(b"songbird-api-v1\0api.localhost\0GET\0/v1/devices\0"));
        assert_eq!(t.len(), 16 + 13 + 1 + 3 + 1 + 11 + 1 + 8 + 16 + 16 + 32);
    }

    #[test]
    fn signatures_verify_with_the_public_key() {
        let key = ed25519(&random()).unwrap();
        let device: [u8; 16] = random();
        let (auth, digest) = sign_request(
            &key,
            &device,
            "api.localhost",
            "PUT",
            "/v1/x",
            1,
            Some(b"{}"),
        );
        assert_eq!(digest.unwrap().len(), 64);
        let parts: Vec<&str> = auth.trim_start_matches("Songbird ").split('.').collect();
        assert_eq!(parts.len(), 4);
        let nonce: [u8; 16] = unhex_array(parts[2]).unwrap();
        let t = api_transcript(
            "api.localhost",
            "PUT",
            "/v1/x",
            1,
            &nonce,
            &device,
            &sha256(b"{}"),
        );
        aws_lc_rs::signature::UnparsedPublicKey::new(
            &aws_lc_rs::signature::ED25519,
            public(&key).unwrap(),
        )
        .verify(&t, &unhex(parts[3]).unwrap())
        .unwrap();
    }

    #[test]
    fn a_malformed_invite_is_refused_before_anything_is_sent() {
        let c = [0u8; songbird_pow::CHALLENGE_LEN];
        assert_eq!(
            registration(
                "api.localhost",
                &c,
                vec![],
                Some("ABCD"),
                &[1; 32],
                &[2; 32]
            ),
            Err(BuildError::Invite)
        );
        assert_eq!(
            registration("api.localhost", &[0; 3], vec![], None, &[1; 32], &[2; 32]),
            Err(BuildError::Challenge)
        );
    }
}
