//! User-initiated, muted previews. Keep at most two short strips of downsampled
//! frames, never a clip-sized collection of decoded images.
use super::{Edit, Texture, initial, texture, video};
use gpui_kit::Context;
use std::{sync::Arc, time::Duration};

const FPS: u32 = 8;
const TICK: u32 = 1000 / FPS;
const BATCH: u32 = 24;

pub(crate) struct Motion {
    source: Arc<video::Source>,
    edit: Edit,
    pub(crate) frame: Texture,
    pub(crate) playing: bool,
    pub(crate) advanced: bool,
    pub(super) at: u32,
    pub(crate) failed: bool,
    generation: u64,
}

impl Motion {
    /// Called off-thread. The first poster alone must never count as a view.
    pub(crate) fn story(bytes: Vec<u8>) -> Option<Self> {
        let source = video::open(&bytes).ok()?;
        let info = source.info;
        if info.duration_ms == 0 {
            return None;
        }
        let edit = initial(info.duration_ms, true);
        let frame = texture(&video::preview(&source, &edit, 0).ok()?).ok()?;
        Some(Self::new(Arc::new(source), edit, 0, frame))
    }

    /// A clip's first frame as a JPEG. Called off-thread.
    pub(crate) fn poster(bytes: &[u8]) -> Option<Vec<u8>> {
        let source = video::open(bytes).ok()?;
        let edit = initial(source.info.duration_ms, true);
        video::preview(&source, &edit, 0).ok()
    }

    pub(super) fn new(source: Arc<video::Source>, edit: Edit, at: u32, frame: Texture) -> Self {
        Self {
            source,
            edit,
            frame,
            at,
            playing: false,
            advanced: false,
            failed: false,
            generation: 0,
        }
    }

    pub(crate) fn pause(&mut self, cx: &mut Context<Self>) {
        self.playing = false;
        self.generation += 1;
        cx.notify();
    }

    pub(crate) fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.playing {
            self.pause(cx);
            return;
        }
        self.generation += 1;
        self.playing = true;
        self.failed = false;
        let generation = self.generation;
        let edit = self.edit.clone();
        let data = self.source.clone();
        let start = if self.at.saturating_add(TICK) >= edit.end_ms {
            edit.start_ms
        } else {
            self.at
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let executor = cx.background_executor().clone();
            let decode = |start| {
                let bytes = data.clone();
                let range = edit.clone();
                executor.spawn(async move {
                    video::preview_strip(&bytes, &range, start, FPS, BATCH)?
                        .iter()
                        .map(|jpeg| texture(jpeg))
                        .collect::<Result<Vec<_>, String>>()
                })
            };
            let mut cursor = start;
            let mut next = decode(start);
            let mut shown = 0;
            let failed = 'play: loop {
                let Ok(frames) = next.await else { break true };
                if frames.is_empty() {
                    break shown == 0;
                }
                let more = cursor.saturating_add(BATCH * TICK);
                // Only start the next job while the owner still wants playback.
                if !this
                    .update(cx, |v, _| v.generation == generation)
                    .unwrap_or_default()
                {
                    return;
                }
                let queued =
                    (more < edit.end_ms && frames.len() == BATCH as usize).then(|| decode(more));
                for frame in frames {
                    if cursor >= edit.end_ms {
                        break 'play false;
                    }
                    let active = this
                        .update(cx, |v, cx| {
                            if generation != v.generation {
                                return false;
                            }
                            if crate::lock::is_locked(cx) {
                                v.pause(cx);
                                return false;
                            }
                            v.frame = frame;
                            v.at = cursor;
                            v.advanced |= shown > 0;
                            cx.notify();
                            true
                        })
                        .unwrap_or_default();
                    if !active {
                        return;
                    }
                    shown += 1;
                    cursor += TICK;
                    executor.timer(Duration::from_millis(u64::from(TICK))).await;
                }
                let Some(job) = queued else { break false };
                next = job;
            };
            let _gone = this.update(cx, |v, cx| {
                if v.generation == generation {
                    v.playing = false;
                    v.failed = failed;
                    v.at = v.edit.start_ms;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
