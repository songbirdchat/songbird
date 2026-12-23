//! Place search: the location sheet's search box, answered by a self-hosted Photon
//! (`OpenStreetMap` data, on the same private network as the api) so no geocoding company sees
//! what anyone looks for.
//!
//! | Request | What it does |
//! | --- | --- |
//! | `GET /v1/places/search?q=<1–128 bytes>[&lat=&lon=][&lang=]` | No account → `{"places": [{"name", "detail", "kind", "lat", "lon"}]}`, at most 10 |
//!
//! Unsigned like map tiles: a search names no account and no device. It is budgeted per IP
//! range (kind `g`). The bias point is rounded here to a tenth of a degree (about 10 km), so a
//! client that sends its exact position still gives Photon only the area its tiles already
//! show. Photon receives a request built from scratch (no header of the app's request), its
//! answer is reduced to five fields, and nothing is logged or cached.

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body as Incoming;
use bytes::Bytes;
use http_body_util::{BodyExt as _, Empty, Full, Limited};
use hyper::header::{CACHE_CONTROL, CONTENT_TYPE, HeaderValue};
use hyper::{Request, Response, StatusCode, Uri};
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};

use crate::config::PlaceSettings;
use crate::{App, Body, Refusal};

/// Longest query, bytes.
pub const MAX_QUERY: usize = 128;
/// Most places answered.
pub const MAX_PLACES: usize = 10;
/// Largest Photon answer read.
const MAX_ANSWER: usize = 256 * 1024;
/// Languages Photon indexes names in (others fall back to the local name).
const LANGUAGES: [&str; 4] = ["en", "de", "fr", "it"];

/// The place search proxy.
#[derive(Debug, Clone)]
pub struct Places {
    settings: PlaceSettings,
    base: Uri,
}

/// One place found.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Place {
    /// Its name, or its street address when it has no name.
    pub name: String,
    /// Where it is: street and number, town, country.
    pub detail: String,
    /// What it is (`cafe`, `city`, `street`, …), from `OpenStreetMap`'s tags.
    pub kind: String,
    /// Degrees.
    pub lat: f64,
    /// Degrees.
    pub lon: f64,
}

/// A search, as asked.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    /// The words.
    pub q: String,
    /// A point to prefer places near, already rounded.
    pub near: Option<(f64, f64)>,
    /// A language Photon has names in.
    pub lang: Option<&'static str>,
}

fn decode(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(c) = bytes.next() {
        match c {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = [bytes.next()?, bytes.next()?];
                out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
            }
            c => out.push(c),
        }
    }
    String::from_utf8(out).ok()
}

fn encode(s: &str, out: &mut String) {
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
}

/// A tenth of a degree.
fn coarse(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Parses the query string, refusing what Photon shouldn't be asked.
#[must_use]
pub fn parse(query: &str) -> Option<Query> {
    let (mut q, mut lat, mut lon, mut lang) = (None, None, None, None);
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k {
            "q" if v.len() <= MAX_QUERY * 3 && q.is_none() => q = Some(decode(v)?),
            "q" => return None,
            "lat" => lat = Some(decode(v)?.parse::<f64>().ok()?),
            "lon" => lon = Some(decode(v)?.parse::<f64>().ok()?),
            "lang" => {
                let v = decode(v)?;
                lang = LANGUAGES.iter().copied().find(|l| *l == v);
            }
            _ => {}
        }
    }
    let q = q?;
    if q.len() > MAX_QUERY || q.chars().any(char::is_control) {
        return None;
    }
    let q = q.split_whitespace().collect::<Vec<_>>().join(" ");
    if q.is_empty() {
        return None;
    }
    let near = match (lat, lon) {
        (Some(a), Some(o)) if (-90.0..=90.0).contains(&a) && (-180.0..=180.0).contains(&o) => {
            Some((coarse(a), coarse(o)))
        }
        (None, None) => None,
        _ => return None,
    };
    Some(Query { q, near, lang })
}

#[derive(Deserialize)]
struct Answer {
    features: Vec<Feature>,
}

#[derive(Deserialize)]
struct Feature {
    geometry: Geometry,
    #[serde(default)]
    properties: Properties,
}

#[derive(Deserialize)]
struct Geometry {
    coordinates: Vec<f64>,
}

#[derive(Deserialize, Default)]
struct Properties {
    name: Option<String>,
    street: Option<String>,
    housenumber: Option<String>,
    city: Option<String>,
    district: Option<String>,
    state: Option<String>,
    country: Option<String>,
    osm_value: Option<String>,
}

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Photon's `GeoJSON` reduced to [`Place`]s.
#[must_use]
pub fn places(body: &[u8]) -> Vec<Place> {
    checked_places(body).unwrap_or_default()
}

