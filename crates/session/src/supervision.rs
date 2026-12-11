//! Parental supervision (DEV-6, DEV-7, DEV-8, BE-19; PROTOCOL §10.6; D-0105, D-0107, D-0108,
//! D-0166), carried over from the NSH app's `backend/supervision.rs` and `backend/rules.rs`.
//!
//! - **The parent's device** makes a fresh Ed25519 policy key for one child (never linked to the
//!   parent's account) and a 32-byte link secret, kept only in this device's encrypted store.
//!   Linking is three codes read in person (`codes.rs`); nothing passes through the server
//!   between the two accounts, so it never learns who parents whom. Rules become a signed
//!   [`Policy`]: what the server enforces as flags, the rest ([`ClientRules`]) sealed under the
//!   link secret. Later policies (rule changes, unlinking) go unsigned to
//!   `PUT /v1/supervision/update` on a connection of their own, so not even a kept connection
//!   ties them to the parent's account (D-0108).
//! - **The child's main phone** checks the parent's first policy against the commitment it
//!   scanned, shows the same six digits, and installs it (`PUT /v1/supervision`). The end date
//!   is worked out here from the age the child enters and the country's age of digital
//!   consent; neither the age nor the birth month is kept or sent, only the date.
//! - **The child's app enforces the sealed rules** (D-0166) while a policy is in force: calls
//!   from people who aren't contacts are answered busy (`calls.rs`), nudges neither show nor go
//!   (`core.rs`, `conversation.rs`), quiet hours keep notices back (`notify.rs`), and a chat
//!   with someone new waits for the parent's eight digits (`onboarding.rs`). The policy is
//!   checked against the key scanned at linking at every read, fetched again a minute after
//!   start and every 30 minutes, and only a newer one replaces it. A policy that ends
//!   supervision, or its date passing, lifts every rule and forgets the approvals.
//!
//! The parent never sees messages, calls or contacts: a policy is the only thing the parent
//! writes, and an approval code is shown in person.

use std::sync::Arc;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use songbird_app_core::store::Store;
use songbird_content::supervision::{
    ClientRules, PolicyKey, approval_code, approval_matches, consent_age, link_code, link_commit,
    open_rules, seal_rules, unlink_at,
};
use songbird_proto::supervision::{GROUP_APPROVAL, HIDDEN, NO_REQUESTS, Policy, UNLINK};
use songbird_types::AccountId;
use zeroize::{Zeroize, Zeroizing};

use crate::answers::{self, explain};
use crate::codes::{self, Scanned};
use crate::core::{Core, CoreError, Session, Shared};
use crate::{kv, wire};

/// What starting a chat answers when the contact needs the parent's approval: the screen then
/// shows "Ask your parent" with [`Core::supervision_pending`].
pub const NEEDS_APPROVAL: &str = "Your parent's approval is needed to message someone new.";
/// The youngest and oldest age a supervised child may enter (DEV-6).
pub const CHILD_AGES: std::ops::RangeInclusive<u8> = 6..=17;
/// Wrong approval codes allowed before a wait.
pub const APPROVAL_TRIES: u32 = 5;
/// The longest name a parent's device keeps for the child.
pub const MAX_CHILD_NAME_CHARS: usize = 64;

/// How long after the session opens the policy is first fetched (DEV-8).
const REFRESH_FIRST: Duration = Duration::from_secs(60);
/// How often it is fetched after that.
const REFRESH_EVERY: Duration = Duration::from_mins(30);
/// The latest a child's code may set supervision to end (a six-year-old under the highest age
/// of consent is about eleven years away).
const MAX_AHEAD_S: u64 = 18 * 366 * 86_400;
/// Minutes in a day.
const DAY_MIN: u32 = 24 * 60;

const ALREADY_PARENT: &str =
    "You already supervise a child from this phone. Unlink them first to link another.";
const MAIN_PHONE: &str = "Link with your parent on your main phone, the one you signed up on.";

/// The store keys (under `app.`, like every key of the core's, `kv.rs`): this device's only,
/// never synced, gone with the account.
mod key {
    /// The parent's side of a link: the policy key's seed, the link secret, the child, the
    /// last version signed and the rules.
    pub(super) const PARENT: &str = "app.supervision_parent";
    /// The child's side: the policy key and link secret scanned at linking.
    pub(super) const CHILD: &str = "app.supervision_child";
    /// The child's link in progress (the commitment scanned, the date shown, the policy read).
    pub(super) const LINKING: &str = "app.supervision_linking";
    /// The signed policy in force, as the server keeps it.
    pub(super) const POLICY: &str = "app.supervision_policy";
    /// Contacts the parent approved, hex.
    pub(super) const APPROVED: &str = "app.supervision_approved";
    /// The contact waiting for approval.
    pub(super) const PENDING: &str = "app.supervision_pending";
    /// Wrong approval codes in a row, and when typing is allowed again.
    pub(super) const TRIES: &str = "app.supervision_tries";
    /// This device's offset from UTC (minutes east), as the app last said: quiet hours are in
    /// local time.
    pub(super) const UTC_OFFSET: &str = "app.utc_offset_min";
}

// ---------------------------------------------------------------------- the public types

/// Who a supervised child may hear from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ChildContact {
    /// Approved contacts only: no message requests, and each new contact needs approval.
    #[default]
    ApprovedOnly,
    /// Contacts, and requests the child accepts.
    ContactsAndRequests,
}

/// The rules a parent sets (DEV-6), as the NSH app had them.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent switches on the parent's screen, as the NSH app had them"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParentalRules {
    /// The child's name as the parent's device shows it (empty: "Your child"). Never sent:
    /// nothing passes between the two accounts but the signed policy.
    pub child_name: String,
    pub who_can_message: ChildContact,
    /// Group invites need the parent's approval (enforced by the server).
    pub groups_need_approval: bool,
    /// Calls only from contacts.
    pub block_unknown_calls: bool,
    /// Findable by username (enforced by the server).
    pub discoverable: bool,
    /// Nudges allowed.
    pub nudges: bool,
    /// Quiet hours, minutes after local midnight; equal means none (Off, 21–07, 22–07).
    pub quiet_from_min: u32,
    pub quiet_to_min: u32,
}

impl Default for ParentalRules {
    fn default() -> Self {
        Self {
            child_name: String::new(),
            who_can_message: ChildContact::ApprovedOnly,
            groups_need_approval: true,
            block_unknown_calls: true,
            discoverable: false,
            nudges: false,
            quiet_from_min: 21 * 60,
            quiet_to_min: 7 * 60,
        }
    }
}

impl ParentalRules {
    /// Whether `other` signs into a different policy (the name stays on the parent's device).
    fn differs_in_policy(&self, other: &Self) -> bool {
        Self {
            child_name: String::new(),
            ..other.clone()
        } != Self {
            child_name: String::new(),
            ..self.clone()
        }
    }
}

/// The child this device supervises, as the parent's screens show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupervisedChild {
    /// Linking finished (both phones showed the same digits).
    pub linked: bool,
    /// The last policy version signed (0 before the child's code was scanned).
    pub version: u64,
    /// When supervision ends by itself (seconds; 0 before the child's code was scanned).
    pub unlink_at_s: u64,
    /// That date has passed: supervision ended by itself.
    pub ended: bool,
    pub rules: ParentalRules,
}

/// The parent's first policy for the child whose code was scanned.
#[derive(Clone, PartialEq, Eq)]
pub struct FirstPolicy {
    /// `SONGBIRD:POLICY:…`, for the child's phone to scan (it carries the link secret: show it
    /// only on this screen).
    pub code: String,
    /// The six digits both phones show.
    pub digits: String,
    /// When supervision ends by itself (seconds).
    pub unlink_at_s: u64,
}

impl std::fmt::Debug for FirstPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FirstPolicy")
            .field("unlink_at_s", &self.unlink_at_s)
            .finish_non_exhaustive()
    }
}

/// The eight digits that approve one contact for the child.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactApproval {
    /// The contact's account.
    pub account: [u8; 16],
    /// The username the child's phone showed.
    pub username: String,
    /// The digits for the child to type.
    pub digits: String,
}

/// The code the child's phone shows the parent's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildCode {
    /// `SONGBIRD:CHILD:<account>:<date>`.
    pub code: String,
    /// When supervision ends by itself (seconds), from the age and country entered.
    pub unlink_at_s: u64,
}

