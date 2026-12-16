//! Live locations (D-0318) as this desktop shows them: a live location's bubble, with the
//! sharer's avatar where they are now, and a chat's live map, with everyone sharing there.
//!
//! A desktop doesn't share its own live location (as WhatsApp's can't): it has no position to
//! follow. It shows the shares of everyone else, and of this account's phones. A share moves
//! as its updates arrive (the core's event for the chat) and is read again every 30 seconds,
//! so "updated 2 min ago" and the end stay true without one.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Div, FontWeight, Role, SharedString,
    Subscription, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{
    CoreError, CoreEvent, LiveShare, LiveState, MessageItem, Received, distance_m,
};

use super::bubbles::pressable;
use super::map::{self, Geo, Moving};
use super::store::store;
use crate::core::model::{attempt, model, run};
use crate::design::time::{day_of, now_ms, time_label};
use crate::design::{
    INSET_AVATAR, Icon, Look, avatar, button, c, footnote, group, look, overlay, row, text, wash,
};
use crate::shell::nav::hex;

/// How often a live location is read again while it shows in the chat.
pub const REFRESH: Duration = Duration::from_secs(30);
/// How often the live map reads who is sharing (the phones' 5 s).
const MAP_REFRESH: Duration = Duration::from_secs(5);
/// How long a pin takes to glide to where its sharer moved (the phones' 1.8 s).
const GLIDE: Duration = Duration::from_millis(1_800);
/// A move longer than this jumps rather than glides across the map.
const GLIDE_MAX_M: f64 = 50_000.;
/// A bubble's width (the cards').
const CARD_W: f32 = 256.;
/// The live map's sheet, and its list of people beside the map.
const SHEET_W: f32 = 900.;
const LIST_W: f32 = 280.;
/// An avatar pin's photo.
const PIN: f32 = 36.;
/// Accuracy worse than this many metres shows as a halo around the pin.
const HALO_FROM_M: u32 = 30;
/// How long a fix of this computer counts for "how far" in the live map.
const FIX_FRESH: Duration = Duration::from_secs(600);

/// "just now", "3 min ago", "2 h ago" (the phones' words).
fn ago(updated_ms: u64, now: u64) -> String {
    let secs = now.saturating_sub(updated_ms) / 1_000;
    match secs {
        0..60 => "just now".to_owned(),
        60..3_600 => format!("{} min ago", secs / 60),
        _ => format!("{} h ago", secs / 3_600),
    }
}

/// "12 min left", "1 h 20 min left", "8 h left", "ending" (the phones' words).
fn left(ends_ms: u64, now: u64) -> String {
    let mins = ends_ms.saturating_sub(now).div_ceil(60_000);
    match mins {
        0 => "ending".to_owned(),
        1..60 => format!("{mins} min left"),
        _ if mins.is_multiple_of(60) => format!("{} h left", mins / 60),
        _ => format!("{} h {} min left", mins / 60, mins % 60),
    }
}

/// "540 m", "1.2 km", "14 km" (the phones' words).
#[allow(
    clippy::cast_possible_truncation,
    reason = "a distance on Earth in metres"
)]
fn distance(metres: f64) -> String {
    if metres < 1_000. {
        format!("{} m", ((metres / 10.).round() as i64) * 10)
    } else if metres < 10_000. {
        format!("{:.1} km", metres / 1_000.)
    } else {
        format!("{} km", (metres / 1_000.).round() as i64)
    }
}

