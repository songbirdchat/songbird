//! Linking a device to the account, both sides (PROTOCOL §4.6), as the NSH app's
//! `backend/link.rs` does it. A desktop never registers: the phone links it, as WhatsApp does.
//!
//! **The new device** (desktop) opens a provisioning channel, draws an X25519 key and shows both
//! as a code, `SONGBIRD:LINK:<channel hex>:<key hex>` (upper case, so a QR code holds it in
//! alphanumeric mode). It waits for the sealed provisioning message, opens it, makes its own keys,
//! proves them (Ed25519 and `XEdDSA` over the transcript, and the confirmation tag under the key
//! only the main phone sent) and links; an account with a second factor asks for its PIN or one
//! of its passkeys first.
//!
//! **The main phone** reads the code, gets a link token, seals the provisioning message (the
//! account, its identity key, the token, the reserved device ID, a fresh confirmation key, the
//! server's name and the settings' storage key) to the new device's key, and waits for the new
//! device to appear, pending. It checks the confirmation tag (the server never saw that key, so
//! it can't slip in keys of its own) and signs a device list naming it.
//!
//! **Removing a device** signs a list without it. The storage key is rotated when the main phone
//! is left alone; with other devices still linked the key stays (the NSH app's).

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use songbird_keys::provisioning::{self, ProvisioningKey};
use songbird_keys::xeddsa::Signer;
use songbird_proto::devices::{
    Factor, LINK_AUTH_CONTEXT, LINK_IDENTITY_CONTEXT, LinkRequest, Provision, link_transcript,
};
use songbird_types::{AccountId, DeviceId};
use zeroize::Zeroizing;

use crate::answers::{self, explain, incomplete, ok_json};
use crate::core::{Account, Core, CoreError, Shared, item, keep_linked};
use crate::{kv, wire};

/// The scheme of a link code.
pub const LINK_SCHEME: &str = "SONGBIRD:LINK:";
/// The longest channel ID a link code carries, in bytes (as the provisioning parser accepts).
const MAX_CHANNEL: usize = 64;
/// Reads of the channel, each waiting up to the server's long poll (25 s): the channel's
/// ten-minute life.
const CHANNEL_READS: usize = 24;
/// How long one read of the channel may take (the server holds it up to 25 s).
const CHANNEL_READ: Duration = Duration::from_secs(40);
/// How often the main phone looks for the new device, and for how long (the channel's life).
const WATCH_EVERY: Duration = Duration::from_secs(5);
const WATCHES: usize = 120;

/// The code a new device shows.
#[must_use]
pub fn link_code(channel: &[u8], key: &[u8; 32]) -> String {
    format!(
        "{LINK_SCHEME}{}:{}",
        wire::hex(channel).to_uppercase(),
        wire::hex(key).to_uppercase()
    )
}

/// The channel and provisioning key in a link code; anything else is `None`.
#[must_use]
pub fn parse_link_code(text: &str) -> Option<(Vec<u8>, [u8; 32])> {
    let text = text.trim();
    let head = text.get(..LINK_SCHEME.len())?;
    if !head.eq_ignore_ascii_case(LINK_SCHEME) {
        return None;
    }
    let (channel, key) = text.get(LINK_SCHEME.len()..)?.split_once(':')?;
    let channel = wire::unhex(&channel.to_ascii_lowercase())
        .filter(|c| !c.is_empty() && c.len() <= MAX_CHANNEL)?;
    let key = wire::unhex_array::<32>(&key.to_ascii_lowercase())?;
    Some((channel, key))
}

// ---------------------------------------------------------------------- the new device

/// Where a link on this (new) device stands between calls.
pub(crate) enum Linking {
    /// The code is shown; the main phone hasn't sent its message yet.
    Waiting {
        channel: Vec<u8>,
        key: ProvisioningKey,
    },
    /// Dropping this sender interrupts the old code's long poll.
    Receiving {
        _cancel: tokio::sync::oneshot::Sender<()>,
    },
    /// The request is signed and its token unspent; the account's second factor is needed.
    Pending(Box<Pending>),
}

pub(crate) struct Pending {
    provision: Provision,
    auth_seed: Zeroizing<[u8; 32]>,
    identity_seed: Zeroizing<[u8; 32]>,
    request: LinkRequest,
}