/// The parent's first policy as the child's phone read and checked it, before installing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevealedRules {
    /// The six digits this phone shows, to compare with the parent's.
    pub digits: String,
    /// Every rule it puts in force, in plain words.
    pub lines: Vec<String>,
}

/// "Rules that apply to you".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyRules {
    /// A parent supervises this account.
    pub supervised: bool,
    /// The rules, in plain words.
    pub lines: Vec<String>,
}

/// A contact waiting for the parent's approval ("Ask your parent").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingContact {
    pub account: [u8; 16],
    pub username: String,
    /// `SONGBIRD:APPROVE:…`, shown as a QR code for the parent's phone to scan.
    pub code: String,
}

/// The rules this device enforces now (a supervised child's), for the screens and for what
/// runs without the core (the iOS notification extension keeps quiet hours from these).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RulesInForce {
    pub approved_contacts_only: bool,
    pub block_unknown_calls: bool,
    pub nudges_off: bool,
    /// Quiet hours, minutes after local midnight; equal means none.
    pub quiet_from_min: u32,
    pub quiet_to_min: u32,
}

impl From<&ClientRules> for RulesInForce {
    fn from(r: &ClientRules) -> Self {
        Self {
            approved_contacts_only: r.approved_contacts_only,
            block_unknown_calls: r.block_unknown_calls,
            nudges_off: r.nudges_off,
            quiet_from_min: r.quiet_from_min,
            quiet_to_min: r.quiet_to_min,
        }
    }
}

// ---------------------------------------------------------------------- what the store keeps

/// Fixed-size bytes as hex in the store's JSON, read back without a copy left behind.
mod hex_bytes {
    use serde::de::Error as _;
    use serde::{Deserialize as _, Deserializer, Serializer};
    use zeroize::Zeroizing;

