//! Subscription (PL-1 to PL-3, PL-6): the plan the account is on and until when, Plus and
//! Family with exactly what each adds, the promise that security is always free, then
//! restore, manage and Family.
//!
//! A computer has no app store. It buys through the EU payment provider: the core starts a
//! checkout, the browser opens it, and the plan starts here once billing says it was paid.
//! A plan bought on a phone is the account's, so it shows here as it is.

use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, SharedString, Subscription, Window, div,
    prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{CoreError, Entitlement, PlanLevel};

use super::catalog::{
    ALWAYS_FREE, Billing, Plan, date_of_day, paywall_title, price_label, price_line, today,
};
use super::facts::{self, Facts, Reading};
use super::parts::{bullet, card_heading, words};
use crate::core::model::{AppModel, model, run};
use crate::design::overlay;
use crate::design::parts::Spoken as _;
use crate::design::{
    INSET_TILE, Icon, Look, Tone, banner, button, c, card, footnote, group, icon, icon_tile, look,
    muted, row, said, section_title, segmented, small, tag, toast,
};
use crate::shell::nav;
use crate::shell::page::page;

/// The page's key: the title of its row in You.
pub const KEY: &str = "Subscription";

/// Subscription.
pub struct SubscriptionPage {
    model: Entity<AppModel>,
    facts: Entity<Facts>,
    billing: Billing,
    restoring: bool,
    _subscriptions: Vec<Subscription>,
}

/// Opens Subscription beside the You list.
pub fn open(_window: &mut Window, cx: &mut App) {
    let view = cx.new(SubscriptionPage::new);
    facts::load(cx);
    nav::set_tab(nav::Tab::You, cx);
    nav::show(KEY, view, cx);
}

/// The plan `level` is, by name: a Family for the one who manages it.
pub fn plan_of(level: PlanLevel, facts: &Facts) -> Plan {
    if level != PlanLevel::Plus {
        Plan::Free
    } else if facts.manages_family() {
        Plan::Family
    } else {
        Plan::Plus
    }
}

