//! Parental controls (DEV-6 to DEV-8) as far as a desktop takes part.
//!
//! Supervision is set up phone to phone, in person: each phone scans the other's code, and the
//! link (the parent's key, the child's secret) stays on the two phones that scanned (D-0108).
//! A desktop has no scanner and holds neither end of the link, so it sets nothing up. What it
//! does: says whether a parent supervises this account, shows what the core can tell of the
//! rules, and sends the person to their phone for the rest.

use gpui_kit::{AnyElement, AnyView, App, Context, SharedString, Window, div, prelude::*};
use songbird_session::{CoreError, MyRules};

use super::parts::{failed, loading, point};
use crate::core::model::{model, run};
use crate::design::{
    INSET_PLAIN, Icon, Tone, banner, footnote, group, hero_icon, look, muted, section_title,
};
use crate::shell::page::page;

/// The Parental controls page.
struct Parental {
    /// The rules for this account: not asked yet, the answer, or why there is none.
    rules: Option<Result<MyRules, SharedString>>,
}

/// The Parental controls page, new.
pub fn build(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut page = Parental { rules: None };
        page.load(cx);
        page
    })
    .into()
}

impl Parental {
    fn load(&mut self, cx: &mut Context<Self>) {
        self.rules = None;
        cx.notify();
        run(
            cx,
            |core| async move { core.rules_for_me().await },
            |this, rules: Result<MyRules, CoreError>, cx| {
                this.rules = Some(rules.map_err(|e| e.to_string().into()));
                cx.notify();
            },
        );
    }
}

impl Render for Parental {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let reduced = !model(cx).read(cx).settings.animations;
        let intro = div()
            .pt_6()
            .px_6()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .child(hero_icon(Icon::Users, l))
            .child(
                muted(
                    "Help a child use Songbird safely. A parent chooses who can reach them; their messages stay theirs.",
                    l,
                )
                .text_center(),
            );
        let mut body = div().flex().flex_col().child(intro);
        match self.rules.clone() {
            None => body = body.child(loading(l, reduced)),
            Some(Err(why)) => {
                body = body.child(failed(
                    "parental-retry",
                    "The rules couldn't be checked just now",
                    why,
                    l,
                    cx.listener(|this, _, _, cx| this.load(cx)),
                ));
            }
            Some(Ok(rules)) => {
                let lines: Vec<AnyElement> = rules
                    .lines
                    .iter()
                    .map(|line| point(Icon::Check, l.p.primary, line.clone(), l))
                    .collect();
                if rules.supervised {
                    body = body
                        .child(div().mx_4().mt_5().flex().flex_col().child(banner(
                            Tone::Secure,
                            Icon::ShieldCheck,
                            "A parent supervises this account. Your parent never sees your messages, calls, photos or contacts.",
                            l,
                        )))
                        .child(section_title("Rules that apply to you", l))
                        .child(group(lines, INSET_PLAIN, l))
                        .child(footnote(
                            "Every rule your parent set is listed on the phone you linked with, in person. You can still delete your own account.",
                            l,
                        ));
                } else {
                    body = body.child(section_title("This account", l)).child(group(
                        lines,
                        INSET_PLAIN,
                        l,
                    ));
                }
            }
        }
        body = body
            .child(section_title("How it works", l))
            .child(group(
                [
                    point(
                        Icon::Smartphone,
                        l.p.muted_foreground,
                        "Linking only works in person, phone to phone, so nobody can take over a child's account remotely.",
                        l,
                    ),
                    point(
                        Icon::EyeOff,
                        l.p.muted_foreground,
                        "Songbird's servers never learn who the parent is. They keep the rules they enforce, the date supervision ends and a key that isn't linked to the parent's account.",
                        l,
                    ),
                    point(
                        Icon::Clock,
                        l.p.muted_foreground,
                        "A child can't remove the rules alone. They end when the parent unlinks, or by themselves when the child reaches the age of digital consent in their country (13 to 16 in the EU).",
                        l,
                    ),
                ],
                INSET_PLAIN,
                l,
            ))
            .child(div().mx_4().mt_5().flex().flex_col().child(banner(
                Tone::Info,
                Icon::Smartphone,
                "Set it up, change the rules or approve a contact on your phones: open Songbird there, then You, then Parental controls. The two phones scan each other's codes, and the link stays on them.",
                l,
            )));
        page(
            "Parental controls",
            "Parental controls",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}