    pub(super) fn serialize<S: Serializer, const N: usize>(
        b: &[u8; N],
        s: S,
    ) -> Result<S::Ok, S::Error> {
        let h = Zeroizing::new(crate::wire::hex(b));
        s.serialize_str(&h)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>, const N: usize>(
        d: D,
    ) -> Result<[u8; N], D::Error> {
        let h = <&str>::deserialize(d)?;
        if h.len() != 2 * N {
            return Err(D::Error::custom("length"));
        }
        let mut out = [0u8; N];
        let (pairs, _) = h.as_bytes().as_chunks::<2>();
        for (o, &[hi, lo]) in out.iter_mut().zip(pairs) {
            let digit = |c: u8| char::from(c).to_digit(16);
            let (Some(hi), Some(lo)) = (digit(hi), digit(lo)) else {
                return Err(D::Error::custom("hex"));
            };
            *o = u8::try_from(hi * 16 + lo).map_err(|_| D::Error::custom("hex"))?;
        }
        Ok(out)
    }
}

/// Bytes of any length as hex (a policy: no secret).
mod hex_vec {
    use serde::de::Error as _;
    use serde::{Deserialize as _, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(b: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&crate::wire::hex(b))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let h = <&str>::deserialize(d)?;
        crate::wire::unhex(h).ok_or_else(|| D::Error::custom("hex"))
    }
}

/// The parent's side of one link (this device's only).
#[derive(Clone, Serialize, Deserialize)]
struct ParentLink {
    #[serde(with = "hex_bytes")]
    seed: [u8; 32],
    #[serde(with = "hex_bytes")]
    secret: [u8; 32],
    #[serde(with = "hex_bytes")]
    child: [u8; 16],
    /// The last policy version signed.
    version: u64,
    /// When supervision ends by itself (seconds), from the child's code.
    unlink_at_s: u64,
    /// Both phones showed the same digits.
    confirmed: bool,
    rules: ParentalRules,
}

impl Drop for ParentLink {
    fn drop(&mut self) {
        self.seed.zeroize();
        self.secret.zeroize();
    }
}

/// The child's side: the key and secret scanned from the parent's codes (this device's only).
#[derive(Clone, Serialize, Deserialize)]
struct ChildLink {
    #[serde(with = "hex_bytes")]
    policy_key: [u8; 32],
    #[serde(with = "hex_bytes")]
    secret: [u8; 32],
}

impl Drop for ChildLink {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

/// The child's link in progress.
#[derive(Clone, Default, Serialize, Deserialize)]
struct ChildLinking {
    #[serde(with = "hex_bytes")]
    commitment: [u8; 32],
    /// The date the child's code showed (0 until the age is entered).
    unlink_at_s: u64,
    /// The parent's first policy, read and checked, waiting for the digits to be compared.
    revealed: Option<Revealed>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Revealed {
    #[serde(with = "hex_vec")]
    policy: Vec<u8>,
    #[serde(with = "hex_bytes")]
    secret: [u8; 32],
}

impl Drop for Revealed {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

/// The contact waiting for approval.
#[derive(Clone, Serialize, Deserialize)]
struct Pending {
    #[serde(with = "hex_bytes")]
    account: [u8; 16],
    username: String,
}

/// Wrong approval codes in a row, and when the next may be typed (ms).
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Tries {
    wrong: u32,
    until_ms: u64,
}

/// A record holding a secret: serialized into a buffer wiped after, and kept as raw bytes.
fn put_secret<T: Serialize>(store: &Store, key: &str, v: &T) -> songbird_app_core::Result<()> {
    // Room for the largest record, so the buffer never moves (leaving a copy behind).
    let mut buf = Zeroizing::new(Vec::with_capacity(4096));
    serde_json::to_writer(&mut *buf, v).map_err(|_| songbird_app_core::Error::Malformed)?;
    kv::put_bytes(store, key, &buf)
}

/// A record [`put_secret`] kept (`None`: absent, cleared, or not what `T` reads).
fn get_secret<T: DeserializeOwned>(store: &Store, key: &str) -> Option<T> {
    let bytes = kv::get_bytes(store, key)?;
    serde_json::from_slice::<Option<T>>(&bytes).ok().flatten()
}

fn parent_link(store: &Store) -> Option<ParentLink> {
    get_secret(store, key::PARENT)
}

fn child_link(store: &Store) -> Option<ChildLink> {
    get_secret(store, key::CHILD)
}

fn stored_policy(store: &Store) -> Option<Policy> {
    let bytes = kv::get_bytes(store, key::POLICY)?;
    Policy::decode(&bytes).ok()
}

fn approved(store: &Store) -> Vec<String> {
    kv::get_or_default(store, key::APPROVED)
}

/// Forgets the approvals, the contact waiting and the wrong tries (supervision ended).
fn forget_approvals(store: &Store) -> songbird_app_core::Result<()> {
    kv::clear(store, key::APPROVED)?;
    kv::clear(store, key::PENDING)?;
    kv::clear(store, key::TRIES)
}

fn now_s() -> u64 {
    wire::now_ms() / 1000
}

// ---------------------------------------------------------------------- the dates

/// (year, month) of a day count since 1970-01-01 (Howard Hinnant's).
fn civil(days: i64) -> (i32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        i32::try_from(y).unwrap_or(i32::MAX),
        u32::try_from(m).unwrap_or(1),
    )
}

/// Days from the epoch to the first of a month (the inverse of [`civil`] on day one).
fn first_of_month(y: i32, m: u32) -> i64 {
    let y = i64::from(if m <= 2 { y - 1 } else { y });
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The birth year and month for a child who is `age` now (the month they enter it counts as
/// their birthday, so the date is never later than the real one).
fn born(age: u8, now_ms: u64) -> (i32, u32) {
    let (y, m) = civil(i64::try_from(now_ms / 86_400_000).unwrap_or(0));
    (y - i32::from(age), m)
}

/// When supervision ends for a child born then, in `country`.
fn ends(birth_year: i32, birth_month: u32, country: &str) -> Option<u64> {
    unlink_at(birth_year, birth_month, consent_age(country))
}

/// "1 March 2031".
#[must_use]
pub fn supervision_date_label(at_s: u64) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let days = i64::try_from(at_s / 86_400).unwrap_or(0);
    let (y, m) = civil(days);
    let d = days - first_of_month(y, m) + 1;
    let month = usize::try_from(m.saturating_sub(1))
        .ok()
        .and_then(|i| MONTHS.get(i))
        .copied()
        .unwrap_or_default();
    format!("{d} {month} {y}")
}

/// The minute of the day at `now_ms`, `offset_min` east of UTC.
fn local_minute(now_ms: u64, offset_min: i32) -> u32 {
    let secs = i64::try_from(now_ms / 1000).unwrap_or(0) + i64::from(offset_min) * 60;
    u32::try_from(secs.rem_euclid(86_400) / 60).unwrap_or(0)
}

// ---------------------------------------------------------------------- the policy

/// The policy key's public half.
fn public(l: &ParentLink) -> Option<[u8; 32]> {
    PolicyKey::from_seed(&l.seed).ok().map(|k| k.public())
}

/// What the parent's first code holds: a commitment to the policy key and the link secret,
/// revealed after the child's code (D-0108).
fn qr_payload(l: &ParentLink) -> Option<String> {
    Some(codes::supervise_code(&link_commit(&public(l)?, &l.secret)))
}

/// The six digits the parent's device shows for `child`.
fn digits_for(l: &ParentLink, child: &[u8; 16]) -> Option<String> {
    Some(link_code(&public(l)?, &l.secret, child))
}

/// The flags the server enforces for these rules.
fn flags(r: &ParentalRules) -> u8 {
    let mut f = 0;
    if r.who_can_message == ChildContact::ApprovedOnly {
        f |= NO_REQUESTS;
    }
    if r.groups_need_approval {
        f |= GROUP_APPROVAL;
    }
    if !r.discoverable {
        f |= HIDDEN;
    }
    f
}

/// The rules only the apps enforce.
fn client_rules(r: &ParentalRules) -> ClientRules {
    ClientRules {
        approved_contacts_only: r.who_can_message == ChildContact::ApprovedOnly,
        block_unknown_calls: r.block_unknown_calls,
        nudges_off: !r.nudges,
        quiet_from_min: r.quiet_from_min,
        quiet_to_min: r.quiet_to_min,
    }
}

/// The policy `version` for the link's rules (or the unlinking one), signed by its key.
fn sign_policy(l: &ParentLink, unlink: bool, version: u64) -> Option<Policy> {
    let key = PolicyKey::from_seed(&l.seed).ok()?;
    let mut p = Policy {
        child: AccountId::from_bytes(l.child),
        policy_key: key.public(),
        policy_version: version,
        flags: flags(&l.rules) | if unlink { UNLINK } else { 0 },
        unlink_at_s: l.unlink_at_s,
        client_rules: seal_rules(&l.secret, &l.child, version, &client_rules(&l.rules)).ok()?,
        signature: [0; 64],
    };
    key.sign(&mut p);
    Some(p)
}

/// Whether `p` is signed by the key it names, and that key is `scanned` (when there is one).
fn verify(p: &Policy, scanned: Option<&[u8; 32]>) -> bool {
    scanned.is_none_or(|k| *k == p.policy_key)
        && songbird_keys::ed25519_verify(&p.policy_key, &p.signed_bytes(), &p.signature)
}

/// Every rule a verified policy puts in force at `now_s`, in plain words.
fn rules_lines(p: &Policy, secret: Option<&[u8; 32]>, now_s: u64) -> Vec<String> {
    let mut out = Vec::new();
    if p.flags & UNLINK != 0 {
        out.push("Supervision has ended. The settings stay for you to change.".into());
        return out;
    }
    if p.unlink_at_s > 0 && now_s >= p.unlink_at_s {
        out.push(format!(
            "Supervision ended by itself on {}. The settings stay for you to change.",
            supervision_date_label(p.unlink_at_s)
        ));
        return out;
    }
    if p.flags & NO_REQUESTS != 0 {
        out.push("Only people you know can message you: no message requests".into());
    }
    if p.flags & GROUP_APPROVAL != 0 {
        out.push("Group invites need your parent's approval".into());
    }
    if p.flags & HIDDEN != 0 {
        out.push("People can't find you by username".into());
    }
    let child = *p.child.as_bytes();
    match secret.and_then(|s| open_rules(s, &child, p.policy_version, &p.client_rules).ok()) {
        Some(c) => {
            if c.approved_contacts_only {
                out.push("Each new contact needs your parent's approval".into());
            }
            if c.block_unknown_calls {
                out.push("Calls only from your contacts".into());
            }
            if c.nudges_off {
                out.push("Nudges are off".into());
            }
            if c.quiet_from_min != c.quiet_to_min {
                let t = |m: u32| format!("{:02}:{:02}", m / 60, m % 60);
                out.push(format!(
                    "Quiet hours {}–{}: no notifications",
                    t(c.quiet_from_min),
                    t(c.quiet_to_min)
                ));
            }
        }
        None if !p.client_rules.is_empty() => {
            out.push("Some rules couldn't be read on this device.".into());
        }
        None => {}
    }
    if p.unlink_at_s > 0 {
        out.push(format!(
            "Supervision ends by itself on {}",
            supervision_date_label(p.unlink_at_s)
        ));
    }
    out
}

/// Checks the first policy the child's phone scanned against the commitment it scanned first,
/// this account and the date it showed: the six digits when it holds.
fn reveal(
    c: &ChildLinking,
    account: &[u8; 16],
    secret: &[u8; 32],
    bytes: &[u8],
) -> Result<(Policy, String), CoreError> {
    let p = Policy::decode(bytes).map_err(|_| {
        CoreError::Refused("That code isn't a set of rules from your parent's phone.".into())
    })?;
    let ok = link_commit(&p.policy_key, secret) == c.commitment
        && verify(&p, Some(&p.policy_key))
        && p.child.as_bytes() == account
        && p.unlink_at_s == c.unlink_at_s
        && p.policy_version == 1
        && p.flags & UNLINK == 0;
    if !ok {
        return Err(CoreError::Refused(
            "These rules don't match the code you scanned first, so they weren't applied.".into(),
        ));
    }
    let digits = link_code(&p.policy_key, secret, account);
    Ok((p, digits))
}

// ---------------------------------------------------------------------- the rules in force

/// The policy in force here, checked against the key scanned at linking: `None` when this
/// isn't a supervised child's device, or supervision ended (unlinked, or its date passed).
fn policy_in_force(store: &Store, now_s: u64) -> Option<(Policy, ChildLink)> {
    let link = child_link(store)?;
    let p = stored_policy(store)?;
    if !verify(&p, Some(&link.policy_key)) || p.flags & UNLINK != 0 {
        return None;
    }
    if p.unlink_at_s > 0 && now_s >= p.unlink_at_s {
        return None;
    }
    Some((p, link))
}

/// The client rules in force here, opened.
fn in_force(store: &Store, now_s: u64) -> Option<ClientRules> {
    let (p, link) = policy_in_force(store, now_s)?;
    open_rules(
        &link.secret,
        p.child.as_bytes(),
        p.policy_version,
        &p.client_rules,
    )
    .ok()
}

/// Keeps a policy the server answered, when it is signed by the key scanned at linking and no
/// older than the one kept (a replayed older one never brings rules back). One that ends
/// supervision forgets the approvals.
fn keep(store: &Store, p: &Policy) -> songbird_app_core::Result<()> {
    let Some(link) = child_link(store) else {
        return Ok(());
    };
    if !verify(p, Some(&link.policy_key)) {
        log::warn!("a policy not signed by the parent's key was ignored");
        return Ok(());
    }
    let kept = stored_policy(store).filter(|old| verify(old, Some(&link.policy_key)));
    if kept.is_some_and(|old| p.policy_version < old.policy_version) {
        return Ok(());
    }
    kv::put_bytes(store, key::POLICY, &p.encode())?;
    if p.flags & UNLINK != 0 {
        forget_approvals(store)?;
    }
    Ok(())
}

/// Whether a call from `from` is answered busy: calls only from contacts, and they haven't
/// shared their profile with this account (D-0166).
pub(crate) fn blocks_call(store: &Store, from: &[u8; 16]) -> bool {
    in_force(store, now_s()).is_some_and(|r| r.block_unknown_calls)
        && store.profile_key(from).ok().flatten().is_none()
}

/// Whether nudges are off by the parent's rules.
pub(crate) fn nudges_off(store: &Store) -> bool {
    in_force(store, now_s()).is_some_and(|r| r.nudges_off)
}

/// Whether `now_ms` is inside quiet hours, in this device's local time.
pub(crate) fn quiet_at(store: &Store, now_ms: u64) -> bool {
    in_force(store, now_ms / 1000).is_some_and(|r| {
        let offset: i32 = kv::get(store, key::UTC_OFFSET).unwrap_or(0);
        r.quiet(local_minute(now_ms, offset))
    })
}

/// Whether this account may start a chat with `account` now: always, unless each new contact
/// needs approval and this one is new (no chat yet) and not approved. Then it waits for
/// approval ([`Core::supervision_pending`]).
pub(crate) fn may_start(store: &Store, account: &[u8; 16], username: &str) -> bool {
    let needs = in_force(store, now_s()).is_some_and(|r| r.approved_contacts_only);
    if !needs || approved(store).contains(&wire::hex(account)) {
        return true;
    }
    let known = store
        .chats()
        .is_ok_and(|rows| rows.iter().any(|c| !c.group && c.id == *account));
    if known {
        return true;
    }
    let pending = Pending {
        account: *account,
        username: username.trim().trim_start_matches('@').to_owned(),
    };
    if let Err(e) = put_secret(store, key::PENDING, &pending) {
        log::warn!("the contact waiting for approval couldn't be kept: {e}");
    }
    false
}

/// Checks the digits the parent's phone showed for `account`; on a match the contact is
/// approved on this device. Five wrong codes in a row make the next wait a minute, doubling.
fn approve(store: &Store, account: &[u8; 16], typed: &str, now_ms: u64) -> Result<(), CoreError> {
    let tries: Tries = kv::get_or_default(store, key::TRIES);
    if now_ms < tries.until_ms {
        return Err(CoreError::Refused(format!(
            "Too many tries. Try again in {} s.",
            (tries.until_ms - now_ms).div_ceil(1000)
        )));
    }
    let (p, link) = policy_in_force(store, now_ms / 1000)
        .ok_or_else(|| CoreError::Refused("Supervision isn't on for this phone.".into()))?;
    if !approval_matches(&link.secret, p.child.as_bytes(), account, typed) {
        let wrong = tries.wrong.saturating_add(1);
        let wait = if wrong >= APPROVAL_TRIES {
            60_000u64 << (wrong - APPROVAL_TRIES).min(10)
        } else {
            0
        };
        kv::put(
            store,
            key::TRIES,
            &Tries {
                wrong,
                until_ms: now_ms + wait,
            },
        )?;
        return Err(CoreError::Refused(
            "Those digits don't match. Check them on your parent's phone.".into(),
        ));
    }
    kv::clear(store, key::TRIES)?;
    let mut list = approved(store);
    let hex = wire::hex(account);
    if !list.contains(&hex) {
        list.push(hex);
    }
    kv::put(store, key::APPROVED, &list)?;
    if get_secret::<Pending>(store, key::PENDING).is_some_and(|w| w.account == *account) {
        kv::clear(store, key::PENDING)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------- the server

/// The reason word in an api answer.
fn word(body: &[u8]) -> String {
    serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("error").and_then(|w| w.as_str()).map(str::to_owned))
        .unwrap_or_default()
}

/// `PUT /v1/supervision`, signed by this device: the first policy, from the child's main
/// phone.
async fn upload(net: &crate::net::CoreNet, p: &Policy) -> Result<(), CoreError> {
    let r = answers::call(net, "PUT", "/v1/supervision", Some(p.encode())).await?;
    match (r.status, word(&r.body).as_str()) {
        (200..=299, _) => Ok(()),
        (409, _) => Err(CoreError::Refused(
            "A parent already supervises this account, or newer rules are in force.".into(),
        )),
        (403, "primary") => Err(CoreError::Refused(MAIN_PHONE.into())),
        (403, "signature") => Err(CoreError::Refused(
            "The rules' signature didn't check out, so they weren't applied.".into(),
        )),
        (status, _) => Err(explain(status, &r.body)),
    }
}

/// `PUT /v1/supervision/update`, unsigned (D-0108): a later policy from the parent's device,
/// authorized by the parent's signature alone. It goes on a connection of its own, so the
/// server can't tie it to the parent's account by a kept connection either.
async fn send_update(shared: &Shared, p: &Policy) -> Result<crate::http::Response, CoreError> {
    let api = shared.unsigned_api()?;
    let body = p.encode();
    let deadline = crate::net::api_deadline(body.len());
    api.unsigned(
        "PUT",
        "/v1/supervision/update",
        Some(("application/octet-stream", body)),
        deadline,
    )
    .await
    .map_err(|_| CoreError::Messenger(songbird_app_core::Error::Network))
}

/// What an update's refusal means.
fn update_refused(r: &crate::http::Response) -> CoreError {
    match (r.status, word(&r.body).as_str()) {
        (409, "date") => CoreError::Refused(
            "Supervision can only end sooner than the date set when you linked.".into(),
        ),
        (409, _) => CoreError::Refused(
            "Newer rules are already in force. Open Parental controls again.".into(),
        ),
        (403, _) => CoreError::Refused(
            "Your child's account didn't take these rules. Supervision may have ended.".into(),
        ),
        (status, _) => explain(status, &r.body),
    }
}

/// `GET /v1/supervision`: the policy in force on the server (`None`: none).
async fn fetch(net: &crate::net::CoreNet) -> Result<Option<Policy>, CoreError> {
    let r = answers::call(net, "GET", "/v1/supervision", None).await?;
    match r.status {
        404 => Ok(None),
        200 => Policy::decode(&r.body)
            .map(Some)
            .map_err(|_| CoreError::Refused("The server's copy of the rules is damaged.".into())),
        status => Err(explain(status, &r.body)),
    }
}

/// Fetches the policy and keeps it, on a supervised child's device.
async fn refresh(s: &Session) -> Result<(), CoreError> {
    let linked = s.actor.with(|m| child_link(&m.store).is_some()).await?;
    if !linked {
        return Ok(());
    }
    if let Some(p) = fetch(&s.net).await? {
        s.actor.with(move |m| keep(&m.store, &p)).await??;
    }
    Ok(())
}

/// Fetches the policy a minute after the session opens and every 30 minutes, for as long as
/// the session lives.
pub(crate) fn schedule(shared: &Arc<Shared>) {
    let Some(session) = shared.current_session() else {
        return;
    };
    let session = Arc::downgrade(&session);
    shared.handle.spawn(async move {
        tokio::time::sleep(REFRESH_FIRST).await;
        loop {
            let Some(s) = session.upgrade() else {
                return;
            };
            if let Err(e) = refresh(&s).await {
                log::info!("the parent's rules weren't fetched: {e}");
            }
            drop(s);
            tokio::time::sleep(REFRESH_EVERY).await;
        }
    });
}

// ---------------------------------------------------------------------- the core's commands

fn not_linked() -> CoreError {
    CoreError::Refused("Start by linking your child's phone.".into())
}

impl Core {
    fn my_account(&self) -> Result<[u8; 16], CoreError> {
        self.account()
            .get()
            .map(|a| a.id)
            .ok_or(CoreError::NoAccount)
    }

    // ------------------------------------------------------------------ the parent's side

    /// On the parent's device: starts linking a child and gives the first code to show
    /// (`SONGBIRD:SUPERVISE:…`, a commitment to a fresh policy key and link secret). A link
    /// whose first policy is signed keeps its key (the child may have installed it); one in
    /// force is never replaced.
    ///
    /// # Errors
    /// [`CoreError::Refused`] when this device already supervises a child; the store's.
    pub async fn start_supervising(&self) -> Result<String, CoreError> {
        let s = self.session()?;
        s.actor
            .with(|m| {
                let old = parent_link(&m.store);
                if let Some(l) = &old {
                    if l.confirmed || l.version >= 2 {
                        return Err(CoreError::Refused(ALREADY_PARENT.into()));
                    }
                    if l.version == 1 {
                        return qr_payload(l).ok_or(CoreError::Invalid("the key couldn't be made"));
                    }
                }
                let l = ParentLink {
                    seed: wire::random(),
                    secret: wire::random(),
                    child: [0; 16],
                    version: 0,
                    unlink_at_s: 0,
                    confirmed: false,
                    rules: old.map(|o| o.rules.clone()).unwrap_or_default(),
                };
                put_secret(&m.store, key::PARENT, &l)?;
                qr_payload(&l).ok_or(CoreError::Invalid("the key couldn't be made"))
            })
            .await?
    }

    /// On the parent's device, after scanning the child's code: the first policy for that
    /// child (version 1, with the date the child's phone worked out and the rules set so far),
    /// signed, as the code the child's phone scans, and the six digits to compare. Scanning
    /// the same child again signs the same version.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for another code; [`CoreError::Refused`] without a link started.
    pub async fn scan_child_code(&self, text: String) -> Result<FirstPolicy, CoreError> {
        let Some(Scanned::Child {
            account,
            unlink_at_s,
        }) = codes::parse(&text)
        else {
            return Err(CoreError::Invalid(
                "That isn't the code from your child's phone.",
            ));
        };
        if account == self.my_account()? {
            return Err(CoreError::Invalid("That's this phone's own code."));
        }
        let now = now_s();
        if unlink_at_s <= now || unlink_at_s > now + MAX_AHEAD_S {
            return Err(CoreError::Invalid(
                "That code's end date isn't one a child's phone would show.",
            ));
        }
        let s = self.session()?;
        s.actor
            .with(move |m| {
                let mut l = parent_link(&m.store)
                    .filter(|l| {
                        !l.confirmed && (l.version == 0 || (l.version == 1 && l.child == account))
                    })
                    .ok_or_else(|| {
                        CoreError::Refused("Start linking again from Parental controls.".into())
                    })?;
                l.child = account;
                l.unlink_at_s = unlink_at_s;
                let p = sign_policy(&l, false, 1)
                    .ok_or(CoreError::Invalid("the rules couldn't be signed"))?;
                l.version = 1;
                put_secret(&m.store, key::PARENT, &l)?;
                Ok(FirstPolicy {
                    code: codes::policy_code(&l.secret, &p.encode()),
                    digits: digits_for(&l, &account)
                        .ok_or(CoreError::Invalid("the key couldn't be made"))?,
                    unlink_at_s,
                })
            })
            .await?
    }

    /// On the parent's device: both phones showed the same six digits; the link is kept.
    ///
    /// # Errors
    /// [`CoreError::Refused`] when no first policy waits; the store's.
    pub async fn confirm_supervision(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(|m| {
                let mut l = parent_link(&m.store)
                    .filter(|l| l.version == 1 && !l.confirmed)
                    .ok_or_else(|| CoreError::Refused("Scan your child's code first.".into()))?;
                l.confirmed = true;
                Ok(put_secret(&m.store, key::PARENT, &l)?)
            })
            .await?
    }

    /// On the parent's device: the digits didn't match (or linking was left): the link is
    /// dropped, and the next attempt starts with a fresh key. A confirmed link stays.
    ///
    /// # Errors
    /// The store's.
    pub async fn abandon_supervision(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(|m| {
                if parent_link(&m.store).is_some_and(|l| !l.confirmed) {
                    kv::clear(&m.store, key::PARENT)?;
                }
                Ok(())
            })
            .await?
    }

    /// On the parent's device: the child it supervises (or is linking), and the rules.
    ///
    /// # Errors
    /// The core's.
    pub async fn supervised_child(&self) -> Result<Option<SupervisedChild>, CoreError> {
        let s = self.session()?;
        let now = now_s();
        Ok(s.actor
            .with(move |m| {
                parent_link(&m.store).map(|l| SupervisedChild {
                    linked: l.confirmed,
                    version: l.version,
                    unlink_at_s: l.unlink_at_s,
                    ended: l.unlink_at_s > 0 && now >= l.unlink_at_s,
                    rules: l.rules.clone(),
                })
            })
            .await?)
    }

    /// On the parent's device: sets the rules. Before the child's code is scanned they go
    /// into the first policy; once linked, a newer policy is signed and sent at once, and kept
    /// only when the server took it. Between the two (the digits not compared yet) they can't
    /// change.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for times outside a day or a long name; [`CoreError::Refused`]
    /// with no link, mid-linking, after the end date, or when the server refused.
    pub async fn set_child_rules(&self, rules: ParentalRules) -> Result<(), CoreError> {
        if rules.quiet_from_min >= DAY_MIN || rules.quiet_to_min >= DAY_MIN {
            return Err(CoreError::Invalid("quiet hours are times of day"));
        }
        let mut rules = rules;
        rules.child_name = rules.child_name.trim().to_owned();
        if rules.child_name.chars().count() > MAX_CHILD_NAME_CHARS {
            return Err(CoreError::Invalid("the name is at most 64 characters"));
        }
        let s = self.session()?;
        let now = now_s();
        let next = rules.clone();
        // The next policy to send, when one must go: signed on the actor, sent off it.
        let send = s
            .actor
            .with(move |m| {
                let mut l = parent_link(&m.store).ok_or_else(not_linked)?;
                if !l.confirmed && l.version == 1 {
                    return Err(CoreError::Refused(
                        "Compare the six digits on both phones first.".into(),
                    ));
                }
                let changed = l.rules.differs_in_policy(&next);
                if !l.confirmed || !changed {
                    l.rules = next;
                    put_secret(&m.store, key::PARENT, &l)?;
                    return Ok(None);
                }
                if l.unlink_at_s > 0 && now >= l.unlink_at_s {
                    return Err(CoreError::Refused(
                        "Supervision has ended by itself, so rules can't change.".into(),
                    ));
                }
                l.rules = next;
                let version = l.version + 1;
                sign_policy(&l, false, version)
                    .map(|p| Some((p, version)))
                    .ok_or(CoreError::Invalid("the rules couldn't be signed"))
            })
            .await??;
        let Some((policy, version)) = send else {
            return Ok(());
        };
        let r = send_update(self.shared(), &policy).await?;
        if !(200..300).contains(&r.status) {
            return Err(update_refused(&r));
        }
        s.actor
            .with(move |m| {
                let mut l = parent_link(&m.store).ok_or_else(not_linked)?;
                l.rules = rules;
                l.version = l.version.max(version);
                Ok(put_secret(&m.store, key::PARENT, &l)?)
            })
            .await?
    }

    /// On the parent's device: ends supervision now with a newer policy that unlinks, then
    /// forgets the link. When supervision already ended (its date, or the child's account
    /// gone), the link is only forgotten.
    ///
    /// # Errors
    /// [`CoreError::Refused`] with no link or when the server refused (the link stays).
    pub async fn unlink_child(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        let now = now_s();
        let send = s
            .actor
            .with(move |m| {
                let l = parent_link(&m.store).ok_or_else(not_linked)?;
                let ended = l.unlink_at_s > 0 && now >= l.unlink_at_s;
                if !l.confirmed || ended {
                    kv::clear(&m.store, key::PARENT)?;
                    return Ok(None);
                }
                sign_policy(&l, true, l.version + 1)
                    .map(Some)
                    .ok_or(CoreError::Invalid("the rules couldn't be signed"))
            })
            .await??;
        let Some(policy) = send else {
            return Ok(());
        };
        let r = send_update(self.shared(), &policy).await?;
        // 403: no policy in force (this signature is good), so there is nothing to end.
        if !(200..300).contains(&r.status) && r.status != 403 {
            return Err(update_refused(&r));
        }
        s.actor
            .with(|m| Ok(kv::clear(&m.store, key::PARENT)?))
            .await?
    }

    /// On the parent's device, after scanning the code the child's phone shows for a new
    /// contact: the eight digits that approve that contact, made from the link secret.
    /// Nothing goes through the server.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for another code; [`CoreError::Refused`] with no child linked.
    pub async fn approval_digits(&self, text: String) -> Result<ContactApproval, CoreError> {
        let Some(Scanned::Approve { account, username }) = codes::parse(&text) else {
            return Err(CoreError::Invalid(
                "That isn't an approval code from your child's phone.",
            ));
        };
        let s = self.session()?;
        s.actor
            .with(move |m| {
                let l = parent_link(&m.store)
                    .filter(|l| l.version >= 1)
                    .ok_or_else(not_linked)?;
                let digits = approval_code(&l.secret, &l.child, &account)
                    .map_err(|_| CoreError::Invalid("the code couldn't be made"))?;
                Ok(ContactApproval {
                    account,
                    username,
                    digits,
                })
            })
            .await?
    }

    /// On the parent's device: what the child's phone shows for the rules set now ("Preview
    /// what your child sees"), signed and checked as the child's phone checks them.
    ///
    /// # Errors
    /// [`CoreError::Refused`] with no link.
    pub async fn preview_child_rules(&self) -> Result<Vec<String>, CoreError> {
        let s = self.session()?;
        let now = now_s();
        s.actor
            .with(move |m| {
                let l = parent_link(&m.store).ok_or_else(not_linked)?;
                let p = sign_policy(&l, false, l.version.max(1))
                    .ok_or(CoreError::Invalid("the rules couldn't be signed"))?;
                if !verify(&p, public(&l).as_ref()) {
                    return Err(CoreError::Invalid("the rules' signature didn't check out"));
                }
                Ok(rules_lines(&p, Some(&l.secret), now))
            })
            .await?
    }

    // ------------------------------------------------------------------ the child's side

    /// On the child's main phone: the parent's first code was scanned.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for another code; [`CoreError::Refused`] on a linked device, or
    /// when a parent already supervises this account.
    pub async fn scan_parent_code(&self, text: String) -> Result<(), CoreError> {
        let s = self.session()?;
        if !self.is_main_device() {
            return Err(CoreError::Refused(MAIN_PHONE.into()));
        }
        let Some(Scanned::Supervise(commitment)) = codes::parse(&text) else {
            return Err(CoreError::Invalid(
                "That isn't the code from your parent's phone.",
            ));
        };
        let now = now_s();
        s.actor
            .with(move |m| {
                if policy_in_force(&m.store, now).is_some() {
                    return Err(CoreError::Refused(
                        "A parent already supervises this account.".into(),
                    ));
                }
                let linking = ChildLinking {
                    commitment,
                    ..ChildLinking::default()
                };
                Ok(put_secret(&m.store, key::LINKING, &linking)?)
            })
            .await?
    }

    /// On the child's phone, after the parent's code: the code to show the parent's phone,
    /// with the date supervision ends, worked out here from the child's `age` (6 to 17) and
    /// `country` (ISO 3166 two letters) and its age of digital consent. Neither the age nor
    /// the birth month is kept or sent: only the date.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for an age or country that isn't one; [`CoreError::Refused`]
    /// before the parent's code, or when supervision would already have ended.
    pub async fn child_link_code(&self, age: u8, country: String) -> Result<ChildCode, CoreError> {
        if !CHILD_AGES.contains(&age) {
            return Err(CoreError::Invalid("Enter an age from 6 to 17."));
        }
        let country = country.trim().to_ascii_uppercase();
        if country.len() != 2 || !country.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(CoreError::Invalid("A country is its two-letter code."));
        }
        let account = self.my_account()?;
        let now_ms = wire::now_ms();
        let (year, month) = born(age, now_ms);
        let unlink_at_s = ends(year, month, &country)
            .filter(|at| *at > now_ms / 1000)
            .ok_or_else(|| {
                CoreError::Refused("Supervision would already have ended at that age.".into())
            })?;
        let s = self.session()?;
        s.actor
            .with(move |m| {
                let mut linking: ChildLinking =
                    get_secret(&m.store, key::LINKING).ok_or_else(|| {
                        CoreError::Refused("Scan the code on your parent's phone first.".into())
                    })?;
                linking.unlink_at_s = unlink_at_s;
                linking.revealed = None;
                put_secret(&m.store, key::LINKING, &linking)?;
                Ok(ChildCode {
                    code: codes::child_code(&account, unlink_at_s),
                    unlink_at_s,
                })
            })
            .await?
    }

    /// On the child's phone: the parent's signed first policy was scanned. It is checked
    /// against the commitment scanned first, this account and the date shown; the answer is
    /// the six digits to compare and the rules it puts in force. Nothing is installed yet.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for another code; [`CoreError::Refused`] when it doesn't match.
    pub async fn scan_parent_rules(&self, text: String) -> Result<RevealedRules, CoreError> {
        let Some(Scanned::Policy { secret, policy }) = codes::parse(&text) else {
            return Err(CoreError::Invalid(
                "That isn't a set of rules from your parent's phone.",
            ));
        };
        let account = self.my_account()?;
        let s = self.session()?;
        let now = now_s();
        s.actor
            .with(move |m| {
                let mut linking: ChildLinking = get_secret(&m.store, key::LINKING)
                    .filter(|l: &ChildLinking| l.unlink_at_s > 0)
                    .ok_or_else(|| {
                        CoreError::Refused("Show your code to your parent's phone first.".into())
                    })?;
                let (p, digits) = reveal(&linking, &account, &secret, &policy)?;
                let lines = rules_lines(&p, Some(&*secret), now);
                linking.revealed = Some(Revealed {
                    policy,
                    secret: *secret,
                });
                put_secret(&m.store, key::LINKING, &linking)?;
                Ok(RevealedRules { digits, lines })
            })
            .await?
    }

    /// On the child's main phone, once both phones showed the same six digits: installs the
    /// policy (`PUT /v1/supervision`) and keeps the key and secret. The answer is the rules
    /// now in force.
    ///
    /// # Errors
    /// [`CoreError::Refused`] before the rules were scanned, or when the server refused.
    pub async fn install_parent_rules(&self) -> Result<Vec<String>, CoreError> {
        let s = self.session()?;
        if !self.is_main_device() {
            return Err(CoreError::Refused(MAIN_PHONE.into()));
        }
        let linking = s
            .actor
            .with(|m| get_secret::<ChildLinking>(&m.store, key::LINKING))
            .await?;
        let Some(revealed) = linking.and_then(|l| l.revealed.clone()) else {
            return Err(CoreError::Refused(
                "Scan the rules on your parent's phone first.".into(),
            ));
        };
        let p = Policy::decode(&revealed.policy).map_err(|_| {
            CoreError::Refused("Those rules can't be read. Start linking again.".into())
        })?;
        upload(&s.net, &p).await?;
        let now = now_s();
        s.actor
            .with(move |m| {
                forget_approvals(&m.store)?;
                let link = ChildLink {
                    policy_key: p.policy_key,
                    secret: revealed.secret,
                };
                put_secret(&m.store, key::CHILD, &link)?;
                kv::put_bytes(&m.store, key::POLICY, &p.encode())?;
                kv::clear(&m.store, key::LINKING)?;
                Ok(rules_lines(&p, Some(&link.secret), now))
            })
            .await?
    }

    /// On the child's phone: linking was left before installing.
    ///
    /// # Errors
    /// The store's.
    pub async fn cancel_child_link(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .with(|m| Ok(kv::clear(&m.store, key::LINKING)?))
            .await?
    }

    /// "Rules that apply to you": the server's policy, checked against the key this phone
    /// scanned (and kept when newer), or the one kept here when the server can't be reached.
    ///
    /// # Errors
    /// The server's or the network's, when nothing is kept here either.
    pub async fn rules_for_me(&self) -> Result<MyRules, CoreError> {
        let s = self.session()?;
        let fetched = fetch(&s.net).await;
        let now = now_s();
        s.actor
            .with(move |m| {
                let link = child_link(&m.store);
                match fetched {
                    Ok(Some(p)) => match &link {
                        // The server's copy is checked only against a key this phone scanned
                        // itself (D-0108): another device of the child can't check it.
                        None => {
                            return Ok(MyRules {
                                supervised: true,
                                lines: vec![
                                    "This device didn't link with your parent, so it can't check these rules. Open them on the phone that did.".into(),
                                ],
                            });
                        }
                        Some(l) if !verify(&p, Some(&l.policy_key)) => {
                            return Ok(MyRules {
                                supervised: policy_in_force(&m.store, now).is_some(),
                                lines: vec![
                                    "These rules aren't signed by the parent you linked with, so none of them apply.".into(),
                                ],
                            });
                        }
                        Some(_) => keep(&m.store, &p)?,
                    },
                    Ok(None) => {}
                    Err(e) if stored_policy(&m.store).is_none() => return Err(e),
                    Err(e) => log::info!("the rules were read from this device: {e}"),
                }
                let shown = link.as_ref().zip(stored_policy(&m.store)).and_then(|(l, p)| {
                    verify(&p, Some(&l.policy_key)).then(|| rules_lines(&p, Some(&l.secret), now))
                });
                Ok(match shown {
                    Some(lines) => MyRules {
                        supervised: policy_in_force(&m.store, now).is_some(),
                        lines,
                    },
                    None => MyRules {
                        supervised: false,
                        lines: vec!["No parent supervises this account.".into()],
                    },
                })
            })
            .await?
    }

    /// The rules this device enforces now: `None` unless it is a supervised child's (with a
    /// policy in force).
    ///
    /// # Errors
    /// The core's.
    pub async fn supervision_rules(&self) -> Result<Option<RulesInForce>, CoreError> {
        let s = self.session()?;
        let now = now_s();
        Ok(s.actor
            .with(move |m| in_force(&m.store, now).as_ref().map(RulesInForce::from))
            .await?)
    }

    /// Whether this account may start a chat with `account` (`username` as typed). When it
    /// may not, the contact waits for the parent's approval ([`Self::supervision_pending`]).
    /// [`Self::find`] checks this itself and answers [`NEEDS_APPROVAL`].
    ///
    /// # Errors
    /// The core's.
    pub async fn supervision_may_start(
        &self,
        account: [u8; 16],
        username: String,
    ) -> Result<bool, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .with(move |m| may_start(&m.store, &account, &username))
            .await?)
    }

