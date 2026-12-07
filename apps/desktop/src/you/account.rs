//! Account (SET-7, GAP-6) and Account security (SET-8): the one account on this device, the
//! security notices, the two-step PIN, the passkeys, the recovery key, the report of what the
//! server holds, the inactivity clock, logging this device out and deleting the account.
//!
//! A desktop is a linked device (D-0208), and the core lets only the main phone change the
//! PIN and the passkeys, ask for the report and delete the account. So a linked desktop shows
//! those as they are and says where they change; a desktop that became the main device (after
//! restoring a backup) gets the controls.

use std::path::PathBuf;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyView, AnyWindowHandle, App, Context, Entity, SharedString, Subscription,
    WeakEntity, Window, div, prelude::*,
};
use songbird_design_tokens as dt;
use songbird_device::passkeys;
use songbird_session::{CoreError, Factors, Settings};

use super::Setting;
use super::parts::{change_settings, fact, failed, loading};
use crate::core::model::{AppModel, core, model, run, send};
use crate::design::overlay;
use crate::design::{
    INSET_PLAIN, INSET_TILE, Icon, Tone, avatar, banner, button, footnote, group, icon_btn,
    labelled_field, look, row, said, section_title, small, toast,
};
use crate::shell::nav;
use crate::shell::page::page;

/// The page's key and title.
const SECURITY: &str = "Account security";

/// The Account page.
struct Account {
    model: Entity<AppModel>,
    /// Whether this device is the account's main one.
    main: bool,
    report_busy: bool,
    /// How many invite codes this account may still make, once the server said.
    invites_left: Option<u64>,
    _subscriptions: Vec<Subscription>,
}

/// The Account page, new.
pub fn build(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let model = model(cx);
        let subscriptions = vec![cx.observe(&model, |_, _, cx| cx.notify())];
        run(
            cx,
            |core| async move { core.invite_allowance().await },
            |this: &mut Account, allowance, cx| {
                this.invites_left = allowance.ok().map(|a| a.allowance);
                cx.notify();
            },
        );
        Account {
            model,
            main: core(cx).is_main_device(),
            report_busy: false,
            invites_left: None,
            _subscriptions: subscriptions,
        }
    })
    .into()
}

/// Opens Account security over Account.
pub fn open_security(window: &mut Window, cx: &mut App) {
    super::list::open(Setting::Account, window, cx);
    push_security(cx);
}

fn push_security(cx: &mut App) {
    let view = cx.new(|cx| {
        let mut page = Security {
            main: core(cx).is_main_device(),
            factors: None,
            passkeys: Vec::new(),
            busy: false,
        };
        page.load(cx);
        page
    });
    nav::push(SECURITY, view, cx);
}

/// Erases the account from this device (a linked device logging itself out) and leaves the
/// settings: the window shows the start again.
pub fn log_out_here(cx: &mut App) {
    // Erasing the files is the core's own disk work: on its threads, not the window's.
    send(
        cx,
        |core| async move { core.forget_this_device() },
        |forgot, cx| match forgot {
            Ok(()) => {
                nav::pop_to_root(cx);
                nav::set_tab(nav::Tab::Chats, cx);
                toast::show("Logged out. Your chats are erased from this device.", cx);
            }
            Err(e) => toast::show(format!("Couldn't log out: {e}"), cx),
        },
    );
}

/// Asks, then logs this device out.
pub fn ask_log_out(window: &mut Window, cx: &mut App) {
    overlay::confirm(
        "Log out of this device?",
        "Your main phone keeps the account. Logging out erases it from this device only. Link it again from your main phone to use it.",
        "Log out here",
        window,
        cx,
        |_, cx| log_out_here(cx),
    );
}

impl Account {
    fn change(
        &mut self,
        change: impl FnOnce(&mut Settings) + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        change_settings(cx, change, |set, cx| {
            if let Err(e) = set {
                toast::show(format!("Couldn't change that: {e}"), cx);
            }
        });
    }

