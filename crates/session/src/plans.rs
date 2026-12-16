//! Plans, Family seats, support and invites (PROTOCOL §14.3–§14.10; D-0126–D-0134, D-0178,
//! D-0225), carried over from the NSH app's `backend/plans.rs`.
//!
//! - **The entitlement**: `GET /v1/entitlements` gives the level, its last day and the account's
//!   standing. The core keeps the last one read ([`Core::plan`]); chat themes need Plus (GAP-8).
//! - **Buying on desktop** (Mollie, the EU provider): this device makes a random **subscriber
//!   secret** and keeps it. Billing makes an anonymous checkout and the browser pays. The secret
//!   alone reads the subscription, cancels or resumes it and fetches **anonymous plan tokens**
//!   (§14.4), finished against the pinned token key (`tokens.rs`) and redeemed on the account.
//!   Billing never learns the account; the api never learns the payment.
//! - **Buying in a store** (D-0178): the shell sells with `StoreKit` 2 or Play Billing and hands the
//!   core the store's signed transaction or purchase token ([`Core::use_store_proof`]), the proof
//!   billing takes instead of the subscriber secret.
//! - **After a payment** ([`Core::renew`]): this month's tokens, one for the account and one per
//!   Family seat, are redeemed and sealed into the seats; next month's own token is kept and
//!   redeemed at a random moment of that month's first two days (D-0134).
//! - **Family**: the owner keeps a management token and one seat link per member. A member keeps
//!   their seat link, fetches the sealed token without an account and redeems it.
//! - **Support**: tickets sealed to the support key, each with a reply key kept here.
//! - **Invites**: this account's link carries its card in the fragment; its codes' status is
//!   asked by hash.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use songbird_keys::provisioning::{Domain, ProvisioningKey, open_with, seal_with};
use songbird_tokens::family::Invite;
use songbird_tokens::token::{self, Info, IssueResponse, Kind, Redemption};

use crate::actor::Actor;
use crate::answers::{explain, incomplete, ok_json};
use crate::core::{Core, CoreError, Session, Shared, item};
use crate::kv;
use crate::net::CoreNet;
use crate::observable::Observable;
use crate::wire;

/// The support key this build trusts (X25519, hex): filled at release from the deployment's
/// `[api.support]`. Development builds pin the first key they see instead.
const SHIPPED_SUPPORT_KEY: Option<&str> = None;
/// A family's seats beside the owner.
pub const MAX_SEATS: usize = 5;
/// How long after a session opens the plan is first read, and how often after.
const FIRST_LOOK: Duration = Duration::from_secs(5);
const LOOK_EVERY: Duration = Duration::from_secs(3600);

fn refused(said: &str) -> CoreError {
    CoreError::Refused(said.to_owned())
}

fn network() -> CoreError {
    CoreError::Messenger(songbird_app_core::Error::Network)
}

// ---------------------------------------------------------------------- the entitlement

/// A plan's level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlanLevel {
    #[default]
    Free,
    /// Plus (every Family seat is Plus).
    Plus,
}

/// The account's standing (D-0131).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Standing {
    #[default]
    Good,
    /// Limited for a while: some sends are refused.
    Limited,
    /// Suspended: read, export and appeal only.
    Suspended,
}

/// The account as the server sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Entitlement {
    pub level: PlanLevel,
    /// The last UTC day the level holds (`None` on Free).
    pub last_day: Option<u32>,
    pub standing: Standing,
    /// How many devices the plan lets the account link besides the main phone (DEV-1); 0 until
    /// the server has said.
    #[serde(default)]
    pub linked_devices: u32,
    /// While the server's testing floor holds (D-0335), its last UTC day: the plan is free for
    /// everyone, so the apps say so instead of offering to buy it.
    #[serde(default)]
    pub testing_until: Option<u32>,
}

fn parse_entitlement(v: &Value) -> Entitlement {
    let s = |k: &str| v.get(k).and_then(Value::as_str);
    Entitlement {
        level: if s("level") == Some("plus") {
            PlanLevel::Plus
        } else {
            PlanLevel::Free
        },
        last_day: v
            .get("last_day")
            .and_then(Value::as_u64)
            .and_then(|d| u32::try_from(d).ok()),
        standing: match s("standing") {
            Some("limited") => Standing::Limited,
            Some("suspended") => Standing::Suspended,
            _ => Standing::Good,
        },
        linked_devices: v
            .pointer("/limits/linked_devices")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(0),
        testing_until: v
            .get("testing_until")
            .and_then(Value::as_u64)
            .and_then(|d| u32::try_from(d).ok()),
    }
}

/// Today (UTC).
fn today() -> u32 {
    u32::try_from(wire::now_ms() / 86_400_000).unwrap_or(u32::MAX)
}

/// Reads the entitlement, keeps it and shows it.
async fn refresh(
    net: &CoreNet,
    actor: &Actor,
    view: &Observable<Entitlement>,
) -> Result<Entitlement, CoreError> {
    let v = crate::answers::json(net, "GET", "/v1/entitlements", None).await?;
    let e = parse_entitlement(&v);
    view.set(e);
    let _ = actor
        .with(move |m| kv::put(&m.store, kv::key::PLAN, &e))
        .await;
    Ok(e)
}

/// Loads the last entitlement read into the view (at session open).
pub(crate) async fn load(actor: &Actor, view: &Observable<Entitlement>) {
    if let Ok(e) = actor
        .with(|m| kv::get_or_default::<Entitlement>(&m.store, kv::key::PLAN))
        .await
    {
        view.set(e);
    }
}