    /// The contact waiting for the parent's approval, with the code to show ("Ask your
    /// parent"): `None` when none waits or approval isn't needed.
    ///
    /// # Errors
    /// The core's.
    pub async fn supervision_pending(&self) -> Result<Option<PendingContact>, CoreError> {
        let s = self.session()?;
        let now = now_s();
        Ok(s.actor
            .with(move |m| {
                let needs = in_force(&m.store, now).is_some_and(|r| r.approved_contacts_only);
                let w: Pending = get_secret(&m.store, key::PENDING).filter(|_| needs)?;
                Some(PendingContact {
                    code: codes::approve_code(&w.account, &w.username),
                    account: w.account,
                    username: w.username.clone(),
                })
            })
            .await?)
    }

    /// Checks the eight digits the parent's phone showed for `account`; on a match the
    /// contact is approved on this device (until supervision ends) and a chat may start.
    ///
    /// # Errors
    /// [`CoreError::Refused`] for digits that don't match, too many tries (the wait in the
    /// words), or no supervision.
    pub async fn approve_contact(
        &self,
        account: [u8; 16],
        digits: String,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        let digits = Zeroizing::new(digits);
        s.actor
            .with(move |m| approve(&m.store, &account, &digits, wire::now_ms()))
            .await?
    }

    /// This device's offset from UTC, in minutes east (quiet hours are in local time). The
    /// app says it at launch, when it comes back to the front and when the time zone or the
    /// daylight-saving offset changes.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] outside ±14 hours; the store's.
    pub async fn set_utc_offset(&self, minutes: i32) -> Result<(), CoreError> {
        if !(-14 * 60..=14 * 60).contains(&minutes) {
            return Err(CoreError::Invalid("an offset is within 14 hours of UTC"));
        }
        let s = self.session()?;
        s.actor
            .with(move |m| {
                if kv::get::<i32>(&m.store, key::UTC_OFFSET) != Some(minutes) {
                    kv::put(&m.store, key::UTC_OFFSET, &minutes)?;
                }
                Ok(())
            })
            .await?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        Store::memory(&[3; 32]).unwrap()
    }

