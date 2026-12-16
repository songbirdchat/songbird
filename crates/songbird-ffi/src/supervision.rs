//! Parental supervision for the apps (DEV-5..DEV-8, BE-19; PROTOCOL §10.6, D-0105, D-0166):
//! the parent's screens (link a child, the rules, approve a contact, unlink, preview), the
//! child's (link with a parent, "Rules that apply to you", "Ask your parent"), and what the
//! child's app enforces. The keys, secrets and the policy stay in the core's encrypted store;
//! only the codes to show and the words to read cross. Ids cross as 16 bytes.
#![allow(
    clippy::needless_pass_by_value,
    reason = "BoltFFI's exports take their arguments as owned values from the other side"
)]

use boltffi::{data, export};
use songbird_session as core;

use crate::{CoreFailure, SongbirdCore, id16};

/// Who a supervised child may hear from.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildMessaging {
    /// Approved contacts only: no message requests, and each new contact needs approval.
    ApprovedOnly,
    /// Contacts, and requests the child accepts.
    ContactsAndRequests,
}

/// The rules a parent sets.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent switches on the parent's screen"
)]
pub struct ChildRules {
    /// The child's name on the parent's phone (empty: "Your child"). Never sent.
    pub child_name: String,
    pub who_can_message: ChildMessaging,
    /// Group invites need the parent's approval.
    pub groups_need_approval: bool,
    /// Calls only from contacts.
    pub block_unknown_calls: bool,
    /// Findable by username.
    pub discoverable: bool,
    /// Nudges allowed.
    pub nudges: bool,
    /// Quiet hours, minutes after local midnight; equal means none (Off, 21–07, 22–07).
    pub quiet_from_min: u32,
    pub quiet_to_min: u32,
}

impl From<core::ParentalRules> for ChildRules {
    fn from(r: core::ParentalRules) -> Self {
        Self {
            child_name: r.child_name,
            who_can_message: match r.who_can_message {
                core::ChildContact::ApprovedOnly => ChildMessaging::ApprovedOnly,
                core::ChildContact::ContactsAndRequests => ChildMessaging::ContactsAndRequests,
            },
            groups_need_approval: r.groups_need_approval,
            block_unknown_calls: r.block_unknown_calls,
            discoverable: r.discoverable,
            nudges: r.nudges,
            quiet_from_min: r.quiet_from_min,
            quiet_to_min: r.quiet_to_min,
        }
    }
}

impl From<ChildRules> for core::ParentalRules {
    fn from(r: ChildRules) -> Self {
        Self {
            child_name: r.child_name,
            who_can_message: match r.who_can_message {
                ChildMessaging::ApprovedOnly => core::ChildContact::ApprovedOnly,
                ChildMessaging::ContactsAndRequests => core::ChildContact::ContactsAndRequests,
            },
            groups_need_approval: r.groups_need_approval,
            block_unknown_calls: r.block_unknown_calls,
            discoverable: r.discoverable,
            nudges: r.nudges,
            quiet_from_min: r.quiet_from_min,
            quiet_to_min: r.quiet_to_min,
        }
    }
}

/// The child this phone supervises (or is linking).
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupervisedChild {
    /// Linking finished: both phones showed the same digits.
    pub linked: bool,
    /// The last policy version signed (0 before the child's code was scanned).
    pub version: u64,
    /// When supervision ends by itself (seconds; 0 before the child's code was scanned).
    pub ends_at_s: u64,
    /// That date passed: supervision ended by itself.
    pub ended: bool,
    pub rules: ChildRules,
}

/// The parent's first policy for the child whose code was scanned.
#[data]
#[derive(Clone, PartialEq, Eq)]
pub struct FirstPolicyCode {
    /// The QR code for the child's phone (it carries the link secret: show it only here).
    pub code: String,
    /// The six digits both phones show.
    pub digits: String,
    /// When supervision ends by itself (seconds).
    pub ends_at_s: u64,
}

impl std::fmt::Debug for FirstPolicyCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FirstPolicyCode")
            .field("ends_at_s", &self.ends_at_s)
            .finish_non_exhaustive()
    }
}

/// The eight digits that approve one contact for the child.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactApproval {
    pub account: Vec<u8>,
    pub username: String,
    pub digits: String,
}

/// The code the child's phone shows the parent's.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildLinkCode {
    pub code: String,
    /// When supervision ends by itself (seconds).
    pub ends_at_s: u64,
}

