//! Photon 1.3.0 request semantics. Decode a raw URI query once and keep
//! preferences, address fields, bias coordinates and hard filters separate.
use serde_json::{Value, json};
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Forward,
    Structured,
    Reverse,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub languages: Vec<String>,
    pub default_language: String,
    pub max_results: usize,
    pub max_reverse_results: usize,
    pub support_geometries: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            languages: vec!["de".into(), "en".into(), "fr".into(), "it".into()],
            default_language: "default".into(),
            max_results: 50,
            max_reverse_results: 50,
            support_geometries: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Query {
    pub mode: Mode,
    pub q: String,
    pub lang: String,
    pub default_language: String,
    pub limit: usize,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    /// Reverse search radius in kilometres.
    pub radius: f64,
    pub distance_sort: bool,
    pub query_string_filter: Option<String>,
    /// [west, south, east, north]
    pub bbox: Option<[f64; 4]>,
    pub zoom: u8,
    pub location_bias_scale: f64,
    pub suggest_addresses: bool,
    pub countrycodes: Vec<String>,
    pub layers: Vec<String>,
    pub osm_tags: Vec<String>,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub debug: bool,
    pub dedupe: bool,
    pub geometry: bool,
    pub street: String,
    pub housenumber: String,
    pub city: String,
    pub district: String,
    pub postcode: String,
    pub state: String,
    pub county: String,
}

impl Default for Query {
    fn default() -> Self {
        Self::new(Mode::Forward, "default")
    }
}

impl Query {
    fn new(mode: Mode, default_language: &str) -> Self {
        Self {
            mode,
            q: String::new(),
            lang: default_language.into(),
            default_language: default_language.into(),
            limit: if mode == Mode::Reverse { 1 } else { 15 },
            lat: None,
            lon: None,
            radius: 1.0,
            distance_sort: true,
            query_string_filter: None,
            bbox: None,
            zoom: 12,
            location_bias_scale: 0.4,
            suggest_addresses: false,
            countrycodes: Vec::new(),
            layers: Vec::new(),
            osm_tags: Vec::new(),
            include: Vec::new(),
            exclude: Vec::new(),
            debug: false,
            dedupe: true,
            geometry: false,
            street: String::new(),
            housenumber: String::new(),
            city: String::new(),
            district: String::new(),
            postcode: String::new(),
            state: String::new(),
            county: String::new(),
        }
    }

    /// Punctuation-only search has no terms and cannot turn into a
    /// category-only query, even when accompanied by filters. Follow the
    /// index's compatibility decomposition, e.g. ㍍ produces a text token.
    pub(crate) fn has_no_tokens(&self) -> bool {
        use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
        if self.mode != Mode::Forward || self.q.is_empty() {
            return false;
        }
        !self.q.chars().any(|c| {
            if c.is_ascii() {
                c.is_ascii_alphanumeric()
            } else {
                c.nfkd()
                    .any(|ch| ch.is_alphanumeric() && !is_combining_mark(ch))
            }
        })
    }

    pub fn bias_radius_km(&self) -> Option<f64> {
        (self.mode != Mode::Reverse && self.lat.is_some() && self.lon.is_some() && self.zoom > 4)
            .then(|| 2.2_f64.powi(18 - i32::from(self.zoom)) * 0.1)
    }

    /// No allocations per candidate. Repeated includes are ANDed, each
    /// comma-separated group is ORed. Exclusions negate entire AND groups.
    pub fn matches_filters(
        &self,
        countrycode: &str,
        layer: &str,
        osm_key: &str,
        osm_value: &str,
        categories: &[String],
    ) -> bool {
        let has = |term: &str| categories.iter().any(|c| c == term);
        (self.countrycodes.is_empty()
            || self
                .countrycodes
                .iter()
                .any(|s| s.eq_ignore_ascii_case(countrycode)))
            && (self.layers.is_empty() || self.layers.iter().any(|s| s == layer))
            && self.include.iter().all(|group| group.split(',').any(has))
            && !self.exclude.iter().any(|group| group.split(',').all(has))
            && self.matches_tags(osm_key, osm_value)
    }

    fn matches_tags(&self, key: &str, value: &str) -> bool {
        let mut has_positive = false;
        let mut included = false;
        for raw in &self.osm_tags {
            let Some(rule) = Tag::parse(raw) else {
                return false;
            };
            let matches = rule.key.is_none_or(|k| k == key)
                && rule.value.is_none_or(|v| (v == value) != rule.negate_value);
            if rule.exclude {
                if matches {
                    return false;
                }
            } else {
                has_positive = true;
                included |= matches;
            }
        }
        !has_positive || included
    }
}

pub(crate) struct Tag<'a> {
    pub(crate) key: Option<&'a str>,
    pub(crate) value: Option<&'a str>,
    pub(crate) exclude: bool,
    pub(crate) negate_value: bool,
}