/// `words` with a capital first letter, to begin a line.
fn capital(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Where a pin is now on its way from `from` to `to` (started at `at`): smoothstep over
/// [`GLIDE`], as the phones; the whole way at once when `still` or the move is very long.
fn glided(from: Geo, to: Geo, at: Instant, still: bool) -> (Geo, bool) {
    let t = at.elapsed().as_secs_f64() / GLIDE.as_secs_f64();
    if still || t >= 1. || distance_m((from.lat, from.lon), (to.lat, to.lon)) > GLIDE_MAX_M {
        return (to, false);
    }
    let e = t * t * (3. - 2. * t);
    (
        Geo {
            lat: from.lat + (to.lat - from.lat) * e,
            lon: from.lon + (to.lon - from.lon) * e,
        },
        true,
    )
}

/// Whether a live location is still running now (its end passes on this clock too, whatever
/// the sharer's device does).
#[must_use]
pub fn running(live: &LiveState, now: u64) -> bool {
    live.running && live.ends_ms > now
}

/// What account `id` is called, and whether it is this account.
pub(super) fn who(id: [u8; 16], cx: &mut App) -> (String, bool) {
    let model = model(cx);
    let (me, mine) = {
        let m = model.read(cx);
        (m.me() == Some(id), m.profile.name.clone())
    };
    if me {
        return (mine, true);
    }
    let name = store(cx).update(cx, |s, cx| s.name(id, cx));
    if !name.is_empty() {
        return (name, false);
    }
    // A 1:1 chat's ID is the other account's: its title is their name before the profile is
    // read (the chat view's rule too).
    let title = model.read(cx).chat(id).map(|c| c.title.clone());
    (title.unwrap_or_default(), false)
}

/// A sharer's pin: their avatar in a white ring, its tail's tip on where they are (`x`, `y`
/// in the map), and a halo as wide as the fix's accuracy when it is poor. Grey once ended.
#[allow(
    clippy::too_many_arguments,
    reason = "who, where, how sure, and how it looks"
)]
pub(super) fn avatar_pin(
    id: [u8; 16],
    name: &str,
    (x, y): (f32, f32),
    halo: Option<f32>,
    ended: bool,
    l: Look,
    cx: &mut App,
) -> Div {
    let ring = if ended {
        l.p.muted_foreground
    } else {
        l.p.primary
    };
    // Still the person once ended, faded, as on the phones (they grey it; GPUI has no
    // saturation filter, so a muted veil does).
    let face = if ended {
        div().relative().child(avatar(id, name, PIN, l, cx)).child(
            div()
                .absolute()
                .inset_0()
                .rounded_full()
                .bg(c(l.p.muted.opacity(0.6))),
        )
    } else {
        div().child(avatar(id, name, PIN, l, cx))
    };
    let pin = div()
        .absolute()
        .left(px(x - PIN / 2. - 3.))
        .top(px(y - PIN - 14.))
        .w(px(PIN + 6.))
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .p(px(3.))
                .rounded_full()
                .bg(c(ring))
                .shadow(crate::design::shadow(l.p.foreground, 0.2, 2., 4.))
                .child(face),
        )
        .child(div().w(px(3.)).h(px(8.)).rounded_full().bg(c(ring)));
    let Some(r) = halo.filter(|r| *r > PIN / 2.) else {
        return div().absolute().inset_0().child(pin);
    };
    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .absolute()
                .left(px(x - r))
                .top(px(y - r))
                .size(px(2. * r))
                .rounded_full()
                .bg(wash(ring, 0.12))
                .border_1()
                .border_color(wash(ring, 0.35)),
        )
        .child(pin)
}

/// The halo's radius in points for a fix `accuracy_m` off at `at` and `zoom`, when it is poor.
#[allow(
    clippy::cast_possible_truncation,
    reason = "points on a screen, at most 400"
)]
pub(super) fn halo(accuracy_m: u32, at: Geo, zoom: f64) -> Option<f32> {
    (accuracy_m > HALO_FROM_M)
        .then(|| (f64::from(accuracy_m) / map::metres_per_point(at.lat, zoom)).min(400.) as f32)
}