    /// Asks the server for its report of the account and saves it where the person says.
    fn request_report(&mut self, cx: &mut Context<Self>) {
        if self.report_busy {
            return;
        }
        self.report_busy = true;
        cx.notify();
        run(
            cx,
            |core| async move { core.account_report().await },
            |this, report: Result<String, CoreError>, cx| {
                this.report_busy = false;
                cx.notify();
                match report {
                    Ok(report) => Self::save_report(report, cx),
                    Err(e) => toast::show(format!("Couldn't get your report: {e}"), cx),
                }
            },
        );
    }

    fn save_report(report: String, cx: &mut Context<Self>) {
        let folder = std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join("Downloads"))
            .filter(|folder| folder.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let chosen = cx.prompt_for_new_path(&folder, Some("songbird-account-report.json"));
        cx.spawn(async move |_, cx| {
            let Some(path) = chosen.await.ok().and_then(Result::ok).flatten() else {
                return;
            };
            let written = cx
                .background_executor()
                .spawn(async move { std::fs::write(&path, report) })
                .await;
            cx.update(|cx| match written {
                Ok(()) => toast::show("Report saved", cx),
                Err(e) => toast::show(format!("Couldn't save the report: {e}"), cx),
            });
        })
        .detach();
    }
}

impl Render for Account {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (me, profile, settings) = {
            let m = self.model.read(cx);
            (
                m.me().unwrap_or_default(),
                m.profile.clone(),
                m.settings.clone(),
            )
        };
        let handle = profile.username.as_ref().map(|u| format!("@{u}"));
        let name = if profile.name.trim().is_empty() {
            handle.clone().unwrap_or_else(|| "This account".to_owned())
        } else {
            profile.name.clone()
        };
        let using = match &handle {
            Some(handle) => format!("{handle} · Using now"),
            None => "Using now".to_owned(),
        };

        let this_account = group(
            [row("account-this", name.clone())
                .lead(avatar(me, &name, 36., l, cx))
                .subtitle(using)
                .into_any_element()],
            crate::design::INSET_AVATAR,
            l,
        );

        let sign_in = group(
            [
                row("account-phone", "Phone number")
                    .tile(Icon::Phone)
                    .subtitle("Not needed. Your account is a random number, not a phone number or an email.")
                    .into_any_element(),
                row("account-username", "Username")
                    .tile(Icon::AtSign)
                    .value(handle.unwrap_or_else(|| "Not set".to_owned()))
                    .on_click(|_, window, cx| super::list::open(Setting::Profile, window, cx))
                    .into_any_element(),
            ],
            INSET_TILE,
            l,
        );

