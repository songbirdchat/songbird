//! Report and block someone who wrote as a stranger. Nothing they wrote is sent unless the
//! person turns that on, and then exactly what is shown here.

use gpui_kit::{Context, SharedString, Window, div, prelude::*, px};
use songbird_design_tokens as dt;
use songbird_session::{CoreError, Reportable, ReportableMessage};

use super::model::first_name;
use super::row::sentence;
use crate::core::model::{run, send};
use crate::design::overlay;
use crate::design::time::when_label;
use crate::design::{INSET_PLAIN, button, group, look, row, said, section_title, toast};

/// Why someone is reported, for the moderator who reads the messages (the protocol's
/// `report::Reason`).
const REASONS: [(u8, &str); 5] = [
    (1, "Spam or scam"),
    (2, "Harassment or threats"),
    (3, "Content that may be illegal"),
    (4, "Pretending to be someone else"),
    (5, "Something else"),
];

/// The reason a report without messages is given: it isn't sent.
const OTHER: u8 = 5;

struct Report {
    account: [u8; 16],
    name: SharedString,
    blocked: bool,
    /// What could be sent.
    found: Reportable,
    include: bool,
    reason: Option<u8>,
    sending: bool,
}

/// Opens the sheet that reports `account`, shown as `name`, and blocks them.
pub fn report(
    account: [u8; 16],
    name: impl Into<SharedString>,
    blocked: bool,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    let name = name.into();
    let handle = window.window_handle();
    send(
        cx,
        move |core| async move { core.reportable(account).await },
        move |found: Result<Reportable, CoreError>, cx| match found {
            Ok(found) => {
                let title = format!("Report {}", first_name(&name));
                let _closed = handle.update(cx, |_, window, cx| {
                    let view = cx.new(|_| Report {
                        account,
                        name,
                        blocked,
                        found,
                        include: false,
                        reason: None,
                        sending: false,
                    });
                    overlay::sheet(title, view.into(), window, cx);
                });
            }
            Err(e) => toast::show(sentence(&e.to_string()), cx),
        },
    );
}

fn files(m: &ReportableMessage) -> String {
    match m.files {
        0 => String::new(),
        1 => " · with its file, which they can open".to_owned(),
        n => format!(" · with its {n} files, which they can open"),
    }
}

impl Report {
    fn explanation(&self) -> String {
        let name = &self.name;
        if !self.found.provable {
            return format!(
                "{name}'s messages are too old to report. You can still block them. They won't be told."
            );
        }
        let sent = if self.include {
            "and when, and a moderator reads the messages below."
        } else {
            "and when, but nothing they wrote."
        };
        let after = if self.blocked {
            "They won't be told."
        } else {
            "They're blocked, and they won't be told."
        };
        format!("Songbird learns that {name} wrote to you {sent} {after}")
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sending = true;
        cx.notify();
        let account = self.account;
        let provable = self.found.provable;
        let reason = self.reason.filter(|_| self.include).unwrap_or(OTHER);
        let messages: Vec<[u8; 16]> = if self.include {
            self.found.messages.iter().map(|m| m.id).collect()
        } else {
            Vec::new()
        };
        let handle = window.window_handle();
        run(
            cx,
            move |core| async move {
                if provable {
                    core.report_and_block(account, reason, messages)
                        .await
                        .map(Some)
                } else {
                    core.block(account).await.map(|()| None)
                }
            },
            move |this, done: Result<Option<bool>, CoreError>, cx| {
                this.sending = false;
                cx.notify();
                let said = match done {
                    Ok(None) => "Blocked".to_owned(),
                    Ok(Some(true)) => "Reported and blocked".to_owned(),
                    Ok(Some(false)) => "Blocked, but the report couldn't be sent. Try again from their contact info.".to_owned(),
                    Err(e) => return toast::show(sentence(&e.to_string()), cx),
                };
                toast::show(said, cx);
                // The window is being updated now: the sheet closes right after.
                cx.defer(move |cx| {
                    let _closed =
                        handle.update(cx, |_, window, cx| overlay::close_sheet(window, cx));
                });
            },
        );
    }
}

impl Render for Report {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let mut body = div().flex().flex_col().pb_4().child(
            said(
                self.explanation(),
                dt::font::BODY_DESKTOP,
                20.,
                l.p.foreground,
            )
            .px_4()
            .pb_4(),
        );
        if !self.found.messages.is_empty() {
            let include = row("report-include", "Include their messages")
                .switch(self.include)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.include = !this.include;
                    cx.notify();
                }));
            body = body.child(group([include.into_any_element()], INSET_PLAIN, l));
        }
        if self.include {
            let shown = self.found.messages.iter().enumerate().map(|(i, m)| {
                let when = when_label(m.at_ms) + &files(m);
                div()
                    .id(("report-message", i))
                    .px_4()
                    .py(px(10.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(said(
                        m.text.clone(),
                        dt::font::BODY_DESKTOP,
                        20.,
                        l.p.foreground,
                    ))
                    .child(said(when, dt::font::SMALL, 18., l.p.muted_foreground))
                    .into_any_element()
            });
            let reasons = REASONS.iter().map(|&(code, label)| {
                row(SharedString::from(format!("report-reason-{code}")), label)
                    .radio(self.reason == Some(code))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.reason = Some(code);
                        cx.notify();
                    }))
                    .into_any_element()
            });
            body = body
                .child(section_title("What the moderator gets", l))
                .child(group(shown, INSET_PLAIN, l))
                .child(section_title("Why are you reporting them?", l))
                .child(group(reasons, INSET_PLAIN, l));
        }
        let label = match (self.found.provable, self.blocked) {
            (false, _) => "Block",
            (true, true) => "Report",
            (true, false) => "Report and block",
        };
        body.child(
            div().px_4().pt_5().child(
                button("report-send", label)
                    .danger()
                    .large()
                    .full()
                    .disabled(self.sending || (self.include && self.reason.is_none()))
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            ),
        )
    }
}
