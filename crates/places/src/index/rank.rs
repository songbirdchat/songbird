use super::{Document, Index, MAX_LIMIT, Mode, Query, Result, geo, normalize, plan::Plan};
use std::{
    cmp::{Ordering, Reverse},
    collections::{BTreeSet, BinaryHeap},
};
use tantivy::DocAddress;

const VISIT_BUDGET: usize = 2_000_000;
const SOURCE_BUDGET: usize = 8 << 20;

#[derive(Debug)]
struct Hit {
    addr: DocAddress,
    score: f64,
    text: f64,
    adjusted: f64,
}

impl Ord for Hit {
    fn cmp(&self, other: &Self) -> Ordering {
        self.score
            .total_cmp(&other.score)
            .then_with(|| other.addr.cmp(&self.addr))
    }
}
impl PartialOrd for Hit {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Hit {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Hit {}

struct Scorer {
    origin: Option<(f64, f64)>,
    radius: f64,
    decay: f64,
    weight: f64,
}

impl Scorer {
    fn new(q: &Query) -> Self {
        let radius = q.bias_radius_km();
        let decay = std::f64::consts::LN_2
            / (radius.unwrap_or(0.) * f64::from(q.zoom.saturating_sub(3))).max(8.);
        let weight = if radius.is_some() {
            1. - q.location_bias_scale
        } else {
            0.
        };
        let origin = if weight > 0. || q.mode == Mode::Reverse {
            q.lon.zip(q.lat)
        } else {
            None
        };
        Self {
            origin,
            radius: radius.unwrap_or(0.),
            decay,
            weight,
        }
    }

    // A degree of latitude alone costs about 111.195 km on our sphere.
    // Round down for a conservative bound independent of longitude. Beyond
    // the bias radius even the best possible exponential factor is 0.9.
    // Keep ties for the normal address tie-break and score survivors exactly.
    fn upper_bound(&self, importance: f64, text: f64, y: f64) -> f64 {
        let Some((_, lat)) = self.origin else {
            return f64::INFINITY;
        };
        let km = (y - lat).abs() * 110.;
        let bias = (1. - 0.1 * (km / self.radius).min(1.)) * self.weight;
        text + 30. * (importance * (1. - self.weight) + bias)
    }

