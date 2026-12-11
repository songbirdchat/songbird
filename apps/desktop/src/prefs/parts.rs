//! What the settings pages share: changing a setting through the core, a page that is only
//! its settings, and the rows every page is made of.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyView, App, Context, Div, ElementId, Entity, SharedString, Subscription, Window,
    div, prelude::*,
};
use songbird_session::{ChatKind, Settings};

use crate::core::model::{model, send};
use crate::design::{
    INSET_AVATAR, Icon, Look, avatar, empty_state, group, look, overlay, row, search_field, toast,
};
use crate::shell::nav;
use crate::shell::page::page;

/// Changes the settings: the core's settings as they are now, with `edit` applied, go back
/// to the core, which checks them, applies the server's ones first, and syncs the rest. What
/// the page shows is the core's value, so a refused change shows as nothing having changed,
/// with the core's words in a toast.
pub(super) fn change(cx: &mut App, edit: impl FnOnce(&mut Settings) + Send + 'static) {
    send(
        cx,
        move |core| async move {
            let mut next = core.settings().get();
            edit(&mut next);
            core.set_settings(next).await
        },
        |answer, cx| {
            if let Err(e) = answer {
                log::warn!("settings: {e}");
                toast::show(e.to_string(), cx);
            }
        },
    );
}

/// The settings as the core has them now.
pub(super) fn settings(cx: &App) -> Settings {
    model(cx).read(cx).settings.clone()
}

/// What a page that keeps nothing of its own draws: its body, from the model.
type Body = Box<dyn Fn(Look, &mut Window, &mut App) -> Div>;

/// A page that is only what the model holds: drawn again whenever the model changes.
struct Simple {
    key: &'static str,
    title: &'static str,
    body: Body,
    _model: Subscription,
}

impl Render for Simple {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        let l = look(window, cx);
        let body = (self.body)(l, window, cx);
        page(self.key, self.title, Vec::new(), body, window, cx)
    }
}

/// A page named `key`, titled `title`, whose `body` reads the model.
pub(super) fn simple(
    key: &'static str,
    title: &'static str,
    body: impl Fn(Look, &mut Window, &mut App) -> Div + 'static,
    cx: &mut App,
) -> AnyView {
    cx.new(|cx| Simple {
        key,
        title,
        body: Box::new(body),
        _model: cx.observe(&model(cx), |_, _, cx| cx.notify()),
    })
    .into()
}

/// A page's body: its groups one under the other.
pub(super) fn column() -> Div {
    div().flex().flex_col().pb_2()
}

/// A switch for one setting: the row's press turns it.
pub(super) fn switch_row(
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    glyph: Option<Icon>,
    on: bool,
    set: fn(&mut Settings, bool),
) -> AnyElement {
    let mut r = row(id, title).subtitle(subtitle).switch(on);
    if let Some(glyph) = glyph {
        r = r.tile(glyph);
    }
    r.on_click(move |_, _, cx| change(cx, move |s| set(s, !on)))
        .into_any_element()
}

/// One choice of several for a setting: the row's press makes it the choice.
pub(super) fn radio_row(
    id: impl Into<gpui_kit::ElementId>,
    title: impl Into<SharedString>,
    subtitle: &'static str,
    chosen: bool,
    choose: impl Fn(&mut Settings) + Clone + Send + 'static,
) -> AnyElement {
    row(id, title)
        .subtitle(subtitle)
        .radio(chosen)
        .on_click(move |_, _, cx| {
            let choose = choose.clone();
            change(cx, move |s| choose(s));
        })
        .into_any_element()
}

/// A row that opens a page, with the setting's value at its end.
pub(super) fn value_row(
    id: &'static str,
    title: &'static str,
    glyph: Option<Icon>,
    value: impl Into<SharedString>,
    open: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let mut r = row(id, title).value(value);
    if let Some(glyph) = glyph {
        r = r.tile(glyph);
    }
    r.on_click(move |_, window, cx| open(window, cx))
        .into_any_element()
}

/// A row that opens a page.
pub(super) fn open_row(
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    glyph: Option<Icon>,
    open: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let mut r = row(id, title).subtitle(subtitle).chevron();
    if let Some(glyph) = glyph {
        r = r.tile(glyph);
    }
    r.on_click(move |_, window, cx| open(window, cx))
        .into_any_element()
}