/// Where linking stands on the new device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkStep {
    /// Linked: the account is this device's, its session open.
    Linked(Account),
    /// The account has a second factor: ask for its PIN ([`Core::link_with_pin`]) or one of its
    /// passkeys ([`Core::link_with_passkey`]).
    NeedsFactor,
    /// The PIN or passkey given wasn't right; ask again.
    WrongFactor,
}

/// What a passkey signs to approve exactly this link: its relying party and challenge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyChallenge {
    /// The relying party ID (the server's domain).
    pub rp_id: String,
    /// The challenge (32 bytes).
    pub challenge: Vec<u8>,
}

/// A passkey's assertion over a [`PasskeyChallenge`], as the platform's authenticator gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyAssertion {
    pub credential_id: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    pub client_data_json: Vec<u8>,
    pub signature: Vec<u8>,
}

/// The relying party for a server's passkeys: its domain (`api.example.org` → `example.org`).
fn rp_for(api_name: &str) -> String {
    let host = api_name.split(':').next().unwrap_or(api_name);
    match host.split_once('.') {
        Some((_, rest)) if rest.contains('.') => rest.to_owned(),
        _ => host.to_owned(),
    }
}

fn refused(said: &str) -> CoreError {
    CoreError::Refused(said.to_owned())
}

fn network() -> CoreError {
    CoreError::Messenger(songbird_app_core::Error::Network)
}

/// The link request for provisioning `p`, signed by the new keys.
fn link_request(
    p: &Provision,
    auth_seed: &[u8; 32],
    identity_seed: &[u8; 32],
    server: &str,
) -> Result<LinkRequest, CoreError> {
    let auth =
        wire::ed25519(auth_seed).ok_or_else(|| refused("This device couldn't make a key."))?;
    let ident = Signer::new(identity_seed);
    let mut identity_key = [0u8; 33];
    identity_key[0] = 0x05;
    identity_key[1..].copy_from_slice(&ident.public());
    let mut r = LinkRequest {
        token: p.token,
        device: p.device,
        auth_key: wire::public(&auth).ok_or_else(|| refused("This device couldn't make a key."))?,
        identity_key,
        auth_sig: [0; 64],
        identity_sig: [0; 64],
        confirm: [0; 32],
        factor: Factor::None,
    };
    let tr = |context: &[u8], r: &LinkRequest| {
        link_transcript(
            context,
            server,
            &r.token,
            &r.device,
            &r.auth_key,
            &r.identity_key,
        )
        .map_err(|_| refused("The server's name is too long."))
    };
    let sig = auth.sign(&tr(LINK_AUTH_CONTEXT, &r)?);
    r.auth_sig.copy_from_slice(sig.as_ref());
    r.identity_sig = ident.sign(&tr(LINK_IDENTITY_CONTEXT, &r)?, &wire::random());
    r.confirm = provisioning::confirm_tag(&p.confirm_key, &tr(LINK_IDENTITY_CONTEXT, &r)?);
    Ok(r)
}

/// Waits for the main phone's sealed message on `channel` (up to its ten-minute life) and opens
/// it with this device's provisioning key.
async fn receive(
    api: &crate::net::Api,
    channel: &[u8],
    key: &ProvisioningKey,
) -> Result<Vec<u8>, CoreError> {
    let path = format!("/v1/provisioning/{}", wire::hex(channel));
    for _ in 0..CHANNEL_READS {
        let r = api
            .unsigned("GET", &path, None, CHANNEL_READ)
            .await
            .map_err(|_| network())?;
        match r.status {
            200 => {
                return provisioning::open(key, &r.body)
                    .map_err(|_| refused("The message from your phone didn't open."));
            }
            204 => {}
            _ => return Err(explain(r.status, &r.body)),
        }
    }
    Err(refused("The code expired. Show a new one."))
}

