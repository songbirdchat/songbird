//! Streaming Nominatim 0.1 JSON Lines reader. See Photon 1.3.0 JsonReader
//! and AddressType (Apache-2.0). Input is a trusted offline export.
use crate::{Builder, Document, uid::make_uid};
use serde::{Deserialize, Serialize};
use sonic_rs::LazyValue;
use std::{
    collections::{BTreeMap, HashMap},
    io::{BufRead, Read},
};
type Names = BTreeMap<String, String>;
type Result<T> = std::result::Result<T, String>;
const MAX_LINE: usize = 16 << 20;
// Each variant serializes the whole document, including any geometry.
const MAX_HOUSE_NUMBERS: usize = 4096;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    pub languages: Vec<String>,
    pub countries: Vec<String>,
    pub extra_tags: Vec<String>,
    pub geometries: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            languages: crate::query::Config::default().languages,
            countries: vec![],
            extra_tags: vec![],
            geometries: false,
        }
    }
}
#[derive(Default, Debug)]
pub struct Report {
    pub indexed: u64,
    pub deleted: u64,
    pub bytes: u64,
    pub date: String,
}

#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(rename = "type", borrow)]
    kind: &'a str,
    #[serde(borrow)]
    content: LazyValue<'a>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Features {
    sorted_by_country: bool,
    has_addresslines: Option<bool>,
}
#[derive(Deserialize)]
struct Header {
    version: String,
    #[serde(default)]
    features: Features,
    data_timestamp: Option<String>,
}
#[derive(Deserialize)]
struct Country {
    country_code: String,
    name: Names,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Id {
    Int(i64),
    Text(String),
}
impl Id {
    fn checked(self) -> Result<String> {
        let s = match self {
            Self::Int(n) => return Ok(n.to_string()),
            Self::Text(t) => t,
        };
        if s.is_empty()
            || s.len() > 60
            || !s
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return Err("invalid place id".into());
        }
        Ok(s)
    }
}
#[derive(Deserialize)]
struct Ref {
    place_id: Id,
    isaddress: bool,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Address {
    One(String),
    List(Vec<serde_json::Value>),
    Other(serde::de::IgnoredAny),
}
impl Address {
    // Photon AddressMap.getMainAddress uses the first *string* under each key.
    fn first(self) -> Option<String> {
        match self {
            Self::One(s) => Some(s),
            Self::List(list) => list.into_iter().find_map(|v| match v {
                serde_json::Value::String(s) => Some(s),
                _ => None,
            }),
            Self::Other(_) => None,
        }
    }

    fn has_text(&self) -> bool {
        match self {
            Self::One(_) => true,
            Self::List(list) => list.iter().any(serde_json::Value::is_string),
            Self::Other(_) => false,
        }
    }
}

// PhotonDocAddressSet (Apache-2.0). Reject the whole field if a comma-delimited
// part is three or more non-digits. Semicolons split numbers only after this check.
fn house_numbers(value: &str) -> impl Iterator<Item = &str> {
    let bad = value
        .split(',')
        .any(|part| part.chars().take(3).count() == 3 && !part.bytes().any(|b| b.is_ascii_digit()));
    let mut remaining = if bad { "" } else { value };
    std::iter::from_fn(move || {
        while !remaining.is_empty() {
            // Photon removes whitespace at separators *before* measuring
            // UTF-16 length, but trims the outer whitespace afterwards.
            let space = |c: char| c.is_ascii_whitespace() || c == '\x0b';
            let number = if let Some((head, tail)) = remaining.split_once([',', ';']) {
                remaining = tail.trim_start_matches(space);
                head.trim_end_matches(space)
            } else {
                std::mem::take(&mut remaining)
            };
            if !number.trim().is_empty() && number.encode_utf16().take(20).count() < 20 {
                return Some(number.trim_matches(|c| c <= ' '));
            }
        }
        None
    })
}

struct AddressSet {
    place: String,
    block: String,
    conscription: String,
    street_number: String,
    house: String,
    has_street: bool,
}

impl AddressSet {
    fn take(map: &mut BTreeMap<String, Address>) -> Self {
        let mut take = |key| map.remove(key).and_then(Address::first).unwrap_or_default();
        Self {
            place: take("place"),
            block: take("block_number"),
            conscription: take("conscriptionnumber"),
            street_number: take("streetnumber"),
            house: take("housenumber"),
            has_street: map.get("street").is_some_and(Address::has_text),
        }
    }

