//! What the core knows about this account's plan beyond its level: the subscription this
//! computer pays for, the family it manages and the seat it holds. The core keeps no
//! observable for these (they are asked of billing and of this device's store), so the plan
//! pages share one reading of them here and read it again after every change they make.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString, Task};
use songbird_session::{CoreError, FamilySeat, PlanLevel, Subscription};

use super::catalog::{Billing, Plan, today};
use super::parts::words;
use crate::core::model::{core, model, run};
use crate::design::toast;

/// How often billing is asked whether the checkout was paid, and how many times: 15 minutes.
const ASK_EVERY: Duration = Duration::from_secs(5);
const ASKS: u32 = 180;

/// How far a reading is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reading {
    /// Never asked.
    #[default]
    Not,
    /// Asked; no answer yet.
    Loading,
    /// The answer is here.
    Ready,
    /// The last ask failed and nothing older is kept.
    Failed,
}

/// The plan's facts, as last read.
#[derive(Default)]
pub struct Facts {
    /// How far the reading is.
    pub reading: Reading,
    /// The subscription this computer pays through the EU provider, if any.
    pub subscription: Option<Subscription>,
    /// The seats of the family this computer manages (none: no family).
    pub seats: Vec<FamilySeat>,
    /// Whether this computer holds a seat in someone else's family.
    pub member: bool,
    /// The plan being bought: its checkout is open in the browser, or about to be.
    pub buying: Option<Plan>,
    /// Why the last checkout didn't start, in the core's words.
    pub problem: Option<SharedString>,
    /// Counts the asks: an older ask's answer is dropped.
    ask: u64,
    /// Asking billing whether the checkout was paid. Dropping it stops the asking.
    wait: Option<Task<()>>,
}

struct Shared(Entity<Facts>);

impl Global for Shared {}

/// The shared facts, for a page to observe.
pub fn facts(cx: &mut App) -> Entity<Facts> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let facts = cx.new(|_| Facts::default());
    cx.set_global(Shared(facts.clone()));
    facts
}

/// Reads the plan and its facts again from the core.
pub fn load(cx: &mut App) {
    facts(cx).update(cx, Facts::load);
}

/// One reading of everything.
struct Answer {
    subscription: Result<Option<Subscription>, CoreError>,
    seats: Result<Vec<FamilySeat>, CoreError>,
    member: Result<bool, CoreError>,
}