/// Sends the link request; links this device when the server takes it.
async fn submit(shared: &Arc<Shared>, pending: Pending) -> Result<LinkStep, CoreError> {
    let api = shared.unsigned_api()?;
    let body = pending.request.encode();
    let r = api
        .unsigned(
            "POST",
            "/v1/devices/link",
            Some(("application/octet-stream", body)),
            crate::net::api_deadline(0),
        )
        .await
        .map_err(|_| network())?;
    if r.status == 403 && r.body.windows(6).any(|w| w == b"factor") {
        let step = if matches!(pending.request.factor, Factor::None) {
            LinkStep::NeedsFactor
        } else {
            LinkStep::WrongFactor
        };
        *shared.linking.lock().await = Some(Linking::Pending(Box::new(pending)));
        return Ok(step);
    }
    ok_json(&r)?;
    let account = Account {
        id: *pending.provision.account.as_bytes(),
        device: *pending.provision.device.as_bytes(),
    };
    keep_linked(
        shared,
        account,
        &pending.auth_seed,
        &pending.identity_seed,
        pending.provision.storage_key,
    )
    .await?;
    Ok(LinkStep::Linked(account))
}

/// A device as `GET /v1/devices` lists it.
#[derive(Debug, Clone)]
struct Listed {
    device: [u8; 16],
    auth_key: [u8; 32],
    identity_key: [u8; 33],
    primary: bool,
    pending: bool,
    confirm: Option<[u8; 32]>,
}

async fn listed(net: &crate::net::CoreNet) -> Result<Vec<Listed>, CoreError> {
    use songbird_app_core::messenger::Net as _;
    let (status, body) = net
        .compact_read(songbird_proto::compact::Read::Devices, Vec::new())
        .await?;
    if status != 200 {
        let songbird_app_core::compact::ReadBody::Json(b) = body else {
            return Err(incomplete());
        };
        return Err(explain(status, &b));
    }
    Ok(body
        .devices()?
        .devices
        .into_iter()
        .filter_map(|d| {
            Some(Listed {
                device: d.device.try_into().ok()?,
                auth_key: d.auth_key.try_into().ok()?,
                identity_key: d.identity_key?.try_into().ok()?,
                primary: d.primary,
                pending: d.pending,
                confirm: d.confirm.and_then(|v| v.try_into().ok()),
            })
        })
        .collect())
}

/// One of the account's devices, as the Linked devices screen shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: [u8; 16],
    /// The name this device gave it, or what it is ("This device", "Main phone", …).
    pub name: String,
    pub primary: bool,
    pub this_device: bool,
    /// Linked but not yet named in the main phone's list.
    pub pending: bool,
}

/// The longest device name.
pub const MAX_DEVICE_NAME_CHARS: usize = 40;

impl Core {
    /// Whether this device is the account's main phone (it holds the account identity and signs
    /// the device list); `false` on a linked device or with no account.
    #[must_use]
    pub fn is_main_device(&self) -> bool {
        self.shared()
            .vault()
            .is_some_and(|v| v.get(item::IDENTITY_SEED).is_some())
    }

