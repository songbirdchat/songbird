//! Linked devices (DEV-1 to DEV-3): every device of the account, this one first; a device's
//! sheet to name it or log it out; and linking a new one.
//!
//! The core lets only the main phone link and remove devices. A linked desktop (D-0208) shows
//! the list, names devices and logs itself out; a desktop that is the main device links a new
//! one by the code that device shows (a desktop has no camera scanner: the code is pasted).

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyView, AnyWindowHandle, App, Context, Entity, SharedString, Subscription,
    WeakEntity, Window, div, prelude::*,
};
use songbird_session::{
    CoreError, CoreEvent, DeviceInfo, MAX_DEVICE_NAME_CHARS, ScannedCode, parse_code,
};

use super::parts::{fact, failed, loading, short_id};
use crate::core::model::{AppModel, core, model, run};
use crate::design::overlay;
use crate::design::{
    INSET_TILE, Icon, Tone, banner, button, footnote, group, hero_icon, icon_btn, labelled_field,
    look, muted, row, small, toast,
};
use crate::shell::page::page;

/// The Linked devices page.
struct Devices {
    model: Entity<AppModel>,
    main: bool,
    /// The devices: not asked yet, the list, or why there is none.
    devices: Option<Result<Vec<DeviceInfo>, SharedString>>,
    _subscriptions: Vec<Subscription>,
}

/// The Linked devices page, new.
pub fn build(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let model = model(cx);
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            // A device joined or left: the list is read again.
            cx.subscribe(&model, |this: &mut Devices, _, event: &CoreEvent, cx| {
                if matches!(event, CoreEvent::Published | CoreEvent::Security(_)) {
                    this.load(false, cx);
                }
            }),
        ];
        let mut page = Devices {
            model,
            main: core(cx).is_main_device(),
            devices: None,
            _subscriptions: subscriptions,
        };
        page.load(true, cx);
        page
    })
    .into()
}

impl Devices {
    /// Reads the devices; `clear` shows the page as loading meanwhile.
    fn load(&mut self, clear: bool, cx: &mut Context<Self>) {
        if clear {
            self.devices = None;
            cx.notify();
        }
        run(
            cx,
            |core| async move { core.devices().await },
            |this, devices: Result<Vec<DeviceInfo>, CoreError>, cx| {
                this.devices = Some(devices.map_err(|e| e.to_string().into()));
                cx.notify();
            },
        );
    }
}

/// What a device's row says under its name.
fn kind(device: &DeviceInfo) -> &'static str {
    match (device.this_device, device.primary, device.pending) {
        (true, true, _) => "Main device · This computer",
        (true, false, _) => "This computer · Active now",
        (false, true, _) => "Main phone",
        (false, false, true) => "Finishing linking…",
        (false, false, false) => "Linked device",
    }
}

impl Render for Devices {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (reduced, limit) = {
            let m = self.model.read(cx);
            (!m.settings.animations, m.plan.linked_devices)
        };
        let actions = vec![
            icon_btn("devices-refresh", Icon::Refresh, "Refresh")
                .on_click(cx.listener(|this, _, _, cx| this.load(true, cx)))
                .into_any_element(),
        ];
        let intro = div()
            .pt_6()
            .px_6()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .child(hero_icon(Icon::Laptop, l))
            .child(
                muted(
                    "Use Songbird on your computers and tablets, even when your phone is off.",
                    l,
                )
                .text_center(),
            );
        let mut body = div().flex().flex_col().child(intro).child(div().h_5());
        match self.devices.clone() {
            None => body = body.child(loading(l, reduced)),
            Some(Err(why)) => {
                body = body.child(failed(
                    "devices-retry",
                    "Couldn't load your devices",
                    why,
                    l,
                    cx.listener(|this, _, _, cx| this.load(true, cx)),
                ));
            }
            Some(Ok(devices)) => {
                let linked = devices.iter().filter(|d| !d.primary).count();
                let page = cx.weak_entity();
                let main = self.main;
                let rows: Vec<AnyElement> = devices
                    .iter()
                    .enumerate()
                    .map(|(i, device)| {
                        let (kind, page, device) = (kind(device), page.clone(), device.clone());
                        row(("device", i), device.name.clone())
                            .tile(if device.primary {
                                Icon::Smartphone
                            } else {
                                Icon::Laptop
                            })
                            .subtitle(if device.name == kind { "" } else { kind })
                            .chevron()
                            .on_click(move |_, window, cx| {
                                device_sheet(device.clone(), main, page.clone(), window, cx);
                            })
                            .into_any_element()
                    })
                    .collect();
                body = body.child(group(rows, INSET_TILE, l)).child(footnote(
                    "Messages stay end-to-end encrypted on every device. Songbird's servers don't keep when each was last used.",
                    l,
                ));
                if limit > 0 {
                    body = body.child(footnote(
                        format!("{linked} of the {limit} linked devices your plan allows."),
                        l,
                    ));
                }
                if main {
                    let full = limit > 0 && u32::try_from(linked).is_ok_and(|n| n >= limit);
                    body = body.child(div().h_5());
                    if full {
                        body = body.child(div().mx_4().flex().flex_col().child(banner(
                            Tone::Info,
                            Icon::Info,
                            "You've linked as many devices as your plan allows. Log one out to link another.",
                            l,
                        )));
                    } else {
                        let page = cx.weak_entity();
                        body = body.child(group(
                            [row("devices-link", "Link a new device")
                                .tile(Icon::Plus)
                                .chevron()
                                .on_click(move |_, window, cx| link_sheet(page.clone(), window, cx))
                                .into_any_element()],
                            INSET_TILE,
                            l,
                        ));
                    }
                } else {
                    body = body.child(div().mx_4().mt_5().flex().flex_col().child(banner(
                        Tone::Info,
                        Icon::Smartphone,
                        "Link new devices from your main phone: You, then Linked devices. Only the main phone can link a device or log another one out.",
                        l,
                    )));
                }
            }
        }
        page(
            "Linked devices",
            "Linked devices",
            actions,
            body,
            window,
            cx,
        )
    }
}