impl Facts {
    /// Asks the core for the plan, the subscription, the seats and the seat held.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.ask += 1;
        let ask = self.ask;
        if self.reading != Reading::Ready {
            self.reading = Reading::Loading;
        }
        cx.notify();
        run(
            cx,
            |core| async move {
                // The plan itself lands in the core's observable, which the model mirrors.
                let _plan = core.refresh_plan().await;
                Answer {
                    subscription: core.subscription().await,
                    seats: core.family_seats().await,
                    member: core.has_seat().await,
                }
            },
            move |this, answer: Answer, cx| {
                if this.ask != ask {
                    return;
                }
                // What this device's store answers is always there; billing needs the network.
                // A failed ask keeps what an earlier one read.
                let failed = answer.subscription.is_err() && this.reading != Reading::Ready;
                if let Ok(subscription) = answer.subscription {
                    this.subscription = subscription;
                }
                if let Ok(seats) = answer.seats {
                    this.seats = seats;
                }
                if let Ok(member) = answer.member {
                    this.member = member;
                }
                this.reading = if failed {
                    Reading::Failed
                } else {
                    Reading::Ready
                };
                cx.notify();
            },
        );
    }

    /// Buys `plan`: the core starts a checkout with the EU payment provider, the browser
    /// opens it, and billing is asked every few seconds whether it was paid. The plan starts
    /// when it was: the core fetches this month's tokens and redeems one on this account.
    pub fn buy(&mut self, plan: Plan, billing: Billing, cx: &mut Context<Self>) {
        let Some(choice) = plan.choice() else { return };
        if self.buying.is_some() {
            return;
        }
        self.buying = Some(plan);
        self.problem = None;
        cx.notify();
        run(
            cx,
            move |core| async move { core.checkout(choice, billing.interval()).await },
            move |this, checkout: Result<String, CoreError>, cx| {
                match checkout {
                    Ok(page) => {
                        cx.open_url(&page);
                        this.wait_for_payment(plan, cx);
                    }
                    // Already paying on this computer: the plan only has to be fetched.
                    Err(e) if e.to_string().contains("already has a subscription") => {
                        this.wait_for_payment(plan, cx);
                    }
                    Err(e) => {
                        this.buying = None;
                        this.problem = Some(checkout_words(&e));
                    }
                }
                cx.notify();
            },
        );
    }

    /// Stops waiting for a payment. What was paid in the browser still counts: Restore
    /// purchases, or the next time the plan is read, finds it.
    pub fn stop_waiting(&mut self, cx: &mut Context<Self>) {
        self.wait = None;
        self.buying = None;
        cx.notify();
    }

    fn wait_for_payment(&mut self, plan: Plan, cx: &mut Context<Self>) {
        let core = core(cx);
        self.wait = Some(cx.spawn(async move |this, cx| {
            for _ in 0..ASKS {
                cx.background_executor().timer(ASK_EVERY).await;
                let asked = Arc::clone(&core);
                let paid = core.spawn(async move { asked.subscription().await }).await;
                let paid = matches!(
                    paid,
                    Ok(Ok(Some(ref s))) if !s.revoked && s.paid_through >= today()
                );
                if !paid {
                    continue;
                }
                let asked = Arc::clone(&core);
                let Ok(renewed) = core.spawn(async move { asked.renew().await }).await else {
                    return;
                };
                let _gone = this.update(cx, |this, cx| this.paid(plan, renewed, cx));
                return;
            }
            let _gone = this.update(cx, |this, cx| {
                this.buying = None;
                this.wait = None;
                cx.notify();
                toast::show(
                    "The payment hasn't gone through yet. Restore purchases finds it once it has.",
                    cx,
                );
            });
        }));
    }

    /// The checkout was paid and the core fetched the plan (or says why it couldn't).
    fn paid(&mut self, plan: Plan, renewed: Result<(), CoreError>, cx: &mut Context<Self>) {
        self.buying = None;
        self.wait = None;
        match renewed {
            Ok(()) => toast::show(
                format!(
                    "You're on Songbird {}. Thank you for supporting Songbird.",
                    plan.name()
                ),
                cx,
            ),
            Err(e) => toast::show(words(&e), cx),
        }
        self.load(cx);
    }

    /// The subscription this computer pays for that still counts: not refunded.
    #[must_use]
    pub fn paying(&self) -> Option<&Subscription> {
        self.subscription.as_ref().filter(|s| !s.revoked)
    }

    /// Whether this account manages a family: it pays for one here, or made its seats here.
    #[must_use]
    pub fn manages_family(&self) -> bool {
        !self.seats.is_empty() || self.paying().is_some_and(|s| s.plan == "family")
    }

    /// How this computer pays, when it does.
    #[must_use]
    pub fn billing(&self) -> Option<Billing> {
        self.paying().map(|s| Billing::of_word(&s.interval))
    }
}

/// Why a checkout didn't start. A server with no payment provider answers "not found", which
/// the core words as a subscription that isn't there (true when cancelling, not when buying).
fn checkout_words(e: &CoreError) -> SharedString {
    let words = e.to_string();
    if words == "No subscription found for this device." {
        "This server doesn't take payments, so nothing was charged.".into()
    } else {
        super::parts::words(e)
    }
}

/// The plan the account is on, by name: Free, Plus, or Family for the one who manages it.
pub fn current(cx: &mut App) -> Plan {
    let level = model(cx).read(cx).plan.level;
    if level != PlanLevel::Plus {
        return Plan::Free;
    }
    if facts(cx).read(cx).manages_family() {
        Plan::Family
    } else {
        Plan::Plus
    }
}