impl SubscriptionPage {
    fn new(cx: &mut Context<Self>) -> Self {
        let model = model(cx);
        let facts = facts::facts(cx);
        let billing = facts.read(cx).billing().unwrap_or(Billing::Monthly);
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&facts, |_, _, cx| cx.notify()),
        ];
        Self {
            model,
            facts,
            billing,
            restoring: false,
            _subscriptions: subscriptions,
        }
    }

    /// Looks for a plan this account already has: one paid on this computer whose month
    /// wasn't fetched yet, a seat in a family, or one bought on a phone.
    fn restore(&mut self, cx: &mut Context<Self>) {
        if self.restoring {
            return;
        }
        self.restoring = true;
        cx.notify();
        run(
            cx,
            |core| async move {
                if let Ok(Some(paid)) = core.subscription().await
                    && !paid.revoked
                    && paid.paid_through >= today()
                {
                    // A month already fetched is no error worth a word here.
                    let _already = core.renew().await;
                }
                if core.has_seat().await.unwrap_or(false) {
                    let _empty = core.claim_seat().await;
                }
                core.refresh_plan().await
            },
            |this, plan: Result<Entitlement, CoreError>, cx| {
                this.restoring = false;
                match plan {
                    Ok(plan) if plan.level == PlanLevel::Plus => {
                        toast::show("Your plan is already active on this device", cx);
                    }
                    Ok(_) => toast::show("No purchases found for this account", cx),
                    Err(e) => toast::show(words(&e), cx),
                }
                facts::load(cx);
                cx.notify();
            },
        );
    }

    /// The card at the top: the plan the account is on.
    fn current_card(&self, current: Plan, plan: Entitlement, l: Look, cx: &App) -> AnyElement {
        let facts = self.facts.read(cx);
        let testing = super::testing::until(cx);
        let line = match (current, facts.paying()) {
            _ if testing.is_some() && facts.paying().is_none() && !facts.member => {
                "Free for testers. Thank you for trying Songbird.".to_owned()
            }
            (Plan::Free, _) => {
                "Everything you need to talk privately. Plus adds a few extras.".to_owned()
            }
            (_, Some(paid)) if paid.renews => format!(
                "{} · renews on {}",
                price_label(Plan::of_word(&paid.plan), Billing::of_word(&paid.interval)),
                date_of_day(paid.paid_through)
            ),
            (_, Some(paid)) => format!(
                "Ends on {}. You won't be charged again.",
                date_of_day(paid.paid_through)
            ),
            (_, None) => match (facts.member, plan.last_day) {
                (true, Some(day)) => format!("From your family · until {}", date_of_day(day)),
                (true, None) => "Your Plus comes from a family.".to_owned(),
                (false, Some(day)) => format!("Until {}", date_of_day(day)),
                (false, None) => "Thank you for supporting Songbird.".to_owned(),
            },
        };
        div()
            .px_4()
            .pt_4()
            .child(
                card(l)
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(icon_tile(Icon::Feather, l))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(card_heading(
                                "plan-current",
                                format!("You're on {}", current.name()),
                                dt::font::TITLE,
                                FontWeight::SEMIBOLD,
                                l,
                            ))
                            .child(small(line, l)),
                    ),
            )
            .into_any_element()
    }

    /// One plan's card: its name, price, what it adds, and its action.
    fn plan_card(&self, plan: Plan, current: Plan, can_buy: bool, l: Look) -> AnyElement {
        let p = plan.info();
        let is_current = plan == current;
        let billing = self.billing;
        let price = price_label(plan, billing);
        let (heading_id, tag_id, button_id) = if plan == Plan::Family {
            ("plan-family", "plan-family-current", "get-family")
        } else {
            ("plan-plus", "plan-plus-current", "get-plus")
        };
        let mut plate = card(l)
            .flex_1()
            .min_w(px(250.))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        card_heading(heading_id, p.name, dt::font::HEADING, FontWeight::BOLD, l)
                            .flex_1(),
                    )
                    .children(is_current.then(|| {
                        div()
                            .id(tag_id)
                            .spoken("Your current plan")
                            .child(tag("Current plan", l))
                    })),
            )
            .child(
                said(price.clone(), dt::font::TITLE, 22., l.p.primary)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(small(p.tagline, l))
            .child(
                div().flex().flex_col().gap_2().pt_1().pb_2().children(
                    p.includes
                        .iter()
                        .map(|line| bullet(Icon::Check, l.p.primary, line, l)),
                ),
            )
            .child(div().flex_1());
        if is_current {
            // The plan the account is on: a ring as well as the tag's words.
            plate = plate.border_2().border_color(c(l.p.primary));
        } else if can_buy {
            let get = button(button_id, format!("Get {}…", p.name))
                .spoken(format!("Get {}, {price}", p.name))
                .full()
                .on_click(move |_, window, cx| open_purchase(plan, billing, window, cx));
            plate = plate.child(if plan == Plan::Plus {
                get.primary()
            } else {
                get.outline()
            });
        }
        plate.into_any_element()
    }
}

/// The calm promise: what never costs anything.
fn always_free(l: Look) -> AnyElement {
    div()
        .px_4()
        .pt_5()
        .child(
            card(l)
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(icon(Icon::ShieldCheck, 18., l.p.primary))
                        .child(card_heading(
                            "always-free",
                            "Security features are always free",
                            dt::font::BODY_DESKTOP,
                            FontWeight::SEMIBOLD,
                            l,
                        )),
                )
                .child(
                    div().flex().flex_col().gap_1().children(
                        ALWAYS_FREE
                            .iter()
                            .map(|line| bullet(Icon::Lock, l.p.muted_foreground, line, l)),
                    ),
                )
                .child(small(
                    "A paid plan never changes how your messages are protected.",
                    l,
                )),
        )
        .into_any_element()
}

