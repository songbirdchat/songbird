//! Contact us (PL-10) and "What is sent" (PL-11): a topic, at least ten characters, the
//! account only when chosen (anonymous otherwise), the redacted log only with consent after
//! its preview, and the reply time. The request is sealed to the support team's key by the
//! core; "Sent" is said only once the server has it.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::{
    App, Context, Entity, Role, SharedString, Subscription, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{CoreError, PlanLevel, Ticket, TicketKind, support_log};

use crate::core::model::{AppModel, model, run};
use crate::design::parts::Spoken as _;
use crate::design::{
    INSET_PLAIN, Icon, Tone, banner, button, c, chip, footnote, group, icon_btn, look, row,
    section_title, text, toast,
};
use crate::plans::parts::{copy, text_area, unsent};
use crate::shell::nav;
use crate::shell::page::page;

const KEY: &str = "Contact us";
const LOG_KEY: &str = "What is sent";
const TOPICS: [&str; 5] = ["Account", "Messages", "Calls", "Billing", "Something else"];
/// A request is a few paragraphs.
const LONGEST: usize = 4000;

struct ContactPage {
    model: Entity<AppModel>,
    topic: Option<usize>,
    message: Entity<TextareaState>,
    about_account: bool,
    logs: bool,
    sending: bool,
    _subscriptions: Vec<Subscription>,
}

/// Opens Contact us.
pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = model(cx);
        let message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Tell us what happened")
                .auto_grow(5, 12)
        });
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &message,
                window,
                |_: &mut ContactPage, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                },
            ),
        ];
        ContactPage {
            model,
            topic: None,
            message,
            about_account: false,
            logs: false,
            sending: false,
            _subscriptions: subscriptions,
        }
    });
    nav::push(KEY, view, cx);
}

impl ContactPage {
    fn count(&self, cx: &App) -> usize {
        self.message.read(cx).value().trim().chars().count()
    }

    fn ready(&self, cx: &App) -> bool {
        self.topic.is_some() && (10..=LONGEST).contains(&self.count(cx)) && !self.sending
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let Some(topic) = self.topic.and_then(|i| TOPICS.get(i).copied()) else {
            return;
        };
        if !self.ready(cx) {
            return;
        }
        self.sending = true;
        cx.notify();
        let kind = if topic == "Billing" {
            TicketKind::Billing
        } else {
            TicketKind::Help
        };
        let written = format!("[{topic}] {}", self.message.read(cx).value().trim());
        // Exactly the scrubbed text the preview shows, and only with consent.
        let log = self.logs.then(support_log).filter(|log| !log.is_empty());
        let about = self.about_account;
        run(
            cx,
            move |core| async move { core.open_ticket(kind, written, log, about).await },
            |this, sent: Result<Ticket, CoreError>, cx| {
                this.sending = false;
                match sent {
                    Ok(_) => {
                        super::home::reload(cx);
                        if nav::state(cx)
                            .read(cx)
                            .top()
                            .is_some_and(|key| key.as_ref() == KEY)
                        {
                            nav::pop(cx);
                        }
                        toast::show("Sent. We'll get back to you soon.", cx);
                    }
                    // The server's own reason (no support key in this build, a server that
                    // doesn't take requests yet) is said as it is; a lost connection plainly.
                    Err(e) => toast::show(
                        unsent(
                            &e,
                            "Your request couldn't be sent. Check your connection and try again.",
                        ),
                        cx,
                    ),
                }
                cx.notify();
            },
        );
    }
}

