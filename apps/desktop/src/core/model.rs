//! The core, as the screens see it.
//!
//! The core runs on its own threads and publishes what the screens show as observables and
//! events. [`AppModel`] mirrors the ones every screen needs on GPUI's main thread, so a view
//! reads them like any other state and is drawn again when they change. A screen with state
//! of its own (a conversation, a settings page) follows the core's observable itself with
//! [`follow`], and calls the core with [`run`] or [`send`]: the call runs on the core's
//! threads and its answer comes back to the view on the main thread.
//!
//! Nothing here is a copy of the core's logic: the app keeps no second truth.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, Image, ImageFormat};
use songbird_session::{
    Account, CallState, Changes, ChatItem, Core, CoreError, CoreEvent, Entitlement, Lifecycle,
    Link, LiveElsewhere, MyProfile, SavedContact, Seen, Settings,
};

use super::media::LiveKitMedia;

/// The running core and its call media, reachable from every view.
struct Shared {
    core: Arc<Core>,
    media: Arc<LiveKitMedia>,
    model: Entity<AppModel>,
}

impl Global for Shared {}

/// The core.
#[must_use]
pub fn core(cx: &App) -> Arc<Core> {
    Arc::clone(&cx.global::<Shared>().core)
}

/// The call media the core joins rooms with: the camera's frames go in and the others' come
/// out through it.
#[must_use]
pub fn media(cx: &App) -> Arc<LiveKitMedia> {
    Arc::clone(&cx.global::<Shared>().media)
}

/// The mirrored state every screen reads.
#[must_use]
pub fn model(cx: &App) -> Entity<AppModel> {
    cx.global::<Shared>().model.clone()
}

/// A person's photo, as far as this device knows.
#[derive(Clone)]
enum Photo {
    /// Asked for; not here yet.
    Loading,
    /// They have none, or haven't shared it.
    None,
    /// The fetch failed (offline, most likely): asked again once [`PHOTO_AGAIN`] has passed,
    /// not on every draw.
    Failed(std::time::Instant),
    /// The picture.
    Some(Arc<Image>),
}

/// How long after a failed fetch a photo is asked for again.
const PHOTO_AGAIN: std::time::Duration = std::time::Duration::from_secs(30);

/// What every screen reads: the core's state, mirrored on the main thread.
pub struct AppModel {
    /// Whether the core is running.
    pub lifecycle: Lifecycle,
    /// This device's account, once linked.
    pub account: Option<Account>,
    /// The connection to the server.
    pub link: Link,
    /// The chat list, pinned first, then most recent.
    pub chats: Vec<ChatItem>,
    /// The synced settings.
    pub settings: Settings,
    /// This account's profile.
    pub profile: MyProfile,
    /// The plan and what it allows.
    pub plan: Entitlement,
    /// The call going on, if any.
    pub call: Option<CallState>,
    /// A call going on on another of this account's devices, which this one may carry on
    pub elsewhere: Option<LiveElsewhere>,
    /// The saved contacts.
    pub contacts: Vec<SavedContact>,
    /// Who is online or was last seen when.
    pub presence: HashMap<[u8; 16], Seen>,
    photos: HashMap<[u8; 16], Photo>,
}

impl EventEmitter<CoreEvent> for AppModel {}

/// A lagging receiver must re-read data that has no persistent observable.
pub(crate) struct EventsMissed;
impl EventEmitter<EventsMissed> for AppModel {}