impl Render for SubscriptionPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let plan = self.model.read(cx).plan;
        let (current, paying_here, buying, reading) = {
            let facts = self.facts.read(cx);
            (
                plan_of(plan.level, facts),
                facts.paying().is_some(),
                facts.buying,
                facts.reading,
            )
        };
        let weak = cx.weak_entity();
        let labels: [SharedString; 2] = [
            Billing::Monthly.label().into(),
            Billing::Yearly.label().into(),
        ];
        let chosen = usize::from(self.billing == Billing::Yearly);

        let mut body = div().flex().flex_col();
        if let Some(buying) = buying {
            let facts = self.facts.clone();
            body = body.child(
                div()
                    .px_4()
                    .pt_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(banner(
                        Tone::Info,
                        Icon::Clock,
                        format!(
                            "Finish paying for {} in your browser. Your plan starts here as soon as the payment goes through.",
                            buying.name()
                        ),
                        l,
                    ))
                    .child(div().flex().child(
                        button("stop-waiting", "Stop waiting").small().on_click(
                            move |_, _, cx| facts.update(cx, Facts::stop_waiting),
                        ),
                    )),
            );
        }
        body = body.child(self.current_card(current, plan, l, cx));
        if reading == Reading::Failed {
            body = body.child(
                div()
                    .px_4()
                    .pt_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(banner(
                        Tone::Warning,
                        Icon::WifiOff,
                        "Couldn't check what this computer pays for. Check your connection.",
                        l,
                    ))
                    .child(
                        div().flex().child(
                            button("plans-retry", "Try again")
                                .small()
                                .on_click(|_, _, cx| facts::load(cx)),
                        ),
                    ),
            );
        }
        // A plan paid for on this computer is changed in Manage subscription, not bought twice;
        // while Plus is free for testers (D-0330), nothing is sold.
        let testing = super::testing::until(cx);
        let can_buy = !paying_here && buying.is_none() && testing.is_none();
        if let Some(day) = testing {
            body = body.child(footnote(super::testing::line(day), l));
        } else {
            body = body.child(section_title("Choose how you pay", l)).child(
                div().px_4().flex().child(segmented(
                    "plans-billing",
                    "Choose how you pay",
                    &labels,
                    chosen,
                    l,
                    move |i, _, cx| {
                        let _gone = weak.update(cx, |this, cx| {
                            this.billing = if i == 1 {
                                Billing::Yearly
                            } else {
                                Billing::Monthly
                            };
                            cx.notify();
                        });
                    },
                )),
            );
        }
        body = body.child(
            div()
                .px_4()
                .pt_3()
                .flex()
                .flex_wrap()
                .items_stretch()
                .gap_3()
                .child(self.plan_card(Plan::Plus, current, can_buy, l))
                .child(self.plan_card(Plan::Family, current, can_buy, l)),
        );
        if paying_here {
            body = body.child(footnote(
                "This device already has a subscription. Manage it below.",
                l,
            ));
        } else if testing.is_none()
            && let Some(line) = price_line(Plan::Plus)
        {
            body = body.child(footnote(format!("Plus is {line}."), l));
        }
        let restore = row("plans-restore", "Restore purchases")
            .tile(Icon::Refresh)
            .subtitle("Bought Plus on another device? Get it here too.")
            .on_click(cx.listener(|this, _, _, cx| this.restore(cx)));
        let restore = if self.restoring {
            restore.value("Checking…").disabled(true)
        } else {
            restore
        };
        body = body
            .child(always_free(l))
            .child(section_title("Manage", l))
            .child(group(
                [
                    restore.into_any_element(),
                    row("plans-manage", "Manage subscription")
                        .tile(Icon::Settings)
                        .subtitle("Change how you pay, or cancel")
                        .chevron()
                        .on_click(|_, window, cx| super::manage::open(window, cx))
                        .into_any_element(),
                    row("plans-family", "Family")
                        .tile(Icon::Users)
                        .subtitle("Invite people to your Family plan")
                        .chevron()
                        .on_click(|_, window, cx| super::family::open(window, cx))
                        .into_any_element(),
                ],
                INSET_TILE,
                l,
            ))
            .child(footnote(
                "Payments go through our EU payment provider, in your browser. Songbird never sees your card details.",
                l,
            ));
        page(KEY, "Subscription", Vec::new(), body, window, cx)
    }
}

// ------------------------------------------------------------------ buying

/// Choosing how to pay before the checkout: Subscribe opens the EU payment provider's page
/// in the browser.
struct PurchaseSheet {
    plan: Plan,
    billing: Billing,
    facts: Entity<Facts>,
    /// Subscribe was pressed here: the sheet closes when the plan arrives.
    started: bool,
    _subscriptions: Vec<Subscription>,
}

/// Opens the sheet that buys `plan`.
pub fn open_purchase(plan: Plan, billing: Billing, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let facts = facts::facts(cx);
        facts.update(cx, |facts, cx| {
            facts.problem = None;
            cx.notify();
        });
        let subscriptions = vec![cx.observe_in(
            &facts,
            window,
            |this: &mut PurchaseSheet, facts, window, cx| {
                let (buying, problem) = {
                    let facts = facts.read(cx);
                    (facts.buying.is_some(), facts.problem.is_some())
                };
                if this.started && !buying && !problem {
                    overlay::close_sheet(window, cx);
                }
                if problem {
                    this.started = false;
                }
                cx.notify();
            },
        )];
        PurchaseSheet {
            plan,
            billing,
            facts,
            started: false,
            _subscriptions: subscriptions,
        }
    });
    overlay::sheet(format!("Songbird {}", plan.name()), view.into(), window, cx);
}