/// A live location's bubble: the map where the sharer is now with their avatar on it, then
/// "Live location", until when, and when it last moved; "Live location ended", grey, after.
pub fn bubble(
    chat: [u8; 16],
    message: &MessageItem,
    place: Geo,
    live: &LiveState,
    ink: dt::Rgba,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let now = now_ms();
    let on = running(live, now);
    let (name, _) = who(message.author, cx);
    let (w, h) = (CARD_W, 140.);
    let zoom = 15.;
    let picture = map::map(place, zoom, w, h, None, !on, l, cx).child(avatar_pin(
        message.author,
        &name,
        (w / 2., h / 2.),
        halo(live.accuracy_m, place, zoom),
        !on,
        l,
        cx,
    ));
    let (title, lines) = if on {
        (
            "Live location",
            vec![format!(
                "{} \u{b7} updated {}",
                capital(&left(live.ends_ms, now)),
                ago(live.updated_ms, now)
            )],
        )
    } else {
        (
            "Live location ended",
            vec![format!(
                "Last updated {}",
                time_label(live.updated_ms, day_of(live.updated_ms) != 0)
            )],
        )
    };
    let spoken = if on {
        format!(
            "Live location of {name}, {}, opens the live map",
            left(live.ends_ms, now)
        )
    } else {
        "Live location ended, opens its last place".to_owned()
    };
    let author = message.author;
    div()
        .w(px(CARD_W))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            pressable(
                format!("live-{}", hex(&message.id)),
                Role::Button,
                spoken,
                l,
            )
            .rounded(px(12.))
            .overflow_hidden()
            .on_click(move |_, window, cx| {
                if on {
                    open(chat, Some(author), window, cx);
                } else {
                    map::open_place("Live location ended", place, Some(author), window, cx);
                }
            })
            .child(picture),
        )
        .child(
            div()
                .px(px(6.))
                .pb(px(2.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    crate::design::said(title, dt::font::SMALL, 18., ink)
                        .font_weight(FontWeight::MEDIUM),
                )
                .children(
                    lines
                        .into_iter()
                        .map(|line| text(line, dt::font::CAPTION, 16., ink.opacity(0.7))),
                ),
        )
        .into_any_element()
}

/// A chat's live map: everyone sharing their live location there now.
struct LiveMap {
    chat: [u8; 16],
    moving: Moving,
    shares: Vec<LiveShare>,
    /// The first read has come back.
    loaded: bool,
    /// The sharer the map follows (it centres on them as they move); `None` shows everyone.
    following: Option<[u8; 16]>,
    /// The map's size at the last frame, to fit everyone in.
    size: (f32, f32),
    /// Each sharer's pin on its way: from where, to where, since when.
    glides: HashMap<[u8; 16], (Geo, Geo, Instant)>,
    /// Where this view last put the map's centre: once the person moves the map elsewhere,
    /// it stops following (as the phones' maps).
    placed: Option<Geo>,
    _subscription: Subscription,
}