impl AppModel {
    fn new(core: &Arc<Core>, cx: &mut Context<Self>) -> Self {
        follow(cx, core.lifecycle().changes(), |this, v, _| {
            this.lifecycle = v
        });
        follow(cx, core.account().changes(), |this, v, cx| {
            // Another account's photos are never shown under this one.
            if this.account.map(|a| a.id) != v.map(|a| a.id) {
                for (_, photo) in this.photos.drain() {
                    if let Photo::Some(image) = photo {
                        release_image(image, cx);
                    }
                }
            }
            this.account = v;
        });
        follow(cx, core.link().changes(), |this, v, _| this.link = v);
        follow(cx, core.chats().changes(), |this, v, _| this.chats = v);
        follow(cx, core.settings().changes(), |this, v, _| {
            this.settings = v
        });
        follow(cx, core.profile().changes(), |this, v, cx| {
            // This account's own photo follows its profile.
            if this.profile.avatar != v.avatar
                && let Some(me) = this.account
            {
                this.drop_photo(me.id, cx);
            }
            this.profile = v;
        });
        follow(cx, core.plan().changes(), |this, v, _| this.plan = v);
        follow(cx, core.call().changes(), |this, v, cx| {
            // A sticker's sound never plays during a call.
            if v.is_some() && this.call.is_none() {
                crate::rich::stop_sticker_sound(cx);
            }
            this.call = v;
        });
        follow(cx, core.live_elsewhere().changes(), |this, v, _| {
            this.elsewhere = v
        });
        follow(cx, core.contacts().changes(), |this, v, _| {
            this.contacts = v
        });
        follow(cx, core.contact_presence().changes(), |this, v, _| {
            this.presence = v
        });

        let mut events = core.events();
        cx.spawn(async move |this, cx| {
            use tokio::sync::broadcast::error::RecvError;
            loop {
                match events.recv().await {
                    Ok(event) => {
                        let alive = this.update(cx, |this, cx| {
                            this.heard(&event, cx);
                            cx.emit(event);
                        });
                        if alive.is_err() {
                            break;
                        }
                    }
                    Err(RecvError::Lagged(_)) => {
                        if this.update(cx, |_, cx| cx.emit(EventsMissed)).is_err() {
                            break;
                        }
                    }
                    Err(RecvError::Closed) => break,
                }
            }
        })
        .detach();

        Self {
            lifecycle: core.lifecycle().get(),
            account: core.account().get(),
            link: core.link().get(),
            chats: core.chats().get(),
            settings: core.settings().get(),
            profile: core.profile().get(),
            plan: core.plan().get(),
            call: core.call().get(),
            elsewhere: core.live_elsewhere().get(),
            contacts: core.contacts().get(),
            presence: core.contact_presence().get(),
            photos: HashMap::new(),
        }
    }

    /// What an event changes in what this model keeps.
    fn heard(&mut self, event: &CoreEvent, cx: &mut App) {
        use songbird_session::Received;
        match event {
            // The lock reads this model, so the alerts wait until this update is over.
            CoreEvent::Received(Received::StoriesChanged) => {
                let me = self.me();
                cx.defer(move |cx| {
                    crate::you::stories::preview::refresh(cx);
                    story_alerts(me, cx);
                });
            }
            CoreEvent::Received(Received::ProfileChanged { account, .. }) => {
                self.drop_photo(*account, cx);
            }
            // A group's photo may be what changed.
            CoreEvent::Received(Received::GroupUpdated { group, .. }) => {
                self.drop_photo(*group, cx);
            }
            _ => {}
        }
    }

    /// This account's id, once linked.
    #[must_use]
    pub fn me(&self) -> Option<[u8; 16]> {
        self.account.map(|a| a.id)
    }

    /// The chat `id` in the list.
    #[must_use]
    pub fn chat(&self, id: [u8; 16]) -> Option<&ChatItem> {
        self.chats.iter().find(|c| c.id == id)
    }

    /// Unread messages across the chats that count: not muted, not archived, not a request.
    #[must_use]
    pub fn total_unread(&self) -> u32 {
        self.chats
            .iter()
            .filter(|c| !c.muted && !c.state.archived && !c.request && !c.blocked)
            .map(|c| c.unread)
            .sum()
    }