        let notices = settings.security_notifications;
        let security = group(
            [
                row("account-security", SECURITY)
                    .tile(Icon::ShieldCheck)
                    .subtitle("Two-step PIN, passkeys and your recovery key")
                    .chevron()
                    .on_click(|_, _, cx| push_security(cx))
                    .into_any_element(),
                row("account-notices", "Security notifications")
                    .tile(Icon::Bell)
                    .switch(notices)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change(move |s| s.security_notifications = !notices, cx);
                    }))
                    .into_any_element(),
            ],
            INSET_TILE,
            l,
        );

        let mut invites = row("account-invites", "Invites")
            .tile(Icon::Gift)
            .on_click(|_, window, cx| crate::plans::invite(window, cx));
        invites = match self.invites_left {
            Some(left) => invites.value(format!("{left} left")),
            None => invites.chevron(),
        };
        let devices = group(
            [
                row("account-devices", "Linked devices")
                    .tile(Icon::Laptop)
                    .chevron()
                    .on_click(|_, window, cx| super::list::open(Setting::LinkedDevices, window, cx))
                    .into_any_element(),
                invites.into_any_element(),
            ],
            INSET_TILE,
            l,
        );

        let months = settings.inactivity_months;
        // The server takes this choice only from the main phone.
        let away = if self.main {
            group(
                [6_u8, 12, 24].into_iter().map(|choice| {
                    row(
                        ("account-away", usize::from(choice)),
                        format!("{choice} months"),
                    )
                    .radio(months == choice)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change(move |s| s.inactivity_months = choice, cx);
                    }))
                    .into_any_element()
                }),
                INSET_PLAIN,
                l,
            )
        } else {
            group(
                [fact(
                    "account-away",
                    "Away for",
                    format!("{months} months"),
                    l,
                )],
                INSET_PLAIN,
                l,
            )
        };
        let away_note = if self.main {
            "Your devices are reminded a month and a week before. Using Songbird on any device restarts the clock."
        } else {
            "Your devices are reminded a month and a week before. Using Songbird on any device restarts the clock. Change it on your main phone: You, then Account."
        };

        let mut body = div()
            .flex()
            .flex_col()
            .child(section_title("This account", l))
            .child(this_account)
            .child(footnote(
                "One account on this device. Using a second account on the same device isn't available yet.",
                l,
            ))
            .child(section_title("How people find you", l))
            .child(sign_in)
            .child(section_title("Security", l))
            .child(security)
            .child(footnote(
                "Tell me in the chat when a contact's safety number changes, for example after they get a new phone.",
                l,
            ))
            .child(div().h_4())
            .child(devices)
            .child(section_title("Delete my account if I'm away for", l))
            .child(away)
            .child(footnote(away_note, l));

        if self.main {
            body = body
                .child(section_title("Your data", l))
                .child(group(
                    [row(
                        "account-report",
                        if self.report_busy { "Preparing your report…" } else { "Request account info" },
                    )
                    .tile(Icon::File)
                    .disabled(self.report_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.request_report(cx)))
                    .into_any_element()],
                    INSET_TILE,
                    l,
                ))
                .child(footnote(
                    "A report of what Songbird's servers hold about your account. It's short, because they hold very little. It doesn't include your messages, contacts or profile: those never reach our servers unencrypted.",
                    l,
                ))
                .child(div().h_6())
                .child(group(
                    [row("account-delete", "Delete my account")
                        .tile(Icon::Trash)
                        .danger()
                        .on_click(|_, window, cx| delete_sheet(window, cx))
                        .into_any_element()],
                    INSET_TILE,
                    l,
                ));
        } else {
            body = body
                .child(div().h_6())
                .child(group(
                    [row("account-log-out", "Log out of this device")
                        .tile(Icon::LogOut)
                        .danger()
                        .on_click(|_, window, cx| ask_log_out(window, cx))
                        .into_any_element()],
                    INSET_TILE,
                    l,
                ))
                .child(div().mx_4().mt_4().flex().flex_col().child(banner(
                    Tone::Info,
                    Icon::Smartphone,
                    "Your two-step PIN, your passkeys, the report of what our servers hold and deleting your account are on your main phone: You, then Account.",
                    l,
                )));
        }
        page("Account", "Account", Vec::new(), body, window, cx)
    }
}

// --- Account security ---

/// The Account security page.
struct Security {
    main: bool,
    /// The account's second factors: not asked yet, the answer, or why there is none.
    factors: Option<Result<Factors, SharedString>>,
    /// The passkeys' ids (hex).
    passkeys: Vec<String>,
    busy: bool,
}

impl Security {
    fn load(&mut self, cx: &mut Context<Self>) {
        self.factors = None;
        cx.notify();
        run(
            cx,
            |core| async move {
                let factors = core.factors().await?;
                let passkeys = if factors.passkeys > 0 {
                    core.passkeys().await.unwrap_or_default()
                } else {
                    Vec::new()
                };
                Ok::<_, CoreError>((factors, passkeys))
            },
            |this, loaded, cx| {
                match loaded {
                    Ok((factors, passkeys)) => {
                        this.factors = Some(Ok(factors));
                        this.passkeys = passkeys;
                    }
                    Err(e) => this.factors = Some(Err(e.to_string().into())),
                }
                cx.notify();
            },
        );
    }

