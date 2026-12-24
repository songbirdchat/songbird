//! Native geocoding service and index.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub mod query;
pub use query::Query;
pub mod index;
pub use index::{Builder, Index};

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Document {
    pub uid: String,
    pub osm_type: String,
    pub osm_id: i64,
    pub osm_key: String,
    pub osm_value: String,
    pub layer: String,
    pub names: BTreeMap<String, String>,
    pub address: BTreeMap<String, BTreeMap<String, String>>,
    pub country_code: String,
    pub housenumber: String,
    pub postcode: String,
    pub categories: Vec<String>,
    pub extra: BTreeMap<String, String>,
    pub lon: f64,
    pub lat: f64,
    pub importance: f64,
    #[serde(skip)]
    pub score: f64,
    pub bbox: Option<[f64; 4]>,
    pub geometry: Option<serde_json::Value>,
}

pub mod import;
pub mod output;
pub mod server;
pub mod uid;