/// Closes the sheet of the window `handle` names.
fn close_sheet(handle: AnyWindowHandle, cx: &mut App) {
    let _closed = handle.update(cx, |_, window, cx| overlay::close_sheet(window, cx));
}

// --- A device's sheet ---

struct DeviceSheet {
    device: DeviceInfo,
    main: bool,
    page: WeakEntity<Devices>,
    name: Entity<InputState>,
    busy: bool,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

fn device_sheet(
    device: DeviceInfo,
    main: bool,
    page: WeakEntity<Devices>,
    window: &mut Window,
    cx: &mut App,
) {
    let title = device.name.clone();
    let view = cx.new(|cx| {
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("e.g. Work laptop")
                .default_value(device.name.clone())
                .validate(|s, _| s.chars().count() <= MAX_DEVICE_NAME_CHARS)
        });
        let subscriptions = vec![cx.subscribe_in(
            &name,
            window,
            |this: &mut DeviceSheet, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.rename(window, cx),
                _ => {}
            },
        )];
        DeviceSheet {
            device,
            main,
            page,
            name,
            busy: false,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    overlay::sheet(title, view.into(), window, cx);
}

impl DeviceSheet {
    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.typed(cx);
        if self.busy || name.is_empty() || name == self.device.name {
            return;
        }
        self.busy = true;
        cx.notify();
        let (device, handle) = (self.device.id, window.window_handle());
        run(
            cx,
            move |core| async move { core.rename_device(device, name).await },
            move |this, renamed: Result<(), CoreError>, cx| {
                this.busy = false;
                match renamed {
                    Ok(()) => {
                        close_sheet(handle, cx);
                        toast::show("Device renamed", cx);
                        let _gone = this.page.update(cx, |page, cx| page.load(false, cx));
                    }
                    Err(e) => this.problem = Some(e.to_string().into()),
                }
                cx.notify();
            },
        );
    }

    /// Logs the device out (the main device only): it stops getting messages.
    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let (device, name, handle) = (
            self.device.id,
            self.device.name.clone(),
            window.window_handle(),
        );
        run(
            cx,
            move |core| async move { core.remove_device(device).await },
            move |this, removed: Result<(), CoreError>, cx| {
                this.busy = false;
                match removed {
                    Ok(()) => {
                        close_sheet(handle, cx);
                        toast::show(format!("{name} was logged out"), cx);
                        let _gone = this.page.update(cx, |page, cx| page.load(false, cx));
                    }
                    Err(e) => this.problem = Some(e.to_string().into()),
                }
                cx.notify();
            },
        );
    }
}