    /// A change of the factors was asked: says how it went and reads them again.
    fn changed(
        &mut self,
        answer: Result<(), CoreError>,
        told: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.busy = false;
        match answer {
            Ok(()) => {
                toast::show(told, cx);
                self.load(cx);
            }
            Err(e) => toast::show(e.to_string(), cx),
        }
        cx.notify();
    }

    fn clear_pin(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        run(
            cx,
            |core| async move { core.clear_pin().await },
            |this, cleared, cx| this.changed(cleared, "Two-step PIN is off", cx),
        );
    }

    fn remove_passkey(&mut self, id: String, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        run(
            cx,
            |core| async move { core.remove_passkey(id).await },
            |this, removed, cx| this.changed(removed, "Passkey removed", cx),
        );
    }

    /// Makes a passkey with the system and registers it: the server's challenge, the system's
    /// own sheet, then the answer back to the server.
    fn add_passkey(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        run(
            cx,
            |core| async move { core.passkey_registration().await },
            |this, registration, cx| {
                let registration = match registration {
                    Ok(registration) => registration,
                    Err(e) => {
                        this.busy = false;
                        toast::show(e.to_string(), cx);
                        cx.notify();
                        return;
                    }
                };
                let (tx, rx) = tokio::sync::oneshot::channel();
                passkeys::create(
                    &registration.rp_id,
                    &registration.user_id,
                    &registration.user_name,
                    &registration.challenge,
                    Box::new(move |made| {
                        let _closed = tx.send(made);
                    }),
                );
                cx.spawn(async move |this, cx| {
                    let made = rx.await;
                    let _gone = this.update(cx, |this: &mut Security, cx| match made {
                        Ok(Ok(made)) => run(
                            cx,
                            |core| async move {
                                core.add_passkey(made.client_data_json, made.attestation_object)
                                    .await
                            },
                            |this: &mut Security, added, cx| {
                                this.changed(added, "Passkey added", cx)
                            },
                        ),
                        Ok(Err(passkeys::Failure::Cancelled)) | Err(_) => {
                            this.busy = false;
                            cx.notify();
                        }
                        Ok(Err(passkeys::Failure::NotAllowed)) => {
                            this.busy = false;
                            toast::show("The system didn't allow a passkey for Songbird here.", cx);
                            cx.notify();
                        }
                        Ok(Err(_)) => {
                            this.busy = false;
                            toast::show("Passkeys aren't available on this computer.", cx);
                            cx.notify();
                        }
                    });
                })
                .detach();
            },
        );
    }
}

impl Render for Security {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let reduced = !model(cx).read(cx).settings.animations;
        let body: AnyElement = match self.factors.clone() {
            None => loading(l, reduced).into_any_element(),
            Some(Err(why)) => failed(
                "security-retry",
                "Couldn't load your account's security",
                why,
                l,
                cx.listener(|this, _, _, cx| this.load(cx)),
            )
            .into_any_element(),
            Some(Ok(factors)) => self
                .loaded(factors, cx.weak_entity(), window, cx)
                .into_any_element(),
        };
        page(SECURITY, SECURITY, Vec::new(), body, window, cx)
    }
}