    fn score(&self, q: &Query, importance: f64, text: f64, x: f64, y: f64) -> Option<(f64, f64)> {
        if q.bbox
            .is_some_and(|[w, s, e, n]| x < w || x > e || y < s || y > n)
        {
            return None;
        }
        let d = self.origin.map_or(0., |pt| geo::distance(pt, x, y));
        if q.mode == Mode::Reverse {
            if d > q.radius {
                return None;
            }
            let score = if q.distance_sort { -d } else { text };
            return Some((score, score));
        }
        // A flat score inside the radius made the shortlist depend on
        // ingestion order in dense streets. Apply the same continuous decay
        // in both passes and honor the requested importance/distance mix.
        let bias = if self.weight == 0. {
            0.
        } else if d < self.radius {
            (1. - 0.1 * d / self.radius) * self.weight
        } else {
            (-(d - self.radius) * self.decay).exp() * self.weight * 0.9
        };
        let adjusted = importance * (1. - self.weight) + bias;
        Some((text + 30. * adjusted, adjusted))
    }
}

fn candidates(
    index: &Index,
    q: &Query,
    fuzzy: bool,
    budget: &mut usize,
    active: &dyn Fn() -> bool,
) -> Result<Vec<Hit>> {
    let count = match q.mode {
        Mode::Forward => (q.limit.max(6) * 3).div_ceil(2),
        Mode::Structured if q.limit > 1 => (q.limit * 3).div_ceil(2),
        _ => q.limit,
    };
    let scorer = Scorer::new(q);
    let spatial = scorer.origin.is_some() || q.bbox.is_some();
    let mut heap: BinaryHeap<Reverse<Hit>> = BinaryHeap::with_capacity(count);
    for (ord, seg) in index.segments.iter().enumerate() {
        if !active() {
            return Err("search cancelled".into());
        }
        let reader = &index.searcher.segment_readers()[ord];
        Plan::new(seg, q, fuzzy, active)?.visit(budget, |id, text| {
            if reader.is_deleted(id) {
                return;
            }
            // Avoid faulting spatial columns into the working set on unbounded
            // forward searches and importance pages on reverse lookups.
            let (x, y) = if spatial {
                (
                    seg.lon.first(id).unwrap_or_default(),
                    seg.lat.first(id).unwrap_or_default(),
                )
            } else {
                (0., 0.)
            };
            let importance = if q.mode == Mode::Forward {
                seg.importance.first(id).unwrap_or_default()
            } else {
                0.
            };
            if scorer.weight > 0.
                && heap.len() == count
                && let Some(worst) = heap.peek()
                && scorer.upper_bound(importance, text, y) < worst.0.score
            {
                return;
            }
            let Some((score, adjusted)) = scorer.score(q, importance, text, x, y) else {
                return;
            };
            let hit = Hit {
                addr: DocAddress::new(ord as u32, id),
                score,
                text,
                adjusted,
            };
            if heap.len() < count {
                heap.push(Reverse(hit));
            } else if heap.peek().is_some_and(|worst| worst.0 < hit)
                && let Some(mut worst) = heap.peek_mut()
            {
                *worst = Reverse(hit);
            }
        })?;
    }
    Ok(heap
        .into_sorted_vec()
        .into_iter()
        .map(|Reverse(hit)| hit)
        .collect())
}

// Scratch space is local to one query. Reuse it across retained documents
// rather than allocating lowercased strings and token lists per candidate.
struct Reranker<'a> {
    query: &'a str,
    words: Vec<(&'a str, f64)>,
    scratch: String,
    language: String,
    fallback: String,
    partial: bool,
    multi: bool,
}

impl<'a> Reranker<'a> {
    fn new(q: &Query, query: &'a str) -> Self {
        let name_key = |lang: &str| {
            if query.is_empty() || lang.is_empty() || lang == "default" {
                String::new()
            } else {
                format!("name:{lang}")
            }
        };
        Self {
            query,
            words: Vec::new(),
            scratch: String::new(),
            language: name_key(&q.lang),
            fallback: name_key(&q.default_language),
            partial: !q.q.ends_with(' '),
            multi: q.q.contains(','),
        }
    }
    fn score(&mut self, d: &Document) -> f64 {
        if self.query.is_empty() {
            return 0.;
        }
        let local = d
            .names
            .get(&self.language)
            .or_else(|| d.names.get(&self.fallback))
            .or_else(|| d.names.get("name"));
        if let Some(name) = local
            && !self.multi
        {
            super::normalize_into(name, &mut self.scratch);
            if let Some(rest) = self.scratch.strip_prefix(self.query) {
                if rest.is_empty() {
                    // Reward a complete local name over a popular extension
                    // while retaining a role for distance and importance.
                    return 1.3;
                }
                if rest.starts_with(' ') {
                    return 0.9;
                }
                if self.partial {
                    return 0.8;
                }
            }
        }
        if self.words.is_empty() {
            self.words
                .extend(self.query.split_whitespace().map(|w| (w, 0.)));
        } else {
            for (_, score) in &mut self.words {
                *score = 0.;
            }
        }
        let mut rematch = |s: &str, weight: f64| {
            if s.is_empty() {
                return;
            }
            super::normalize_into(s, &mut self.scratch);
            for term in self.scratch.split_whitespace() {
                for (word, score) in &mut self.words {
                    if term == *word {
                        *score = score.max(weight);
                    } else if term.starts_with(*word) {
                        *score = score.max(0.4);
                    }
                }
            }
        };
        for name in d.names.values() {
            rematch(name, if Some(name) == local { 1. } else { 0.9 });
        }
        for values in d.address.values() {
            for name in values.values() {
                rematch(name, 0.8);
            }
        }
        rematch(&d.postcode, 0.8);
        rematch(&d.country_code, 0.85);
        rematch(&d.housenumber, 1.);
        let sum: f64 = self
            .words
            .iter()
            .map(|(s, w)| s.encode_utf16().count() as f64 * w)
            .sum();
        if sum == 0. {
            0.5 * d.importance
        } else {
            0.8 * sum / self.query.encode_utf16().count() as f64
        }
    }
}

fn dedup_key(d: &Document) -> Option<(&str, &str, &str, &str)> {
    if d.osm_key != "highway" {
        return None;
    }
    let name = d.names.get("name")?;
    let postal = match (d.country_code.as_str(), d.postcode.split_once(' ')) {
        ("nl", Some((first, _))) => first,
        ("gb", Some((first, rest))) => {
            // Retain the space and first Unicode scalar of the inward code.
            let end = first.len() + 1 + rest.chars().next().map_or(0, char::len_utf8);
            &d.postcode[..end]
        }
        _ => &d.postcode,
    };
    Some((&d.osm_value, postal, name, &d.country_code))
}

fn trim_results(ranked: &mut Vec<Document>, q: &Query) {
    if !q.dedupe || !ranked.iter().take(q.limit).any(|d| d.osm_key == "highway") {
        ranked.truncate(q.limit);
        return;
    }
    // Candidates are capped at 1.5 times the maximum limit. Borrow street
    // names during selection, then compact after the borrows end.
    let mut keep = [false; MAX_LIMIT * 3 / 2];
    let mut seen = BTreeSet::new();
    let mut count = 0;
    for (i, doc) in ranked.iter().enumerate() {
        if dedup_key(doc).is_none_or(|key| seen.insert(key)) {
            keep[i] = true;
            count += 1;
            if count == q.limit {
                break;
            }
        }
    }
    let mut flags = keep.into_iter();
    ranked.retain(|_| flags.next().unwrap_or(false));
}

pub fn search(index: &Index, q: &Query, active: &dyn Fn() -> bool) -> Result<Vec<Document>> {
    let values = [
        &q.q,
        &q.street,
        &q.housenumber,
        &q.city,
        &q.district,
        &q.postcode,
        &q.state,
        &q.county,
        &q.lang,
        &q.default_language,
    ];
    let filters = [
        &q.countrycodes,
        &q.layers,
        &q.include,
        &q.exclude,
        &q.osm_tags,
    ];
    if !(1..=MAX_LIMIT).contains(&q.limit)
        || values.iter().any(|s| s.len() > 1024)
        || q.query_string_filter
            .as_ref()
            .is_some_and(|s| s.len() > 1024)
        || filters
            .iter()
            .any(|list| list.len() > 64 || list.iter().any(|s| s.len() > 256))
    {
        return Err("search outside supported bounds".into());
    }
    let mut budget = VISIT_BUDGET;
    let mut hits = candidates(index, q, false, &mut budget, active)?;
    if hits.is_empty() && q.mode != Mode::Reverse {
        hits = candidates(index, q, true, &mut budget, active)?;
    }
    if hits.is_empty()
        && q.mode == Mode::Structured
        && !q.street.is_empty()
        && [&q.city, &q.district, &q.state, &q.county, &q.postcode]
            .iter()
            .any(|s| !s.is_empty())
    {
        let mut fallback = q.clone();
        fallback.street.clear();
        fallback.housenumber.clear();
        hits = candidates(index, &fallback, true, &mut budget, active)?;
    }
    if hits.is_empty() {
        return Ok(Vec::new());
    }
    let max_text = hits.iter().map(|h| h.text).fold(10., f64::max);
    let mut ranked = Vec::with_capacity(hits.len());
    let mut bytes = SOURCE_BUDGET;
    let query = normalize(&q.q);
    let mut reranker = Reranker::new(q, &query);
    for hit in hits {
        if !active() {
            return Err("search cancelled".into());
        }
        let mut doc = index.document(hit.addr, &mut bytes)?;
        let mut score = hit.adjusted;
        if q.mode != Mode::Reverse {
            score += if max_text < 20. {
                hit.text / max_text
            } else {
                (hit.text - max_text + 20.).max(0.) / 20.
            };
            score += reranker.score(&doc);
        }
        // Document.score is skipped by storage. Use it as the sort key to
        // avoid building a second vector of owned documents for the caller.
        doc.score = score;
        ranked.push(doc);
    }
    // Reverse candidate order already uses the final score and address tie-break.
    if q.mode != Mode::Reverse {
        ranked.sort_by(|a, b| b.score.total_cmp(&a.score));
    }
    trim_results(&mut ranked, q);
    if !q.debug || q.mode == Mode::Reverse {
        for doc in &mut ranked {
            doc.score = 0.;
        }
    }
    Ok(ranked)
}

#[test]
fn latitude_bound_covers_exact_scores_at_poles_dateline_and_ties() {
    for lat in [-90., -89.9, -46., 0., 46., 89.9, 90.] {
        for zoom in 5..=22 {
            for scale in [0., 0.4, 0.99] {
                let q = Query {
                    lat: Some(lat),
                    lon: Some(179.99),
                    zoom,
                    location_bias_scale: scale,
                    ..Query::default()
                };
                let scorer = Scorer::new(&q);
                let r = scorer.radius / 111.195;
                let tie = scorer.score(&q, 0.2, 12., 179.99, lat).unwrap().0;
                assert_eq!(tie, scorer.upper_bound(0.2, 12., lat));
                for delta in [-180., -r, -0.00001, 0., 0.00001, r, 180.] {
                    let y = (lat + delta).clamp(-90., 90.);
                    for x in [-180., -179.99, 0., 179.99, 180.] {
                        let exact = scorer.score(&q, 0.2, 12., x, y).unwrap().0;
                        assert!(scorer.upper_bound(0.2, 12., y) >= exact);
                    }
                }
            }
        }
    }
}