    /// The photo of account or group `id`, if it has one and it is here. The first ask starts
    /// the fetch; the views that read the model are drawn again when it lands.
    pub fn photo(&mut self, id: [u8; 16], cx: &mut Context<Self>) -> Option<Arc<Image>> {
        match self.photos.get(&id) {
            Some(Photo::Some(image)) => return Some(Arc::clone(image)),
            Some(Photo::Loading | Photo::None) => return None,
            Some(Photo::Failed(at)) if at.elapsed() < PHOTO_AGAIN => return None,
            Some(Photo::Failed(_)) | None => {}
        }
        self.photos.insert(id, Photo::Loading);
        // A group keeps its photo in its own encrypted state, not in a profile.
        let group = self
            .chat(id)
            .is_some_and(|c| c.kind != songbird_session::ChatKind::Direct);
        run(
            cx,
            move |core| async move {
                if group {
                    core.group_photo(id).await
                } else {
                    core.avatar(id).await
                }
            },
            move |this, bytes, cx| {
                let photo = match bytes {
                    Ok(Some(bytes)) => image_of(bytes).map_or(Photo::None, Photo::Some),
                    Ok(None) => Photo::None,
                    // Asked again a little later (offline now, online later).
                    Err(_) => Photo::Failed(std::time::Instant::now()),
                };
                if let Some(Photo::Some(old)) = this.photos.insert(id, photo) {
                    release_image(old, cx);
                }
                cx.notify();
            },
        );
        None
    }

    /// Forgets the photo kept for `id`, so the next ask fetches it again.
    pub fn forget_photo(&mut self, id: [u8; 16], cx: &mut Context<Self>) {
        self.drop_photo(id, cx);
        cx.notify();
    }

    /// Drops the photo kept for `id`, its decoded picture with it.
    fn drop_photo(&mut self, id: [u8; 16], cx: &mut App) {
        if let Some(Photo::Some(image)) = self.photos.remove(&id) {
            release_image(image, cx);
        }
    }
}

/// Says who posted, for the people whose story alerts are on. While the app is locked the
/// alerts stay with the core.
fn story_alerts(me: Option<[u8; 16]>, cx: &mut App) {
    if crate::lock::is_locked(cx) {
        return;
    }
    send(
        cx,
        |core| async move { core.take_story_alerts().await },
        move |result, cx| {
            let Ok(authors) = result else { return };
            if authors.is_empty() || crate::lock::is_locked(cx) {
                return;
            }
            let app = model(cx);
            let app = app.read(cx);
            if app.me() != me {
                return;
            }
            let names: Vec<_> = authors
                .iter()
                .filter_map(|id| app.chat(*id))
                .filter(|c| !c.locked && !c.blocked && !c.request)
                .map(|c| c.title.clone())
                .collect();
            let message = match names.as_slice() {
                [] => return,
                [name] => format!("{name} posted a story"),
                _ => format!("{} people posted stories", names.len()),
            };
            crate::design::toast::show(message, cx);
        },
    );
}

/// Lets go of a picture GPUI decoded for drawing: its frames leave the asset cache and its
/// textures the atlas. GPUI keeps both for as long as the app runs otherwise, so a picture no
/// longer kept here (an avatar replaced, a GIF scrolled out of the cache, a search's stills)
/// is released through this. Done once the frame being drawn is over.
pub fn release_image(image: Arc<Image>, cx: &mut App) {
    cx.defer(move |cx| {
        if let Some(window) = cx.windows().into_iter().next() {
            let image = Arc::clone(&image);
            let _gone = window.update(cx, |_, window, cx| {
                if let Some(frames) = Arc::clone(&image).get_render_image(window, cx) {
                    cx.drop_image(frames, Some(window));
                }
            });
        }
        image.remove_asset(cx);
    });
}

/// Encoded picture bytes as an image GPUI draws, by their first bytes.
#[must_use]
pub fn image_of(bytes: Vec<u8>) -> Option<Arc<Image>> {
    let format = match bytes.as_slice() {
        [0xFF, 0xD8, ..] => ImageFormat::Jpeg,
        [0x89, b'P', b'N', b'G', ..] => ImageFormat::Png,
        [b'G', b'I', b'F', ..] => ImageFormat::Gif,
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => ImageFormat::Webp,
        _ => return None,
    };
    Some(Arc::new(Image::from_bytes(format, bytes)))
}

/// Starts the app's state over a running core. Call once, at start-up.
pub fn install(core: Arc<Core>, media: Arc<LiveKitMedia>, cx: &mut App) {
    let model = cx.new(|cx| AppModel::new(&core, cx));
    cx.set_global(Shared { core, media, model });
}

