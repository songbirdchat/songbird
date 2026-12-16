//! Anonymous tokens on the device (PROTOCOL §14.4, D-0128, D-0130), carried over from the NSH
//! app's `backend/plans.rs` and `backend/backup.rs`.
//!
//! - **The token key** is checked before any token is asked for under it: a release build trusts
//!   only the keys it ships ([`SHIPPED_TOKEN_KEYS`], filled at release from the deployment's
//!   `[api.tokens]`, D-0134); a development build without shipped keys pins the first key it
//!   sees and refuses any other. A server can't hand one user a key of their own and recognise
//!   their tokens.
//! - **Vault passes** (D-0130) are asked of `api` as this account's main phone, **blinded**, so
//!   the vault that later takes them never learns the account. Day passes are fetched days ahead
//!   and kept, so the server can't pair the account's signed request with the vault's write by
//!   time (D-0134).

use std::collections::BTreeMap;

use serde_json::Value;
use songbird_tokens::token::{self, Info, IssueResponse, Kind};

use crate::actor::Actor;
use crate::core::CoreError;
use crate::kv;
use crate::net::{Api, CoreNet};
use crate::wire;

/// The token keys this build trusts: `(key ID, public key hex)`. Empty in development builds,
/// which pin the first key they see instead.
pub(crate) const SHIPPED_TOKEN_KEYS: &[(u8, &str)] = &[];

/// Day passes kept ahead (issuance allows today and six more).
const PASS_DAYS: u32 = 7;
/// Fewer kept than this and more are fetched.
const PASSES_LOW: usize = 3;

fn refused(said: &str) -> CoreError {
    CoreError::Refused(said.to_owned())
}

/// `GET /v1/tokens/keys`'s current key: `(id, public key)`.
fn parse_keys(v: &Value) -> Option<(u8, [u8; 32])> {
    let id = u8::try_from(v["current"].as_u64()?).ok()?;
    let pk = v["keys"]
        .as_array()?
        .iter()
        .find(|k| k["id"].as_u64() == Some(u64::from(id)))?["public"]
        .as_str()
        .and_then(wire::unhex_array)?;
    Some((id, pk))
}

/// Whether `(id, pk)` may be used: shipped with the build, or (a development build with none
/// shipped) the one `pin` holds, pinned now if it holds none. Answers the pin to keep.
fn trust(
    shipped: &[(u8, &str)],
    development: bool,
    pin: Option<(u8, String)>,
    id: u8,
    pk: &[u8; 32],
) -> Result<Option<(u8, String)>, CoreError> {
    let refusal = || {
        refused(
            "The server offered a token key this app doesn't trust. Songbird refused it to keep your payment private.",
        )
    };
    if !shipped.is_empty() {
        return shipped
            .iter()
            .any(|(i, h)| *i == id && wire::unhex(h).as_deref() == Some(pk.as_slice()))
            .then_some(None)
            .ok_or_else(refusal);
    }
    if !development {
        return Err(refused(
            "This build has no token keys, so plans can't be used.",
        ));
    }
    match pin {
        Some((i, h)) if i == id && wire::unhex(&h).as_deref() == Some(pk.as_slice()) => Ok(None),
        Some(_) => Err(refusal()),
        None => Ok(Some((id, wire::hex(pk)))),
    }
}

/// The current token key, checked by [`trust`] (and pinned on first use in development).
///
/// # Errors
/// The server's answer, or a key this build refuses.
pub(crate) async fn pinned_key(api: &Api, actor: &Actor) -> Result<(u8, [u8; 32]), CoreError> {
    let r = api
        .unsigned("GET", "/v1/tokens/keys", None, crate::net::api_deadline(0))
        .await
        .map_err(|_| CoreError::Messenger(songbird_app_core::Error::Network))?;
    if r.status != 200 {
        return Err(CoreError::Messenger(songbird_app_core::Error::Server(
            r.status,
        )));
    }
    let v: Value = serde_json::from_slice(&r.body)
        .map_err(|_| refused("The server's token keys are malformed."))?;
    let (id, pk) =
        parse_keys(&v).ok_or_else(|| refused("The server's token keys are malformed."))?;
    let pin = actor
        .with(|m| kv::get::<(u8, String)>(&m.store, kv::key::TOKEN_PIN))
        .await?;
    if let Some(new) = trust(SHIPPED_TOKEN_KEYS, cfg!(debug_assertions), pin, id, &pk)? {
        actor
            .with(move |m| kv::put(&m.store, kv::key::TOKEN_PIN, &new))
            .await??;
    }
    Ok((id, pk))
}

/// This account's level today: 1 for Plus, 0 for Free (or when it can't be read).
pub(crate) async fn level(net: &CoreNet) -> u8 {
    match net.signed("GET", "/v1/entitlements", None).await {
        Ok(r) if r.status == 200 => serde_json::from_slice::<Value>(&r.body)
            .ok()
            .filter(|v| v["level"].as_str() == Some("plus"))
            .map_or(0, |_| 1),
        _ => 0,
    }
}

