//! New space (MSG-90): a name, a description, and the people to start with. Find channels
//! (MSG-91): there's no channel directory (GAP-23), so a channel is followed by the link its
//! admin shared, pasted here.

use gpui_kit::component::input::{InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::{
    AnyElement, App, Context, Entity, SharedString, Subscription, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{CoreError, Found, MAX_GROUP_ABOUT_CHARS, MAX_GROUP_TITLE_CHARS};

use crate::chats::{Candidate, candidates, key, sentence};
use crate::core::model::{AppModel, model as app_model, run};
use crate::design::{
    INSET_AVATAR, avatar, button, c, field, footnote, group, labelled_field, look, row,
    section_title, toast,
};
use crate::shell::nav;
use crate::shell::page::page;

// ---------------------------------------------------------------- new space

/// New space.
struct NewSpace {
    model: Entity<AppModel>,
    name: Entity<InputState>,
    about: Entity<TextareaState>,
    picked: Vec<[u8; 16]>,
    creating: bool,
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// Opens New space.
pub fn new_space(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = app_model(cx);
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Space name"));
        let about = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Description (optional)")
                .auto_grow(2, 5)
        });
        let subscriptions = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe(
                &name,
                |this: &mut NewSpace, _, event: &InputEvent, cx| match event {
                    InputEvent::PressEnter { .. } => this.create(cx),
                    InputEvent::Change => {
                        this.problem = None;
                        cx.notify();
                    }
                    _ => {}
                },
            ),
        ];
        name.update(cx, |input, cx| input.focus(window, cx));
        NewSpace {
            model,
            name,
            about,
            picked: Vec::new(),
            creating: false,
            problem: None,
            _subscriptions: subscriptions,
        }
    });
    nav::set_tab(nav::Tab::Spaces, cx);
    nav::show("new-space", view, cx);
}

impl NewSpace {
    fn create(&mut self, cx: &mut Context<Self>) {
        let title = self.name.read(cx).value().trim().to_owned();
        let about = self.about.read(cx).value().trim().to_owned();
        if title.is_empty() || self.creating {
            return;
        }
        if title.chars().count() > MAX_GROUP_TITLE_CHARS {
            self.problem = Some("A space's name has at most 100 characters.".into());
            cx.notify();
            return;
        }
        if about.chars().count() > MAX_GROUP_ABOUT_CHARS {
            self.problem = Some("The description is too long.".into());
            cx.notify();
            return;
        }
        self.creating = true;
        cx.notify();
        let members = self.picked.clone();
        let name = title.clone();
        run(
            cx,
            move |core| async move {
                let id = core.create_community(name, members).await?;
                let described =
                    about.is_empty() || core.set_group_info(id, None, Some(about)).await.is_ok();
                Ok::<_, CoreError>((id, described))
            },
            move |this: &mut NewSpace, made, cx| {
                this.creating = false;
                cx.notify();
                match made {
                    Ok((id, described)) => {
                        toast::show(
                            if described {
                                format!("\u{201C}{title}\u{201D} is ready")
                            } else {
                                format!(
                                    "\u{201C}{title}\u{201D} is ready, but its description couldn't be saved"
                                )
                            },
                            cx,
                        );
                        super::home::show(id, cx);
                    }
                    Err(e) => this.problem = Some(sentence(&e.to_string()).into()),
                }
            },
        );
    }
}

impl Render for NewSpace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let empty = self.name.read(cx).value().trim().is_empty();
        let people: Vec<Candidate> = candidates(self.model.read(cx));
        let about = div()
            .min_h(px(72.))
            .px_1()
            .py_1()
            .rounded(px(l.r.control))
            .bg(c(l.p.card))
            .border_1()
            .border_color(c(l.p.input))
            .text_size(px(dt::font::BODY_DESKTOP))
            .child(
                Textarea::new(&self.about)
                    .appearance(false)
                    .aria_label("Description"),
            );
        let mut body = div()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_4()
                    .pt_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(labelled_field(&self.name, "Space name", None, self.problem.clone(), l))
                    .child(about),
            )
            .child(footnote(
                "A space keeps related groups in one place, with an announcement group to reach everyone at once.",
                l,
            ))
            .child(section_title(
                if self.picked.is_empty() {
                    "Add people".to_owned()
                } else {
                    format!("Add people · {} selected", self.picked.len())
                },
                l,
            ));
        if people.is_empty() {
            body = body.child(footnote(
                "People you've chatted with show here. You can add more later from the space's info.",
                l,
            ));
        } else {
            let rows: Vec<AnyElement> = people
                .iter()
                .map(|p| {
                    let id = p.id;
                    let on = self.picked.contains(&id);
                    row(("new-space-person", key(&id)), p.name.clone())
                        .lead(avatar(id, &p.name, 36., l, cx))
                        .check(on)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(at) = this.picked.iter().position(|x| *x == id) {
                                this.picked.remove(at);
                            } else {
                                this.picked.push(id);
                            }
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .collect();
            body = body.child(group(rows, INSET_AVATAR, l));
        }
        body = body.child(
            div().px_4().pt_6().flex().child(
                button(
                    "new-space-create",
                    if self.creating {
                        "Creating…"
                    } else {
                        "Create space"
                    },
                )
                .primary()
                .disabled(self.creating || empty)
                .on_click(cx.listener(|this, _, _, cx| this.create(cx))),
            ),
        );
        page("new-space", "New space", Vec::new(), body, window, cx)
    }
}

