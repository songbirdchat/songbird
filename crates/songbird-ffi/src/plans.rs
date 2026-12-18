//! Plans, Family seats, support and invites for the apps (PHX-M2, D-0225): the plan as a
//! snapshot and a stream, the EU provider's checkout and renewal, the stores' proofs, the
//! family's seats, support tickets and invite codes.
#![allow(
    clippy::needless_pass_by_value,
    reason = "BoltFFI's exports take their arguments as owned values from the other side"
)]

use std::sync::Arc;

use boltffi::{EventSubscription, data, export};
use songbird_session as core;
use songbird_session::Core;

use crate::{CoreFailure, STREAM_BUFFER, SongbirdCore, feed_opened};

/// A help article: shipped in the app, read without asking a server.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelpArticle {
    /// Stable, for links from other pages.
    pub id: String,
    pub title: String,
    pub summary: String,
    pub paragraphs: Vec<String>,
}

impl From<&core::Article> for HelpArticle {
    fn from(a: &core::Article) -> Self {
        Self {
            id: a.id.to_owned(),
            title: a.title.to_owned(),
            summary: a.summary.to_owned(),
            paragraphs: a.body.iter().map(|p| (*p).to_owned()).collect(),
        }
    }
}

/// A plan's level.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanTier {
    Free,
    /// Plus (every Family seat is Plus).
    Plus,
}

/// The account's standing.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountStanding {
    Good,
    /// Limited for a while: some sends are refused.
    Limited,
    /// Suspended: read, export and appeal only.
    Suspended,
}

/// The plan as the server last said.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanInfo {
    pub tier: PlanTier,
    /// The last UTC day the plan holds (none on Free).
    pub last_day: Option<u32>,
    pub standing: AccountStanding,
    /// How many devices the plan lets the account link besides the main phone; 0 until the
    /// server has said (DEV-1).
    pub linked_devices: u32,
    /// While the server's testing floor holds (D-0346), its last UTC day: Plus is free for
    /// everyone; say so instead of offering to buy it.
    pub testing_until: Option<u32>,
}

impl From<core::Entitlement> for PlanInfo {
    fn from(e: core::Entitlement) -> Self {
        Self {
            tier: match e.level {
                core::PlanLevel::Free => PlanTier::Free,
                core::PlanLevel::Plus => PlanTier::Plus,
            },
            last_day: e.last_day,
            standing: match e.standing {
                core::Standing::Good => AccountStanding::Good,
                core::Standing::Limited => AccountStanding::Limited,
                core::Standing::Suspended => AccountStanding::Suspended,
            },
            linked_devices: e.linked_devices,
            testing_until: e.testing_until,
        }
    }
}

/// A plan to buy.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanKind {
    Plus,
    Family,
}

/// How often it's paid.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayEvery {
    Month,
    Year,
}

/// A subscription with the EU payment provider.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionInfo {
    /// `plus` or `family`.
    pub plan: String,
    /// `month` or `year`.
    pub interval: String,
    /// The last UTC day paid for.
    pub paid_through: u32,
    pub renews: bool,
    /// Refunded or charged back.
    pub revoked: bool,
}

/// The store's proof of a purchase or a restore.
#[data]
#[derive(Clone, PartialEq, Eq)]
pub enum StorePurchase {
    /// `StoreKit` 2's signed transaction (JWS).
    Apple { jws: String },
    /// Play Billing's purchase token.
    Google { token: String },
}

impl std::fmt::Debug for StorePurchase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Apple { .. } => "StorePurchase::Apple",
            Self::Google { .. } => "StorePurchase::Google",
        })
    }
}

/// A seat in this account's family.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamilySeatInfo {
    /// The name the owner gave it.
    pub name: String,
    /// The link to share.
    pub link: String,
}

/// What a support ticket is about.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportKind {
    Help,
    Appeal,
    Billing,
}

/// A support ticket this device opened.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupportTicket {
    pub id: String,
    pub kind: SupportKind,
    pub opened_ms: u64,
}