impl Security {
    fn loaded(
        &self,
        factors: Factors,
        this: WeakEntity<Self>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = look(window, cx);
        let main = self.main;
        let elsewhere = " Change it on your main phone: You, then Account.";

        // The PIN.
        let mut pin_rows = vec![fact(
            "security-pin",
            "Two-step PIN",
            if factors.pin { "On" } else { "Off" },
            l,
        )];
        if main {
            let page = this.clone();
            pin_rows.push(
                row(
                    "security-pin-set",
                    if factors.pin {
                        "Change PIN"
                    } else {
                        "Set a PIN"
                    },
                )
                .tile(Icon::Key)
                .chevron()
                .on_click(move |_, window, cx| pin_sheet(page.clone(), window, cx))
                .into_any_element(),
            );
            if factors.pin {
                pin_rows.push(
                    row("security-pin-off", "Turn off PIN")
                        .tile(Icon::Unlock)
                        .danger()
                        .disabled(self.busy)
                        .on_click(cx.listener(|_, _, window, cx| {
                            let this = cx.weak_entity();
                            overlay::confirm(
                                "Turn off your PIN?",
                                "Anyone who gets your recovery key or a linked device could then link a new device without it.",
                                "Turn off",
                                window,
                                cx,
                                move |_, cx| {
                                    let _gone = this.update(cx, |this, cx| this.clear_pin(cx));
                                },
                            );
                        }))
                        .into_any_element(),
                );
            }
        }
        let pin_warning = if factors.pin_unusable {
            Some("Your PIN was entered wrong too many times. Set it again to use it.".to_owned())
        } else if factors.pin_locked_secs > 0 {
            Some(format!(
                "Your PIN is locked for {} more minutes after wrong tries.",
                factors.pin_locked_secs.div_ceil(60)
            ))
        } else {
            None
        };

        // The passkeys.
        let mut passkey_rows: Vec<AnyElement> = Vec::new();
        if main {
            for (i, id) in self.passkeys.iter().enumerate() {
                let (name, id) = (
                    format!(
                        "Passkey {}",
                        id.chars().take(8).collect::<String>().to_uppercase()
                    ),
                    id.clone(),
                );
                passkey_rows.push(
                    row(("security-passkey", i), name.clone())
                        .tile(Icon::ShieldCheck)
                        .trailing(
                            icon_btn(
                                ("security-passkey-remove", i),
                                Icon::Trash,
                                format!("Remove {name}"),
                            )
                            .disabled(self.busy)
                            .on_click(cx.listener(
                                move |_, _, window, cx| {
                                    let (this, id) = (cx.weak_entity(), id.clone());
                                    overlay::confirm(
                                        "Remove this passkey?",
                                        "You can't sign in with it any more.",
                                        "Remove passkey",
                                        window,
                                        cx,
                                        move |_, cx| {
                                            let _gone = this
                                                .update(cx, |this, cx| this.remove_passkey(id, cx));
                                        },
                                    );
                                },
                            )),
                        )
                        .into_any_element(),
                );
            }
            if passkeys::available() {
                passkey_rows.push(
                    row(
                        "security-passkey-add",
                        if self.busy {
                            "Waiting for your device…"
                        } else {
                            "Add a passkey"
                        },
                    )
                    .tile(Icon::Plus)
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, _, cx| this.add_passkey(cx)))
                    .into_any_element(),
                );
            }
        }
        if passkey_rows.is_empty() || !main {
            passkey_rows.insert(
                0,
                fact(
                    "security-passkeys",
                    "Passkeys",
                    match factors.passkeys {
                        0 => "None".to_owned(),
                        n => n.to_string(),
                    },
                    l,
                ),
            );
        }

        let recovery = group(
            [row("security-recovery", "Show recovery key")
                .tile(Icon::Key)
                .chevron()
                .on_click(|_, window, cx| {
                    crate::lock::confirm(
                        "Show your recovery key",
                        window,
                        cx,
                        |yes, window, cx| {
                            if yes {
                                recovery_sheet(window, cx);
                            }
                        },
                    );
                })
                .into_any_element()],
            INSET_TILE,
            l,
        );

        div()
            .flex()
            .flex_col()
            .child(
                div().px_4().pt_4().child(small(
                    "Linking a new device or recovering your account needs your PIN or a passkey, so a stolen code isn't enough.",
                    l,
                )),
            )
            .child(section_title("Two-step PIN", l))
            .children(pin_warning.map(|warning| {
                div().mx_4().mb_3().flex().flex_col().child(banner(Tone::Warning, Icon::Alert, warning, l))
            }))
            .child(group(pin_rows, INSET_TILE, l))
            .child(footnote(
                format!(
                    "Asked when you link a device or register again on a new phone. Songbird's server keeps only a salted hash of it, never the PIN itself.{}",
                    if main { "" } else { elsewhere }
                ),
                l,
            ))
            .child(section_title("Passkeys", l))
            .child(group(passkey_rows, INSET_TILE, l))
            .child(footnote(
                format!(
                    "Sign in on a new device with your face, fingerprint or screen lock instead of your PIN.{}",
                    if main { "" } else { " Add or remove them on your main phone." }
                ),
                l,
            ))
            .child(section_title("Recovery key", l))
            .child(recovery)
            .child(footnote(
                "This device's backups are locked with it. Anyone who has it can restore your chats and, without a PIN, take over your account. Keep it somewhere safe, like a password manager.",
                l,
            ))
    }
}

