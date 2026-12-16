//! Chat backup (BK-1, BK-2, BK-4): off, a call-out and the wizard; on, the status the core
//! reports (the last backup, its size, the run in progress, why the last one failed, each
//! problem with its fix), where backups go and a second copy, what's in them and how often,
//! then restore and turning them off. Everything is encrypted with this computer's recovery
//! key before it leaves (the core's `backup.rs`, which also runs them on schedule: BK-8).

use gpui_kit::{
    AnyView, App, ClickEvent, Context, Entity, SharedString, Subscription, Window, div, prelude::*,
    px,
};
use songbird_design_tokens as dt;
use songbird_session::{
    BackupConfig, BackupDestination, BackupDone, BackupProblemKind, BackupStatus, CoreError,
};

use super::parts::{FREQUENCIES, SECOND, frequency, glyph, label, note, progress_bar, size_words};
use super::places::{Places, draft, folder_words, watch};
use super::wizard::sentence;
use crate::core::model::{core, follow, run, send};
use crate::design::parts::Spoken as _;
use crate::design::time::when_label;
use crate::design::{
    INSET_PLAIN, INSET_TILE, Icon, Look, Tone, banner, button, card, empty_state, footnote, group,
    heading, hero_icon, icon_tile, look, muted, overlay, row, section_title, segmented, small,
    text, toast,
};
use crate::shell::{nav, page::page};

/// Backups, as the core keeps them.
pub struct Backups {
    config: Option<BackupConfig>,
    /// The settings couldn't be read.
    failed: bool,
    status: BackupStatus,
    /// A "Back up now" asked from this page is on its way.
    starting: bool,
    _subscriptions: Vec<Subscription>,
}

pub fn open(_window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let navigation = nav::state(cx);
        // Back from the wizard or a restore: the settings may have changed.
        let subscriptions = vec![cx.observe(&navigation, |this: &mut Backups, nav, cx| {
            if nav
                .read(cx)
                .top()
                .is_some_and(|top| top.as_ref() == "backups")
            {
                this.load(cx);
            }
        })];
        let mut page = Backups {
            config: None,
            failed: false,
            status: core(cx).backup_status().get(),
            starting: false,
            _subscriptions: subscriptions,
        };
        follow(
            cx,
            core(cx).backup_status().changes(),
            |this: &mut Backups, status, _| {
                this.status = status;
            },
        );
        page.load(cx);
        page
    });
    nav::push("backups", view, cx);
}

impl Backups {
    fn load(&mut self, cx: &mut Context<Self>) {
        run(
            cx,
            |core| async move { core.backup_config().await },
            |this: &mut Self, config: Result<BackupConfig, CoreError>, cx| {
                match config {
                    Ok(config) => {
                        this.config = Some(config);
                        this.failed = false;
                    }
                    Err(e) => {
                        log::warn!("the backup settings couldn't be read: {e}");
                        this.failed = this.config.is_none();
                    }
                }
                cx.notify();
            },
        );
    }

    /// Keeps `next`, showing it at once; the old settings come back if the core refuses.
    fn save(&mut self, next: BackupConfig, then_back_up: bool, cx: &mut Context<Self>) {
        let before = self.config.replace(next.clone());
        cx.notify();
        run(
            cx,
            |core| async move { core.set_backup_config(next).await },
            move |this: &mut Self, saved: Result<(), CoreError>, cx| match saved {
                Ok(()) => {
                    if then_back_up {
                        this.back_up_now(cx);
                    }
                }
                Err(e) => {
                    log::warn!("the backup settings weren't kept: {e}");
                    this.config = before;
                    toast::show(sentence(&e.to_string()), cx);
                    cx.notify();
                }
            },
        );
    }

    fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut BackupConfig)) {
        if let Some(mut next) = self.config.clone() {
            edit(&mut next);
            self.save(next, false, cx);
        }
    }

    fn back_up_now(&mut self, cx: &mut Context<Self>) {
        if self.starting || self.status.running.is_some() {
            return;
        }
        self.starting = true;
        cx.notify();
        run(
            cx,
            |core| async move { core.back_up_now().await },
            |this: &mut Self, done: Result<BackupDone, CoreError>, cx| {
                this.starting = false;
                if let Err(e) = done {
                    // The status card shows the problem the core kept; say it only otherwise.
                    if core(cx).backup_status().get().problem.is_none() {
                        toast::show(sentence(&e.to_string()), cx);
                    }
                }
                cx.notify();
            },
        );
    }

    /// Back up to: the destinations in a sheet; Save keeps the choice and backs up there.
    fn choose_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(config) = self.config.clone() else {
            return;
        };
        let page = cx.weak_entity();
        let sheet = cx.new(|cx| {
            let places = cx.new(|cx| Places::new("move", config.clone(), window, cx));
            Choose {
                subscription: watch(&places, cx),
                places,
                current: config,
                page,
            }
        });
        overlay::sheet_wide("Back up to", AnyView::from(sheet), 520., window, cx);
    }

    fn choose_second(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(config) = self.config.clone() else {
            return;
        };
        let page = cx.weak_entity();
        let mut items: Vec<_> = SECOND
            .into_iter()
            .filter(|d| *d != config.destination)
            .map(|d| {
                let page = page.clone();
                overlay::item(label(d), move |_, cx| {
                    let _gone = page.update(cx, |this, cx| {
                        this.change(cx, |c| c.second = Some(d));
                        this.back_up_now(cx);
                    });
                })
                .icon(glyph(d))
                .checked(config.second == Some(d))
            })
            .collect();
        items.push(
            overlay::item("None", move |_, cx| {
                let _gone = page.update(cx, |this, cx| this.change(cx, |c| c.second = None));
            })
            .checked(config.second.is_none())
            .rule(),
        );
        overlay::menu_at_click(event, items, window, cx);
    }

    fn turn_off(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(config) = &self.config else {
            return;
        };
        let detail = match config.second {
            Some(second) => format!(
                "Your backups in {} and {} are deleted, and new messages aren't backed up.",
                label(config.destination),
                label(second)
            ),
            None => format!(
                "Your backup in {} is deleted, and new messages aren't backed up.",
                label(config.destination)
            ),
        };
        let page = cx.weak_entity();
        overlay::confirm(
            "Turn off backups?",
            &detail,
            "Turn off",
            window,
            cx,
            move |_, cx| {
                send(
                    cx,
                    |core| async move { core.delete_backup().await },
                    move |done: Result<(), CoreError>, cx| {
                        match done {
                            Ok(()) => toast::show("Backups are off", cx),
                            Err(e) => toast::show(sentence(&e.to_string()), cx),
                        }
                        let _gone = page.update(cx, |this, cx| this.load(cx));
                    },
                );
            },
        );
    }

    fn off(&self, l: Look, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .child(
                card(l)
                    .mx_4()
                    .mt_2()
                    .py_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .child(hero_icon(Icon::Cloud, l))
                    .child(heading("Back up your chats", l).text_size(px(dt::font::TITLE)))
                    .child(
                        div().max_w(px(380.)).text_center().child(muted(
                            "Keep your messages if you lose or replace a device. Your recovery key locks them, so only you can open them.",
                            l,
                        )),
                    )
                    .child(
                        button("backups-set-up", "Set up backups")
                            .primary()
                            .on_click(|_, window, cx| super::wizard::open(window, cx)),
                    ),
            )
            .child(section_title("More", l))
            .child(self.more(false, l, cx))
    }

    fn more(&self, on: bool, l: Look, cx: &mut Context<Self>) -> impl IntoElement {
        let from = self.config.clone().unwrap_or_default();
        let mut rows = vec![
            row("backups-restore", "Restore from a backup")
                .tile(Icon::Download)
                .chevron()
                .on_click(move |_, window, cx| super::restore::open(from.clone(), window, cx))
                .into_any_element(),
        ];
        if on {
            rows.push(
                row("backups-off", "Turn off backups")
                    .tile(Icon::Trash)
                    .danger()
                    .on_click(cx.listener(|this, _, window, cx| this.turn_off(window, cx)))
                    .into_any_element(),
            );
        }
        group(rows, INSET_TILE, l)
    }

    fn status_card(
        &self,
        config: &BackupConfig,
        l: Look,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let status = &self.status;
        let running = status.running;
        let last = if status.last_ms == 0 {
            "No backup yet".to_owned()
        } else {
            format!(
                "Last backup {} · {}",
                when_label(status.last_ms).to_lowercase(),
                size_words(status.last_bytes)
            )
        };
        let what = format!(
            "{} · {}",
            frequency(config.frequency),
            if config.include_media {
                "Photos and videos included"
            } else {
                "Messages only"
            }
        );
        let heading_line = format!("Backing up to {}", label(config.destination));
        let mut spoken = format!("{heading_line}. {last}. {what}.");
        let second = config
            .second
            .map(|d| format!("A second copy in {}", label(d)));
        if let Some(second) = &second {
            spoken.push_str(&format!(" {second}."));
        }
        let summary = div()
            .id("backup-summary")
            .spoken(SharedString::from(spoken))
            .flex()
            .items_start()
            .gap_3()
            .child(icon_tile(glyph(config.destination), l))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        text(heading_line, dt::font::BODY_DESKTOP, 20., l.p.foreground)
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD),
                    )
                    .child(text(last, dt::font::SMALL, 18., l.p.muted_foreground))
                    .child(text(what, dt::font::SMALL, 18., l.p.muted_foreground))
                    .children(second.map(|s| text(s, dt::font::SMALL, 18., l.p.muted_foreground))),
            );
        let progress = running.map(|p| {
            #[allow(clippy::cast_precision_loss)]
            let fraction = if p.total > 0 {
                p.done as f32 / p.total as f32
            } else {
                0.
            };
            let words = if p.total > 0 {
                format!("Backing up… {}%", (fraction.clamp(0., 1.) * 100.).round())
            } else {
                "Backing up…".to_owned()
            };
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(progress_bar("backup-progress", "Backing up", fraction, l))
                .child(small(words, l))
        });
        let place = label(config.destination);
        let problem = (running.is_none())
            .then(|| status.problem.clone())
            .flatten()
            .map(|problem| {
                let (words, fix, other) = match status.problem_kind {
                    BackupProblemKind::StorageFull => (
                        format!(
                            "Your last backup didn't finish because {place} is full. Free up space there, or choose another place."
                        ),
                        Some(("Choose another place", true)),
                        Some(("Try again", false)),
                    ),
                    BackupProblemKind::SignedOut => (
                        format!(
                            "Your last backup didn't finish because Songbird was signed out of {place}. Sign in again to keep backing up."
                        ),
                        Some(("Sign in again", true)),
                        None,
                    ),
                    BackupProblemKind::Other => (
                        format!("Your last backup didn't finish. {}", sentence(&problem)),
                        Some(("Try again", false)),
                        Some(("Choose another place", true)),
                    ),
                };
                let fixes = [fix.map(|f| (f, true)), other.map(|f| (f, false))]
                    .into_iter()
                    .flatten()
                    .map(|((words, choose), primary)| {
                        let b = button(SharedString::from(format!("backup-fix-{words}")), words).small();
                        let b = if primary { b.primary() } else { b.ghost() };
                        b.on_click(cx.listener(move |this, _, window, cx| {
                            if choose {
                                this.choose_place(window, cx);
                            } else {
                                this.back_up_now(cx);
                            }
                        }))
                    });
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(banner(Tone::Warning, Icon::Alert, words, l))
                    .child(div().flex().gap_2().children(fixes))
            });
        let busy = running.is_some() || self.starting;
        card(l)
            .mx_4()
            .mt_2()
            .flex()
            .flex_col()
            .gap_3()
            .child(summary)
            .children(progress)
            .children(problem)
            .child(
                div().flex().child(
                    button(
                        "backup-now",
                        if busy { "Backing up…" } else { "Back up now" },
                    )
                    .outline()
                    .icon(Icon::Upload)
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.back_up_now(cx))),
                ),
            )
    }

    fn on(&self, config: &BackupConfig, l: Look, cx: &mut Context<Self>) -> impl IntoElement {
        let mut place = vec![
            row("backup-place", label(config.destination))
                .tile(glyph(config.destination))
                .subtitle(if config.destination == BackupDestination::Folder {
                    folder_words(&config.folder)
                } else {
                    note(config.destination).to_owned()
                })
                .chevron()
                .on_click(cx.listener(|this, _, window, cx| this.choose_place(window, cx)))
                .into_any_element(),
        ];
        place.push(
            row("backup-second", "Second destination")
                .tile(Icon::Layers)
                .subtitle("Keep a second copy somewhere else")
                .value(config.second.map_or("None", label))
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    this.choose_second(event, window, cx);
                }))
                .into_any_element(),
        );
        let labels: Vec<SharedString> = FREQUENCIES.iter().map(|f| frequency(*f).into()).collect();
        let chosen = FREQUENCIES
            .iter()
            .position(|f| *f == config.frequency)
            .unwrap_or(0);
        let page = cx.weak_entity();
        let media = config.include_media;
        div()
            .flex()
            .flex_col()
            .child(self.status_card(config, l, cx))
            .child(section_title("Back up to", l))
            .child(group(place, INSET_TILE, l))
            .child(section_title("Options", l))
            .child(group(
                [
                    row("backup-media", "Include photos and videos")
                        .subtitle("Backups are bigger with media.")
                        .switch(media)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change(cx, |c| c.include_media = !media);
                        }))
                        .into_any_element(),
                    div()
                        .px_4()
                        .py_3()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().flex_1().child(text(
                            "How often",
                            dt::font::BODY_DESKTOP,
                            20.,
                            l.p.foreground,
                        )))
                        .child(segmented(
                            "backup-often",
                            "How often",
                            &labels,
                            chosen,
                            l,
                            move |i, _, cx| {
                                let _gone = page.update(cx, |this, cx| {
                                    this.change(cx, |c| c.frequency = FREQUENCIES[i]);
                                });
                            },
                        ))
                        .into_any_element(),
                ],
                INSET_PLAIN,
                l,
            ))
            .child(footnote(
                "A backup runs when one is due, while Songbird is open.",
                l,
            ))
            .child(section_title("More", l))
            .child(self.more(true, l, cx))
    }
}

