//! The call, as the call screen sees it: the core's call state with what only this window
//! knows about it (minimised or not, which sheet is open, how long it has been connected),
//! and what only the media knows (the others' video, who speaks, this device's camera and
//! screen).
//!
//! Nothing about the call itself is decided here: every action is a call to the core or to
//! the media, and what shows is what they answer.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Global, KeyBinding, RenderImage, Task,
    actions,
};
use songbird_session::{
    CallError, CallPhase, CallState, ChatKind, CoreError, CoreEvent, DeviceInfo, EndReason,
    NoticeKind,
};
use tokio::sync::watch;

use super::system::{self, Access, Camera};
use super::tones::{self, Ring};
use crate::core::media::MediaEvent;
use crate::core::model::{AppModel, core, media, model, send};
use crate::design::toast;

actions!(calls, [HangUp]);

/// How long an ended call's last line stays (ten ticks of 250 ms).
const LINGER: Duration = Duration::from_millis(2500);
/// The call's clock ticks this often.
const TICK: Duration = Duration::from_millis(250);

/// A sheet over the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sheet {
    /// "Audio and video": the microphone, the camera, the speakers.
    Devices,
    /// "Share your screen".
    Share,
    /// "More".
    More,
    /// "Verify this call".
    Verify,
    /// "In this call".
    Participants,
    /// "Move to…": this account's other devices, to carry the call on.
    MoveTo,
}

/// A call waiting for the person's word on the microphone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pending {
    /// Calling a person or a group.
    Start {
        /// The person or the group.
        peer: [u8; 16],
        /// With video.
        video: bool,
    },
    /// Joining a call link.
    Link(String),
    /// Carrying on, here, the call going on on another of this account's devices.
    Switch {
        /// With video.
        video: bool,
    },
}

/// Which of the call's surfaces shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// No call: nothing.
    Nothing,
    /// The microphone explainer, before a call out.
    Permission,
    /// A call ringing here (or its last line, when it was never answered here).
    Ringing,
    /// The call, minimised to its corner.
    Mini,
    /// The call screen.
    Panel,
}

/// One picture of someone's video, as GPUI draws it.
struct Picture {
    width: u32,
    height: u32,
    bgra: Vec<u8>,
}

impl Picture {
    fn into_image(self) -> Option<Arc<RenderImage>> {
        // The container says RGBA; the bytes are BGRA, which is what GPUI draws.
        let buffer = image::RgbaImage::from_raw(self.width, self.height, self.bgra)?;
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
    }
}

/// What the media said since the screen last looked, the newest picture of each video only.
#[derive(Default)]
struct Inbox {
    frames: HashMap<(String, bool), Picture>,
    own: Option<Picture>,
    events: Vec<MediaEvent>,
}

/// The call and everything the call screen shows of it.
pub struct Center {
    /// The call, as the core has it. An ended call stays until its last line has shown.
    pub call: Option<CallState>,
    /// How long the call was connected when it ended, in seconds.
    pub ended_secs: u64,
    /// The call rang here and wasn't answered here: its last line shows on the ringing card.
    pub rang_here: bool,
    /// When the call connected.
    pub connected_at: Option<Instant>,
    /// The call is in its corner.
    pub minimised: bool,
    /// The call waiting for the microphone explainer's answer.
    pub ask_mic: Option<Pending>,
    /// This account's other devices, for "Move to…": `None` while the list is asked for, an
    /// error's words when it couldn't be had.
    pub others: Option<Result<Vec<DeviceInfo>, String>>,
    /// The sheet open over the call.
    pub sheet: Option<Sheet>,
    /// This device's camera is on.
    pub camera_on: bool,
    /// This device shares its screen (`false`) or a window (`true`).
    pub sharing: Option<bool>,
    /// A group call shows its speaker big, not the grid.
    pub speaker_view: bool,
    /// The others' video: by participant identity, and whether it is their screen.
    pub feeds: HashMap<(String, bool), Arc<RenderImage>>,
    /// This device's camera, as the others see it (mirrored, as a mirror shows it).
    pub own: Option<Arc<RenderImage>>,
    /// Who speaks now, loudest first.
    pub speaking: Vec<String>,
    /// This device's own level, 0 to 100.
    pub level: u8,
    /// The camera chosen in "Audio and video", when it isn't the default.
    pub camera_id: Option<String>,
    /// The microphone chosen there.
    pub mic_id: Option<String>,
    /// The speakers chosen there.
    pub speaker_id: Option<String>,
    /// What takes the keyboard while the call screen shows.
    pub focus: FocusHandle,
    /// The call screen should take the keyboard at its next draw.
    pub wants_focus: bool,
    /// The names of people who aren't in the chat list, as far as this device knows them.
    names: HashMap<[u8; 16], String>,
    asked: HashSet<[u8; 16]>,
    /// The call asked for this device's camera: it turns on once the call connects.
    wants_camera: bool,
    /// The ringtone the core named for the call ringing now.
    tone: Option<String>,
    ring: Option<Ring>,
    /// The soft ring of a call another of this account's devices asks this one to carry on.
    soft: Option<Ring>,
    camera: Option<Camera>,
    awake: Option<Task<()>>,
    shown: bool,
    /// The ended call whose last line has shown.
    done: Option<[u8; 16]>,
    visible: bool,
    inbox: Arc<Mutex<Inbox>>,
    wake: Arc<watch::Sender<u64>>,
    model: Entity<AppModel>,
    tick: Option<Task<()>>,
    linger: Option<Task<()>>,
    _follow: Vec<gpui_kit::Subscription>,
    _media: Task<()>,
}

