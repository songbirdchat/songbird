//! Maps for the apps (D-0142, BE-23, GAP-19): one OpenStreetMap tile's shapes from Songbird's
//! own server, decoded and styled in the core; the app draws them.
#![allow(
    clippy::needless_pass_by_value,
    reason = "BoltFFI's exports take their arguments as owned values from the other side"
)]

use boltffi::{data, export};
use songbird_session as core;

use crate::{CoreFailure, SongbirdCore};

/// What a shape is, which decides its colour and width.
#[data]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MapClass {
    Green,
    Urban,
    Water,
    Building,
    Waterway,
    Boundary,
    Path,
    Minor,
    Secondary,
    Primary,
    Motorway,
    Rail,
    Place,
}

impl From<core::MapClass> for MapClass {
    fn from(c: core::MapClass) -> Self {
        match c {
            core::MapClass::Green => Self::Green,
            core::MapClass::Urban => Self::Urban,
            core::MapClass::Water => Self::Water,
            core::MapClass::Building => Self::Building,
            core::MapClass::Waterway => Self::Waterway,
            core::MapClass::Boundary => Self::Boundary,
            core::MapClass::Path => Self::Path,
            core::MapClass::Minor => Self::Minor,
            core::MapClass::Secondary => Self::Secondary,
            core::MapClass::Primary => Self::Primary,
            core::MapClass::Motorway => Self::Motorway,
            core::MapClass::Rail => Self::Rail,
            core::MapClass::Place => Self::Place,
        }
    }
}

/// One shape in tile coordinates (0 to 1 across the tile).
#[data]
#[derive(Debug, Clone, PartialEq)]
pub struct MapShape {
    pub class: MapClass,
    /// Filled (a ring), else stroked (a line) or a label.
    pub filled: bool,
    /// Every part's points, x then y, one after another.
    pub points: Vec<f32>,
    /// Where each part ends in `points`, in points (not numbers).
    pub ends: Vec<u32>,
    /// A label's text (places).
    pub label: Option<String>,
    /// A label's importance (lower first).
    pub rank: u32,
}

impl From<core::MapShape> for MapShape {
    fn from(s: core::MapShape) -> Self {
        let mut points = Vec::new();
        let mut ends = Vec::with_capacity(s.parts.len());
        for part in s.parts {
            for (x, y) in part {
                points.push(x);
                points.push(y);
            }
            ends.push(u32::try_from(points.len() / 2).unwrap_or(u32::MAX));
        }
        Self {
            class: s.class.into(),
            filled: s.class.filled(),
            points,
            ends,
            label: s.label,
            rank: s.rank,
        }
    }
}

/// One map tile: its shapes, or nothing there to draw (`known` false: the server has no such
/// tile, or it didn't parse).
#[data]
#[derive(Debug, Clone, PartialEq)]
pub struct MapTile {
    pub known: bool,
    pub shapes: Vec<MapShape>,
}

#[export]
impl SongbirdCore {
    /// The deepest zoom the server has tiles for; the app over-zooms beyond it.
    pub fn map_max_zoom(&self) -> u8 {
        core::MAP_MAX_ZOOM
    }

    /// A line's width in points at zoom `zoom` (0 for fills and labels).
    pub fn map_line_width(&self, class: MapClass, zoom: f32) -> f32 {
        let c = match class {
            MapClass::Green => core::MapClass::Green,
            MapClass::Urban => core::MapClass::Urban,
            MapClass::Water => core::MapClass::Water,
            MapClass::Building => core::MapClass::Building,
            MapClass::Waterway => core::MapClass::Waterway,
            MapClass::Boundary => core::MapClass::Boundary,
            MapClass::Path => core::MapClass::Path,
            MapClass::Minor => core::MapClass::Minor,
            MapClass::Secondary => core::MapClass::Secondary,
            MapClass::Primary => core::MapClass::Primary,
            MapClass::Motorway => core::MapClass::Motorway,
            MapClass::Rail => core::MapClass::Rail,
            MapClass::Place => core::MapClass::Place,
        };
        c.width(zoom)
    }

