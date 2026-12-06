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