    fn variants(&self) -> impl Iterator<Item = (&str, Option<&str>)> {
        let place = (!self.place.trim().is_empty()).then_some(self.place.as_str());
        let mut conscription = house_numbers(if place.is_some() {
            &self.conscription
        } else {
            ""
        })
        .peekable();
        let generic = !self.has_street && conscription.peek().is_none();
        let mut house = house_numbers(if self.has_street || generic {
            &self.house
        } else {
            ""
        })
        .peekable();
        // CZ/SK: retain the combined form (e.g. 100/9) on the street,
        // falling back to streetnumber only if housenumber was unusable.
        if self.has_street && house.peek().is_none() {
            house = house_numbers(&self.street_number).peekable();
        }
        let replacement = if !generic {
            None
        } else if self.block.trim().is_empty() {
            place
        } else {
            Some(self.block.as_str())
        };
        conscription
            .map(move |n| (n, place))
            .chain(house.map(move |n| (n, replacement)))
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Place<'a> {
    place_id: Option<Id>,
    object_type: String,
    object_id: i64,
    osm_key: String,
    osm_value: String,
    rank_address: i32,
    address_type: String,
    importance: f64,
    centroid: Option<[f64; 2]>,
    country_code: String,
    name: Names,
    categories: Vec<String>,
    extra: Option<BTreeMap<String, serde_json::Value>>,
    address: BTreeMap<String, Address>,
    addresslines: Vec<Ref>,
    housenumber: String,
    postcode: String,
    bbox: Option<[f64; 4]>,
    #[serde(borrow)]
    geometry: Option<LazyValue<'a>>,
}
fn layer(rank: i32) -> &'static str {
    match rank {
        4 => "country",
        5..=9 => "state",
        10..=12 => "county",
        13..=16 => "city",
        17..=21 => "district",
        22..=25 => "locality",
        26..=28 => "street",
        29..=30 => "house",
        _ => "other",
    }
}
#[derive(Default)]
struct Context {
    rows: HashMap<String, (String, Names)>,
    country_names: HashMap<String, Names>,
    last_country: String,
    features: Features,
}
fn decode<'a, T: Deserialize<'a>>(data: &'a str) -> Result<T> {
    sonic_rs::from_str(data).map_err(|_| "invalid dump content".to_string())
}
fn names(map: &mut Names, settings: &Settings) {
    map.retain(|k, v| {
        !v.trim().is_empty()
            && k.strip_prefix("name:")
                .is_none_or(|lang| settings.languages.iter().any(|l| l == lang))
    });
}
impl Context {
    fn documents(
        &mut self,
        mut p: Place<'_>,
        settings: &Settings,
        group: &str,
        grouped: bool,
        mut emit: impl FnMut(&mut Document) -> Result<()>,
    ) -> Result<()> {
        if grouped || p.address.is_empty() {
            if let Some(mut doc) = self.document(p, settings, group, false)? {
                emit(&mut doc)?;
            }
            return Ok(());
        }
        let set = AddressSet::take(&mut p.address);
        let mut variants = set.variants().peekable();
        let Some(mut doc) = self.document(p, settings, group, variants.peek().is_some())? else {
            return Ok(());
        };
        // Avoid a second pass for ordinary addresses. An input byte can
        // produce at most one number, even across two separate fields.
        if set.house.len() + set.conscription.len() + set.street_number.len() > MAX_HOUSE_NUMBERS
            && set.variants().nth(MAX_HOUSE_NUMBERS).is_some()
        {
            return Err("too many house numbers for one place".into());
        }
        let Some((_, replacement)) = variants.peek() else {
            return emit(&mut doc);
        };
        // Reuse the document and its geometry. All place variants precede
        // street variants, so swap the localized street at most twice.
        let mut saved = replacement.and_then(|street| {
            doc.address.insert(
                "street".into(),
                Names::from([("name".into(), street.into())]),
            )
        });
        for (number, replacement) in variants {
            if replacement.is_none()
                && let Some(original) = saved.take()
            {
                doc.address.insert("street".into(), original);
            }
            doc.housenumber.clear();
            doc.housenumber.push_str(number);
            emit(&mut doc)?;
        }
        Ok(())
    }

