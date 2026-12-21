//! Call media for the core: `songbird-calls-media` (LiveKit over libwebrtc) as the
//! core's [`CallMedia`]. The core decides who joins which room with which keys; this joins it,
//! sends this device's audio, and hands the room's events back.
//!
//! Audio comes from the device's microphone through libwebrtc's platform audio, which plays the
//! others too (the phones), or from PCM the process feeds ([`AudioInput::Pcm`]: the two-core
//! tests, which have no sound card, and sounds an app mixes in).
//!
//! Video stays here, beside the core's call state: the camera's frames come from the
//! app and go out through [`LiveKitMedia::send_camera`]; others' cameras and screens come back,
//! decoded, as [`MediaEvent`]s; a phone's screen comes from the system's capture over a socket
//! only Songbird's own processes reach ([`LiveKitMedia::share_screen`]).

use std::sync::{Arc, Mutex, PoisonError};

use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use songbird_calls_media::{AudioSender, Call, Event, RemoteAudio, RemoteVideo, VideoSender};
use songbird_session::{CallMedia, KeySource, MediaError, MediaOptions, Room, RoomEvent};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

/// Where this device's audio comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioInput {
    /// The microphone, through libwebrtc's platform audio (which also plays the others).
    Microphone,
    /// PCM fed through [`LiveKitMedia::send_pcm`], interleaved 16-bit at this rate and channel
    /// count, in 10 ms frames.
    Pcm {
        /// Samples per second.
        sample_rate: u32,
        /// Channels.
        channels: u32,
    },
}

/// The PCM sender of the room joined now, and whether it is muted.
#[derive(Default)]
struct Feed {
    room: std::sync::Weak<Call>,
    sender: Option<AudioSender>,
    muted: bool,
}

/// The camera's published size: LiveKit picks its bitrate and simulcast layers from it.
const CAMERA: (u32, u32) = (1280, 720);
/// The camera's published size with "Use less data for calls" on.
const LOW_CAMERA: (u32, u32) = (640, 360);
/// Others' video, at most this many frames a second, the newest only.
const VIDEO_FPS: u32 = 24;

/// What the call's media says that the core's call state doesn't: video and who speaks.
#[derive(Debug, Clone)]
pub enum MediaEvent {
    /// A decoded frame of someone's camera (or screen, with `screen`), RGBA, `width * 4` bytes
    /// a row, to be turned `rotation` degrees clockwise for display.
    Frame {
        identity: String,
        screen: bool,
        width: u32,
        height: u32,
        rotation: u16,
        pixels: Vec<u8>,
    },
    /// Their camera (or screen) went off: no frames until the next [`Self::Frame`].
    Off { identity: String, screen: bool },
    /// Who speaks now, loudest first, and this device's own level (0 to 100).
    Speaking { identities: Vec<String>, level: u8 },
    /// This device's screen is shared now, or no longer.
    Sharing { on: bool },
}

/// The video of the room joined now.
#[derive(Default)]
struct Live {
    listen_only: bool,
    call: Option<Arc<Call>>,
    /// The camera's track, once published.
    camera: Option<VideoSender>,
    /// The camera should be on.
    camera_on: bool,
    /// The camera's track is being published.
    publishing: bool,
    /// The screen being shared, or waited for.
    #[cfg(unix)]
    share: Option<share::Control>,
}

/// LiveKit as the core's call media.
pub struct LiveKitMedia {
    input: AudioInput,
    feed: Arc<Mutex<Feed>>,
    live: Arc<Mutex<Live>>,
    media_tx: UnboundedSender<MediaEvent>,
    media_rx: Mutex<Option<UnboundedReceiver<MediaEvent>>>,
    /// Others' audio tracks as they arrive, for a process that reads them itself.
    remote_tx: UnboundedSender<(String, RemoteAudio)>,
    remote_rx: Mutex<Option<UnboundedReceiver<(String, RemoteAudio)>>>,
}

impl std::fmt::Debug for LiveKitMedia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveKitMedia")
            .field("input", &self.input)
            .finish_non_exhaustive()
    }
}

impl LiveKitMedia {
    /// Media sending `input`.
    #[must_use]
    pub fn new(input: AudioInput) -> Self {
        let (remote_tx, remote_rx) = mpsc::unbounded_channel();
        let (media_tx, media_rx) = mpsc::unbounded_channel();
        Self {
            input,
            feed: Arc::new(Mutex::new(Feed::default())),
            live: Arc::new(Mutex::new(Live::default())),
            media_tx,
            media_rx: Mutex::new(Some(media_rx)),
            remote_tx,
            remote_rx: Mutex::new(Some(remote_rx)),
        }
    }

