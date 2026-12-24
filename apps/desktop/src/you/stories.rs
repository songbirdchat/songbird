//! The desktop private story sheet. Only fetch media for the frame being opened.
use super::parts::pill;
use crate::core::model::{AppModel, image_of, model, run};
use crate::design::{
    button, caption, labelled_field, look, overlay, section_title, time::now_ms, toast,
};
use crate::rich::sound;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    App, Context, Entity, Image, ImageSource, ObjectFit, PathPromptOptions, Subscription, Window,
    div, img, prelude::*, px, rgb,
};
use songbird_session::{ChatItem, ChatKind, CoreError};
use std::{collections::BTreeSet, sync::Arc, time::Duration};

const COLORS: [u32; 12] = [
    0x393790, 0x743c9b, 0x95295d, 0x983733, 0x8c4a0a, 0x664b3b, 0x23633d, 0x196465, 0x21617f,
    0x1558a2, 0x505054, 0x111112,
];

struct Item {
    id: [u8; 16],
    author: [u8; 16],
    text: String,
    palette: usize,
    end: u64,
    mime: String,
}
struct Stories {
    model: Entity<AppModel>,
    words: Entity<InputState>,
    enabled: Option<bool>,
    busy: bool,
    frames: Vec<Item>,
    photo: Option<Arc<Image>>,
    playing: Option<sound::Player>,
    chosen: BTreeSet<[u8; 16]>,
    friends: BTreeSet<[u8; 16]>,
    palette: usize,
    viewing: Option<([u8; 16], [u8; 16])>,
    draft: Vec<u8>,
    preview: Option<Arc<Image>>,
    _watch: Vec<Subscription>,
}

fn available(c: &ChatItem, me: Option<[u8; 16]>) -> bool {
    me.is_some_and(|id| id != c.id)
        && c.kind == ChatKind::Direct
        && !c.blocked
        && !c.locked
        && !c.request
}

impl Item {
    /// Our own frames come from the account store, without a corresponding chat.
    /// This exception belongs only to the feed, never to the audience picker.
    fn label<'a>(
        &self,
        me: Option<[u8; 16]>,
        chat: Option<&'a ChatItem>,
        now: u64,
    ) -> Option<&'a str> {
        if self.end <= now {
            return None;
        }
        if self.author == me? {
            return Some("You");
        }
        chat.filter(|c| c.id == self.author && available(c, me))
            .map(|c| c.title.as_str())
    }
}

pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = model(cx);
        let words = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Write a story or caption")
                .validate(|s, _| s.len() <= 1024)
        });
        let watch = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&words, |_, _, cx| cx.notify()),
        ];
        let mut state = Stories {
            model,
            words,
            enabled: None,
            busy: false,
            frames: vec![],
            photo: None,
            playing: None,
            chosen: BTreeSet::new(),
            friends: BTreeSet::new(),
            palette: 0,
            viewing: None,
            draft: vec![],
            preview: None,
            _watch: watch,
        };
        state.refresh(cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |v, cx| v.expire(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        state
    });
    overlay::sheet_wide("Private stories", view.into(), 520., window, cx);
}
impl Stories {
    fn expire(&mut self, cx: &mut Context<Self>) {
        let now = now_ms();
        let before = self.frames.len();
        let app = self.model.read(cx);
        let me = app.account.map(|a| a.id);
        self.frames
            .retain(|f| f.label(me, app.chat(f.author), now).is_some());
        if self.frames.len() != before {
            if !self
                .frames
                .iter()
                .any(|f| self.viewing == Some((f.author, f.id)))
            {
                self.clear();
            }
            cx.notify();
        }
    }
    fn clear(&mut self) {
        self.viewing = None;
        self.playing = None;
        self.photo = None;
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        run(
            cx,
            |core| async move {
                let enabled = core.stories_enabled().await?;
                let friends = core.close_friends().await?;
                let frames = core
                    .stories()
                    .await?
                    .into_iter()
                    .map(|f| Item {
                        id: f.id,
                        author: f.author,
                        text: f.post.text,
                        palette: f.post.palette as usize,
                        end: f.expires_ms,
                        mime: f.post.media.map(|p| p.content_type).unwrap_or_default(),
                    })
                    .collect::<Vec<_>>();
                Ok::<_, CoreError>((enabled, friends, frames))
            },
            |this, result, cx| {
                this.busy = false;
                match result {
                    Ok((enabled, friends, frames)) => {
                        this.enabled = Some(enabled);
                        this.friends = friends.into_iter().collect();
                        this.frames = frames;
                    }
                    Err(_) => {
                        this.frames.clear();
                        this.enabled = None;
                        toast::show("Couldn’t load stories", cx);
                    }
                }
                this.clear();
                cx.notify();
            },
        );
    }
    fn toggle(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.busy = true;
        run(
            cx,
            move |core| async move { core.set_stories_enabled(enabled).await },
            |this, result, cx| {
                if result.is_err() {
                    toast::show("Couldn’t change Stories", cx);
                }
                this.chosen.clear();
                this.draft.clear();
                this.preview = None;
                this.refresh(cx);
            },
        );
    }
    fn choose(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose photo".into()),
        });
        cx.spawn(async move |this, cx| {
            let Some(path) = picked
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|mut p| p.pop())
            else {
                return;
            };
            let jpeg = cx
                .background_executor()
                .spawn(async move {
                    if std::fs::metadata(&path).ok()?.len() > 32_000_000 {
                        return None;
                    }
                    crate::core::picture::scene_jpeg(&std::fs::read(path).ok()?).map(|pair| pair.0)
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                if !v.busy && v.enabled == Some(true) {
                    if let Some(data) = jpeg {
                        v.preview = image_of(data.clone());
                        v.draft = data;
                    } else {
                        toast::show("Choose a photo under 32 MB", cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn play(&mut self, author: [u8; 16], id: [u8; 16], mime: &str, cx: &mut Context<Self>) {
        self.clear();
        self.viewing = Some((author, id));
        if mime.is_empty() {
            cx.notify();
            return;
        }
        if mime == "video/mp4" {
            toast::show("Open video stories on your phone", cx);
            cx.notify();
            return;
        }
        self.busy = true;
        let photo = mime == "image/jpeg";
        run(
            cx,
            move |core| async move {
                let bytes = core.story_media(author, id).await.ok()?;
                if photo {
                    let (w, h) = image::ImageReader::with_format(
                        std::io::Cursor::new(&bytes),
                        image::ImageFormat::Jpeg,
                    )
                    .into_dimensions()
                    .ok()?;
                    if w > 4096 || h > 4096 {
                        return None;
                    }
                    Some((image_of(bytes), None))
                } else {
                    Some((None, sound::decode(bytes)))
                }
            },
            move |this, result, cx| {
                this.busy = false;
                this.expire(cx);
                if this.viewing == Some((author, id)) {
                    if let Some((picture, audio)) = result {
                        this.photo = picture;
                        this.playing = audio.and_then(|clip| sound::Player::start(clip, 0.));
                    }
                    if this.photo.is_none() && this.playing.is_none() {
                        toast::show("Story media unavailable", cx);
                    }
                }
                cx.notify();
            },
        );
    }

    fn share(&mut self, cx: &mut Context<Self>) {
        let peers = self.chosen.iter().copied().collect::<Vec<_>>();
        let count = peers.len();
        let text = self.words.read(cx).value().trim().to_owned();
        let data = self.draft.clone();
        let mime = if data.is_empty() {
            String::new()
        } else {
            "image/jpeg".to_owned()
        };
        let palette = u32::try_from(self.palette).unwrap_or_default();
        self.busy = true;
        run(
            cx,
            move |core| async move { core.post_story(peers, text, palette, 0, mime, data).await },
            move |this, result, cx| {
                this.busy = false;
                match result {
                    Ok(sent) if sent > 0 => {
                        this.chosen.clear();
                        this.preview = None;
                        this.draft.clear();
                        this.refresh(cx);
                        toast::show(format!("Shared with {sent} of {count} for 24 hours"), cx);
                    }
                    _ => toast::show(
                        "Couldn’t share. Check the audience and your connection.",
                        cx,
                    ),
                }
                cx.notify();
            },
        );
    }
}

impl Render for Stories {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let ready = self.enabled == Some(true);
        let mut body=div().p_4().flex().flex_col().gap_3()
            .child(caption("Only the people you choose receive a story. Turning Stories off clears the feed on this device.",l))
            .child(button("stories-toggle",if ready {"Clear and turn off"} else {"Turn on Stories"}).ghost().disabled(self.busy||self.enabled.is_none())
                .on_click(cx.listener(move|this,_,window,cx|{
                    if ready {
                        let entity=cx.entity();
                        overlay::confirm("Clear Stories?","This clears the feed on this device.","Turn off",window,cx,move|_,cx|entity.update(cx,|this,cx|this.toggle(false,cx)));
                    } else {this.toggle(true,cx);}
                })))
            .child(button("stories-refresh","Refresh").ghost().disabled(self.busy).on_click(cx.listener(|this,_,_,cx|this.refresh(cx))));
        if !ready {
            return body;
        }
        let app = self.model.read(cx);
        let me = app.account.map(|a| a.id);
        let now = now_ms();
        let chats = app
            .chats
            .iter()
            .filter(|c| available(c, me))
            .map(|c| (c.id, c.title.clone()))
            .collect::<Vec<_>>();
        for (i, f) in self.frames.iter().enumerate().rev() {
            let (author, id) = (f.author, f.id);
            let Some(name) = f.label(me, app.chat(author), now) else {
                continue;
            };
            let mime = f.mime.clone();
            let open = self.viewing == Some((author, id));
            body = body.child(
                button(
                    ("story", i),
                    format!("{} · {}", name, if open { "Close" } else { "Open story" }),
                )
                .ghost()
                .disabled(self.busy)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if open {
                        this.clear();
                        cx.notify();
                    } else {
                        this.play(author, id, &mime, cx);
                    }
                })),
            );
            if open {
                body = body.child(frame(f.palette, &f.text, self.photo.clone()));
            }
        }
        let text = self.words.read(cx).value();
        body = body
            .child(section_title("New story", l))
            .child(frame(self.palette, &text, self.preview.clone()))
            .child(labelled_field(&self.words, "Story text", None, None, l))
            .child(
                button(
                    "story-photo",
                    if self.preview.is_some() {
                        "Remove photo"
                    } else {
                        "Add photo"
                    },
                )
                .ghost()
                .disabled(self.busy)
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.preview.take().is_some() {
                        this.draft.clear();
                        cx.notify();
                    } else {
                        this.choose(cx);
                    }
                })),
            );
        let mut swatches = div().flex().flex_wrap().gap_1();
        for (i, color) in COLORS.iter().enumerate() {
            swatches = swatches.child(pill(
                ("story-color", i),
                format!("Color {}", i + 1),
                Some(
                    div()
                        .size(px(16.))
                        .rounded_full()
                        .bg(rgb(*color))
                        .into_any_element(),
                ),
                self.palette == i,
                l,
                cx.listener(move |this, _, _, cx| {
                    this.palette = i;
                    cx.notify();
                }),
            ));
        }
        body = body.child(swatches).child(section_title("Audience", l));
        let visible: BTreeSet<_> = chats.iter().map(|(id, _)| *id).collect();
        self.chosen.retain(|id| visible.contains(id));
        let mut lists = vec![(
            "★ Favourites".to_string(),
            app.chats
                .iter()
                .filter(|c| available(c, me) && c.state.favourite)
                .map(|c| c.id)
                .collect::<BTreeSet<_>>(),
        )];
        for name in &app.settings.lists {
            let ids = app
                .chats
                .iter()
                .filter(|c| available(c, me) && c.state.lists.contains(name))
                .map(|c| c.id)
                .collect();
            lists.push((format!("▤ {name}"), ids));
        }
        let mut shortcuts = div().flex().flex_wrap().gap_2();
        for (i, (name, ids)) in lists.into_iter().enumerate() {
            if ids.is_empty() {
                continue;
            }
            let extra = ids.difference(&self.chosen).count();
            let title = if extra == 0 {
                format!("{name} ✓")
            } else {
                format!("{name} +{extra}")
            };
            shortcuts = shortcuts.child(pill(
                ("story-list", i),
                title,
                None,
                extra == 0,
                l,
                cx.listener(move |this, _, _, cx| {
                    if this.chosen.union(&ids).count() <= 64 {
                        this.chosen.extend(&ids);
                    } else {
                        toast::show("Choose up to 64 people", cx);
                    }
                    cx.notify();
                }),
            ));
        }
        body = body.child(shortcuts)
            .child(caption("Add people from chat lists, then adjust the names below. Close friends saves a private copy of your selection on this device.", l));
        let review = chats
            .iter()
            .filter(|(id, _)| self.chosen.contains(id))
            .map(|(_, name)| name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        let mut audience = div().flex().flex_wrap().gap_2();
        for (i, (id, name)) in chats.into_iter().enumerate() {
            audience = audience.child(pill(
                ("story-contact", i),
                name,
                None,
                self.chosen.contains(&id),
                l,
                cx.listener(move |this, _, _, cx| {
                    if !this.chosen.insert(id) {
                        this.chosen.remove(&id);
                    }
                    cx.notify();
                }),
            ));
        }
        let count = self.chosen.len();
        body.child(audience)
            .child(
                button("story-clear", "Clear selection")
                    .ghost()
                    .disabled(self.busy || count == 0)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.chosen.clear();
                        cx.notify();
                    })),
            )
            .child(
                button("story-close", "Select close friends")
                    .ghost()
                    .disabled(self.busy || self.friends.is_empty())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.chosen = this.friends.intersection(&visible).copied().collect();
                        cx.notify();
                    })),
            )
            .child(
                button("story-save", "Save selection as close friends")
                    .ghost()
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let peers = this.chosen.iter().copied().collect();
                        this.busy = true;
                        run(
                            cx,
                            move |core| async move { core.set_close_friends(peers).await },
                            |v: &mut Stories, r, cx| {
                                if r.is_err() {
                                    toast::show("Check your selection", cx);
                                }
                                v.refresh(cx);
                            },
                        );
                    })),
            )
            .child(
                button("story-send", format!("Share with {count} for 24 hours"))
                    .primary()
                    .disabled(
                        self.busy
                            || count == 0
                            || count > 64
                            || (text.trim().is_empty() && self.draft.is_empty()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let entity = cx.entity();
                        let selected = this.chosen.clone();
                        overlay::confirm(
                            "Share for 24 hours?",
                            &review,
                            "Share",
                            window,
                            cx,
                            move |_, cx| {
                                entity.update(cx, |this, cx| {
                                    if !this.busy
                                        && this.chosen == selected
                                        && selected.iter().all(|id| {
                                            let model = this.model.read(cx);
                                            model.chat(*id).is_some_and(|c| {
                                                available(c, model.account.map(|a| a.id))
                                            })
                                        })
                                    {
                                        this.share(cx);
                                    } else {
                                        toast::show("Check your selection again", cx);
                                    }
                                })
                            },
                        );
                    })),
            )
    }
}
fn frame(palette: usize, text: &str, photo: Option<Arc<Image>>) -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .rounded_lg()
        .min_h(px(144.))
        .p_3()
        .bg(rgb(COLORS[palette % COLORS.len()]))
        .text_color(rgb(0xffffff))
        .text_size(px(20.))
        .when_some(photo, |el, p| {
            el.child(
                img(ImageSource::Image(p))
                    .w_full()
                    .h(px(320.))
                    .object_fit(ObjectFit::Contain),
            )
        })
        .child(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn my_story_does_not_require_a_chat_with_myself() {
        let own = Item {
            id: [2; 16],
            author: [3; 16],
            text: String::new(),
            palette: 0,
            end: 100,
            mime: String::new(),
        };
        assert_eq!(own.label(Some(own.author), None, 99), Some("You"));
        assert_eq!(own.label(Some(own.author), None, 100), None);
        assert_eq!(own.label(None, None, 99), None);
        assert_eq!(own.label(Some([4; 16]), None, 99), None);
    }

    #[test]
    fn unavailable_contacts_do_not_appear_as_story_authors_or_in_the_audience() {
        use songbird_session::ChatState;
        let me = Some([5; 16]);
        let frame = Item {
            id: [2; 16],
            author: [3; 16],
            text: String::new(),
            palette: 0,
            end: 100,
            mime: String::new(),
        };
        let mut chat = ChatItem {
            id: frame.author,
            kind: ChatKind::Direct,
            left_group: false,
            title: "River".into(),
            last_ms: 0,
            preview: String::new(),
            last_mine: false,
            last_status: None,
            unread: 0,
            request: false,
            blocked: false,
            state: ChatState::default(),
            muted: false,
            locked: false,
            draft: String::new(),
            timer_secs: 0,
            verified: false,
            mentions: 0,
            last_author: String::new(),
            last_voice: false,
        };
        assert_eq!(frame.label(me, Some(&chat), 99), Some("River"));
        assert_eq!(frame.label(me, Some(&chat), 100), None);
        assert!(!available(&chat, Some(chat.id)));
        assert!(!available(&chat, None));
        for mode in 0..4 {
            chat.request = mode == 0;
            chat.locked = mode == 1;
            chat.blocked = mode == 2;
            if mode == 3 {
                chat.kind = ChatKind::Group;
            }
            assert_eq!(frame.label(me, Some(&chat), 99), None);
            assert!(!available(&chat, me));
        }
    }
}
