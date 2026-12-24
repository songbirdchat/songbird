//! The location sheet, as WhatsApp's: a search for places at the top, the
//! map with where this computer is, then "Send your current location", "Send this location"
//! once the map has been moved, and the places near the pin.
//!
//! Nearby places and a pin's name come from the map tiles on this computer, so naming a place
//! tells the server nothing a map view didn't; only a typed search goes to Songbird's own
//! geocoder. The computer's position is asked once, when the sheet opens, and goes only where
//! the person sends it. A desktop doesn't share its live location (as WhatsApp's can't): it
//! has no position to follow.

use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, Subscription, Window, div,
    prelude::*, px,
};
use songbird_device::location::Failure;
use songbird_session::{CoreError, Place, distance_m};

use super::here;
use super::map::{self, Geo, MapIntent, Moving, SHEET_W};
use super::store::store;
use crate::core::model::{attempt, run};
use crate::design::{
    INSET_TILE, Icon, Look, button, c, footnote, group, icon, look, overlay, row, search_field,
    section_title, spinner, wash,
};

/// How long typing rests before the search goes.
const DEBOUNCE: Duration = Duration::from_millis(350);
/// How long the map rests before the places near its pin are read.
const SETTLE: Duration = Duration::from_millis(500);
/// The fewest characters searched for.
const MIN_QUERY: usize = 2;
/// The map's pin is "elsewhere" than the computer once this many points apart.
const OFF_FIX: f64 = 12.;
/// Below this zoom the map shows a country, not a street: nothing near its pin is named.
const NAMING_ZOOM: f64 = 12.;

/// Where this computer is, as far as the sheet knows.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fix {
    Asking,
    Found { at: Geo, accuracy_m: f64 },
    Denied,
    Unavailable,
}

/// A search's answer.
enum Search {
    Waiting,
    Found(Vec<Place>),
    Failed,
}

/// "Send a location" for a chat.
struct Sheet {
    chat: songbird_session::SendTarget,
    moving: Moving,
    input: Entity<InputState>,
    /// The search shown, while two or more characters are typed.
    search: Option<(String, Search)>,
    /// Counts the keystrokes, so a search knows whether it is still the last.
    typed_turn: u64,
    fix: Fix,
    /// Includes the zoom threshold so zooming in without panning starts a lookup.
    watched: Option<Geo>,
    settle_turn: u64,
    /// The centre the names below are for.
    named_at: Option<Geo>,
    /// The places near it (`None` while they are read; `Err` when they couldn't be).
    nearby: Option<Result<Vec<Place>, ()>>,
    /// Its name from the tiles ("" when they name nothing near).
    described: Option<String>,
    _subscription: Subscription,
}

/// Opens "Send a location" for `chat`.
pub fn open(chat: songbird_session::SendTarget, window: &mut Window, cx: &mut gpui_kit::App) {
    // Where the map was last left, this session; else the middle of Europe at country scale.
    let (center, zoom) = store(cx)
        .read(cx)
        .tiles
        .last
        .unwrap_or((Geo { lat: 48., lon: 12. }, 5.));
    let view = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search places"));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this: &mut Sheet, _, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    this.typed(cx);
                }
            },
        );
        let mut sheet = Sheet {
            chat,
            moving: Moving {
                fixed_pin: true,
                ..Moving::new(center, zoom, cx)
            },
            input,
            search: None,
            typed_turn: 0,
            fix: Fix::Asking,
            watched: None,
            settle_turn: 0,
            named_at: None,
            nearby: None,
            described: None,
            _subscription: subscription,
        };
        sheet.locate(cx);
        sheet
    });
    let input = view.read(cx).input.clone();
    overlay::sheet_wide("Send a location", view.into(), SHEET_W, window, cx);
    input.update(cx, |input, cx| input.focus(window, cx));
}

/// A distance as the rows write it: "40 m", "120 m", "1.2 km", "14 km".
fn distance_label(m: f64) -> String {
    if m < 1_000. {
        format!("{} m", ((m / 10.).round() * 10.).max(10.))
    } else if m < 10_000. {
        format!("{:.1} km", m / 1_000.)
    } else {
        format!("{:.0} km", m / 1_000.)
    }
}

