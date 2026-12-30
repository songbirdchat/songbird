//! The desktop private story sheet. Only fetch media for the frame being opened.
mod interactions;
mod photo;
pub(crate) mod preview;
mod refresh;
mod studio;

use self::refresh::{Load, Reader};
use crate::core::model::{AppModel, EventsMissed, model, run};
use crate::design::{overlay, time::now_ms, toast};
use crate::rich::{sound, video_editor};
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::{
    App, Context, Entity, PathPromptOptions, RenderImage, Subscription, Window, prelude::*,
};
use songbird_session::stories::{Frame, StoryPerson};
use songbird_session::{ChatItem, ChatKind, CoreError, CoreEvent, Received};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Create,
    Audience,
    Preview,
}

/// A post: its author and its id.
type PostKey = ([u8; 16], [u8; 16]);

struct Item {
    id: [u8; 16],
    author: [u8; 16],
    text: String,
    palette: usize,
    font: usize,
    end: u64,
    mime: String,
    likes: bool,
    replies: bool,
    liked: bool,
    seen: bool,
}
struct Stories {
    model: Entity<AppModel>,
    focus: gpui_kit::FocusHandle,
    words: Entity<TextareaState>,
    search: Entity<InputState>,
    reply: Entity<InputState>,
    clear_reply: bool,
    /// The heart follows the last click: what is still being sent, by post.
    likes: BTreeMap<PostKey, bool>,
    people: Vec<StoryPerson>,
    /// Likes on this account's posts that came since they were last looked at.
    new_likes: u32,
    managing: bool,
    policy: u8,
    alerts: BTreeSet<[u8; 16]>,
    hidden: BTreeSet<[u8; 16]>,
    step: Step,
    reset: bool,
    receipt_pending: bool,
    original: Arc<Vec<u8>>,
    stamp: Option<(usize, usize)>,
    framing: photo::Framing,
    enabled: Option<bool>,
    busy: bool,
    reader: Reader,
    frames: Vec<Item>,
    photo: Option<Arc<RenderImage>>,
    playing: Option<sound::Player>,
    video_editor: Option<Entity<video_editor::Editor>>,
    motion: Option<Entity<video_editor::Motion>>,
    motion_watch: Option<Subscription>,
    video_draft: bool,
    chosen: BTreeSet<[u8; 16]>,
    friends: BTreeSet<[u8; 16]>,
    palette: usize,
    font: usize,
    viewing: Option<PostKey>,
    /// The post to open once the feed is here.
    wanted: Option<PostKey>,
    draft: Arc<Vec<u8>>,
    preview: Option<Arc<RenderImage>>,
    _watch: Vec<Subscription>,
}

fn available(c: &ChatItem, me: Option<[u8; 16]>) -> bool {
    me.is_some_and(|id| id != c.id)
        && c.kind == ChatKind::Direct
        && !c.blocked
        && !c.locked
        && !c.request
}

impl From<Frame> for Item {
    fn from(f: Frame) -> Self {
        Self {
            id: f.id,
            author: f.author,
            likes: f.post.allow_likes,
            replies: f.post.allow_replies,
            liked: f.liked,
            seen: f.seen,
            text: f.post.text,
            palette: f.post.palette as usize,
            font: f.post.font as usize,
            end: f.expires_ms,
            mime: f.post.media.map(|p| p.content_type).unwrap_or_default(),
        }
    }
}

impl Item {
    fn reportable(&self, me: Option<[u8; 16]>, media_ready: bool) -> bool {
        me.is_some_and(|id| id != self.author) && (self.mime.is_empty() || media_ready)
    }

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
    open_on(None, window, cx);
}

