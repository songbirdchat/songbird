//! Voice messages: the bubble that plays one (its real waveform filling as it plays, the time
//! left, the unplayed dot, the speed) and the recorder's bar that takes the composer's place
//! while one is recorded (`songbird-recorder`, 16 kHz mono WAV).

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, FocusHandle, KeyDownEvent, Role, SharedString,
    Task, Window, div, prelude::*, pulsating_between, px,
};
use songbird_design_tokens as dt;
use songbird_session::{MessageBody, MessageItem, OutgoingFile};

use super::sound::{self, Clip, Player};
use super::store::{FileRef, redraw, store};
use crate::core::model::{attempt, core, model, send};
use crate::design::parts::Spoken as _;
use crate::design::time::length;
use crate::design::{Icon, Look, c, capsule, icon_btn, look, shadow, text, toast};

/// How many bars a bubble's waveform has.
const BARS: usize = 36;
/// The speeds a press on the speed goes through.
const SPEEDS: [f32; 3] = [1., 1.5, 2.];

/// The voice message that plays, and the speed the person last chose.
pub struct Playing {
    now: Option<Now>,
    speed: f32,
}

impl Default for Playing {
    fn default() -> Self {
        Self {
            now: None,
            speed: 1.,
        }
    }
}

struct Now {
    file: FileRef,
    state: State,
    _work: Task<()>,
}

enum State {
    /// Fetching and decoding.
    Loading,
    /// On the output.
    Ready {
        /// The sound as it was recorded.
        clip: Clip,
        player: Player,
        /// The speed of the clip the player holds.
        speed: f32,
    },
}

/// Where a bubble's note is.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    /// Not the one chosen.
    Idle,
    /// Being fetched.
    Loading,
    /// Chosen: `at` seconds in, sounding or paused.
    At { secs: f32, sounding: bool },
}

impl Playing {
    /// Where the note in `file` is.
    pub fn place(&self, file: FileRef) -> Place {
        match &self.now {
            Some(now) if now.file == file => match &now.state {
                State::Loading => Place::Loading,
                State::Ready { player, speed, .. } => Place::At {
                    secs: player.at() * speed,
                    sounding: player.playing(),
                },
            },
            _ => Place::Idle,
        }
    }

    /// The speed, as its button shows it: "1×", "1.5×", "2×".
    pub fn speed_label(&self) -> String {
        if (self.speed - self.speed.round()).abs() < 0.01 {
            format!("{:.0}×", self.speed)
        } else {
            format!("{:.1}×", self.speed)
        }
    }
}

/// Plays the note in `message`, or pauses it, or goes on with it.
pub fn toggle(message: &MessageItem, cx: &mut App) {
    let file = FileRef::of(message);
    let store = store(cx);
    // (chosen, resumed)
    let (chosen, resumed) = store.update(cx, |s, _| match &s.voice.now {
        Some(Now {
            file: f,
            state: State::Ready { player, .. },
            ..
        }) if *f == file => {
            if player.playing() {
                player.pause();
                (true, false)
            } else {
                player.resume();
                (true, true)
            }
        }
        Some(now) => (now.file == file, false),
        None => (false, false),
    });
    if resumed {
        // The ticks stopped with the pause; they go on with the note.
        let ticks = cx.spawn(async move |cx| follow(file, cx).await);
        store.update(cx, |s, _| {
            if let Some(now) = s.voice.now.as_mut().filter(|n| n.file == file) {
                now._work = ticks;
            }
        });
    }
    if chosen {
        redraw(cx);
    } else {
        play(message, cx);
    }
}

/// Moves the note's place along while it sounds, and plays the next note at its end. Ends
/// when the note is paused (nothing moves, so nothing needs drawing), stopped or replaced.
async fn follow(file: FileRef, cx: &mut gpui_kit::AsyncApp) {
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(66))
            .await;
        if !cx.update(|cx| step(file, cx)) {
            break;
        }
    }
}