/// Reads the plan soon after the session opens and every hour after, and redeems a kept token
/// once its moment comes. Ends with the session.
pub(crate) fn schedule(shared: &Arc<Shared>) {
    let Some(session) = shared.current_session() else {
        return;
    };
    let session = Arc::downgrade(&session);
    let views = Arc::clone(&shared.views);
    shared.handle.spawn(async move {
        tokio::time::sleep(FIRST_LOOK).await;
        loop {
            let Some(s) = session.upgrade() else { return };
            if let Err(e) = redeem_kept(&s).await {
                log::info!("a kept plan token wasn't redeemed: {e}");
            }
            if let Err(e) = refresh(&s.net, &s.actor, &views.plan).await {
                log::info!("the plan wasn't read: {e}");
            }
            drop(s);
            tokio::time::sleep(LOOK_EVERY).await;
        }
    });
}

// ---------------------------------------------------------------------- billing

/// What billing takes as proof of payment: the store's, when this device bought or restored
/// there, else the subscriber secret.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoreProof {
    /// The App Store's signed transaction (JWS).
    Apple(String),
    /// Google Play's purchase token.
    Google(String),
}

impl std::fmt::Debug for StoreProof {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Apple(_) => "StoreProof::Apple(..)",
            Self::Google(_) => "StoreProof::Google(..)",
        })
    }
}

/// A plan to buy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanChoice {
    Plus,
    Family,
}

impl PlanChoice {
    const fn word(self) -> &'static str {
        match self {
            Self::Plus => "plus",
            Self::Family => "family",
        }
    }
}

/// How often it's paid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interval {
    Month,
    Year,
}

impl Interval {
    const fn word(self) -> &'static str {
        match self {
            Self::Month => "month",
            Self::Year => "year",
        }
    }
}

/// A subscription as billing has it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Subscription {
    /// `plus` or `family`.
    pub plan: String,
    /// `month` or `year`.
    pub interval: String,
    /// The last UTC day paid for.
    pub paid_through: u32,
    /// It renews (not cancelled).
    pub renews: bool,
    /// Refunded or charged back.
    pub revoked: bool,
}

/// The plain-language meaning of a billing answer.
fn billing_problem(status: u16, body: &[u8]) -> CoreError {
    let word = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_default();
    refused(match (status, word.as_str()) {
        (402, _) => "The payment hasn't gone through yet. It can take a few minutes.",
        (409, "exists") => "This device already has a subscription. Manage it below.",
        (409, "renews") => "Your plan already renews.",
        (409, "expired") => "This plan has ended. Choose a plan to start again.",
        (409, "revoked") => "This payment was refunded or charged back, so it can't renew.",
        (409, "mandate") => {
            "The payment provider needs you to pay again. Choose a plan to start again."
        }
        (429, "cap") => "This subscription has had all its plans for this month.",
        // The store charged, but this server takes none of its payments (D-0321): the proof
        // is kept, and the app hands it over again once the server does.
        (404, "apple") => {
            "This Songbird server doesn't take App Store payments yet. Your purchase is kept and counts once it does."
        }
        (404, "google") => {
            "This Songbird server doesn't take Google Play payments yet. Your purchase is kept and counts once it does."
        }
        (403, "proof") => "Songbird's server couldn't confirm this purchase with the store.",
        (404, _) => "No subscription found for this device.",
        (503, _) => "The payment provider isn't answering. Try again in a moment.",
        _ => return explain(status, body),
    })
}

/// A JSON POST to billing: (status, body).
async fn billing(net: &CoreNet, path: &str, body: &Value) -> Result<(u16, Vec<u8>), CoreError> {
    let b = body.to_string().into_bytes();
    let url = format!("{}{path}", net.api().endpoint().billing);
    let deadline = crate::net::api_deadline(b.len());
    let r = net
        .api()
        .unsigned("POST", &url, Some(("application/json", b)), deadline)
        .await
        .map_err(|_| network())?;
    Ok((r.status, r.body.clone()))
}

/// The subscriber secret (hex), made on first use and kept.
async fn subscriber(actor: &Actor) -> Result<String, CoreError> {
    Ok(actor
        .with(|m| {
            if let Some(s) = kv::get::<String>(&m.store, kv::key::SUBSCRIBER) {
                return Ok(s);
            }
            let s = wire::hex(&wire::random::<32>());
            kv::put(&m.store, kv::key::SUBSCRIBER, &s).map(|()| s)
        })
        .await??)
}

async fn has_subscriber(actor: &Actor) -> bool {
    actor
        .with(|m| kv::get::<String>(&m.store, kv::key::SUBSCRIBER).is_some())
        .await
        .unwrap_or(false)
}

/// The proof billing takes.
async fn proof(actor: &Actor) -> Result<Value, CoreError> {
    let store = actor
        .with(|m| kv::get::<StoreProof>(&m.store, kv::key::STORE_PROOF))
        .await?;
    Ok(match store {
        Some(StoreProof::Apple(jws)) => json!({ "apple": jws }),
        Some(StoreProof::Google(token)) => json!({ "google": token }),
        None => json!({ "mollie": subscriber(actor).await? }),
    })
}

/// `n` plan tokens for `month` from billing, finished against the pinned key.
async fn plan_tokens(s: &Session, month: u32, n: usize) -> Result<Vec<Redemption>, CoreError> {
    let (id, pk) = crate::tokens::pinned_key(s.net.api(), &s.actor).await?;
    let info = Info {
        kind: Kind::Plan,
        level: 1,
        period: month,
    };
    let (pending, req) =
        token::request(id, info, n).map_err(|_| refused("Couldn't prepare the tokens."))?;
    let (st, body) = billing(
        &s.net,
        "/v1/billing/tokens",
        &json!({ "proof": proof(&s.actor).await?, "request": req }),
    )
    .await?;
    if st != 200 {
        return Err(billing_problem(st, &body));
    }
    let resp: IssueResponse =
        serde_json::from_slice(&body).map_err(|_| refused("Billing's answer is malformed."))?;
    pending
        .finish(&pk, &resp)
        .map_err(|_| refused("Billing's tokens didn't verify. Songbird refused them."))
}

