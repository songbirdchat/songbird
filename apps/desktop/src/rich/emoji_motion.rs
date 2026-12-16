//! A message of one emoji, animated (D-0337): Google's Animated Noto Emoji from the core, drawn
//! on the CPU (`lottie.rs`) off the main thread at the screen's scale, kept for the few emoji
//! last shown. It plays once when the message is new (sent or just arrived) and again on a
//! click, then rests on its first frame; Reduce Motion and Songbird's Animations setting show
//! the first frame only.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::{
    AnyElement, App, AsyncApp, Global, ImageSource, MouseButton, ObjectFit, Role, SharedString,
    Window, canvas, div, img, prelude::*, px,
};
use songbird_design_tokens as dt;

use super::lottie;
use super::stickers::motion::{self, Decoded, Sticker};
use crate::design::text;

/// The emoji's side on screen, in points.
pub const SIDE: f32 = 112.;
/// How many emoji's frames are kept, and how many messages' players.
const MOST_DRAWN: usize = 8;
const MOST_PLAYERS: usize = 64;
/// A message this young when first drawn is new: it plays.
const NEW_MS: u64 = 15_000;

#[derive(Default)]
struct Cache {
    drawn: HashMap<(String, u32), Option<Decoded>>,
    drawn_order: VecDeque<(String, u32)>,
    pending: HashSet<(String, u32)>,
    players: HashMap<[u8; 16], Sticker>,
    players_order: VecDeque<[u8; 16]>,
}

impl Global for Cache {}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Whether a message that is exactly `text` animates.
#[must_use]
pub fn animates(text: &str) -> bool {
    songbird_session::emoji::has_animation(text)
}

/// The emoji `text` of message `message` (sent at `sent_ms`), animated, [`SIDE`] points a side.
pub fn single(
    text_of: &str,
    message: [u8; 16],
    sent_ms: u64,
    ink: dt::Rgba,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if !cx.has_global::<Cache>() {
        cx.set_global(Cache::default());
    }
    let emoji = text_of.trim().to_owned();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a picture's side in pixels"
    )]
    let side = (SIDE * window.scale_factor()).round() as u32;
    let key = (emoji.clone(), side);
    let player = cx.global::<Cache>().players.get(&message).cloned();
    let player = player.or_else(|| {
        let decoded = cx.global::<Cache>().drawn.get(&key).cloned().flatten()?;
        let fresh = now_ms().saturating_sub(sent_ms) < NEW_MS;
        let player = Sticker::once(decoded, fresh);
        let cache = cx.global_mut::<Cache>();
        cache.players.insert(message, player.clone());
        cache.players_order.push_back(message);
        if cache.players_order.len() > MOST_PLAYERS
            && let Some(old) = cache.players_order.pop_front()
            && let Some(gone) = cache.players.remove(&old)
        {
            gone.release(cx);
        }
        Some(player)
    });
    if player.is_none() && !cx.global::<Cache>().drawn.contains_key(&key) {
        draw_later(key, cx);
    }
    let label = SharedString::from(
        super::emoji_prefs::entry_of(&emoji).map_or_else(|| emoji.clone(), |e| e.name.clone()),
    );
    let body: AnyElement = match player {
        Some(player) => moving(player, cx),
        None => text(emoji, SIDE * 0.7, SIDE, ink).into_any_element(),
    };
    div()
        .id(SharedString::from(format!(
            "emoji-motion-{}",
            crate::shell::nav::hex(&message)
        )))
        .role(Role::Image)
        .aria_label(label)
        .size(px(SIDE))
        .flex()
        .items_center()
        .justify_center()
        .child(body)
        .into_any_element()
}

/// Draws `key`'s frames off the main thread.
fn draw_later(key: (String, u32), cx: &mut App) {
    if !cx.global_mut::<Cache>().pending.insert(key.clone()) {
        return;
    }
    let (emoji, side) = key.clone();
    let task = cx.background_spawn(async move {
        let json = songbird_session::emoji::animation(&emoji)?;
        let drawn = lottie::draw(&json, side)?;
        Decoded::from_rgba(&drawn.frames, drawn.delays, drawn.side)
    });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let decoded = task.await;
        cx.update(|cx| {
            let cache = cx.global_mut::<Cache>();
            cache.pending.remove(&key);
            cache.drawn.insert(key.clone(), decoded);
            cache.drawn_order.push_back(key);
            if cache.drawn_order.len() > MOST_DRAWN
                && let Some(old) = cache.drawn_order.pop_front()
            {
                cache.drawn.remove(&old);
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The frame due now; while it plays, the view is drawn again when the next one is due. A
/// click plays it again.
fn moving(player: Sticker, cx: &App) -> AnyElement {
    let now = player.now(motion::rests(cx));
    let picture = img(ImageSource::Render(now.frame))
        .size_full()
        .object_fit(ObjectFit::Contain);
    let drawn = player.clone();
    let pressed = player;
    let next = now.next;
    div()
        .size_full()
        .relative()
        .cursor_pointer()
        .child(picture)
        .child(
            canvas(
                move |_, window, cx| {
                    let view = window.current_view();
                    drawn.drawn_in(view);
                    if let Some(wait) = next
                        && drawn.wake()
                    {
                        let woken = drawn.clone();
                        cx.spawn(async move |cx: &mut AsyncApp| {
                            cx.background_executor().timer(wait).await;
                            woken.woken();
                            cx.update(|cx| cx.notify(view));
                        })
                        .detach();
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_0(),
        )
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            if pressed.replay() {
                pressed.redraw(cx);
            }
        })
        .into_any_element()
}
