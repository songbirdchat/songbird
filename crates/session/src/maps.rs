//! Maps (D-0142, D-0318, BE-23, GAP-19): `OpenStreetMap` vector tiles from Songbird's own server
//! (`GET /v1/maps/v1/<z>/<x>/<y>`, unsigned: no account is named), decoded and styled by
//! app-core (`songbird_app_core::maps`). The apps draw the shapes. No map company is asked
//! anything, as in the NSH app.
//!
//! The location sheet's names come from the same tiles, on the device: the places near a point
//! (cafés, shops, stations) and a pinned place's address ("Strada Lipscani 5"), so naming a
//! place tells the server nothing a map view didn't. Only typed searches go to the server
//! (`GET /v1/places/search`, a self-hosted Photon), with the bias point rounded to ~10 km.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use songbird_app_core::maps::{self, Spot, SpotKind};
pub use songbird_app_core::maps::{Class as MapClass, MAX_ZOOM as MAP_MAX_ZOOM, Shape as MapShape};
use songbird_app_core::store::MapTileRow;

use crate::core::{Core, CoreError};

/// Raw tiles kept for drawing and naming places (public data, a few hundred KiB each): room for
/// several blocks.
const CACHED_TILES: usize = 32;
/// From this zoom on, a tile is fetched with the other three of its aligned 2×2 block, all at
/// once (D-0318): the server learns the block (about 3 km across at zoom 14 in Europe), not the
/// street a map shows. Shallower tiles each cover more than that already.
pub(crate) const BLOCK_FROM_ZOOM: u8 = 12;
/// Map tiles kept in the account's store at most (D-0329): about two cities' worth at street
/// zoom, so a map opened again draws at once, offline too, and the server isn't asked again.
const KEPT_BYTES: u64 = 48 << 20;
/// A kept tile is fetched again after this, so a rebuilt archive (about yearly) reaches it.
const KEPT_FOR_MS: u64 = 30 * 24 * 3_600_000;
/// Most nearby places answered.
pub const MAX_NEARBY: usize = 40;
/// How far a nearby place may be, metres.
const NEARBY_RADIUS: f64 = 1_000.0;

type TileKey = (u8, u32, u32);

/// A tile's bytes; `None` for one the server doesn't have (open sea).
type Tile = Option<Arc<Vec<u8>>>;
/// One fetch of a block at a time.
type Gate = Arc<tokio::sync::Mutex<()>>;

/// Tiles fetched recently, newest last.
static TILES: Mutex<VecDeque<(TileKey, Tile)>> = Mutex::new(VecDeque::new());

/// Blocks being fetched, so tiles of one block asked at once fetch it once.
static FETCHING: Mutex<Vec<(TileKey, Gate)>> = Mutex::new(Vec::new());

/// A tile among the recent ones.
enum Recent {
    /// Kept: its bytes, or that the server has none.
    Kept(Tile),
    /// Not among them.
    Unknown,
}

/// The tiles fetched together with `key`: its aligned 2×2 block from [`BLOCK_FROM_ZOOM`] on,
/// else itself. The first is the block's own key (its top-left tile).
#[must_use]
pub(crate) fn block_of((z, x, y): TileKey) -> Vec<TileKey> {
    if z < BLOCK_FROM_ZOOM {
        return vec![(z, x, y)];
    }
    let (bx, by) = (x & !1, y & !1);
    vec![
        (z, bx, by),
        (z, bx + 1, by),
        (z, bx, by + 1),
        (z, bx + 1, by + 1),
    ]
}

/// Whether a tile is among the recent ones.
fn cached(key: TileKey) -> Recent {
    TILES
        .lock()
        .ok()
        .and_then(|g| g.iter().find(|(k, _)| *k == key).map(|(_, t)| t.clone()))
        .map_or(Recent::Unknown, Recent::Kept)
}

fn keep(key: TileKey, tile: Tile) {
    if let Ok(mut g) = TILES.lock() {
        g.retain(|(k, _)| *k != key);
        if g.len() >= CACHED_TILES {
            g.pop_front();
        }
        g.push_back((key, tile));
    }
}