/// Stops whatever plays.
pub fn stop(cx: &mut App) {
    store(cx).update(cx, |s, _| s.voice.now = None);
    redraw(cx);
}

fn play(message: &MessageItem, cx: &mut App) {
    let file = FileRef::of(message);
    if let MessageBody::Voice { played: false, .. } = message.body
        && !message.mine
    {
        let (author, id) = (message.author, message.id);
        attempt(
            cx,
            "Couldn't mark the voice message as played",
            move |core| async move { core.mark_played(author, id).await },
        );
    }
    let store = store(cx);
    let speed = store.read(cx).voice.speed;
    let core = core(cx);
    let work = Arc::clone(&core);
    let fetched = core.spawn(async move { work.file(file.author, file.id, file.idx).await });
    let work = cx.spawn(async move |cx| {
        let clips = match fetched.await {
            Ok(Ok(bytes)) => {
                cx.background_executor()
                    .spawn(async move {
                        let clip = sound::decode(bytes)?;
                        let fast = sound::stretch(&clip, speed);
                        Some((clip, fast))
                    })
                    .await
            }
            _ => None,
        };
        cx.update(|cx| ready(file, clips, speed, cx));
        follow(file, cx).await;
    });
    store.update(cx, |s, _| {
        s.voice.now = Some(Now {
            file,
            state: State::Loading,
            _work: work,
        });
    });
    redraw(cx);
}

fn ready(file: FileRef, clips: Option<(Clip, Clip)>, speed: f32, cx: &mut App) {
    let store = store(cx);
    let played = store.update(cx, |s, _| {
        let Some(now) = s.voice.now.as_mut().filter(|n| n.file == file) else {
            return true;
        };
        let Some((clip, fast)) = clips else {
            return false;
        };
        match Player::start(fast, 0.) {
            Some(player) => {
                now.state = State::Ready {
                    clip,
                    player,
                    speed,
                };
                true
            }
            None => false,
        }
    });
    if !played {
        store.update(cx, |s, _| s.voice.now = None);
        toast::show("Couldn't play the voice message.", cx);
    }
    redraw(cx);
}

/// One tick of the note in `file`; answers whether to tick on: it still is the chosen one,
/// still loading or sounding.
fn step(file: FileRef, cx: &mut App) -> bool {
    let store = store(cx);
    let (chosen, sounding, ended) = match &store.read(cx).voice.now {
        Some(Now { file: f, state, .. }) if *f == file => match state {
            State::Loading => (false, false, false),
            State::Ready { player, .. } => (true, player.playing(), player.ended()),
        },
        _ => return false,
    };
    if !chosen {
        return false;
    }
    if ended {
        let next = store.read_with(cx, |s, _| {
            let at = s
                .open
                .messages
                .iter()
                .position(|m| m.author == file.author && m.id == file.id)?;
            s.open
                .messages
                .get(at + 1)
                .filter(|m| matches!(m.body, MessageBody::Voice { .. }) && !m.removed)
                .cloned()
        });
        match next {
            // Starting the next note replaces this one (and this loop with it).
            Some(next) => play(&next, cx),
            None => stop(cx),
        }
        return false;
    }
    if sounding {
        redraw(cx);
    }
    // Paused: `toggle` starts the ticks again when it goes on.
    sounding
}