/// The glyph of an `OpenStreetMap` kind.
fn kind_icon(kind: &str) -> Icon {
    match kind {
        "city" | "town" | "village" | "hamlet" | "suburb" | "quarter" | "neighbourhood"
        | "locality" | "county" | "state" | "country" | "region" => Icon::Globe,
        "hospital" | "clinic" | "doctors" | "dentist" | "pharmacy" => Icon::PlaceCross,
        "park" | "garden" | "playground" | "nature_reserve" | "forest" | "beach" => Icon::PlaceTree,
        "school" | "university" | "college" | "kindergarten" | "library" => Icon::PlaceLandmark,
        "museum" | "gallery" | "artwork" | "attraction" | "viewpoint" => Icon::PlaceLandmark,
        "cinema" | "theatre" => Icon::Video,
        "supermarket" | "convenience" | "mall" | "marketplace" | "department_store" | "bakery"
        | "clothes" | "shop" | "gift" => Icon::PlaceCart,
        "station" | "halt" | "bus_station" | "bus_stop" | "tram_stop" | "subway_entrance"
        | "ferry_terminal" | "aerodrome" | "fuel" | "parking" => Icon::PlaceBus,
        "hotel" | "hostel" | "guest_house" | "motel" | "apartment" => Icon::PlaceBed,
        "cafe" | "bar" | "pub" | "ice_cream" => Icon::PlaceCoffee,
        "restaurant" | "fast_food" | "food_court" => Icon::PlaceUtensils,
        _ => Icon::MapPin,
    }
}

/// The system's language in two letters ("en"), for a search's answers in it.
fn language() -> String {
    sys_locale::get_locale()
        .map(|locale| locale.chars().take(2).collect::<String>().to_lowercase())
        .filter(|lang| lang.len() == 2 && lang.bytes().all(|b| b.is_ascii_lowercase()))
        .unwrap_or_default()
}

/// A point as the rows write it when nothing names it.
fn coordinates(at: Geo) -> String {
    format!("{:.5}, {:.5}", at.lat, at.lon)
}

/// Only use a selected point or a confirmed position for nearby places.
fn lookup_point(intent: MapIntent, center: Geo, zoom: f64, fix: Fix) -> Option<Geo> {
    let confirmed = matches!(fix, Fix::Found { at, .. } if at == center);
    (zoom >= NAMING_ZOOM && (intent == MapIntent::Pinned || confirmed)).then_some(center)
}

impl Sheet {
    /// Asks the system where this computer is, once.
    fn locate(&mut self, cx: &mut Context<Self>) {
        self.fix = Fix::Asking;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = here::fix(cx).await;
            let _gone = this.update(cx, |this, cx| {
                this.fix = match found {
                    Ok(p) => {
                        let at = Geo {
                            lat: p.latitude,
                            lon: p.longitude,
                        };
                        store(cx).update(cx, |s, _| {
                            s.tiles.fix = Some((at, p.accuracy_m, Instant::now()));
                        });
                        Fix::Found {
                            at,
                            accuracy_m: p.accuracy_m,
                        }
                    }
                    Err(Failure::Denied) => Fix::Denied,
                    Err(Failure::Unavailable) => Fix::Unavailable,
                };
                if let Fix::Found { at, .. } = this.fix
                    && this.moving.intent == MapIntent::Preview
                    && this.moving.drag.is_none()
                {
                    this.centre_on(at);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn centre_on(&mut self, at: Geo) {
        self.moving.intent = MapIntent::Preview;
        self.moving.center = at;
        self.moving.zoom = self.moving.zoom.max(16.);
    }

    /// The search field changed: after a rest, coordinates move the map and words are
    /// searched for.
    fn typed(&mut self, cx: &mut Context<Self>) {
        self.typed_turn += 1;
        let turn = self.typed_turn;
        let text = self.input.read(cx).value().trim().to_owned();
        if text.chars().count() < MIN_QUERY {
            self.search = None;
            cx.notify();
            return;
        }
        self.search = Some((text.clone(), Search::Waiting));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let _gone = this.update(cx, |this, cx| {
                if this.typed_turn == turn {
                    this.search_for(text, cx);
                }
            });
        })
        .detach();
    }

    fn search_for(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(place) = map::typed_place(&text) {
            self.search = None;
            self.moving.intent = MapIntent::Pinned;
            self.moving.center = place;
            self.moving.zoom = self.moving.zoom.max(15.);
            cx.notify();
            return;
        }
        let turn = self.typed_turn;
        // Places near the map's view rank first, else near the computer; the server rounds the
        // point to a tenth of a degree.
        let near = if let Some(at) = self.lookup_point() {
            Some((at.lat, at.lon))
        } else if let Fix::Found { at, .. } = self.fix {
            Some((at.lat, at.lon))
        } else {
            None
        };
        self.search = Some((text.clone(), Search::Waiting));
        cx.notify();
        let lang = language();
        run(
            cx,
            move |core| async move { core.search_places(text, near, lang).await },
            move |this: &mut Self, found: Result<Vec<Place>, CoreError>, cx| {
                if this.typed_turn != turn {
                    return;
                }
                if let Some((_, search)) = this.search.as_mut() {
                    *search = match found {
                        Ok(places) => Search::Found(places),
                        Err(e) => {
                            log::warn!("searching places failed: {e}");
                            Search::Failed
                        }
                    };
                }
                cx.notify();
            },
        );
    }

    fn lookup_point(&self) -> Option<Geo> {
        lookup_point(
            self.moving.intent,
            self.moving.center,
            self.moving.zoom,
            self.fix,
        )
    }

    /// The map moved: once it rests, the places near its pin are read.
    fn watch(&mut self, cx: &mut Context<Self>) {
        let at = self.lookup_point();
        if at == self.watched {
            return;
        }
        self.watched = at;
        self.settle_turn += 1;
        // Don't leave places from an old centre tappable while the map settles.
        self.nearby = None;
        self.named_at = None;
        self.described = None;
        if at.is_none() {
            return;
        }
        let turn = self.settle_turn;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _gone = this.update(cx, |this, cx| {
                if this.settle_turn == turn {
                    this.name_centre(cx);
                }
            });
        })
        .detach();
    }

