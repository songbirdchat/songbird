//! Help and feedback (PL-9): the articles that ship in the app, searched on this computer
//! (so nobody learns what someone needed), this device's requests to support, Contact us,
//! the status page, the account's standing, and the version and licences.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Global, Subscription, Window, div,
    prelude::*,
};
use songbird_session::{CoreError, Standing, Ticket, TicketKind, search_help};

use crate::core::model::{AppModel, model, send};
use crate::design::time::full;
use crate::design::{
    INSET_PLAIN, INSET_TILE, Icon, button, empty_state, group, look, row, search_field,
    section_title,
};
use crate::shell::nav::{self, Tab};
use crate::shell::page::page;
use crate::you::Setting;

/// The page's title is the You row's.
pub const KEY: &str = "Help and feedback";

/// This device's requests to support, newest first. The core keeps them on this device (a
/// request is anonymous unless the person attached their account), so reading them asks no
/// server.
#[derive(Default)]
pub struct Requests {
    pub tickets: Vec<Ticket>,
}

struct Shared(Entity<Requests>);

impl Global for Shared {}

/// The requests, for a page to observe.
pub fn requests(cx: &mut App) -> Entity<Requests> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let requests = cx.new(|_| Requests::default());
    cx.set_global(Shared(requests.clone()));
    requests
}

/// Reads the requests again: after one was sent or closed, and when Help opens.
pub fn reload(cx: &mut App) {
    let requests = requests(cx);
    send(
        cx,
        |core| async move { core.tickets().await },
        move |found: Result<Vec<Ticket>, CoreError>, cx| {
            // A failure leaves the list as it was.
            if let Ok(mut found) = found {
                found.sort_by_key(|a| std::cmp::Reverse(a.opened_ms));
                requests.update(cx, |requests, cx| {
                    requests.tickets = found;
                    cx.notify();
                });
            }
        },
    );
}

/// What a request is called.
pub const fn kind_title(kind: TicketKind) -> &'static str {
    match kind {
        TicketKind::Help => "Help request",
        TicketKind::Appeal => "Appeal",
        TicketKind::Billing => "Billing question",
    }
}

const fn kind_icon(kind: TicketKind) -> Icon {
    match kind {
        TicketKind::Help => Icon::HelpCircle,
        TicketKind::Appeal => Icon::Flag,
        TicketKind::Billing => Icon::Feather,
    }
}

struct HelpPage {
    model: Entity<AppModel>,
    requests: Entity<Requests>,
    search: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

/// Opens Help and feedback beside the You list.
pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = model(cx);
        let requests = requests(cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search help"));
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&requests, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &search,
                window,
                |_: &mut HelpPage, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                },
            ),
        ];
        HelpPage {
            model,
            requests,
            search,
            _subscriptions: subscriptions,
        }
    });
    reload(cx);
    nav::set_tab(Tab::You, cx);
    nav::show(KEY, view, cx);
}

impl Render for HelpPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let query = self.search.read(cx).value().to_string();
        let searching = !query.trim().is_empty();
        let found = search_help(&query);
        let standing = self.model.read(cx).plan.standing;
        let tickets = self.requests.read(cx).tickets.clone();

        let mut body =
            div()
                .flex()
                .flex_col()
                .child(div().px_4().pt_3().flex().child(search_field(
                    &self.search,
                    "Search help",
                    l,
                )))
                .child(section_title(
                    if searching {
                        "Results"
                    } else {
                        "Popular articles"
                    },
                    l,
                ));
        if found.is_empty() {
            body = body.child(empty_state(
                Icon::Search,
                "No articles found",
                "Try other words, or contact us and a person will help.",
                Some(
                    button("help-none-contact", "Contact us…")
                        .on_click(|_, window, cx| super::contact::open(window, cx))
                        .into_any_element(),
                ),
                l,
            ));
        } else {
            body = body.child(group(
                found
                    .into_iter()
                    .enumerate()
                    .map(|(i, article)| {
                        let id = article.id;
                        row(("help-article", i), article.title)
                            .subtitle(article.summary)
                            .chevron()
                            .on_click(move |_, window, cx| super::article::open(id, window, cx))
                            .into_any_element()
                    })
                    .collect::<Vec<AnyElement>>(),
                INSET_PLAIN,
                l,
            ));
        }

        if !tickets.is_empty() {
            body = body.child(section_title("Your requests", l)).child(group(
                tickets
                    .into_iter()
                    .enumerate()
                    .map(|(i, ticket)| {
                        row(("help-request", i), kind_title(ticket.kind))
                            .tile(kind_icon(ticket.kind))
                            .subtitle(format!("Sent {}", full(ticket.opened_ms)))
                            .chevron()
                            .on_click(move |_, window, cx| {
                                super::ticket::open(ticket.clone(), window, cx);
                            })
                            .into_any_element()
                    })
                    .collect::<Vec<AnyElement>>(),
                INSET_TILE,
                l,
            ));
        }

        body = body
            .child(section_title("Get in touch", l))
            .child(group(
                [
                    row("help-contact", "Contact us…")
                        .tile(Icon::Send)
                        .subtitle("A person reads every message.")
                        .chevron()
                        .on_click(|_, window, cx| super::contact::open(window, cx))
                        .into_any_element(),
                    row("help-status", "Service status")
                        .tile(Icon::Globe)
                        .subtitle("status.songbird.chat")
                        .chevron()
                        .on_click(|_, _, cx| cx.open_url("https://status.songbird.chat"))
                        .into_any_element(),
                ],
                INSET_TILE,
                l,
            ))
            .child(section_title("About", l))
            .child(group(
                [
                    row("help-standing", "Account status")
                        .tile(Icon::ShieldCheck)
                        .subtitle(match standing {
                            Standing::Good => "In good standing",
                            Standing::Limited => "Account limited",
                            Standing::Suspended => "Account suspended",
                        })
                        .chevron()
                        .on_click(|_, window, cx| crate::plans::standing(window, cx))
                        .into_any_element(),
                    row("help-about", "App version and licences")
                        .tile(Icon::Info)
                        .chevron()
                        .on_click(|_, window, cx| crate::you::open(Setting::About, window, cx))
                        .into_any_element(),
                ],
                INSET_TILE,
                l,
            ));
        page(KEY, KEY, Vec::new(), body, window, cx)
    }
}