impl<'a> Tag<'a> {
    pub(crate) fn parse(raw: &'a str) -> Option<Self> {
        let exclude_key = raw.starts_with('!');
        let plain = raw.strip_prefix('!').unwrap_or(raw);
        if !plain.contains(':') {
            return (!plain.is_empty()).then_some(Self {
                key: Some(plain),
                value: None,
                exclude: exclude_key,
                negate_value: false,
            });
        }
        // String.split in Java discards trailing empty fields.
        let (key, value) = plain.trim_end_matches(':').split_once(':')?;
        let key = key.trim_matches(|c| c <= ' ');
        let exclude_value = value.starts_with('!');
        let value = value
            .strip_prefix('!')
            .unwrap_or(value)
            .trim_matches(|c| c <= ' ');
        if value.is_empty() || value.contains(':') {
            return None;
        }
        // "place:!city" is a positive term restricted to place, whereas
        // "!place:city" excludes the pair and ":!city" excludes the value.
        let negate_value = !key.is_empty() && !exclude_key && exclude_value;
        Some(Self {
            key: (!key.is_empty()).then_some(key),
            value: Some(value),
            exclude: exclude_key || (exclude_value && !negate_value),
            negate_value,
        })
    }
}

const LAYERS: &[&str] = &[
    "house", "street", "locality", "district", "city", "county", "state", "country", "other",
];
const ADDRESS: &[&str] = &[
    "countrycode",
    "state",
    "county",
    "city",
    "postcode",
    "district",
    "housenumber",
    "street",
];

// Deterministic field order from a 1.3.0 reference run. Java's Set.of
// iteration order can switch "geometry" and "exclude" between JVMs.
impl Mode {
    fn allowed(self) -> &'static [&'static str] {
        match self {
            Self::Forward => &[
                "include",
                "location_bias_scale",
                "debug",
                "dedupe",
                "bbox",
                "countrycode",
                "lon",
                "zoom",
                "layer",
                "q",
                "limit",
                "osm_tag",
                "suggest_addresses",
                "geometry",
                "exclude",
                "lang",
                "lat",
            ],
            Self::Structured => &[
                "include",
                "location_bias_scale",
                "debug",
                "dedupe",
                "city",
                "bbox",
                "countrycode",
                "county",
                "postcode",
                "lon",
                "zoom",
                "layer",
                "housenumber",
                "street",
                "district",
                "limit",
                "osm_tag",
                "suggest_addresses",
                "geometry",
                "exclude",
                "state",
                "lang",
                "lat",
            ],
            Self::Reverse => &[
                "include",
                "debug",
                "dedupe",
                "query_string_filter",
                "lon",
                "layer",
                "limit",
                "osm_tag",
                "distance_sort",
                "geometry",
                "exclude",
                "lang",
                "radius",
                "lat",
            ],
        }
    }
}

