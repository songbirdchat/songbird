//! Set up backups (BK-5): why → where → the recovery key → how often and media → on → done.

use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Context, Entity, SharedString, Subscription,
    Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{BackupConfig, BackupFrequency, CoreError};

use super::key::KeyCheck;
use super::parts::{FREQUENCIES, frequency, label};
use super::places::{Places, draft, watch};
use crate::core::model::{attempt, model, run};
use crate::design::{
    INSET_PLAIN, Icon, Look, Tone, banner, button, group, heading, hero_icon, look, muted, row,
    segmented,
};
use crate::shell::{nav, page::page};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Why,
    Where,
    Key,
    Options,
    Done,
}

impl Step {
    fn previous(self) -> Option<Self> {
        match self {
            Self::Why | Self::Done => None,
            Self::Where => Some(Self::Why),
            Self::Key => Some(Self::Where),
            Self::Options => Some(Self::Key),
        }
    }
}

pub struct Wizard {
    step: Step,
    /// The last move was forward: the next step comes in from the right.
    forward: bool,
    places: Entity<Places>,
    key: Entity<KeyCheck>,
    frequency: BackupFrequency,
    media: bool,
    saving: bool,
    problem: Option<SharedString>,
    /// Where backups went, for Done's sentence.
    chosen: BackupConfig,
    _subscriptions: Vec<Subscription>,
}

/// Opens the wizard over Backups.
pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let places = cx.new(|cx| Places::new("wizard", BackupConfig::default(), window, cx));
        let key = cx.new(|cx| KeyCheck::new(window, cx));
        let subscriptions = vec![watch(&places, cx), cx.observe(&key, |_, _, cx| cx.notify())];
        Wizard {
            step: Step::Why,
            forward: true,
            places,
            key,
            frequency: BackupFrequency::Daily,
            media: true,
            saving: false,
            problem: None,
            chosen: BackupConfig::default(),
            _subscriptions: subscriptions,
        }
    });
    nav::push("backup-wizard", view, cx);
}

impl Wizard {
    fn go(&mut self, step: Step, forward: bool, cx: &mut Context<Self>) {
        self.step = step;
        self.forward = forward;
        self.problem = None;
        cx.notify();
    }

    /// Keeps the settings, turns backups on and starts the first one.
    fn turn_on(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let mut config = draft(&self.places, cx);
        config.on = true;
        config.frequency = self.frequency;
        config.include_media = self.media;
        self.saving = true;
        self.problem = None;
        cx.notify();
        let chosen = config.clone();
        run(
            cx,
            |core| async move { core.set_backup_config(config).await },
            move |this: &mut Self, saved: Result<(), CoreError>, cx| {
                this.saving = false;
                match saved {
                    Ok(()) => {
                        this.chosen = chosen;
                        this.go(Step::Done, true, cx);
                        // The page shows how the first backup goes; a toast says it failed.
                        attempt(
                            cx,
                            "The first backup didn't finish. Backups shows why.",
                            |core| async move { core.back_up_now().await },
                        );
                    }
                    Err(e) => {
                        this.problem = Some(sentence(&e.to_string()).into());
                        cx.notify();
                    }
                }
            },
        );
    }