/// `POST /v1/entitlements/redeem`. A token already redeemed (a retry after a lost answer)
/// counts as done.
/// Redeems `t` on this account. Answers the plan the redemption left (`level`, `last_day`), or
/// `None` when the token was already spent (a retry after a lost answer: the plan is there).
async fn redeem(s: &Session, t: &Redemption) -> Result<Option<Value>, CoreError> {
    let body = serde_json::to_vec(t).map_err(|_| refused("Couldn't prepare the token."))?;
    let r = crate::answers::call(&s.net, "POST", "/v1/entitlements/redeem", Some(body)).await?;
    let v = serde_json::from_slice::<Value>(&r.body).ok();
    let spent = v
        .as_ref()
        .is_some_and(|v| v.get("error").and_then(Value::as_str) == Some("spent"));
    match r.status {
        200 => Ok(v),
        409 if spent => Ok(None),
        _ => Err(explain(r.status, &r.body)),
    }
}

/// Shows the plan a redemption left at once (the server's own answer: its entitlement snapshot
/// catches up within a poll), or reads it when the answer had none.
async fn settle(
    s: &Session,
    view: &Observable<Entitlement>,
    got: Option<Value>,
) -> Result<(), CoreError> {
    let Some(v) = got else {
        return refresh(&s.net, &s.actor, view).await.map(drop);
    };
    let held = view.get();
    let e = Entitlement {
        standing: held.standing,
        testing_until: held.testing_until,
        ..parse_entitlement(&v)
    };
    view.set(e);
    s.actor
        .with(move |m| kv::put(&m.store, kv::key::PLAN, &e))
        .await??;
    Ok(())
}

/// A random moment in the first two days of `month` (ms): when a kept token is redeemed, never
/// next to its issuance (D-0134).
fn redeem_moment(month: u32) -> u64 {
    u64::from(token::first_day(month)) * 86_400_000
        + u64::from(u32::from_le_bytes(wire::random::<4>()) % 172_800_000)
}

/// Redeems the kept token once its moment has come.
async fn redeem_kept(s: &Session) -> Result<(), CoreError> {
    let Some((t, at)) = s
        .actor
        .with(|m| kv::get::<(Redemption, u64)>(&m.store, kv::key::NEXT_TOKEN))
        .await?
    else {
        return Ok(());
    };
    let month = token::month_of(today());
    if t.period > month || wire::now_ms() < at {
        return Ok(());
    }
    if t.period == month {
        redeem(s, &t).await?;
    }
    s.actor
        .with(|m| kv::clear(&m.store, kv::key::NEXT_TOKEN))
        .await??;
    Ok(())
}

// ---------------------------------------------------------------------- family

/// The owner's family, as kept (the management token never leaves this device but in its own
/// header).
#[derive(Clone, Serialize, Deserialize)]
struct Family {
    id: String,
    manage: String,
    seats: Vec<FamilySeat>,
}

/// One member's seat, as the owner keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilySeat {
    /// The name the owner gave it (on this device only).
    pub name: String,
    /// The link to share (it holds the seat's secret).
    pub link: String,
}

async fn family(actor: &Actor) -> Option<Family> {
    actor
        .with(|m| kv::get::<Family>(&m.store, kv::key::FAMILY))
        .await
        .ok()
        .flatten()
}

async fn save_family(actor: &Actor, f: Family) -> Result<(), CoreError> {
    Ok(actor
        .with(move |m| kv::put(&m.store, kv::key::FAMILY, &f))
        .await??)
}

/// A family mailbox call (no account; headers carry the token or bearer).
async fn mailbox(
    net: &CoreNet,
    method: &str,
    path: &str,
    header: Option<(&str, String)>,
    body: Option<Value>,
) -> Result<(u16, Vec<u8>), CoreError> {
    let mut req = crate::http::Request::new(method, format!("{}{path}", net.api().endpoint().api));
    if let Some((k, v)) = header {
        req = req.header(k, v);
    }
    if let Some(b) = body {
        req = req
            .header("content-type", "application/json")
            .body(b.to_string().into_bytes());
    }
    let r = net
        .api()
        .send(req, crate::net::api_deadline(0))
        .await
        .map_err(|_| network())?;
    Ok((r.status, r.body.clone()))
}

/// Makes the family mailbox (once).
async fn family_create(s: &Session) -> Result<Family, CoreError> {
    if let Some(f) = family(&s.actor).await {
        return Ok(f);
    }
    let manage = wire::random::<32>();
    let (st, body) = mailbox(
        &s.net,
        "POST",
        "/v1/family",
        None,
        Some(json!({ "manage": wire::hex(&songbird_tokens::family::manage_hash(&manage)) })),
    )
    .await?;
    if !(200..300).contains(&st) {
        return Err(explain(st, &body));
    }
    let v: Value = serde_json::from_slice(&body).map_err(|_| incomplete())?;
    let f = Family {
        id: v
            .get("family")
            .and_then(Value::as_str)
            .ok_or_else(|| refused("The server made no family."))?
            .to_owned(),
        manage: wire::hex(&manage),
        seats: Vec::new(),
    };
    save_family(&s.actor, f.clone()).await?;
    Ok(f)
}