impl Render for DeviceSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let typed = self.typed(cx);
        let device = &self.device;
        let mut content = div()
            .p_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(labelled_field(
                &self.name,
                "Name",
                Some("Only you see this name, on this device.".into()),
                self.problem.clone(),
                l,
            ))
            .child(
                div().flex().child(
                    button(
                        "device-rename",
                        if self.busy { "Saving…" } else { "Save name" },
                    )
                    .primary()
                    .small()
                    .disabled(self.busy || typed.is_empty() || typed == device.name)
                    .on_click(cx.listener(|this, _, window, cx| this.rename(window, cx))),
                ),
            )
            .child(
                group(
                    [
                        fact("device-kind", "Device", kind(device), l),
                        fact("device-id", "Device ID", short_id(&device.id), l),
                    ],
                    crate::design::INSET_PLAIN,
                    l,
                )
                .mx_0(),
            );
        if device.this_device && !device.primary {
            content = content.child(
                div().flex().child(
                    button("device-log-out-here", "Log out of this device")
                        .danger()
                        .icon(Icon::LogOut)
                        .on_click(|_, window, cx| {
                            overlay::close_sheet(window, cx);
                            super::account::ask_log_out(window, cx);
                        }),
                ),
            );
        } else if self.main && !device.this_device {
            let name = device.name.clone();
            content = content.child(
                div().flex().child(
                    button("device-log-out", "Log out device")
                        .danger()
                        .icon(Icon::LogOut)
                        .disabled(self.busy)
                        .on_click(cx.listener(move |_, _, window, cx| {
                            let this = cx.weak_entity();
                            overlay::confirm(
                                &format!("Log out {name}?"),
                                "It stops getting messages, and its chats are deleted from it.",
                                "Log out device",
                                window,
                                cx,
                                move |window, cx| {
                                    let _gone = this.update(cx, |this, cx| this.remove(window, cx));
                                },
                            );
                        })),
                ),
            );
        } else if device.primary && !device.this_device {
            content = content.child(small(
                "Your main phone holds the account. It links your other devices and logs them out.",
                l,
            ));
        } else if !self.main {
            content = content.child(small(
                "Log this device out from your main phone, or from the device itself.",
                l,
            ));
        }
        content
    }
}

// --- Linking a new device (the main device only) ---

struct LinkSheet {
    page: WeakEntity<Devices>,
    code: Entity<InputState>,
    busy: bool,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

fn link_sheet(page: WeakEntity<Devices>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let code = cx.new(|cx| InputState::new(window, cx).placeholder("SONGBIRD:LINK:…"));
        let subscriptions =
            vec![
                cx.subscribe(&code, |this: &mut LinkSheet, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.problem = None;
                        cx.notify();
                    }
                }),
            ];
        code.update(cx, |input, cx| input.focus(window, cx));
        LinkSheet {
            page,
            code,
            busy: false,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    overlay::sheet("Link a new device", view.into(), window, cx);
}

impl LinkSheet {
    /// Checks the code is a link code, asks, then links the device that shows it.
    fn link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let code = self.code.read(cx).value().trim().to_owned();
        if self.busy || code.is_empty() {
            return;
        }
        if !matches!(parse_code(&code), Some(ScannedCode::Link { .. })) {
            self.problem = Some(
                "That isn't a Songbird link code. Open Songbird on the new device and choose Link to another device."
                    .into(),
            );
            cx.notify();
            return;
        }
        let this = cx.weak_entity();
        overlay::confirm(
            "Link a new device?",
            "It will be able to read and send all your messages. Only continue if you're setting up your own device right now, and nobody asked you to paste this code.",
            "Link device",
            window,
            cx,
            move |window, cx| {
                let handle = window.window_handle();
                let _gone = this.update(cx, |this: &mut LinkSheet, cx| {
                    this.busy = true;
                    cx.notify();
                    run(
                        cx,
                        |core| async move { core.link_device(code).await },
                        move |this: &mut LinkSheet, linked: Result<(), CoreError>, cx| {
                            this.busy = false;
                            match linked {
                                Ok(()) => {
                                    close_sheet(handle, cx);
                                    toast::show("Your new device is linked", cx);
                                    let _gone =
                                        this.page.update(cx, |page, cx| page.load(false, cx));
                                }
                                Err(e) => this.problem = Some(e.to_string().into()),
                            }
                            cx.notify();
                        },
                    );
                });
            },
        );
    }
}

impl Render for LinkSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(small(
                "On the new device, open Songbird and choose Link to another device. Under its QR code it shows the same code as text: type or paste it here. If you set a two-step PIN, the new device asks for it.",
                l,
            ))
            .child(labelled_field(&self.code, "The new device's code", None, self.problem.clone(), l))
            .child(
                div().flex().justify_end().child(
                    button("link-device", if self.busy { "Waiting for the new device…" } else { "Link device" })
                        .primary()
                        .disabled(self.busy || self.code.read(cx).value().trim().is_empty())
                        .on_click(cx.listener(|this, _, window, cx| this.link(window, cx))),
                ),
            )
    }
}