/// Opens `chat`'s live map, following `sharer` when given.
pub fn open(chat: [u8; 16], sharer: Option<[u8; 16]>, window: &mut Window, cx: &mut App) {
    let model = model(cx);
    let view = cx.new(|cx| {
        let subscription = cx.subscribe(&model, |this: &mut LiveMap, _, event: &CoreEvent, cx| {
            match event {
                CoreEvent::Received(Received::LiveLocation { chat, .. }) if *chat == this.chat => {
                    this.read(cx);
                }
                // A share may have started.
                CoreEvent::Received(Received::Message(row)) if row.chat == this.chat => {
                    this.read(cx);
                }
                _ => {}
            }
        });
        let start = store(cx)
            .read(cx)
            .tiles
            .last
            .map_or(Geo { lat: 48., lon: 12. }, |(at, _)| at);
        let mut this = LiveMap {
            chat,
            moving: Moving::new(start, 15., cx),
            shares: Vec::new(),
            loaded: false,
            following: sharer,
            size: (SHEET_W - LIST_W - 44., 420.),
            glides: HashMap::new(),
            placed: None,
            _subscription: subscription,
        };
        this.read(cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(MAP_REFRESH).await;
                if this.update(cx, |this, cx| this.read(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    });
    let focus = view.read(cx).moving.focus.clone();
    overlay::sheet_wide("Live location", view.into(), SHEET_W, window, cx);
    window.focus(&focus, cx);
}

impl LiveMap {
    /// Reads who is sharing now; ended shares drop out.
    fn read(&mut self, cx: &mut Context<Self>) {
        let chat = self.chat;
        run(
            cx,
            move |core| async move { core.live_shares_in(chat).await },
            |this: &mut Self, read: Result<Vec<LiveShare>, CoreError>, cx| {
                let shares = match read {
                    Ok(shares) => shares,
                    Err(e) => {
                        log::warn!("reading the live locations failed: {e}");
                        return;
                    }
                };
                let first = !this.loaded;
                this.loaded = true;
                let now = now_ms();
                this.shares = shares.into_iter().filter(|s| s.ends_ms > now).collect();
                // A pin that moved glides there from where it shows now.
                let still = !model(cx).read(cx).settings.animations;
                let mut glides = HashMap::new();
                for s in &this.shares {
                    let to = Geo {
                        lat: s.lat,
                        lon: s.lon,
                    };
                    let glide = match this.glides.get(&s.author) {
                        Some(&(from, was, at)) if was != to => {
                            (glided(from, was, at, still).0, to, Instant::now())
                        }
                        Some(&same) => same,
                        None => (to, to, Instant::now()),
                    };
                    glides.insert(s.author, glide);
                }
                this.glides = glides;
                if this
                    .following
                    .is_some_and(|a| !this.shares.iter().any(|s| s.author == a))
                {
                    this.following = None;
                }
                match this.following {
                    Some(author) => this.centre_on(author),
                    None if first => this.show_everyone(),
                    None => {}
                }
                cx.notify();
            },
        );
    }

    fn centre_on(&mut self, author: [u8; 16]) {
        if let Some(s) = self.shares.iter().find(|s| s.author == author) {
            self.moving.center = Geo {
                lat: s.lat,
                lon: s.lon,
            };
            self.moving.zoom = self.moving.zoom.max(15.);
            self.placed = Some(self.moving.center);
        }
    }

    /// Where `author`'s pin shows now, and whether it is still gliding.
    fn shown(&self, s: &LiveShare, still: bool) -> (Geo, bool) {
        self.glides.get(&s.author).map_or(
            (
                Geo {
                    lat: s.lat,
                    lon: s.lon,
                },
                false,
            ),
            |&(from, to, at)| glided(from, to, at, still),
        )
    }

    /// Fits every sharer in the map.
    fn show_everyone(&mut self) {
        self.following = None;
        let points: Vec<Geo> = self
            .shares
            .iter()
            .map(|s| Geo {
                lat: s.lat,
                lon: s.lon,
            })
            .collect();
        let (w, h) = self.size;
        if let Some((center, zoom)) = map::fit(&points, f64::from(w), f64::from(h), 60.) {
            self.moving.center = center;
            self.moving.zoom = zoom;
            self.placed = Some(center);
        }
    }

    /// The person's row: their avatar, name, until when, when they last moved, and how far.
    fn person(
        &self,
        i: usize,
        s: &LiveShare,
        from: Option<Geo>,
        l: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (name, me) = who(s.author, cx);
        let title = if me { "You".to_owned() } else { name.clone() };
        let now = now_ms();
        let mut said = vec![
            format!("Updated {}", ago(s.updated_ms, now)),
            left(s.ends_ms, now),
        ];
        if let Some(f) = from
            && !me
        {
            said.push(distance(distance_m((f.lat, f.lon), (s.lat, s.lon))));
        }
        let author = s.author;
        let mut person = row(("live-person", i), title)
            .subtitle(said.join(" · "))
            .lead(avatar(s.author, &name, 36., l, cx))
            .selected(self.following == Some(author))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.following = Some(author);
                this.centre_on(author);
                this.moving.zoom = this.moving.zoom.max(16.);
                cx.notify();
            }));
        if s.here {
            let id = s.id;
            person = person.trailing(
                button(("live-stop", i), "Stop sharing")
                    .small()
                    .danger()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.shares.retain(|s| s.id != id);
                        cx.notify();
                        attempt(
                            cx,
                            "Couldn't stop sharing your location",
                            move |core| async move { core.stop_live_location(id).await },
                        );
                    })),
            );
        }
        person.into_any_element()
    }
}

