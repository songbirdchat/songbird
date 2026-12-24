//! Photon GeoJSON. The index supplies ranked documents after street
//! deduplication. Keep the emitted order and borrow data during serialization.
use crate::{
    Document, Query,
    query::{Mode, blank},
};
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

type Names = BTreeMap<String, String>;
type Properties = Map<String, Value>;
const ADDRESS_FIELDS: &[&str] = &[
    "street", "locality", "district", "city", "county", "state", "country",
];
const SECONDARY: &[&str] = &["housename", "int", "loc", "reg", "alt", "old"];

// Support dump-style OSM names and already normalized Photon name maps.
fn name_key(key: &str) -> &str {
    let key = key.strip_prefix("_place_").unwrap_or(key);
    match key {
        "name" => "default",
        "addr:housename" => "housename",
        "int_name" => "int",
        "loc_name" => "loc",
        "reg_name" => "reg",
        "alt_name" => "alt",
        "old_name" => "old",
        _ => key.strip_prefix("name:").unwrap_or(key),
    }
}

fn localized<'a>(names: &'a Names, query: &Query, allow_secondary: bool) -> Option<&'a str> {
    names
        .iter()
        .filter_map(|(key, value)| {
            let is_ordinary = !key.starts_with("_place_");
            let key = name_key(key);
            let rank = if key == query.lang {
                0
            } else if key == query.default_language {
                1
            } else if key == "default" {
                2
            } else if allow_secondary {
                3 + SECONDARY.iter().position(|&s| s == key)?
            } else {
                return None;
            };
            let trimmed = value.trim_matches(blank);
            if trimmed.is_empty() {
                return None;
            }
            Some(((rank, is_ordinary), trimmed))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, value)| value)
}

fn debug_names(names: &Names, place: bool) -> Value {
    let mut fields = Properties::new();
    for (key, value) in names {
        let value = value.trim_matches(blank);
        if value.is_empty() {
            continue;
        }
        let normalized = name_key(key);
        // NameMap excludes metadata such as ISO3166-2, short_name and
        // brand tags. Address rows contain only localized primary names.
        let include = if SECONDARY.contains(&normalized) {
            place
        } else {
            normalized == "default"
                || key.trim_start_matches("_place_").starts_with("name:")
                || ((2..=3).contains(&normalized.len())
                    && normalized.bytes().all(|b| b.is_ascii_lowercase()))
        };
        if !include {
            continue;
        }
        if key.starts_with("_place_") || !fields.contains_key(normalized) {
            fields.insert(normalized.to_owned(), Value::String(value.to_owned()));
        }
    }
    Value::Object(fields)
}

// Borrow fields from the candidate through serialization. In particular,
// full geometries and localized address maps can dwarf the point response.
#[derive(Serialize)]
struct Feature<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    properties: FeatureProperties<'a>,
    geometry: Geometry<'a>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Geometry<'a> {
    Shape(&'a Value),
    Point {
        #[serde(rename = "type")]
        kind: &'static str,
        coordinates: [f64; 2],
    },
}

// PhotonDocSerializer stores only non-point shapes. A point response
// always uses the same centroid as the spatial index.
fn stored_shape(d: &Document) -> Option<&Value> {
    let shape = d.geometry.as_ref()?;
    (shape.get("type")?.as_str()? != "Point").then_some(shape)
}

struct FeatureProperties<'a>(&'a Query, &'a Document);

fn write_identity<M: SerializeMap>(map: &mut M, d: &Document) -> Result<(), M::Error> {
    if !d.osm_type.is_empty() {
        map.serialize_entry("osm_type", &d.osm_type)?;
        map.serialize_entry("osm_id", &d.osm_id)?;
    }
    for (field, value) in [
        ("osm_key", &d.osm_key),
        ("osm_value", &d.osm_value),
        ("type", &d.layer),
        ("housenumber", &d.housenumber),
    ] {
        if !value.is_empty() {
            map.serialize_entry(field, value)?;
        }
    }
    Ok(())
}

fn write_details<M: SerializeMap>(map: &mut M, d: &Document) -> Result<(), M::Error> {
    if !d.postcode.is_empty() {
        map.serialize_entry("postcode", &d.postcode)?;
    }
    if !d.country_code.is_empty() {
        map.serialize_entry("countrycode", &d.country_code)?;
    }
    if !d.extra.is_empty() {
        map.serialize_entry("extra", &d.extra)?;
    }
    Ok(())
}

impl Serialize for FeatureProperties<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(query, d) = *self;
        let mut map = serializer.serialize_map(None)?;
        write_identity(&mut map, d)?;
        if let Some(name) = localized(&d.names, query, true) {
            map.serialize_entry("name", name)?;
        }
        if !d.address.is_empty() {
            for field in ADDRESS_FIELDS {
                if let Some(value) = d
                    .address
                    .get(*field)
                    .and_then(|names| localized(names, query, false))
                {
                    map.serialize_entry(field, value)?;
                }
            }
        }
        write_details(&mut map, d)?;
        if let Some([west, south, east, north]) = d.bbox
            && west != east
            && south != north
        {
            map.serialize_entry("extent", &[west, north, east, south])?;
        }
        map.end()
    }
}