/// The parent's first policy as the child's phone read and checked it.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedRules {
    /// The six digits to compare with the parent's phone.
    pub digits: String,
    /// The rules it puts in force, in plain words.
    pub lines: Vec<String>,
}

/// "Rules that apply to you".
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyRules {
    /// A parent supervises this account.
    pub supervised: bool,
    pub lines: Vec<String>,
}

/// A contact waiting for the parent's approval ("Ask your parent").
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingContact {
    pub account: Vec<u8>,
    pub username: String,
    /// The QR code for the parent's phone to scan.
    pub code: String,
}

/// The rules this phone enforces now (a supervised child's).
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RulesInForce {
    pub approved_contacts_only: bool,
    pub block_unknown_calls: bool,
    pub nudges_off: bool,
    /// Quiet hours, minutes after local midnight; equal means none.
    pub quiet_from_min: u32,
    pub quiet_to_min: u32,
}

/// What a scanned code is, so one camera can send it to the right screen.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeKind {
    /// A new device's link code.
    Link,
    /// A contact's safety number.
    Safety,
    /// A parent's first code (the child's phone scans it).
    Supervise,
    /// A child's code (the parent's phone scans it).
    Child,
    /// A parent's signed first policy (the child's phone scans it).
    Policy,
    /// A child's request to approve a contact (the parent's phone scans it).
    Approve,
}

#[export]
impl SongbirdCore {
    /// What `text` is, if it's a code Songbird reads (strictly, DEV-5); none for anything else.
    pub fn code_kind(&self, text: String) -> Option<CodeKind> {
        Some(match core::parse_code(&text)? {
            core::ScannedCode::Link { .. } => CodeKind::Link,
            core::ScannedCode::Safety(_) => CodeKind::Safety,
            core::ScannedCode::Supervise(_) => CodeKind::Supervise,
            core::ScannedCode::Child { .. } => CodeKind::Child,
            core::ScannedCode::Policy { .. } => CodeKind::Policy,
            core::ScannedCode::Approve { .. } => CodeKind::Approve,
        })
    }

    /// "1 March 2031", for a date supervision ends.
    pub fn supervision_date_label(&self, at_s: u64) -> String {
        core::supervision_date_label(at_s)
    }

    /// The rules a parent starts from.
    pub fn default_child_rules(&self) -> ChildRules {
        core::ParentalRules::default().into()
    }

    // ------------------------------------------------------------------ the parent's side

    /// Starts linking a child: the first code to show (`SONGBIRD:SUPERVISE:…`).
    pub async fn start_supervising(&self) -> Result<String, CoreFailure> {
        self.on_core(|core| async move { core.start_supervising().await })
            .await
    }

    /// The child's code was scanned: the policy code for the child's phone and the six digits.
    pub async fn scan_child_code(&self, text: String) -> Result<FirstPolicyCode, CoreFailure> {
        self.on_core(move |core| async move { core.scan_child_code(text).await })
            .await
            .map(|p| FirstPolicyCode {
                code: p.code,
                digits: p.digits,
                ends_at_s: p.unlink_at_s,
            })
    }

