//! Chat lists (SET-17): the person's own lists, in their order (Family, Work and Friends to
//! begin with). Made, renamed, moved and deleted here; a chat joins one from its menu. A
//! list's name is 1 to 24 characters, one of a kind. The lists are a synced setting; the
//! chats in one keep it in their synced state (`set_chat_lists`), which a rename or delete
//! moves with it.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, Role, SharedString, Subscription, Window, div,
    prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::MAX_LIST_CHARS;

use super::parts::{change, column, settings};
use crate::core::model::{core, model};
use crate::design::{
    Icon, Look, button, c, card, empty_state, field, footnote, icon_btn, icon_tile, look, overlay,
    ring, section_title, text, toast, wash,
};
use crate::shell::nav;
use crate::shell::page::page as frame;

/// Opens the lists page.
pub(super) fn open(window: &mut Window, cx: &mut App) {
    let view = page(window, cx);
    nav::push("chat-lists", view, cx);
}

fn page(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let draft = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("New list name")
                .validate(|s, _| s.chars().count() <= MAX_LIST_CHARS)
        });
        let subscriptions = vec![
            cx.subscribe_in(
                &draft,
                window,
                |this: &mut Lists, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.create(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.observe(&model(cx), |_, _, cx| cx.notify()),
        ];
        Lists {
            draft,
            _subscriptions: subscriptions,
        }
    })
    .into()
}

/// Whether `name` is taken by a list other than `except`, whatever the case.
fn taken(lists: &[String], name: &str, except: Option<&str>) -> bool {
    lists
        .iter()
        .any(|l| Some(l.as_str()) != except && l.to_lowercase() == name.to_lowercase())
}

/// Each chat in `from` is in `to` instead (or in neither): a renamed list keeps its chats.
fn relabel(from: &str, to: Option<&str>, cx: &mut App) {
    let chats: Vec<([u8; 16], Vec<String>)> = model(cx)
        .read(cx)
        .chats
        .iter()
        .filter(|c| c.state.lists.iter().any(|l| l == from))
        .map(|c| (c.id, c.state.lists.clone()))
        .collect();
    let core = core(cx);
    for (chat, lists) in chats {
        let mut next: Vec<String> = lists.into_iter().filter(|l| l != from).collect();
        if let Some(to) = to
            && !next.iter().any(|l| l == to)
        {
            next.push(to.to_owned());
        }
        if let Err(e) = core.set_chat_lists(chat, next) {
            log::warn!("chat lists: {e}");
        }
    }
}

struct Lists {
    draft: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl Lists {
    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.draft.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        if taken(&settings(cx).lists, &name, None) {
            toast::show("That list already exists", cx);
            return;
        }
        let added = name.clone();
        change(cx, move |s| s.lists.push(added));
        self.draft
            .update(cx, |input, cx| input.set_value("", window, cx));
        toast::show(
            format!("List {name} created. Add chats to it from a chat's menu."),
            cx,
        );
    }

    fn delete(name: String, window: &mut Window, cx: &mut App) {
        overlay::confirm(
            &format!("Delete the list \u{201C}{name}\u{201D}?"),
            "The chats stay in Chats. Only the list goes.",
            "Delete list",
            window,
            cx,
            move |_, cx| {
                let gone = name.clone();
                change(cx, move |s| s.lists.retain(|l| *l != gone));
                relabel(&name, None, cx);
                toast::show("List deleted", cx);
            },
        );
    }
}

/// Moves a list one place up (`-1`) or down (`1`).
fn shift(name: String, step: isize, cx: &mut App) {
    change(cx, move |s| {
        if let Some(i) = s.lists.iter().position(|l| *l == name)
            && let Some(j) = i.checked_add_signed(step).filter(|j| *j < s.lists.len())
        {
            s.lists.swap(i, j);
        }
    });
}