    /// One tile's shapes from Songbird's own map server (unsigned: no account is named).
    pub async fn map_tile(&self, z: u8, x: u32, y: u32) -> Result<MapTile, CoreFailure> {
        self.on_core(move |core| async move {
            let shapes = core.map_tile(z, x, y).await?;
            Ok(MapTile {
                known: shapes.is_some(),
                shapes: shapes
                    .unwrap_or_default()
                    .into_iter()
                    .map(MapShape::from)
                    .collect(),
            })
        })
        .await
    }
}

/// A place near a point, or found by a search (D-0318).
#[data]
#[derive(Debug, Clone, PartialEq)]
pub struct FoundPlace {
    pub name: String,
    /// Its street and town, or what it is.
    pub detail: String,
    /// `OpenStreetMap`'s kind (`cafe`, `supermarket`, `city`, …).
    pub kind: String,
    pub lat: f64,
    pub lon: f64,
    /// Metres from the point asked about (0 for a search).
    pub distance_m: u32,
}

impl From<core::Place> for FoundPlace {
    fn from(p: core::Place) -> Self {
        Self {
            name: p.name,
            detail: p.detail,
            kind: p.kind,
            lat: p.lat,
            lon: p.lon,
            distance_m: p.distance_m,
        }
    }
}

/// A running live location (D-0318).
#[data]
#[derive(Debug, Clone, PartialEq)]
pub struct LiveShare {
    pub chat: Vec<u8>,
    /// The sharer.
    pub author: Vec<u8>,
    /// The message that started it.
    pub id: Vec<u8>,
    pub lat: f64,
    pub lon: f64,
    /// Metres (0 unknown).
    pub accuracy_m: u32,
    /// When it ends (this device's clock).
    pub ends_ms: u64,
    /// When it last moved.
    pub updated_ms: u64,
    /// This device sends its moves (it can stop it).
    pub here: bool,
}

impl From<core::LiveShare> for LiveShare {
    fn from(s: core::LiveShare) -> Self {
        Self {
            chat: s.chat.to_vec(),
            author: s.author.to_vec(),
            id: s.id.to_vec(),
            lat: s.lat,
            lon: s.lon,
            accuracy_m: s.accuracy_m,
            ends_ms: s.ends_ms,
            updated_ms: s.updated_ms,
            here: s.here,
        }
    }
}

#[export]
impl SongbirdCore {
    /// Places near a point, nearest first, named from the map tiles on the device (the server
    /// learns nothing a map view of the area didn't tell it).
    pub async fn nearby_places(&self, lat: f64, lon: f64) -> Result<Vec<FoundPlace>, CoreFailure> {
        self.on_core(move |core| async move {
            Ok(core
                .nearby_places(lat, lon)
                .await?
                .into_iter()
                .map(FoundPlace::from)
                .collect())
        })
        .await
    }

    /// A pinned point's name from the map tiles ("Strada Lipscani 5", a café, the
    /// neighbourhood); empty when the tiles name nothing near.
    pub async fn describe_place(&self, lat: f64, lon: f64) -> Result<String, CoreFailure> {
        self.on_core(move |core| async move {
            Ok(core.describe_place(lat, lon).await?.unwrap_or_default())
        })
        .await
    }

    /// Searches places by name or address on Songbird's own geocoder, preferring those near
    /// `(near_lat, near_lon)` when `near` (rounded to ~10 km before it leaves the device's
    /// server); `lang` a two-letter language for names.
    pub async fn search_places(
        &self,
        query: String,
        near: bool,
        near_lat: f64,
        near_lon: f64,
        lang: String,
    ) -> Result<Vec<FoundPlace>, CoreFailure> {
        self.on_core(move |core| async move {
            Ok(core
                .search_places(query, near.then_some((near_lat, near_lon)), lang)
                .await?
                .into_iter()
                .map(FoundPlace::from)
                .collect())
        })
        .await
    }