struct Shared(Entity<Center>);

impl Global for Shared {}

/// The call's state, for the call screen and the Calls destination to observe.
#[must_use]
pub fn center(cx: &App) -> Entity<Center> {
    cx.global::<Shared>().0.clone()
}

/// Starts following the core's call and the media. Call once, after the core is installed.
pub fn install(cx: &mut App) {
    let center = cx.new(Center::new);
    cx.set_global(Shared(center));
    // ⇧⌘H hangs up from anywhere in the app: it declines a call that rings and
    // leaves a lobby.
    #[cfg(target_os = "macos")]
    cx.bind_keys([KeyBinding::new("cmd-shift-h", HangUp, None)]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([KeyBinding::new("ctrl-shift-h", HangUp, None)]);
    cx.on_action(|_: &HangUp, cx: &mut App| hang_up(cx));
}

/// Turns a picture `rotation` degrees clockwise and swaps red and blue: RGBA as the media
/// decodes it, to the upright BGRA that GPUI draws.
fn upright(width: u32, height: u32, rotation: u16, mut rgba: Vec<u8>) -> Option<Picture> {
    let (w, h) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
    if rgba.len() < w * h * 4 {
        return None;
    }
    rgba.truncate(w * h * 4);
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let turn = rotation % 360;
    if turn == 0 {
        return Some(Picture {
            width,
            height,
            bgra: rgba,
        });
    }
    let (out_w, out_h) = if turn == 180 { (w, h) } else { (h, w) };
    let mut out = vec![0u8; rgba.len()];
    for y in 0..out_h {
        for x in 0..out_w {
            let (sx, sy) = match turn {
                90 => (y, h - 1 - x),
                180 => (w - 1 - x, h - 1 - y),
                _ => (w - 1 - y, x),
            };
            let (from, to) = ((sy * w + sx) * 4, (y * out_w + x) * 4);
            out[to..to + 4].copy_from_slice(&rgba[from..from + 4]);
        }
    }
    Some(Picture {
        width: u32::try_from(out_w).ok()?,
        height: u32::try_from(out_h).ok()?,
        bgra: out,
    })
}

/// This device's camera for its own tile: every third pixel of every third row, mirrored.
fn self_view(width: u32, height: u32, bgra: &[u8], stride: u32) -> Option<Picture> {
    const STEP: usize = 3;
    let (w, h, stride) = (
        usize::try_from(width).ok()?,
        usize::try_from(height).ok()?,
        usize::try_from(stride).ok()?,
    );
    let (out_w, out_h) = (w / STEP, h / STEP);
    if out_w == 0 || out_h == 0 || bgra.len() < stride * h {
        return None;
    }
    let mut out = Vec::with_capacity(out_w * out_h * 4);
    for y in 0..out_h {
        let row = &bgra[y * STEP * stride..];
        for x in 0..out_w {
            let at = (out_w - 1 - x) * STEP * 4;
            out.extend_from_slice(&[row[at], row[at + 1], row[at + 2], 255]);
        }
    }
    Some(Picture {
        width: u32::try_from(out_w).ok()?,
        height: u32::try_from(out_h).ok()?,
        bgra: out,
    })
}

/// What a refused call says.
fn refusal(e: &CoreError) -> &'static str {
    match e {
        CoreError::Call(CallError::Busy) => "You're already in a call",
        CoreError::Call(CallError::NotCallable) => "This chat can't be called",
        CoreError::Call(CallError::LinkGone) => "This link doesn't work any more",
        CoreError::Call(CallError::LobbyFull) => "The lobby is full. Try again in a moment.",
        CoreError::Invalid(_) => "That isn't a call link",
        _ => "The call couldn't start",
    }
}