    fn link(rules: ParentalRules) -> ParentLink {
        ParentLink {
            seed: [3; 32],
            secret: [4; 32],
            child: [5; 16],
            version: 0,
            unlink_at_s: ends(2014, 6, "RO").unwrap_or(0),
            confirmed: true,
            rules,
        }
    }

    /// A child's phone linked to `l`, with `l`'s policy `version` kept.
    fn linked(store: &Store, l: &ParentLink, version: u64) {
        let child = ChildLink {
            policy_key: public(l).unwrap(),
            secret: l.secret,
        };
        put_secret(store, key::CHILD, &child).unwrap();
        keep(store, &sign_policy(l, false, version).unwrap()).unwrap();
    }

    #[test]
    fn rules_become_server_flags_and_sealed_client_rules() {
        let mut r = ParentalRules::default();
        assert_eq!(flags(&r), NO_REQUESTS | GROUP_APPROVAL | HIDDEN);
        r.who_can_message = ChildContact::ContactsAndRequests;
        r.groups_need_approval = false;
        r.discoverable = true;
        assert_eq!(flags(&r), 0);
        let c = client_rules(&ParentalRules::default());
        assert_eq!((c.quiet_from_min, c.quiet_to_min), (21 * 60, 7 * 60));
        assert!(c.nudges_off && c.block_unknown_calls && c.approved_contacts_only);
        // The name is the parent's device's own: changing it signs nothing new.
        let named = ParentalRules {
            child_name: "Maria".into(),
            ..ParentalRules::default()
        };
        assert!(!named.differs_in_policy(&ParentalRules::default()));
        assert!(r.differs_in_policy(&ParentalRules::default()));
    }