struct DebugInfo<'a>(&'a Document);

impl Serialize for DebugInfo<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let d = self.0;
        let mut map = serializer.serialize_map(None)?;
        write_identity(&mut map, d)?;
        write_details(&mut map, d)?;
        map.serialize_entry("importance", &d.importance)?;
        // Photon IndexMapping excludes categories and collector from _source.
        if let Some(shape) = stored_shape(d) {
            map.serialize_entry("geometry", shape)?;
        }
        map.end()
    }
}

#[derive(Serialize)]
struct DebugItem<'a> {
    infos: DebugInfo<'a>,
    #[serde(rename = "localeTags")]
    locale_tags: Properties,
    score: f64,
}

fn debug_data(doc: &Document) -> DebugItem<'_> {
    let mut locales = Properties::new();
    if !doc.names.is_empty() {
        locales.insert("name".into(), debug_names(&doc.names, true));
    }
    for (field, names) in &doc.address {
        if ADDRESS_FIELDS.contains(&field.as_str()) {
            locales.insert(field.clone(), debug_names(names, false));
        }
    }
    DebugItem {
        infos: DebugInfo(doc),
        locale_tags: locales,
        score: doc.score,
    }
}

struct Features<'a>(&'a Query, &'a [Document]);

impl Serialize for Features<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(query, docs) = *self;
        serializer.collect_seq(docs.iter().map(|d| Feature {
            kind: "Feature",
            properties: FeatureProperties(query, d),
            geometry: match stored_shape(d) {
                Some(shape) if query.geometry => Geometry::Shape(shape),
                _ => Geometry::Point {
                    kind: "Point",
                    coordinates: [d.lon, d.lat],
                },
            },
        }))
    }
}

#[derive(Serialize)]
struct DebugProperties<'a> {
    raw_data: Vec<DebugItem<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    debug: Option<Properties>,
}

#[derive(Serialize)]
struct Collection<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    features: Features<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    properties: Option<DebugProperties<'a>>,
}

fn view<'a>(query: &'a Query, docs: &'a mut Vec<Document>) -> Collection<'a> {
    docs.truncate(query.limit);
    for doc in docs.iter_mut() {
        doc.country_code.make_ascii_uppercase();
    }
    Collection {
        kind: "FeatureCollection",
        features: Features(query, docs),
        properties: query.debug.then(|| DebugProperties {
            raw_data: docs.iter().map(debug_data).collect(),
            debug: (query.mode == Mode::Forward).then(Properties::new),
        }),
    }
}

/// Write directly to the response buffer, without an intermediate JSON tree.
pub fn collection_bytes(query: &Query, mut docs: Vec<Document>) -> Result<Vec<u8>, String> {
    // sonic-rs reserves six bytes per input byte plus SIMD padding while
    // escaping each string. Allow room for the collection type even on a miss.
    let mut body = Vec::with_capacity(160 + 240 * docs.len().min(query.limit));
    sonic_rs::to_writer(&mut body, &view(query, &mut docs)).map_err(|e| e.to_string())?;
    Ok(body)
}