fn category_valid(group: &str) -> bool {
    group.split(',').all(|cat| {
        cat.contains('.')
            && cat.split('.').all(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
    })
}

fn boolean(value: &str) -> bool {
    value == "1" || value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("yes")
}

fn bbox(value: &str) -> Option<[f64; 4]> {
    let mut fields = value.trim_end_matches(',').split(',');
    let mut next = |lim: f64| number(fields.next()?).filter(|n| n.abs() <= lim);
    let (a, b, c, d) = (next(180.)?, next(90.)?, next(180.)?, next(90.)?);
    fields
        .next()
        .is_none()
        .then_some([a.min(c), b.min(d), a.max(c), b.max(d)])
}

// Java String.isBlank uses Character.isWhitespace, which excludes
// nonbreaking spaces and includes the ASCII information separators.
pub(crate) fn blank(c: char) -> bool {
    match c {
        '\u{85}' | '\u{a0}' | '\u{2007}' | '\u{202f}' => false,
        '\u{1c}'..='\u{1f}' => true,
        _ => c.is_whitespace(),
    }
}

// Integer.parseInt reads individual UTF-16 code units with Character.digit.
// The non-ASCII path accepts BMP decimal digits only, not superscripts,
// fractions or digits represented by a surrogate pair.
fn integer(raw: &str) -> Option<i32> {
    if raw.is_ascii() {
        return raw.parse().ok();
    }
    const ZEROES: &[u32] = &[
        0x30, 0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66,
        0xde6, 0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90,
        0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0,
        0xff10,
    ];
    let digits = raw.strip_prefix(['+', '-']).unwrap_or(raw);
    let negative = raw.starts_with('-');
    digits.chars().try_fold(0i32, |acc, c| {
        let n = u32::from(c);
        let i = ZEROES.partition_point(|&z| z <= n).checked_sub(1)?;
        let d = (n - ZEROES[i]) as i32;
        (d < 10).then_some(())?;
        acc.checked_mul(10)?
            .checked_add(if negative { -d } else { d })
    })
}

// Java also accepts hexadecimal floating-point literals. Keep the leading
// 57..60 significant bits and one sticky bit so even long inputs can be
// rounded once, without an intermediate decimal string or a bigint.
#[cold]
fn hex_magnitude(raw: &str) -> Option<f64> {
    let (digits, power) = raw.split_once(['p', 'P'])?;
    let exponent = power.strip_prefix(['+', '-']).unwrap_or(power);
    if exponent.is_empty() || !exponent.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Query lengths are bounded. An overflowing decimal exponent dominates
    // every possible radix-point adjustment, including for subnormals.
    let mut scale = i64::from(power.parse::<i32>().unwrap_or_else(|_| {
        if power.starts_with('-') {
            i32::MIN
        } else {
            i32::MAX
        }
    }));
    let mut significand = 0u64;
    let mut fraction = false;
    let mut sticky = false;
    if digits.is_empty() || digits == "." {
        return None;
    }
    for byte in digits.bytes() {
        if byte == b'.' && !fraction {
            fraction = true;
            continue;
        }
        let digit = char::from(byte).to_digit(16)?;
        if fraction {
            scale -= 4;
        }
        if significand < 1 << 56 {
            significand = (significand << 4) | u64::from(digit);
        } else {
            sticky |= digit != 0;
            scale += 4;
        }
    }

    let leading = significand.leading_zeros();
    let exponent = scale + 63 - i64::from(leading);
    if significand == 0 || exponent < -1075 {
        return Some(0.0);
    }
    if exponent > 1023 {
        return Some(f64::INFINITY);
    }
    // Align the leading one at bit 60. Subnormals lose one extra bit per
    // exponent below -1022. Round to nearest, breaking ties towards even.
    let aligned = significand << (leading - 3);
    let shift = 8 + (-1022 - exponent).max(0);
    let kept = aligned >> shift;
    let halfway = 1u64 << (shift - 1);
    let tail = aligned & (2 * halfway - 1);
    let up = tail > halfway || (tail == halfway && (sticky || kept & 1 == 1));
    // The leading one contributes one unit to the biased exponent. Addition
    // also carries across the normal/subnormal boundary and into infinity.
    let base = ((exponent + 1022).max(0) as u64) << 52;
    Some(f64::from_bits(base + kept + u64::from(up)))
}

// Photon uses Double.parseDouble and explicitly rejects NaN. Java permits
// float suffixes and trims characters up to U+0020. Rust's parser also
// accepts "inf" and lower-case infinity, which are invalid here.
fn number(raw: &str) -> Option<f64> {
    let value = raw.trim_matches(|c| c <= ' ');
    let unsigned = value.strip_prefix(['+', '-']).unwrap_or(value);
    if unsigned.starts_with("0x") || unsigned.starts_with("0X") {
        let digits = &unsigned[2..];
        let magnitude = hex_magnitude(digits.strip_suffix(['f', 'F', 'd', 'D']).unwrap_or(digits))?;
        return Some(if value.starts_with('-') {
            -magnitude
        } else {
            magnitude
        });
    }
    if unsigned == "Infinity" {
        return value.parse().ok();
    }
    if !matches!(unsigned.as_bytes().first(), Some(b'0'..=b'9' | b'.')) {
        return None;
    }
    let value = value.strip_suffix(['f', 'F', 'd', 'D']).unwrap_or(value);
    value.parse().ok()
}

// Photon iterates its configured languages in Java HashSet order.
// Reproduce this ordering only for diagnostics and wildcard ties.
fn language_bucket(lang: &str, count: usize) -> usize {
    let buckets = (count * 4).div_ceil(3).next_power_of_two().max(16);
    let hash = lang.encode_utf16().fold(0u32, |acc, c| {
        acc.wrapping_mul(31).wrapping_add(u32::from(c))
    });
    (hash ^ (hash >> 16)) as usize % buckets
}

fn supported_languages(languages: &[String]) -> String {
    let mut ordered: Vec<_> = languages.iter().map(String::as_str).collect();
    ordered.sort_by_key(|s| language_bucket(s, languages.len()));
    ordered.join(", ")
}

// Truncate from the right and remove a dangling extension singleton
// (en-x-uk -> en). A literal "*" is ignored unless reached by truncation.
fn prefixes(range: &str) -> impl Iterator<Item = &str> {
    std::iter::successors((range != "*").then_some(range), |r| {
        let (prefix, _) = r.rsplit_once('-')?;
        match prefix.rsplit_once('-') {
            Some((head, tail)) if tail.len() == 1 && tail != "*" => Some(head),
            _ => Some(prefix),
        }
    })
}

fn matches_language(range: &str, tag: &str) -> bool {
    if !range.contains('*') {
        return range.eq_ignore_ascii_case(tag);
    }
    let mut parts = tag.split('-');
    range.split('-').all(|part| {
        parts.next().is_some_and(|p| {
            if part == "*" {
                p.bytes().all(|b| b.is_ascii_alphanumeric())
            } else {
                part.eq_ignore_ascii_case(p)
            }
        })
    }) && parts.next().is_none()
}

// Java Locale.LanguageRange keeps the first occurrence of a range.
// Locale.lookupTag ignores "*" and excludes matches with zero weight,
// including regional tags truncated to their base language.
fn negotiate<'a>(header: &str, languages: &'a [String]) -> Option<&'a str> {
    if header.len() > 4096 || header.is_empty() || languages.is_empty() {
        return None;
    }
    if let Some(exact) = languages
        .iter()
        .find(|lang| lang.eq_ignore_ascii_case(header))
    {
        return Some(exact);
    }
    let compact;
    let header = if header.contains(' ') {
        compact = header.replace(' ', "");
        &compact
    } else {
        header
    };
    let header = match header.split_once(':') {
        Some((prefix, value)) if prefix.eq_ignore_ascii_case("accept-language") => value,
        _ => header,
    };
    let mut ranges: Vec<(&str, f64)> = Vec::new();
    for field in header.trim_end_matches(',').split(',') {
        let (tag, q) = if let Some((tag, params)) = field.split_once(';') {
            let (name, value) = params.split_once('=')?;
            if !name.eq_ignore_ascii_case("q") {
                return None;
            }
            (tag, number(value)?)
        } else {
            (field, 1.0)
        };
        if !(0.0..=1.0).contains(&q)
            || tag.len() > 128
            || ranges.len() == 64
            || !tag.split('-').enumerate().all(|(i, part)| {
                part == "*"
                    || ((1..=8).contains(&part.len())
                        && part
                            .bytes()
                            .all(|b| b.is_ascii_alphabetic() || (i > 0 && b.is_ascii_digit())))
            })
        {
            return None;
        }
        if !ranges.iter().any(|(s, _)| s.eq_ignore_ascii_case(tag)) {
            ranges.push((tag, q));
        }
    }
    let mut best = None;
    let mut weight = 0.0;
    for &(tag, q) in &ranges {
        if q <= weight {
            continue;
        }
        for candidate in prefixes(tag) {
            let mut matching = languages.iter().filter(|lang| {
                matches_language(candidate, lang)
                    && !ranges
                        .iter()
                        .any(|&(r, w)| w == 0. && prefixes(r).any(|p| matches_language(p, lang)))
            });
            let selected = if candidate.contains('*') {
                matching.min_by_key(|lang| language_bucket(lang, languages.len()))
            } else {
                matching.next()
            };
            if let Some(lang) = selected {
                best = Some(lang.as_str());
                weight = q;
                break;
            }
        }
    }
    best
}