    #[test]
    fn the_child_verifies_and_lists_every_rule() {
        let l = link(ParentalRules::default());
        let p = sign_policy(&l, false, 1).unwrap();
        let decoded = Policy::decode(&p.encode()).unwrap();
        let key = public(&l).unwrap();
        assert!(verify(&decoded, Some(&key)));
        // A key the child didn't scan, or a changed byte, fails.
        assert!(!verify(&decoded, Some(&[0; 32])));
        let mut bad = decoded.clone();
        bad.flags ^= HIDDEN;
        assert!(!verify(&bad, None));
        let now = 1_800_000_000;
        let shown = rules_lines(&decoded, Some(&l.secret), now);
        assert_eq!(shown.len(), 8, "{shown:?}");
        assert!(shown.iter().any(|r| r.contains("Quiet hours 21:00–07:00")));
        assert!(
            shown
                .iter()
                .any(|r| r.starts_with("Supervision ends by itself on 1 July 2030"))
        );
        // Without the link secret the client rules are not readable.
        assert!(
            rules_lines(&decoded, Some(&[9; 32]), now)
                .iter()
                .any(|r| r.contains("couldn't be read"))
        );
        // After the date, one line says it ended.
        let after = rules_lines(&decoded, Some(&l.secret), l.unlink_at_s);
        assert_eq!(after.len(), 1);
        assert!(after[0].starts_with("Supervision ended by itself on 1 July 2030"));
    }