// Distinguish an unavailable geocoder from a successful search with no hits.
fn checked_places(body: &[u8]) -> Result<Vec<Place>, ()> {
    let a: Answer = serde_json::from_slice(body).map_err(|_| ())?;
    let mut found = Vec::with_capacity(a.features.len().min(MAX_PLACES));
    for f in a.features {
        let [lon, lat, ..] = f.geometry.coordinates.as_slice() else {
            continue;
        };
        if !(-90.0..=90.0).contains(lat) || !(-180.0..=180.0).contains(lon) {
            continue;
        }
        let p = f.properties;
        let clean = |s: Option<String>| s.filter(|value| !value.trim().is_empty());
        let street = clean(p.street).map(|mut street| {
            if let Some(number) = clean(p.housenumber) {
                street.push(' ');
                street.push_str(&number);
            }
            street
        });
        let Some(name) = clean(p.name).or_else(|| street.clone()) else {
            continue;
        };
        let town = clean(p.city)
            .or_else(|| clean(p.district))
            .or_else(|| clean(p.state));
        let mut detail = String::new();
        for part in [street, town, clean(p.country)].into_iter().flatten() {
            if part != name && part != detail {
                if !detail.is_empty() {
                    detail.push_str(", ");
                }
                detail.push_str(&part);
            }
        }
        let place = Place {
            name: clip(&name, 256),
            detail: clip(&detail, 512),
            kind: clip(&p.osm_value.unwrap_or_default(), 64),
            lat: *lat,
            lon: *lon,
        };
        // At most ten visible rows. Keep the upstream order and distinct branches.
        if !found.contains(&place) {
            found.push(place);
            if found.len() == MAX_PLACES {
                break;
            }
        }
    }
    Ok(found)
}

impl Places {
    /// From `[api.media.places]`.
    ///
    /// # Errors
    /// A base URL that isn't plain `http://host:port` (Photon is on the private network).
    pub fn new(settings: PlaceSettings) -> Result<Self, String> {
        let base: Uri = settings
            .base_url
            .parse()
            .map_err(|_| "[api.media.places] base_url is not a URL".to_owned())?;
        if base.scheme_str() != Some("http") || base.host().is_none() {
            return Err("[api.media.places] base_url must be http://host:port".into());
        }
        Ok(Self { settings, base })
    }

    /// The settings.
    #[must_use]
    pub fn settings(&self) -> &PlaceSettings {
        &self.settings
    }

    /// Photon's path and query for `q`.
    #[must_use]
    pub fn photon_path(q: &Query) -> String {
        let mut p = String::from("/api?limit=");
        let _ = write!(p, "{MAX_PLACES}&q=");
        encode(&q.q, &mut p);
        if let Some((lat, lon)) = q.near {
            let _ = write!(p, "&lat={lat:.1}&lon={lon:.1}");
        }
        if let Some(l) = q.lang {
            p.push_str("&lang=");
            p.push_str(l);
        }
        p
    }

    /// Asks Photon.
    async fn search(&self, q: &Query) -> Result<Vec<Place>, ()> {
        let host = self.base.host().ok_or(())?.to_owned();
        let port = self.base.port_u16().unwrap_or(80);
        let authority = self.base.authority().ok_or(())?.as_str().to_owned();
        let path = Self::photon_path(q);
        let fut = async {
            let tcp = tokio::net::TcpStream::connect((host.as_str(), port))
                .await
                .map_err(|_| ())?;
            let _ = tcp.set_nodelay(true);
            let req = Request::get(path)
                .header(hyper::header::HOST, authority)
                .header(hyper::header::USER_AGENT, "songbird")
                .header(hyper::header::ACCEPT, "application/json")
                .body(Empty::<Bytes>::new())
                .map_err(|_| ())?;
            let (mut send, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tcp))
                .await
                .map_err(|_| ())?;
            tokio::spawn(conn);
            let resp = send.send_request(req).await.map_err(|_| ())?;
            if resp.status() != StatusCode::OK {
                return Err(());
            }
            let body = Limited::new(resp.into_body(), MAX_ANSWER)
                .collect()
                .await
                .map_err(|_| ())?
                .to_bytes();
            checked_places(&body)
        };
        tokio::time::timeout(Duration::from_secs(self.settings.timeout_secs), fut)
            .await
            .map_err(|_| ())?
    }
}

#[derive(Serialize)]
struct Found<'a> {
    places: &'a [Place],
}