/// One message of a ticket.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupportMessage {
    pub from_support: bool,
    /// Support's words (the user's own show as sent).
    pub text: Option<String>,
}

/// One of this account's invite codes.
#[data]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteCodeInfo {
    pub code: String,
    /// Someone registered with it.
    pub used: bool,
}

fn kind_of(k: SupportKind) -> core::TicketKind {
    match k {
        SupportKind::Help => core::TicketKind::Help,
        SupportKind::Appeal => core::TicketKind::Appeal,
        SupportKind::Billing => core::TicketKind::Billing,
    }
}

fn ticket(t: core::Ticket) -> SupportTicket {
    SupportTicket {
        id: t.id,
        kind: match t.kind {
            core::TicketKind::Help => SupportKind::Help,
            core::TicketKind::Appeal => SupportKind::Appeal,
            core::TicketKind::Billing => SupportKind::Billing,
        },
        opened_ms: t.opened_ms,
    }
}

fn seat(s: core::FamilySeat) -> FamilySeatInfo {
    FamilySeatInfo {
        name: s.name,
        link: s.link,
    }
}

/// The plan stream.
pub(crate) struct Streams {
    plans: Arc<EventSubscription<PlanInfo>>,
}

impl Streams {
    pub(crate) fn new() -> Self {
        Self {
            plans: Arc::new(EventSubscription::new(STREAM_BUFFER)),
        }
    }

    pub(crate) fn feed(&self, core: &Core) {
        feed_opened(core, core.plan().changes(), &self.plans, PlanInfo::from);
    }
}

#[export]
impl SongbirdCore {
    /// The help articles matching `query`, best first; all of them for an empty query.
    pub fn help_articles(&self, query: String) -> Vec<HelpArticle> {
        core::search_help(&query)
            .into_iter()
            .map(HelpArticle::from)
            .collect()
    }

    /// The help article with this id.
    pub fn help_article(&self, id: String) -> Option<HelpArticle> {
        core::help_article(&id).map(HelpArticle::from)
    }

    /// Exactly what a support request attaches with "Include redacted logs": this run's
    /// technical events (in memory only, the last 24 hours, at most 2,000 lines), every line
    /// scrubbed on this device. Empty when nothing was logged yet.
    pub fn support_log(&self) -> String {
        core::support_log()
    }

    /// The plan as last read.
    pub fn plan(&self) -> PlanInfo {
        PlanInfo::from(self.core().map(|c| c.plan().get()).unwrap_or_default())
    }

    /// The plan from now on.
    #[ffi_stream(item = PlanInfo)]
    pub fn plan_states(&self) -> Arc<EventSubscription<PlanInfo>> {
        Arc::clone(&self.plans.plans)
    }

    /// Reads the plan now.
    pub async fn refresh_plan(&self) -> Result<PlanInfo, CoreFailure> {
        self.on_core(|core| async move { core.refresh_plan().await })
            .await
            .map(PlanInfo::from)
    }

    /// Starts a checkout with the EU payment provider: the page to open.
    pub async fn checkout(&self, plan: PlanKind, every: PayEvery) -> Result<String, CoreFailure> {
        let plan = match plan {
            PlanKind::Plus => core::PlanChoice::Plus,
            PlanKind::Family => core::PlanChoice::Family,
        };
        let interval = match every {
            PayEvery::Month => core::Interval::Month,
            PayEvery::Year => core::Interval::Year,
        };
        self.on_core(move |core| async move { core.checkout(plan, interval).await })
            .await
    }

    /// The EU provider's subscription this device pays, if any.
    pub async fn subscription(&self) -> Result<Option<SubscriptionInfo>, CoreFailure> {
        self.on_core(|core| async move { core.subscription().await })
            .await
            .map(|s| {
                s.map(|s| SubscriptionInfo {
                    plan: s.plan,
                    interval: s.interval,
                    paid_through: s.paid_through,
                    renews: s.renews,
                    revoked: s.revoked,
                })
            })
    }