/// One vault token of `kind` for `period`, at `level`, blinded: `POST /v1/vault/tokens` signs
/// what it can't read, and the token is finished here against the pinned key.
///
/// # Errors
/// The server's refusal (429 throttled), or a token that doesn't verify.
pub(crate) async fn vault_token(
    net: &CoreNet,
    actor: &Actor,
    kind: Kind,
    level: u8,
    period: u32,
) -> Result<Value, CoreError> {
    let (id, pk) = pinned_key(net.api(), actor).await?;
    let (pending, req) = token::request(
        id,
        Info {
            kind,
            level,
            period,
        },
        1,
    )
    .map_err(|_| refused("Couldn't prepare a backup pass."))?;
    let body = serde_json::to_vec(&req).map_err(|_| refused("Couldn't prepare a backup pass."))?;
    let r = net
        .signed("POST", "/v1/vault/tokens", Some(body))
        .await
        .map_err(|_| CoreError::Messenger(songbird_app_core::Error::Network))?;
    if r.status != 200 {
        return Err(CoreError::Messenger(songbird_app_core::Error::Server(
            r.status,
        )));
    }
    let resp: IssueResponse = serde_json::from_slice(&r.body)
        .map_err(|_| refused("The server's backup pass is malformed."))?;
    let t = pending
        .finish(&pk, &resp)
        .map_err(|_| refused("The server's backup pass didn't verify."))?
        .pop()
        .ok_or_else(|| refused("The server sent no backup pass."))?;
    serde_json::to_value(t).map_err(|_| refused("Couldn't keep a backup pass."))
}

/// The day passes kept ahead, by UTC day.
async fn kept_passes(actor: &Actor) -> BTreeMap<u32, Value> {
    actor
        .with(|m| kv::get_or_default(&m.store, kv::key::VAULT_PASSES))
        .await
        .unwrap_or_default()
}

async fn keep_passes(actor: &Actor, passes: BTreeMap<u32, Value>) {
    let _ = actor
        .with(move |m| kv::put(&m.store, kv::key::VAULT_PASSES, &passes))
        .await;
}

/// Tops up the day passes kept ahead (at start and after a backup, never inside one).
///
/// # Errors
/// [`vault_token`]'s.
pub(crate) async fn prefetch_passes(net: &CoreNet, actor: &Actor) -> Result<(), CoreError> {
    let today = songbird_backup_storage::vault::today();
    let mut kept = kept_passes(actor).await;
    kept.retain(|d, _| *d > today);
    if kept.len() >= PASSES_LOW {
        keep_passes(actor, kept).await;
        return Ok(());
    }
    let level = level(net).await;
    for day in today + 1..today + PASS_DAYS {
        if let std::collections::btree_map::Entry::Vacant(e) = kept.entry(day) {
            e.insert(vault_token(net, actor, Kind::VaultDay, level, day).await?);
        }
    }
    keep_passes(actor, kept).await;
    Ok(())
}

/// A day pass for `day`: a kept one, or (none kept: a first backup, a long gap) one fetched
/// now, the one case where the request and the write are close together.
pub(crate) async fn day_pass(net: &CoreNet, actor: &Actor, day: u32) -> Result<Value, CoreError> {
    let mut kept = kept_passes(actor).await;
    kept.retain(|d, _| *d >= day);
    if let Some(p) = kept.remove(&day) {
        keep_passes(actor, kept).await;
        return Ok(p);
    }
    let level = level(net).await;
    vault_token(net, actor, Kind::VaultDay, level, day).await
}

/// A vault creation token for this 180-day window.
pub(crate) async fn creation_token(net: &CoreNet, actor: &Actor) -> Result<Value, CoreError> {
    vault_token(
        net,
        actor,
        Kind::VaultCreate,
        0,
        songbird_backup_storage::vault::today() / 180,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_development_build_pins_the_first_key_and_refuses_another() {
        let pk = [7u8; 32];
        let pinned = trust(&[], true, None, 1, &pk).unwrap();
        assert_eq!(pinned, Some((1, wire::hex(&pk))));
        assert_eq!(trust(&[], true, pinned.clone(), 1, &pk).unwrap(), None);
        assert!(trust(&[], true, pinned.clone(), 1, &[8; 32]).is_err());
        assert!(trust(&[], true, pinned, 2, &pk).is_err());
    }

    #[test]
    fn a_release_build_trusts_only_the_keys_it_ships() {
        let pk = [7u8; 32];
        let hex = wire::hex(&pk);
        let shipped = [(1u8, hex.as_str())];
        assert_eq!(trust(&shipped, false, None, 1, &pk).unwrap(), None);
        assert!(trust(&shipped, false, None, 1, &[8; 32]).is_err());
        assert!(
            trust(&[], false, None, 1, &pk).is_err(),
            "no keys, no plans"
        );
    }

    #[test]
    fn the_current_key_is_read_strictly() {
        let v = serde_json::json!({"current": 2, "keys": [
            {"id": 1, "public": wire::hex(&[1; 32])},
            {"id": 2, "public": wire::hex(&[2; 32])},
        ]});
        assert_eq!(parse_keys(&v), Some((2, [2; 32])));
        assert_eq!(
            parse_keys(&serde_json::json!({"current": 3, "keys": []})),
            None
        );
    }
}