/// The name this device shows for `account`: its chat's title.
pub(super) fn name_of(account: [u8; 16], cx: &App) -> Option<String> {
    model(cx).read(cx).chat(account).map(|c| c.title.clone())
}

/// The people this account chats with one to one (not itself, not requests), A to Z: who a
/// picker offers.
pub(super) fn people(cx: &App) -> Vec<([u8; 16], String)> {
    let model = model(cx);
    let model = model.read(cx);
    let me = model.me();
    let mut people: Vec<([u8; 16], String)> = model
        .chats
        .iter()
        .filter(|c| c.kind == ChatKind::Direct && !c.request && Some(c.id) != me)
        .map(|c| (c.id, c.title.clone()))
        .collect();
    people.sort_by_key(|(_, name)| name.to_lowercase());
    people
}

/// An element's id made of a name and an account or chat: stable while the list reorders.
pub(super) fn account_id(name: &str, account: &[u8; 16]) -> ElementId {
    ElementId::Name(format!("{name}-{}", nav::hex(account)).into())
}

/// What a press on a person in the picker does: their account and name.
type Pick = Rc<dyn Fn([u8; 16], String, &mut Window, &mut App)>;

/// A sheet to choose one person from the people this account chats with.
struct Picker {
    query: Entity<InputState>,
    exclude: HashSet<[u8; 16]>,
    empty: (&'static str, &'static str),
    pick: Pick,
    _subscriptions: Vec<Subscription>,
}

/// Opens a sheet titled `title` to choose one person, leaving out `exclude`; `empty` is the
/// title and the sentence shown when there is no one to choose.
pub(super) fn pick_person(
    title: &'static str,
    exclude: HashSet<[u8; 16]>,
    empty: (&'static str, &'static str),
    pick: impl Fn([u8; 16], String, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let subscriptions = vec![
            cx.subscribe(&query, |_: &mut Picker, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.observe(&model(cx), |_, _, cx| cx.notify()),
        ];
        Picker {
            query,
            exclude,
            empty,
            pick: Rc::new(pick),
            _subscriptions: subscriptions,
        }
    });
    overlay::sheet(title, view.clone().into(), window, cx);
    // The sheet takes the keyboard as it opens; the search field takes it from there.
    let query = view.read(cx).query.clone();
    query.update(cx, |input, cx| input.focus(window, cx));
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let query = self.query.read(cx).value().trim().to_owned();
        let everyone: Vec<([u8; 16], String)> = people(cx)
            .into_iter()
            .filter(|(id, _)| !self.exclude.contains(id))
            .collect();
        if everyone.is_empty() {
            return div().child(empty_state(
                Icon::Users,
                self.empty.0,
                self.empty.1,
                None,
                l,
            ));
        }
        let shown: Vec<AnyElement> = everyone
            .iter()
            .filter(|(_, name)| matches(name, &query))
            .map(|(id, name)| {
                let (id, name) = (*id, name.clone());
                let pick = Rc::clone(&self.pick);
                row(account_id("pick", &id), name.clone())
                    .lead(avatar(id, &name, 36., l, cx))
                    .on_click(move |_, window, cx| pick(id, name.clone(), window, cx))
                    .into_any_element()
            })
            .collect();
        let list = if shown.is_empty() {
            empty_state(Icon::Users, "No one found", "Try another name.", None, l)
        } else {
            group(shown, INSET_AVATAR, l)
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .px_4()
                    .flex()
                    .child(search_field(&self.query, "Search", l)),
            )
            .child(list)
    }
}

/// A number of bytes as a person reads it: "820 B", "4.2 MB", "312 MB".
pub(super) fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    #[allow(clippy::cast_precision_loss)]
    let mut v = bytes as f64 / 1000.0;
    let mut unit = 0;
    while v >= 1000.0 && unit < UNITS.len() - 1 {
        v /= 1000.0;
        unit += 1;
    }
    if v >= 100.0 {
        format!("{v:.0} {}", UNITS[unit])
    } else {
        format!("{v:.1} {}", UNITS[unit])
    }
}

/// Whether `name` has `query` in it, whatever the case.
pub(super) fn matches(name: &str, query: &str) -> bool {
    query.is_empty() || name.to_lowercase().contains(&query.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_ignores_case() {
        assert!(matches("Mara Ionescu", "ion"));
        assert!(matches("Mara Ionescu", ""));
        assert!(!matches("Mara Ionescu", "ana"));
    }
}