    /// On a new device with no account: opens a provisioning channel and gives the code to show
    /// (as a QR code) for the main phone to read. Then [`Core::accept_link`].
    ///
    /// # Errors
    /// [`CoreError::Registered`] with an account; the server's or the network's.
    pub async fn link_code(&self) -> Result<String, CoreError> {
        let shared = self.shared_arc();
        self.handle()
            .spawn(async move {
                if !shared.ready() {
                    return Err(CoreError::NotReady);
                }
                let vault = shared.vault().ok_or(CoreError::NotReady)?;
                if vault.get(item::ACCOUNT).is_some() {
                    return Err(CoreError::Registered);
                }
                let api = shared.unsigned_api()?;
                let r = api
                    .unsigned(
                        "POST",
                        "/v1/provisioning",
                        None,
                        crate::net::api_deadline(0),
                    )
                    .await
                    .map_err(|_| network())?;
                let v = ok_json(&r)?;
                let channel = v
                    .get("channel")
                    .and_then(Value::as_str)
                    .and_then(wire::unhex)
                    .filter(|c| !c.is_empty() && c.len() <= MAX_CHANNEL)
                    .ok_or_else(incomplete)?;
                let key = ProvisioningKey::generate()
                    .map_err(|_| refused("This device couldn't make a key."))?;
                let code = link_code(&channel, &key.public());
                *shared.linking.lock().await = Some(Linking::Waiting { channel, key });
                Ok(code)
            })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))?
    }

    /// On the new device, after [`Core::link_code`]: waits for the main phone (up to the code's
    /// ten minutes), then links this device with keys of its own, or says the account's second
    /// factor is needed.
    ///
    /// # Errors
    /// No code shown; the code expired; the phone's message didn't open or names another
    /// server; the server's or the network's.
    pub async fn accept_link(&self) -> Result<LinkStep, CoreError> {
        let shared = self.shared_arc();
        self.handle()
            .spawn(async move {
                let _one = shared.registering.lock().await;
                let api = shared.unsigned_api()?;
                let (cancel, mut cancelled) = tokio::sync::oneshot::channel();
                let (channel, key) = {
                    let mut state = shared.linking.lock().await;
                    let Some(Linking::Waiting { channel, key }) = state.take() else {
                        return Err(CoreError::Invalid("show a link code first"));
                    };
                    *state = Some(Linking::Receiving { _cancel: cancel });
                    (channel, key)
                };
                let plain = tokio::select! {
                    biased;
                    _ = &mut cancelled => return Err(CoreError::Invalid("link cancelled")),
                    result = receive(&api, &channel, &key) => result,
                };
                // A new code may have replaced this one during the final read.
                // Never clear a newer attempt or submit the abandoned one.
                {
                    let mut state = shared.linking.lock().await;
                    if !matches!(*state, Some(Linking::Receiving { .. })) {
                        return Err(CoreError::Invalid("link cancelled"));
                    }
                    *state = None;
                }
                let plain = plain?;
                let p = Provision::decode(&plain)
                    .map_err(|_| refused("The message from your phone was damaged."))?;
                let server = shared.endpoint().api_name.clone();
                if p.server_name != server {
                    return Err(refused(
                        "Your phone uses another Songbird server. Check Server connection on both.",
                    ));
                }
                let auth_seed = Zeroizing::new(wire::random::<32>());
                let identity_seed = Zeroizing::new(wire::random::<32>());
                let request = link_request(&p, &auth_seed, &identity_seed, &server)?;
                submit(
                    &shared,
                    Pending {
                        provision: p,
                        auth_seed,
                        identity_seed,
                        request,
                    },
                )
                .await
            })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))?
    }

    /// Links with the account's two-step PIN (6 to 12 digits), after [`LinkStep::NeedsFactor`].
    ///
    /// # Errors
    /// No link waiting for a factor; the PIN's form; the server's or the network's.
    pub async fn link_with_pin(&self, pin: String) -> Result<LinkStep, CoreError> {
        if !(6..=12).contains(&pin.len()) || !pin.bytes().all(|b| b.is_ascii_digit()) {
            return Err(CoreError::Invalid("the PIN is 6 to 12 digits"));
        }
        self.with_factor(Factor::Pin(pin)).await
    }

    /// What one of the account's passkeys must sign to approve this link, after
    /// [`LinkStep::NeedsFactor`]: exactly this token, device and pair of keys.
    ///
    /// # Errors
    /// No link waiting for a factor.
    pub async fn link_passkey_challenge(&self) -> Result<PasskeyChallenge, CoreError> {
        let shared = self.shared_arc();
        let guard = shared.linking.lock().await;
        let Some(Linking::Pending(p)) = guard.as_ref() else {
            return Err(CoreError::Invalid("no link is waiting for a passkey"));
        };
        let server = &shared.endpoint().api_name;
        let r = &p.request;
        let t = link_transcript(
            LINK_IDENTITY_CONTEXT,
            server,
            &r.token,
            &r.device,
            &r.auth_key,
            &r.identity_key,
        )
        .map_err(|_| refused("The server's name is too long."))?;
        Ok(PasskeyChallenge {
            rp_id: rp_for(server),
            challenge: songbird_keys::webauthn::link_challenge(&t).to_vec(),
        })
    }

    /// Links with a passkey's assertion over [`Core::link_passkey_challenge`].
    ///
    /// # Errors
    /// No link waiting for a factor; the server's or the network's.
    pub async fn link_with_passkey(&self, a: PasskeyAssertion) -> Result<LinkStep, CoreError> {
        self.with_factor(Factor::Passkey {
            credential_id: a.credential_id,
            authenticator_data: a.authenticator_data,
            client_data_json: a.client_data_json,
            signature: a.signature,
        })
        .await
    }

    async fn with_factor(&self, factor: Factor) -> Result<LinkStep, CoreError> {
        let shared = self.shared_arc();
        self.handle()
            .spawn(async move {
                let _one = shared.registering.lock().await;
                let Some(Linking::Pending(mut p)) = shared.linking.lock().await.take() else {
                    return Err(CoreError::Invalid(
                        "no link is waiting for a PIN or passkey",
                    ));
                };
                p.request.factor = factor;
                submit(&shared, *p).await
            })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))?
    }

    /// Drops a link this device started (the code is no longer shown).
    pub async fn cancel_link(&self) {
        *self.shared().linking.lock().await = None;
    }

    // ------------------------------------------------------------------ the main phone

    /// On the main phone: links the device whose code `code` is, and waits (up to the code's
    /// ten minutes) for it to finish, checking its keys are the ones this phone's message asked
    /// for before naming it in the signed device list.
    ///
    /// # Errors
    /// Not a link code; not the main phone; the new device's keys don't match; it didn't finish
    /// in time; the server's or the network's.
    pub async fn link_device(&self, code: String) -> Result<(), CoreError> {
        let Some((channel, public)) = parse_link_code(&code) else {
            return Err(CoreError::Invalid("that isn't a Songbird link code"));
        };
        let s = self.session()?;
        let account = self.account().get().ok_or(CoreError::NoAccount)?;
        let identity = self
            .shared()
            .vault()
            .and_then(|v| v.get_array::<32>(item::IDENTITY_SEED))
            .ok_or_else(|| refused("Only your main phone can link devices."))?;
        let server = self.endpoint_name();
        let shared = self.shared_arc();
        self.handle()
            .spawn(async move {
                let identity_key =
                    wire::ed25519(&identity).ok_or(CoreError::Messenger(songbird_app_core::Error::Malformed))?;
                let identity_public = wire::public(&identity_key).ok_or_else(incomplete)?;
                // A link token and the device ID it reserves.
                let v = answers::json(&s.net, "POST", "/v1/devices/link-token", None).await?;
                let token = v.get("token")
                    .and_then(Value::as_str)
                    .and_then(wire::unhex_array::<32>)
                    .ok_or_else(incomplete)?;
                let device = v.get("device")
                    .and_then(Value::as_str)
                    .and_then(wire::unhex_array::<16>)
                    .ok_or_else(incomplete)?;
                let confirm_key = Zeroizing::new(wire::random::<32>());
                let message = Provision {
                    account: AccountId::from_bytes(account.id),
                    account_identity: identity_public,
                    token,
                    device: DeviceId::from_bytes(device),
                    confirm_key: *confirm_key,
                    server_name: server.clone(),
                    storage_key: s.records.storage_key(),
                };
                let plain = Zeroizing::new(
                    message
                        .encode()
                        .map_err(|_| refused("The link message couldn't be built."))?,
                );
                let sealed = provisioning::seal(&public, &plain)
                    .map_err(|_| CoreError::Invalid("that code's key isn't valid"))?;
                let path = format!("/v1/provisioning/{}", wire::hex(&channel));
                let r = answers::call(&s.net, "PUT", &path, Some(sealed)).await?;
                if !(200..300).contains(&r.status) {
                    return Err(explain(r.status, &r.body));
                }
                // The new device links within the channel's life: watch for it, pending.
                for _ in 0..WATCHES {
                    let devices = listed(&s.net).await?;
                    if let Some(new) = devices.iter().find(|d| d.device == device && d.pending) {
                        let transcript = link_transcript(
                            LINK_IDENTITY_CONTEXT,
                            &server,
                            &token,
                            &DeviceId::from_bytes(device),
                            &new.auth_key,
                            &new.identity_key,
                        )
                        .map_err(|_| refused("The server's name is too long."))?;
                        let honest = new.confirm.is_some_and(|tag| {
                            provisioning::confirm_ok(&confirm_key, &transcript, &tag)
                        });
                        if !honest {
                            return Err(refused(
                                "The new device's keys don't match what this phone sent. It was not linked.",
                            ));
                        }
                        let keep: HashSet<[u8; 16]> = devices
                            .iter()
                            .filter(|d| !d.pending || d.device == device)
                            .map(|d| d.device)
                            .collect();
                        sign_list(&s.actor, identity, keep).await?;
                        // Its chats and messages follow, from a few seconds on.
                        crate::history::send_after_link(shared, s, device);
                        return Ok(());
                    }
                    tokio::time::sleep(WATCH_EVERY).await;
                }
                Err(refused(
                    "The new device didn't finish linking. Show a new code and try again.",
                ))
            })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))?
    }

    /// The account's devices, this one first, named as this device named them.
    ///
    /// # Errors
    /// The server's or the network's.
    pub async fn devices(&self) -> Result<Vec<DeviceInfo>, CoreError> {
        let s = self.session()?;
        let me = self.account().get().ok_or(CoreError::NoAccount)?;
        let list = listed(&s.net).await?;
        let names: std::collections::HashMap<String, String> = s
            .actor
            .with(|m| kv::get_or_default(&m.store, kv::key::DEVICE_NAMES))
            .await?;
        let mut out: Vec<DeviceInfo> = list
            .into_iter()
            .map(|d| {
                let this_device = d.device == me.device;
                let name = names
                    .get(&wire::hex(&d.device))
                    .cloned()
                    // Else the name it gave itself in a call note, as "Move to…"
                    // lists it.
                    .or_else(|| {
                        (!this_device)
                            .then(|| s.calls.heard_name(d.device))
                            .flatten()
                    })
                    .unwrap_or_else(|| {
                        if this_device {
                            "This device".to_owned()
                        } else if d.primary {
                            "Main phone".to_owned()
                        } else {
                            format!("Linked device {}", &wire::hex(&d.device)[..6])
                        }
                    });
                DeviceInfo {
                    id: d.device,
                    name,
                    primary: d.primary,
                    this_device,
                    pending: d.pending,
                }
            })
            .collect();
        out.sort_by_key(|d| (!d.this_device, !d.primary));
        Ok(out)
    }

    /// Names one of the account's devices (a label on this device only).
    ///
    /// # Errors
    /// The name's length; the store's.
    pub async fn rename_device(&self, device: [u8; 16], name: String) -> Result<(), CoreError> {
        let name = name.trim().to_owned();
        if name.chars().count() > MAX_DEVICE_NAME_CHARS {
            return Err(CoreError::Invalid("that name is too long"));
        }
        let s = self.session()?;
        s.actor
            .with(move |m| {
                let mut names: std::collections::HashMap<String, String> =
                    kv::get_or_default(&m.store, kv::key::DEVICE_NAMES);
                if name.is_empty() {
                    names.remove(&wire::hex(&device));
                } else {
                    names.insert(wire::hex(&device), name);
                }
                kv::put(&m.store, kv::key::DEVICE_NAMES, &names)
            })
            .await??;
        Ok(())
    }

    /// On the main phone: logs a device out (a signed list without it). When the main phone is
    /// left alone the settings' storage key is rotated, so the device can't read what comes next.
    ///
    /// # Errors
    /// Not the main phone; this phone itself; the server's or the network's.
    pub async fn remove_device(&self, device: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        let me = self.account().get().ok_or(CoreError::NoAccount)?;
        if device == me.device {
            return Err(CoreError::Invalid("this phone can't log itself out"));
        }
        let identity = self
            .shared()
            .vault()
            .and_then(|v| v.get_array::<32>(item::IDENTITY_SEED))
            .ok_or_else(|| refused("Only your main phone can change your devices."))?;
        self.handle()
            .spawn(async move {
                let keep: HashSet<[u8; 16]> = listed(&s.net)
                    .await?
                    .into_iter()
                    .filter(|d| d.device != device && !d.pending)
                    .map(|d| d.device)
                    .collect();
                let alone = keep.len() == 1;
                sign_list(&s.actor, identity, keep).await?;
                if let Some(g) = s.calls.state().get().and_then(|call| call.group) {
                    s.calls.group_changed(g).await;
                }
                let actor = s.actor.downgrade();
                tokio::spawn(async move {
                    let Some(current) = actor.upgrade() else {
                        return;
                    };
                    let Ok(Ok(ids)) = current.with(|m| m.private_retirements()).await else {
                        return;
                    };
                    drop(current);
                    for g in ids {
                        let Some(current) = actor.upgrade() else {
                            return;
                        };
                        crate::groups::catch_up(&current, g).await;
                    }
                });
                if alone && let Err(e) = s.records.rotate_key().await {
                    // The device is logged out either way; the next removal tries again.
                    log::warn!("the storage key wasn't rotated: {e:?}");
                }
                Ok::<_, CoreError>(())
            })
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))??;
        self.shared().views.touch();
        Ok(())
    }

    /// The configured server's name.
    fn endpoint_name(&self) -> String {
        self.shared().endpoint().api_name.clone()
    }
}