/// Seals `t` into `seat` (the server sees the seat's bearer hash and ciphertext only). With no
/// token (nothing paid this month yet) the seat is registered empty, so its member reads
/// "nothing yet" rather than "no longer in the family", and it counts toward the five.
async fn seat_put(
    net: &CoreNet,
    f: &Family,
    seat: &FamilySeat,
    t: Option<&Redemption>,
) -> Result<(), CoreError> {
    let inv = Invite::parse(&seat.link).ok_or_else(|| refused("A seat's link is damaged."))?;
    let sealed = match t {
        Some(t) => {
            let plain = serde_json::to_vec(t).map_err(|_| refused("Couldn't seal the seat."))?;
            inv.seal(&plain)
                .map_err(|_| refused("Couldn't seal the seat."))?
        }
        None => Vec::new(),
    };
    let (st, body) = mailbox(
        net,
        "PUT",
        &format!("/v1/family/{}/slots/{}", f.id, wire::hex(&inv.slot)),
        Some(("x-songbird-family-token", f.manage.clone())),
        Some(json!({
            "auth": wire::hex(&songbird_tokens::family::bearer_hash(&inv.bearer())),
            "sealed": wire::hex(&sealed),
        })),
    )
    .await?;
    match st {
        200..300 => Ok(()),
        409 => Err(refused("A family has five seats at most.")),
        _ => Err(explain(st, &body)),
    }
}

// ---------------------------------------------------------------------- support

/// What a ticket is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TicketKind {
    Help,
    /// An appeal of a limit or suspension (the account is attached).
    Appeal,
    Billing,
}

impl TicketKind {
    const fn word(self) -> &'static str {
        match self {
            Self::Help => "help",
            Self::Appeal => "appeal",
            Self::Billing => "billing",
        }
    }
}

/// A ticket this device opened, as kept.
#[derive(Clone, Serialize, Deserialize)]
struct KeptTicket {
    id: String,
    bearer: String,
    /// The reply key's private half (hex).
    reply: String,
    kind: TicketKind,
    opened_ms: u64,
}

/// A ticket, as the screens show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    /// Its id (hex).
    pub id: String,
    pub kind: TicketKind,
    pub opened_ms: u64,
}

/// One message of a ticket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TicketMessage {
    pub from_support: bool,
    /// Support's text, opened with the ticket's reply key (the user's own are sealed to support
    /// and show as sent).
    pub text: Option<String>,
}

/// What the user sends: their text and, only with their consent, the scrubbed logs.
fn ticket_message(text: &str, logs: Option<&str>) -> Vec<u8> {
    let mut v = json!({
        "text": text,
        "app": format!("Songbird {}", env!("CARGO_PKG_VERSION")),
    });
    if let (Some(l), Some(o)) = (logs, v.as_object_mut()) {
        o.insert("logs".into(), Value::String(l.to_owned()));
    }
    v.to_string().into_bytes()
}

/// The support key: the shipped one, or in a development build the first one seen (pinned).
pub(crate) async fn support_key(s: &Session) -> Result<[u8; 32], CoreError> {
    if let Some(k) = SHIPPED_SUPPORT_KEY {
        return wire::unhex_array(k).ok_or_else(|| refused("This build's support key is damaged."));
    }
    if !cfg!(debug_assertions) {
        return Err(refused("This build has no support key."));
    }
    let r = s
        .net
        .api()
        .unsigned("GET", "/v1/support/key", None, crate::net::api_deadline(0))
        .await
        .map_err(|_| network())?;
    let k: [u8; 32] = ok_json(&r)?
        .get("key")
        .and_then(Value::as_str)
        .and_then(wire::unhex_array)
        .ok_or_else(|| refused("The server's support key is malformed."))?;
    let pin = s
        .actor
        .with(|m| kv::get::<String>(&m.store, kv::key::SUPPORT_PIN))
        .await?;
    match pin {
        Some(h) if wire::unhex(&h).as_deref() == Some(k.as_slice()) => Ok(k),
        Some(_) => Err(refused(
            "The server's support key changed. Songbird refused it.",
        )),
        None => {
            let h = wire::hex(&k);
            s.actor
                .with(move |m| kv::put(&m.store, kv::key::SUPPORT_PIN, &h))
                .await??;
            Ok(k)
        }
    }
}

async fn kept_tickets(actor: &Actor) -> Vec<KeptTicket> {
    actor
        .with(|m| kv::get_or_default(&m.store, kv::key::TICKETS))
        .await
        .unwrap_or_default()
}

async fn keep_tickets(actor: &Actor, t: Vec<KeptTicket>) -> Result<(), CoreError> {
    Ok(actor
        .with(move |m| kv::put(&m.store, kv::key::TICKETS, &t))
        .await??)
}

async fn forget_ticket(actor: &Actor, id: &str) -> Result<(), CoreError> {
    let mut all = kept_tickets(actor).await;
    all.retain(|t| t.id != id);
    keep_tickets(actor, all).await
}

// ---------------------------------------------------------------------- invites

/// One of this account's invite codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteCode {
    pub code: String,
    /// Someone registered with it.
    pub used: bool,
}

/// `SHA-256("songbird.v1/invite\0" || code)`, as the registry keeps it.
fn invite_hash(code: &[u8; 15]) -> [u8; 32] {
    songbird_app_core::crypto::sha256(&[b"songbird.v1/invite\0", code])
}

// ---------------------------------------------------------------------- the core's commands

impl Core {
    /// The plan as last read, now and from now on (read at start and every hour).
    #[must_use]
    pub fn plan(&self) -> &Observable<Entitlement> {
        &self.shared().views.plan
    }

