//! Private responses are scoped to one live frame. Drafts never follow navigation.
use super::{Item, Stories, available};
use crate::core::model::run;
use crate::design::{
    Icon, Look, avatar::avatar, button, c, caption, field, icon, icon_btn, title, toast,
};
use gpui_kit::{Context, Div, Role, div, prelude::*, px};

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
        let mut face = div()
            .id("story-avatar")
            .relative()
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
            .aria_label(if own.is_some() {
                "Your story"
            } else {
                "Add story"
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
        face = face.child(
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
        div()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .child(face)
            .child(caption("Your story", l))
    }

    pub(super) fn load_responses(&mut self, cx: &mut Context<Self>) {
        let Some((author, id)) = self.viewing else {
            return;
        };
        if Some(author) != self.model.read(cx).me() {
            return;
        }
        run(
            cx,
            move |core| async move { core.story_responses(id).await },
            move |v, result, cx| {
                if v.viewing == Some((author, id)) {
                    v.responses = result.unwrap_or_default();
                    cx.notify();
                }
            },
        );
    }

    fn reply_limit(&self) -> usize {
        if self.reply_in_chat { 32_768 } else { 1024 }
    }

    pub(super) fn submit_reply(&mut self, cx: &mut Context<Self>) {
        let text = self.reply.read(cx).value().trim().to_owned();
        if !text.is_empty() && text.len() <= self.reply_limit() {
            self.respond(None, text, true, cx);
        }
    }

    fn respond(&mut self, like: Option<bool>, text: String, typed: bool, cx: &mut Context<Self>) {
        let Some((author, id)) = self.viewing else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let original = text.clone();
        let in_chat = self.reply_in_chat && typed;
        run(
            cx,
            move |core| async move {
                if in_chat {
                    core.send_text(
                        songbird_session::SendTarget::Story { author, id },
                        text,
                        None,
                    )
                    .await
                    .map(|_| ())
                } else {
                    core.respond_story(author, id, like, text).await
                }
            },
            move |v, result, cx| {
                v.busy = false;
                if result.is_err() {
                    toast::show(
                        "Couldn’t send. Check that the story is still available.",
                        cx,
                    );
                } else if let Some(liked) = like {
                    if let Some(f) = v
                        .frames
                        .iter_mut()
                        .find(|f| f.id == id && f.author == author)
                    {
                        f.liked = liked;
                    }
                } else {
                    if typed
                        && v.viewing == Some((author, id))
                        && v.reply.read(cx).value().trim() == original
                    {
                        v.clear_reply = true;
                    }
                    toast::show(
                        if in_chat {
                            "Reply added to chat"
                        } else {
                            "Reply sent"
                        },
                        cx,
                    );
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
        let mut panel = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .w_full()
            .max_w(px(454.));
        if mine {
            let app = self.model.read(cx);
            let mut list = div()
                .id("story-responses")
                .w_full()
                .max_h(px(112.))
                .overflow_y_scroll();
            for (peer, text) in &self.responses {
                if let Some(chat) = app.chat(*peer).filter(|c| available(c, app.me())) {
                    let body = if text.is_empty() {
                        "❤️ Liked your story"
                    } else {
                        text
                    };
                    list = list.child(
                        div()
                            .py_1()
                            .child(caption(chat.title.clone(), l))
                            .child(body.to_owned()),
                    );
                }
            }
            return panel
                .child(caption(
                    "Private replies and likes · Visible until expiry",
                    l,
                ))
                .child(list);
        }
        let author = f.author;
        let liked = f.liked;
        let alerts = self.alerts.contains(&author);
        let mut row = div().w_full().flex().items_center().gap_2();
        if f.replies {
            let target = songbird_session::SendTarget::Story { author, id: f.id };
            if let Some(recorder) = crate::rich::recorder(target, window, cx) {
                return panel
                    .child(caption("Voice reply · Sent in chat", l))
                    .child(recorder);
            }
            let mut tabs = div().flex().gap_1();
            for (key, label, in_chat) in [
                ("story-quick", "Quick reply", false),
                ("story-chat", "Send in chat", true),
            ] {
                let tab = button(key, label)
                    .small()
                    .disabled(self.busy)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.reply_in_chat = in_chat;
                        cx.notify();
                    }));
                tabs = tabs.child(if in_chat == self.reply_in_chat {
                    tab.primary()
                } else {
                    tab.ghost()
                });
            }
            panel = panel.child(tabs);
            if self.reply_in_chat {
                let tools = div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .items_center()
                    .gap_1()
                    .child(
                        button("story-attach", "Attach")
                            .small()
                            .ghost()
                            .icon(Icon::Plus)
                            .disabled(self.busy)
                            .on_click(move |e, w, cx| {
                                crate::rich::attach_menu(target, e.position(), w, cx)
                            }),
                    )
                    .child(
                        button("story-stickers", "Stickers & GIFs")
                            .small()
                            .ghost()
                            .icon(Icon::Sticker)
                            .disabled(self.busy)
                            .on_click(move |e, w, cx| {
                                crate::rich::picker(target, e.position(), w, cx)
                            }),
                    )
                    .child(
                        button("story-record", "Voice")
                            .small()
                            .ghost()
                            .icon(Icon::Mic)
                            .disabled(self.busy)
                            .on_click(move |_, w, cx| crate::rich::record(target, w, cx)),
                    );
                panel = panel
                    .child(tools)
                    .child(caption("Sent in chat with your usual message timer.", l));
            } else {
                let mut emojis = div().flex().flex_wrap().justify_center().gap_1();
                for (i, emoji) in ["😍", "😂", "😮", "😢", "🙏", "👏", "🎉", "💯"]
                    .into_iter()
                    .enumerate()
                {
                    emojis = emojis.child(
                        button(("story-emoji", i), emoji)
                            .ghost()
                            .spoken(format!("Reply {emoji}"))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.respond(None, emoji.to_owned(), false, cx)
                            })),
                    );
                }
                panel = panel.child(emojis).child(caption(
                    "Only the author sees this. Expires with the story.",
                    l,
                ));
            }
            let draft = self.reply.read(cx).value();
            row = row
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(field(&self.reply, "Reply privately", l)),
                )
                .child(
                    icon_btn("send-story-reply", Icon::Send, "Send reply")
                        .disabled(
                            self.busy
                                || draft.trim().is_empty()
                                || draft.len() > self.reply_limit(),
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.submit_reply(cx))),
                );
        }
        if f.likes {
            let heart = button("story-heart", if liked { "Liked" } else { "Like" })
                .small()
                .icon(Icon::Heart)
                .spoken(if liked { "Unlike story" } else { "Like story" })
                .disabled(self.busy)
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.respond(Some(!liked), String::new(), false, cx)
                }));
            row = row.child(if liked {
                heart.primary()
            } else {
                heart.outline()
            });
        }
        panel.child(row).child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    button(
                        "notify-author",
                        if alerts {
                            "Turn off alerts"
                        } else {
                            "Notify me in the app"
                        },
                    )
                    .small()
                    .ghost()
                    .icon(Icon::Bell)
                    .disabled(self.busy)
                    .on_click(
                        cx.listener(move |v, _, _, cx| v.delivery(author, u8::from(!alerts), cx)),
                    ),
                )
                .child(
                    button("hide-author", "Hide stories")
                        .small()
                        .ghost()
                        .icon(Icon::EyeOff)
                        .disabled(self.busy)
                        .on_click(cx.listener(move |v, _, _, cx| v.delivery(author, 2, cx))),
                ),
        )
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
            .child(caption("Anyone in the audience can like unless likes are off. Quick replies expire with the post. Chat replies use your chat timer.",l))
            .child(title("Story alerts and visibility",l))
            .child(caption("Alerts are off by default. Choose Notify me for in-app alerts. Hiding stories turns alerts off.",l))
            .child(contacts)
            .child(close)
    }
}