impl Center {
    fn new(cx: &mut Context<Self>) -> Self {
        let model = model(cx);
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let (wake, mut woken) = watch::channel(0u64);
        let wake = Arc::new(wake);

        // The media's events are taken off its channel on the core's threads, where each
        // picture is made upright; the screen is told there is something to look at, and
        // takes the newest of each (a slow screen drops frames, it never queues them).
        if let Some(mut events) = media(cx).media_events() {
            let (inbox, wake) = (Arc::clone(&inbox), Arc::clone(&wake));
            let _forward = core(cx).spawn(async move {
                while let Some(event) = events.recv().await {
                    let mut heard = inbox.lock().unwrap_or_else(PoisonError::into_inner);
                    match event {
                        MediaEvent::Frame {
                            identity,
                            screen,
                            width,
                            height,
                            rotation,
                            pixels,
                        } => {
                            if let Some(picture) = upright(width, height, rotation, pixels) {
                                heard.frames.insert((identity, screen), picture);
                            }
                        }
                        MediaEvent::Off {
                            ref identity,
                            screen,
                        } => {
                            heard.frames.remove(&(identity.clone(), screen));
                            heard.events.push(event);
                        }
                        other => heard.events.push(other),
                    }
                    drop(heard);
                    wake.send_modify(|n| *n = n.wrapping_add(1));
                }
            });
        }
        let media_task = {
            let inbox = Arc::clone(&inbox);
            cx.spawn(async move |this, cx| {
                while woken.changed().await.is_ok() {
                    let heard =
                        std::mem::take(&mut *inbox.lock().unwrap_or_else(PoisonError::into_inner));
                    if this.update(cx, |this, cx| this.heard(heard, cx)).is_err() {
                        break;
                    }
                }
            })
        };

        let follow = vec![
            cx.observe(&model, |this, model, cx| {
                let call = model.read(cx).call.clone();
                if call != this.call {
                    this.apply(call, cx);
                }
                this.ring_softly(cx);
            }),
            cx.subscribe(&model, |this, _, event: &CoreEvent, cx| {
                // A name came for someone with no chat here: read again at the next draw, a
                // call that rings included.
                if let CoreEvent::ProfileRefreshed(account) = event
                    && this.asked.remove(account)
                {
                    this.names.remove(account);
                    cx.notify();
                }
                if let CoreEvent::Notice(notice) = event
                    && notice.kind == NoticeKind::Call
                    // The same ring again with the caller's name: it goes on as it is.
                    && this.ring.is_none()
                {
                    this.tone = (!notice.silent).then(|| notice.tone.clone());
                    this.ring(cx);
                }
            }),
        ];
        let call = model.read(cx).call.clone();
        let mut this = Self {
            call: None,
            ended_secs: 0,
            rang_here: false,
            connected_at: None,
            minimised: false,
            ask_mic: None,
            others: None,
            sheet: None,
            camera_on: false,
            sharing: None,
            speaker_view: false,
            feeds: HashMap::new(),
            own: None,
            speaking: Vec::new(),
            level: 0,
            camera_id: None,
            mic_id: None,
            speaker_id: None,
            focus: cx.focus_handle(),
            wants_focus: false,
            names: HashMap::new(),
            asked: HashSet::new(),
            wants_camera: false,
            tone: None,
            ring: None,
            soft: None,
            camera: None,
            awake: None,
            shown: false,
            done: None,
            visible: false,
            inbox,
            wake,
            model,
            tick: None,
            linger: None,
            _follow: follow,
            _media: media_task,
        };
        // A call that ended before this app started isn't shown again.
        match call {
            Some(call) if matches!(call.phase, CallPhase::Ended(_)) => this.done = Some(call.id),
            Some(call) => this.apply(Some(call), cx),
            None => {}
        }
        this
    }

    /// Which surface shows now.
    #[must_use]
    pub fn surface(&self) -> Surface {
        if self.ask_mic.is_some() {
            return Surface::Permission;
        }
        let Some(call) = self.call.as_ref().filter(|_| self.shown) else {
            return Surface::Nothing;
        };
        match call.phase {
            CallPhase::Incoming => Surface::Ringing,
            CallPhase::Ended(_) if self.rang_here => Surface::Ringing,
            _ if self.minimised => Surface::Mini,
            _ => Surface::Panel,
        }
    }

    /// The call going on, if one is: ringing, connecting or connected.
    #[must_use]
    pub fn live(&self) -> Option<&CallState> {
        self.call
            .as_ref()
            .filter(|call| !matches!(call.phase, CallPhase::Ended(_)))
    }

    /// How long the call has been connected, in seconds.
    #[must_use]
    pub fn secs(&self) -> u64 {
        match self.call.as_ref().map(|c| c.phase) {
            Some(CallPhase::Ended(_)) => self.ended_secs,
            _ => self.connected_at.map_or(0, |at| at.elapsed().as_secs()),
        }
    }

    /// The name of account `id`: its chat's title, or what this device knows of it. Asks the
    /// core the first time for someone who has no chat here.
    pub fn name(&mut self, id: [u8; 16], cx: &mut Context<Self>) -> Option<String> {
        if let Some(chat) = self.model.read(cx).chat(id) {
            return Some(chat.title.clone());
        }
        if let Some(name) = self.names.get(&id) {
            return Some(name.clone());
        }
        if self.asked.insert(id) {
            crate::core::model::run(
                cx,
                move |core| async move { core.known(id).await },
                move |this: &mut Self, known, cx| {
                    if let Ok(known) = known
                        && let Some(name) = known.shown()
                    {
                        this.names.insert(id, name.to_owned());
                        cx.notify();
                    }
                },
            );
        }
        None
    }