pub fn collection(query: &Query, mut docs: Vec<Document>) -> Value {
    json!(view(query, &mut docs))
}

#[cfg(test)]
mod tests {
    // Photon 1.3.0 GeoJsonFormatterTest and captured synthetic HTTP fixtures.
    use super::*;
    use serde_json::json;

    fn city() -> Document {
        Document {
            uid: "1".into(),
            osm_type: "N".into(),
            osm_id: 3,
            osm_key: "place".into(),
            osm_value: "city".into(),
            layer: "city".into(),
            country_code: "ro".into(),
            categories: vec!["osm.place.city".into()],
            names: BTreeMap::from([
                ("name".into(), "Brașov".into()),
                ("name:en".into(), "Brasov".into()),
            ]),
            lon: 25.59,
            lat: 45.65,
            importance: 0.8,
            ..Document::default()
        }
    }

    #[test]
    fn place_name_overrides_match_in_debug_and_feature() {
        let mut d = city();
        d.names.insert("_place_name".to_owned(), "Alias".to_owned());
        let res = collection(
            &Query {
                debug: true,
                ..Query::default()
            },
            vec![d],
        );
        assert_eq!(res["features"][0]["properties"]["name"], "Alias");
        assert_eq!(
            res["properties"]["raw_data"][0]["localeTags"]["name"]["default"],
            "Alias"
        );
    }

    #[test]
    fn strip_names_like_java_and_limit_address_debug_keys() {
        let mut d = city();
        d.names = BTreeMap::from([
            ("name".into(), "  \u{00a0}Casa\u{00a0}  ".into()),
            ("name:en".into(), "\u{001c}House\u{001c}".into()),
            ("short_name".into(), "omit".into()),
            ("alt_name".into(), "Villa".into()),
        ]);
        d.address.insert(
            "city".into(),
            BTreeMap::from([
                ("name".into(), "Brașov".into()),
                ("ISO3166-2".into(), "RO-BV".into()),
                ("alt_name".into(), "omit".into()),
            ]),
        );
        let q = Query {
            debug: true,
            ..Query::default()
        };
        let res = collection(&q, vec![d]);
        let name = "\u{00a0}Casa\u{00a0}";
        assert_eq!(res["features"][0]["properties"]["name"], name);
        assert_eq!(
            res["properties"]["raw_data"][0]["localeTags"],
            json!({
                "name":{"default":name,"en":"House","alt":"Villa"},
                "city":{"default":"Brașov"}
            })
        );
    }

