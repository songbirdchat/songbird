//! New chat (by username or link) and New group.

use std::collections::HashSet;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, Context, Entity, SharedString, Subscription, Window, div, prelude::*,
};
use songbird_session::{ChatKind, CoreError, Found};

use crate::core::model::{AppModel, model, run};
use crate::design::{
    INSET_AVATAR, avatar, button, footnote, group, labelled_field, look, row, section_title, toast,
};
use crate::shell::nav;
use crate::shell::page::page;

/// New chat: a username, a username link or a group link.
struct NewChat {
    input: Entity<InputState>,
    busy: bool,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// Opens New chat.
pub fn new_chat(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. ana.popescu"));
        let subscriptions = vec![cx.subscribe_in(
            &input,
            window,
            |this: &mut NewChat, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => this.find(cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            },
        )];
        input.update(cx, |input, cx| input.focus(window, cx));
        NewChat {
            input,
            busy: false,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    nav::set_tab(nav::Tab::Chats, cx);
    nav::show("new-chat", view, cx);
}

impl NewChat {
    fn find(&mut self, cx: &mut Context<Self>) {
        let input = self.input.read(cx).value().trim().to_owned();
        if input.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        self.problem = None;
        cx.notify();
        run(
            cx,
            |core| async move { core.find(input).await },
            |this, found: Result<Found, CoreError>, cx| {
                this.busy = false;
                match found {
                    Ok(Found::Account { account, .. }) => nav::open_chat(account, cx),
                    Ok(Found::Group { group }) => nav::open_chat(group, cx),
                    Ok(Found::WaitingForApproval) => {
                        nav::pop(cx);
                        toast::show("Asked to join. An admin has to let you in.", cx);
                    }
                    Err(e) => this.problem = Some(e.to_string().into()),
                }
                cx.notify();
            },
        );
    }
}

impl Render for NewChat {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let empty = self.input.read(cx).value().trim().is_empty();
        let body = div()
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .child(labelled_field(
                &self.input,
                "Username or link",
                Some("Only someone who knows a person's exact username can find them. There's no search.".into()),
                self.problem.clone(),
                l,
            ))
            .child(
                div().flex().gap_2().child(
                    button("new-chat-find", if self.busy { "Looking…" } else { "Start chat" })
                        .primary()
                        .disabled(self.busy || empty)
                        .on_click(cx.listener(|this, _, _, cx| this.find(cx))),
                ),
            )
            .child(
                div().flex().child(
                    button("new-chat-group", "New group")
                        .ghost()
                        .on_click(|_, window, cx| new_group(window, cx)),
                ),
            );
        page("new-chat", "New chat", Vec::new(), body, window, cx)
    }
}

/// New group: a name and the people in it.
struct NewGroup {
    model: Entity<AppModel>,
    title: Entity<InputState>,
    chosen: HashSet<[u8; 16]>,
    busy: bool,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// Opens New group.
pub fn new_group(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = model(cx);
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Group name"));
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe(&title, |this: &mut NewGroup, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.problem = None;
                    cx.notify();
                }
            }),
        ];
        title.update(cx, |input, cx| input.focus(window, cx));
        NewGroup {
            model,
            title,
            chosen: HashSet::new(),
            busy: false,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    nav::set_tab(nav::Tab::Chats, cx);
    nav::show("new-group", view, cx);
}

impl NewGroup {
    fn create(&mut self, cx: &mut Context<Self>) {
        let title = self.title.read(cx).value().trim().to_owned();
        if title.is_empty() || self.busy {
            return;
        }
        let members: Vec<[u8; 16]> = self.chosen.iter().copied().collect();
        self.busy = true;
        self.problem = None;
        cx.notify();
        run(
            cx,
            |core| async move { core.create_group(title, members).await },
            |this, made: Result<[u8; 16], CoreError>, cx| {
                this.busy = false;
                match made {
                    Ok(group) => nav::open_chat(group, cx),
                    Err(e) => this.problem = Some(e.to_string().into()),
                }
                cx.notify();
            },
        );
    }
}

impl Render for NewGroup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let empty = self.title.read(cx).value().trim().is_empty();
        let people: Vec<([u8; 16], String)> = self
            .model
            .read(cx)
            .chats
            .iter()
            .filter(|c| c.kind == ChatKind::Direct && !c.request && !c.blocked)
            .map(|c| (c.id, c.title.clone()))
            .collect();
        let rows: Vec<AnyElement> = people
            .iter()
            .enumerate()
            .map(|(i, (id, name))| {
                let id = *id;
                let on = self.chosen.contains(&id);
                row(("new-group-person", i), name.clone())
                    .lead(avatar(id, name, 36., l, cx))
                    .check(on)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.chosen.remove(&id) {
                            this.chosen.insert(id);
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let mut body = div().flex().flex_col().child(
            div().p_4().child(labelled_field(
                &self.title,
                "Group name",
                None,
                self.problem.clone(),
                l,
            )),
        );
        if rows.is_empty() {
            body = body.child(footnote(
                "People you have a chat with show here. You can add more people later from the group's info.",
                l,
            ));
        } else {
            body = body
                .child(section_title("People", l))
                .child(group(rows, INSET_AVATAR, l));
        }
        body = body.child(
            div().p_4().flex().child(
                button("new-group-create", if self.busy { "Creating…" } else { "Create group" })
                    .primary()
                    .disabled(self.busy || empty)
                    .on_click(cx.listener(|this, _, _, cx| this.create(cx))),
            ),
        );
        page("new-group", "New group", Vec::new(), body, window, cx)
    }
}