    fn step_view(
        &mut self,
        l: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, AnyElement) {
        let back = self.step.previous().map(|to| {
            button("wizard-back", "Back")
                .ghost()
                .full()
                .on_click(cx.listener(move |this, _, _, cx| this.go(to, false, cx)))
        });
        let actions = |primary: AnyElement| {
            div()
                .px_4()
                .flex()
                .flex_col()
                .gap_2()
                .child(primary)
                .children(back)
                .into_any_element()
        };
        match self.step {
            Step::Why => (
                intro(
                    Icon::Cloud,
                    "Back up your chats",
                    "If you lose or replace a device, a backup brings your messages back. It's encrypted with your recovery key, so only you can open it.",
                    l,
                )
                .into_any_element(),
                actions(
                    button("wizard-continue", "Continue")
                        .primary()
                        .large()
                        .full()
                        .on_click(cx.listener(|this, _, _, cx| this.go(Step::Where, true, cx)))
                        .into_any_element(),
                ),
            ),
            Step::Where => {
                let ready = self.places.read(cx).ready();
                (
                    div()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(title_and_lead(
                            "Where should backups go?",
                            "Wherever you choose, the backup is encrypted on this device first.",
                            l,
                        ))
                        .child(self.places.clone())
                        .into_any_element(),
                    actions(
                        button("wizard-continue", "Continue")
                            .primary()
                            .large()
                            .full()
                            .disabled(!ready)
                            .on_click(cx.listener(|this, _, _, cx| this.go(Step::Key, true, cx)))
                            .into_any_element(),
                    ),
                )
            }
            Step::Key => {
                let ok = self.key.read(cx).ok(cx);
                (
                    div()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(div().flex().justify_center().child(hero_icon(Icon::Key, l)))
                        .child(title_and_lead(
                            "Your recovery key",
                            "Backups are locked with this computer's recovery key, so guard it like a password. Save it, then type its last group of four to show you have it.",
                            l,
                        ))
                        .child(div().px_4().child(self.key.clone()))
                        .into_any_element(),
                    actions(
                        button("wizard-continue", "Continue")
                            .primary()
                            .large()
                            .full()
                            .disabled(!ok)
                            .on_click(cx.listener(|this, _, _, cx| this.go(Step::Options, true, cx)))
                            .into_any_element(),
                    ),
                )
            }
            Step::Options => {
                let labels: Vec<SharedString> = FREQUENCIES.iter().map(|f| frequency(*f).into()).collect();
                let chosen = FREQUENCIES.iter().position(|f| *f == self.frequency).unwrap_or(0);
                let this = cx.weak_entity();
                let media = self.media;
                (
                    div()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(title_and_lead(
                            "How often?",
                            "Backups run in the background while Songbird is open.",
                            l,
                        ))
                        .child(div().px_4().flex().child(segmented("wizard-often", "How often", &labels, chosen, l, move |i, _, cx| {
                            let _gone = this.update(cx, |this, cx| {
                                this.frequency = FREQUENCIES[i];
                                cx.notify();
                            });
                        })))
                        .child(group(
                            [row("wizard-media", "Include photos and videos")
                                .subtitle("Backups are bigger with media.")
                                .switch(media)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.media = !this.media;
                                    cx.notify();
                                }))
                                .into_any_element()],
                            INSET_PLAIN,
                            l,
                        ))
                        .children(self.problem.clone().map(|p| div().px_4().child(banner(Tone::Danger, Icon::Alert, p, l))))
                        .into_any_element(),
                    actions(
                        button("wizard-on", if self.saving { "Turning on…" } else { "Turn on backups" })
                            .primary()
                            .large()
                            .full()
                            .disabled(self.saving)
                            .on_click(cx.listener(|this, _, _, cx| this.turn_on(cx)))
                            .into_any_element(),
                    ),
                )
            }
            Step::Done => {
                let lead = format!(
                    "Your first backup to {} is running now. After that, Songbird backs up {}.",
                    label(self.chosen.destination),
                    frequency(self.chosen.frequency).to_lowercase()
                );
                let _ = window;
                (
                    intro(Icon::ShieldCheck, "Backups are on", lead, l).into_any_element(),
                    div()
                        .px_4()
                        .child(button("wizard-done", "Done").primary().large().full().on_click(|_, _, cx| {
                            nav::pop(cx);
                        }))
                        .into_any_element(),
                )
            }
        }
    }
}

/// A capital first letter and a full stop: the core's words read as a sentence.
pub fn sentence(words: &str) -> String {
    let mut chars = words.trim().chars();
    let mut out: String = chars
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    out.push_str(chars.as_str());
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

fn title_and_lead(title: &str, lead: &str, l: Look) -> impl IntoElement {
    div()
        .px_4()
        .flex()
        .flex_col()
        .gap_2()
        .child(heading(SharedString::from(title.to_owned()), l).text_size(px(dt::font::TITLE)))
        .child(muted(SharedString::from(lead.to_owned()), l))
}

fn intro(glyph: Icon, title: &str, lead: impl Into<SharedString>, l: Look) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_4()
        .pt_6()
        .child(hero_icon(glyph, l))
        .child(
            heading(SharedString::from(title.to_owned()), l)
                .text_size(px(dt::font::TITLE))
                .text_center(),
        )
        .child(div().max_w(px(420.)).text_center().child(muted(lead, l)))
}

impl Render for Wizard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let reduced = !model(cx).read(cx).settings.animations;
        let (content, actions) = self.step_view(l, window, cx);
        let step = div()
            .flex()
            .flex_col()
            .gap_6()
            .child(content)
            .child(actions);
        let step = if reduced {
            step.into_any_element()
        } else {
            let from = if self.forward { 24. } else { -24. };
            step.with_animation(
                SharedString::from(format!("wizard-{:?}", self.step)),
                Animation::new(Duration::from_secs_f32(dt::motion::BASE / 1000.)),
                move |el, t| el.opacity(t).ml(px(from * (1. - t))),
            )
            .into_any_element()
        };
        let body = div()
            .px_2()
            .py_4()
            .max_w(px(560.))
            .w_full()
            .mx_auto()
            .child(step);
        page(
            "backup-wizard",
            "Set up backups",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}