impl Render for PurchaseSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (waiting, problem) = {
            let facts = self.facts.read(cx);
            (facts.buying.is_some(), facts.problem.clone())
        };
        let weak = cx.weak_entity();
        let labels: [SharedString; 2] = [
            Billing::Monthly.label().into(),
            Billing::Yearly.label().into(),
        ];
        let chosen = usize::from(self.billing == Billing::Yearly);
        let renews = match self.billing {
            Billing::Monthly => "Renews every month until you cancel.",
            Billing::Yearly => "Renews every year until you cancel.",
        };
        let facts = self.facts.clone();
        let left = if waiting {
            button("purchase-stop", "Stop waiting")
                .large()
                .full()
                .on_click(move |_, _, cx| facts.update(cx, Facts::stop_waiting))
        } else {
            button("purchase-cancel", "Cancel")
                .large()
                .full()
                .on_click(|_, window, cx| overlay::close_sheet(window, cx))
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .pb_2()
            .child(
                card(l)
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        said(price_label(self.plan, self.billing), dt::font::TITLE, 22., l.p.foreground)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(small(renews, l)),
            )
            .child(div().flex().child(segmented(
                "purchase-billing", "Choose how you pay",
                &labels,
                chosen,
                l,
                move |i, _, cx| {
                    let _gone = weak.update(cx, |this, cx| {
                        this.billing = if i == 1 { Billing::Yearly } else { Billing::Monthly };
                        cx.notify();
                    });
                },
            )))
            .child(small(
                "The checkout opens in your browser, with our EU payment provider. Songbird never sees your card details. You can cancel here at any time.",
                l,
            ))
            .children(problem.map(|problem| banner(Tone::Danger, Icon::Alert, problem, l)))
            .children(waiting.then(|| {
                banner(
                    Tone::Info,
                    Icon::Clock,
                    "Finish paying in your browser. Your plan starts here as soon as the payment goes through.",
                    l,
                )
            }))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .pt_1()
                    .child(div().flex_1().child(left))
                    .child(
                        div().flex_1().child(
                            button(
                                "purchase-subscribe",
                                if waiting { "Waiting for payment…" } else { "Subscribe" },
                            )
                            .primary()
                            .large()
                            .full()
                            .disabled(waiting)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.started = true;
                                let (plan, billing) = (this.plan, this.billing);
                                this.facts.update(cx, |facts, cx| facts.buy(plan, billing, cx));
                            })),
                        ),
                    ),
            )
    }
}

/// The paywall: what Plus adds, its price, and "Not now" as large as the offer.
struct PaywallSheet {
    feature: SharedString,
}

/// Shows the paywall for a paid `feature` ("Chat themes", "App icons") over the page the
/// person is on; "Not now" leaves them there. Nothing shows when the account has Plus.
/// Never for security or messaging, and never on a timer.
pub fn paywall(feature: &str, window: &mut Window, cx: &mut App) {
    if model(cx).read(cx).plan.level == PlanLevel::Plus || super::testing::until(cx).is_some() {
        return;
    }
    let feature: SharedString = feature.to_owned().into();
    let view = cx.new(|_| PaywallSheet { feature });
    overlay::sheet("Songbird Plus", view.into(), window, cx);
}

impl Render for PaywallSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let plus = Plan::Plus.info();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .pb_2()
            .child(card_heading(
                "paywall-title",
                paywall_title(&self.feature),
                dt::font::HEADING,
                FontWeight::BOLD,
                l,
            ))
            .child(muted("Plus includes, and you can cancel any time:", l))
            .child(
                div().flex().flex_col().gap_2().children(
                    plus.includes
                        .iter()
                        .map(|line| bullet(Icon::Check, l.p.primary, line, l)),
                ),
            )
            .children(price_line(Plan::Plus).map(|line| small(format!("{line}."), l)))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .pt_1()
                    .child(
                        div().flex_1().child(
                            button("paywall-not-now", "Not now")
                                .outline()
                                .large()
                                .full()
                                .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
                        ),
                    )
                    .child(
                        div().flex_1().child(
                            button("paywall-get", "Get Plus…")
                                .primary()
                                .large()
                                .full()
                                .on_click(|_, window, cx| {
                                    open_purchase(Plan::Plus, Billing::Monthly, window, cx);
                                }),
                        ),
                    ),
            )
    }
}