fn invalid(field: &str, message: &str, value: Value) -> Value {
    json!({(field):[{"message": message, "args":{}, "value":value}]})
}

fn conversion(field: &str, value: &str) -> Value {
    invalid(field, "TYPE_CONVERSION_FAILED", json!(value))
}

// URLDecoder rejects malformed percent escapes; form_urlencoded leaves
// them intact. Javalin omits the undecodable component. A valid %25 still
// represents a literal percent sign, so inspect the original bytes only.
fn malformed_escape(component: &str) -> bool {
    component.split('%').skip(1).any(
        |s| !matches!(s.as_bytes(), [a, b, ..] if a.is_ascii_hexdigit() && b.is_ascii_hexdigit()),
    )
}

#[derive(Default)]
struct Params<'a>(Vec<(&'static str, Cow<'a, str>)>);

impl<'a> Params<'a> {
    fn decode(raw: &'a str, query: &mut Query) -> Result<Self, Value> {
        let mut params = Self::default();
        let allowed = query.mode.allowed();
        // form_urlencoded drops empty fields. Javalin preserves them, so an
        // extra delimiter has the same meaning as an empty parameter name.
        for pair in raw.split('&').filter(|_| !raw.is_empty()) {
            let (name, value) = form_urlencoded::parse(pair.as_bytes())
                .next()
                .unwrap_or_default();
            let Some(&field) = allowed.iter().find(|&&k| k == name) else {
                if name.contains('%')
                    && malformed_escape(pair.split_once('=').map_or(pair, |(k, _)| k))
                {
                    continue;
                }
                return Err(
                    json!({"message": format!("Unknown query parameter '{name}'.  Allowed parameters are: [{}]",allowed.join(", "))}),
                );
            };
            if value.contains('%') && malformed_escape(pair) {
                continue;
            }
            match field {
                "countrycode" if query.mode == Mode::Forward || query.countrycodes.is_empty() => {
                    query.countrycodes.push(value.to_ascii_uppercase())
                }
                "countrycode" => (),
                "layer" => query.layers.push(value.into_owned()),
                "osm_tag" => query.osm_tags.push(value.into_owned()),
                "include" => query.include.push(value.into_owned()),
                "exclude" => query.exclude.push(value.into_owned()),
                _ if params.get(field).is_none() => params.0.push((field, value)),
                _ => (),
            }
        }
        Ok(params)
    }