    /// Sends 10 ms of PCM into the call going on ([`AudioInput::Pcm`]); silence while muted.
    /// `false` when there's no call to send into.
    pub async fn send_pcm(&self, pcm: &[i16]) -> bool {
        let (sender, muted) = {
            let feed = self.feed.lock().unwrap_or_else(PoisonError::into_inner);
            (feed.sender.clone(), feed.muted)
        };
        let Some(sender) = sender else {
            return false;
        };
        let sent = if muted {
            sender.send(&vec![0; pcm.len()]).await
        } else {
            sender.send(pcm).await
        };
        sent.is_ok()
    }

    /// Others' audio tracks as they arrive (participant identity, track). Given once.
    pub fn remote_audio(&self) -> Option<UnboundedReceiver<(String, RemoteAudio)>> {
        self.remote_rx
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Video and who speaks, from now on. Given once.
    pub fn media_events(&self) -> Option<UnboundedReceiver<MediaEvent>> {
        self.media_rx
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    fn live(&self) -> std::sync::MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Turns this device's camera on (its track published the first time) or off, for the call
    /// going on. The app sends the frames ([`Self::send_camera`]).
    ///
    /// # Errors
    /// No call, or the track couldn't be published.
    pub async fn set_camera(&self, on: bool) -> Result<(), MediaError> {
        let call = {
            let mut l = self.live();
            if on && l.listen_only {
                return Err(MediaError("listen-only call".into()));
            }
            l.camera_on = on;
            if let Some(cam) = &l.camera {
                cam.set_muted(!on);
                return Ok(());
            }
            if !on || l.publishing {
                return Ok(());
            }
            let call = l.call.clone().ok_or_else(|| MediaError("no call".into()))?;
            l.publishing = true;
            call
        };
        let (width, height) = if call.low_data() { LOW_CAMERA } else { CAMERA };
        let published = call.publish_camera(width, height).await;
        let mut l = self.live();
        l.publishing = false;
        let sender = published.map_err(|e| MediaError(e.to_string()))?;
        // The call may have ended, or the camera been turned off, meanwhile.
        if l.call.as_ref().is_some_and(|c| Arc::ptr_eq(c, &call)) {
            sender.set_muted(!l.camera_on);
            l.camera = Some(sender);
        }
        Ok(())
    }

    /// Sends one NV12 camera frame into the call, to be turned `rotation` degrees clockwise for
    /// display. `false` when the camera is off, or the frame was malformed or dropped.
    #[must_use]
    pub fn send_camera(
        &self,
        size: (u32, u32),
        luma: (&[u8], u32),
        chroma: (&[u8], u32),
        rotation: u16,
        timestamp_us: i64,
    ) -> bool {
        let cam = {
            let l = self.live();
            if !l.camera_on {
                return false;
            }
            l.camera.clone()
        };
        cam.is_some_and(|c| c.send_nv12_rotated(size, luma, chroma, rotation, timestamp_us))
    }

    /// Starts sharing this device's screen: a screen-share track (encrypted like the camera)
    /// fed by the system's capture, which connects to `socket` (in the app group's container)
    /// once the person starts it from the system's sheet. Returns once the socket listens;
    /// [`MediaEvent::Sharing`] says when the screen is shared and when it no longer is.
    ///
    /// # Errors
    /// No call, a share going on, or the track or socket couldn't be made.
    #[cfg(unix)]
    pub async fn share_screen(&self, socket: std::path::PathBuf) -> Result<(), MediaError> {
        let call = {
            let l = self.live();
            if l.listen_only {
                return Err(MediaError("listen-only call".into()));
            }
            if l.share.is_some() {
                return Err(MediaError("the screen is shared already".into()));
            }
            l.call.clone().ok_or_else(|| MediaError("no call".into()))?
        };
        let (track, sender) = call
            .share_frames()
            .await
            .map_err(|e| MediaError(e.to_string()))?;
        let track = Arc::new(track);
        let control = match share::listen(
            &socket,
            sender,
            Arc::clone(&track),
            tokio::runtime::Handle::current(),
            self.media_tx.clone(),
            Arc::clone(&self.live),
        ) {
            Ok(c) => c,
            Err(e) => {
                track.stop().await;
                return Err(MediaError(e.to_string()));
            }
        };
        self.live().share = Some(control);
        Ok(())
    }

    /// Stops sharing the screen (or waiting for it).
    pub fn stop_sharing(&self) {
        #[cfg(unix)]
        if let Some(c) = self.live().share.take() {
            c.stop();
        }
    }
}

/// A phone's screen from the system's capture: `ReplayKit`'s broadcast extension
/// connects to a socket in the app group's container and sends each frame as NV12: `"SBS1"`,
/// width, height, rotation (u32, little-endian), then the luma rows and the `CbCr` rows, packed.
#[cfg(unix)]
mod share {
    use std::{
        io::Read as _,
        net::Shutdown,
        os::unix::{
            fs::PermissionsExt as _,
            net::{UnixListener, UnixStream},
        },
        path::{Path, PathBuf},
        sync::{
            Arc, Mutex, PoisonError,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };

    use songbird_calls_media::{ScreenShare, VideoSender};
    use tokio::sync::mpsc::UnboundedSender;

    use super::{Live, MediaEvent};

    /// How long the system's sheet may wait for the person.
    const WAIT: Duration = Duration::from_secs(120);
    /// The largest frame taken (the extension scales to 1280 on the long side).
    const MAX_PIXELS: u32 = 1280 * 1280;

    /// A share going on: stopping it ends the extension's broadcast (its next write fails).
    pub(super) struct Control {
        cancel: Arc<AtomicBool>,
        stream: Arc<Mutex<Option<UnixStream>>>,
    }

    impl Control {
        pub(super) fn stop(&self) {
            self.cancel.store(true, Ordering::Relaxed);
            if let Some(s) = self
                .stream
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
            {
                let _ = s.shutdown(Shutdown::Both);
            }
        }
    }

    /// Listens on `path` and feeds the extension's frames into `sender` on a thread of its own
    /// until either side stops; then takes `track` out of the call.
    pub(super) fn listen(
        path: &Path,
        sender: VideoSender,
        track: Arc<ScreenShare>,
        rt: tokio::runtime::Handle,
        events: UnboundedSender<MediaEvent>,
        live: Arc<Mutex<Live>>,
    ) -> std::io::Result<Control> {
        let _ = std::fs::remove_file(path);
        let listener = UnixListener::bind(path)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        let control = Control {
            cancel: Arc::new(AtomicBool::new(false)),
            stream: Arc::new(Mutex::new(None)),
        };
        let (cancel, stream) = (Arc::clone(&control.cancel), Arc::clone(&control.stream));
        let path: PathBuf = path.to_owned();
        std::thread::Builder::new()
            .name("songbird-screen".into())
            .spawn(move || {
                let accepted = accept(&listener, &cancel);
                let _ = std::fs::remove_file(&path);
                if let Some(s) = accepted
                    && let Ok(reader) = s.try_clone()
                {
                    *stream.lock().unwrap_or_else(PoisonError::into_inner) = Some(s);
                    if !cancel.load(Ordering::Relaxed) {
                        let _ = events.send(MediaEvent::Sharing { on: true });
                        receive(reader, &sender);
                    }
                }
                stream.lock().unwrap_or_else(PoisonError::into_inner).take();
                // This share is over: forget it (unless a newer one took its place).
                {
                    let mut l = live.lock().unwrap_or_else(PoisonError::into_inner);
                    if l.share
                        .as_ref()
                        .is_some_and(|c| Arc::ptr_eq(&c.cancel, &cancel))
                    {
                        l.share = None;
                    }
                }
                rt.spawn(async move { track.stop().await });
                let _ = events.send(MediaEvent::Sharing { on: false });
            })?;
        Ok(control)
    }

    fn accept(listener: &UnixListener, cancel: &AtomicBool) -> Option<UnixStream> {
        let until = Instant::now() + WAIT;
        while Instant::now() < until && !cancel.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((s, _)) => {
                    s.set_nonblocking(false).ok()?;
                    return Some(s);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(_) => return None,
            }
        }
        None
    }

    fn receive(mut s: UnixStream, sender: &VideoSender) {
        let epoch = Instant::now();
        let mut header = [0u8; 16];
        let mut pixels = Vec::new();
        loop {
            if s.read_exact(&mut header).is_err() || &header[..4] != b"SBS1" {
                return;
            }
            // A word the header doesn't hold reads as 0, which the checks below refuse.
            let word = |i: usize| {
                header
                    .get(i..i + 4)
                    .and_then(|b| <[u8; 4]>::try_from(b).ok())
                    .map_or(0, u32::from_le_bytes)
            };
            let (width, height, rotation) = (word(4), word(8), word(12));
            if width == 0
                || height == 0
                || width % 2 != 0
                || height % 2 != 0
                || width.saturating_mul(height) > MAX_PIXELS
            {
                return;
            }
            let luma = usize::try_from(width * height).unwrap_or(0);
            pixels.resize(luma + luma / 2, 0);
            if s.read_exact(&mut pixels).is_err() {
                return;
            }
            let (y, uv) = pixels.split_at(luma);
            let at = i64::try_from(epoch.elapsed().as_micros()).unwrap_or(i64::MAX);
            let _ = sender.send_nv12_rotated(
                (width, height),
                (y, width),
                (uv, width),
                u16::try_from(rotation % 360).unwrap_or(0),
                at,
            );
        }
    }
}

/// A joined LiveKit room.
struct LiveKitRoom {
    call: Arc<Call>,
    identity: String,
    feed: Arc<Mutex<Feed>>,
    live: Arc<Mutex<Live>>,
}

impl Room for LiveKitRoom {
    fn identity(&self) -> String {
        self.identity.clone()
    }

    fn send_data(
        &self,
        topic: &str,
        payload: Vec<u8>,
        to: Option<String>,
    ) -> BoxFuture<'static, Result<(), MediaError>> {
        let (call, topic) = (Arc::clone(&self.call), topic.to_owned());
        Box::pin(async move {
            call.send_data(&topic, payload, to.as_deref())
                .await
                .map_err(|e| MediaError(e.to_string()))
        })
    }

    fn set_muted(&self, muted: bool) {
        self.call.set_microphone_muted(muted);
        let mut feed = self.feed.lock().unwrap_or_else(PoisonError::into_inner);
        if feed.room.ptr_eq(&Arc::downgrade(&self.call)) {
            feed.muted = muted;
        }
    }

    fn install_keys(&self, keys: &KeySource) -> Result<u32, MediaError> {
        self.call
            .install_epoch(keys)
            .map_err(|e| MediaError(e.to_string()))
    }

    fn send_with(&self, index: u32) {
        if let Err(e) = self.call.send_with(index) {
            log::warn!("a call's new key couldn't be used: {e}");
        }
    }

    fn set_key(&self, identity: &str, index: u32, key: &[u8; 32]) -> Result<(), MediaError> {
        self.call
            .set_key(identity, index, key)
            .map_err(|e| MediaError(e.to_string()))
    }

    fn set_low_data(&self, on: bool) {
        self.call.set_low_data(on);
    }

    fn close(&self) -> BoxFuture<'static, (u64, u64)> {
        let (call, feed) = (Arc::clone(&self.call), Arc::clone(&self.feed));
        forget(&self.live, &call);
        Box::pin(async move {
            // The async close may finish after a subsequent join.
            {
                let mut current = feed.lock().unwrap_or_else(PoisonError::into_inner);
                if current.room.ptr_eq(&Arc::downgrade(&call)) {
                    *current = Feed::default();
                }
            }
            // Read before leaving: the transports' counters go with the room (network usage).
            let traffic = call.traffic().await;
            if let Err(e) = call.close().await {
                log::info!("leaving a call's room: {e}");
            }
            traffic
        })
    }
}