    /// Reads the plan now (`GET /v1/entitlements`).
    ///
    /// # Errors
    /// The server's answer, in words.
    pub async fn refresh_plan(&self) -> Result<Entitlement, CoreError> {
        let s = self.session()?;
        refresh(&s.net, &s.actor, &self.shared().views.plan).await
    }

    /// Starts a checkout with the EU payment provider: the page to open in the browser.
    ///
    /// # Errors
    /// Billing's refusal, in words.
    pub async fn checkout(
        &self,
        plan: PlanChoice,
        interval: Interval,
    ) -> Result<String, CoreError> {
        let s = self.session()?;
        for _ in 0..2 {
            let (st, body) = billing(
                &s.net,
                "/v1/billing/mollie/checkout",
                &json!({
                    "plan": plan.word(),
                    "interval": interval.word(),
                    "subscriber": subscriber(&s.actor).await?,
                }),
            )
            .await?;
            let word = serde_json::from_slice::<Value>(&body)
                .ok()
                .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned));
            if st == 409 && word.as_deref() == Some("revoked") {
                // A refunded or charged-back subscription: start over under a new secret
                // (billing keeps the old one revoked, D-0134).
                s.actor
                    .with(|m| kv::clear(&m.store, kv::key::SUBSCRIBER))
                    .await??;
                continue;
            }
            if st != 200 {
                return Err(billing_problem(st, &body));
            }
            return serde_json::from_slice::<Value>(&body)
                .ok()
                .and_then(|v| v.get("checkout").and_then(Value::as_str).map(str::to_owned))
                .ok_or_else(|| refused("The payment provider gave no checkout page."));
        }
        Err(refused(
            "The payment provider refused the checkout. Try again later.",
        ))
    }

    /// The subscription this device pays through the EU provider, if any.
    ///
    /// # Errors
    /// Billing's refusal, in words.
    pub async fn subscription(&self) -> Result<Option<Subscription>, CoreError> {
        let s = self.session()?;
        if !has_subscriber(&s.actor).await {
            return Ok(None);
        }
        let (st, body) = billing(
            &s.net,
            "/v1/billing/mollie/state",
            &json!({ "subscriber": subscriber(&s.actor).await? }),
        )
        .await?;
        match st {
            200 => {
                let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                let str_of = |k: &str| {
                    v.get(k)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                };
                let bool_of = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
                Ok(Some(Subscription {
                    plan: str_of("plan"),
                    interval: str_of("interval"),
                    paid_through: v
                        .get("paid_through")
                        .and_then(Value::as_u64)
                        .and_then(|d| u32::try_from(d).ok())
                        .unwrap_or(0),
                    renews: bool_of("renews"),
                    revoked: bool_of("revoked"),
                }))
            }
            404 => Ok(None),
            _ => Err(billing_problem(st, &body)),
        }
    }

    /// Cancels renewal (`resume: false`; what was paid stays paid) or turns it back on while
    /// the paid period lasts (D-0169).
    ///
    /// # Errors
    /// Billing's refusal, in words.
    pub async fn set_renewal(&self, renew: bool) -> Result<(), CoreError> {
        let s = self.session()?;
        let path = if renew {
            "/v1/billing/mollie/resume"
        } else {
            "/v1/billing/mollie/cancel"
        };
        let (st, body) = billing(
            &s.net,
            path,
            &json!({ "subscriber": subscriber(&s.actor).await? }),
        )
        .await?;
        if (200..300).contains(&st) {
            Ok(())
        } else {
            Err(billing_problem(st, &body))
        }
    }

    /// Keeps the store's proof of a purchase or a restore (`StoreKit` 2's signed transaction,
    /// Play Billing's purchase token), then fetches and redeems this month's plan.
    ///
    /// # Errors
    /// [`Core::renew`]'s ("The payment hasn't gone through yet" while billing waits for the
    /// store).
    pub async fn use_store_proof(&self, proof: StoreProof) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(move |m| kv::put(&m.store, kv::key::STORE_PROOF, &proof))
            .await??;
        self.renew().await
    }

    /// After a payment: this month's tokens (one for this account, one per Family seat),
    /// redeemed and sealed into the seats; next month's own token kept to redeem at a random
    /// moment of its first two days. Then the plan is read again.
    ///
    /// # Errors
    /// Billing's refusal ("not paid yet" among them) or the api's.
    pub async fn renew(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        let month = token::month_of(today());
        let fam = family(&s.actor).await;
        let seats = fam.as_ref().map_or(0, |f| f.seats.len());
        let mut tokens = plan_tokens(&s, month, 1 + seats).await?;
        if tokens.is_empty() {
            return Err(refused("Billing sent no plan."));
        }
        let own = tokens.remove(0);
        let got = redeem(&s, &own).await?;
        if let Some(f) = &fam {
            for (seat, t) in f.seats.iter().zip(tokens) {
                seat_put(&s.net, f, seat, Some(&t)).await?;
            }
        }
        if let Ok(mut next) = plan_tokens(&s, month + 1, 1).await
            && let Some(t) = next.pop()
        {
            let kept = (t, redeem_moment(month + 1));
            s.actor
                .with(move |m| kv::put(&m.store, kv::key::NEXT_TOKEN, &kept))
                .await??;
        }
        settle(&s, &self.shared().views.plan, got).await
    }

    /// The seats of the family this device made (none: no family).
    ///
    /// # Errors
    /// [`CoreError::NoAccount`].
    pub async fn family_seats(&self) -> Result<Vec<FamilySeat>, CoreError> {
        let s = self.session()?;
        Ok(family(&s.actor).await.map(|f| f.seats).unwrap_or_default())
    }

    /// A new seat in this account's family (made on first use): the link to share. It's filled
    /// now when this month's tokens can be had, else at the next renewal.
    ///
    /// # Errors
    /// Five seats already; the server's answer.
    pub async fn family_invite(&self, name: String) -> Result<FamilySeat, CoreError> {
        let s = self.session()?;
        let mut f = family_create(&s).await?;
        if f.seats.len() >= MAX_SEATS {
            return Err(refused("A family has five seats at most."));
        }
        let id: [u8; 16] =
            wire::unhex_array(&f.id).ok_or_else(|| refused("This device's family is damaged."))?;
        let inv = Invite::new(id).map_err(|_| refused("Couldn't make a seat."))?;
        let seat = FamilySeat {
            name: name.trim().to_owned(),
            link: inv.link(),
        };
        let t = plan_tokens(&s, token::month_of(today()), 1)
            .await
            .ok()
            .and_then(|mut t| t.pop());
        seat_put(&s.net, &f, &seat, t.as_ref()).await?;
        f.seats.push(seat.clone());
        save_family(&s.actor, f).await?;
        Ok(seat)
    }

    /// Removes a seat at once (the month the member already redeemed stays theirs).
    ///
    /// # Errors
    /// No family; the server's answer.
    pub async fn family_remove(&self, link: String) -> Result<(), CoreError> {
        let s = self.session()?;
        let mut f = family(&s.actor)
            .await
            .ok_or_else(|| refused("This device has no family."))?;
        let inv = Invite::parse(&link).ok_or_else(|| refused("A seat's link is damaged."))?;
        let (st, body) = mailbox(
            &s.net,
            "DELETE",
            &format!("/v1/family/{}/slots/{}", f.id, wire::hex(&inv.slot)),
            Some(("x-songbird-family-token", f.manage.clone())),
            None,
        )
        .await?;
        if !(200..300).contains(&st) && st != 404 {
            return Err(explain(st, &body));
        }
        f.seats.retain(|seat| seat.link != link);
        save_family(&s.actor, f).await
    }

    /// A member keeps the seat link they were sent, then claims it ([`Core::claim_seat`]).
    ///
    /// # Errors
    /// Not a family link.
    pub async fn join_family(&self, link: String) -> Result<(), CoreError> {
        let s = self.session()?;
        let link = link.trim().to_owned();
        Invite::parse(&link).ok_or(CoreError::Invalid("that isn't a Songbird family link"))?;
        Ok(s.actor
            .with(move |m| kv::put(&m.store, kv::key::SEAT, &link))
            .await??)
    }

    /// Whether this device holds a seat in someone's family.
    ///
    /// # Errors
    /// [`CoreError::NoAccount`].
    pub async fn has_seat(&self) -> Result<bool, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .with(|m| kv::get::<String>(&m.store, kv::key::SEAT).is_some())
            .await?)
    }

    /// A member: fetches the seat's sealed token and redeems it on this account. `false` when
    /// the seat holds nothing yet.
    ///
    /// # Errors
    /// No seat; a seat no longer in the family; the server's answer.
    pub async fn claim_seat(&self) -> Result<bool, CoreError> {
        let s = self.session()?;
        let link = s
            .actor
            .with(|m| kv::get::<String>(&m.store, kv::key::SEAT))
            .await?
            .ok_or_else(|| refused("This device has no seat."))?;
        let inv = Invite::parse(&link).ok_or_else(|| refused("The seat link is damaged."))?;
        let (st, body) = mailbox(
            &s.net,
            "GET",
            &format!(
                "/v1/family/{}/slots/{}",
                wire::hex(&inv.family),
                wire::hex(&inv.slot)
            ),
            Some(("x-songbird-family-bearer", wire::hex(&inv.bearer()))),
            None,
        )
        .await?;
        if st == 404 {
            return Err(refused(
                "This seat is no longer in the family. Ask the family's owner for a new link.",
            ));
        }
        if !(200..300).contains(&st) {
            return Err(explain(st, &body));
        }
        let v: Value = serde_json::from_slice(&body).map_err(|_| incomplete())?;
        let Some(sealed) = v
            .get("sealed")
            .and_then(Value::as_str)
            .and_then(wire::unhex)
            .filter(|b| !b.is_empty())
        else {
            return Ok(false);
        };
        let t: Redemption = inv
            .open(&sealed)
            .and_then(|p| serde_json::from_slice(&p).ok())
            .ok_or_else(|| refused("The seat's token doesn't open with this link."))?;
        let got = redeem(&s, &t).await?;
        settle(&s, &self.shared().views.plan, got).await?;
        Ok(true)
    }

    /// A member leaves: the seat is gone at once.
    ///
    /// # Errors
    /// The server's answer.
    pub async fn leave_family(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        let Some(link) = s
            .actor
            .with(|m| kv::get::<String>(&m.store, kv::key::SEAT))
            .await?
        else {
            return Ok(());
        };
        if let Some(inv) = Invite::parse(&link) {
            let (st, body) = mailbox(
                &s.net,
                "DELETE",
                &format!(
                    "/v1/family/{}/slots/{}",
                    wire::hex(&inv.family),
                    wire::hex(&inv.slot)
                ),
                Some(("x-songbird-family-bearer", wire::hex(&inv.bearer()))),
                None,
            )
            .await?;
            if !(200..300).contains(&st) && st != 404 {
                return Err(explain(st, &body));
            }
        }
        Ok(s.actor
            .with(|m| kv::clear(&m.store, kv::key::SEAT))
            .await??)
    }

    /// Opens a support ticket. `about_account` signs it (attaches the account: needed for
    /// appeals, priority on Plus); otherwise nobody is attached. `logs` go only with the user's
    /// consent, after they saw them.
    ///
    /// # Errors
    /// The support key refused or missing; the server's answer.
    pub async fn open_ticket(
        &self,
        kind: TicketKind,
        text: String,
        logs: Option<String>,
        about_account: bool,
    ) -> Result<Ticket, CoreError> {
        let s = self.session()?;
        let text = text.trim().to_owned();
        if text.is_empty() {
            return Err(CoreError::Invalid("say what you need help with"));
        }
        let support = support_key(&s).await?;
        let reply_private = wire::random::<32>();
        let reply = ProvisioningKey::from_private(&reply_private)
            .map_err(|_| refused("Couldn't make a reply key."))?;
        let sealed = seal_with(
            Domain::Support,
            &support,
            &ticket_message(&text, logs.as_deref()),
        )
        .map_err(|_| refused("The server's support key isn't usable."))?;
        let req = json!({
            "kind": kind.word(),
            "reply_key": wire::hex(&reply.public()),
            "sealed": wire::hex(&sealed),
        })
        .to_string()
        .into_bytes();
        let r = if about_account {
            crate::answers::call(&s.net, "POST", "/v1/support/tickets", Some(req)).await?
        } else {
            s.net
                .api()
                .unsigned(
                    "POST",
                    "/v1/support/tickets",
                    Some(("application/json", req)),
                    crate::net::api_deadline(0),
                )
                .await
                .map_err(|_| network())?
        };
        let v = ok_json(&r)?;
        let field = |k: &str| {
            v.get(k)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(incomplete)
        };
        let kept = KeptTicket {
            id: field("ticket")?,
            bearer: field("bearer")?,
            reply: wire::hex(&reply_private),
            kind,
            opened_ms: wire::now_ms(),
        };
        let shown = Ticket {
            id: kept.id.clone(),
            kind,
            opened_ms: kept.opened_ms,
        };
        let mut all = kept_tickets(&s.actor).await;
        all.push(kept);
        keep_tickets(&s.actor, all).await?;
        Ok(shown)
    }

    /// The tickets this device has open, oldest first.
    ///
    /// # Errors
    /// [`CoreError::NoAccount`].
    pub async fn tickets(&self) -> Result<Vec<Ticket>, CoreError> {
        let s = self.session()?;
        Ok(kept_tickets(&s.actor)
            .await
            .into_iter()
            .map(|t| Ticket {
                id: t.id,
                kind: t.kind,
                opened_ms: t.opened_ms,
            })
            .collect())
    }

    /// A ticket's messages, support's replies opened with its reply key. A ticket support
    /// closed is forgotten here.
    ///
    /// # Errors
    /// Not one of this device's; closed; the server's answer.
    pub async fn read_ticket(&self, id: String) -> Result<Vec<TicketMessage>, CoreError> {
        let s = self.session()?;
        let t = kept_tickets(&s.actor)
            .await
            .into_iter()
            .find(|t| t.id == id)
            .ok_or(CoreError::Invalid("that ticket isn't this device's"))?;
        let req = crate::http::Request::new(
            "GET",
            format!("{}/v1/support/tickets/{}", s.net.api().endpoint().api, t.id),
        )
        .header("x-songbird-ticket-bearer", t.bearer.clone());
        let r = s
            .net
            .api()
            .send(req, crate::net::api_deadline(0))
            .await
            .map_err(|_| network())?;
        if r.status == 404 {
            forget_ticket(&s.actor, &t.id).await?;
            return Err(refused("This request was closed."));
        }
        let v = ok_json(&r)?;
        let key = wire::unhex_array::<32>(&t.reply)
            .and_then(|k| ProvisioningKey::from_private(&k).ok())
            .ok_or_else(|| refused("This request's key is damaged."))?;
        Ok(v.get("messages")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|m| {
                let from_support = m.get("from").and_then(Value::as_str) == Some("staff");
                let text = from_support
                    .then(|| {
                        m.get("sealed")
                            .and_then(Value::as_str)
                            .and_then(wire::unhex)
                    })
                    .flatten()
                    .and_then(|sealed| open_with(Domain::SupportReply, &key, &sealed).ok())
                    .and_then(|p| serde_json::from_slice::<Value>(&p).ok())
                    .and_then(|v| v.get("text").and_then(Value::as_str).map(str::to_owned));
                TicketMessage { from_support, text }
            })
            .collect())
    }

    /// Closes a ticket: the server deletes it and every message, logs included.
    ///
    /// # Errors
    /// The server's answer.
    pub async fn close_ticket(&self, id: String) -> Result<(), CoreError> {
        let s = self.session()?;
        let Some(t) = kept_tickets(&s.actor)
            .await
            .into_iter()
            .find(|t| t.id == id)
        else {
            return Ok(());
        };
        let req = crate::http::Request::new(
            "DELETE",
            format!("{}/v1/support/tickets/{}", s.net.api().endpoint().api, t.id),
        )
        .header("x-songbird-ticket-bearer", t.bearer.clone());
        let r = s
            .net
            .api()
            .send(req, crate::net::api_deadline(0))
            .await
            .map_err(|_| network())?;
        if !(200..300).contains(&r.status) && r.status != 404 {
            return Err(explain(r.status, &r.body));
        }
        forget_ticket(&s.actor, &t.id).await
    }

    /// This account's invite link: its ID, its profile key and the fingerprint of its account
    /// identity key, all in the fragment. Only the main phone holds that key.
    ///
    /// # Errors
    /// A linked device; [`CoreError::NoAccount`].
    pub async fn my_invite_link(&self) -> Result<String, CoreError> {
        let s = self.session()?;
        let account = self.shared().account_now().ok_or(CoreError::NoAccount)?;
        let vault = self.shared().vault().ok_or(CoreError::NotReady)?;
        let seed = vault
            .get_array::<32>(item::IDENTITY_SEED)
            .ok_or_else(|| refused("Only your main phone can share your invite link."))?;
        let identity = wire::ed25519(&seed)
            .and_then(|k| wire::public(&k))
            .ok_or_else(|| refused("This device's account key is damaged."))?;
        let profile_key = s.actor.with(|m| m.profile_key().map(|k| *k)).await??;
        Ok(songbird_proto::invite_link::InviteLink {
            code: None,
            inviter: songbird_types::AccountId::from_bytes(account.id),
            profile_key,
            fingerprint: songbird_app_core::crypto::sha256(&[&identity]),
        }
        .to_link())
    }

    /// This account's invite codes and whether each was used: codes are made up to the
    /// allowance (five unused at a time at most), then their status asked by hash.
    ///
    /// # Errors
    /// The server's answer.
    pub async fn invite_codes(&self) -> Result<Vec<InviteCode>, CoreError> {
        let s = self.session()?;
        let mut left = self.invite_allowance().await?.allowance;
        let mut codes = self.my_invites().await?;
        let raw = |codes: &[String]| -> Vec<[u8; 15]> {
            codes
                .iter()
                .filter_map(|c| songbird_proto::registration::invite::parse(c))
                .collect()
        };
        let mut used = invites_used(&s.net, &raw(&codes)).await?;
        while left > 0 && used.iter().filter(|u| !**u).count() < 5 {
            codes.push(self.create_invite().await?);
            used.push(false);
            left -= 1;
        }
        Ok(codes
            .into_iter()
            .zip(used)
            .map(|(code, used)| InviteCode { code, used })
            .collect())
    }
}