/// Opens the stories, on the post `wanted` if it is still up.
pub(crate) fn open_on(wanted: Option<PostKey>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx: &mut Context<Stories>| {
        cx.on_release(|this, cx| {
            if let Some((author, id)) = this.viewing {
                crate::rich::cancel_story_recording(author, id, cx);
            }
        })
        .detach();
        let model = model(cx);
        let words = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 4)
                .placeholder("Write a story or caption")
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Find someone"));
        let reply = cx.new(|cx| InputState::new(window, cx).placeholder("Reply in chat…"));
        let watch = vec![
            cx.observe(&reply, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |v, window, cx| {
                if !window.is_window_active()
                    && let Some(motion) = &v.motion
                {
                    motion.update(cx, |m, cx| m.pause(cx));
                }
                cx.notify();
            }),
            cx.observe(&search, |_, _, cx| cx.notify()),
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe(&model, |v, _, event: &CoreEvent, cx| {
                if matches!(event, CoreEvent::Received(Received::StoriesChanged)) {
                    v.reload(Load::Feed, cx);
                    v.load_activity(cx);
                }
            }),
            cx.subscribe(&model, |v, _, _: &EventsMissed, cx| {
                v.reload(Load::Feed, cx)
            }),
            cx.observe(&words, |v, _, cx| {
                v.align_crop(cx);
                cx.notify();
            }),
        ];
        let mut state = Stories {
            model,
            focus: cx.focus_handle(),
            words,
            search,
            reply,
            clear_reply: false,
            likes: BTreeMap::new(),
            people: vec![],
            new_likes: 0,
            managing: false,
            policy: 0,
            alerts: BTreeSet::new(),
            hidden: BTreeSet::new(),
            step: Step::Create,
            reset: false,
            receipt_pending: false,
            original: Arc::default(),
            stamp: None,
            framing: photo::Framing::Fit,
            enabled: None,
            busy: false,
            reader: Reader::default(),
            frames: vec![],
            photo: None,
            playing: None,
            video_editor: None,
            motion: None,
            motion_watch: None,
            video_draft: false,
            chosen: BTreeSet::new(),
            friends: BTreeSet::new(),
            palette: 0,
            font: 0,
            viewing: None,
            wanted,
            draft: Arc::default(),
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
    let focus = view.read(cx).focus.clone();
    overlay::sheet_wide("Private stories", view.into(), 800., window, cx);
    window.focus(&focus, cx);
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
            if refresh::removed(self.viewing, &self.frames) {
                self.clear(cx);
            }
            cx.notify();
        }
    }
    fn clear(&mut self, cx: &mut gpui_kit::App) {
        if let Some((author, id)) = self.viewing {
            crate::rich::cancel_story_recording(author, id, cx);
        }
        self.viewing = None;
        self.clear_reply = true;
        self.people.clear();
        self.receipt_pending = false;
        self.playing = None;
        self.motion = None;
        self.motion_watch = None;
        self.photo = None;
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        self.reload(Load::Full, cx);
    }

    fn reload(&mut self, kind: Load, cx: &mut Context<Self>) {
        if !self.reader.start(kind) {
            return;
        }
        run(
            cx,
            move |core| async move {
                let settings = match kind {
                    Load::Feed => None,
                    Load::Full => Some((
                        core.stories_enabled().await?,
                        core.close_friends().await?,
                        core.story_policy().await?,
                        core.story_contacts(1).await?,
                        core.story_contacts(2).await?,
                    )),
                };
                let frames = core
                    .stories()
                    .await?
                    .into_iter()
                    .map(Item::from)
                    .collect::<Vec<_>>();
                let new_likes = core.new_story_likes().await?;
                Ok::<_, CoreError>((settings, frames, new_likes))
            },
            move |this, result, cx| {
                if let Some(next) = this.reader.finish() {
                    this.reload(next, cx);
                    return;
                }
                // A background read must never unlock another action in flight.
                if kind == Load::Full {
                    this.busy = false;
                }
                match result {
                    Ok((settings, frames, new_likes)) => {
                        if let Some((enabled, friends, policy, alerts, hidden)) = settings {
                            this.policy = policy;
                            this.alerts = alerts.into_iter().collect();
                            this.hidden = hidden.into_iter().collect();
                            this.enabled = Some(enabled);
                            this.friends = friends.into_iter().collect();
                        }
                        this.new_likes = new_likes;
                        this.frames = frames;
                        for f in &mut this.frames {
                            if let Some(liked) = this.likes.get(&(f.author, f.id)) {
                                f.liked = *liked;
                            }
                        }
                        if refresh::removed(this.viewing, &this.frames) {
                            this.clear(cx);
                        }
                        if let Some((author, id)) = this.wanted.take()
                            && let Some(f) = this
                                .frames
                                .iter()
                                .find(|f| (f.author, f.id) == (author, id))
                        {
                            let mime = f.mime.clone();
                            this.play(author, id, &mime, cx);
                        }
                    }
                    Err(_) => {
                        this.frames.clear();
                        this.clear(cx);
                        if kind == Load::Full {
                            this.enabled = None;
                        }
                        toast::show("Couldn’t load stories", cx);
                    }
                }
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
                    this.busy = false;
                    toast::show("Couldn’t change Stories", cx);
                    cx.notify();
                    return;
                }
                this.reset = true;
                this.refresh(cx);
            },
        );
    }
    fn remove_media(&mut self) {
        self.video_draft = false;
        self.original = Arc::default();
        self.draft = Arc::default();
        self.stamp = None;
        self.framing = photo::Framing::Fit;
        self.preview = None;
    }

    fn align_crop(&mut self, cx: &mut Context<Self>) {
        if self.framing != photo::Framing::Fit {
            let target = photo::Framing::fill(&self.words.read(cx).value());
            if target != self.framing {
                self.decorate(target, self.stamp, cx);
            }
        }
    }

    fn decorate(
        &mut self,
        framing: photo::Framing,
        stamp: Option<(usize, usize)>,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.original.is_empty() {
            return;
        }
        self.busy = true;
        cx.notify();
        let data = self.original.clone();
        let task = cx.background_executor().spawn(async move {
            let bytes = if framing == photo::Framing::Fit && stamp.is_none() {
                data
            } else {
                Arc::new(photo::compose(&data, framing, stamp)?)
            };
            let preview = photo::texture(&bytes)?;
            Some((bytes, preview))
        });
        cx.spawn(async move |this, cx| {
            let edited = task.await;
            let _gone = this.update(cx, |v, cx| {
                v.busy = false;
                if let Some((bytes, preview)) = edited {
                    v.stamp = stamp;
                    v.framing = framing;
                    v.draft = bytes;
                    v.preview = Some(preview);
                    v.align_crop(cx);
                } else {
                    toast::show("Couldn’t update the photo", cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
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
                let _gone = this.update(cx, |v, cx| {
                    v.busy = false;
                    cx.notify();
                });
                return;
            };
            let jpeg = cx
                .background_executor()
                .spawn(async move {
                    let metadata = std::fs::metadata(&path).ok()?;
                    if !metadata.is_file() || metadata.len() > 32_000_000 {
                        return None;
                    }
                    let (data, _) = crate::core::picture::scene_jpeg(&std::fs::read(path).ok()?)?;
                    let preview = photo::texture(&data)?;
                    Some((Arc::new(data), preview))
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                if v.enabled == Some(true) {
                    if let Some((data, preview)) = jpeg {
                        v.video_draft = false;
                        v.preview = Some(preview);
                        v.original = data.clone();
                        v.stamp = None;
                        v.framing = photo::Framing::Fit;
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
    fn choose_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose MP4 or MOV".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let path = paths
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|mut paths| paths.pop());
            let bytes = if let Some(path) = path {
                Some(
                    cx.background_executor()
                        .spawn(async move { crate::rich::video::load_video(&path) })
                        .await,
                )
            } else {
                None
            };
            let _gone = this.update_in(cx, |v, window, cx| {
                v.busy = false;
                if v.enabled == Some(true) && !crate::lock::is_locked(cx) {
                    match bytes {
                        Some(Some(data)) => v.edit_video(data, window, cx),
                        Some(None) => toast::show("Choose a video up to 100 MB", cx),
                        None => {}
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn edit_video(&mut self, source: Arc<Vec<u8>>, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let editor = video_editor::editor(
            source,
            true,
            16 << 20,
            window,
            cx,
            move |result, window, cx| {
                let _gone = weak.update(cx, |v, cx| {
                    v.video_editor = None;
                    window.focus(&v.focus, cx);
                    cx.notify();
                    let Some((bytes, poster)) = result else {
                        return;
                    };
                    // Keep the existing photo or video until both export and
                    // cover decoding succeed. The caption and list stay intact.
                    v.busy = true;
                    let task = cx
                        .background_executor()
                        .spawn(async move { photo::texture(&poster) });
                    cx.spawn(async move |this, cx| {
                        let preview = task.await;
                        let _gone = this.update(cx, |v, cx| {
                            v.busy = false;
                            if let Some(frame) = preview {
                                v.remove_media();
                                v.draft = Arc::new(bytes);
                                v.video_draft = true;
                                v.preview = Some(frame);
                            } else {
                                toast::show("Couldn’t open this video cover", cx);
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                });
            },
        );
        self.video_editor = Some(editor);
        cx.notify();
    }

    fn play(&mut self, author: [u8; 16], id: [u8; 16], mime: &str, cx: &mut Context<Self>) {
        self.clear(cx);
        self.viewing = Some((author, id));
        self.load_activity(cx);
        self.receipt_pending = true;
        if mime.is_empty() {
            cx.notify();
            return;
        }
        let video = mime == "video/mp4";
        self.busy = true;
        let photo = mime == "image/jpeg";
        let mime = mime.to_owned();
        run(
            cx,
            move |core| async move {
                let bytes = core.story_media(author, id).await.ok()?;
                if video || photo {
                    let (keeper, media) = (Arc::clone(&core), bytes.clone());
                    core.spawn(async move {
                        preview::keep(&keeper, (author, id), mime, media).await;
                    });
                }
                if video {
                    let motion =
                        tokio::task::spawn_blocking(move || video_editor::Motion::story(bytes))
                            .await
                            .ok()??;
                    Some((None, None, Some(motion)))
                } else if photo {
                    let picture = tokio::task::spawn_blocking(move || photo::texture(&bytes))
                        .await
                        .ok()??;
                    Some((Some(picture), None, None))
                } else {
                    Some((None, sound::decode(bytes), None))
                }
            },
            move |this, result, cx| {
                this.busy = false;
                this.expire(cx);
                if this.viewing == Some((author, id)) {
                    if let Some((picture, audio, motion)) = result {
                        if let Some(motion) = motion {
                            let motion = cx.new(|_| motion);
                            this.motion_watch = Some(cx.observe(&motion, |_, _, cx| cx.notify()));
                            this.motion = Some(motion);
                        }
                        this.photo = picture;
                        this.playing = audio.and_then(|clip| sound::Player::start(clip, 0.));
                    }
                    if this.motion.is_none() && this.photo.is_none() && this.playing.is_none() {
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
        } else if self.video_draft {
            "video/mp4".to_owned()
        } else {
            "image/jpeg".to_owned()
        };
        let palette = u32::try_from(self.palette).unwrap_or_default();
        let font = u32::try_from(self.font).unwrap_or_default();
        self.busy = true;
        run(
            cx,
            move |core| async move {
                core.post_story(peers, text, palette, font, mime, Arc::unwrap_or_clone(data))
                    .await
            },
            move |this, result, cx| {
                this.busy = false;
                match result {
                    Ok(sent) if sent > 0 => {
                        this.reset = true;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_visible_peers_ready_story_can_be_reported() {
        let me = Some([5; 16]);
        let mut frame = Item {
            id: [2; 16],
            author: [3; 16],
            text: String::new(),
            palette: 0,
            font: 0,
            end: 100,
            mime: String::new(),
            likes: false,
            replies: false,
            liked: false,
            seen: false,
        };
        assert!(frame.reportable(me, false));
        assert!(!frame.reportable(None, false));
        assert!(!frame.reportable(Some(frame.author), false));
        frame.mime = "image/jpeg".into();
        assert!(!frame.reportable(me, false));
        assert!(frame.reportable(me, true));
        frame.mime = "video/mp4".into();
        assert!(!frame.reportable(me, false));
    }

    #[test]
    fn my_story_does_not_require_a_chat_with_myself() {
        let own = Item {
            id: [2; 16],
            author: [3; 16],
            text: String::new(),
            palette: 0,
            font: 0,
            end: 100,
            mime: String::new(),
            likes: false,
            replies: false,
            liked: false,
            seen: false,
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
            font: 0,
            end: 100,
            mime: String::new(),
            likes: false,
            replies: false,
            liked: false,
            seen: false,
        };
        let mut chat = ChatItem {
            id: frame.author,
            kind: ChatKind::Direct,
            left_group: false,
            missed: false,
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
