//! The safety number with one person (DEV-4): the 60 digits both sides read to each other,
//! the code their phone scans, "Mark as verified", and what it means. A computer has no
//! camera pointed at a phone, so here the comparing is by reading the number.

use gpui_kit::{
    App, Context, Entity, FontWeight, Role, SharedString, Subscription, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{CoreError, Safety, safety_code};

use super::parts::{copy, first_word};
use crate::core::model::{AppModel, model, run};
use crate::design::parts::Spoken as _;
use crate::design::{
    INSET_PLAIN, Icon, Tone, avatar, banner, button, c, footnote, group, icon, look, row, spinner,
    text, toast,
};
use crate::shell::nav;
use crate::shell::page::page;

struct SafetyNumber {
    account: [u8; 16],
    name: SharedString,
    key: SharedString,
    model: Entity<AppModel>,
    number: Option<Safety>,
    /// Their key changed since this device pinned it.
    key_changed: bool,
    accepting: bool,
    /// What went wrong reading the number.
    problem: Option<SharedString>,
    _subscription: Subscription,
}

/// Opens the safety number with `account`, shown as `name`.
pub fn open(account: [u8; 16], name: SharedString, _window: &mut Window, cx: &mut App) {
    let key: SharedString = format!("safety:{}", nav::hex(&account)).into();
    let view = cx.new(|cx| {
        let model = model(cx);
        let subscription = cx.observe(&model, |_, _, cx| cx.notify());
        let mut this = SafetyNumber {
            account,
            name,
            key: key.clone(),
            model,
            number: None,
            key_changed: false,
            accepting: false,
            problem: None,
            _subscription: subscription,
        };
        this.load(cx);
        this
    });
    nav::push(key, view, cx);
}

/// The digits in groups of five.
fn groups_of_five(digits: &str) -> Vec<String> {
    let digits: Vec<char> = digits.chars().filter(char::is_ascii_digit).collect();
    digits.chunks(5).map(|five| five.iter().collect()).collect()
}

impl SafetyNumber {
    fn load(&mut self, cx: &mut Context<Self>) {
        let account = self.account;
        run(
            cx,
            move |core| async move {
                let number = core.safety(account).await?;
                let changed = core.identity_changed(account).await.unwrap_or(false);
                Ok::<_, CoreError>((number, changed))
            },
            |this: &mut Self, read, cx| {
                match read {
                    Ok((number, changed)) => {
                        this.number = Some(number);
                        this.key_changed = changed;
                        this.problem = None;
                    }
                    Err(e) => this.problem = Some(e.to_string().into()),
                }
                cx.notify();
            },
        );
    }

    /// Takes their new key: the chat goes on, unverified, with the new number shown.
    fn accept(&mut self, cx: &mut Context<Self>) {
        let account = self.account;
        self.accepting = true;
        cx.notify();
        run(
            cx,
            move |core| async move { core.accept_identity_change(account).await },
            |this: &mut Self, done, cx| {
                this.accepting = false;
                match done {
                    Ok(()) => {
                        this.key_changed = false;
                        toast::show(
                            format!(
                                "New safety number accepted. Compare it with {} to verify again.",
                                first_word(&this.name)
                            ),
                            cx,
                        );
                        this.load(cx);
                    }
                    Err(e) => toast::show(e.to_string(), cx),
                }
                cx.notify();
            },
        );
    }

    fn set_verified(&mut self, on: bool, cx: &mut Context<Self>) {
        let account = self.account;
        run(
            cx,
            move |core| async move { core.set_verified(account, on).await },
            move |this: &mut Self, done, cx| match done {
                Ok(()) => {
                    if let Some(number) = &mut this.number {
                        number.verified = on;
                    }
                    if on {
                        toast::show(format!("{} is verified", first_word(&this.name)), cx);
                    }
                    cx.notify();
                }
                Err(e) => toast::show(e.to_string(), cx),
            },
        );
    }
}

impl Render for SafetyNumber {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let first: SharedString = first_word(&self.name).to_owned().into();
        let (me, my_name, reduced) = {
            let model = self.model.read(cx);
            (
                model.me().unwrap_or_default(),
                model.profile.name.clone(),
                !model.settings.animations,
            )
        };
        let heading: SharedString = format!(
            "Verify end\u{2011}to\u{2011}end encryption with {}",
            self.name
        )
        .into();
        let mut body = div().flex().flex_col().child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_4()
                .px_4()
                .pt_6()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(avatar(me, &my_name, 56., l, cx))
                        .child(
                            div()
                                .size(px(32.))
                                .rounded_full()
                                .bg(c(l.p.accent))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(Icon::Lock, 16., l.p.primary)),
                        )
                        .child(avatar(self.account, &self.name, 56., l, cx)),
                )
                .child(
                    div()
                        .id("safety-heading")
                        .role(Role::Heading)
                        .aria_level(2)
                        .aria_label(heading.clone())
                        .text_size(px(dt::font::HEADING))
                        .line_height(px(26.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(l.p.foreground))
                        .text_center()
                        .child(heading),
                ),
        );

        if self.key_changed {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .px_4()
                    .pt_4()
                    .child(banner(
                        Tone::Info,
                        Icon::Info,
                        format!(
                            "{first}'s safety number changed. This usually means they reinstalled Songbird or got a new phone. Compare the new number to be sure."
                        ),
                        l,
                    ))
                    .child(
                        button(
                            "safety-accept",
                            if self.accepting {
                                "Accepting…"
                            } else {
                                "Accept the new safety number"
                            },
                        )
                        .outline()
                        .full()
                        .disabled(self.accepting)
                        .on_click(cx.listener(|this, _, _, cx| this.accept(cx))),
                    ),
            );
        }

        if let Some(number) = &self.number {
            let groups = groups_of_five(&number.digits);
            let spoken: SharedString = format!("Safety number: {}", groups.join(", ")).into();
            let words = groups.join(" ");
            let verified = number.verified;
            // Digits in columns: each system's own fixed-width face.
            let mono = match l.skin {
                dt::Skin::Apple => "Menlo",
                dt::Skin::Fluent => "Consolas",
                dt::Skin::Material | dt::Skin::Adwaita => "DejaVu Sans Mono",
            };
            let digits = div()
                .id("safety-digits")
                .spoken(spoken)
                .w(px(4. * 64. + 3. * 8.))
                .max_w_full()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap_2()
                .children(groups.iter().map(|five| {
                    div()
                        .w(px(64.))
                        .text_center()
                        .font_family(mono)
                        .text_size(px(dt::font::TITLE))
                        .line_height(px(24.))
                        .text_color(c(l.p.foreground))
                        .child(SharedString::from(five.clone()))
                }));
            let code = crate::design::qr::qr_code(
                &safety_code(&number.digits),
                168.,
                format!("Code for {first} to scan"),
                l,
            );
            body = body
                .child(
                    div()
                        .mx_4()
                        .mt_5()
                        .py_5()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_5()
                        .rounded(px(l.r.card))
                        .bg(c(l.p.card))
                        .when(l.m.card_stroke, |el| el.border_1().border_color(c(l.p.border)))
                        .child(digits)
                        .children(code)
                        .child(
                            button("safety-copy", "Copy")
                                .ghost()
                                .icon(Icon::Copy)
                                .on_click(move |_, _, cx| {
                                    copy(words.clone(), "Safety number copied", cx);
                                }),
                        ),
                )
                .child(
                    group(
                        [row("safety-verified", "Mark as verified")
                            .subtitle(
                                "Turn on after the numbers match. You'll see a shield next to their name.",
                            )
                            .switch(verified)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_verified(!verified, cx);
                            }))
                            .into_any_element()],
                        INSET_PLAIN,
                        l,
                    )
                    .mt_5(),
                );
        } else if let Some(problem) = &self.problem {
            body = body.child(
                div()
                    .px_4()
                    .pt_5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(banner(Tone::Warning, Icon::Alert, problem.clone(), l))
                    .child(
                        button("safety-retry", "Try again")
                            .outline()
                            .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                    ),
            );
        } else {
            body = body.child(
                div()
                    .pt_10()
                    .flex()
                    .justify_center()
                    .child(spinner(24., l, reduced)),
            );
        }

        body = body
            .child(
                footnote(
                    format!(
                        "To check that no one is listening in, compare these numbers with {first} in person or on a call, or have them scan this code with their phone. If they match, your messages and calls are end\u{2011}to\u{2011}end encrypted with {first} and no one else."
                    ),
                    l,
                )
                .mt_3(),
            )
            .child(
                div().px_4().pt_2().flex().child(
                    div()
                        .id("safety-learn")
                        .role(Role::Link)
                        .aria_label("Learn more")
                        .focusable()
                        .tab_stop(true)
                        .cursor_pointer()
                        .rounded(px(l.r.small))
                        .focus_visible(move |s| s.shadow(crate::design::ring(l)))
                        .on_click(|_, window, cx| crate::help::open(window, cx))
                        .child(
                            text("Learn more", dt::font::SMALL, 18., l.p.link)
                                .font_weight(FontWeight::SEMIBOLD),
                        ),
                ),
            );
        page(
            self.key.clone(),
            "Safety number",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::groups_of_five;

    #[test]
    fn sixty_digits_are_twelve_groups() {
        let digits = "123456789012345678901234567890123456789012345678901234567890";
        let groups = groups_of_five(digits);
        assert_eq!(groups.len(), 12);
        assert_eq!(groups[0], "12345");
        assert_eq!(groups_of_five("12345 67890"), vec!["12345", "67890"]);
    }
}
