//! Manage subscription (PL-4): what the account pays and until when. A subscription paid on
//! this computer, through the EU payment provider, is cancelled or kept here. One bought on
//! a phone is changed in that phone's store, and a family seat is left on the Family page.

use gpui_kit::{App, Context, Entity, Subscription, Window, div, prelude::*};
use songbird_session::{CoreError, PlanLevel};

use super::catalog::{Billing, PROVIDER_MANAGE, Plan, date_of_day, price_label};
use super::facts::{self, Facts, Reading};
use super::parts::{info_row, loading, reduced, words};
use crate::core::model::{AppModel, model, run};
use crate::design::overlay;
use crate::design::{
    INSET_PLAIN, Icon, Tone, banner, button, empty_state, footnote, group, look, section_title,
    toast,
};
use crate::shell::nav;
use crate::shell::page::page;

const KEY: &str = "plans-manage";

struct ManagePage {
    model: Entity<AppModel>,
    facts: Entity<Facts>,
    busy: bool,
    _subscriptions: Vec<Subscription>,
}

/// Opens Manage subscription.
pub fn open(_window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = model(cx);
        let facts = facts::facts(cx);
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&facts, |_, _, cx| cx.notify()),
        ];
        ManagePage {
            model,
            facts,
            busy: false,
            _subscriptions: subscriptions,
        }
    });
    facts::load(cx);
    nav::push(KEY, view, cx);
}

impl ManagePage {
    /// Cancels renewal, or turns it back on; says so once billing has it.
    fn set_renewal(
        &mut self,
        renew: bool,
        name: &'static str,
        end: String,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        run(
            cx,
            move |core| async move { core.set_renewal(renew).await },
            move |this, done: Result<(), CoreError>, cx| {
                this.busy = false;
                match done {
                    Ok(()) if renew => toast::show("Your subscription will renew", cx),
                    Ok(()) => toast::show(format!("{name} stays on until {end}"), cx),
                    Err(e) => toast::show(words(&e), cx),
                }
                facts::load(cx);
                cx.notify();
            },
        );
    }
}

impl Render for ManagePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let plus = self.model.read(cx).plan.level == PlanLevel::Plus;
        let (reading, paying, member) = {
            let facts = self.facts.read(cx);
            (facts.reading, facts.paying().cloned(), facts.member)
        };
        let mut body = div().flex().flex_col();
        if let Some(paid) = paying {
            let plan = Plan::of_word(&paid.plan);
            let name = plan.name();
            let end = date_of_day(paid.paid_through);
            let renewal = if paid.renews {
                format!("Renews {end}")
            } else {
                format!("Ends {end}")
            };
            body = body
                .child(section_title("Your plan", l))
                .child(group(
                    [
                        info_row("manage-plan", "Plan", name, l),
                        info_row(
                            "manage-billing",
                            "Billing",
                            price_label(plan, Billing::of_word(&paid.interval)),
                            l,
                        ),
                        info_row("manage-renewal", "Renewal", renewal, l),
                    ],
                    INSET_PLAIN,
                    l,
                ))
                .child(footnote(PROVIDER_MANAGE, l));
            let action = if paid.renews {
                let weak = cx.weak_entity();
                button("manage-cancel", "Cancel subscription")
                    .outline()
                    .disabled(self.busy)
                    .on_click(move |_, window, cx| {
                        let (weak, end) = (weak.clone(), end.clone());
                        overlay::confirm(
                            &format!("Cancel {name}?"),
                            &format!(
                                "{name} stays on until {end}. After that you're on Free, with every security feature."
                            ),
                            "Cancel subscription",
                            window,
                            cx,
                            move |_, cx| {
                                let _gone = weak.update(cx, |this, cx| {
                                    this.set_renewal(false, name, end, cx);
                                });
                            },
                        );
                    })
            } else {
                button("manage-keep", "Keep my subscription")
                    .primary()
                    .disabled(self.busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_renewal(true, name, end.clone(), cx);
                    }))
            };
            body = body.child(div().px_4().pt_5().flex().child(action));
        } else if matches!(reading, Reading::Not | Reading::Loading) {
            body = body.child(loading(l, reduced(cx)));
        } else if reading == Reading::Failed && plus {
            body = body.child(
                div()
                    .px_4()
                    .pt_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(banner(
                        Tone::Warning,
                        Icon::WifiOff,
                        "Couldn't check what this computer pays for. Check your connection.",
                        l,
                    ))
                    .child(div().flex().child(
                        button("manage-retry", "Try again").on_click(|_, _, cx| facts::load(cx)),
                    )),
            );
        } else if plus && member {
            body = body.child(empty_state(
                Icon::Users,
                "Your Plus comes from a family",
                "The person who manages the family pays for it. You can leave the family at any time.",
                Some(
                    button("manage-family", "Family")
                        .on_click(|_, window, cx| super::family::open(window, cx))
                        .into_any_element(),
                ),
                l,
            ));
        } else if plus {
            body = body.child(empty_state(
                Icon::Feather,
                "Your plan is managed on another device",
                "It wasn't bought on this computer. Change or cancel it where you bought it: in the App Store or Google Play on your phone, or in Songbird on the computer that pays for it.",
                None,
                l,
            ));
        } else {
            body = body.child(empty_state(
                Icon::Feather,
                "You're on Free",
                "There's nothing to manage. If you ever subscribe, you can change or cancel it here.",
                None,
                l,
            ));
        }
        page(KEY, "Manage subscription", Vec::new(), body, window, cx)
    }
}