/// A place near a point, or one found by a search.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// Its name.
    pub name: String,
    /// Where it is (a street, a town) or what it is.
    pub detail: String,
    /// `OpenStreetMap`'s kind (`cafe`, `supermarket`, `city`, …).
    pub kind: String,
    /// Degrees.
    pub lat: f64,
    /// Degrees.
    pub lon: f64,
    /// Metres from the point asked about (0 for a search).
    pub distance_m: u32,
}

/// Metres between two points (haversine).
#[must_use]
pub fn distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, la2) = (a.0.to_radians(), b.0.to_radians());
    let dla = la2 - la1;
    let dlo = (b.1 - a.1).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * 6_371_008.8 * h.sqrt().asin()
}

/// A tile-relative point (0 to 1) of tile `(z, x, y)` in degrees.
fn degrees((z, x, y): TileKey, p: (f32, f32)) -> (f64, f64) {
    maps::unproject(
        f64::from(x) + f64::from(p.0),
        f64::from(y) + f64::from(p.1),
        f64::from(z),
    )
}

/// The nearest point of a line to `at`, and how far it is, in metres.
fn nearest(at: (f64, f64), line: &[(f64, f64)]) -> Option<((f64, f64), f64)> {
    // Locally flat: metres east and north of `at`.
    let k = at.0.to_radians().cos();
    let flat = |p: (f64, f64)| ((p.1 - at.1) * k * 111_320.0, (p.0 - at.0) * 110_540.0);
    let back = |(e, n): (f64, f64)| (at.0 + n / 110_540.0, at.1 + e / (k * 111_320.0));
    let mut best: Option<((f64, f64), f64)> = None;
    let mut consider = |q: (f64, f64)| {
        let d = q.0.hypot(q.1);
        if best.is_none_or(|(_, b)| d < b) {
            best = Some((back(q), d));
        }
    };
    match line {
        [] => {}
        [only] => consider(flat(*only)),
        _ => {
            for w in line.windows(2) {
                let (Some(&a), Some(&b)) = (w.first(), w.get(1)) else {
                    continue;
                };
                let (a, b) = (flat(a), flat(b));
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let len2 = dx * dx + dy * dy;
                let t = if len2 > 0.0 {
                    (-(a.0 * dx + a.1 * dy) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                consider((a.0 + t * dx, a.1 + t * dy));
            }
        }
    }
    best
}

/// A spot placed in degrees.
struct Named {
    spot: Spot,
    line: Vec<(f64, f64)>,
}

/// The places near `at` among `named` (points of interest first by distance).
fn nearby(at: (f64, f64), named: &[Named]) -> Vec<Place> {
    let street_at = |p: (f64, f64)| {
        named
            .iter()
            .filter(|n| n.spot.kind == SpotKind::Street)
            .filter_map(|n| nearest(p, &n.line).map(|(_, d)| (d, n.spot.name.as_str())))
            .filter(|(d, _)| *d < 60.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, s)| s.to_owned())
    };
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<Place> = named
        .iter()
        .filter(|n| n.spot.kind == SpotKind::Poi)
        .filter_map(|n| {
            let p = *n.line.first()?;
            let d = distance_m(at, p);
            (d <= NEARBY_RADIUS).then_some((n, p, d))
        })
        .filter(|(n, _, _)| seen.insert((n.spot.name.clone(), n.spot.class.clone())))
        .map(|(n, p, d)| Place {
            name: n.spot.name.clone(),
            detail: street_at(p).unwrap_or_default(),
            kind: n.spot.class.clone(),
            lat: p.0,
            lon: p.1,
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::as_conversions,
                reason = "at most the radius"
            )]
            distance_m: d.round() as u32,
        })
        .collect();
    out.sort_by_key(|p| p.distance_m);
    out.truncate(MAX_NEARBY);
    out
}