/// The room `call` is over: its camera and share go with it.
fn forget(live: &Mutex<Live>, call: &Arc<Call>) {
    let mut l = live.lock().unwrap_or_else(PoisonError::into_inner);
    if l.call.as_ref().is_some_and(|c| Arc::ptr_eq(c, call)) {
        l.call = None;
        l.camera = None;
        l.camera_on = false;
        #[cfg(unix)]
        if let Some(c) = l.share.take() {
            c.stop();
        }
    }
}

/// Decodes someone's video into [`MediaEvent::Frame`]s, the newest only, until it ends.
fn show_video(identity: String, video: RemoteVideo, media: UnboundedSender<MediaEvent>) {
    let screen = video.is_screen();
    tokio::spawn(async move {
        let mut frames = Box::pin(video.latest_frames(VIDEO_FPS));
        while let Some(f) = frames.next().await {
            if f.width == 0 || f.height == 0 {
                continue;
            }
            let frame = MediaEvent::Frame {
                identity: identity.clone(),
                screen,
                width: f.width,
                height: f.height,
                rotation: f.rotation,
                pixels: f.pixels,
            };
            if media.send(frame).is_err() {
                return;
            }
        }
        let _ = media.send(MediaEvent::Off { identity, screen });
    });
}

/// What a room's event tells the app's media stream.
fn media_event(ev: &Event, own: &str, media: &UnboundedSender<MediaEvent>) {
    let event = match ev {
        Event::Muted {
            identity,
            video: true,
            muted: true,
        } => MediaEvent::Off {
            identity: identity.clone(),
            screen: false,
        },
        Event::Left(identity) => {
            let _ = media.send(MediaEvent::Off {
                identity: identity.clone(),
                screen: true,
            });
            MediaEvent::Off {
                identity: identity.clone(),
                screen: false,
            }
        }
        Event::Speaking(speakers) => MediaEvent::Speaking {
            identities: speakers.iter().map(|(i, _)| i.clone()).collect(),
            #[allow(
                clippy::as_conversions,
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "0 to 100"
            )]
            level: speakers
                .iter()
                .find(|(i, _)| i == own)
                .map_or(0, |(_, l)| (l.clamp(0.0, 1.0) * 100.0).round() as u8),
        },
        _ => return,
    };
    let _ = media.send(event);
}