// ---------------------------------------------------------------- find channels

/// Find channels: follow a channel by its link.
struct FindChannels {
    link: Entity<InputState>,
    following: bool,
    _subscriptions: Vec<Subscription>,
}

/// Whether `link` is a Songbird channel's or group's link.
fn is_channel_link(link: &str) -> bool {
    let t = link.trim().to_lowercase();
    t.starts_with("https://songbird.chat/g#") || t.starts_with("songbird.chat/g#")
}

/// Opens Find channels.
pub fn find_channels(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let link =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://songbird.chat/g#…"));
        let subscriptions = vec![cx.subscribe(
            &link,
            |this: &mut FindChannels, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => this.follow(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )];
        link.update(cx, |input, cx| input.focus(window, cx));
        FindChannels {
            link,
            following: false,
            _subscriptions: subscriptions,
        }
    });
    nav::set_tab(nav::Tab::Spaces, cx);
    nav::show("find-channels", view, cx);
}

impl FindChannels {
    fn follow(&mut self, cx: &mut Context<Self>) {
        let url = self.link.read(cx).value().trim().to_owned();
        if !is_channel_link(&url) || self.following {
            return;
        }
        self.following = true;
        cx.notify();
        run(
            cx,
            move |core| async move { core.find(url).await },
            |this: &mut FindChannels, found: Result<Found, CoreError>, cx| {
                this.following = false;
                cx.notify();
                match found {
                    Ok(Found::Group { group: id } | Found::Account { account: id, .. }) => {
                        nav::open_chat(id, cx);
                    }
                    Ok(Found::WaitingForApproval) => {
                        toast::show("You asked to join. An admin will let you in.", cx);
                    }
                    Err(e) => toast::show(sentence(&e.to_string()), cx),
                }
            },
        );
    }

    /// Puts the clipboard's text in the field.
    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            toast::show("There's no text to paste.", cx);
            return;
        };
        self.link.update(cx, |input, cx| {
            input.set_value(text.trim().to_owned(), window, cx)
        });
        cx.notify();
    }
}

impl Render for FindChannels {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let typed = self.link.read(cx).value().trim().to_owned();
        let ours = is_channel_link(&typed);
        let invalid = !typed.is_empty() && !ours;
        let hint = if invalid {
            "That isn't a Songbird channel link."
        } else {
            "Links to channels and groups start with songbird.chat/g#"
        };
        let body = div()
            .flex()
            .flex_col()
            .child(footnote(
                "There's no channel directory yet. To follow a channel, open the link its admin shared, or paste it here.",
                l,
            ))
            .child(section_title("Channel link", l))
            .child(div().px_4().child(field(&self.link, "Channel link", l)))
            .child(
                div()
                    .px_4()
                    .pt(px(6.))
                    .child(crate::design::said(
                        hint,
                        dt::font::SMALL,
                        18.,
                        if invalid { l.p.destructive } else { l.p.muted_foreground },
                    )),
            )
            .child(
                div()
                    .px_4()
                    .pt_4()
                    .flex()
                    .gap_3()
                    .child(
                        button("channel-follow", if self.following { "Following…" } else { "Follow" })
                            .primary()
                            .disabled(!ours || self.following)
                            .on_click(cx.listener(|this, _, _, cx| this.follow(cx))),
                    )
                    .child(
                        button("channel-paste", "Paste")
                            .icon(crate::design::Icon::Copy)
                            .on_click(cx.listener(|this, _, window, cx| this.paste(window, cx))),
                    ),
            );
        page(
            "find-channels",
            "Find channels",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::is_channel_link;

    #[test]
    fn only_group_links_follow() {
        assert!(is_channel_link("https://songbird.chat/g#abc"));
        assert!(is_channel_link(" songbird.chat/g#abc "));
        assert!(!is_channel_link("https://songbird.chat/u#abc"));
        assert!(!is_channel_link("ana.pop"));
    }
}