/// A pinned place's name: its street and number, else the point of interest on it, else the
/// neighbourhood or town around it; `None` when the tiles name nothing near.
fn describe(at: (f64, f64), named: &[Named]) -> Option<String> {
    let closest = |kind: SpotKind, within: f64| {
        named
            .iter()
            .filter(|n| n.spot.kind == kind)
            .filter_map(|n| nearest(at, &n.line).map(|(_, d)| (d, n)))
            .filter(|(d, _)| *d <= within)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, n)| n.spot.name.clone())
    };
    if let Some(poi) = closest(SpotKind::Poi, 15.0) {
        return Some(poi);
    }
    if let Some(street) = closest(SpotKind::Street, 50.0) {
        return Some(match closest(SpotKind::Number, 20.0) {
            Some(n) => format!("{street} {n}"),
            None => street,
        });
    }
    closest(SpotKind::Poi, 40.0).or_else(|| closest(SpotKind::Place, 3_000.0))
}

impl Core {
    /// One tile's bytes, from the recent tiles or the server (gzip asked for, inflated here).
    /// `Ok(None)` when the server has no such tile. A deep tile comes with the rest of its
    /// block ([`block_of`]), asked together and kept.
    async fn tile_bytes(&self, key: TileKey) -> Result<Option<Arc<Vec<u8>>>, CoreError> {
        if let Recent::Kept(t) = cached(key) {
            return Ok(t);
        }
        let block = block_of(key);
        let head = block.first().copied().unwrap_or(key);
        let gate = FETCHING.lock().ok().map(|mut g| {
            if let Some((_, m)) = g.iter().find(|(k, _)| *k == head) {
                Arc::clone(m)
            } else {
                let m = Arc::new(tokio::sync::Mutex::new(()));
                g.push((head, Arc::clone(&m)));
                m
            }
        });
        let turn = match &gate {
            Some(m) => Some(m.lock().await),
            None => None,
        };
        // Another ask for this block may have fetched it while this one waited.
        let answer = if let Recent::Kept(t) = cached(key) {
            Ok(t)
        } else {
            self.block_bytes(key, &block).await
        };
        drop(turn);
        drop(gate);
        // Forgotten once no other ask holds it.
        if let Ok(mut g) = FETCHING.lock() {
            g.retain(|(k, m)| *k != head || Arc::strong_count(m) > 1);
        }
        answer
    }

    /// `block`'s tiles from the store, the rest from the server (then kept there too), all
    /// kept in memory; `key`'s answered.
    async fn block_bytes(
        &self,
        key: TileKey,
        block: &[TileKey],
    ) -> Result<Option<Arc<Vec<u8>>>, CoreError> {
        let actor = self.session()?.actor.clone();
        let now = crate::chats::now_ms();
        let wanted = block.to_vec();
        let kept = actor
            .with(move |m| {
                m.store
                    .map_tiles(&wanted, now.saturating_sub(KEPT_FOR_MS), now)
            })
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        let missing: Vec<TileKey> = block
            .iter()
            .zip(kept.iter().chain(std::iter::repeat(&None)))
            .filter(|(_, k)| k.is_none())
            .map(|(k, _)| *k)
            .collect();
        let fetched =
            futures_util::future::join_all(missing.iter().map(|&k| self.fetch_tile(k))).await;
        let mut rows: Vec<(TileKey, Result<MapTileRow, CoreError>, bool)> = block
            .iter()
            .zip(kept)
            .filter_map(|(k, r)| r.map(|r| (*k, Ok(r), false)))
            .collect();
        rows.extend(
            missing
                .into_iter()
                .zip(fetched)
                .map(|(k, got)| (k, got, true)),
        );
        let (mut mine, mut fresh) = (Ok(None), Vec::new());
        for (k, got, new) in rows {
            let tile = match got {
                Ok(r) => {
                    let t = Self::opened(r.clone()).await?;
                    // Only what opens is kept: a damaged answer is asked for again.
                    if new && (t.is_some() || !r.known) {
                        fresh.push((k, r));
                    }
                    Ok(t)
                }
                Err(e) => Err(e),
            };
            if let Ok(t) = &tile {
                keep(k, t.clone());
            }
            if k == key {
                mine = tile;
            }
        }
        if !fresh.is_empty() {
            // Best effort: a store that can't keep them only costs a fetch next time.
            let _ = actor
                .with(move |m| m.store.put_map_tiles(&fresh, now, KEPT_BYTES))
                .await;
        }
        mine
    }