/// The map's size in a sheet in this window, beside the list.
fn map_size(window: &Window) -> (f32, f32) {
    let viewport = window.viewport_size();
    let sheet = SHEET_W.min(f32::from(viewport.width) - 48.);
    let w = (sheet - LIST_W - 44.).max(240.);
    let h = (f32::from(viewport.height) - 160.).clamp(260., 600.);
    (w, h)
}

impl Render for LiveMap {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (w, h) = map_size(window);
        self.size = (w, h);
        let now = now_ms();
        // How far people are: from this computer's fresh fix, else from where this account's
        // phone shares its live location in this chat.
        let me = model(cx).read(cx).me();
        let from = store(cx)
            .read(cx)
            .tiles
            .fix
            .filter(|(_, _, at)| at.elapsed() < FIX_FRESH)
            .map(|(at, _, _)| at)
            .or_else(|| {
                self.shares
                    .iter()
                    .find(|s| Some(s.author) == me && s.ends_ms > now_ms())
                    .map(|s| Geo {
                        lat: s.lat,
                        lon: s.lon,
                    })
            });
        let shares: Vec<LiveShare> = self
            .shares
            .iter()
            .copied()
            .filter(|s| s.ends_ms > now)
            .collect();
        let label = match shares.len() {
            0 => "Live map. No one is sharing their location here now.".to_owned(),
            1 => "Live map of 1 person sharing their location.".to_owned(),
            n => format!("Live map of {n} people sharing their location."),
        };
        let moving = map::moving_map(
            w,
            h,
            None,
            &label,
            |v: &mut Self| &mut v.moving,
            &self.moving,
            l,
            cx,
        );
        // Pins glide to where their sharers moved; the map follows the one it follows.
        let still = !model(cx).read(cx).settings.animations;
        let mut gliding = false;
        if self.following.is_some() && self.placed != Some(self.moving.center) {
            self.following = None;
        }
        if let Some(s) = self
            .following
            .and_then(|a| shares.iter().find(|s| s.author == a))
        {
            let (at, on) = self.shown(s, still);
            if on {
                self.moving.center = at;
                self.placed = Some(at);
            }
        }
        let m = (self.moving.center, self.moving.zoom);
        // The one followed is drawn last, over the others.
        let mut order: Vec<&LiveShare> = shares.iter().collect();
        order.sort_by_key(|s| Some(s.author) == self.following);
        let mut pins = Vec::new();
        for (i, s) in order.into_iter().enumerate() {
            let (at, on) = self.shown(s, still);
            gliding |= on;
            let (x, y) = map::spot(m.0, m.1, f64::from(w), f64::from(h), at);
            #[allow(clippy::cast_possible_truncation, reason = "points on a screen")]
            let (x, y) = (x as f32, y as f32);
            let (name, me) = who(s.author, cx);
            let author = s.author;
            // A press on a pin follows that person, as a press on their row.
            let target = div()
                .id(("live-pin", i))
                .absolute()
                .left(px(x - PIN / 2. - 3.))
                .top(px(y - PIN - 14.))
                .size(px(PIN + 6.))
                .rounded_full()
                .cursor_pointer()
                .role(Role::Button)
                .aria_label(SharedString::from(format!(
                    "{}, centres the map on them",
                    if me { "You" } else { name.as_str() }
                )))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.following = Some(author);
                    this.centre_on(author);
                    cx.notify();
                }));
            pins.push(
                avatar_pin(
                    s.author,
                    &name,
                    (x, y),
                    halo(s.accuracy_m, at, m.1),
                    false,
                    l,
                    cx,
                )
                .child(target),
            );
        }
        // A view draws again only when told: each frame of a glide tells it.
        if gliding {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        let people: Vec<AnyElement> = shares
            .iter()
            .enumerate()
            .map(|(i, s)| self.person(i, s, from, l, cx))
            .collect();
        let list = if people.is_empty() {
            footnote(
                if self.loaded {
                    "No one is sharing their live location in this chat now."
                } else {
                    "Reading who is sharing\u{2026}"
                },
                l,
            )
            .into_any_element()
        } else {
            group(people, INSET_AVATAR, l).into_any_element()
        };
        div()
            .px_4()
            .flex()
            .gap_3()
            .child(
                div()
                    .relative()
                    .w(px(w))
                    .h(px(h))
                    .flex_none()
                    .overflow_hidden()
                    .rounded(px(l.r.control))
                    .child(moving)
                    .children(pins),
            )
            .child(
                div()
                    .id("live-people")
                    .w(px(LIST_W))
                    .h(px(h))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .overflow_y_scroll()
                    .child(
                        div().mx_4().child(
                            button("live-everyone", "Show everyone")
                                .small()
                                .icon(Icon::Users)
                                .disabled(shares.is_empty())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_everyone();
                                    cx.notify();
                                })),
                        ),
                    )
                    .child(div().mx(px(-16.)).child(list))
                    .child(footnote(
                        "Only the people in this chat see these locations, end\u{2011}to\u{2011}end encrypted.",
                        l,
                    )),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_distances_read_as_the_phones_say_them() {
        let now = 10_000_000_000;
        assert_eq!(ago(now - 20_000, now), "just now");
        assert_eq!(ago(now - 4 * 60_000 - 5, now), "4 min ago");
        assert_eq!(ago(now - 3 * 3_600_000, now), "3 h ago");
        assert_eq!(left(now + 12 * 60_000 - 30_000, now), "12 min left");
        assert_eq!(left(now + 3_600_000, now), "1 h left");
        assert_eq!(left(now + 80 * 60_000, now), "1 h 20 min left");
        assert_eq!(left(now, now), "ending");
        assert_eq!(capital("ending"), "Ending");
        assert_eq!(distance(537.), "540 m");
        assert_eq!(distance(1_234.), "1.2 km");
        assert_eq!(distance(14_400.), "14 km");
    }

    #[test]
    fn a_pin_glides_then_rests() {
        let from = Geo {
            lat: 44.4,
            lon: 26.1,
        };
        let to = Geo {
            lat: 44.41,
            lon: 26.11,
        };
        let (at, on) = glided(from, to, Instant::now(), false);
        assert!(on && (at.lat - from.lat).abs() < 1e-3);
        assert_eq!(glided(from, to, Instant::now(), true), (to, false));
        let far = Geo {
            lat: 48.2,
            lon: 16.4,
        };
        assert_eq!(glided(from, far, Instant::now(), false), (far, false));
    }

    #[test]
    fn a_share_ends_on_this_clock_too() {
        let live = LiveState {
            ends_ms: 1_000,
            updated_ms: 500,
            accuracy_m: 10,
            seconds: 900,
            running: true,
        };
        assert!(running(&live, 999));
        assert!(!running(&live, 1_000));
        assert!(!running(
            &LiveState {
                running: false,
                ..live
            },
            0
        ));
    }

    #[test]
    fn a_poor_fix_has_a_halo() {
        let at = Geo {
            lat: 44.4,
            lon: 26.1,
        };
        assert_eq!(halo(10, at, 15.), None);
        let r = halo(100, at, 15.).expect("a halo");
        assert!((20. ..40.).contains(&r), "{r}");
    }
}