    fn get(&self, field: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| *k == field)
            .map(|(_, v)| v.as_ref())
    }

    fn take(&mut self, field: &str) -> Option<String> {
        let i = self.0.iter().position(|(k, _)| *k == field)?;
        Some(self.0.swap_remove(i).1.into_owned())
    }

    fn integer(&self, field: &str) -> Result<Option<i32>, Value> {
        self.get(field)
            .map(|raw| integer(raw).ok_or_else(|| conversion(field, raw)))
            .transpose()
    }

    fn number(&self, field: &str) -> Result<Option<f64>, Value> {
        self.get(field)
            .map(|raw| number(raw).ok_or_else(|| conversion(field, raw)))
            .transpose()
    }

    fn position(&self, query: &mut Query) -> Result<(), Value> {
        for (key, other, limit, target) in [
            ("lat", "lon", 90., &mut query.lat),
            ("lon", "lat", 180., &mut query.lon),
        ] {
            let Some(n) = self.number(key)? else {
                if query.mode == Mode::Reverse {
                    return Err(json!({"message":format!("Missing parameter '{key}'.")}));
                }
                continue;
            };
            let missing = query.mode != Mode::Reverse && self.get(other).is_none();
            if n.abs() > limit || missing {
                let value = if n.is_finite() {
                    json!(n)
                } else if n.is_sign_negative() {
                    json!("-Infinity")
                } else {
                    json!("Infinity")
                };
                let mut errors = Vec::new();
                if n.abs() > limit {
                    errors.push(json!({"message":format!("Invalid value for '{key}' parameter."),"args":{},"value":value}));
                }
                if missing {
                    errors.push(json!({"message":format!("Missing parameter '{other}'."),"args":{},"value":value}));
                }
                return Err(json!({(key):errors}));
            }
            *target = Some(n);
        }
        Ok(())
    }

    fn common(
        &mut self,
        query: &mut Query,
        accept_language: Option<&str>,
        config: &Config,
    ) -> Result<(), Value> {
        if let Some(lang) = self.take("lang") {
            if lang != "default" && !config.languages.contains(&lang) {
                return Err(invalid(
                    "lang",
                    &format!(
                        "Language is not supported. Supported are: default, {}",
                        supported_languages(&config.languages)
                    ),
                    json!(lang),
                ));
            }
            query.lang = lang;
        } else if let Some(lang) = accept_language.and_then(|h| negotiate(h, &config.languages)) {
            lang.clone_into(&mut query.lang);
        }
        if let Some(limit) = self.integer("limit")? {
            let cap = if query.mode == Mode::Reverse {
                config.max_reverse_results
            } else {
                config.max_results
            };
            query.limit = (limit.max(1) as usize).min(cap.max(1));
        }
        query.debug = self.get("debug").is_some_and(boolean);
        query.dedupe = self.get("dedupe").is_none_or(boolean);
        if query
            .layers
            .iter()
            .any(|layer| !LAYERS.contains(&layer.as_str()))
        {
            return Err(invalid(
                "layer",
                &format!(
                    "Unknown layer type. Available layers: [{}]",
                    LAYERS.join(", ")
                ),
                json!(query.layers),
            ));
        }
        if let Some(tag) = query.osm_tags.iter().find(|raw| Tag::parse(raw).is_none()) {
            return Err(conversion("osm_tag", tag));
        }
        for (field, groups) in [("include", &query.include), ("exclude", &query.exclude)] {
            if groups.iter().any(|group| !category_valid(group)) {
                return Err(invalid(
                    field,
                    &format!("Invalid category pattern in '{field}'."),
                    json!(groups),
                ));
            }
        }
        query.geometry = self.get("geometry").is_some_and(boolean);
        if query.geometry && !config.support_geometries {
            return Err(invalid(
                "geometry",
                "Geometry output requested but not available in database.",
                json!(true),
            ));
        }

        Ok(())
    }

    fn reverse(&mut self, query: &mut Query) -> Result<(), Value> {
        if let Some(radius) = self.number("radius")? {
            // Validate here instead of passing an invalid distance to the index.
            if !radius.is_finite() || radius <= 0. {
                return Err(json!({"message":"Invalid value for 'radius' parameter."}));
            }
            query.radius = radius;
        }
        query.distance_sort = self.get("distance_sort").is_none_or(boolean);
        query.query_string_filter = self.take("query_string_filter");
        Ok(())
    }

    fn search(&mut self, query: &mut Query) -> Result<(), Value> {
        if let Some(zoom) = self.integer("zoom")? {
            query.zoom = zoom.clamp(0, 18) as u8;
        }
        if let Some(scale) = self.number("location_bias_scale")? {
            query.location_bias_scale = scale.clamp(0., 1.);
        }
        self.position(query)?;
        if let Some(raw) = self.get("bbox") {
            query.bbox = Some(bbox(raw).ok_or_else(|| conversion("bbox", raw))?);
        }
        query.suggest_addresses = self.get("suggest_addresses").is_some_and(boolean);
        if query.mode == Mode::Forward {
            let text = self.take("q").unwrap_or_default();
            if !text.chars().all(blank) {
                query.q = text;
            } else if query.include.is_empty() {
                return Err(
                    json!({"message":"q parameter is required when no include categories are specified"}),
                );
            }
        } else {
            query.state = self.take("state").unwrap_or_default();
            query.county = self.take("county").unwrap_or_default();
            query.city = self.take("city").unwrap_or_default();
            query.postcode = self.take("postcode").unwrap_or_default();
            query.district = self.take("district").unwrap_or_default();
            query.street = self.take("street").unwrap_or_default();
            query.housenumber = self.take("housenumber").unwrap_or_default();
        }
        Ok(())
    }
}