    /// Draws the screen again, and the window too when the call layer appears or goes: the
    /// window's root doesn't follow this state itself.
    fn changed(&mut self, cx: &mut Context<Self>) {
        let visible = self.surface() != Surface::Nothing;
        if visible != self.visible {
            self.visible = visible;
            cx.refresh_windows();
        }
        cx.notify();
    }

    /// The core's call changed.
    fn apply(&mut self, call: Option<CallState>, cx: &mut Context<Self>) {
        let Some(call) = call else {
            self.forget(cx);
            return;
        };
        let ended = matches!(call.phase, CallPhase::Ended(_));
        if ended && self.done == Some(call.id) {
            return;
        }
        // The same call can end here twice: answered on another device, then carried on here
        // and moved away again. Going on again, its next end shows.
        if !ended && self.done == Some(call.id) {
            self.done = None;
        }
        // A call link's call changes its id when the lobby's placeholder becomes the room's.
        let same = self.live().is_some_and(|old| {
            old.id == call.id || (old.phase == CallPhase::Lobby && call.link.is_some())
        });
        if !same {
            self.reset(cx);
            self.shown = true;
            // A call out opens its screen with the keyboard in it.
            self.wants_focus = call.phase != CallPhase::Incoming;
        }
        match call.phase {
            CallPhase::Incoming => {
                self.rang_here = true;
            }
            CallPhase::Connecting => self.rang_here = false,
            CallPhase::Connected => {
                self.rang_here = false;
                if self.connected_at.is_none() {
                    // A call carried on from another device keeps the clock it had there.
                    self.connected_at = Some(started(call.since_ms));
                    self.connected(&call, cx);
                    if let Some(from) = &call.carried_from {
                        toast::show(format!("Moved here from {from}"), cx);
                    }
                }
            }
            CallPhase::Ended(reason) => {
                self.ended_secs = self.connected_at.map_or(0, |at| at.elapsed().as_secs());
                self.over(call.id, reason, cx);
            }
            CallPhase::Calling | CallPhase::Ringing | CallPhase::Lobby => {}
        }
        self.call = Some(call);
        self.ring(cx);
        self.changed(cx);
    }

    /// Everything one call leaves behind, before the next.
    fn reset(&mut self, cx: &mut Context<Self>) {
        self.linger = None;
        self.tick = None;
        self.awake = None;
        self.ended_secs = 0;
        self.rang_here = false;
        self.connected_at = None;
        self.minimised = false;
        self.sheet = None;
        self.sharing = None;
        self.speaker_view = false;
        self.speaking.clear();
        self.level = 0;
        self.stop_camera(cx);
        self.drop_feeds(cx);
    }

    fn drop_feeds(&mut self, cx: &mut Context<Self>) {
        for (_, image) in self.feeds.drain() {
            cx.drop_image(image, None);
        }
        if let Some(image) = self.own.take() {
            cx.drop_image(image, None);
        }
        let mut inbox = self.inbox.lock().unwrap_or_else(PoisonError::into_inner);
        inbox.frames.clear();
        inbox.own = None;
    }

    /// The core has no call any more.
    fn forget(&mut self, cx: &mut Context<Self>) {
        if self.call.is_none() {
            return;
        }
        self.reset(cx);
        self.call = None;
        self.shown = false;
        self.ring = None;
        self.changed(cx);
    }