    /// Starts sharing this device's location with `chat` for `seconds` (900, 3,600 or
    /// 28,800): its message id. Hand every fix to [`Self::live_location_moved`] after.
    pub async fn start_live_location(
        &self,
        chat: Vec<u8>,
        lat: f64,
        lon: f64,
        accuracy_m: f64,
        seconds: u32,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = crate::id16(&chat, "the chat")?;
        self.on_core(move |core| async move {
            core.start_live_location(chat, lat, lon, accuracy_m, seconds)
                .await
        })
        .await
        .map(|id| id.to_vec())
    }

    /// Asks the people in `chat` where they are (D-0323): its message id.
    pub async fn request_location(&self, chat: Vec<u8>) -> Result<Vec<u8>, CoreFailure> {
        let chat = crate::id16(&chat, "the chat")?;
        self.on_core(move |core| async move { core.request_location(chat).await })
            .await
            .map(|id| id.to_vec())
    }

    /// Answers location request `id` (by `author`) in `chat` with this device's position:
    /// once (`seconds` 0; `name` the place's name from `describe_place`) or live for 900,
    /// 3,600 or 28,800 seconds (then hand every fix to [`Self::live_location_moved`]). Its
    /// message id.
    #[allow(
        clippy::too_many_arguments,
        reason = "the request and the answer's fields"
    )]
    pub async fn answer_location_request(
        &self,
        chat: Vec<u8>,
        author: Vec<u8>,
        id: Vec<u8>,
        lat: f64,
        lon: f64,
        accuracy_m: f64,
        seconds: u32,
        name: String,
    ) -> Result<Vec<u8>, CoreFailure> {
        let chat = crate::id16(&chat, "the chat")?;
        let author = crate::id16(&author, "the request's author")?;
        let id = crate::id16(&id, "the request")?;
        self.on_core(move |core| async move {
            core.answer_location_request(chat, author, id, lat, lon, accuracy_m, seconds, name)
                .await
        })
        .await
        .map(|id| id.to_vec())
    }

    /// Declines location request `id` (by `author`) in `chat`; the chat sees it.
    pub async fn decline_location_request(
        &self,
        chat: Vec<u8>,
        author: Vec<u8>,
        id: Vec<u8>,
    ) -> Result<(), CoreFailure> {
        let chat = crate::id16(&chat, "the chat")?;
        let author = crate::id16(&author, "the request's author")?;
        let id = crate::id16(&id, "the request")?;
        self.on_core(
            move |core| async move { core.decline_location_request(chat, author, id).await },
        )
        .await
    }

    /// A new position fix: sent to the shares that are due one. Answers how many shares are
    /// still running here; at 0 the app stops following the location.
    pub async fn live_location_moved(
        &self,
        lat: f64,
        lon: f64,
        accuracy_m: f64,
    ) -> Result<u32, CoreFailure> {
        self.on_core(
            move |core| async move { core.live_location_moved(lat, lon, accuracy_m).await },
        )
        .await
    }

    /// Stops one of this device's live locations now.
    pub async fn stop_live_location(&self, id: Vec<u8>) -> Result<(), CoreFailure> {
        let id = crate::id16(&id, "the live location")?;
        self.on_core(move |core| async move { core.stop_live_location(id).await })
            .await
    }

    /// Stops every live location this device is sharing.
    pub async fn stop_all_live_locations(&self) -> Result<(), CoreFailure> {
        self.on_core(move |core| async move { core.stop_all_live_locations().await })
            .await
    }

    /// The live locations this device is sharing, soonest to end first.
    pub async fn live_shares_here(&self) -> Result<Vec<LiveShare>, CoreFailure> {
        self.on_core(move |core| async move {
            Ok(core
                .live_shares_here()
                .await?
                .into_iter()
                .map(LiveShare::from)
                .collect())
        })
        .await
    }

    /// Everyone sharing their live location in `chat` now, this account included.
    pub async fn live_shares_in(&self, chat: Vec<u8>) -> Result<Vec<LiveShare>, CoreFailure> {
        let chat = crate::id16(&chat, "the chat")?;
        self.on_core(move |core| async move {
            Ok(core
                .live_shares_in(chat)
                .await?
                .into_iter()
                .map(LiveShare::from)
                .collect())
        })
        .await
    }
}