/// Parse for callers needing a single diagnostic. HTTP responses should
/// preserve the structured field errors returned by [parse_http].
pub fn parse(
    mode: Mode,
    raw: &str,
    accept_language: Option<&str>,
    config: &Config,
) -> Result<Query, String> {
    parse_http(mode, raw, accept_language, config).map_err(|error| {
        error["message"]
            .as_str()
            .or_else(|| error.as_object()?.values().next()?[0]["message"].as_str())
            .unwrap_or("Invalid query")
            .to_owned()
    })
}

/// Parse a raw URI query without the leading question mark. The error is
/// a 400 response body and can include user-supplied values. Do not log it.
pub fn parse_http(
    mode: Mode,
    raw: &str,
    accept_language: Option<&str>,
    config: &Config,
) -> Result<Query, Value> {
    if raw.len() > 16 * 1024 || raw.bytes().filter(|&b| b == b'&').count() >= 256 {
        return Err(json!({"message":"Query too large."}));
    }
    // Match request factory validation order. Reverse coordinates and
    // structured address presence are checked before shared parameters.
    let mut query = Query::new(mode, &config.default_language);
    let mut params = Params::decode(raw, &mut query)?;
    if mode == Mode::Structured
        && query.countrycodes.is_empty()
        && !ADDRESS.iter().any(|name| params.get(name).is_some())
    {
        return Err(
            json!({"message":format!("at least one of the parameters [{}] is required.",ADDRESS.join(", "))}),
        );
    }
    if mode == Mode::Reverse {
        params.position(&mut query)?;
    }
    params.common(&mut query, accept_language, config)?;
    match mode {
        Mode::Reverse => params.reverse(&mut query)?,
        Mode::Forward | Mode::Structured => params.search(&mut query)?,
    }
    Ok(query)
}

#[cfg(test)]
mod tests {
    // Regression cases from Photon 1.3.0 ApiIntegrationTest, the query factories
    // and TagFilter. URLs contain synthetic public place names only.
    use super::*;
    use Mode::*;

    fn request(mode: Mode, raw: &str) -> Result<Query, String> {
        parse(mode, raw, None, &Config::default())
    }

    #[test]
    fn java_hex_coordinates() {
        let q = request(Reverse, "lat=0x1.0p2&lon=-0X.8P%2B1F").unwrap();
        assert_eq!(q.lat, Some(4.0));
        assert_eq!(q.lon, Some(-1.0));
        request(Forward, "q=Bucur&bbox=0x0p0,0,90,90").unwrap();
        assert!(request(Reverse, "lat=0x1p7&lon=2").is_err());
        for malformed in [
            "0x", "0x1", "0x.p1", "0xp1", "0x.1.1p2", "0x1p", "0x1p+", "0x1p+1fD", "0x1p1_0",
            "0x1p1p1", "0x1p٢",
        ] {
            assert_eq!(number(malformed), None, "{malformed}");
        }
    }

    #[test]
    fn java_hex_rounding() {
        for (raw, expected) in [
            ("-0x0p9999999999999999999999", -0.0),
            ("0x1.00000000000008p0", 1.0),
            ("0x1.00000000000008000001p0", 1.0f64.next_up()),
            ("0x1.00000000000018p0", 1.0f64.next_up().next_up()),
            ("0x1.fffffffffffffp1023", f64::MAX),
            ("0x1.fffffffffffff8p1023", f64::INFINITY),
            ("0x1p9999999999999999999999", f64::INFINITY),
            ("-0x1p-9999999999999999999999", -0.0),
            ("0x1p-1075", 0.0),
            ("0x1.00000000000001p-1075", f64::from_bits(1)),
            ("0x3p-1075", f64::from_bits(2)),
            ("0x1.fffffffffffffp-1023", f64::MIN_POSITIVE),
        ] {
            assert_eq!(
                number(raw).map(f64::to_bits),
                Some(expected.to_bits()),
                "{raw}"
            );
        }
    }

    #[test]
    fn forward_preserves_typing_signal_and_boolean_defaults() {
        let q = request(Forward, "q=Bucure%C8%99ti+&q=ignored").unwrap();
        assert_eq!(q.q, "București ");
        assert_eq!(q.limit, 15);
        assert!(q.dedupe && !q.geometry && !q.suggest_addresses && !q.debug);
        let q = request(
            Forward,
            "q=a%2Bb&debug=YES&dedupe=on&suggest_addresses=True",
        )
        .unwrap();
        assert_eq!(q.q, "a+b");
        assert!(q.debug && !q.dedupe && q.suggest_addresses);
        assert_eq!(
            request(Forward, "q=+&include=osm.place.city").unwrap().q,
            ""
        );
        assert_eq!(
            request(Forward, "debug=1").unwrap_err(),
            "q parameter is required when no include categories are specified"
        );
    }

