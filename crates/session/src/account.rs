//! Creating an account (PROTOCOL §4.1): a challenge, its proof of work on a blocking thread, two
//! new Ed25519 keys (the account's identity and this device's authentication key) and, when the
//! server asks for one, an invite code. Both keys stay on this device. Carried over from the NSH
//! app's `backend::register`.

use std::time::Duration;

use serde_json::Value;
use zeroize::Zeroizing;

use crate::http::HttpError;
use crate::net::{Api, api_deadline};
use crate::wire;

/// A new account, as the server created it.
pub(crate) struct Registered {
    /// The account.
    pub account: [u8; 16],
    /// This device.
    pub device: [u8; 16],
    /// The account identity key's seed: it signs the device list (this is the primary).
    pub identity_seed: Zeroizing<[u8; 32]>,
    /// This device's authentication key's seed.
    pub device_seed: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for Registered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registered").finish_non_exhaustive()
    }
}

/// Why an account couldn't be created.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RegisterError {
    /// The server couldn't be reached.
    #[error("{0}")]
    Network(#[from] HttpError),
    /// The server refused, with its status and the reason it gave (`invite`, `challenge`…).
    #[error("the server refused ({status}{})", reason.as_deref().map(|r| format!(", {r}")).unwrap_or_default())]
    Refused {
        /// The status.
        status: u16,
        /// The server's `error` word, if any.
        reason: Option<String>,
    },
    /// The invite code isn't in the server's format.
    #[error("the invite code isn't in the right format")]
    Invite,
    /// The server's answer (the challenge, the new ids) made no sense.
    #[error("the server's answer made no sense")]
    Malformed,
}

/// The `error` word of a refusal.
fn reason(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<Value>(body)
        .ok()?
        .get("error")?
        .as_str()
        .map(str::to_owned)
}

/// How long solving the proof of work may take before the sign-up gives up.
const SOLVE_LIMIT: Duration = Duration::from_secs(300);

/// Creates an account on `api`'s server, with `invite` when the server is invite-only.
///
/// # Errors
/// [`RegisterError`].
pub(crate) async fn register(api: &Api, invite: Option<&str>) -> Result<Registered, RegisterError> {
    let server_name = api.endpoint().api_name.clone();
    let r = api
        .unsigned("POST", "/v1/registration/challenge", None, api_deadline(0))
        .await?;
    if r.status != 200 {
        return Err(RegisterError::Refused {
            status: r.status,
            reason: reason(&r.body),
        });
    }
    let challenge = r.body;
    let bytes = challenge.clone();
    let solved = tokio::time::timeout(
        SOLVE_LIMIT,
        tokio::task::spawn_blocking(move || {
            let c = songbird_pow::decode(&bytes).ok()?;
            songbird_pow::solve(&c).ok().flatten()
        }),
    )
    .await
    .map_err(|_| RegisterError::Network(HttpError::Timeout))?
    .map_err(|_| RegisterError::Malformed)?
    .ok_or(RegisterError::Malformed)?;

    let identity_seed = Zeroizing::new(wire::random::<32>());
    let device_seed = Zeroizing::new(wire::random::<32>());
    let body = wire::registration(
        &server_name,
        &challenge,
        solved,
        invite,
        &identity_seed,
        &device_seed,
    )
    .map_err(|e| match e {
        wire::BuildError::Invite => RegisterError::Invite,
        _ => RegisterError::Malformed,
    })?;
    let r = api
        .unsigned(
            "POST",
            "/v1/registration",
            Some(("application/octet-stream", body)),
            api_deadline(0),
        )
        .await?;
    if !(200..300).contains(&r.status) {
        return Err(RegisterError::Refused {
            status: r.status,
            reason: reason(&r.body),
        });
    }
    let v: Value = serde_json::from_slice(&r.body).map_err(|_| RegisterError::Malformed)?;
    let id = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .and_then(wire::unhex_array::<16>)
            .ok_or(RegisterError::Malformed)
    };
    Ok(Registered {
        account: id("account")?,
        device: id("device")?,
        identity_seed,
        device_seed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_carry_the_servers_word() {
        assert_eq!(reason(br#"{"error":"invite"}"#).as_deref(), Some("invite"));
        assert_eq!(reason(b"nope"), None);
        let e = RegisterError::Refused {
            status: 403,
            reason: Some("invite".into()),
        };
        assert_eq!(e.to_string(), "the server refused (403, invite)");
    }
}