impl Render for Backups {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let body = match self.config.clone() {
            Some(config) if config.on => self.on(&config, l, cx).into_any_element(),
            Some(_) => self.off(l, cx).into_any_element(),
            None if self.failed => div()
                .flex()
                .flex_col()
                .child(empty_state(
                    Icon::Alert,
                    "Couldn't load your backup settings",
                    "Try again in a moment.",
                    Some(
                        button("backups-retry", "Try again")
                            .outline()
                            .on_click(cx.listener(|this, _, _, cx| this.load(cx)))
                            .into_any_element(),
                    ),
                    l,
                ))
                .into_any_element(),
            None => div().h(px(120.)).into_any_element(),
        };
        let body = div().pt_2().flex().flex_col().child(body).child(footnote(
            "Backups are encrypted with your recovery key before they leave this computer.",
            l,
        ));
        page("backups", "Chat backup", Vec::new(), body, window, cx)
    }
}

/// The sheet choosing where backups go.
struct Choose {
    places: Entity<Places>,
    current: BackupConfig,
    page: gpui_kit::WeakEntity<Backups>,
    subscription: Subscription,
}

impl Render for Choose {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = &self.subscription;
        let l = look(window, cx);
        let next = draft(&self.places, cx);
        let can_save = self.places.read(cx).ready() && next != self.current;
        div()
            .flex()
            .flex_col()
            .child(
                // The list scrolls; Cancel and Save stay in sight under it.
                div()
                    .id("choose-place")
                    .max_h(px(480.))
                    .overflow_y_scroll()
                    .py_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(self.places.clone())
                    .child(footnote(
                        "Wherever you choose, the backup is encrypted on this device first.",
                        l,
                    )),
            )
            .child(
                div()
                    .p_4()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        button("choose-cancel", "Cancel")
                            .ghost()
                            .on_click(|_, window, cx| overlay::close_sheet(window, cx)),
                    )
                    .child(
                        button("choose-save", "Save")
                            .primary()
                            .disabled(!can_save)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let mut next = draft(&this.places, cx);
                                next.on = true;
                                if next.second == Some(next.destination) {
                                    next.second = None;
                                }
                                let _gone =
                                    this.page.update(cx, |page, cx| page.save(next, true, cx));
                                overlay::close_sheet(window, cx);
                            })),
                    ),
            )
    }
}
