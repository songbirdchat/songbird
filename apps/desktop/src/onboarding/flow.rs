//! Welcome, then "Link this device": the code a phone reads, the wait for it, the account's
//! second factor when it has one, its PIN or one of its passkeys, and "Linked" with Continue
//! (ON-1, ON-14; D-0208).

use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, FocusHandle, FontWeight, Global, KeyDownEvent, Role,
    SharedString, Subscription, Task, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_device::passkeys::{self, Failure as PasskeyFailure};
use songbird_session::{CoreError, Failure, LinkStep, PasskeyAssertion, PasskeyChallenge};

use crate::core::model::{core, run};
use crate::design::qr::qr_code;
use crate::design::{
    Icon, Look, Tone, banner, button, c, heading, icon, icon_btn, labelled_field, look, muted,
    shadow, small, spinner,
};

/// The card's width in a wide window.
const CARD_W: f32 = 440.;
/// The side of the link code.
const CODE_SIDE: f32 = 232.;

/// Welcome's three pages: a heading and a sentence each.
const PAGES: [(&str, &str); 3] = [
    (
        "Talk freely.",
        "Messages, voice and video calls with the people who matter to you.",
    ),
    (
        "Only you and the people you talk to can read your messages.",
        "Not Songbird, not anyone else.",
    ),
    (
        "Free. No ads. No tracking.",
        "Made in Europe, and paid for by people who choose Plus, never by your data.",
    ),
];

/// This device is being linked in the flow: the window keeps the flow, so "Linked" and its
/// Continue show once the account is there, until Continue is pressed.
#[derive(Default)]
struct Linking(bool);

impl Global for Linking {}

/// Whether the flow keeps the window while this device is linked.
pub(super) fn linking(cx: &App) -> bool {
    cx.try_global::<Linking>().is_some_and(|l| l.0)
}

fn set_linking(on: bool, cx: &mut App) {
    cx.set_global(Linking(on));
}

/// Where the flow is.
enum Step {
    /// The three pages and "Link this device".
    Welcome,
    /// The code is being made, shown, or couldn't be made.
    Link {
        code: Option<String>,
        problem: Option<SharedString>,
    },
    /// The phone answered; the account asks for its two-step PIN or one of its passkeys.
    Factor {
        wrong: bool,
        busy: bool,
        /// The last try, or the one in flight, was a passkey's.
        by_passkey: bool,
        problem: Option<SharedString>,
    },
    /// The account is here: "Linked", and Continue to the app.
    Linked,
}

/// The flow shown while this device has no account.
pub struct Flow {
    step: Step,
    page: usize,
    pin: Entity<InputState>,
    focus: FocusHandle,
    /// Which attempt the code on screen belongs to: an older attempt's answer is dropped.
    attempt: u64,
    _turn: Task<()>,
    _subscriptions: Vec<Subscription>,
}

/// The flow, new.
pub fn build(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Flow::new(window, cx)).into()
}