impl Render for Lists {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let lists = settings(cx).lists;
        let chats = model(cx).read(cx).chats.clone();
        let count = lists.len();
        let mut body = column().child(section_title("Your lists", l));
        if lists.is_empty() {
            body = body.child(empty_state(
                Icon::Filter,
                "No lists yet",
                "Make one for Family, Work or anything you like.",
                None,
                l,
            ));
        } else {
            let rows: Vec<AnyElement> = lists
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let n = chats
                        .iter()
                        .filter(|c| c.state.lists.iter().any(|x| x == name))
                        .count();
                    let size = if n == 1 {
                        "1 chat".to_owned()
                    } else {
                        format!("{n} chats")
                    };
                    let (up, down, rename, gone, shown) = (
                        name.clone(),
                        name.clone(),
                        name.clone(),
                        name.clone(),
                        name.clone(),
                    );
                    div()
                        .id(("list", i))
                        .role(Role::ListItem)
                        .aria_label(SharedString::from(format!("{name}, {size}")))
                        .aria_position_in_set(i + 1)
                        .aria_size_of_set(count)
                        .when(i > 0, |el| el.border_t_1().border_color(c(l.p.border)))
                        .min_h(px(l.m.row_h))
                        .pl_4()
                        .pr_2()
                        .py_2()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            // The list's name opens it in Chats.
                            div()
                                .id(("list-open", i))
                                .role(Role::Button)
                                .aria_label(SharedString::from(format!("Show {name}, {size}")))
                                .focusable()
                                .tab_stop(true)
                                .focus_visible(move |s| s.shadow(ring(l)))
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    crate::chats::show_list(shown.clone(), cx)
                                })
                                .flex_1()
                                .min_w_0()
                                .ml(px(-8.))
                                .px_2()
                                .py_1()
                                .rounded(px(l.r.control))
                                .hover(move |s| s.bg(wash(l.p.foreground, 0.04)))
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(icon_tile(Icon::Layers, l))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .child(
                                            text(
                                                name.clone(),
                                                dt::font::BODY_DESKTOP,
                                                20.,
                                                l.p.foreground,
                                            )
                                            .truncate(),
                                        )
                                        .child(text(
                                            size,
                                            dt::font::SMALL,
                                            18.,
                                            l.p.muted_foreground,
                                        )),
                                ),
                        )
                        .child(
                            icon_btn(("list-up", i), Icon::ChevronUp, format!("Move {name} up"))
                                .disabled(i == 0)
                                .on_click(move |_, _, cx| shift(up.clone(), -1, cx)),
                        )
                        .child(
                            icon_btn(
                                ("list-down", i),
                                Icon::ChevronDown,
                                format!("Move {name} down"),
                            )
                            .disabled(i + 1 == count)
                            .on_click(move |_, _, cx| shift(down.clone(), 1, cx)),
                        )
                        .child(
                            icon_btn(("list-rename", i), Icon::Edit, format!("Rename {name}"))
                                .on_click(move |_, window, cx| {
                                    rename_sheet(rename.clone(), window, cx)
                                }),
                        )
                        .child(
                            icon_btn(("list-delete", i), Icon::Trash, format!("Delete {name}"))
                                .ink(l.p.destructive)
                                .on_click(move |_, window, cx| {
                                    Lists::delete(gone.clone(), window, cx)
                                }),
                        )
                        .into_any_element()
                })
                .collect();
            body = body.child(
                div().px_4().child(
                    card(l)
                        .id("lists")
                        .role(Role::List)
                        .aria_label("Your lists")
                        .overflow_hidden()
                        .children(rows),
                ),
            );
        }
        let empty = self.draft.read(cx).value().trim().is_empty();
        body = body
            .child(section_title("New list", l))
            .child(
                div()
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(field(&self.draft, "New list name", l)))
                    .child(
                        button("create-list", "Create")
                            .primary()
                            .disabled(empty)
                            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                    ),
            )
            .child(footnote(
                "Your lists sit beside All at the top of Chats; add a chat to a list from its menu. Only you see them.",
                l,
            ));
        frame("chat-lists", "Chat lists", Vec::new(), body, window, cx)
    }
}

/// A list's new name.
struct Rename {
    from: String,
    input: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

fn rename_sheet(from: String, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("List name")
                .default_value(from.clone())
                .validate(|s, _| s.chars().count() <= MAX_LIST_CHARS)
        });
        let subscriptions = vec![cx.subscribe_in(
            &input,
            window,
            |this: &mut Rename, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.save(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )];
        Rename {
            from,
            input,
            _subscriptions: subscriptions,
        }
    });
    overlay::sheet("Rename list", view.clone().into(), window, cx);
    // The sheet takes the keyboard as it opens; the name field takes it from there.
    let input = view.read(cx).input.clone();
    input.update(cx, |input, cx| {
        input.focus(window, cx);
        input.select_all(window, cx);
    });
}

impl Rename {
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let to = self.input.read(cx).value().trim().to_owned();
        if to.is_empty() || to == self.from {
            overlay::close_sheet(window, cx);
            return;
        }
        if taken(&settings(cx).lists, &to, Some(&self.from)) {
            toast::show("That list already exists", cx);
            return;
        }
        let (from, next) = (self.from.clone(), to.clone());
        change(cx, move |s| {
            if let Some(place) = s.lists.iter_mut().find(|l| **l == from) {
                *place = next;
            }
        });
        relabel(&self.from, Some(&to), cx);
        overlay::close_sheet(window, cx);
        toast::show(format!("Renamed to {to}"), cx);
    }
}

impl Render for Rename {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l: Look = look(window, cx);
        let empty = self.input.read(cx).value().trim().is_empty();
        div()
            .px_4()
            .pb_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(field(&self.input, "List name", l))
            .child(
                div().flex().justify_end().gap_2().child(
                    button("rename-save", "Save")
                        .primary()
                        .disabled(empty)
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::taken;

    #[test]
    fn a_name_is_taken_whatever_its_case_but_not_by_itself() {
        let lists = vec!["Family".to_owned(), "Work".to_owned()];
        assert!(taken(&lists, "family", None));
        assert!(!taken(&lists, "family", Some("Family")));
        assert!(!taken(&lists, "Climbing", None));
    }
}
