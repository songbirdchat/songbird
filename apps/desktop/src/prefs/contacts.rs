//! Contacts (SET-16): the people this account saved, A to Z, with their private notes and
//! buddy-list groups; search, a group filter, and a page to add, edit or delete one. Each
//! contact is an encrypted record the core syncs to the account's other devices; these pages
//! change them only through the core (`save_contact`, `delete_contact`).

use gpui_kit::component::input::{InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::{
    AnyElement, AnyView, App, Context, ElementId, Entity, FontWeight, SharedString, Subscription,
    Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{MAX_CONTACT_NAME_CHARS, MAX_NOTES_CHARS, SavedContact, check_username};

use super::parts::column;
use crate::core::model::{core, model};
use crate::design::{
    INSET_AVATAR, Icon, Look, avatar, button, c, chip, empty_state, footnote, group, icon_btn,
    labelled_field, look, overlay, row, search_field, section_title, toast,
};
use crate::shell::nav;
use crate::shell::page::page as frame;

/// The longest buddy-list group name.
const MAX_GROUP_CHARS: usize = 24;

/// A contact's avatar hue and picture key: its id's bytes (16 random bytes, in hex).
fn contact_key(c: &SavedContact) -> [u8; 16] {
    let mut key = [0u8; 16];
    for (i, byte) in key.iter_mut().enumerate() {
        *byte =
            c.id.get(i * 2..i * 2 + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .unwrap_or(0);
    }
    key
}

/// What a row says under the name: the groups, then the first line of the notes; the
/// username when there's neither.
fn subtitle(c: &SavedContact) -> String {
    let mut parts = Vec::new();
    if !c.groups.is_empty() {
        parts.push(c.groups.join(", "));
    }
    if let Some(line) = c.notes.lines().find(|l| !l.trim().is_empty()) {
        parts.push(line.trim().to_owned());
    }
    if parts.is_empty() && !c.username.is_empty() {
        parts.push(format!("@{}", c.username));
    }
    parts.join(" · ")
}

/// The contacts matching a search (name, username, notes) in a group (`None`: all), in the
/// book's A to Z order.
fn filtered(all: &[SavedContact], query: &str, group: Option<&str>) -> Vec<SavedContact> {
    let q = query.trim().trim_start_matches('@').to_lowercase();
    all.iter()
        .filter(|c| group.is_none_or(|g| c.groups.iter().any(|x| x == g)))
        .filter(|c| {
            q.is_empty()
                || c.name.to_lowercase().contains(&q)
                || c.username.to_lowercase().contains(&q)
                || c.notes.to_lowercase().contains(&q)
        })
        .cloned()
        .collect()
}

/// The contacts under their first letters; names that don't start with a letter go under #,
/// last.
fn sections(contacts: Vec<SavedContact>) -> Vec<(String, Vec<SavedContact>)> {
    let mut out: Vec<(String, Vec<SavedContact>)> = Vec::new();
    for c in contacts {
        let letter = c
            .name
            .trim()
            .chars()
            .next()
            .filter(|ch| ch.is_alphabetic())
            .map_or_else(|| "#".to_owned(), |ch| ch.to_uppercase().collect());
        match out.iter_mut().find(|(l, _)| *l == letter) {
            Some((_, list)) => list.push(c),
            None => out.push((letter, vec![c])),
        }
    }
    out.sort_by(|a, b| match (a.0 == "#", b.0 == "#") {
        (true, false) => std::cmp::Ordering::Greater,
        (false, true) => std::cmp::Ordering::Less,
        _ => a.0.cmp(&b.0),
    });
    out
}

/// The buddy-list groups in use: the defaults, then the custom ones.
fn groups(cx: &App) -> Vec<String> {
    core(cx).buddy_groups().unwrap_or_else(|_| {
        songbird_session::DEFAULT_GROUPS
            .iter()
            .map(|g| (*g).to_owned())
            .collect()
    })
}

pub(super) fn page(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search contacts"));
        let subscriptions = vec![
            cx.subscribe(&query, |_: &mut Contacts, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.observe(&model(cx), |this: &mut Contacts, _, cx| {
                // A group that no one is in any more isn't a filter any more.
                if let Some(g) = &this.group
                    && !groups(cx).contains(g)
                {
                    this.group = None;
                }
                cx.notify();
            }),
        ];
        Contacts {
            query,
            group: None,
            _subscriptions: subscriptions,
        }
    })
    .into()
}

/// The saved contacts, searched and filtered.
struct Contacts {
    query: Entity<InputState>,
    group: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl Render for Contacts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let all = model(cx).read(cx).contacts.clone();
        let query = self.query.read(cx).value().to_string();
        let shown = filtered(&all, &query, self.group.as_deref());
        let add = icon_btn("add-contact", Icon::Plus, "Add contact")
            .on_click(|_, window, cx| edit(None, window, cx))
            .into_any_element();
        let mut chips: Vec<AnyElement> = vec![
            chip(
                "group-all",
                "All",
                self.group.is_none(),
                l,
                cx.listener(|this, _, _, cx| {
                    this.group = None;
                    cx.notify();
                }),
            )
            .into_any_element(),
        ];
        for (i, g) in groups(cx).into_iter().enumerate() {
            let on = self.group.as_deref() == Some(g.as_str());
            chips.push(
                chip(
                    ("group", i),
                    g.clone(),
                    on,
                    l,
                    cx.listener(move |this, _, _, cx| {
                        this.group = if on { None } else { Some(g.clone()) };
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        let mut body = column().child(
            div()
                .px_4()
                .pt_3()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .child(search_field(&self.query, "Search contacts", l)),
                )
                .child(div().flex().flex_wrap().gap_2().children(chips)),
        );
        if shown.is_empty() {
            body = if all.is_empty() {
                body.child(empty_state(
                    Icon::Contact,
                    "No contacts yet",
                    "Save people from a chat, or add someone by their username. Contacts are encrypted and sync to your devices.",
                    Some(
                        button("add-first-contact", "Add contact")
                            .primary()
                            .on_click(|_, window, cx| edit(None, window, cx))
                            .into_any_element(),
                    ),
                    l,
                ))
            } else {
                let why = if query.trim().is_empty() {
                    format!(
                        "No one is in {} yet.",
                        self.group.as_deref().unwrap_or("this group")
                    )
                } else {
                    format!("No one matches \u{201C}{}\u{201D}.", query.trim())
                };
                body.child(empty_state(Icon::Search, "No contacts here", why, None, l))
            };
        } else {
            let count = shown.len();
            for (letter, people) in sections(shown) {
                let rows: Vec<AnyElement> = people
                    .into_iter()
                    .map(|c| {
                        let key = contact_key(&c);
                        let sub = subtitle(&c);
                        let mut r = row(
                            ElementId::Name(format!("contact-{}", c.id).into()),
                            c.name.clone(),
                        )
                        .lead(avatar(key, &c.name, 40., l, cx))
                        .chevron();
                        if !sub.is_empty() {
                            r = r.subtitle(sub);
                        }
                        r.on_click(move |_, window, cx| edit(Some(c.clone()), window, cx))
                            .into_any_element()
                    })
                    .collect();
                body = body
                    .child(section_title(letter, l))
                    .child(group(rows, INSET_AVATAR, l));
            }
            body = body.child(footnote(
                if count == 1 {
                    "1 contact".to_owned()
                } else {
                    format!("{count} contacts")
                },
                l,
            ));
        }
        frame("contacts", "Contacts", vec![add], body, window, cx)
    }
}

/// Opens the page that adds a contact (`None`) or edits one.
fn edit(contact: Option<SavedContact>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Edit::new(contact, window, cx));
    nav::push("contact-edit", view, cx);
}

/// Adds or edits a saved contact: name, optional username, private notes, groups.
struct Edit {
    id: String,
    name: Entity<InputState>,
    username: Entity<InputState>,
    notes: Entity<TextareaState>,
    new_group: Entity<InputState>,
    groups: Vec<String>,
    chosen: Vec<String>,
    _subscriptions: Vec<Subscription>,
}

impl Edit {
    fn new(contact: Option<SavedContact>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let c = contact.unwrap_or_default();
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Name")
                .default_value(c.name.clone())
                .validate(|s, _| s.chars().count() <= MAX_CONTACT_NAME_CHARS)
        });
        let username = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Username (optional)")
                .default_value(c.username.clone())
                .validate(|s, _| s.chars().count() <= 33)
        });
        let notes = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Notes")
                .auto_grow(2, 8)
                .default_value(c.notes.clone())
        });
        let new_group = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("New group")
                .validate(|s, _| s.chars().count() <= MAX_GROUP_CHARS)
        });
        let changed = |_: &mut Edit, _, event: &InputEvent, cx: &mut Context<Edit>| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        };
        let subscriptions = vec![
            cx.subscribe(&name, changed),
            cx.subscribe(&username, changed),
            cx.subscribe_in(
                &new_group,
                window,
                |this: &mut Edit, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.add_group(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
        ];
        let mut groups = groups(cx);
        for g in &c.groups {
            if !groups.iter().any(|x| x.eq_ignore_ascii_case(g)) {
                groups.push(g.clone());
            }
        }
        if c.id.is_empty() {
            name.update(cx, |input, cx| input.focus(window, cx));
        }
        Self {
            id: c.id,
            name,
            username,
            notes,
            new_group,
            groups,
            chosen: c.groups,
            _subscriptions: subscriptions,
        }
    }

    fn name_missing(&self, cx: &App) -> bool {
        self.name.read(cx).value().trim().is_empty()
    }

    fn username_problem(&self, cx: &App) -> Option<&'static str> {
        let u = self.username.read(cx).value();
        let u = u.trim().trim_start_matches('@');
        if u.is_empty() {
            None
        } else {
            check_username(u).err()
        }
    }

    fn flip(&mut self, g: String, cx: &mut Context<Self>) {
        if let Some(i) = self.chosen.iter().position(|x| *x == g) {
            self.chosen.remove(i);
        } else {
            self.chosen.push(g);
        }
        cx.notify();
    }

    fn add_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let g = self.new_group.read(cx).value().trim().to_owned();
        if g.is_empty() {
            return;
        }
        match self
            .groups
            .iter()
            .find(|x| x.eq_ignore_ascii_case(&g))
            .cloned()
        {
            Some(same) => {
                if !self.chosen.contains(&same) {
                    self.chosen.push(same);
                }
            }
            None => {
                self.groups.push(g.clone());
                self.chosen.push(g);
            }
        }
        self.new_group
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.name_missing(cx) {
            toast::show("Add a name first", cx);
            return;
        }
        if let Some(problem) = self.username_problem(cx) {
            toast::show(problem, cx);
            return;
        }
        if self.notes.read(cx).value().trim().chars().count() > MAX_NOTES_CHARS {
            toast::show(
                format!("Notes are at most {MAX_NOTES_CHARS} characters."),
                cx,
            );
            return;
        }
        let contact = SavedContact {
            id: self.id.clone(),
            name: self.name.read(cx).value().trim().to_owned(),
            username: self
                .username
                .read(cx)
                .value()
                .trim()
                .trim_start_matches('@')
                .to_lowercase(),
            notes: self.notes.read(cx).value().trim().to_owned(),
            groups: self.chosen.clone(),
        };
        match core(cx).save_contact(contact) {
            Ok(_) => {
                nav::pop(cx);
                toast::show("Contact saved", cx);
            }
            Err(e) => toast::show(e.to_string(), cx),
        }
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.id.clone();
        overlay::confirm(
            "Delete this contact?",
            "They're removed from your contacts on all your devices. Your chats with them stay.",
            "Delete contact",
            window,
            cx,
            move |_, cx| match core(cx).delete_contact(&id) {
                Ok(()) => {
                    nav::pop(cx);
                    toast::show("Contact deleted", cx);
                }
                Err(e) => toast::show(e.to_string(), cx),
            },
        );
    }
}

