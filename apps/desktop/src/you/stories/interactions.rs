//! Answers are about one live post. Drafts never follow navigation.
use super::{Item, PostKey, Stories, available};
use crate::core::model::run;
use crate::design::{
    Icon, IconButton, Look, avatar::avatar, button, c, caption, field, icon, icon_btn, overlay,
    text, title, toast,
};
use gpui_kit::{Context, Div, Role, div, prelude::*, px};
use songbird_session::{SendTarget, stories::StoryPerson};

/// The longest reply, in bytes: a message's own limit.
const MAX_REPLY: usize = 32_768;

/// "Seen by 4 · 2 likes", under one's own post.
fn summary(people: &[StoryPerson]) -> String {
    let seen = people.iter().filter(|p| p.seen).count();
    let liked = people.iter().filter(|p| p.liked).count();
    let mut words = if seen > 0 {
        format!("Seen by {seen}")
    } else if people.is_empty() {
        "No views yet. Replies come to your chats.".to_owned()
    } else {
        "Activity".to_owned()
    };
    if liked > 0 {
        words.push_str(&format!(
            " · {liked} {}",
            if liked == 1 { "like" } else { "likes" }
        ));
    }
    words
}

impl Stories {
    pub(super) fn my_avatar(&self, l: Look, cx: &mut Context<Self>) -> Div {
        let app = self.model.read(cx);
        let Some(me) = app.me() else { return div() };
        let name = app.profile.name.clone();
        let own = self
            .frames
            .iter()
            .find(|f| f.author == me && f.end > crate::design::time::now_ms())
            .map(|f| (f.id, f.mime.clone()));
        let own_live = own.is_some();
        let ring = div()
            .id("story-avatar")
            .p(px(3.))
            .rounded_full()
            .border_2()
            .border_color(c(if own.is_some() {
                l.p.primary
            } else {
                l.p.border
            }))
            .child(avatar(me, &name, 42., l, cx))
            .cursor_pointer()
            .focusable()
            .tab_stop(true)
            .role(Role::Button)
            .aria_label(match (own.is_some(), self.new_likes) {
                (false, _) => "Add story".to_owned(),
                (true, 0) => "Your story".to_owned(),
                (true, 1) => "Your story, 1 new like".to_owned(),
                (true, n) => format!("Your story, {n} new likes"),
            })
            .on_click(cx.listener(move |v, _, window, cx| {
                if v.busy {
                    return;
                }
                if let Some((id, mime)) = &own {
                    window.focus(&v.focus, cx);
                    v.play(me, *id, mime, cx);
                } else {
                    v.words.update(cx, |field, cx| field.focus(window, cx));
                }
            }));
        // Beside the ring, not in it: a border is drawn over what it holds.
        let mut face = div().relative().child(ring).child(
            div()
                .id("story-add")
                .absolute()
                .bottom(px(-2.))
                .right(px(-2.))
                .size(px(23.))
                .rounded_full()
                .bg(c(l.p.primary))
                .border_2()
                .border_color(c(l.p.card))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::Plus, 14., l.p.primary_foreground))
                .role(Role::Button)
                .aria_label("Add story")
                .focusable()
                .tab_stop(true)
                .on_click(cx.listener(|v, _, window, cx| {
                    cx.stop_propagation();
                    v.words.update(cx, |field, cx| field.focus(window, cx));
                })),
        );
        if own_live && self.new_likes > 0 {
            face = face.child(
                div()
                    .absolute()
                    .top(px(-6.))
                    .right(px(-8.))
                    .h(px(20.))
                    .px(px(5.))
                    .rounded_full()
                    .bg(c(l.p.destructive))
                    .border_2()
                    .border_color(c(l.p.card))
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(icon(Icon::HeartFilled, 10., l.p.destructive_foreground))
                    .when(self.new_likes > 1, |el| {
                        el.child(text(
                            self.new_likes.to_string(),
                            10.,
                            12.,
                            l.p.destructive_foreground,
                        ))
                    }),
            );
        }
        div()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .child(face)
            .child(caption("Your story", l))
    }

    pub(super) fn load_activity(&mut self, cx: &mut Context<Self>) {
        let Some((author, id)) = self.viewing else {
            return;
        };
        if Some(author) != self.model.read(cx).me() {
            return;
        }
        run(
            cx,
            move |core| async move {
                let people = core.story_activity(id).await?;
                Ok::<_, songbird_session::CoreError>((people, core.new_story_likes().await?))
            },
            move |v, result, cx| {
                if let Ok((people, new_likes)) = result {
                    v.new_likes = new_likes;
                    if v.viewing == Some((author, id)) {
                        v.people = people;
                    }
                    cx.notify();
                }
            },
        );
    }

    /// Everything goes to the chat, with "Replied to your story".
    pub(super) fn submit_reply(&mut self, cx: &mut Context<Self>) {
        let text = self.reply.read(cx).value().trim().to_owned();
        if !text.is_empty() && text.len() <= MAX_REPLY {
            self.answer(text, true, cx);
        }
    }

    fn answer(&mut self, text: String, typed: bool, cx: &mut Context<Self>) {
        let Some((author, id)) = self.viewing else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let original = text.clone();
        run(
            cx,
            move |core| async move {
                core.send_text(SendTarget::Story { author, id }, text, None)
                    .await
            },
            move |v, result, cx| {
                v.busy = false;
                if result.is_ok() {
                    if typed
                        && v.viewing == Some((author, id))
                        && v.reply.read(cx).value().trim() == original
                    {
                        v.clear_reply = true;
                    }
                    toast::show("Sent to your chat", cx);
                } else {
                    toast::show(
                        "Couldn’t send. Check that the story is still available.",
                        cx,
                    );
                }
                cx.notify();
            },
        );
    }

    fn set_liked(&mut self, key: PostKey, liked: bool) {
        if let Some(f) = self.frames.iter_mut().find(|f| (f.author, f.id) == key) {
            f.liked = liked;
        }
    }

    /// The heart answers the click at once. One request at a time follows the last click.
    fn like(&mut self, key: PostKey, liked: bool, cx: &mut Context<Self>) {
        self.set_liked(key, liked);
        if self.likes.insert(key, liked).is_none() {
            self.send_like(key, liked, cx);
        }
        cx.notify();
    }

    fn send_like(&mut self, key: PostKey, liked: bool, cx: &mut Context<Self>) {
        run(
            cx,
            move |core| async move {
                core.respond_story(key.0, key.1, Some(liked), String::new())
                    .await
            },
            move |v, result, cx| {
                match (result, v.likes.get(&key).copied()) {
                    (Ok(()), Some(wanted)) if wanted != liked => v.send_like(key, wanted, cx),
                    (Ok(()), _) => {
                        v.likes.remove(&key);
                    }
                    (Err(_), _) => {
                        v.likes.remove(&key);
                        v.set_liked(key, !liked);
                        toast::show("Couldn’t send your like", cx);
                    }
                }
                cx.notify();
            },
        );
    }

    fn delivery(&mut self, author: [u8; 16], mode: u8, cx: &mut Context<Self>) {
        self.busy = true;
        run(
            cx,
            move |core| async move { core.set_story_delivery(author, mode).await },
            move |v, result, cx| {
                if result.is_ok() {
                    if mode == 2 {
                        v.clear(cx);
                    }
                    v.refresh(cx);
                } else {
                    v.busy = false;
                    toast::show("Couldn’t change story preferences", cx);
                }
                cx.notify();
            },
        );
    }

    pub(super) fn interactions(
        &self,
        f: &Item,
        mine: bool,
        l: Look,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let panel = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .w_full()
            .max_w(px(454.));
        if mine {
            return panel.child(self.activity(l, cx));
        }
        let key = (f.author, f.id);
        let liked = f.liked;
        let mut row = div().w_full().flex().items_center().gap_1();
        let mut quick = None;
        if f.replies {
            let target = SendTarget::Story {
                author: f.author,
                id: f.id,
            };
            if let Some(recorder) = crate::rich::recorder(target, window, cx) {
                return panel.child(recorder);
            }
            let mut emojis = div().flex().justify_center();
            for (i, emoji) in ["😍", "😂", "😮", "😢", "🙏", "👏", "🎉", "💯"]
                .into_iter()
                .enumerate()
            {
                emojis = emojis.child(
                    button(("story-emoji", i), emoji)
                        .ghost()
                        .spoken(format!("Reply {emoji}"))
                        .disabled(self.busy)
                        .on_click(
                            cx.listener(move |v, _, _, cx| v.answer(emoji.to_owned(), false, cx)),
                        ),
                );
            }
            quick = Some(emojis);
            let draft = self.reply.read(cx).value();
            row = row
                .child(
                    icon_btn("story-attach", Icon::Plus, "Attach")
                        .disabled(self.busy)
                        .on_click(move |e, w, cx| {
                            crate::rich::attach_menu(target, e.position(), w, cx)
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(field(&self.reply, "Reply in chat", l)),
                )
                .child(
                    icon_btn("story-stickers", Icon::Sticker, "Stickers and GIFs")
                        .disabled(self.busy)
                        .on_click(move |e, w, cx| crate::rich::picker(target, e.position(), w, cx)),
                )
                .child(if draft.trim().is_empty() {
                    icon_btn("story-record", Icon::Mic, "Record a voice reply")
                        .disabled(self.busy)
                        .on_click(move |_, w, cx| crate::rich::record(target, w, cx))
                } else {
                    icon_btn("send-story-reply", Icon::Send, "Send reply")
                        .ink(l.p.primary)
                        .disabled(self.busy || draft.len() > MAX_REPLY)
                        .on_click(cx.listener(|v, _, _, cx| v.submit_reply(cx)))
                });
        }
        if f.likes {
            let heart = icon_btn(
                "story-heart",
                if liked {
                    Icon::HeartFilled
                } else {
                    Icon::Heart
                },
                if liked { "Unlike story" } else { "Like story" },
            )
            .on_click(cx.listener(move |v, _, _, cx| v.like(key, !liked, cx)));
            row = row.child(if liked {
                heart.ink(l.p.destructive)
            } else {
                heart
            });
        }
        panel.children(quick).child(row)
    }

    /// Alerts and hiding, for the author being watched.
    pub(super) fn author_menu(&self, author: [u8; 16], cx: &mut Context<Self>) -> IconButton {
        let alerts = self.alerts.contains(&author);
        let weak = cx.entity().downgrade();
        icon_btn("story-more", Icon::More, "Story options")
            .disabled(self.busy)
            .on_click(move |event, window, cx| {
                let entry = |label: &'static str, mode: u8| {
                    let weak = weak.clone();
                    overlay::item(label, move |_, cx| {
                        let _gone = weak.update(cx, |v, cx| v.delivery(author, mode, cx));
                    })
                };
                let items = vec![
                    entry(
                        if alerts {
                            "Turn off story alerts"
                        } else {
                            "Notify me in the app"
                        },
                        u8::from(!alerts),
                    )
                    .icon(Icon::Bell),
                    entry("Hide stories", 2).icon(Icon::EyeOff),
                ];
                overlay::menu_at_click(event, items, window, cx);
            })
    }

    /// Who liked, answered or saw one's own post: one row each.
    fn activity(&self, l: Look, cx: &mut Context<Self>) -> Div {
        let app = self.model.read(cx);
        let rows: Vec<_> = self
            .people
            .iter()
            .filter_map(|p| {
                let chat = app.chat(p.peer).filter(|c| available(c, app.me()))?;
                Some((p.clone(), chat.title.clone()))
            })
            .collect();
        let mut list = div()
            .id("story-activity")
            .w_full()
            .max_h(px(132.))
            .overflow_y_scroll();
        for (person, name) in &rows {
            let mut words = div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(name.clone()));
            for answer in &person.answers {
                words = words.child(caption(answer.clone(), l));
            }
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .child(avatar(person.peer, name, 28., l, cx))
                    .child(words)
                    .when(person.liked, |el| {
                        el.child(
                            div()
                                .id(gpui_kit::SharedString::from(format!("liked-{name}")))
                                .role(Role::Image)
                                .aria_label("Liked it")
                                .child(icon(Icon::HeartFilled, 16., l.p.destructive)),
                        )
                    }),
            );
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_1()
            .child(caption(summary(&self.people), l))
            .when(!rows.is_empty(), |el| el.child(list))
    }

    pub(super) fn preferences(&self, l: Look, cx: &mut Context<Self>) -> Div {
        let mut options = div().flex().flex_wrap().gap_2();
        for (i, (mode, label)) in [
            (3, "Story audience"),
            (2, "Close friends only"),
            (1, "Likes only"),
            (0, "No likes or replies"),
        ]
        .into_iter()
        .enumerate()
        {
            let choice = button(("story-policy", i), label)
                .small()
                .disabled(self.busy)
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.busy = true;
                    run(
                        cx,
                        move |core| async move { core.set_story_policy(mode).await },
                        move |v, result, cx| {
                            v.busy = false;
                            if result.is_ok() {
                                v.policy = mode;
                            } else {
                                toast::show("Couldn’t change story privacy", cx);
                            }
                            cx.notify();
                        },
                    );
                }));
            options = options.child(if self.policy == mode {
                choice.primary()
            } else {
                choice.outline()
            });
        }
        let app = self.model.read(cx);
        let mut contacts = div()
            .id("story-contacts")
            .max_h(px(290.))
            .overflow_y_scroll();
        for (i, chat) in app
            .chats
            .iter()
            .filter(|c| available(c, app.me()))
            .enumerate()
        {
            let author = chat.id;
            let mode = if self.hidden.contains(&author) {
                2
            } else {
                u8::from(self.alerts.contains(&author))
            };
            let mut row = div().flex().gap_1().items_center().py_1().child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(chat.title.clone()),
            );
            for (j, (value, label)) in [(0, "Show"), (1, "Notify me"), (2, "Hide")]
                .into_iter()
                .enumerate()
            {
                let action = button(("story-mode", i * 3 + j), label)
                    .small()
                    .disabled(self.busy)
                    .on_click(cx.listener(move |v, _, _, cx| v.delivery(author, value, cx)));
                row = row.child(if mode == value {
                    action.primary()
                } else {
                    action.ghost()
                });
            }
            contacts = contacts.child(row);
        }
        let close = button("story-settings-close", "Done").on_click(cx.listener(|v, _, _, cx| {
            v.managing = false;
            cx.notify();
        }));
        div().flex().flex_col().gap_3().child(title("Replies on new stories",l)).child(options)
            .child(caption("Anyone in the audience can like unless likes are off. Replies come to your chat.",l))
            .child(title("Story alerts and visibility",l))
            .child(caption("Alerts are off by default. Choose Notify me for in-app alerts. Hiding stories turns alerts off.",l))
            .child(contacts)
            .child(close)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_under_a_post_says_who_saw_and_liked_it() {
        let person = |liked, seen| StoryPerson {
            peer: [1; 16],
            liked,
            seen,
            answers: vec![],
        };
        assert!(summary(&[]).starts_with("No views yet"));
        assert_eq!(summary(&[person(false, true)]), "Seen by 1");
        assert_eq!(summary(&[person(true, false)]), "Activity · 1 like");
        assert_eq!(
            summary(&[person(true, true), person(true, true)]),
            "Seen by 2 · 2 likes"
        );
    }
}