/// A room's event as the core's, or `None` for what only media cares about.
fn room_event(
    ev: Event,
    remote: &UnboundedSender<(String, RemoteAudio)>,
    media: &UnboundedSender<MediaEvent>,
) -> Option<RoomEvent> {
    Some(match ev {
        Event::Joined(identity) => RoomEvent::Joined(identity),
        Event::Left(identity) => RoomEvent::Left(identity),
        Event::Decryption { identity, ok } => RoomEvent::Decryption { identity, ok },
        Event::Muted {
            identity,
            video: false,
            muted,
        } => RoomEvent::Muted { identity, muted },
        Event::Data {
            identity,
            topic,
            payload,
        } => RoomEvent::Data {
            identity,
            topic,
            payload,
        },
        Event::Reconnecting => RoomEvent::Reconnecting,
        Event::Reconnected => RoomEvent::Reconnected,
        Event::Ended { removed } => RoomEvent::Ended { removed },
        Event::Audio { identity, audio } => {
            // Nobody reading them is fine: platform audio plays them already.
            let _ = remote.send((identity.clone(), audio));
            // Their audio arriving means their microphone is on.
            RoomEvent::Muted {
                identity,
                muted: false,
            }
        }
        Event::Video { identity, video } => {
            show_video(identity, video, media.clone());
            return None;
        }
        Event::Muted { video: true, .. } | Event::Speaking(_) => return None,
    })
}