/// The next speed: 1×, 1.5×, 2×, and round again. A note that plays goes on at it, at the
/// same pitch.
pub fn next_speed(cx: &mut App) {
    let store = store(cx);
    let change = store.update(cx, |s, _| {
        let at = SPEEDS
            .iter()
            .position(|v| (v - s.voice.speed).abs() < 0.01)
            .unwrap_or(0);
        let speed = SPEEDS[(at + 1) % SPEEDS.len()];
        s.voice.speed = speed;
        match &s.voice.now {
            Some(Now {
                file,
                state: State::Ready { clip, .. },
                ..
            }) => Some((*file, clip.clone(), speed)),
            _ => None,
        }
    });
    redraw(cx);
    let Some((file, clip, speed)) = change else {
        return;
    };
    cx.spawn(async move |cx| {
        let fast = cx
            .background_executor()
            .spawn(async move { sound::stretch(&clip, speed) })
            .await;
        cx.update(|cx| {
            store.update(cx, |s, _| {
                if let Some(now) = s.voice.now.as_mut()
                    && now.file == file
                    && let State::Ready {
                        player, speed: was, ..
                    } = &mut now.state
                {
                    let secs = player.at() * *was;
                    player.swap(fast, secs / speed);
                    *was = speed;
                }
            });
            redraw(cx);
        });
    })
    .detach();
}

/// `waveform` as [`BARS`] heights from 0 to 1: each bar is the loudest of its share.
fn bars(waveform: &[u8]) -> [f32; BARS] {
    let mut out = [0.12_f32; BARS];
    if waveform.is_empty() {
        return out;
    }
    for (i, bar) in out.iter_mut().enumerate() {
        let from = i * waveform.len() / BARS;
        let to = ((i + 1) * waveform.len() / BARS)
            .max(from + 1)
            .min(waveform.len());
        let loudest = waveform[from.min(waveform.len() - 1)..to]
            .iter()
            .copied()
            .max()
            .unwrap_or(0);
        *bar = (f32::from(loudest) / 255.).max(0.12);
    }
    out
}

/// A voice message's body: Play or Pause, the waveform, the time left.
pub fn body(
    message: &MessageItem,
    secs: u32,
    played: bool,
    waveform: &[u8],
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let ink = super::bubbles::ink(message, l);
    if message.removed {
        return super::bubbles::gone(
            "This voice message was deleted from this device to free space.",
            ink,
        );
    }
    let file = FileRef::of(message);
    let store = store(cx);
    let (place, speed, upload) = {
        let s = store.read(cx);
        (
            s.voice.place(file),
            s.voice.speed_label(),
            s.upload(&message.id),
        )
    };
    #[allow(clippy::cast_precision_loss, reason = "a voice message's seconds")]
    let total = secs.max(1) as f32;
    let (fraction, left, sounding, chosen) = match place {
        Place::At { secs: at, sounding } => (
            (at / total).clamp(0., 1.),
            (total - at).max(0.),
            sounding,
            true,
        ),
        Place::Idle | Place::Loading => (0., total, false, false),
    };
    let reduced = !model(cx).read(cx).settings.animations;
    let play = message.clone();
    let button: AnyElement = if place == Place::Loading {
        div()
            .size(px(36.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(crate::design::spinner(18., l, reduced))
            .into_any_element()
    } else {
        icon_btn(
            "voice-play",
            if sounding { Icon::Pause } else { Icon::Play },
            if sounding {
                "Pause voice message"
            } else {
                "Play voice message"
            },
        )
        .sized(36., 18.)
        .ink(ink)
        .on_click(move |_, _, cx| toggle(&play, cx))
        .into_any_element()
    };
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "bars"
    )]
    let filled = (fraction * BARS as f32).round() as usize;
    let wave = div().h(px(28.)).flex().items_center().gap(px(2.)).children(
        bars(waveform).into_iter().enumerate().map(|(i, height)| {
            div()
                .w(px(3.))
                .h(px((height * 26.).max(3.)))
                .rounded_full()
                .bg(c(if i < filled { ink } else { ink.opacity(0.35) }))
        }),
    );
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "whole seconds"
    )]
    let clock = length(left.round() as u64);
    let under = match upload {
        Some(progress) if progress.paused => "Paused".to_owned(),
        Some(progress) => format!("Sending, {}%", progress.percent()),
        None => clock,
    };
    let mut foot = div().flex().items_center().gap_2().child(text(
        under,
        dt::font::CAPTION,
        16.,
        ink.opacity(0.7),
    ));
    if !played && !message.mine {
        foot = foot.child(
            div()
                .id("voice-unplayed")
                .spoken("Not played yet")
                .size(px(8.))
                .rounded_full()
                .bg(c(l.p.primary)),
        );
    }
    if chosen {
        foot = foot.child(div().flex_1()).child(
            div()
                .id("voice-speed")
                .role(Role::Button)
                .aria_label(SharedString::from(format!("Playback speed, {speed}")))
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .px_2()
                .rounded_full()
                .bg(c(ink.opacity(0.14)))
                .focus_visible(move |s| s.shadow(crate::design::ring(l)))
                .on_click(|_, _, cx| next_speed(cx))
                .child(
                    text(speed, dt::font::CAPTION, 18., ink)
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD),
                ),
        );
    }
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(button)
        .child(div().flex().flex_col().gap(px(2.)).child(wave).child(foot))
        .into_any_element()
}