    #[test]
    fn separate_route_parameters() {
        for (mode, raw) in [
            (Forward, "q=a&radius=1"),
            (Reverse, "lat=1&lon=2&q=a"),
            (Structured, "q=a&street=b"),
            (Reverse, "lat=1&lon=2&countrycode=ro"),
            (Forward, "q=a&bogus=1"),
        ] {
            assert!(
                request(mode, raw)
                    .unwrap_err()
                    .starts_with("Unknown query parameter")
            );
        }
        assert!(request(Structured, "lang=default").is_err());
        let addr = request(
            Structured,
            "city=Berlin&street=Test&housenumber=2A&countrycode=de&countrycode=fr&postcode=10000",
        )
        .unwrap();
        assert_eq!(addr.city, "Berlin");
        assert_eq!(addr.street, "Test");
        assert_eq!(addr.housenumber, "2A");
        assert_eq!(addr.postcode, "10000");
        assert_eq!(addr.countrycodes, ["DE"]);
    }

    #[test]
    fn location_and_bias() {
        for param in [
            "lat=5",
            "lon=6",
            "lat=52&lon=NaN",
            "lat=&lon=1",
            "lat=Infinity&lon=0",
            "lat=0&lon=-Infinity",
            "lat=-90.01&lon=0",
            "lat=90.01&lon=0",
            "lat=0&lon=180.01",
            "lat=0&lon=-180.01",
        ] {
            assert!(
                request(Forward, &format!("q=a&{param}")).is_err(),
                "{param}"
            );
            assert!(request(Reverse, param).is_err(), "{param}");
        }
        let q = request(
            Forward,
            "q=a&lat=-90&lon=180&zoom=21&location_bias_scale=-1",
        )
        .unwrap();
        assert_eq!(
            (q.zoom, q.location_bias_scale, q.bias_radius_km()),
            (18, 0.0, Some(0.1))
        );
        let q = request(Forward, "q=a&lat=90&lon=-180&zoom=4&location_bias_scale=2").unwrap();
        assert_eq!((q.location_bias_scale, q.bias_radius_km()), (1.0, None));
        for param in [
            "zoom=bad",
            "location_bias_scale=bad",
            "location_bias_scale=NaN",
        ] {
            assert!(request(Forward, &format!("q=a&lat=1&lon=2&{param}")).is_err());
        }
    }

    #[test]
    fn reverse_defaults_and_sort() {
        let q = request(Reverse, "lat=0&lon=0").unwrap();
        assert!(q.distance_sort);
        assert_eq!((q.limit, q.radius, q.bias_radius_km()), (1, 1.0, None));
        let q = request(
            Reverse,
            "lat=0&lon=0&distance_sort=0&radius=2.5&query_string_filter=place%3Acity",
        )
        .unwrap();
        assert!(!q.distance_sort);
        assert_eq!(q.radius, 2.5);
        assert_eq!(q.query_string_filter.as_deref(), Some("place:city"));
        for radius in ["bad", "NaN", "0.0", "-10.0", "Infinity"] {
            assert!(request(Reverse, &format!("lat=1&lon=2&radius={radius}")).is_err());
        }
    }

    #[test]
    fn bounds_validate_and_normalize_like_jts() {
        let q = request(Forward, "q=x&bbox=10,52,9,51").unwrap();
        assert_eq!(q.bbox, Some([9., 51., 10., 52.]));
        for bbox in [
            "9.6,52.3,9.8",
            "9.6,52.3,NaN,9.8",
            "9.6,52.3,-Infinity,9.8",
            "9.6,52.3,r34,9.8",
            "9.6,-92,9.8,14",
            "9.6,14,9.8,91",
            "-181,9,4,12",
            "12,9,181,12",
        ] {
            assert!(
                request(Forward, &format!("q=a&bbox={bbox}")).is_err(),
                "{bbox}"
            );
        }
    }

    #[test]
    fn limit_and_geometry_follow_database_configuration() {
        let config = Config {
            max_results: 10,
            max_reverse_results: 3,
            support_geometries: true,
            ..Config::default()
        };
        assert_eq!(parse(Forward, "q=a", None, &config).unwrap().limit, 15);
        let q = parse(Forward, "q=a&limit=100&geometry=1", None, &config).unwrap();
        assert!(q.geometry);
        assert_eq!(q.limit, 10);
        assert_eq!(
            parse(Reverse, "lat=0&lon=0&limit=50", None, &config)
                .unwrap()
                .limit,
            3
        );
        assert_eq!(request(Forward, "q=a&limit=-3").unwrap().limit, 1);
        assert!(request(Forward, "q=a&limit=NaN").is_err());
        assert!(request(Forward, "q=a&geometry=1").is_err());
    }