    /// Cancels renewal (`false`) or turns it back on (`true`).
    pub async fn set_renewal(&self, renew: bool) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.set_renewal(renew).await })
            .await
    }

    /// Hands over the store's proof of a purchase or restore, then redeems the plan.
    pub async fn use_store_purchase(&self, purchase: StorePurchase) -> Result<(), CoreFailure> {
        let proof = match purchase {
            StorePurchase::Apple { jws } => core::StoreProof::Apple(jws),
            StorePurchase::Google { token } => core::StoreProof::Google(token),
        };
        self.on_core(move |core| async move { core.use_store_proof(proof).await })
            .await
    }

    /// After a payment: redeems this month's plan and fills the family's seats.
    pub async fn renew(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.renew().await }).await
    }

    /// The seats of this account's family.
    pub async fn family_seats(&self) -> Result<Vec<FamilySeatInfo>, CoreFailure> {
        self.on_core(|core| async move { core.family_seats().await })
            .await
            .map(|v| v.into_iter().map(seat).collect())
    }

    /// A new seat: the link to share.
    pub async fn family_invite(&self, name: String) -> Result<FamilySeatInfo, CoreFailure> {
        self.on_core(move |core| async move { core.family_invite(name).await })
            .await
            .map(seat)
    }

    /// Removes a seat.
    pub async fn family_remove(&self, link: String) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.family_remove(link).await })
            .await
    }

    /// A member keeps the seat link they were sent.
    pub async fn join_family(&self, link: String) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.join_family(link).await })
            .await
    }

    /// Whether this device holds a seat in someone's family.
    pub async fn has_seat(&self) -> Result<bool, CoreFailure> {
        self.on_core(|core| async move { core.has_seat().await })
            .await
    }

    /// A member redeems their seat: `false` while it holds nothing yet.
    pub async fn claim_seat(&self) -> Result<bool, CoreFailure> {
        self.on_core(|core| async move { core.claim_seat().await })
            .await
    }

    /// A member leaves the family.
    pub async fn leave_family(&self) -> Result<(), CoreFailure> {
        self.on_core(|core| async move { core.leave_family().await })
            .await
    }

    /// Opens a support ticket (`about_account` attaches the account; `logs` only with consent).
    pub async fn open_ticket(
        &self,
        kind: SupportKind,
        text: String,
        logs: Option<String>,
        about_account: bool,
    ) -> Result<SupportTicket, CoreFailure> {
        let kind = kind_of(kind);
        self.on_core(
            move |core| async move { core.open_ticket(kind, text, logs, about_account).await },
        )
        .await
        .map(ticket)
    }

    /// The tickets this device has open.
    pub async fn tickets(&self) -> Result<Vec<SupportTicket>, CoreFailure> {
        self.on_core(|core| async move { core.tickets().await })
            .await
            .map(|v| v.into_iter().map(ticket).collect())
    }

    /// A ticket's messages.
    pub async fn read_ticket(&self, id: String) -> Result<Vec<SupportMessage>, CoreFailure> {
        self.on_core(move |core| async move { core.read_ticket(id).await })
            .await
            .map(|v| {
                v.into_iter()
                    .map(|m| SupportMessage {
                        from_support: m.from_support,
                        text: m.text,
                    })
                    .collect()
            })
    }

    /// Closes a ticket (the server deletes it all).
    pub async fn close_ticket(&self, id: String) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.close_ticket(id).await })
            .await
    }

    /// This account's invite link (the main phone's).
    pub async fn my_invite_link(&self) -> Result<String, CoreFailure> {
        self.on_core(|core| async move { core.my_invite_link().await })
            .await
    }

    /// This account's invite codes and whether each was used.
    pub async fn invite_codes(&self) -> Result<Vec<InviteCodeInfo>, CoreFailure> {
        self.on_core(|core| async move { core.invite_codes().await })
            .await
            .map(|v| {
                v.into_iter()
                    .map(|c| InviteCodeInfo {
                        code: c.code,
                        used: c.used,
                    })
                    .collect()
            })
    }
}
