//! Server connection (SV-1 to SV-3): how the connection is, every address this device
//! connects to, the account and device as the server knows them, Reconnect, and forgetting the
//! account on this device.
//!
//! The addresses only show (D-0235): an account lives on the server it was made on, and a
//! desktop never makes one (D-0208), so there is nothing to choose here.

use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, SharedString, Subscription, Window, div, prelude::*,
};
use songbird_session::Link;

use super::Setting;
use super::parts::{fact, short_id};
use crate::core::config::endpoint;
use crate::core::model::{AppModel, core, follow, model};
use crate::design::overlay;
use crate::design::{
    INSET_PLAIN, INSET_TILE, Icon, Tone, banner, button, footnote, group, look, row, section_title,
    toast,
};
use crate::shell::page::page;

/// The Server connection page.
struct Server {
    model: Entity<AppModel>,
    main: bool,
    /// The last problem syncing the settings, in words.
    sync_problem: Option<String>,
    _subscriptions: Vec<Subscription>,
}

/// The Server connection page, new.
pub fn build(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let model = model(cx);
        let subscriptions = vec![cx.observe(&model, |_, _, cx| cx.notify())];
        let core = core(cx);
        follow(
            cx,
            core.sync_problem().changes(),
            |this: &mut Server, problem, _| {
                this.sync_problem = problem;
            },
        );
        Server {
            model,
            main: core.is_main_device(),
            sync_problem: core.sync_problem().get(),
            _subscriptions: subscriptions,
        }
    })
    .into()
}

/// The banner that says how the connection is.
fn state(link: Link) -> (Tone, Icon, SharedString) {
    match link {
        Link::Off => (Tone::Warning, Icon::WifiOff, "Not connected".into()),
        Link::Connecting => (Tone::Info, Icon::Refresh, "Connecting…".into()),
        Link::Connected => (
            Tone::Secure,
            Icon::ShieldCheck,
            "Connected. Signed in with this device's key.".into(),
        ),
        Link::Retrying => (Tone::Warning, Icon::WifiOff, "Connection lost. Trying again…".into()),
        Link::Refused(code) => (
            Tone::Danger,
            Icon::Alert,
            format!(
                "The server refused this device (code {code}). It was logged out or blocked by the server. Contact us if you don't know why."
            )
            .into(),
        ),
    }
}

fn reconnect(cx: &mut App) {
    match core(cx).reconnect() {
        Ok(()) => toast::show("Reconnecting…", cx),
        Err(e) => toast::show(format!("Couldn't reconnect: {e}"), cx),
    }
}

impl Render for Server {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (link, account, username) = {
            let m = self.model.read(cx);
            (m.link, m.account, m.profile.username.clone())
        };
        let (tone, glyph, words) = state(link);
        let e = endpoint();
        let which = if e.dev_ca.is_some() {
            "Development server"
        } else if e.api_name.ends_with("songbird.chat") {
            "Songbird's server"
        } else {
            "Your own server"
        };

        let status = div()
            .px_4()
            .pt_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(banner(tone, glyph, words, l))
            .children(self.sync_problem.clone().map(|problem| {
                banner(
                    Tone::Warning,
                    Icon::Alert,
                    format!("Your settings couldn't sync just now. {problem}"),
                    l,
                )
            }))
            .child(
                div().flex().child(
                    button("server-reconnect", "Reconnect")
                        .outline()
                        .small()
                        .icon(Icon::Refresh)
                        .disabled(matches!(link, Link::Connecting))
                        .on_click(|_, _, cx| reconnect(cx)),
                ),
            );

        let addresses: Vec<AnyElement> = vec![
            fact("server-which", "Server", which, l),
            fact("server-api", "Server address", e.api.clone(), l),
            fact("server-api-name", "Server name", e.api_name.clone(), l),
            fact(
                "server-ws",
                "Message delivery address",
                e.ws_addr.clone(),
                l,
            ),
            fact(
                "server-ws-name",
                "Message delivery name",
                e.ws_name.clone(),
                l,
            ),
            fact("server-billing", "Payments address", e.billing.clone(), l),
            fact(
                "server-relay",
                "Link preview relay",
                e.content_relay
                    .clone()
                    .unwrap_or_else(|| "None: no link previews".to_owned()),
                l,
            ),
            fact(
                "server-proxy",
                "Proxy",
                e.proxy
                    .clone()
                    .unwrap_or_else(|| "None: connects directly".to_owned()),
                l,
            ),
        ];

        let mut device: Vec<AnyElement> = Vec::new();
        if let Some(account) = account {
            device.push(fact(
                "server-account",
                "Account ID",
                short_id(&account.id),
                l,
            ));
            device.push(fact(
                "server-device",
                "Device ID",
                short_id(&account.device),
                l,
            ));
        }
        device.push(
            row("server-username", "Username")
                .value(username.map_or_else(|| "Not set".to_owned(), |u| format!("@{u}")))
                .on_click(|_, window, cx| super::list::open(Setting::Profile, window, cx))
                .into_any_element(),
        );

        let more = group(
            [
                row("server-devices", "Linked devices")
                    .tile(Icon::Laptop)
                    .chevron()
                    .on_click(|_, window, cx| super::list::open(Setting::LinkedDevices, window, cx))
                    .into_any_element(),
                row("server-can-see", "What Songbird can see")
                    .tile(Icon::ShieldCheck)
                    .chevron()
                    .on_click(|_, window, cx| {
                        super::list::open(Setting::WhatSongbirdSees, window, cx)
                    })
                    .into_any_element(),
            ],
            INSET_TILE,
            l,
        );

        let mut body = div()
            .flex()
            .flex_col()
            .child(status)
            .child(section_title("Every address this device connects to", l))
            .child(group(addresses, INSET_PLAIN, l))
            .child(footnote(
                "An account lives on the server it was made on, so these don't change here. Your messages, calls, groups and profile go through the server end-to-end encrypted: it carries them but can't read them.",
                l,
            ))
            .child(section_title("This device", l))
            .child(group(device, INSET_PLAIN, l))
            .child(footnote(
                "Your account and devices are random numbers, not your phone number or email. This device signs in with a key that never leaves it.",
                l,
            ))
            .child(div().h_5())
            .child(more);
        if !self.main {
            body = body.child(div().h_5()).child(group(
                [row("server-forget", "Forget on this device")
                    .tile(Icon::LogOut)
                    .danger()
                    .on_click(|_, window, cx| {
                        overlay::confirm(
                            "Forget this account here?",
                            "The account stays on the server and on your main phone. This device loses its keys and its chats, and can't sign in again until you link it again.",
                            "Forget account",
                            window,
                            cx,
                            |_, cx| super::account::log_out_here(cx),
                        );
                    })
                    .into_any_element()],
                INSET_TILE,
                l,
            ));
        }
        page(
            "Server connection",
            "Server connection",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}