    /// A tile's bytes from its row: `None` when the server has none or it doesn't inflate.
    async fn opened(row: MapTileRow) -> Result<Tile, CoreError> {
        if !row.known {
            return Ok(None);
        }
        tokio::task::spawn_blocking(move || maps::inflate(&row.body).map(Arc::new))
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))
    }

    /// One tile from the server, as it sent it.
    async fn fetch_tile(&self, key: TileKey) -> Result<MapTileRow, CoreError> {
        let (zoom, column, row) = key;
        let session = self.session()?;
        let answer = session
            .net
            .api()
            .unsigned_with(
                "GET",
                &format!("/v1/maps/v1/{zoom}/{column}/{row}"),
                None,
                &[("accept-encoding", "gzip")],
                crate::net::api_deadline(0),
            )
            .await
            .map_err(|_| CoreError::Messenger(songbird_app_core::Error::Network))?;
        let (known, body) = match answer.status {
            200 if answer.body.len() <= maps::MAX_TILE => (true, answer.body),
            204 => (true, Vec::new()),
            404 => (false, Vec::new()),
            _ => return Err(CoreError::Messenger(songbird_app_core::Error::Network)),
        };
        Ok(MapTileRow { known, body })
    }

    /// The shapes of one map tile, in tile coordinates (0 to 1 across), fills and lines in
    /// drawing order, labels with their rank. `None` when the server has no such tile or sent
    /// one that doesn't parse; an empty list for an empty tile (open sea).
    ///
    /// # Errors
    /// A zoom past [`MAP_MAX_ZOOM`] or a tile outside the world; no session; the network's.
    pub async fn map_tile(
        &self,
        zoom: u8,
        column: u32,
        row: u32,
    ) -> Result<Option<Vec<MapShape>>, CoreError> {
        let across = 1u64 << u32::from(zoom.min(31));
        if zoom > maps::MAX_ZOOM || u64::from(column) >= across || u64::from(row) >= across {
            return Err(CoreError::Invalid("that map tile isn't on the map"));
        }
        let Some(bytes) = self.tile_bytes((zoom, column, row)).await? else {
            return Ok(None);
        };
        if bytes.is_empty() {
            return Ok(Some(Vec::new()));
        }
        tokio::task::spawn_blocking(move || maps::shapes(&bytes, zoom))
            .await
            .map_err(|_| CoreError::Stopped(crate::actor::Stopped))
    }

    /// The named things in the deepest tiles around `at` (the one it's in, and its neighbours
    /// toward the nearest edges), placed in degrees.
    async fn named_around(&self, at: (f64, f64)) -> Result<Vec<Named>, CoreError> {
        if !(-85.0..=85.0).contains(&at.0) || !(-180.0..=180.0).contains(&at.1) {
            return Err(CoreError::Invalid("that place isn't on the map"));
        }
        let zoom = maps::MAX_ZOOM;
        let (fx, fy) = maps::project(at.0, at.1, f64::from(zoom));
        let across = 1i64 << zoom;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::as_conversions,
            reason = "within the zoom's grid"
        )]
        let (tx, ty) = (fx.floor() as i64, fy.floor() as i64);
        let dx = if fx.fract() < 0.5 { -1 } else { 1 };
        let dy = if fy.fract() < 0.5 { -1 } else { 1 };
        let mut named = Vec::new();
        for (ox, oy) in [(0, 0), (dx, 0), (0, dy), (dx, dy)] {
            let (col, row) = ((tx + ox).rem_euclid(across), ty + oy);
            if !(0..across).contains(&row) {
                continue;
            }
            let (Ok(col), Ok(row)) = (u32::try_from(col), u32::try_from(row)) else {
                continue;
            };
            let key = (zoom, col, row);
            // A neighbour that fails to load only narrows the answer.
            let bytes = match self.tile_bytes(key).await {
                Ok(Some(b)) => b,
                Err(e) if (ox, oy) == (0, 0) => return Err(e),
                Ok(None) | Err(_) => continue,
            };
            let spots = tokio::task::spawn_blocking(move || maps::spots(&bytes))
                .await
                .map_err(|_| CoreError::Stopped(crate::actor::Stopped))?
                .unwrap_or_default();
            named.extend(spots.into_iter().map(|spot| Named {
                line: spot.points.iter().map(|p| degrees(key, *p)).collect(),
                spot,
            }));
        }
        Ok(named)
    }

    /// Places near a point (WhatsApp's "Nearby places"), nearest first, from the map tiles on
    /// the device: the server learns nothing a map view of the area didn't tell it.
    ///
    /// # Errors
    /// A point off the map; no session; the network's.
    pub async fn nearby_places(&self, lat: f64, lon: f64) -> Result<Vec<Place>, CoreError> {
        let named = self.named_around((lat, lon)).await?;
        Ok(nearby((lat, lon), &named))
    }

    /// A pinned place's name from the map tiles: "Strada Lipscani 5", a café's name, or the
    /// neighbourhood; `None` when the tiles name nothing near (the app shows coordinates).
    ///
    /// # Errors
    /// A point off the map; no session; the network's.
    pub async fn describe_place(&self, lat: f64, lon: f64) -> Result<Option<String>, CoreError> {
        let named = self.named_around((lat, lon)).await?;
        Ok(describe((lat, lon), &named))
    }

    /// Searches places by name or address through Songbird's own geocoder (unsigned; `near`,
    /// rounded to a tenth of a degree by the server too, ranks places close to it first).
    ///
    /// # Errors
    /// An empty or overlong query; no session; [`songbird_app_core::Error::Network`] when the
    /// server has no search or can't be reached.
    pub async fn search_places(
        &self,
        query: String,
        near: Option<(f64, f64)>,
        lang: String,
    ) -> Result<Vec<Place>, CoreError> {
        #[derive(serde::Deserialize)]
        struct Found {
            places: Vec<Hit>,
        }
        #[derive(serde::Deserialize)]
        struct Hit {
            name: String,
            #[serde(default)]
            detail: String,
            #[serde(default)]
            kind: String,
            lat: f64,
            lon: f64,
        }
        let q = query.split_whitespace().collect::<Vec<_>>().join(" ");
        if q.is_empty() || q.len() > 128 {
            return Err(CoreError::Invalid(
                "search for a place by its name or address",
            ));
        }
        let mut path = String::from("/v1/places/search?q=");
        for b in q.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                path.push(char::from(b));
            } else {
                let _ = write!(path, "%{b:02X}");
            }
        }
        if let Some((lat, lon)) = near
            && (-90.0..=90.0).contains(&lat)
            && (-180.0..=180.0).contains(&lon)
        {
            let _ = write!(path, "&lat={lat:.1}&lon={lon:.1}");
        }
        if lang.len() == 2 && lang.bytes().all(|b| b.is_ascii_lowercase()) {
            path.push_str("&lang=");
            path.push_str(&lang);
        }
        let session = self.session()?;
        let answer = session
            .net
            .api()
            .unsigned("GET", &path, None, crate::net::api_deadline(0))
            .await
            .map_err(|_| CoreError::Messenger(songbird_app_core::Error::Network))?;
        if answer.status != 200 {
            return Err(CoreError::Messenger(songbird_app_core::Error::Network));
        }
        let found: Found = serde_json::from_slice(&answer.body)
            .map_err(|_| CoreError::Messenger(songbird_app_core::Error::Network))?;
        Ok(found
            .places
            .into_iter()
            .filter(|h| (-90.0..=90.0).contains(&h.lat) && (-180.0..=180.0).contains(&h.lon))
            .take(10)
            .map(|h| Place {
                name: h.name.chars().take(256).collect(),
                detail: h.detail.chars().take(512).collect(),
                kind: h.kind.chars().take(64).collect(),
                lat: h.lat,
                lon: h.lon,
                distance_m: 0,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]
    use super::*;

    fn spot(kind: SpotKind, name: &str, class: &str, line: &[(f64, f64)]) -> Named {
        Named {
            spot: Spot {
                kind,
                name: name.into(),
                class: class.into(),
                points: Vec::new(),
            },
            line: line.to_vec(),
        }
    }

    #[test]
    fn deep_tiles_come_in_aligned_blocks_of_four() {
        assert_eq!(
            block_of((11, 5, 7)),
            vec![(11, 5, 7)],
            "shallow tiles alone"
        );
        let b = block_of((14, 9379, 5929));
        assert_eq!(
            b,
            vec![
                (14, 9378, 5928),
                (14, 9379, 5928),
                (14, 9378, 5929),
                (14, 9379, 5929)
            ]
        );
        for k in &b {
            assert_eq!(
                block_of(*k),
                b,
                "every tile of a block names the same block"
            );
        }
        assert_eq!(block_of((12, 0, 0)).len(), 4);
        let edge = (14, (1 << 14) - 1, (1 << 14) - 1);
        assert!(
            block_of(edge)
                .iter()
                .all(|&(_, x, y)| x < 1 << 14 && y < 1 << 14),
            "never off the map"
        );
    }

    #[test]
    fn distances_are_metres() {
        let d = distance_m((44.4268, 26.1025), (44.4368, 26.1025));
        assert!((d - 1_112.0).abs() < 5.0, "{d}");
        assert!(distance_m((1.0, 1.0), (1.0, 1.0)) < 1e-6);
    }

    #[test]
    fn a_pin_is_named_by_its_street_and_number_then_what_is_there() {
        let at = (44.4300, 26.1000);
        // A street running east-west 10 m north of the pin, a number 5 m away.
        let street = spot(
            SpotKind::Street,
            "Strada Lipscani",
            "minor",
            &[(44.43009, 26.0990), (44.43009, 26.1010)],
        );
        let number = spot(SpotKind::Number, "5", "", &[(44.43004, 26.1000)]);
        let town = spot(
            SpotKind::Place,
            "Lipscani",
            "neighbourhood",
            &[(44.431, 26.101)],
        );
        let named = vec![street, number, town];
        assert_eq!(describe(at, &named).as_deref(), Some("Strada Lipscani 5"));
        // A café right on the pin wins.
        let mut with_cafe = named;
        with_cafe.push(spot(
            SpotKind::Poi,
            "Cafe Central",
            "cafe",
            &[(44.43001, 26.10001)],
        ));
        assert_eq!(describe(at, &with_cafe).as_deref(), Some("Cafe Central"));
        // Far from everything but a neighbourhood.
        let far = vec![spot(
            SpotKind::Place,
            "Lipscani",
            "neighbourhood",
            &[(44.44, 26.11)],
        )];
        assert_eq!(describe(at, &far).as_deref(), Some("Lipscani"));
        assert_eq!(describe(at, &[]), None);
    }

    #[test]
    fn nearby_places_are_points_of_interest_nearest_first_with_their_street() {
        let at = (44.4300, 26.1000);
        let named = vec![
            spot(
                SpotKind::Poi,
                "Far shop",
                "supermarket",
                &[(44.4350, 26.1000)],
            ),
            spot(SpotKind::Poi, "Cafe", "cafe", &[(44.43005, 26.1000)]),
            spot(SpotKind::Poi, "Cafe", "cafe", &[(44.43005, 26.1000)]),
            spot(SpotKind::Poi, "Too far", "bar", &[(44.50, 26.10)]),
            spot(
                SpotKind::Street,
                "Strada Lipscani",
                "minor",
                &[(44.43009, 26.0990), (44.43009, 26.1010)],
            ),
        ];
        let p = nearby(at, &named);
        assert_eq!(
            p.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            ["Cafe", "Far shop"]
        );
        assert_eq!(p[0].detail, "Strada Lipscani");
        assert_eq!(p[0].kind, "cafe");
        assert!(p[0].distance_m < 10);
        assert!(
            (550..=560).contains(&p[1].distance_m),
            "{}",
            p[1].distance_m
        );
    }
}