    fn document(
        &mut self,
        mut p: Place<'_>,
        settings: &Settings,
        group: &str,
        has_number: bool,
    ) -> Result<Option<Document>> {
        p.country_code.make_ascii_lowercase();
        if !settings.countries.is_empty()
            && !settings
                .countries
                .iter()
                .any(|cc| cc.eq_ignore_ascii_case(&p.country_code))
        {
            return Ok(None);
        }
        if self.features.sorted_by_country && self.last_country != p.country_code {
            self.rows.clear();
            self.last_country.clone_from(&p.country_code);
        }
        names(&mut p.name, settings);
        if !has_number && p.name.is_empty() && p.housenumber.is_empty() {
            return Ok(None);
        }
        let [lon, lat] = p.centroid.ok_or("missing centroid")?;
        if p.address_type.is_empty() {
            p.address_type = layer(p.rank_address).into()
        } else {
            p.address_type.make_ascii_lowercase()
        }
        if p.osm_key.is_empty() {
            let mut parts = p
                .categories
                .iter()
                .find_map(|s| s.strip_prefix("osm."))
                .unwrap_or("place")
                .split('.');
            p.osm_key = parts.next().unwrap_or("place").into();
            if p.osm_value.is_empty() {
                p.osm_value = parts.next().unwrap_or("yes").into()
            }
        }
        if p.osm_value.is_empty() {
            p.osm_value = "yes".into()
        }
        let mut address: BTreeMap<String, Names> = BTreeMap::new();
        for r in p.addresslines {
            let key = r.place_id.checked()?;
            if let Some((kind, localized)) = self.rows.get(&key) {
                if r.isaddress {
                    address
                        .entry(kind.clone())
                        .or_insert_with(|| localized.clone());
                } else {
                    address.insert(format!("search_{key}"), localized.clone());
                }
            }
        }
        for (k, v) in p.address {
            let (field, lang) = k.split_once(':').unwrap_or((&k, "name"));
            let Some(value) = v.first() else { continue };
            if matches!(
                field,
                "housenumber" | "streetnumber" | "conscriptionnumber" | "block_number" | "place"
            ) {
                continue;
            }
            let entry = address.entry(field.into()).or_default();
            if lang != "name" {
                entry.remove(&format!("name:{lang}"));
            }
            entry.insert(lang.into(), value);
        }
        if let Some(country) = self.country_names.get(&p.country_code) {
            address
                .entry("country".into())
                .or_insert_with(|| country.clone());
        }
        if self.features.has_addresslines.unwrap_or(true)
            && !matches!(p.address_type.as_str(), "other" | "house")
            && !p.name.is_empty()
        {
            self.rows
                .insert(group.into(), (p.address_type.clone(), p.name.clone()));
        }
        let mut extra = Names::new();
        if let Some(tags) = p.extra {
            for (k, v) in tags {
                if settings.extra_tags.iter().any(|t| t == "ALL" || t == &k)
                    && let serde_json::Value::String(v) = v
                {
                    extra.insert(k, v);
                }
            }
        }
        let geometry = if settings.geometries {
            p.geometry.map(|v| decode(v.as_raw_str())).transpose()?
        } else {
            None
        };
        Ok(Some(Document {
            uid: String::new(),
            osm_type: p.object_type,
            osm_id: p.object_id,
            osm_key: p.osm_key,
            osm_value: p.osm_value,
            lon,
            lat,
            layer: p.address_type,
            names: p.name,
            address,
            extra,
            geometry,
            importance: p.importance,
            categories: p.categories,
            postcode: p.postcode,
            country_code: p.country_code,
            housenumber: p.housenumber,
            bbox: p.bbox,
            score: 0.,
        }))
    }
}

/// The caller commits only after the entire stream succeeds. In update mode
/// each Place is a full replacement group. songbird:Delete takes a place ID.
pub fn load(
    mut source: impl BufRead,
    writer: &mut Builder,
    settings: &Settings,
    update: bool,
) -> Result<Report> {
    let mut buf = Vec::with_capacity(4096);
    let mut report = Report::default();
    let mut context = Context::default();
    let mut header = false;
    for line in 1u64.. {
        buf.clear();
        let n = source
            .by_ref()
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut buf)
            .map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if n > MAX_LINE {
            return Err(format!("line {line} exceeds 16 MiB"));
        }
        report.bytes += n as u64;
        if buf.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let mut process = || -> Result<()> {
            let envelope: Envelope<'_> =
                sonic_rs::from_slice(&buf).map_err(|_| "invalid JSON envelope")?;
            let raw = envelope.content.as_raw_str();
            if !header && envelope.kind != "NominatimDumpFile" {
                return Err("missing header".into());
            }
            match envelope.kind {
                "NominatimDumpFile" => {
                    let h: Header = decode(raw)?;
                    if header || h.version != "0.1.0" {
                        return Err("duplicate or unsupported header".into());
                    }
                    context.features = h.features;
                    report.date = h.data_timestamp.unwrap_or_default();
                    header = true;
                }
                "CountryInfo" => {
                    context.country_names.clear();
                    for mut c in decode::<Vec<Country>>(raw)? {
                        c.country_code.make_ascii_lowercase();
                        names(&mut c.name, settings);
                        context.country_names.insert(c.country_code, c.name);
                    }
                }
                "Place" => {
                    // JSON arrays are already expanded, even when their elements
                    // carry nested address tags (Photon JsonReader.asSimpleDoc).
                    let grouped = raw.starts_with('[');
                    let mut group = None;
                    let mut ordinal = 0;
                    let mut add = |mut p: Place<'_>| -> Result<()> {
                        let id = match p.place_id.take() {
                            Some(id) => id.checked()?,
                            None if !update => format!("~{line}"),
                            None => return Err("missing update id".into()),
                        };
                        if let Some(first) = &group {
                            if &id != first {
                                return Err("mixed group ids".into());
                            }
                        } else {
                            if update {
                                writer.remove_group(&id)?;
                            }
                            group = Some(id);
                        }
                        let group = group.as_deref().ok_or("missing group")?;
                        context.documents(p, settings, group, grouped, |doc| {
                            doc.uid = make_uid(group.into(), ordinal)?;
                            writer.add(doc)?;
                            ordinal += 1;
                            report.indexed += 1;
                            Ok(())
                        })
                    };
                    if grouped {
                        for p in decode::<Vec<Place<'_>>>(raw)? {
                            add(p)?
                        }
                    } else {
                        add(decode(raw)?)?
                    }
                }
                "songbird:Delete" if update => {
                    writer.remove_group(&decode::<Id>(raw)?.checked()?)?;
                    report.deleted += 1;
                }
                _ => {}
            }
            Ok(())
        };
        process().map_err(|e| format!("line {line}: {e}"))?;
    }
    if !header {
        return Err("missing header".into());
    }
    Ok(report)
}