// --- The PIN sheet ---

struct PinSheet {
    page: WeakEntity<Security>,
    first: Entity<InputState>,
    again: Entity<InputState>,
    busy: bool,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

fn pin_sheet(page: WeakEntity<Security>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let digits = |s: &str, _: &mut App| s.len() <= 12 && s.bytes().all(|b| b.is_ascii_digit());
        let first = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("6 to 12 digits")
                .validate(digits)
        });
        let again = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("The same PIN again")
                .validate(digits)
        });
        let heard = |this: &mut PinSheet,
                     _: &Entity<InputState>,
                     event: &InputEvent,
                     window: &mut Window,
                     cx: &mut Context<PinSheet>| match event {
            InputEvent::Change => {
                this.problem = None;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.save(window, cx),
            _ => {}
        };
        let subscriptions = vec![
            cx.subscribe_in(&first, window, heard),
            cx.subscribe_in(&again, window, heard),
        ];
        first.update(cx, |input, cx| input.focus(window, cx));
        PinSheet {
            page,
            first,
            again,
            busy: false,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    overlay::sheet("Two-step PIN", view.into(), window, cx);
}

impl PinSheet {
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let pin = self.first.read(cx).value().to_string();
        if !(6..=12).contains(&pin.len()) {
            self.problem = Some("A PIN is 6 to 12 digits.".into());
        } else if pin != self.again.read(cx).value().as_ref() {
            self.problem = Some("The PINs don't match.".into());
        }
        if self.problem.is_some() {
            cx.notify();
            return;
        }
        self.busy = true;
        cx.notify();
        let handle = window.window_handle();
        run(
            cx,
            |core| async move { core.set_pin(pin).await },
            move |this, set: Result<(), CoreError>, cx| {
                this.busy = false;
                match set {
                    Ok(()) => {
                        close_sheet(handle, cx);
                        toast::show("Two-step PIN is on", cx);
                        let _gone = this.page.update(cx, |page, cx| page.load(cx));
                    }
                    Err(e) => this.problem = Some(e.to_string().into()),
                }
                cx.notify();
            },
        );
    }
}

/// Closes the sheet of the window `handle` names.
fn close_sheet(handle: AnyWindowHandle, cx: &mut App) {
    let _closed = handle.update(cx, |_, window, cx| overlay::close_sheet(window, cx));
}

impl Render for PinSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(small(
                "You'll be asked for it when you link a device or move to a new phone. Pick one you'll remember. If you forget it, you can set a new one here.",
                l,
            ))
            .child(labelled_field(&self.first, "New PIN", Some("6 to 12 digits".into()), None, l))
            .child(labelled_field(&self.again, "The PIN again", None, self.problem.clone(), l))
            .child(
                div().flex().justify_end().child(
                    button("pin-save", if self.busy { "Saving…" } else { "Set PIN" })
                        .primary()
                        .disabled(self.busy || self.first.read(cx).value().is_empty())
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                ),
            )
    }
}