/// Signs and stores the account's device list naming `keep` (the main phone is always named),
/// through app-core, which keeps the new list as this account's own.
async fn sign_list(
    actor: &crate::actor::Actor,
    identity: Zeroizing<[u8; 32]>,
    keep: HashSet<[u8; 16]>,
) -> Result<(), CoreError> {
    actor
        .run(move |m| {
            Box::pin(async move {
                let key = wire::ed25519(&identity).ok_or(songbird_app_core::Error::Malformed)?;
                m.publish_device_list(&key, |id, _| keep.contains(id)).await
            })
        })
        .await??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use songbird_keys::xeddsa;

    #[test]
    fn a_link_code_reads_back_and_nothing_else_does() {
        let key = [0xab; 32];
        let code = link_code(&[1, 2, 3], &key);
        assert!(code.starts_with("SONGBIRD:LINK:010203:ABAB"));
        assert_eq!(parse_link_code(&code), Some((vec![1, 2, 3], key)));
        assert_eq!(
            parse_link_code(&code.to_lowercase()),
            Some((vec![1, 2, 3], key))
        );
        assert_eq!(parse_link_code("SONGBIRD:SAFETY:1234"), None);
        assert_eq!(parse_link_code("SONGBIRD:LINK::ABAB"), None);
        assert_eq!(parse_link_code("SONGBIRD:LINK:01:ABAB"), None);
    }

    #[test]
    fn passkeys_belong_to_the_servers_domain() {
        assert_eq!(rp_for("api.songbird.chat"), "songbird.chat");
        assert_eq!(rp_for("api.songbird.chat:8443"), "songbird.chat");
        assert_eq!(rp_for("localhost"), "localhost");
    }

    /// The request the new device builds verifies as the server and the main phone check it:
    /// both signatures and the confirmation tag.
    #[test]
    fn a_link_request_proves_its_keys_and_the_confirmation_key() {
        let p = Provision {
            account: AccountId::from_bytes([1; 16]),
            account_identity: [2; 32],
            token: [3; 32],
            device: DeviceId::from_bytes([4; 16]),
            confirm_key: [5; 32],
            server_name: "api.test".into(),
            storage_key: Some([6; 32]),
        };
        let r = link_request(&p, &[7; 32], &[8; 32], "api.test").expect("request");
        let tr = |c: &[u8]| {
            link_transcript(
                c,
                "api.test",
                &r.token,
                &r.device,
                &r.auth_key,
                &r.identity_key,
            )
            .expect("transcript")
        };
        assert!(songbird_keys::ed25519_verify(
            &r.auth_key,
            &tr(LINK_AUTH_CONTEXT),
            &r.auth_sig
        ));
        let mut x = [0u8; 32];
        x.copy_from_slice(&r.identity_key[1..]);
        assert!(xeddsa::verify(
            &x,
            &tr(LINK_IDENTITY_CONTEXT),
            &r.identity_sig
        ));
        assert!(provisioning::confirm_ok(
            &[5; 32],
            &tr(LINK_IDENTITY_CONTEXT),
            &r.confirm
        ));
        assert!(!provisioning::confirm_ok(
            &[6; 32],
            &tr(LINK_IDENTITY_CONTEXT),
            &r.confirm
        ));
        // The identity the request proves is the one the messenger will use on this device.
        let pair = songbird_app_core::crypto::X25519Pair::from_secret(&[8; 32]).expect("pair");
        assert_eq!(pair.public(), x);
    }
}