    #[test]
    fn locale_lookup_fallbacks() {
        let config = Config {
            languages: vec!["de".into(), "en".into(), "fr".into()],
            default_language: "fr".into(),
            ..Config::default()
        };
        let language = |raw, header| parse(Forward, raw, Some(header), &config).map(|q| q.lang);
        assert_eq!(language("q=a", "en;q=0.1,de-DE;q=0.8").unwrap(), "de");
        assert_eq!(language("q=a", "de;q=0,en;q=0.5").unwrap(), "en");
        assert_eq!(language("q=a", "de;q=x").unwrap(), "fr");
        assert_eq!(language("q=a&lang=default", "de").unwrap(), "default");
        assert!(language("q=a&lang=bad", "en").is_err());
    }

    #[test]
    fn invalid_categories_and_tags() {
        for category in ["4+5.6", "abc", "ab..23", "a.b,c", "a.b,!c.d"] {
            for param in ["include", "exclude"] {
                assert!(request(Forward, &format!("q=a&{param}={category}")).is_err());
            }
        }
        for tag in ["bad:bad:bad", "", ":", "!", "place:", "place:!"] {
            assert!(request(Forward, &format!("q=a&osm_tag={tag}")).is_err());
        }
        assert!(request(Forward, "q=a&layer=locality&layer=suburb").is_err());
    }

    #[test]
    fn category_group_and_tag_predicates() {
        let q=request(Forward,"include=a.b,a.c&include=b.a&exclude=c.a,c.b&countrycode=de&countrycode=ro&layer=city&layer=district&osm_tag=place:!hamlet&osm_tag=:park&osm_tag=!leisure").unwrap();
        let mut categories = vec!["a.c".into(), "b.a".into(), "c.a".into()];
        assert!(q.matches_filters("ro", "city", "place", "city", &categories));
        assert!(q.matches_filters("DE", "district", "landuse", "park", &categories));
        assert!(!q.matches_filters("ro", "city", "place", "hamlet", &categories));
        assert!(!q.matches_filters("ro", "city", "leisure", "park", &categories));
        assert!(!q.matches_filters("fr", "city", "place", "city", &categories));
        assert!(!q.matches_filters("de", "house", "place", "city", &categories));
        assert!(!q.matches_filters("de", "city", "place", "city", &categories[1..]));
        categories.push("c.b".into());
        assert!(!q.matches_filters("de", "city", "place", "city", &categories));
        for negative in ["!:hamlet", ":!hamlet", "!place:hamlet"] {
            let q = request(Forward, &format!("q=a&osm_tag={negative}")).unwrap();
            assert!(q.matches_filters("", "city", "place", "city", &[]));
            assert!(!q.matches_filters("", "city", "place", "hamlet", &[]));
        }
    }
}

#[cfg(test)]
mod wire_tests {
    use super::*;

    #[test]
    fn oversized_request_fails_before_reflecting_parameters() {
        let config = Config::default();
        for raw in [format!("q={}", "x".repeat(16 * 1024)), "q=1&".repeat(256)] {
            let error = parse_http(Mode::Forward, &raw, None, &config).unwrap_err();
            assert_eq!(error, json!({"message":"Query too large."}));
        }
    }

    #[test]
    fn reverse_diagnostics_do_not_expose_engine_internals() {
        for (raw, message) in [
            ("lat=1", "Missing parameter 'lon'."),
            ("lon=2", "Missing parameter 'lat'."),
            (
                "lat=1&lon=2&radius=-1",
                "Invalid value for 'radius' parameter.",
            ),
        ] {
            let err = parse_http(Mode::Reverse, raw, None, &Config::default()).unwrap_err();
            assert_eq!(err, json!({"message":message}));
        }
    }

    #[test]
    fn javalin_validation_response_shapes() {
        let config = Config::default();
        let err = |raw| parse_http(Mode::Forward, raw, None, &config).unwrap_err();
        assert_eq!(
            err("q=a&limit=NaN"),
            json!({"limit":[{"message":"TYPE_CONVERSION_FAILED","args":{},"value":"NaN"}]})
        );
        assert_eq!(
            err("q=a&lat=33"),
            json!({"lat":[{"message":"Missing parameter 'lon'.","args":{},"value":33.0}]})
        );
        assert_eq!(
            err("q=a&layer=city&layer=bad")["layer"][0]["value"],
            json!(["city", "bad"])
        );
        assert_eq!(
            err("q=a&osm_tag=test&osm_tag=bad:bad:bad")["osm_tag"][0]["value"],
            "bad:bad:bad"
        );
        assert_eq!(
            err("q=a&bbox=1,2,3")["bbox"][0]["message"],
            "TYPE_CONVERSION_FAILED"
        );
        assert!(err("bogus=1")["message"].is_string());
    }
}
