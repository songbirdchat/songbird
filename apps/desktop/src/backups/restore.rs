//! Restore from a backup (BK-6): where it is, the recovery key that opens it (and the
//! account's PIN when the core asks), the restore, and a clear end. Nothing changes on this
//! computer unless the whole backup verifies (the core's promise).

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{App, Context, Entity, SharedString, Subscription, Window, div, prelude::*, px};
use songbird_design_tokens as dt;
use songbird_session::{BackupConfig, CoreError, RestoreSummary};

use super::parts::{format_key, key_symbols, mono, thousands};
use super::places::{Places, draft, watch};
use super::wizard::sentence;
use crate::core::model::{model, run};
use crate::design::parts::Spoken as _;
use crate::design::{
    Icon, Look, Tone, banner, button, heading, hero_icon, icon, labelled_field, look, muted,
    section_title, small, spinner, text,
};
use crate::shell::{nav, page::page};

enum Phase {
    Start,
    Running,
    Done(RestoreSummary),
    Failed(SharedString),
}

pub struct Restore {
    phase: Phase,
    places: Entity<Places>,
    key: Entity<InputState>,
    pin: Entity<InputState>,
    /// The core said this account has a PIN.
    needs_pin: bool,
    /// The core said the key doesn't check out: a typo.
    typo: bool,
    /// What went wrong before anything started, in the core's words.
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// Opens Restore from a backup, starting from where this computer's backups go.
pub fn open(from: BackupConfig, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let places = cx.new(|cx| Places::new("restore", from, window, cx));
        let key = cx.new(|cx| {
            InputState::new(window, cx).placeholder("XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-…")
        });
        let pin = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("PIN")
                .masked(true)
                .validate(|s, _| s.len() <= 12 && s.bytes().all(|b| b.is_ascii_digit()))
        });
        let subscriptions = vec![
            watch(&places, cx),
            cx.subscribe_in(
                &key,
                window,
                |this: &mut Restore, key, event: &InputEvent, window, cx| {
                    match event {
                        InputEvent::Change => {
                            // Typed or pasted, the key shows in dashed groups of four.
                            let typed = key.read(cx).value().to_string();
                            let shaped = format_key(&typed);
                            if shaped != typed {
                                key.update(cx, |key, cx| key.set_value(shaped, window, cx));
                            }
                            this.typo = false;
                            cx.notify();
                        }
                        InputEvent::PressEnter { .. } => this.restore(cx),
                        _ => {}
                    }
                },
            ),
            cx.subscribe_in(
                &pin,
                window,
                |this: &mut Restore, _, event: &InputEvent, _, cx| match event {
                    InputEvent::PressEnter { .. } => this.restore(cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
        ];
        Restore {
            phase: Phase::Start,
            places,
            key,
            pin,
            needs_pin: false,
            typo: false,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    nav::push("backup-restore", view, cx);
}

impl Restore {
    fn ready(&self, cx: &App) -> bool {
        key_symbols(&self.key.read(cx).value()).len() == 64
            && self.places.read(cx).ready()
            && (!self.needs_pin || self.pin.read(cx).value().len() >= 4)
    }

    fn restore(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.phase, Phase::Start) || !self.ready(cx) {
            return;
        }
        let from = draft(&self.places, cx);
        let key = key_symbols(&self.key.read(cx).value());
        let pin = self
            .needs_pin
            .then(|| self.pin.read(cx).value().to_string());
        self.phase = Phase::Running;
        self.problem = None;
        cx.notify();
        run(
            cx,
            move |core| async move { core.restore_backup(from, key, pin).await },
            |this: &mut Self, answer: Result<RestoreSummary, CoreError>, cx| {
                match answer {
                    Ok(summary) => this.phase = Phase::Done(summary),
                    Err(e) => {
                        let words = e.to_string();
                        if words.contains("PIN") {
                            this.needs_pin = true;
                            this.problem = Some(sentence(&words).into());
                            this.phase = Phase::Start;
                        } else if words.contains("doesn't check out") {
                            this.typo = true;
                            this.phase = Phase::Start;
                        } else if matches!(e, CoreError::Invalid(_)) {
                            this.problem = Some(sentence(&words).into());
                            this.phase = Phase::Start;
                        } else {
                            this.phase = Phase::Failed(sentence(&words).into());
                        }
                    }
                }
                cx.notify();
            },
        );
    }

    fn start(&self, l: Look, cx: &mut Context<Self>) -> impl IntoElement {
        let help: SharedString = "Spaces and dashes don't matter.".into();
        let typo = self.typo.then(|| {
            SharedString::from("That key doesn't check out. Look for a mistyped character.")
        });
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().flex().justify_center().child(hero_icon(Icon::Download, l)))
            .child(div().px_4().flex().flex_col().gap_4().child(muted(
                "Enter your recovery key. It's the 64 characters, in 16 groups of four, you saved when you made your account. Messages already on this computer are kept.",
                l,
            ))
            .child(div().font_family(mono()).child(labelled_field(&self.key, "Recovery key", None, None, l)))
            .child(line("restore-key-line", typo.clone().unwrap_or(help), typo.is_some(), l))
            .children(self.needs_pin.then(|| {
                labelled_field(
                    &self.pin,
                    "Your two-step PIN",
                    Some("This account has a PIN. Enter it to restore.".into()),
                    None,
                    l,
                )
            })))
            .child(section_title("Restore from", l))
            .child(self.places.clone())
            .child(
                div()
                    .px_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .children(self.problem.clone().map(|p| banner(Tone::Danger, Icon::Alert, p, l)))
                    .child(
                        button("restore-go", "Restore")
                            .primary()
                            .large()
                            .full()
                            .disabled(!self.ready(cx))
                            .on_click(cx.listener(|this, _, _, cx| this.restore(cx))),
                    ),
            )
    }
}

/// "1 message", "12,480 messages".
fn count(n: u32, one: &str, many: &str) -> String {
    format!(
        "{} {}",
        thousands(u64::from(n)),
        if n == 1 { one } else { many }
    )
}

/// The line under the key: what to know, or the typo the core found. A screen reader hears
/// it too.
fn line(id: &'static str, words: SharedString, problem: bool, l: Look) -> impl IntoElement {
    let ink = if problem {
        l.p.destructive
    } else {
        l.p.muted_foreground
    };
    div()
        .id(id)
        .spoken(words.clone())
        .flex()
        .items_center()
        .gap(px(6.))
        .children(problem.then(|| icon(Icon::Alert, 16., ink)))
        .child(text(words, dt::font::SMALL, 18., ink))
}

impl Render for Restore {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let reduced = !model(cx).read(cx).settings.animations;
        let body = match &self.phase {
            Phase::Start => self.start(l, cx).into_any_element(),
            Phase::Running => div()
                .flex()
                .flex_col()
                .items_center()
                .gap_4()
                .px_4()
                .pt_8()
                .child(spinner(28., l, reduced))
                .child(heading("Restoring your chats", l).text_size(px(dt::font::TITLE)))
                .child(muted("Finding and checking your backup. Keep Songbird open: this usually takes a minute or two.", l).text_center())
                .into_any_element(),
            Phase::Done(summary) => {
                let words = format!(
                    "{} in {} {} restored. Photos and videos download as you open them.",
                    count(summary.messages, "message", "messages"),
                    count(summary.chats, "chat", "chats"),
                    if summary.messages == 1 { "was" } else { "were" }
                );
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_4()
                    .pt_8()
                    .child(hero_icon(Icon::ShieldCheck, l))
                    .child(heading("Your chats are back", l).text_size(px(dt::font::TITLE)))
                    .child(muted(words, l).text_center())
                    .child(
                        button("restore-continue", "Continue")
                            .primary()
                            .large()
                            .full()
                            .on_click(|_, _, cx| {
                                nav::pop(cx);
                            }),
                    )
                    .into_any_element()
            }
            Phase::Failed(why) => div()
                .flex()
                .flex_col()
                .items_center()
                .gap_4()
                .px_4()
                .pt_8()
                .child(hero_icon(Icon::Alert, l))
                .child(heading("This backup can't be restored", l).text_size(px(dt::font::TITLE)))
                .child(
                    muted(
                        format!("{why} Nothing was restored: this computer is exactly as it was before."),
                        l,
                    )
                    .text_center(),
                )
                .child(
                    small(
                        "Try again, or choose an older backup. If it keeps happening, the backup may be from another account or changed since it was made.",
                        l,
                    )
                    .text_center(),
                )
                .child(
                    button("restore-again", "Try again")
                        .primary()
                        .large()
                        .full()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.phase = Phase::Start;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        };
        let body = div()
            .px_2()
            .py_4()
            .max_w(px(560.))
            .w_full()
            .mx_auto()
            .child(body);
        page(
            "backup-restore",
            "Restore from a backup",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}