impl Render for ContactPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let count = self.count(cx);
        let ready = self.ready(cx);
        let plus = self.model.read(cx).plan.level == PlanLevel::Plus;
        let (about, logs) = (self.about_account, self.logs);

        let topics = div()
            .id("contact-topics")
            .role(Role::RadioGroup)
            .aria_label("Topic")
            .px_4()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(TOPICS.iter().enumerate().map(|(i, topic)| {
                chip(
                    ("contact-topic", i),
                    *topic,
                    self.topic == Some(i),
                    l,
                    cx.listener(move |this, _, _, cx| {
                        this.topic = Some(i);
                        cx.notify();
                    }),
                )
                // One topic is chosen: a radio button, not a toggle.
                .role(Role::RadioButton)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(TOPICS.len())
            }));

        let body = div()
            .flex()
            .flex_col()
            .child(section_title("What is it about?", l))
            .child(topics)
            .child(section_title("Message", l))
            .child(div().px_4().child(text_area(&self.message, "Your message", l)))
            .child(footnote(
                if count < 10 {
                    "A few words about what happened, at least 10 characters."
                } else if count > LONGEST {
                    "That's longer than a request can be. Keep it under 4,000 characters."
                } else {
                    "Don't include passwords or your recovery key."
                },
                l,
            ))
            .child(section_title("Your account", l))
            .child(group(
                [row("contact-account", "About my account")
                    .subtitle(
                        "Attaches your account so we can look into it. Leave it off to write anonymously.",
                    )
                    .switch(about)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.about_account = !this.about_account;
                        cx.notify();
                    }))
                    .into_any_element()],
                INSET_PLAIN,
                l,
            ))
            .child(section_title("Logs", l))
            .child(group(
                [
                    row("contact-logs", "Include redacted logs")
                        .subtitle(
                            "Technical events since Songbird opened, up to the last 24 hours. Never message content.",
                        )
                        .switch(logs)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.logs = !this.logs;
                            cx.notify();
                        }))
                        .into_any_element(),
                    row("contact-preview", "Preview what is sent")
                        .chevron()
                        .on_click(|_, window, cx| open_log(window, cx))
                        .into_any_element(),
                ],
                INSET_PLAIN,
                l,
            ))
            .child(footnote(
                if logs {
                    "You agree to attach the redacted log you can preview above. Names, numbers, addresses and ids are removed on your device before anything is sent. We delete it when your request is closed."
                } else {
                    "Logs help us find problems faster. They are attached only if you turn this on."
                },
                l,
            ))
            .child(footnote(
                if plus {
                    "Priority support: we usually reply within 1 working day."
                } else {
                    "We usually reply within 2 working days."
                },
                l,
            ))
            .child(
                div().px_4().pt_5().child(
                    button("contact-send", if self.sending { "Sending…" } else { "Send" })
                        .primary()
                        .large()
                        .full()
                        .icon(Icon::Send)
                        .disabled(!ready)
                        .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
                ),
            );
        page(KEY, KEY, Vec::new(), body, window, cx)
    }
}

// ------------------------------------------------------------------ what is sent

/// Exactly what a support request attaches: the scrubbed log, read from the core.
struct LogPage {
    lines: Vec<SharedString>,
}

fn read_log() -> Vec<SharedString> {
    support_log()
        .lines()
        .map(|line| SharedString::from(line.to_owned()))
        .collect()
}

/// Opens "What is sent".
pub fn open_log(_window: &mut Window, cx: &mut App) {
    let view = cx.new(|_| LogPage { lines: read_log() });
    nav::push(LOG_KEY, view, cx);
}

impl Render for LogPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let mono = cx.theme().mono_font_family.clone();
        let log = div()
            .id("support-log")
            .role(Role::Group)
            .aria_label("Redacted log")
            .p_3()
            .rounded(px(l.r.card))
            .bg(c(l.p.muted))
            .border_1()
            .border_color(c(l.p.border))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .font_family(mono);
        let log = if self.lines.is_empty() {
            log.child(
                div()
                    .id("support-log-empty")
                    .spoken("Nothing logged yet in this session.")
                    .child(text(
                        "Nothing logged yet in this session.",
                        dt::font::CAPTION,
                        16.,
                        l.p.foreground,
                    )),
            )
        } else {
            log.children(self.lines.iter().enumerate().map(|(i, line)| {
                div()
                    .id(("support-log-line", i))
                    .spoken(line.clone())
                    .w_full()
                    .min_w_0()
                    // Wrapped: a long line must not widen the page past the window.
                    .child(text(line.clone(), dt::font::CAPTION, 16., l.p.foreground).w_full())
            }))
        };
        let actions = vec![
            icon_btn("support-log-refresh", Icon::Refresh, "Read the log again")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.lines = read_log();
                    cx.notify();
                }))
                .into_any_element(),
            icon_btn("support-log-copy", Icon::Copy, "Copy the redacted log")
                .disabled(self.lines.is_empty())
                .on_click(|_, _, cx| copy(support_log(), "Redacted log copied", cx))
                .into_any_element(),
        ];
        let body = div()
            .flex()
            .flex_col()
            .child(div().px_4().pt_4().flex().flex_col().child(banner(
                Tone::Secure,
                Icon::ShieldCheck,
                "This is exactly what is attached. Email addresses, phone numbers, usernames, IP addresses and ids are replaced on your device. Logs never contain message content.",
                l,
            )))
            .child(div().px_4().pt_3().flex().flex_col().child(log))
            .child(footnote(
                "Replaced items are shown in brackets, such as [email] or [ip].",
                l,
            ));
        page(LOG_KEY, LOG_KEY, actions, body, window, cx)
    }
}