    #[test]
    fn wire_bytes_match_value_with_and_without_debug() {
        let mut d = city();
        d.extra.insert("note".into(), "O'Brien & Köln".into());
        d.geometry = Some(json!({"type":"LineString","coordinates":[[1.,2.],[3.,4.]]}));
        d.bbox = Some([1., 2., 3., 4.]);
        for debug in [false, true] {
            let q = Query {
                debug,
                geometry: true,
                ..Query::default()
            };
            let docs = vec![d.clone(), city()];
            let bytes = collection_bytes(&q, docs.clone()).unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&bytes).unwrap(),
                collection(&q, docs)
            );
        }
    }

    #[test]
    fn exact_point_and_collection() {
        let q = Query::default();
        assert_eq!(
            collection(&q, vec![]),
            json!({"type":"FeatureCollection","features":[]})
        );
        assert_eq!(
            collection(&q, vec![city()]),
            json!({"type":"FeatureCollection","features":[
                {"type":"Feature","properties":{"osm_type":"N","osm_id":3,"osm_key":"place","osm_value":"city","type":"city","name":"Brașov","countrycode":"RO"},"geometry":{"type":"Point","coordinates":[25.59,45.65]}}
            ]})
        );
    }

    #[test]
    fn requested_then_configured_then_local_language() {
        let mut d = city();
        d.names = BTreeMap::from([
            ("default".into(), "Αθήνα".into()),
            ("en".into(), "Athens".into()),
        ]);
        d.address.insert(
            "country".into(),
            BTreeMap::from([
                ("name".into(), "Ελλάδα".into()),
                ("name:en".into(), "Greece".into()),
            ]),
        );
        d.address.insert(
            "state".into(),
            BTreeMap::from([("name".into(), "Αττική".into())]),
        );
        let mut q = Query {
            lang: "nl".into(),
            default_language: "en".into(),
            ..Query::default()
        };
        let res = collection(&q, vec![d.clone()]);
        let p = &res["features"][0]["properties"];
        assert_eq!(p["name"], "Athens");
        assert_eq!(p["country"], "Greece");
        assert_eq!(p["state"], "Αττική");
        q.lang = "default".into();
        let res = collection(&q, vec![d]);
        let p = &res["features"][0]["properties"];
        assert_eq!(p["name"], "Αθήνα");
        assert_eq!(p["country"], "Ελλάδα");
    }

    #[test]
    fn secondary_names_are_for_the_place_only() {
        let mut d = city();
        d.names = BTreeMap::from([
            ("addr:housename".into(), "Casa".into()),
            ("int_name".into(), "House".into()),
            ("old_name".into(), "Former".into()),
        ]);
        d.address.insert("city".into(), d.names.clone());
        d.address.insert(
            "unknown".into(),
            BTreeMap::from([("name".into(), "hidden".into())]),
        );
        d.housenumber = "2B".into();
        d.postcode = "500000".into();
        d.extra.insert("wheelchair".into(), "yes".into());
        d.osm_type.clear();
        let res = collection(&Query::default(), vec![d]);
        let p = &res["features"][0]["properties"];
        assert_eq!(p["name"], "Casa");
        assert_eq!(p["housenumber"], "2B");
        assert_eq!(p["postcode"], "500000");
        assert_eq!(p["extra"], json!({"wheelchair":"yes"}));
        for key in ["city", "unknown", "osm_type", "osm_id"] {
            assert!(p.get(key).is_none());
        }
    }

    #[test]
    fn geometry_is_opt_in_extent_is_northwest_to_southeast() {
        let shape = json!({"type":"LineString","coordinates":[[1.,2.],[3.,4.]]});
        let mut d = city();
        d.geometry = Some(shape.clone());
        d.bbox = Some([1., 2., 3., 4.]);
        let res = collection(&Query::default(), vec![d.clone()]);
        let f = &res["features"][0];
        assert_eq!(f["geometry"]["type"], "Point");
        assert_eq!(f["properties"]["extent"], json!([1., 4., 3., 2.]));
        let mut point = city();
        point.bbox = Some([3., 2., 3., 4.]);
        point.geometry = Some(json!({"type":"Point","coordinates":[77.,22.]}));
        let q = Query {
            geometry: true,
            ..Query::default()
        };
        let res = collection(&q, vec![d, point]);
        assert_eq!(res["features"][0]["geometry"], shape);
        assert_eq!(
            res["features"][1]["geometry"],
            json!({"type":"Point","coordinates":[25.59,45.65]})
        );
        assert!(res["features"][1]["properties"].get("extent").is_none());
    }

    #[test]
    fn debug_properties_follow_feature_order_and_never_echo_query() {
        let mut q = Query {
            debug: true,
            limit: 1,
            q: "private search".into(),
            ..Query::default()
        };
        let res = collection(&q, vec![city(), city()]);
        assert_eq!(res["features"].as_array().unwrap().len(), 1);
        let debug = &res["properties"];
        assert_eq!(debug["raw_data"].as_array().unwrap().len(), 1);
        assert_eq!(debug["debug"], json!({}));
        let item = &debug["raw_data"][0];
        assert_eq!(
            item["localeTags"]["name"],
            json!({"default":"Brașov","en":"Brasov"})
        );
        assert_eq!(item["infos"]["importance"], 0.8);
        assert!(item["infos"].get("name").is_none());
        assert!(item["infos"].get("categories").is_none());
        assert_eq!(item["score"], 0.0);
        assert!(!res.to_string().contains(&q.q));
        q.mode = Mode::Reverse;
        let res = collection(&q, vec![city()]);
        assert!(res["properties"].get("debug").is_none());
    }
}