    #[test]
    fn unlinking_is_a_newer_signed_policy() {
        let l = link(ParentalRules::default());
        let first = sign_policy(&l, false, 1).unwrap();
        let last = sign_policy(&l, true, 2).unwrap();
        assert!(last.policy_version > first.policy_version);
        assert!(verify(&last, None));
        assert_eq!(rules_lines(&last, Some(&l.secret), 0).len(), 1);
    }

    /// The child's phone takes only the first policy for this account, signed by the key it
    /// was committed to, with the date it computed.
    #[test]
    fn a_child_accepts_only_the_first_policy_meant_for_it() {
        let mut parent = link(ParentalRules::default());
        let child = ChildLinking {
            commitment: link_commit(&public(&parent).unwrap(), &parent.secret),
            unlink_at_s: 1_900_000_000,
            revealed: None,
        };
        assert_eq!(
            codes::parse(&qr_payload(&parent).unwrap()),
            Some(Scanned::Supervise(child.commitment))
        );
        parent.child = [7; 16];
        parent.unlink_at_s = 1_900_000_000;
        let first = sign_policy(&parent, false, 1).unwrap();
        let (_, digits) = reveal(&child, &[7; 16], &parent.secret, &first.encode()).unwrap();
        // Both screens show the same digits.
        assert_eq!(Some(digits), digits_for(&parent, &[7; 16]));
        let shown = codes::policy_code(&parent.secret, &first.encode());
        assert_eq!(
            codes::parse(&shown),
            Some(Scanned::Policy {
                secret: Zeroizing::new(parent.secret),
                policy: first.encode()
            })
        );
        assert_eq!(
            codes::parse(&codes::child_code(&[7; 16], 1_900_000_000)),
            Some(Scanned::Child {
                account: [7; 16],
                unlink_at_s: 1_900_000_000
            })
        );
        let refused = |p: &ParentLink, version: u64, unlink: bool| {
            let pol = sign_policy(p, unlink, version).unwrap();
            reveal(&child, &[7; 16], &p.secret, &pol.encode()).is_err()
        };
        assert!(refused(&parent, 2, false), "not the first");
        assert!(refused(&parent, 1, true), "an unlinking");
        let mut other = parent.clone();
        other.child = [8; 16];
        assert!(refused(&other, 1, false), "another account");
        let mut other = parent.clone();
        other.unlink_at_s = 2_000_000_000;
        assert!(refused(&other, 1, false), "another date");
        // Another key or secret than the ones committed to: refused, even if self-consistent.
        let mut other = parent.clone();
        other.seed = [9; 32];
        assert!(refused(&other, 1, false), "another key");
        let mut other = parent.clone();
        other.secret = [9; 32];
        assert!(refused(&other, 1, false), "another secret");
        assert!(reveal(&child, &[7; 16], &parent.secret, b"junk").is_err());
    }