    /// Reads the places near the map's centre and its name, from the tiles on this computer.
    fn name_centre(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.lookup_point() else {
            return;
        };
        self.named_at = Some(at);
        cx.notify();
        run(
            cx,
            move |core| async move {
                let nearby = core.nearby_places(at.lat, at.lon).await;
                let named = core.describe_place(at.lat, at.lon).await;
                (nearby, named)
            },
            move |this: &mut Self, (nearby, named), cx| {
                if this.named_at != Some(at) {
                    return;
                }
                this.nearby = Some(nearby.map_err(|e: CoreError| {
                    log::warn!("reading nearby places failed: {e}");
                }));
                this.described = Some(named.ok().flatten().unwrap_or_default());
                cx.notify();
            },
        );
    }

    /// Whether the map's pin is somewhere else than the computer (or the computer's place
    /// isn't known).
    fn elsewhere(&self) -> bool {
        let Fix::Found { at, .. } = self.fix else {
            return true;
        };
        let m = &self.moving;
        let (x, y) = map::spot(m.center, m.zoom, 0., 0., at);
        x.hypot(y) > OFF_FIX
    }

    /// Closes the sheet, remembering where the map was.
    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (at, zoom) = (self.moving.center, self.moving.zoom);
        store(cx).update(cx, |s, _| s.tiles.last = Some((at, zoom)));
        overlay::close_sheet(window, cx);
    }

    /// Sends a found or nearby place: its name and where it is.
    fn send_place(&self, place: &Place, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        let (chat, lat, lon) = (self.chat, place.lat, place.lon);
        let (name, detail) = (place.name.clone(), place.detail.clone());
        attempt(cx, "Couldn't send the location", move |core| async move {
            core.send_location(chat, lat, lon, name, detail).await
        });
    }

    /// Sends a point (the computer's, or the map's pin) under the name the tiles give it.
    fn send_point(&self, at: Geo, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        let chat = self.chat;
        attempt(cx, "Couldn't send the location", move |core| async move {
            let name = core
                .describe_place(at.lat, at.lon)
                .await
                .ok()
                .flatten()
                .unwrap_or_default();
            core.send_location(chat, at.lat, at.lon, name, String::new())
                .await
        });
    }

    /// A place's row: its kind, its name, where it is and how far.
    fn place_row(
        &self,
        id: (&'static str, usize),
        place: &Place,
        far: Option<f64>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut said: Vec<String> = Vec::new();
        if !place.detail.is_empty() {
            said.push(place.detail.clone());
        }
        if let Some(m) = far {
            said.push(distance_label(m));
        }
        let title = if place.name.is_empty() {
            coordinates(Geo {
                lat: place.lat,
                lon: place.lon,
            })
        } else {
            place.name.clone()
        };
        let chosen = place.clone();
        row(id, title)
            .subtitle(said.join(" · "))
            .tile(kind_icon(&place.kind))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.send_place(&chosen, window, cx);
            }))
            .into_any_element()
    }

    /// The search's answers, in place of the rows.
    fn results(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let Some((query, search)) = &self.search else {
            return div().into_any_element();
        };
        let from = match self.fix {
            Fix::Found { at, .. } => Some(at),
            _ => None,
        };
        let body = match search {
            Search::Waiting => div()
                .py_4()
                .flex()
                .justify_center()
                .child(spinner(20., l, false))
                .into_any_element(),
            Search::Failed => {
                footnote("Search isn't available right now. Move the map instead.", l)
                    .into_any_element()
            }
            Search::Found(places) if places.is_empty() => {
                footnote(format!("Nothing found for \u{201c}{query}\u{201d}."), l)
                    .into_any_element()
            }
            Search::Found(places) => {
                let rows: Vec<AnyElement> = places
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let far = from.map(|f| distance_m((f.lat, f.lon), (p.lat, p.lon)));
                        self.place_row(("location-found", i), p, far, cx)
                    })
                    .collect();
                group(rows, INSET_TILE, l).into_any_element()
            }
        };
        div()
            .flex()
            .flex_col()
            .child(section_title("Places", l))
            .child(body)
            .into_any_element()
    }

    /// The rows: this computer's location, the pin's, then the places near the pin.
    fn rows(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let mut sends: Vec<AnyElement> = Vec::new();
        sends.push(self.current_row(cx));
        if self.moving.intent == MapIntent::Pinned && self.elsewhere() {
            let at = self.moving.center;
            let name = match (&self.described, self.named_at == Some(at)) {
                (Some(name), true) if !name.is_empty() => name.clone(),
                _ => coordinates(at),
            };
            sends.push(
                row("location-pin", "Send this location")
                    .subtitle(name)
                    .tile(Icon::MapPin)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.send_point(at, window, cx);
                    }))
                    .into_any_element(),
            );
        }
        let nearby = if self.lookup_point().is_none() {
            footnote("Move the map and zoom in to see nearby places.", l).into_any_element()
        } else {
            match &self.nearby {
                None => div()
                    .py_4()
                    .flex()
                    .justify_center()
                    .child(spinner(20., l, false))
                    .into_any_element(),
                Some(Err(())) => footnote("Places near the pin aren't available right now.", l)
                    .into_any_element(),
                Some(Ok(places)) if places.is_empty() => {
                    footnote("No named places near the pin.", l).into_any_element()
                }
                Some(Ok(places)) => {
                    let rows: Vec<AnyElement> = places
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            self.place_row(
                                ("location-near", i),
                                p,
                                Some(f64::from(p.distance_m)),
                                cx,
                            )
                        })
                        .collect();
                    group(rows, INSET_TILE, l).into_any_element()
                }
            }
        };
        div()
            .flex()
            .flex_col()
            .pt_2()
            .child(group(sends, INSET_TILE, l))
            .child(section_title("Nearby places", l))
            .child(nearby)
            .into_any_element()
    }

    /// "Send your current location", or why it can't be sent.
    fn current_row(&self, cx: &mut Context<Self>) -> AnyElement {
        match self.fix {
            Fix::Asking => row("location-current", "Send your current location")
                .subtitle("Finding where you are\u{2026}")
                .tile(Icon::MapPin)
                .disabled(true)
                .into_any_element(),
            Fix::Found { at, accuracy_m } => row("location-current", "Send your current location")
                .subtitle(format!("Accurate to {}", distance_label(accuracy_m)))
                .tile(Icon::MapPin)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.send_point(at, window, cx);
                }))
                .into_any_element(),
            Fix::Denied => {
                let off = row("location-off", "Your location is off").tile(Icon::MapPin);
                match here::settings_url() {
                    Some(url) => off
                        .subtitle("Allow Songbird to use your location in Settings.")
                        .chevron()
                        .on_click(move |_, _, cx| cx.open_url(url))
                        .into_any_element(),
                    None => off
                        .subtitle("Allow Songbird to use your location in your system's settings.")
                        .into_any_element(),
                }
            }
            Fix::Unavailable => row("location-retry", "Your location isn't available")
                .subtitle("Try again")
                .tile(Icon::Refresh)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.locate(cx)))
                .into_any_element(),
        }
    }

    /// The map, with this computer's dot and the pin in the middle when it is elsewhere.
    #[allow(clippy::cast_possible_truncation, reason = "points on a screen")]
    fn map(&self, w: f32, h: f32, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let at = self.moving.center;
        let pinned = self.moving.intent == MapIntent::Pinned && self.elsewhere();
        let label = if pinned {
            format!("Map. The pin is at {}", coordinates(at))
        } else {
            "Map. Move to choose a place".to_owned()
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
        let m = &self.moving;
        let you = match self.fix {
            Fix::Found { at, accuracy_m } => {
                let (x, y) = map::spot(m.center, m.zoom, f64::from(w), f64::from(h), at);
                let halo = (accuracy_m / map::metres_per_point(at.lat, m.zoom)).clamp(0., 400.);
                let (x, y, halo) = (x as f32, y as f32, halo as f32);
                Some(
                    div()
                        .absolute()
                        .left(px(x - halo))
                        .top(px(y - halo))
                        .size(px(2. * halo))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(wash(l.p.link, 0.15))
                        .child(
                            div()
                                .flex_none()
                                .size(px(16.))
                                .rounded_full()
                                .bg(c(l.p.link))
                                .border_2()
                                .border_color(gpui_kit::white()),
                        ),
                )
            }
            _ => None,
        };
        // The pin stays in the middle; the map moves under it.
        let pin = pinned.then(|| {
            div()
                .absolute()
                .left(px(w / 2. - 17.))
                .top(px(h / 2. - 34.))
                .child(icon(Icon::MapPin, 34., l.p.primary))
        });
        let mine = match self.fix {
            Fix::Found { at, .. } if self.elsewhere() || m.intent == MapIntent::Browsing => Some(
                div().absolute().left(px(10.)).bottom(px(22.)).child(
                    button("location-mine", "My location")
                        .small()
                        .icon(Icon::MapPin)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.centre_on(at);
                            cx.notify();
                        })),
                ),
            ),
            _ => None,
        };
        div()
            .relative()
            .w(px(w))
            .h(px(h))
            .flex_none()
            .overflow_hidden()
            .child(moving)
            .children(you)
            .children(pin)
            .children(mine)
            .into_any_element()
    }
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.watch(cx);
        let l = look(window, cx);
        let viewport = window.viewport_size();
        let (w, _) = map::map_size(SHEET_W, window);
        let h = (f32::from(viewport.height) * 0.4).clamp(180., 340.);
        let below = if self.search.is_some() {
            self.results(l, cx)
        } else {
            self.rows(l, cx)
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .px_4()
                    .flex()
                    .child(search_field(&self.input, "Search places", l)),
            )
            .child(div().px_4().child(self.map(w, h, l, cx)))
            .child(below)
            .child(footnote(
                "Move the map so the pin marks the place. Only the people in this chat see \
                 what you send.",
                l,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_chosen_or_confirmed_centre_can_name_places() {
        let center = Geo { lat: 48., lon: 12. };
        for fix in [Fix::Asking, Fix::Denied, Fix::Unavailable] {
            for intent in [MapIntent::Preview, MapIntent::Browsing] {
                assert_eq!(lookup_point(intent, center, 16., fix), None);
            }
            assert_eq!(lookup_point(MapIntent::Pinned, center, 11., fix), None);
            assert_eq!(
                lookup_point(MapIntent::Pinned, center, 12., fix),
                Some(center)
            );
        }
        let fix = Fix::Found {
            at: center,
            accuracy_m: 5.,
        };
        assert_eq!(
            lookup_point(MapIntent::Preview, center, 16., fix),
            Some(center)
        );
        assert_eq!(
            lookup_point(MapIntent::Browsing, Geo { lat: 50., lon: 8. }, 16., fix),
            None
        );
    }

    #[test]
    fn distances_read_as_people_say_them() {
        assert_eq!(distance_label(4.), "10 m");
        assert_eq!(distance_label(118.), "120 m");
        assert_eq!(distance_label(1_234.), "1.2 km");
        assert_eq!(distance_label(14_321.), "14 km");
    }

    #[test]
    fn kinds_have_glyphs() {
        assert_eq!(kind_icon("cafe"), Icon::PlaceCoffee);
        assert_eq!(kind_icon("city"), Icon::Globe);
        assert_eq!(kind_icon("something new"), Icon::MapPin);
    }
}
