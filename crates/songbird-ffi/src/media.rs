//! Call media for the core (D-0151): `songbird-calls-media` (LiveKit over libwebrtc) as the
//! core's [`CallMedia`]. The core decides who joins which room with which keys; this joins it,
//! sends this device's audio, and hands the room's events back.
//!
//! Audio comes from the device's microphone through libwebrtc's platform audio, which plays the
//! others too (the phones), or from PCM the process feeds ([`AudioInput::Pcm`]: the two-core
//! tests, which have no sound card, and sounds an app mixes in).

use std::sync::{Arc, Mutex, PoisonError};

use futures_util::future::BoxFuture;
use songbird_calls_media::{AudioSender, Call, Event, RemoteAudio};
use songbird_session::{CallMedia, KeySource, MediaError, Room, RoomEvent};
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
    sender: Option<AudioSender>,
    muted: bool,
}

/// LiveKit as the core's call media.
pub struct LiveKitMedia {
    input: AudioInput,
    feed: Arc<Mutex<Feed>>,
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
        Self {
            input,
            feed: Arc::new(Mutex::new(Feed::default())),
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
}

/// A joined LiveKit room.
struct LiveKitRoom {
    call: Arc<Call>,
    identity: String,
    feed: Arc<Mutex<Feed>>,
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
        self.feed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .muted = muted;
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

    fn close(&self) -> BoxFuture<'static, ()> {
        let (call, feed) = (Arc::clone(&self.call), Arc::clone(&self.feed));
        Box::pin(async move {
            feed.lock().unwrap_or_else(PoisonError::into_inner).sender = None;
            if let Err(e) = call.close().await {
                log::info!("leaving a call's room: {e}");
            }
        })
    }
}

/// A room's event as the core's, or `None` for what only media cares about.
fn room_event(ev: Event, remote: &UnboundedSender<(String, RemoteAudio)>) -> Option<RoomEvent> {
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
        Event::Muted { video: true, .. } | Event::Video { .. } | Event::Speaking(_) => {
            return None;
        }
    })
}

impl CallMedia for LiveKitMedia {
    fn join(
        &self,
        url: String,
        token: String,
        identity: String,
        keys: KeySource,
        encrypt_data: bool,
    ) -> BoxFuture<'static, Result<(Arc<dyn Room>, UnboundedReceiver<RoomEvent>), MediaError>> {
        let (input, feed, remote) = (self.input, Arc::clone(&self.feed), self.remote_tx.clone());
        Box::pin(async move {
            let err = |e: songbird_calls_media::Error| MediaError(e.to_string());
            // Data packets are encrypted with the media (hellos travel there, §8.3), except a
            // call link's, which app-core seals itself (D-0153).
            let (call, mut events) = Call::join_with(&url, &token, &identity, keys, encrypt_data)
                .await
                .map_err(err)?;
            let call = Arc::new(call);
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
                    feed.lock().unwrap_or_else(PoisonError::into_inner).sender = Some(sender);
                }
            }
            let (tx, rx) = mpsc::unbounded_channel();
            tokio::spawn(async move {
                while let Some(ev) = events.recv().await {
                    if let Some(ev) = room_event(ev, &remote)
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
            });
            Ok((room, rx))
        })
    }
}