    /// The call connected: its clock runs, the computer stays awake, and the camera turns on
    /// when the call asked for it and the system already allows it. (When the system would
    /// have to ask first, the camera waits for the person's own press on Camera, so the
    /// system's question answers something they did.)
    fn connected(&mut self, call: &CallState, cx: &mut Context<Self>) {
        self.tick = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let live = this.update(cx, |this, cx| {
                    let live = this.live().is_some_and(|c| c.phase == CallPhase::Connected);
                    if live {
                        cx.notify();
                    }
                    live
                });
                if !matches!(live, Ok(true)) {
                    break;
                }
            }
        }));
        let awake = cx.prevent_idle_sleep("A call is going on");
        self.awake = Some(cx.background_spawn(async move {
            // Held until the call is over, when this task is dropped.
            let _guard = awake.await;
            std::future::pending::<()>().await;
        }));
        let wants = std::mem::take(&mut self.wants_camera) || call.video;
        if wants && system::CAMERA && system::camera_access() == Access::Allowed && !self.camera_on
        {
            self.set_camera(true, cx);
        }
    }

    /// The call ended: its last line shows for a moment, then the layer goes.
    fn over(&mut self, id: [u8; 16], reason: EndReason, cx: &mut Context<Self>) {
        log::info!("the call ended: {reason:?}");
        self.tick = None;
        self.awake = None;
        self.sheet = None;
        self.sharing = None;
        self.wants_camera = false;
        self.tone = None;
        self.stop_camera(cx);
        self.linger = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LINGER).await;
            let _gone = this.update(cx, |this, cx| {
                this.done = Some(id);
                this.shown = false;
                this.drop_feeds(cx);
                this.changed(cx);
            });
        }));
    }

    /// Rings while a call rings here and the core named a tone for it; quiet otherwise.
    /// Rings softly while another of this account's devices asks this one to carry its call
    /// on, and nothing else rings or goes on here.
    fn ring_softly(&mut self, cx: &mut Context<Self>) {
        let (asked, tone) = {
            let m = self.model.read(cx);
            (
                m.elsewhere.as_ref().is_some_and(|e| e.asked),
                m.settings.ringtone.clone(),
            )
        };
        let asked = asked && self.live().is_none() && self.ask_mic.is_none();
        match (asked, self.soft.is_some()) {
            (true, false) => self.soft = tones::soft(&tone),
            (false, true) => self.soft = None,
            _ => {}
        }
    }

    fn ring(&mut self, _cx: &mut Context<Self>) {
        let ringing = self.live().is_some_and(|c| c.phase == CallPhase::Incoming);
        match (&self.tone, ringing) {
            (Some(tone), true) if self.ring.is_none() => self.ring = tones::ring(tone),
            (_, true) => {}
            (_, false) => self.ring = None,
        }
    }

    /// What the media said.
    fn heard(&mut self, heard: Inbox, cx: &mut Context<Self>) {
        let live = self.live().is_some();
        for event in heard.events {
            match event {
                MediaEvent::Off { identity, screen } => {
                    // their tile goes back to their camera, or their picture.
                    if let Some(image) = self.feeds.remove(&(identity, screen)) {
                        cx.drop_image(image, None);
                    }
                }
                MediaEvent::Speaking { identities, level } => {
                    self.speaking = identities;
                    self.level = level;
                }
                MediaEvent::Sharing { on } => {
                    if !on {
                        self.sharing = None;
                    } else if self.sharing.is_none() {
                        self.sharing = Some(false);
                    }
                }
                MediaEvent::Frame { .. } => {}
            }
        }
        if live {
            for (key, picture) in heard.frames {
                if let Some(image) = picture.into_image()
                    && let Some(old) = self.feeds.insert(key, image)
                {
                    cx.drop_image(old, None);
                }
            }
            if let Some(image) = heard.own.and_then(Picture::into_image)
                && self.camera_on
                && let Some(old) = self.own.replace(image)
            {
                cx.drop_image(old, None);
            }
        }
        cx.notify();
    }

    fn stop_camera(&mut self, cx: &mut Context<Self>) {
        self.camera = None;
        if std::mem::take(&mut self.camera_on) {
            let media = media(cx);
            let _off = core(cx).spawn(async move { media.set_camera(false).await });
        }
        if let Some(image) = self.own.take() {
            cx.drop_image(image, None);
        }
    }

    /// Turns this device's camera on or off in the call.
    fn set_camera(&mut self, on: bool, cx: &mut Context<Self>) {
        if !on {
            self.stop_camera(cx);
            cx.notify();
            return;
        }
        if self.live().is_none_or(|c| c.phase != CallPhase::Connected) {
            // It turns on once the call connects.
            self.wants_camera = true;
            return;
        }
        if system::camera_access() == Access::Denied {
            toast::show(
                "Songbird can't use the camera. Allow it in Settings, then turn it on again.",
                cx,
            );
            return;
        }
        if system::cameras().is_empty() {
            toast::show("No camera found.", cx);
            return;
        }
        let media = media(cx);
        let frames: system::Frames = {
            let (media, inbox, wake) = (
                Arc::clone(&media),
                Arc::clone(&self.inbox),
                Arc::clone(&self.wake),
            );
            let (started, count) = (Instant::now(), AtomicU64::new(0));
            Box::new(move |width, height, bgra, stride| {
                let at = i64::try_from(started.elapsed().as_micros()).unwrap_or(i64::MAX);
                let _sent = media.send_camera_bgra((width, height), (bgra, stride), at);
                // The self view needs half the frames, and a ninth of their pixels.
                if count.fetch_add(1, Ordering::Relaxed) % 2 == 0
                    && let Some(picture) = self_view(width, height, bgra, stride)
                {
                    inbox.lock().unwrap_or_else(PoisonError::into_inner).own = Some(picture);
                    wake.send_modify(|n| *n = n.wrapping_add(1));
                }
            })
        };
        let Some(camera) = Camera::start(self.camera_id.as_deref(), frames) else {
            toast::show("Your camera couldn't be shared.", cx);
            return;
        };
        self.camera = Some(camera);
        self.camera_on = true;
        let published = core(cx).spawn(async move { media.set_camera(true).await });
        cx.spawn(async move |this, cx| {
            if !matches!(published.await, Ok(Ok(()))) {
                let _gone = this.update(cx, |this, cx| {
                    this.stop_camera(cx);
                    toast::show("Your camera couldn't be shared.", cx);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Calls out, or joins a link: what the explainer was holding back.
    fn begin(&mut self, pending: Pending, cx: &mut Context<Self>) {
        match pending {
            Pending::Start { peer, video } => {
                let group = self
                    .model
                    .read(cx)
                    .chat(peer)
                    .is_some_and(|chat| chat.kind != ChatKind::Direct);
                self.wants_camera = video;
                send(
                    cx,
                    move |core| async move {
                        if group {
                            core.start_group_call(peer, video).await
                        } else {
                            core.start_call(peer, video).await
                        }
                    },
                    |answer, cx| {
                        if let Err(e) = answer {
                            log::warn!("a call couldn't start: {e}");
                            toast::show(refusal(&e), cx);
                        }
                    },
                );
            }
            Pending::Switch { video } => {
                self.wants_camera = video;
                self.soft = None;
                send(
                    cx,
                    |core| async move { core.switch_here().await },
                    |answer, cx| {
                        if let Err(e) = answer {
                            log::warn!("the call couldn't be carried on here: {e}");
                            toast::show("The call couldn't be moved here", cx);
                        }
                    },
                );
            }
            Pending::Link(url) => {
                send(
                    cx,
                    move |core| async move { core.join_call_link(url).await },
                    |answer, cx| {
                        if let Err(e) = answer {
                            log::warn!("a call link couldn't be joined: {e}");
                            toast::show(refusal(&e), cx);
                        }
                    },
                );
            }
        }
    }

    /// Starts `pending` unless a call is going on; asks about the microphone first when the
    /// system hasn't allowed it yet.
    fn ask(&mut self, pending: Pending, cx: &mut Context<Self>) {
        if self.live().is_some() || self.ask_mic.is_some() {
            toast::show("You're already in a call", cx);
            return;
        }
        if system::mic_access() == Access::Allowed {
            self.begin(pending, cx);
        } else {
            self.ask_mic = Some(pending);
            self.wants_focus = true;
            self.changed(cx);
        }
    }
}

fn with<R>(cx: &mut App, f: impl FnOnce(&mut Center, &mut Context<Center>) -> R) -> R {
    center(cx).update(cx, f)
}

/// Calls `peer` (a person or a group), with video or without.
pub fn start(peer: [u8; 16], video: bool, cx: &mut App) {
    with(cx, |c, cx| c.ask(Pending::Start { peer, video }, cx));
}

/// Joins the call of the link `url`.
pub fn join(url: String, cx: &mut App) {
    with(cx, |c, cx| c.ask(Pending::Link(url), cx));
}

/// "Switch here": carries on, on this device, the call going on on another of this account's
/// devices. This device joins with its own keys; the other leaves by itself.
pub fn switch_here(cx: &mut App) {
    let Some(video) = model(cx).read(cx).elsewhere.as_ref().map(|e| e.video) else {
        return;
    };
    with(cx, |c, cx| c.ask(Pending::Switch { video }, cx));
}

/// "Not now" to a call another device asked this one to carry on: it stops ringing here, and
/// the bar stays.
pub fn not_now(cx: &mut App) {
    if let Err(e) = core(cx).dismiss_move() {
        log::warn!("the move couldn't be put away: {e}");
    }
    with(cx, |c, cx| {
        c.soft = None;
        cx.notify();
    });
}

/// "Move to…": asks this account's device `device` to carry the call on; it rings there
/// softly, and picking it up there moves the call.
pub fn move_to(device: [u8; 16], cx: &mut App) {
    with(cx, |c, cx| {
        c.sheet = None;
        cx.notify();
    });
    send(
        cx,
        move |core| async move { core.move_call_to(device).await },
        |answer, cx| {
            if let Err(e) = answer {
                log::warn!("the call couldn't be offered to another device: {e}");
                toast::show("The call couldn't be moved", cx);
            }
        },
    );
}

/// When a call connected at `since_ms` (the Unix clock, in milliseconds) started, as this
/// device's clock counts: now, when it didn't say or says something later.
fn started(since_ms: Option<u64>) -> Instant {
    let now = Instant::now();
    let Some(since) = since_ms else {
        return now;
    };
    let Ok(wall) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
        return now;
    };
    let ago = wall.saturating_sub(Duration::from_millis(since));
    now.checked_sub(ago).unwrap_or(now)
}

/// The explainer's Continue: the call starts, and the system asks about the microphone at
/// its first use. While the system's answer is no, the explainer stays and says where to
/// change it.
pub fn mic_continue(cx: &mut App) {
    with(cx, |c, cx| {
        if system::mic_access() == Access::Denied {
            cx.notify();
            return;
        }
        if let Some(pending) = c.ask_mic.take() {
            c.begin(pending, cx);
            c.changed(cx);
        }
    });
}

/// The explainer's Not now: no call.
pub fn mic_not_now(cx: &mut App) {
    with(cx, |c, cx| {
        if c.ask_mic.take().is_some() {
            toast::show("Calls need your microphone", cx);
            c.changed(cx);
        }
    });
}

/// Answers the call ringing here; `video` turns this device's camera on with it.
pub fn answer(video: bool, cx: &mut App) {
    with(cx, |c, cx| {
        c.wants_camera = video;
        c.wants_focus = true;
        c.ring = None;
        cx.notify();
    });
    send(
        cx,
        |core| async move { core.answer_call().await },
        |answer, cx| {
            if let Err(e) = answer {
                log::warn!("the call couldn't be answered: {e}");
                toast::show("The call couldn't be answered", cx);
            }
        },
    );
}

/// Declines the call ringing here.
pub fn decline(cx: &mut App) {
    if let Err(e) = core(cx).decline_call() {
        log::warn!("the call couldn't be declined: {e}");
    }
}

/// Hangs up: declines a call that rings here, leaves a lobby, ends the call, or puts the
/// microphone explainer away.
pub fn hang_up(cx: &mut App) {
    let (asking, phase) = {
        let center = center(cx);
        let c = center.read(cx);
        (c.ask_mic.is_some(), c.live().map(|call| call.phase))
    };
    if asking {
        mic_not_now(cx);
        return;
    }
    let done = match phase {
        Some(CallPhase::Incoming) => core(cx).decline_call(),
        Some(_) => core(cx).hang_up(),
        None => return,
    };
    if let Err(e) = done {
        log::warn!("the call couldn't be ended: {e}");
    }
}

/// Mutes or unmutes this device's microphone.
pub fn toggle_mute(cx: &mut App) {
    let Some(muted) = center(cx).read(cx).live().map(|c| c.muted) else {
        return;
    };
    if let Err(e) = core(cx).set_muted(!muted) {
        log::warn!("the microphone couldn't be muted: {e}");
    }
}

/// Raises or lowers this device's hand.
pub fn toggle_hand(cx: &mut App) {
    let Some(hand) = center(cx).read(cx).live().map(|c| c.hand) else {
        return;
    };
    if let Err(e) = core(cx).set_hand(!hand) {
        log::warn!("the hand couldn't be raised: {e}");
    }
}

/// Turns this device's camera on or off.
pub fn toggle_camera(cx: &mut App) {
    if !system::CAMERA {
        return;
    }
    with(cx, |c, cx| {
        if c.live().is_some() {
            let on = !c.camera_on;
            c.set_camera(on, cx);
        }
    });
}

/// Uses camera `id` from now on; a camera that is on changes over.
pub fn choose_camera(id: String, cx: &mut App) {
    with(cx, |c, cx| {
        c.camera_id = Some(id);
        if c.camera_on {
            c.stop_camera(cx);
            c.set_camera(true, cx);
        }
        cx.notify();
    });
}

/// Uses microphone `id` (as the media lists it) for the call.
pub fn choose_mic(id: String, cx: &mut App) {
    use songbird_calls_media::PlatformAudio;
    let wanted = id.clone();
    let done = media(cx).with_audio_devices(move |audio: &PlatformAudio| {
        let device = audio
            .recording_devices()
            .find(|d| d.id.as_str() == wanted)?;
        audio.switch_recording_device(&device.id).ok()
    });
    if done.flatten().is_some() {
        with(cx, |c, cx| {
            c.mic_id = Some(id);
            cx.notify();
        });
    } else {
        toast::show("That device couldn't be used.", cx);
    }
}

/// Plays the call on speakers `id` (as the media lists them).
pub fn choose_speaker(id: String, cx: &mut App) {
    use songbird_calls_media::PlatformAudio;
    let wanted = id.clone();
    let done = media(cx).with_audio_devices(move |audio: &PlatformAudio| {
        let device = audio.playout_devices().find(|d| d.id.as_str() == wanted)?;
        audio.switch_playout_device(&device.id).ok()
    });
    if done.flatten().is_some() {
        with(cx, |c, cx| {
            c.speaker_id = Some(id);
            cx.notify();
        });
    } else {
        toast::show("That device couldn't be used.", cx);
    }
}

/// Shares this desktop's screen, or one window, into the call. The call comes back
/// from its corner, so the person sees that they share.
pub fn share(window: bool, cx: &mut App) {
    let media = media(cx);
    let started = core(cx).spawn(async move { media.share_screen(window).await });
    with(cx, |c, cx| {
        c.sheet = None;
        c.minimised = false;
        c.wants_focus = true;
        c.changed(cx);
    });
    let center = center(cx);
    cx.spawn(async move |cx| {
        let started = started.await;
        cx.update(|cx| match started {
            Ok(Ok(())) => center.update(cx, |c, cx| {
                if c.live().is_some() {
                    c.sharing = Some(window);
                    cx.notify();
                }
            }),
            Ok(Err(e)) => {
                log::warn!("the screen couldn't be shared: {e}");
                toast::show("Your screen couldn't be shared.", cx);
            }
            Err(_) => {}
        });
    })
    .detach();
}

/// Stops sharing the screen.
pub fn stop_sharing(cx: &mut App) {
    let media = media(cx);
    // On the core's threads: the share's capture is stopped there.
    let _stopped = core(cx).spawn(async move { media.stop_sharing() });
    with(cx, |c, cx| {
        c.sharing = None;
        cx.notify();
    });
}

/// Opens a sheet over the call, or closes the one that is open.
pub fn show_sheet(sheet: Option<Sheet>, cx: &mut App) {
    with(cx, |c, cx| {
        c.sheet = sheet;
        c.wants_focus = true;
        if sheet == Some(Sheet::MoveTo) {
            // Asked again each time: a device linked or removed since shows as it is now.
            c.others = None;
            crate::core::model::run(
                cx,
                |core| async move { core.devices().await },
                |this: &mut Center, devices, cx| {
                    this.others = Some(
                        devices
                            .map(|all| all.into_iter().filter(|d| !d.this_device).collect())
                            .map_err(|e| {
                                log::warn!("this account's devices couldn't be listed: {e}");
                                "Your devices couldn't be listed.".to_owned()
                            }),
                    );
                    cx.notify();
                },
            );
        }
        cx.notify();
    });
}

/// Puts the call in its corner. Only a call going on: an ended one just shows its last line.
pub fn minimise(cx: &mut App) {
    with(cx, |c, cx| {
        if c.live()
            .is_some_and(|call| call.phase != CallPhase::Incoming)
        {
            c.minimised = true;
            c.sheet = None;
            c.changed(cx);
        }
    });
}

/// Brings the call back from its corner.
pub fn restore(cx: &mut App) {
    with(cx, |c, cx| {
        c.minimised = false;
        c.wants_focus = true;
        c.changed(cx);
    });
}

/// Shows a group call's speaker big, or the grid again.
pub fn toggle_speaker_view(cx: &mut App) {
    with(cx, |c, cx| {
        c.speaker_view = !c.speaker_view;
        cx.notify();
    });
}

/// Lets someone waiting in the lobby in, or turns them away.
pub fn admit(handle: [u8; 16], let_in: bool, cx: &mut App) {
    send(
        cx,
        move |core| async move { core.admit(handle, let_in).await },
        move |answer, cx| {
            if let Err(e) = answer {
                log::warn!("someone in the lobby couldn't be answered: {e}");
                toast::show(
                    if let_in {
                        "They couldn't be let in"
                    } else {
                        "They couldn't be turned away"
                    },
                    cx,
                );
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_turned_upright_and_swapped_to_bgra() {
        // Two pixels side by side: red, then blue.
        let rgba = vec![255, 0, 0, 255, 0, 0, 255, 255];
        let same = upright(2, 1, 0, rgba.clone()).unwrap();
        assert_eq!((same.width, same.height), (2, 1));
        assert_eq!(same.bgra, vec![0, 0, 255, 255, 255, 0, 0, 255]);
        // A quarter turn clockwise: red on top, blue under it.
        let turned = upright(2, 1, 90, rgba.clone()).unwrap();
        assert_eq!((turned.width, turned.height), (1, 2));
        assert_eq!(turned.bgra, vec![0, 0, 255, 255, 255, 0, 0, 255]);
        // Half a turn: blue first.
        let over = upright(2, 1, 180, rgba.clone()).unwrap();
        assert_eq!(over.bgra, vec![255, 0, 0, 255, 0, 0, 255, 255]);
        // Three quarters: blue on top.
        let back = upright(2, 1, 270, rgba).unwrap();
        assert_eq!((back.width, back.height), (1, 2));
        assert_eq!(back.bgra, vec![255, 0, 0, 255, 0, 0, 255, 255]);
        assert!(upright(2, 2, 0, vec![0; 8]).is_none());
    }

    #[test]
    fn the_self_view_is_a_small_mirror() {
        // Six pixels in a row, three rows: the first pixel blue, the fourth green.
        let mut row = vec![0u8; 6 * 4];
        row[0] = 255;
        row[3 * 4 + 1] = 255;
        let bgra: Vec<u8> = [row.clone(), row.clone(), row].concat();
        let small = self_view(6, 3, &bgra, 24).unwrap();
        assert_eq!((small.width, small.height), (2, 1));
        // Mirrored: the green one first.
        assert_eq!(small.bgra, vec![0, 255, 0, 255, 255, 0, 0, 255]);
    }
}