impl CallMedia for LiveKitMedia {
    fn join(
        &self,
        url: String,
        token: String,
        identity: String,
        keys: KeySource,
        options: MediaOptions,
    ) -> BoxFuture<'static, Result<(Arc<dyn Room>, UnboundedReceiver<RoomEvent>), MediaError>> {
        let MediaOptions {
            encrypt_data,
            low_data,
            listen_only,
        } = options;
        let (input, feed, remote) = (self.input, Arc::clone(&self.feed), self.remote_tx.clone());
        let (live, media) = (Arc::clone(&self.live), self.media_tx.clone());
        Box::pin(async move {
            let err = |e: songbird_calls_media::Error| MediaError(e.to_string());
            // Data packets are encrypted with the media (hellos travel there, §8.3), except a
            // call link's, which app-core seals itself.
            let (call, mut events) = Call::join_with(&url, &token, &identity, keys, encrypt_data)
                .await
                .map_err(err)?;
            let call = Arc::new(call);
            // Before anything is published, so the microphone starts small.
            call.set_low_data(low_data);
            if listen_only {
                feed.lock().unwrap_or_else(PoisonError::into_inner).sender = None;
            } else {
                match input {
                    AudioInput::Microphone => call.publish_microphone().await.map_err(err)?,
                    AudioInput::Pcm {
                        sample_rate,
                        channels,
                    } => {
                        let sender = call
                            .publish_audio(sample_rate, channels)
                            .await
                            .map_err(err)?;
                        *feed.lock().unwrap_or_else(PoisonError::into_inner) = Feed {
                            room: Arc::downgrade(&call),
                            sender: Some(sender),
                            muted: true,
                        };
                    }
                }
            }
            {
                // A new room: whatever the last one had is gone.
                let mut l = live.lock().unwrap_or_else(PoisonError::into_inner);
                *l = Live {
                    call: Some(Arc::clone(&call)),
                    listen_only,
                    ..Live::default()
                };
            }
            let (tx, rx) = mpsc::unbounded_channel();
            let own = call.identity().to_owned();
            let (ended_live, ended_call) = (Arc::clone(&live), Arc::clone(&call));
            tokio::spawn(async move {
                while let Some(ev) = events.recv().await {
                    media_event(&ev, &own, &media);
                    if matches!(ev, Event::Ended { .. }) {
                        forget(&ended_live, &ended_call);
                    }
                    if let Some(ev) = room_event(ev, &remote, &media)
                        && tx.send(ev).is_err()
                    {
                        break;
                    }
                }
            });
            let room: Arc<dyn Room> = Arc::new(LiveKitRoom {
                identity: call.identity().to_owned(),
                call,
                feed,
                live,
            });
            Ok((room, rx))
        })
    }
}