/// A recording in progress.
pub struct Recording {
    chat: songbird_session::SendTarget,
    recorder: songbird_recorder::Recorder,
    /// The level every tenth of a second, newest last.
    levels: Vec<f32>,
    focus: FocusHandle,
    _tick: Task<()>,
}

/// How many levels the bar shows.
const LEVELS: usize = 48;

/// Starts recording a voice message for `chat`.
pub fn start_recording(chat: songbird_session::SendTarget, window: &mut Window, cx: &mut App) {
    let store = store(cx);
    if store.read(cx).recording.is_some() {
        return;
    }
    stop(cx);
    let recorder = match songbird_recorder::Recorder::start() {
        Ok(recorder) => recorder,
        Err(songbird_recorder::RecordError::NoMicrophone) => {
            toast::show(
                "Allow Songbird to use the microphone, then record again.",
                cx,
            );
            return;
        }
        Err(e) => {
            log::warn!("recorder: {e}");
            toast::show("The microphone couldn't be opened.", cx);
            return;
        }
    };
    let tick = cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let going = cx.update(|cx| {
                let store = super::store::store(cx);
                let going = store.update(cx, |s, _| match s.recording.as_mut() {
                    Some(r) if !r.recorder.is_full() => {
                        r.levels.push(r.recorder.level());
                        if r.levels.len() > LEVELS {
                            r.levels.remove(0);
                        }
                        true
                    }
                    _ => false,
                });
                redraw(cx);
                going
            });
            if !going {
                break;
            }
        }
    });
    let focus = cx.focus_handle();
    window.focus(&focus, cx);
    store.update(cx, |s, _| {
        s.recording = Some(Recording {
            chat,
            recorder,
            levels: Vec::new(),
            focus,
            _tick: tick,
        });
    });
    redraw(cx);
}

pub(super) fn cancel_for(target: songbird_session::SendTarget, cx: &mut App) {
    if store(cx)
        .read(cx)
        .recording
        .as_ref()
        .is_some_and(|r| r.chat == target)
    {
        cancel(cx);
    }
}

/// Throws the recording away.
fn cancel(cx: &mut App) {
    store(cx).update(cx, |s, _| s.recording = None);
    redraw(cx);
}

/// Stops the recording and sends it.
fn finish(cx: &mut App) {
    let Some(recording) = store(cx).update(cx, |s, _| s.recording.take()) else {
        return;
    };
    redraw(cx);
    let chat = recording.chat;
    let Some(note) = recording.recorder.finish() else {
        toast::show("Too short to send.", cx);
        return;
    };
    let file = OutgoingFile {
        bytes: note.wav,
        mime: "audio/wav".to_owned(),
        name: "voice.wav".to_owned(),
        duration_ms: note.duration_ms,
        voice: true,
        waveform: note.waveform,
        ..OutgoingFile::default()
    };
    send(
        cx,
        move |core| async move { core.send_files(chat, vec![file], String::new()).await },
        |sent, cx| {
            if let Err(e) = sent {
                log::warn!("voice message: {e}");
                toast::show("Couldn't send the voice message.", cx);
            }
        },
    );
}