/// Feeds every value of a core observable to the view, on the main thread, and draws the view
/// again. The first value is the current one. Ends when the view or the core is gone.
pub fn follow<V: 'static, T: Clone + 'static>(
    cx: &mut Context<V>,
    mut changes: Changes<T>,
    mut apply: impl FnMut(&mut V, T, &mut Context<V>) + 'static,
) {
    cx.spawn(async move |this, cx| {
        while let Some(value) = changes.next().await {
            let alive = this.update(cx, |this, cx| {
                apply(this, value, cx);
                cx.notify();
            });
            if alive.is_err() {
                break;
            }
        }
    })
    .detach();
}

/// Runs a call to the core on the core's threads and hands its answer to the view on the main
/// thread. Nothing blocks the window while the core works.
pub fn run<V, R, Fut>(
    cx: &mut Context<V>,
    work: impl FnOnce(Arc<Core>) -> Fut + Send + 'static,
    done: impl FnOnce(&mut V, R, &mut Context<V>) + 'static,
) where
    V: 'static,
    R: Send + 'static,
    Fut: Future<Output = R> + Send + 'static,
{
    let core = core(cx);
    let task = core.spawn(work(Arc::clone(&core)));
    cx.spawn(async move |this, cx| {
        // The task ends early only when the core stops, and then nothing is left to show.
        if let Ok(answer) = task.await {
            let _gone = this.update(cx, |this, cx| done(this, answer, cx));
        }
    })
    .detach();
}

/// Runs a call to the core whose answer no view waits for; `done` gets it on the main thread
/// (to say what went wrong, or to move on).
pub fn send<R, Fut>(
    cx: &mut App,
    work: impl FnOnce(Arc<Core>) -> Fut + Send + 'static,
    done: impl FnOnce(R, &mut App) + 'static,
) where
    R: Send + 'static,
    Fut: Future<Output = R> + Send + 'static,
{
    let core = core(cx);
    let task = core.spawn(work(Arc::clone(&core)));
    cx.spawn(async move |cx| {
        if let Ok(answer) = task.await {
            cx.update(|cx| done(answer, cx));
        }
    })
    .detach();
}

/// Runs a call to the core and says so in a toast when it fails: for the many actions whose
/// success shows by itself (the list changes, the switch stays on).
pub fn attempt<T, Fut>(
    cx: &mut App,
    failed: &'static str,
    work: impl FnOnce(Arc<Core>) -> Fut + Send + 'static,
) where
    T: Send + 'static,
    Fut: Future<Output = Result<T, CoreError>> + Send + 'static,
{
    send(cx, work, move |answer, cx| {
        if let Err(e) = answer {
            log::warn!("{failed}: {e}");
            crate::design::toast::show(failed, cx);
        }
    });
}

#[cfg(all(test, feature = "dev-shots"))]
mod tests {
    use super::*;
    use crate::core::media::AudioInput;
    use songbird_session::{Config, Endpoint, Platform, PlatformError, Received, VaultKey};

    struct Key;

    impl Platform for Key {
        fn vault_key(&self) -> Result<VaultKey, PlatformError> {
            Ok(VaultKey::new([7; 32]))
        }
    }

    /// An event is heard while the model is being updated, so nothing may read the model
    /// again until that is over.
    #[test]
    fn a_story_arriving_does_not_read_the_model_while_it_is_updated() {
        let dir = std::env::temp_dir().join(format!("songbird-model-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let core = Core::start(
            Arc::new(Key),
            Config {
                data_dir: dir.clone(),
                endpoint: Endpoint::public("songbird.chat"),
                media: None,
                headless: true,
            },
        )
        .unwrap();
        let core = Arc::new(core);
        let media = Arc::new(LiveKitMedia::new(AudioInput::Microphone));
        let cx = gpui_kit::TestAppContext::single();
        cx.update(|cx: &mut App| {
            install(Arc::clone(&core), media, cx);
            crate::lock::install(cx);
        });
        cx.update(|cx| {
            model(cx).update(cx, |m, cx| {
                m.heard(&CoreEvent::Received(Received::StoriesChanged), cx);
            });
        });
        core.stop();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