    #[test]
    fn the_first_code_commits_without_showing_the_key_or_secret() {
        let l = link(ParentalRules::default());
        let key = public(&l).unwrap();
        assert_eq!(
            digits_for(&l, &l.child),
            Some(link_code(&key, &l.secret, &l.child))
        );
        assert_eq!(digits_for(&l, &l.child).unwrap().len(), 6);
        let shown = qr_payload(&l).unwrap().to_ascii_lowercase();
        assert!(!shown.contains(&wire::hex(&l.secret)));
        assert!(!shown.contains(&wire::hex(&key)));
    }

    #[test]
    fn dates() {
        // 2026-11-18 is 20,775 days after the epoch.
        assert_eq!(civil(20_775), (2026, 11));
        assert_eq!(born(12, 20_775 * 86_400_000), (2014, 11));
        // Romania's age of consent is 16: the first of the month after.
        assert_eq!(
            supervision_date_label(ends(2014, 6, "RO").unwrap()),
            "1 July 2030"
        );
        assert_eq!(
            supervision_date_label(ends(2014, 12, "DE").unwrap()),
            "1 January 2031"
        );
        // Local minutes, east and west of UTC, across midnight.
        let midnight_utc = 20_775 * 86_400_000;
        assert_eq!(local_minute(midnight_utc, 0), 0);
        assert_eq!(local_minute(midnight_utc, 120), 120);
        assert_eq!(local_minute(midnight_utc, -60), 23 * 60);
    }

    #[test]
    fn secrets_round_trip_through_the_store() {
        let store = store();
        let l = link(ParentalRules::default());
        put_secret(&store, key::PARENT, &l).unwrap();
        let back = parent_link(&store).unwrap();
        assert_eq!(
            (back.seed, back.secret, back.child),
            (l.seed, l.secret, l.child)
        );
        assert_eq!(back.rules, l.rules);
        kv::clear(&store, key::PARENT).unwrap();
        assert!(parent_link(&store).is_none());
    }

    /// D-0166 on the store: the rules hold while a policy is in force, a forged or older one
    /// never replaces it, approvals take the parent's digits, and unlinking lifts everything.
    #[test]
    fn the_childs_app_enforces_the_rules_and_approvals_take_the_parents_digits() {
        let store = store();
        let r = ParentalRules {
            block_unknown_calls: true,
            nudges: false,
            ..ParentalRules::default()
        };
        let mut l = link(r.clone());
        l.unlink_at_s = 0;
        assert!(!nudges_off(&store) && !blocks_call(&store, &[9; 16]));
        linked(&store, &l, 1);
        assert!(nudges_off(&store));
        assert!(blocks_call(&store, &[9; 16]), "no profile shared: busy");

        let contact = [9u8; 16];
        assert!(!may_start(&store, &contact, "@ana"));
        let w: Pending = get_secret(&store, key::PENDING).unwrap();
        assert_eq!((w.account, w.username.as_str()), (contact, "ana"));
        let now = wire::now_ms();
        assert!(approve(&store, &contact, "00000000", now).is_err());
        let code = |c: &[u8; 16]| approval_code(&l.secret, &l.child, c).unwrap();
        // Another contact's digits don't approve this one.
        assert!(approve(&store, &contact, &code(&[8; 16]), now).is_err());
        assert!(approve(&store, &contact, &code(&contact), now).is_ok());
        assert!(may_start(&store, &contact, "ana"));
        assert!(get_secret::<Pending>(&store, key::PENDING).is_none());

        // A forged policy (another key) is ignored; an older one never replaces a newer one.
        let loose = ParentalRules {
            block_unknown_calls: false,
            ..ParentalRules::default()
        };
        let mut forged = l.clone();
        forged.seed = [7; 32];
        forged.rules = loose.clone();
        keep(&store, &sign_policy(&forged, false, 9).unwrap()).unwrap();
        assert!(blocks_call(&store, &[9; 16]));
        let mut newer = l.clone();
        newer.rules = loose;
        keep(&store, &sign_policy(&newer, false, 2).unwrap()).unwrap();
        assert!(!blocks_call(&store, &[9; 16]));
        keep(&store, &sign_policy(&l, false, 1).unwrap()).unwrap();
        assert!(!blocks_call(&store, &[9; 16]));

        // Unlinking lifts every rule and forgets the approvals, and an older policy replayed
        // after it brings nothing back.
        keep(&store, &sign_policy(&l, true, 3).unwrap()).unwrap();
        assert!(in_force(&store, now_s()).is_none() && !nudges_off(&store));
        assert_eq!(approved(&store), Vec::<String>::new());
        keep(&store, &sign_policy(&l, false, 2).unwrap()).unwrap();
        assert!(in_force(&store, now_s()).is_none());
    }

    #[test]
    fn five_wrong_codes_make_the_next_try_wait() {
        let store = store();
        let mut l = link(ParentalRules::default());
        l.unlink_at_s = 0;
        linked(&store, &l, 1);
        let now = wire::now_ms();
        for _ in 0..APPROVAL_TRIES {
            assert!(approve(&store, &[1; 16], "12345678", now).is_err());
        }
        let err = approve(
            &store,
            &[1; 16],
            &approval_code(&l.secret, &l.child, &[1; 16]).unwrap(),
            now,
        );
        assert!(matches!(err, Err(CoreError::Refused(w)) if w.contains("Too many tries")));
        // After the wait the right code works.
        let later = now + 61_000;
        assert!(
            approve(
                &store,
                &[1; 16],
                &approval_code(&l.secret, &l.child, &[1; 16]).unwrap(),
                later
            )
            .is_ok()
        );
    }

    #[test]
    fn quiet_hours_follow_local_time_and_end_with_the_date() {
        let store = store();
        let mut l = link(ParentalRules::default());
        l.unlink_at_s = 0;
        linked(&store, &l, 1);
        let midnight_utc = 20_775 * 86_400_000u64;
        let at = |h: u64| midnight_utc + h * 3_600_000;
        assert!(quiet_at(&store, at(22)) && quiet_at(&store, at(6)));
        assert!(!quiet_at(&store, at(12)) && !quiet_at(&store, at(7)));
        // Two hours east of UTC, 20:00 UTC is 22:00 here.
        kv::put(&store, key::UTC_OFFSET, &120).unwrap();
        assert!(quiet_at(&store, at(20)));
        assert!(!quiet_at(&store, at(6)), "08:00 here");
        // A policy whose date passed lifts everything.
        let store = store_with_date(&l, 1_000);
        assert!(in_force(&store, now_s()).is_none());
        assert!(!quiet_at(&store, at(22)));
    }

    fn store_with_date(l: &ParentLink, unlink_at_s: u64) -> Store {
        let store = store();
        let mut l = l.clone();
        l.unlink_at_s = unlink_at_s;
        linked(&store, &l, 1);
        store
    }

    #[test]
    fn without_the_rule_every_chat_may_start() {
        let store = store();
        assert!(may_start(&store, &[1; 16], "ana"));
        let r = ParentalRules {
            who_can_message: ChildContact::ContactsAndRequests,
            ..ParentalRules::default()
        };
        let mut l = link(r);
        l.unlink_at_s = 0;
        linked(&store, &l, 1);
        assert!(may_start(&store, &[1; 16], "ana"));
        assert!(get_secret::<Pending>(&store, key::PENDING).is_none());
    }
}