impl Render for Edit {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let missing = self.name_missing(cx);
        let problem = self.username_problem(cx);
        let new = self.id.is_empty();
        let chips: Vec<AnyElement> = self
            .groups
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let on = self.chosen.contains(g);
                let g = g.clone();
                chip(
                    ("contact-group", i),
                    g.clone(),
                    on,
                    l,
                    cx.listener(move |this, _, _, cx| this.flip(g.clone(), cx)),
                )
                .into_any_element()
            })
            .collect();
        let group_empty = self.new_group.read(cx).value().trim().is_empty();
        let mut body = column()
            .child(
                div()
                    .px_4()
                    .pt_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(labelled_field(
                        &self.name,
                        "Name",
                        Some(
                            if missing {
                                "Needed, so you can find them."
                            } else {
                                "Only you see this name."
                            }
                            .into(),
                        ),
                        None,
                        l,
                    ))
                    .child(labelled_field(
                        &self.username,
                        "Username",
                        Some("Their Songbird username, without the @.".into()),
                        problem.map(SharedString::from),
                        l,
                    ))
                    .child(notes_field(&self.notes, l)),
            )
            .child(section_title("Groups", l))
            .child(div().px_4().flex().flex_wrap().gap_2().children(chips))
            .child(
                div()
                    .px_4()
                    .pt_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(crate::design::field(
                        &self.new_group,
                        "New group",
                        l,
                    )))
                    .child(
                        button("add-group", "Add group")
                            .outline()
                            .disabled(group_empty)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.add_group(window, cx)),
                            ),
                    ),
            )
            .child(
                div().px_4().pt_6().flex().child(
                    button("save-contact", "Save")
                        .primary()
                        .full()
                        .disabled(missing || problem.is_some())
                        .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                ),
            );
        if !new {
            body = body.child(
                div().px_4().pt_3().flex().child(
                    button("delete-contact", "Delete contact")
                        .ghost()
                        .danger()
                        .full()
                        .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
                ),
            );
        }
        frame(
            "contact-edit",
            if new { "New contact" } else { "Edit contact" },
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

/// The notes: a few lines that grow, with their label and what they are.
fn notes_field(notes: &Entity<TextareaState>, l: Look) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(dt::font::SMALL))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(l.p.muted_foreground))
                .child("Notes"),
        )
        .child(
            div()
                .py_1()
                .rounded(px(l.r.control))
                .bg(c(l.p.card))
                .border_1()
                .border_color(c(l.p.input))
                .text_size(px(dt::font::BODY_DESKTOP))
                .child(Textarea::new(notes).appearance(false).aria_label("Notes")),
        )
        .child(
            div()
                .text_size(px(dt::font::SMALL))
                .line_height(px(18.))
                .text_color(c(l.p.muted_foreground))
                .child("Private notes, encrypted like everything here."),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(name: &str, username: &str, notes: &str, groups: &[&str]) -> SavedContact {
        SavedContact {
            id: String::new(),
            name: name.to_owned(),
            username: username.to_owned(),
            notes: notes.to_owned(),
            groups: groups.iter().map(|g| (*g).to_owned()).collect(),
        }
    }

    #[test]
    fn a_row_says_groups_then_notes_else_the_username() {
        assert_eq!(subtitle(&contact("Ana", "ana", "", &[])), "@ana");
        assert_eq!(
            subtitle(&contact("Ana", "ana", "met at work\nsecond", &["Work"])),
            "Work · met at work"
        );
    }

    #[test]
    fn search_and_group_filter_together() {
        let all = vec![
            contact("Ana", "ana", "", &["Work"]),
            contact("Mara", "mara", "cake", &[]),
        ];
        assert_eq!(filtered(&all, "@mar", None).len(), 1);
        assert_eq!(filtered(&all, "cake", None).len(), 1);
        assert_eq!(filtered(&all, "", Some("Work")).len(), 1);
    }

    #[test]
    fn names_without_a_letter_go_last() {
        let s = sections(vec![
            contact("1st", "", "", &[]),
            contact("bob", "", "", &[]),
            contact("Ana", "", "", &[]),
        ]);
        let letters: Vec<&str> = s.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(letters, ["A", "B", "#"]);
    }
}