// --- The recovery key sheet ---

struct RecoverySheet {
    key: Result<String, SharedString>,
}

fn recovery_sheet(window: &mut Window, cx: &mut App) {
    let key = core(cx)
        .recovery_key()
        .map_err(|e| SharedString::from(e.to_string()));
    let view = cx.new(|_| RecoverySheet { key });
    overlay::sheet("Recovery key", view.into(), window, cx);
}

impl Render for RecoverySheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let content = div().p_4().flex().flex_col().gap_4();
        match &self.key {
            Ok(key) => {
                let to_copy = key.clone();
                content
                    .child(banner(
                        Tone::Warning,
                        Icon::Alert,
                        "Anyone who has this key can restore your backups. Never share it, and never type it into a website.",
                        l,
                    ))
                    .child(
                        crate::design::card(l).child(
                            said(key.clone(), dt::font::TITLE, 26., l.p.foreground)
                                .font_family("Menlo")
                                .text_center(),
                        ),
                    )
                    .child(
                        div().flex().justify_end().child(
                            button("recovery-copy", "Copy key")
                                .outline()
                                .icon(Icon::Copy)
                                .on_click(move |_, _, cx| crate::backups::copy_key(&to_copy, cx)),
                        ),
                    )
            }
            Err(why) => content.child(banner(Tone::Danger, Icon::Alert, why.clone(), l)),
        }
    }
}

// --- Deleting the account ---

struct DeleteSheet {
    /// What must be typed: the username, or DELETE without one.
    expected: String,
    typed: Entity<InputState>,
    busy: bool,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

fn delete_sheet(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let expected = model(cx)
            .read(cx)
            .profile
            .username
            .clone()
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| "DELETE".to_owned());
        let typed = cx.new(|cx| InputState::new(window, cx).placeholder(expected.clone()));
        let subscriptions = vec![cx.subscribe(
            &typed,
            |this: &mut DeleteSheet, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.problem = None;
                    cx.notify();
                }
            },
        )];
        typed.update(cx, |input, cx| input.focus(window, cx));
        DeleteSheet {
            expected,
            typed,
            busy: false,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    overlay::sheet("Delete my account", view.into(), window, cx);
}

impl DeleteSheet {
    fn matches(&self, cx: &App) -> bool {
        self.typed.read(cx).value().trim().trim_start_matches('@') == self.expected
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.matches(cx) {
            return;
        }
        self.busy = true;
        cx.notify();
        let handle = window.window_handle();
        run(
            cx,
            |core| async move { core.delete_account().await },
            move |this, deleted: Result<(), CoreError>, cx| {
                this.busy = false;
                match deleted {
                    Ok(()) => {
                        close_sheet(handle, cx);
                        nav::pop_to_root(cx);
                        nav::set_tab(nav::Tab::Chats, cx);
                        toast::show("Your account was deleted", cx);
                    }
                    Err(e) => this.problem = Some(e.to_string().into()),
                }
                cx.notify();
            },
        );
    }
}

impl Render for DeleteSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let label = if self.expected == "DELETE" {
            "Type DELETE to confirm"
        } else {
            "Type your username to confirm"
        };
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(banner(
                Tone::Danger,
                Icon::Alert,
                "This deletes your account, your username, your backups and your messages on every linked device. It can't be undone.",
                l,
            ))
            .child(small(
                "Your contacts keep the messages you sent them. You'll leave all your groups.",
                l,
            ))
            .child(labelled_field(&self.typed, label, None, self.problem.clone(), l))
            .child(
                div().flex().justify_end().child(
                    button("delete-account", if self.busy { "Deleting…" } else { "Delete my account" })
                        .danger()
                        .disabled(self.busy || !self.matches(cx))
                        .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
                ),
            )
    }
}