/// The recorder's bar: Delete, the red dot and the clock, the level as it was, Send.
pub fn bar(
    chat: songbird_session::SendTarget,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let l = look(window, cx);
    let store = store(cx);
    let reduced = !model(cx).read(cx).settings.animations;
    let s = store.read(cx);
    let recording = s.recording.as_ref().filter(|r| r.chat == chat)?;
    let secs = u64::from(recording.recorder.elapsed_ms() / 1000);
    let full = recording.recorder.is_full();
    let clock = length(secs);
    let dot = div()
        .size(px(10.))
        .flex_none()
        .rounded_full()
        .bg(c(l.p.destructive));
    let dot: AnyElement = if reduced || full {
        dot.into_any_element()
    } else {
        dot.with_animation(
            "breath",
            Animation::new(Duration::from_millis(1200))
                .repeat()
                .with_easing(pulsating_between(0.35, 1.)),
            |dot, t| dot.opacity(t),
        )
        .into_any_element()
    };
    let levels = div()
        .flex_1()
        .min_w_0()
        .h(px(28.))
        .flex()
        .items_center()
        .justify_end()
        .gap(px(2.))
        .overflow_hidden()
        .children(recording.levels.iter().map(|level| {
            div()
                .w(px(3.))
                .flex_none()
                .h(px((level.sqrt() * 26.).clamp(3., 26.)))
                .rounded_full()
                .bg(c(l.p.muted_foreground))
        }));
    let spoken = if full {
        format!("Recording stopped at {clock}, the longest a voice message can be")
    } else {
        "Recording voice message".to_owned()
    };
    Some(
        div()
            .flex_none()
            .px_3()
            .pb_3()
            .pt_1()
            .child(
                capsule(l)
                    .id("recorder")
                    .role(Role::Group)
                    .aria_label(SharedString::from(spoken))
                    .track_focus(&recording.focus)
                    .on_key_down(
                        |event: &KeyDownEvent, _, cx| match event.keystroke.key.as_str() {
                            "escape" => {
                                cancel(cx);
                                toast::show("Voice message cancelled", cx);
                                cx.stop_propagation();
                            }
                            "enter" => {
                                finish(cx);
                                cx.stop_propagation();
                            }
                            _ => {}
                        },
                    )
                    .h_auto()
                    .min_h(px(l.m.capsule_h))
                    .rounded(px(l.r.sheet))
                    .shadow(shadow(l.p.foreground, 0.08, 2., 8.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .p(px(4.))
                    .child(
                        icon_btn("recorder-delete", Icon::Trash, "Delete recording")
                            .ink(l.p.destructive)
                            .on_click(|_, _, cx| {
                                cancel(cx);
                                toast::show("Voice message cancelled", cx);
                            }),
                    )
                    .child(dot)
                    .child(
                        div()
                            .id("recorder-clock")
                            .spoken(SharedString::from(clock.clone()))
                            .child(text(clock, dt::font::BODY_DESKTOP, 20., l.p.foreground)),
                    )
                    .when(full, |el| {
                        el.child(text(
                            "Longest voice message",
                            dt::font::SMALL,
                            18.,
                            l.p.muted_foreground,
                        ))
                    })
                    .child(levels)
                    .child(
                        icon_btn("recorder-send", Icon::Send, "Send voice message")
                            .ink(l.p.primary)
                            .on_click(|_, _, cx| finish(cx)),
                    ),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waveform_becomes_its_bars() {
        assert!(bars(&[]).iter().all(|b| (*b - 0.12).abs() < 0.001));
        let ramp: Vec<u8> = (0..=255).collect();
        let b = bars(&ramp);
        assert!(b[0] < b[BARS - 1]);
        assert!((b[BARS - 1] - 1.).abs() < 0.01);
        // Fewer samples than bars still fill every bar.
        let few = bars(&[255, 0, 255]);
        assert!(few.iter().all(|b| *b >= 0.12));
    }
}