/// `POST /v1/invites/status`: whether each code has been used (no use left).
async fn invites_used(net: &CoreNet, codes: &[[u8; 15]]) -> Result<Vec<bool>, CoreError> {
    let hashes: Vec<String> = codes.iter().map(|c| wire::hex(&invite_hash(c))).collect();
    let mut out = Vec::with_capacity(codes.len());
    for chunk in hashes.chunks(50) {
        let v = crate::answers::json(
            net,
            "POST",
            "/v1/invites/status",
            Some(json!({ "codes": chunk })),
        )
        .await?;
        out.extend(
            v.get("live")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .map(|x| !x.as_bool().unwrap_or(false)),
        );
    }
    Ok(out)
}

/// Whether `theme` may be set on this plan (GAP-8: the catalogue lists chat themes as Plus;
/// the default theme is everyone's).
pub(crate) fn theme_allowed(plan: &Entitlement, theme: u8) -> bool {
    theme == 0 || plan.level == PlanLevel::Plus
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entitlement_reads_as_the_server_says_it() {
        let e = parse_entitlement(&json!({
            "level": "plus", "last_day": 20_800, "standing": "limited",
            "limits": { "linked_devices": 10 },
        }));
        assert_eq!(e.level, PlanLevel::Plus);
        assert_eq!(e.linked_devices, 10);
        assert_eq!(e.last_day, Some(20_800));
        assert_eq!(e.standing, Standing::Limited);
        assert_eq!(e.testing_until, None);
        let e = parse_entitlement(&json!({ "level": "plus", "testing_until": 20_830 }));
        assert_eq!(e.testing_until, Some(20_830));
        assert_eq!(parse_entitlement(&json!({})), Entitlement::default());
    }

    #[test]
    fn a_kept_token_is_redeemed_in_its_months_first_two_days() {
        let m = token::month_of(20_776);
        for _ in 0..50 {
            let at = redeem_moment(m);
            let day = u32::try_from(at / 86_400_000).unwrap();
            assert_eq!(token::month_of(day), m);
            assert!(day < token::first_day(m) + 2);
        }
    }

    #[test]
    fn a_ticket_carries_logs_only_when_given() {
        let without: Value = serde_json::from_slice(&ticket_message("hi", None)).unwrap();
        assert_eq!(without["text"], "hi");
        assert!(without.get("logs").is_none());
        let with: Value = serde_json::from_slice(&ticket_message("hi", Some("scrubbed"))).unwrap();
        assert_eq!(with["logs"], "scrubbed");
    }

    #[test]
    fn invite_hashes_match_the_registry() {
        let mut b = b"songbird.v1/invite\0".to_vec();
        b.extend_from_slice(&[4; 15]);
        assert_eq!(
            invite_hash(&[4; 15]),
            songbird_app_core::crypto::sha256(&[&b])
        );
    }

    #[test]
    fn themes_beyond_the_default_need_plus() {
        let free = Entitlement::default();
        let plus = Entitlement {
            level: PlanLevel::Plus,
            ..Entitlement::default()
        };
        assert!(theme_allowed(&free, 0));
        assert!(!theme_allowed(&free, 3));
        assert!(theme_allowed(&plus, 3));
    }

    #[test]
    fn billing_answers_read_in_plain_words() {
        assert_eq!(
            billing_problem(402, b""),
            refused("The payment hasn't gone through yet. It can take a few minutes.")
        );
        assert_eq!(
            billing_problem(409, br#"{"error":"renews"}"#),
            refused("Your plan already renews.")
        );
        assert_eq!(
            billing_problem(404, br#"{"error":"apple"}"#),
            refused(
                "This Songbird server doesn't take App Store payments yet. Your purchase is kept and counts once it does."
            )
        );
        assert_eq!(
            billing_problem(404, br#"{"error":"none"}"#),
            refused("No subscription found for this device.")
        );
    }
}