impl Flow {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pin = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .validate(|s, _| s.len() <= 12 && s.bytes().all(|b| b.is_ascii_digit()))
        });
        let subscriptions = vec![cx.subscribe_in(
            &pin,
            window,
            |this, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => this.submit_pin(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )];
        // Welcome's pages turn by themselves until the person chooses one.
        let turn = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let turned = this.update(cx, |this: &mut Self, cx| {
                    if matches!(this.step, Step::Welcome) {
                        this.page = (this.page + 1) % PAGES.len();
                        cx.notify();
                    }
                });
                if turned.is_err() {
                    break;
                }
            }
        });
        Self {
            step: Step::Welcome,
            page: 0,
            pin,
            focus: cx.focus_handle(),
            attempt: 0,
            _turn: turn,
            _subscriptions: subscriptions,
        }
    }

    /// Asks the core for a code and waits for the phone.
    fn start_link(&mut self, cx: &mut Context<Self>) {
        set_linking(true, cx);
        self.attempt += 1;
        let attempt = self.attempt;
        self.step = Step::Link {
            code: None,
            problem: None,
        };
        cx.notify();
        run(
            cx,
            |core| async move { core.link_code().await },
            move |this, code: Result<String, CoreError>, cx| {
                if this.attempt != attempt {
                    return;
                }
                match code {
                    Ok(code) => {
                        dev::wrote(&code);
                        this.step = Step::Link {
                            code: Some(code),
                            problem: None,
                        };
                        this.wait(attempt, cx);
                    }
                    Err(e) => {
                        this.step = Step::Link {
                            code: None,
                            problem: Some(e.to_string().into()),
                        };
                    }
                }
                cx.notify();
            },
        );
    }

    /// Waits for the phone to read the code on screen.
    fn wait(&mut self, attempt: u64, cx: &mut Context<Self>) {
        run(
            cx,
            |core| async move { core.accept_link().await },
            move |this, step: Result<LinkStep, CoreError>, cx| {
                if this.attempt != attempt {
                    return;
                }
                this.answered(step, cx);
            },
        );
    }

    /// What the core said after the phone's message or a factor.
    fn answered(&mut self, step: Result<LinkStep, CoreError>, cx: &mut Context<Self>) {
        match step {
            // The account shows in the model; the window keeps this flow until Continue.
            Ok(LinkStep::Linked(_)) => self.step = Step::Linked,
            Ok(LinkStep::NeedsFactor) => {
                self.step = Step::Factor {
                    wrong: false,
                    busy: false,
                    by_passkey: false,
                    problem: None,
                };
            }
            Ok(LinkStep::WrongFactor) => {
                let by_passkey = matches!(
                    self.step,
                    Step::Factor {
                        by_passkey: true,
                        ..
                    }
                );
                self.step = Step::Factor {
                    wrong: true,
                    busy: false,
                    by_passkey,
                    problem: None,
                };
            }
            Err(e) => match &mut self.step {
                Step::Factor { busy, problem, .. } => {
                    *busy = false;
                    *problem = Some(e.to_string().into());
                }
                _ => {
                    self.step = Step::Link {
                        code: None,
                        problem: Some(e.to_string().into()),
                    };
                }
            },
        }
        cx.notify();
    }

    /// Sends the PIN in the field.
    fn submit_pin(&mut self, cx: &mut Context<Self>) {
        let pin = self.pin.read(cx).value().to_string();
        let Step::Factor {
            busy,
            by_passkey,
            problem,
            ..
        } = &mut self.step
        else {
            return;
        };
        if *busy || !(6..=12).contains(&pin.len()) {
            return;
        }
        *busy = true;
        *by_passkey = false;
        *problem = None;
        let attempt = self.attempt;
        cx.notify();
        run(
            cx,
            |core| async move { core.link_with_pin(pin).await },
            move |this, step: Result<LinkStep, CoreError>, cx| {
                if this.attempt == attempt {
                    this.answered(step, cx);
                }
            },
        );
    }

    /// Asks one of the account's passkeys to approve this link instead of the PIN: the core's
    /// challenge, the system's passkey sheet, then the assertion to the core.
    fn use_passkey(&mut self, cx: &mut Context<Self>) {
        let Step::Factor {
            busy,
            by_passkey,
            problem,
            ..
        } = &mut self.step
        else {
            return;
        };
        if *busy {
            return;
        }
        *busy = true;
        *by_passkey = true;
        *problem = None;
        let attempt = self.attempt;
        cx.notify();
        run(
            cx,
            |core| async move { core.link_passkey_challenge().await },
            move |this: &mut Self, challenge: Result<PasskeyChallenge, CoreError>, cx| {
                if this.attempt != attempt {
                    return;
                }
                match challenge {
                    Ok(challenge) => this.ask_passkey(&challenge, attempt, cx),
                    Err(e) => this.answered(Err(e), cx),
                }
            },
        );
    }

    /// The system's passkey sheet over `challenge`; its answer goes to the core.
    fn ask_passkey(&mut self, challenge: &PasskeyChallenge, attempt: u64, cx: &mut Context<Self>) {
        let (answer, answered) = tokio::sync::oneshot::channel();
        passkeys::assert(
            &challenge.rp_id,
            &challenge.challenge,
            &[],
            Box::new(move |result| {
                let _gone = answer.send(result);
            }),
        );
        cx.spawn(async move |this, cx| {
            let result = answered.await.unwrap_or(Err(PasskeyFailure::Unavailable));
            let _gone = this.update(cx, |this: &mut Self, cx| {
                if this.attempt != attempt {
                    return;
                }
                match result {
                    Ok(a) => run(
                        cx,
                        move |core| async move {
                            core.link_with_passkey(PasskeyAssertion {
                                credential_id: a.credential_id,
                                authenticator_data: a.authenticator_data,
                                client_data_json: a.client_data_json,
                                signature: a.signature,
                            })
                            .await
                        },
                        move |this: &mut Self, step: Result<LinkStep, CoreError>, cx| {
                            if this.attempt == attempt {
                                this.answered(step, cx);
                            }
                        },
                    ),
                    Err(failure) => {
                        if let Step::Factor { busy, problem, .. } = &mut this.step {
                            *busy = false;
                            *problem = passkey_words(failure).map(SharedString::from);
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Back to Welcome: the code on screen stops working.
    fn back(&mut self, cx: &mut Context<Self>) {
        if matches!(self.step, Step::Welcome | Step::Linked) {
            return;
        }
        set_linking(false, cx);
        self.attempt += 1;
        self.step = Step::Welcome;
        let core = core(cx);
        let cancel = Arc::clone(&core);
        drop(core.spawn(async move { cancel.cancel_link().await }));
        cx.notify();
    }

    fn welcome(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let (title, sentence) = PAGES[self.page];
        let dots = div()
            .id("welcome-pages")
            .role(Role::TabList)
            .aria_label("Pages")
            .flex()
            .gap(px(6.))
            .children((0..PAGES.len()).map(|i| {
                let on = i == self.page;
                div()
                    .id(("welcome-page", i))
                    .role(Role::Tab)
                    .aria_label(SharedString::from(format!(
                        "Page {} of {}",
                        i + 1,
                        PAGES.len()
                    )))
                    .aria_selected(on)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .h(px(8.))
                    .w(px(if on { 22. } else { 8. }))
                    .rounded_full()
                    .bg(c(if on { l.p.primary } else { l.p.input }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.page = i;
                        cx.notify();
                    }))
            }));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_6()
                    .px_6()
                    .child(
                        div()
                            .size(px(72.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(l.r.sheet))
                            .bg(c(l.p.primary))
                            .shadow(shadow(l.p.foreground, 0.14, 4., 12.))
                            .child(icon(Icon::Feather, 36., l.p.primary_foreground)),
                    )
                    .child(
                        div()
                            .h(px(196.))
                            .max_w(px(400.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap_3()
                            .text_center()
                            .child(
                                heading(title, l)
                                    .text_size(px(dt::font::DISPLAY))
                                    .line_height(px(34.)),
                            )
                            .child(muted(sentence, l)),
                    )
                    .child(dots),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_6()
                    .pt_3()
                    .pb_4()
                    .child(
                        button("link-device", "Link this device")
                            .primary()
                            .large()
                            .full()
                            .on_click(cx.listener(|this, _, _, cx| this.start_link(cx))),
                    )
                    .child(
                        small(
                            "Songbird on a computer works alongside your phone. Set up Songbird on your phone first.",
                            l,
                        )
                        .text_center(),
                    ),
            )
            .into_any_element()
    }

    /// "Linked": the account is on this device; Continue opens the app.
    fn linked(l: Look, cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("linked-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap_4()
                    .px_6()
                    .pb_6()
                    .child(
                        div()
                            .size(px(64.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(c(l.p.accent))
                            .child(icon(Icon::ShieldCheck, 30., l.p.accent_foreground)),
                    )
                    .child(heading("Linked", l).text_size(px(dt::font::DISPLAY)).line_height(px(34.)))
                    .child(muted(
                        "This device is linked to your phone. Your chats appear here as they sync, still end-to-end encrypted.",
                        l,
                    )),
            )
            .child(
                div().px_6().pt_3().pb_4().child(
                    button("linked-continue", "Continue")
                        .primary()
                        .large()
                        .full()
                        .on_click(cx.listener(|this, _, window, cx| this.finish(window, cx))),
                ),
            )
            .into_any_element()
    }

    /// Continue: the window leaves the flow for the app.
    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        set_linking(false, cx);
        let name = crate::core::model::model(cx)
            .read(cx)
            .profile
            .name
            .trim()
            .to_owned();
        if !name.is_empty() {
            crate::design::toast::show(format!("Welcome back, {name}"), cx);
        }
        window.refresh();
    }

    fn link(
        &self,
        code: Option<&str>,
        problem: Option<SharedString>,
        l: Look,
        reduced: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown: AnyElement = match (code, &problem) {
            (Some(code), _) => qr_code(
                code,
                CODE_SIDE,
                "Link code. Scan it with Songbird on your phone.",
                l,
            )
            .map_or_else(
                || muted("This code couldn't be drawn.", l).into_any_element(),
                IntoElement::into_any_element,
            ),
            (None, Some(_)) => div()
                .size(px(CODE_SIDE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(l.r.card))
                .bg(c(l.p.muted))
                .child(icon(Icon::Laptop, 40., l.p.muted_foreground))
                .into_any_element(),
            (None, None) => div()
                .size(px(CODE_SIDE))
                .flex()
                .items_center()
                .justify_center()
                .child(spinner(24., l, reduced))
                .into_any_element(),
        };
        let steps = [
            "Open Songbird on your phone.",
            "Go to You, then Linked devices, then Link a device.",
            "Point your phone at this code.",
        ];
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("link-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .px_6()
                    .pt_4()
                    .pb_6()
                    .child(
                        heading("Link this device", l)
                            .text_size(px(dt::font::DISPLAY))
                            .line_height(px(34.)),
                    )
                    .child(muted(
                        "Use Songbird here alongside your phone. Your phone stays the main device.",
                        l,
                    ))
                    .child(div().flex().justify_center().py_2().child(shown))
                    .children(problem.clone().map(|p| banner(Tone::Warning, Icon::Alert, p, l)))
                    .child(
                        div()
                            .id("link-steps")
                            .role(Role::List)
                            .aria_label("How to link")
                            .flex()
                            .flex_col()
                            .gap_2()
                            .children(steps.iter().enumerate().map(|(i, step)| {
                                div()
                                    .id(("link-step", i))
                                    .role(Role::ListItem)
                                    .aria_label(SharedString::from(format!("{}. {step}", i + 1)))
                                    .flex()
                                    .gap_3()
                                    .child(
                                        div()
                                            .size(px(22.))
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded_full()
                                            .bg(c(l.p.accent))
                                            .text_size(px(dt::font::CAPTION))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(l.p.accent_foreground))
                                            .child(SharedString::from((i + 1).to_string())),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(dt::font::BODY_DESKTOP))
                                            .line_height(px(22.))
                                            .child(*step),
                                    )
                            })),
                    )
                    .child(small(
                        "The code works for ten minutes. Your messages stay end-to-end encrypted on every device.",
                        l,
                    )),
            )
            .children(problem.is_some().then(|| {
                div().px_6().pt_3().pb_4().child(
                    button("link-again", "Show a new code")
                        .primary()
                        .large()
                        .full()
                        .on_click(cx.listener(|this, _, _, cx| this.start_link(cx))),
                )
            }))
            .into_any_element()
    }

    fn factor(
        &self,
        wrong: bool,
        busy: bool,
        by_passkey: bool,
        problem: Option<SharedString>,
        l: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let length = self.pin.read(cx).value().len();
        let problem = problem.or_else(|| {
            wrong.then(|| {
                SharedString::from(if by_passkey {
                    "That passkey wasn't accepted. Try again, or enter your PIN."
                } else {
                    "That PIN isn't right. Try again."
                })
            })
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .px_6()
                    .pt_4()
                    .pb_6()
                    .child(
                        heading("Enter your PIN", l)
                            .text_size(px(dt::font::DISPLAY))
                            .line_height(px(34.)),
                    )
                    .child(muted(
                        "Your account has two-step verification. Enter the PIN you chose on your phone, or use one of your passkeys, to finish linking this device.",
                        l,
                    ))
                    .child(labelled_field(
                        &self.pin,
                        "Two-step PIN",
                        Some("6 to 12 digits.".into()),
                        problem,
                        l,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_6()
                    .pt_3()
                    .pb_4()
                    .child(
                        button(
                            "link-pin",
                            if busy && !by_passkey { "Linking…" } else { "Link this device" },
                        )
                        .primary()
                        .large()
                        .full()
                        .disabled(busy || !(6..=12).contains(&length))
                        .on_click(cx.listener(|this, _, _, cx| this.submit_pin(cx))),
                    )
                    .children(passkeys::available().then(|| {
                        button(
                            "link-passkey",
                            if busy && by_passkey {
                                "Waiting for your passkey…"
                            } else {
                                "Use a passkey instead"
                            },
                        )
                        .ghost()
                        .full()
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| this.use_passkey(cx)))
                    })),
            )
            .into_any_element()
    }
}

use std::sync::Arc;

impl Render for Flow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let reduced = !crate::core::model::model(cx).read(cx).settings.animations;
        let wide = crate::shell::root::is_wide(window);
        let can_go_back = !matches!(self.step, Step::Welcome | Step::Linked);
        let body = match &self.step {
            Step::Welcome => self.welcome(l, cx),
            Step::Link { code, problem } => {
                let (code, problem) = (code.clone(), problem.clone());
                self.link(code.as_deref(), problem, l, reduced, cx)
            }
            Step::Factor {
                wrong,
                busy,
                by_passkey,
                problem,
            } => {
                let (wrong, busy, by_passkey, problem) =
                    (*wrong, *busy, *by_passkey, problem.clone());
                self.factor(wrong, busy, by_passkey, problem, l, cx)
            }
            Step::Linked => Self::linked(l, cx),
        };
        let bar = div()
            .h(px(52.))
            .flex()
            .flex_none()
            .items_center()
            .px_3()
            .children(can_go_back.then(|| {
                icon_btn(
                    "onboarding-back",
                    if l.m.back_arrow {
                        Icon::ArrowLeft
                    } else {
                        Icon::Back
                    },
                    "Back",
                )
                .on_click(cx.listener(|this, _, _, cx| this.back(cx)))
            }));
        let height = (f32::from(window.viewport_size().height) - 64.).clamp(480., 700.);
        let card = div()
            .id("onboarding")
            .role(Role::Group)
            .aria_label("Set up Songbird")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.back(cx);
                }
            }))
            .flex()
            .flex_col()
            .pt_2()
            .bg(c(l.p.card))
            .overflow_hidden()
            .child(bar)
            .child(div().flex_1().min_h_0().child(body));
        let card = if wide {
            card.w(px(CARD_W))
                .h(px(height))
                .rounded(px(l.r.sheet))
                .border_1()
                .border_color(c(l.p.border))
                .shadow(shadow(l.p.foreground, 0.12, 8., 24.))
        } else {
            card.size_full()
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .when(wide, |el| el.p_6())
            .bg(c(l.p.chat_bg))
            .child(card)
    }
}

/// Why no passkey answered, in words; nothing when the person cancelled.
const fn passkey_words(failure: PasskeyFailure) -> Option<&'static str> {
    match failure {
        PasskeyFailure::Cancelled => None,
        PasskeyFailure::NotAllowed => {
            Some("None of your passkeys could be used on this computer. Enter your PIN instead.")
        }
        PasskeyFailure::Unavailable => {
            Some("This computer can't use passkeys. Enter your PIN instead.")
        }
    }
}

/// What the window shows when the core can't run: what went wrong, in the core's words, and
/// what the person can do.
pub fn failed(failure: &Failure, window: &mut Window, cx: &mut App) -> AnyElement {
    let l = look(window, cx);
    let advice = match failure {
        Failure::Platform(_) => {
            "Songbird couldn't get this device's key from the system's keychain. Unlock the keychain, then open Songbird again."
        }
        Failure::Vault(_) => {
            "Songbird's data on this device couldn't be opened with this device's key. If it was copied from another computer, link this device again."
        }
        Failure::Store => {
            "The messages on this device couldn't be opened. Close Songbird and open it again; if it stays, link this device again."
        }
        Failure::Lock(_) => {
            "Songbird couldn't take its messages folder for itself. Check that the folder can be written to, close Songbird and open it again."
        }
    };
    div()
        .id("core-failed")
        .role(Role::Alert)
        .aria_label("Songbird couldn't start")
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_4()
        .p_6()
        .bg(c(l.p.background))
        .child(icon(Icon::Alert, 40., l.p.destructive))
        .child(heading("Songbird couldn't start", l))
        .child(div().max_w(px(440.)).text_center().child(muted(advice, l)))
        .child(
            div()
                .max_w(px(440.))
                .text_center()
                .child(small(SharedString::from(failure.to_string()), l)),
        )
        .child(
            button("core-failed-quit", "Quit Songbird")
                .primary()
                .on_click(|_, _, cx| cx.quit()),
        )
        .into_any_element()
}

/// A development build can hand the link code to a test peer, which plays the phone.
mod dev {
    /// Writes `code` to the file `SONGBIRD_DEV_LINK_CODE_FILE` names. Only in builds made for
    /// the development backend; a release build has no such door.
    #[cfg(feature = "dev-tls")]
    pub fn wrote(code: &str) {
        if let Some(path) = std::env::var_os("SONGBIRD_DEV_LINK_CODE_FILE") {
            if let Err(e) = std::fs::write(&path, code) {
                log::warn!("the link code file: {e}");
            }
        }
    }

    #[cfg(not(feature = "dev-tls"))]
    pub fn wrote(_code: &str) {}
}