    /// Both phones showed the same digits: the link is kept.
    pub async fn confirm_supervision(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.confirm_supervision().await })
            .await
    }

    /// The digits didn't match, or linking was left: the unfinished link is dropped.
    pub async fn abandon_supervision(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.abandon_supervision().await })
            .await
    }

    /// The child this phone supervises or is linking; none otherwise.
    pub async fn supervised_child(&self) -> Result<Option<SupervisedChild>, CoreFailure> {
        self.on_core(|core| async move { core.supervised_child().await })
            .await
            .map(|c| {
                c.map(|c| SupervisedChild {
                    linked: c.linked,
                    version: c.version,
                    ends_at_s: c.unlink_at_s,
                    ended: c.ended,
                    rules: c.rules.into(),
                })
            })
    }

    /// Sets the rules; once linked they're signed and sent at once (kept only when taken).
    pub async fn set_child_rules(&self, rules: ChildRules) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.set_child_rules(rules.into()).await })
            .await
    }

    /// Ends supervision now, then forgets the link.
    pub async fn unlink_child(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.unlink_child().await })
            .await
    }

    /// The child's approval code was scanned: the eight digits for the child to type.
    pub async fn approval_digits(&self, text: String) -> Result<ContactApproval, CoreFailure> {
        self.on_core(move |core| async move { core.approval_digits(text).await })
            .await
            .map(|a| ContactApproval {
                account: a.account.to_vec(),
                username: a.username,
                digits: a.digits,
            })
    }

    /// "Preview what your child sees": the rules set now, signed and checked as the child's
    /// phone checks them.
    pub async fn preview_child_rules(&self) -> Result<Vec<String>, CoreFailure> {
        self.on_core(|core| async move { core.preview_child_rules().await })
            .await
    }

    // ------------------------------------------------------------------ the child's side

    /// The parent's first code was scanned (on the child's main phone).
    pub async fn scan_parent_code(&self, text: String) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.scan_parent_code(text).await })
            .await
    }

    /// The code to show the parent's phone, from the child's age (6 to 17) and country (two
    /// letters); neither is kept or sent, only the date supervision ends.
    pub async fn child_link_code(
        &self,
        age: u8,
        country: String,
    ) -> Result<ChildLinkCode, CoreFailure> {
        self.on_core(move |core| async move { core.child_link_code(age, country).await })
            .await
            .map(|c| ChildLinkCode {
                code: c.code,
                ends_at_s: c.unlink_at_s,
            })
    }

    /// The parent's rules were scanned and checked: the six digits to compare, and the rules.
    pub async fn scan_parent_rules(&self, text: String) -> Result<ScannedRules, CoreFailure> {
        self.on_core(move |core| async move { core.scan_parent_rules(text).await })
            .await
            .map(|r| ScannedRules {
                digits: r.digits,
                lines: r.lines,
            })
    }

    /// The digits matched: installs the rules; the answer is the rules now in force.
    pub async fn install_parent_rules(&self) -> Result<Vec<String>, CoreFailure> {
        self.on_core(|core| async move { core.install_parent_rules().await })
            .await
    }

    /// Linking with a parent was left before installing.
    pub async fn cancel_child_link(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.cancel_child_link().await })
            .await
    }

    /// "Rules that apply to you".
    pub async fn rules_for_me(&self) -> Result<MyRules, CoreFailure> {
        self.on_core(|core| async move { core.rules_for_me().await })
            .await
            .map(|r| MyRules {
                supervised: r.supervised,
                lines: r.lines,
            })
    }

    /// The rules this phone enforces now; none unless a parent's policy is in force. The iOS
    /// notification extension keeps quiet hours from these.
    pub async fn supervision_rules(&self) -> Result<Option<RulesInForce>, CoreFailure> {
        self.on_core(|core| async move { core.supervision_rules().await })
            .await
            .map(|r| {
                r.map(|r| RulesInForce {
                    approved_contacts_only: r.approved_contacts_only,
                    block_unknown_calls: r.block_unknown_calls,
                    nudges_off: r.nudges_off,
                    quiet_from_min: r.quiet_from_min,
                    quiet_to_min: r.quiet_to_min,
                })
            })
    }

    /// Whether a chat with `account` may start; when not, it waits for approval
    /// ([`Self::supervision_pending`]). Finding someone checks this itself.
    pub async fn supervision_may_start(
        &self,
        account: Vec<u8>,
        username: String,
    ) -> Result<bool, CoreFailure> {
        let account = id16(&account, "account")?;
        self.on_core(move |core| async move { core.supervision_may_start(account, username).await })
            .await
    }

    /// The contact waiting for the parent's approval, with its QR code ("Ask your parent").
    pub async fn supervision_pending(&self) -> Result<Option<PendingContact>, CoreFailure> {
        self.on_core(|core| async move { core.supervision_pending().await })
            .await
            .map(|p| {
                p.map(|p| PendingContact {
                    account: p.account.to_vec(),
                    username: p.username,
                    code: p.code,
                })
            })
    }

    /// The eight digits from the parent's phone for `account`; on a match a chat may start.
    pub async fn approve_contact(
        &self,
        account: Vec<u8>,
        digits: String,
    ) -> Result<(), CoreFailure> {
        let account = id16(&account, "account")?;
        self.on_core(move |core| async move { core.approve_contact(account, digits).await })
            .await
    }

    /// This phone's offset from UTC in minutes east (`TimeZone.current.secondsFromGMT() / 60`):
    /// at launch, on coming to the front, and on a time zone or daylight-saving change.
    pub async fn set_utc_offset(&self, minutes: i32) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.set_utc_offset(minutes).await })
            .await
    }
}