pub(crate) async fn route(
    app: &Arc<App>,
    req: Request<Incoming>,
) -> Result<Response<Body>, Refusal> {
    let status = |s| Refusal::Status(s);
    let media = app
        .media
        .as_ref()
        .ok_or(status(StatusCode::SERVICE_UNAVAILABLE))?;
    let places = media
        .places()
        .ok_or(status(StatusCode::SERVICE_UNAVAILABLE))?;
    let q = parse(req.uri().query().unwrap_or_default()).ok_or(status(StatusCode::BAD_REQUEST))?;
    if let Some(r) = crate::media::throttle(app, media, "g", crate::routes::peer(&req)?).await {
        return Ok(r);
    }
    let found = places
        .search(&q)
        .await
        .map_err(|()| status(StatusCode::SERVICE_UNAVAILABLE))?;
    let body = serde_json::to_vec(&Found { places: &found })
        .map_err(|_| status(StatusCode::INTERNAL_SERVER_ERROR))?;
    let mut r = Response::new(
        Full::new(Bytes::from(body))
            .map_err(|never| match never {})
            .boxed_unsync(),
    );
    let h = r.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    h.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_are_bounded_and_the_bias_is_coarse() {
        let q = parse("q=Caf%C3%A9+Central&lat=44.42681&lon=26.10253&lang=de");
        assert_eq!(
            q,
            Some(Query {
                q: "Café Central".into(),
                near: Some((44.4, 26.1)),
                lang: Some("de"),
            })
        );
        assert_eq!(
            parse("q=x&lang=xx").map(|q| q.lang),
            Some(None),
            "an unknown language is dropped, not refused"
        );
        for bad in [
            "",
            "q=",
            "q=+++",
            "lat=1&lon=2",
            "q=a&lat=91&lon=0",
            "q=a&lat=1",
            "q=%ZZ",
            "q=one&q=two",
            "q=a%0Ab",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(parse(&format!("q={}", "a".repeat(MAX_QUERY + 1))), None);
        let path =
            Places::photon_path(&parse("q=a%26b c&lat=1.04&lon=2").unwrap_or_else(|| Query {
                q: String::new(),
                near: None,
                lang: None,
            }));
        assert_eq!(path, "/api?limit=10&q=a%26b%20c&lat=1.0&lon=2.0");
    }

    #[test]
    fn search_limit_is_applied_to_the_decoded_query_before_whitespace_collapse() {
        assert!(parse(&format!("q={}", "%C8%98".repeat(64))).is_some());
        assert!(parse(&format!("q={}", "%C8%98".repeat(65))).is_none());
        assert!(parse(&format!("q=x{}", "+".repeat(MAX_QUERY))).is_none());
    }

    #[test]
    fn an_upstream_failure_is_distinct_from_no_matches() {
        for malformed in [b"not json".as_slice(), br"{}", br#"{"features":null}"#] {
            assert!(checked_places(malformed).is_err());
        }
        assert!(checked_places(br#"{"features":[]}"#).is_ok_and(|places| places.is_empty()));
    }

    #[test]
    fn blank_labels_fall_back_to_the_address_and_duplicate_hits_keep_their_rank() {
        let body = br#"{"features":[
            {"geometry":{"coordinates":[1,2]},"properties":{"name":"   ","street":"Lane","housenumber":"9"}},
            {"geometry":{"coordinates":[1,2]},"properties":{"name":"Lane 9"}},
            {"geometry":{"coordinates":[2,1]},"properties":{"name":"Lane 9"}},
            {"geometry":{"coordinates":[1,1]},"properties":{"name":" "}}
        ]}"#;
        let found = places(body);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "Lane 9");
        assert!((found[0].lon - 1.0).abs() < 1e-9);
        assert!((found[1].lon - 2.0).abs() < 1e-9);
    }

    #[test]
    fn photons_answer_is_reduced() {
        let body = br#"{"type":"FeatureCollection","features":[
          {"type":"Feature","geometry":{"type":"Point","coordinates":[26.1025,44.4268]},
           "properties":{"name":"Cafe Central","street":"Strada Lipscani","housenumber":"5",
             "city":"Bucharest","country":"Romania","osm_key":"amenity","osm_value":"cafe",
             "postcode":"030031","osm_id":123}},
          {"type":"Feature","geometry":{"type":"Point","coordinates":[2.35,48.85]},
           "properties":{"street":"Rue de Rivoli","housenumber":"1","city":"Paris",
             "country":"France","osm_value":"house"}},
          {"type":"Feature","geometry":{"type":"Point","coordinates":[0,95]},
           "properties":{"name":"Off the map"}},
          {"type":"Feature","geometry":{"type":"Point","coordinates":[1,1]},"properties":{}}
        ]}"#;
        let p = places(body);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].name, "Cafe Central");
        assert_eq!(p[0].detail, "Strada Lipscani 5, Bucharest, Romania");
        assert_eq!(p[0].kind, "cafe");
        assert!((p[0].lat - 44.4268).abs() < 1e-9);
        assert_eq!(p[1].name, "Rue de Rivoli 1");
        assert_eq!(p[1].detail, "Paris, France");
        assert_eq!(places(b"not json"), Vec::new());
    }

    #[test]
    fn photon_must_be_on_the_private_network_over_plain_http() {
        let with = |u: &str| {
            Places::new(PlaceSettings {
                base_url: u.into(),
                ..PlaceSettings::default()
            })
            .is_ok()
        };
        assert!(with("http://photon:2322"));
        assert!(!with("https://photon.example"));
        assert!(!with("not a url"));
    }
}
