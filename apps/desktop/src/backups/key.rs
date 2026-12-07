//! This computer's recovery key, shown once the person proved it is them, with Copy and a
//! printable sheet, then the check that they kept it: its last group of four (BK-5, ON-8).
//!
//! A linked computer has a recovery key of its own, made by the core the first time it is
//! asked for: its backups are locked with it, so the wizard shows it before asking for its
//! last group (a phone showed its key when the account was made).

use std::path::PathBuf;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    Context, Entity, FontWeight, SharedString, Subscription, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::CoreError;
use zeroize::Zeroizing;

use super::parts::{key_groups, key_symbols, mono, tail_matches};
use crate::core::model::run;
use crate::design::parts::Spoken as _;
use crate::design::{
    Icon, Tone, banner, button, c, icon, labelled_field, look, muted, text, toast,
};

/// The key, the reveal and the check.
pub struct KeyCheck {
    key: Option<Zeroizing<String>>,
    /// The key couldn't be read, in the core's words.
    problem: Option<SharedString>,
    asking: bool,
    /// The key just showed: the field takes the keyboard at the next frame.
    focus_field: bool,
    typed: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl KeyCheck {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Last 4 characters")
                .validate(|t, _| key_symbols(t).len() <= 4 && t.len() <= 8)
        });
        let subscriptions =
            vec![
                cx.subscribe_in(&typed, window, |_, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                }),
            ];
        Self {
            key: None,
            problem: None,
            asking: false,
            focus_field: false,
            typed,
            _subscriptions: subscriptions,
        }
    }

    /// Whether the last group typed is the key's.
    pub fn ok(&self, cx: &gpui_kit::App) -> bool {
        self.key
            .as_ref()
            .is_some_and(|key| tail_matches(key, &self.typed.read(cx).value()))
    }

    /// Asks the person to prove it is them, then the core for the key.
    fn reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.asking {
            return;
        }
        self.asking = true;
        cx.notify();
        let this = cx.weak_entity();
        crate::lock::confirm(
            "show your recovery key",
            window,
            cx,
            move |yes, window, cx| {
                let _gone = this.update(cx, |this, cx| {
                    if !yes {
                        this.asking = false;
                        cx.notify();
                        return;
                    }
                    run(
                        cx,
                        |core| async move { core.recovery_key() },
                        |this: &mut Self, key: Result<String, CoreError>, cx| {
                            this.asking = false;
                            match key {
                                Ok(key) => {
                                    this.key = Some(Zeroizing::new(key));
                                    this.problem = None;
                                    this.focus_field = true;
                                }
                                Err(e) => this.problem = Some(e.to_string().into()),
                            }
                            cx.notify();
                        },
                    );
                });
                let _ = window;
            },
        );
    }

    fn copy(&self, cx: &mut Context<Self>) {
        if let Some(key) = &self.key {
            super::copy_key(key, cx);
        }
    }

    /// Saves the printable sheet where the person chooses.
    fn save(&self, cx: &mut Context<Self>) {
        let Some(key) = &self.key else {
            return;
        };
        let sheet = Zeroizing::new(format!(
            "SONGBIRD RECOVERY KEY\n\n{}\n\nThis key restores your Songbird backups and your account.\nKeep it somewhere safe and offline. Anyone with it can read your backups.\nSongbird can't recover it for you.\n",
            key.as_str()
        ));
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map_or_else(|| PathBuf::from("."), PathBuf::from);
        let documents = home.join("Documents");
        let start = if documents.is_dir() { documents } else { home };
        let answer = cx.prompt_for_new_path(&start, Some("songbird-recovery-key.txt"));
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(path))) = answer.await else {
                return;
            };
            let written = cx
                .background_spawn(async move { std::fs::write(&path, sheet.as_bytes()) })
                .await;
            cx.update(|cx| match written {
                Ok(()) => toast::show(
                    "Recovery key saved. Keep the file somewhere safe and offline.",
                    cx,
                ),
                Err(e) => {
                    log::warn!("the recovery sheet couldn't be saved: {e}");
                    toast::show("The sheet couldn't be saved there. Try another place.", cx);
                }
            });
        })
        .detach();
    }
}

impl Render for KeyCheck {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        if std::mem::take(&mut self.focus_field) {
            self.typed.update(cx, |field, cx| field.focus(window, cx));
        }
        let Some(key) = &self.key else {
            return div()
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .children(
                    self.problem
                        .clone()
                        .map(|p| banner(Tone::Danger, Icon::Alert, p, l)),
                )
                .child(
                    button(
                        "key-reveal",
                        if self.asking {
                            "Showing…"
                        } else {
                            "Show my recovery key"
                        },
                    )
                    .primary()
                    .icon(Icon::Key)
                    .disabled(self.asking)
                    .on_click(cx.listener(|this, _, window, cx| this.reveal(window, cx))),
                )
                .child(muted("Songbird asks you to confirm it's you first.", l).text_center())
                .into_any_element();
        };
        let groups = key_groups(key);
        let spoken = SharedString::from(format!("Recovery key: {}", groups.join(", ")));
        let blocks = div()
            .id("recovery-key")
            .spoken(spoken)
            .flex()
            .flex_wrap()
            .justify_center()
            .gap_2()
            .p_3()
            .rounded(px(l.r.card))
            .bg(c(l.p.secondary))
            .children(groups.into_iter().map(|group| {
                div()
                    .w(px(70.))
                    .py_2()
                    .flex()
                    .justify_center()
                    .rounded(px(l.r.small))
                    .bg(c(l.p.card))
                    .border_1()
                    .border_color(c(l.p.border))
                    .child(
                        text(group, dt::font::TITLE, 24., l.p.foreground)
                            .font_family(mono())
                            .font_weight(FontWeight::SEMIBOLD),
                    )
            }));
        let typed = key_symbols(&self.typed.read(cx).value());
        let ok = self.ok(cx);
        let (line, glyph, ink) = match (typed.len() >= 4, ok) {
            (false, _) => (
                "It's the last block of the key above.",
                Icon::Key,
                l.p.muted_foreground,
            ),
            (true, true) => ("That's right.", Icon::Check, l.p.foreground),
            (true, false) => (
                "That doesn't match. Check the last block of your key.",
                Icon::Alert,
                l.p.destructive,
            ),
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(blocks)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_2()
                    .child(
                        button("key-copy", "Copy")
                            .outline()
                            .icon(Icon::Copy)
                            .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
                    )
                    .child(
                        button("key-save", "Save printable sheet")
                            .outline()
                            .icon(Icon::Download)
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
            )
            .child(
                muted(
                    "Write it down or print it, and keep it somewhere safe and offline. Anyone with this key can read your backups.",
                    l,
                )
                .text_center(),
            )
            .child(labelled_field(&self.typed, "Last group of your recovery key", None, None, l))
            .child(
                div()
                    .id("key-check-line")
                    .spoken(line)
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(icon(glyph, 16., ink))
                    .child(text(line, dt::font::SMALL, 18., ink)),
            )
            .into_any_element()
    }
}
