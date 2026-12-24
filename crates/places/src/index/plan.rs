//! Conjunction of posting unions. Intersect the rarest groups first and skip
//! directly to the next possible document. No bitmap proportional to corpus size.
use super::{MAX_WORD, Mode, Query, Result, Segment, error, geo};
use std::{cmp::Reverse, collections::BinaryHeap};
use tantivy::{
    DocSet, TERMINATED, postings::SegmentPostings, postings::TermInfo, schema::IndexRecordOption,
};

const EXPANSIONS: usize = 64;
const MAX_GROUPS: usize = 48;
const MAX_LISTS: usize = 1024;

#[derive(Default)]
struct Group {
    lists: Vec<(SegmentPostings, f64)>,
    heads: BinaryHeap<Reverse<(u32, usize)>>,
    estimate: u64,
}

impl Group {
    fn add(&mut self, seg: &Segment, info: &TermInfo, weight: f64) -> Result<()> {
        let p = seg
            .inv
            .read_postings_from_terminfo(info, IndexRecordOption::Basic)
            .map_err(error)?;
        self.estimate += u64::from(p.doc_freq());
        // A typed word normally has up to three postings (name, address,
        // prefix). Scan those directly, preserving insertion order on ties.
        if self.lists.len() == 3 {
            self.heads.extend(
                self.lists
                    .iter()
                    .enumerate()
                    .map(|(i, (p, _))| Reverse((p.doc(), i))),
            );
        }
        if self.lists.len() >= 3 {
            self.heads.push(Reverse((p.doc(), self.lists.len())));
        }
        self.lists.push((p, weight));
        Ok(())
    }

    fn exact(&mut self, seg: &Segment, key: &str, weight: f64) -> Result<()> {
        if let Some(info) = seg.inv.terms().get(key).map_err(error)? {
            self.add(seg, &info, weight)?;
        }
        Ok(())
    }

    // Equal document ids prefer the first list, so add exact terms before
    // prefixes and spelling variants. Exhausted lists sort last.
    fn seek(&mut self, target: u32) -> (u32, f64) {
        #[inline]
        fn current((p, weight): &mut (SegmentPostings, f64), target: u32) -> (u32, f64) {
            let id = p.doc();
            let next = if id >= target {
                id
            } else if id + 1 == target {
                p.advance()
            } else {
                p.seek(target)
            };
            (next, *weight)
        }
        #[inline]
        fn first(a: (u32, f64), b: (u32, f64)) -> (u32, f64) {
            if a.0 <= b.0 { a } else { b }
        }
        match self.lists.as_mut_slice() {
            [] => return (TERMINATED, 0.),
            [a] => return current(a, target),
            [a, b] => return first(current(a, target), current(b, target)),
            [a, b, c] => {
                return first(
                    first(current(a, target), current(b, target)),
                    current(c, target),
                );
            }
            _ => {}
        }
        while let Some(mut head) = self.heads.peek_mut() {
            let Reverse((id, i)) = *head;
            let (p, weight) = &mut self.lists[i];
            if id >= target {
                return (id, *weight);
            }
            *head = Reverse((p.seek(target), i));
        }
        (TERMINATED, 0.)
    }
}

// Second pass only. Recover word boundaries against this segment's dictionary,
// without indexing every possible pair or making spelling optional for numbers.
// All repaired terms are still required and go through the ordinary filters.
fn repair(seg: &Segment, text: &str) -> Result<Option<String>> {
    if !text.contains(' ') || text.len() > 256 {
        return Ok(None);
    }
    let mut key = String::with_capacity(text.len() + 2);
    let mut exists = |left: &str, right: &str| -> Result<bool> {
        key.clear();
        key.push_str("w:");
        key.push_str(left);
        key.push_str(right);
        Ok(seg.inv.terms().get(&key).map_err(error)?.is_some())
    };
    let mut out = String::with_capacity(text.len() + 8);
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.next() {
        let next = words.peek().copied().unwrap_or_default();
        let number = |s: &str| s.as_bytes().first().is_some_and(u8::is_ascii_digit);
        if matches!(word, "nr" | "no" | "num") && number(next) {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        if (number(word) && next.len() == 1 && next.as_bytes()[0].is_ascii_alphabetic()
            || matches!(next, "strasse" | "weg" | "platz" | "straat"))
            && exists(word, next)?
        {
            out.push_str(word);
            out.push_str(next);
            words.next();
            continue;
        }
        let expanded = match word {
            "ln" => "lane",
            "rd" => "road",
            "ave" => "avenue",
            "blvd" => "boulevard",
            _ => word,
        };
        if word != expanded && exists(expanded, "")? {
            out.push_str(expanded);
            continue;
        }
        if (5..=36).contains(&word.len()) && !exists(word, "")? {
            // French elision, e.g. l’Église indexed as leglise.
            if word.chars().all(char::is_alphabetic) && exists("l", word)? {
                out.push('l');
                out.push_str(word);
                continue;
            }
            // Prefer a long left component. Require real dictionary entries
            // on both sides, with short right sides reserved for house numbers.
            let mut split = None;
            for (at, ch) in word.char_indices().rev().take(24) {
                let (left, right) = word.split_at(at);
                if left.len() < 3 {
                    break;
                }
                if left.chars().all(char::is_alphabetic)
                    && (ch.is_ascii_digit()
                        || right.len() >= 3 && right.chars().all(char::is_alphabetic))
                    && exists(left, "")?
                    && exists(right, "")?
                {
                    split = Some((left, right));
                    break;
                }
            }
            if let Some((left, right)) = split {
                out.push_str(left);
                out.push(' ');
                out.push_str(right);
                continue;
            }
        }
        out.push_str(word);
    }
    Ok((out != text).then_some(out))
}

pub struct Plan<'a> {
    seg: &'a Segment,
    active: &'a dyn Fn() -> bool,
    groups: Vec<Group>,
    // Each inner vector excludes documents containing all the terms.
    excluded: Vec<Vec<Group>>,
    lists: usize,
    fuzzy: bool,
}

impl<'a> Plan<'a> {
    pub fn new(
        seg: &'a Segment,
        q: &Query,
        fuzzy: bool,
        active: &'a dyn Fn() -> bool,
    ) -> Result<Self> {
        let mut p = Self {
            seg,
            active,
            groups: Vec::new(),
            excluded: Vec::new(),
            lists: 0,
            fuzzy,
        };
        match q.mode {
            Mode::Forward => {
                let text = q.q.trim();
                let short = !q.suggest_addresses
                    && (text.encode_utf16().count() < 4 || text.chars().all(char::is_alphabetic));
                if !text.is_empty() {
                    p.text(if short { "n:" } else { "w:" }, text, true)?;
                }
            }
            Mode::Reverse => {
                let cells = geo::around(
                    q.lon.ok_or("missing longitude")?,
                    q.lat.ok_or("missing latitude")?,
                    q.radius,
                )?;
                p.spatial(cells)?;
                if let Some(s) = q.query_string_filter.as_deref().filter(|s| !s.is_empty()) {
                    if let Some((field, val)) = s.split_once(':') {
                        let prefix = match field {
                            "osm_key" => "key",
                            "osm_value" => "val",
                            "countrycode" => "cc",
                            "type" => "layer",
                            "categories" => "cat",
                            "name" | "name.default" => {
                                p.text("n:", val, false)?;
                                return p.filters(q);
                            }
                            _ => {
                                p.require(Group::default())?;
                                return p.filters(q);
                            }
                        };
                        p.any([format!("{prefix}:{val}")])?;
                    } else {
                        p.text("w:", s, false)?;
                    }
                }
            }
            Mode::Structured => {
                if q.street.is_empty() && q.housenumber.is_empty() && q.postcode.is_empty() {
                    let layers: &[&str] = if !q.district.is_empty() {
                        &["district"]
                    } else if !q.city.is_empty() {
                        &["city", "district"]
                    } else if !q.county.is_empty() {
                        &["county"]
                    } else if !q.state.is_empty() {
                        &["state"]
                    } else {
                        &["country"]
                    };
                    p.any(layers.iter().map(|s| format!("layer:{s}")))?;
                } else if q.housenumber.is_empty() && !q.street.is_empty() {
                    p.any(["layer:street".to_owned()])?;
                }

                for (field, val) in [
                    ("street", &q.street),
                    ("housenumber", &q.housenumber),
                    ("city", &q.city),
                    ("district", &q.district),
                    ("postcode", &q.postcode),
                    ("state", &q.state),
                    ("county", &q.county),
                ] {
                    if !val.is_empty() {
                        p.text(&format!("a:{field}:"), val, field == "street")?;
                    }
                }
            }
        }
        p.filters(q)
    }

    fn filters(mut self, q: &Query) -> Result<Self> {
        if !q.countrycodes.is_empty() {
            self.any(
                q.countrycodes
                    .iter()
                    .map(|c| format!("cc:{}", c.to_ascii_uppercase())),
            )?;
        }
        if !q.layers.is_empty() {
            self.any(q.layers.iter().map(|s| format!("layer:{s}")))?;
        }
        for group in &q.include {
            self.any(group.split(',').map(|s| format!("cat:{s}")))?;
        }
        for group in &q.exclude {
            self.exclude(group.split(',').map(|s| format!("cat:{s}")))?;
        }
        let tags = q
            .osm_tags
            .iter()
            .map(|raw| crate::query::Tag::parse(raw).ok_or("invalid osm tag"))
            .collect::<Result<Vec<_>, _>>()?;
        let mut allowed = Vec::new();
        for tag in &tags {
            let term = match (tag.key, tag.value) {
                (Some(k), Some(v)) => format!("pair:{k}:{v}"),
                (Some(k), None) => format!("key:{k}"),
                (None, Some(v)) => format!("val:{v}"),
                _ => return Err("empty osm tag".into()),
            };
            if tag.exclude {
                self.exclude([term])?;
            } else if tag.negate_value {
                let key = tag.key.ok_or("missing osm key")?;
                allowed.push(format!("key:{key}"));
                // key:!value is a restricted positive clause, so another
                // positive clause can still admit that specific pair.
                if !tags.iter().any(|other| {
                    !other.exclude
                        && (other.key.is_none() || other.key == tag.key)
                        && (other.value.is_none()
                            || (other.value == tag.value) != other.negate_value)
                }) {
                    self.exclude([term])?;
                }
            } else {
                allowed.push(term);
            }
        }
        if !allowed.is_empty() {
            self.any(allowed)?;
        }
        if self.groups.is_empty() {
            return Err("missing positive search terms".into());
        }
        if let Some(bounds) = q.bbox
            && let Some(cells) = geo::bbox(bounds)?
        {
            self.spatial(cells)?;
        }
        self.groups.sort_by_key(|g| g.estimate);
        Ok(self)
    }

    fn require(&mut self, g: Group) -> Result<()> {
        self.lists += g.lists.len();
        if self.groups.len() >= MAX_GROUPS || self.lists > MAX_LISTS {
            return Err("too many query clauses".into());
        }
        self.groups.push(g);
        Ok(())
    }

    fn spatial(&mut self, cover: geo::Cover) -> Result<()> {
        let mut g = Group::default();
        let mut key = String::with_capacity(16);
        for cell in cover.cells() {
            g.exact(self.seg, cell.write_key(&mut key), 0.)?;
        }
        self.require(g)
    }

    fn any(&mut self, keys: impl IntoIterator<Item = String>) -> Result<()> {
        let mut g = Group::default();
        for key in keys {
            g.exact(self.seg, &key, 0.)?;
        }
        self.require(g)
    }

    fn exclude(&mut self, keys: impl IntoIterator<Item = String>) -> Result<()> {
        let mut all = Vec::new();
        for key in keys {
            let mut g = Group::default();
            g.exact(self.seg, &key, 0.)?;
            if g.lists.is_empty() {
                return Ok(());
            }
            self.lists += 1;
            if self.lists > MAX_LISTS {
                return Err("too many excluded terms".into());
            }
            all.push(g);
        }
        self.excluded.push(all);
        Ok(())
    }

    fn text(&mut self, scope: &str, input: &str, prefix: bool) -> Result<()> {
        let norm = super::normalize(input);
        if norm.is_empty() {
            return self.require(Group::default());
        }
        let repaired = if self.fuzzy && scope == "w:" {
            repair(self.seg, &norm)?
        } else {
            None
        };
        let text = repaired.as_deref().unwrap_or(&norm);
        // Reuse a single term buffer for names, address terms and prefixes.
        // Leave the scoped spelling in it for dictionary traversal below.
        let mut key = String::with_capacity(text.len().min(MAX_WORD) + scope.len().max(6));
        for word in text.split_whitespace() {
            if !(self.active)() {
                return Err("search cancelled".into());
            }
            if word.len() > MAX_WORD {
                return Err("search word too long".into());
            }
            let len = word.chars().count();
            let mut g = Group::default();
            if scope == "w:" {
                key.clear();
                key.push_str("n:");
                key.push_str(word);
                g.exact(self.seg, &key, 12.)?;
            }
            key.clear();
            key.push_str(scope);
            key.push_str(word);
            g.exact(self.seg, &key, if scope == "w:" { 6. } else { 12. })?;
            // Short precomputed prefixes cover names. On a miss also
            // consider incomplete locality words in the address dictionary.
            if prefix {
                let short = len <= 4 && matches!(scope, "n:" | "w:");
                if short {
                    key.clear();
                    key.push_str(if scope == "n:" && len < 4 {
                        "start:"
                    } else {
                        "p:"
                    });
                    key.push_str(word);
                    g.exact(self.seg, &key, 8.)?;
                    key.clear();
                    key.push_str(scope);
                    key.push_str(word);
                }
                if !short
                    || (self.fuzzy
                        && scope == "w:"
                        && len >= 3
                        && word.chars().all(char::is_alphabetic))
                {
                    let mut stream = self
                        .seg
                        .inv
                        .terms()
                        .range()
                        .ge(&key)
                        .lt(format!("{key}\u{10ffff}"))
                        .into_stream()
                        .map_err(error)?;
                    for _ in 0..EXPANSIONS {
                        let Some((term, info)) = stream.next() else {
                            break;
                        };
                        if term != key.as_bytes() {
                            g.add(self.seg, info, 8.)?;
                        }
                    }
                }
            }
            if self.fuzzy && (4..=32).contains(&len) && !word.chars().any(char::is_numeric) {
                let exact = if len <= 6 { 1 } else { 2 };
                let guard = &key[..scope.len()
                    + word
                        .char_indices()
                        .nth(exact)
                        .map_or(word.len(), |(i, _)| i)];
                let fuzzy = super::spelling::Spelling::new(&key, exact as u8)?;
                let mut stream = self
                    .seg
                    .inv
                    .terms()
                    .search(fuzzy)
                    .ge(guard)
                    .lt(format!("{guard}\u{10ffff}"))
                    .into_stream()
                    .map_err(error)?;
                for _ in 0..EXPANSIONS {
                    let Some((term, info)) = stream.next() else {
                        break;
                    };
                    if term != key.as_bytes() {
                        g.add(self.seg, info, 3.)?;
                    }
                }
            }
            self.require(g)?;
        }
        Ok(())
    }

    pub fn visit(mut self, budget: &mut usize, mut collect: impl FnMut(u32, f64)) -> Result<()> {
        let Some((lead, remaining)) = self.groups.split_first_mut() else {
            return Ok(());
        };
        let mut target = 0;
        let mut checkpoint = *budget;
        'search: while target != TERMINATED {
            // Check once per block, including skipped documents. Never
            // turn a cancelled scan into a successful partial result.
            if *budget == checkpoint {
                if *budget == 0 {
                    return Err("too many candidates, refine the search".into());
                }
                if !(self.active)() {
                    return Err("search cancelled".into());
                }
                checkpoint = budget.saturating_sub(256);
            }
            *budget -= 1;
            let (id, mut score) = lead.seek(target);
            if id == TERMINATED {
                break;
            }
            target = id;
            for group in &mut *remaining {
                let (id, weight) = group.seek(target);
                if id > target {
                    target = id;
                    continue 'search;
                }
                score += weight;
            }
            if !self
                .excluded
                .iter_mut()
                .any(|all| all.iter_mut().all(|g| g.seek(target).0 == target))
            {
                collect(target, score);
            }
            target += 1;
        }
        Ok(())
    }
}

#[test]
fn short_unions_and_heap_agree_on_ties_skips_and_exhaustion() -> Result<()> {
    use crate::{Builder, Document, Index};
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Builder::create_with_threads(dir.path(), 30_000_000, 1)?;
    let names = [
        "river park",
        "park",
        "river",
        "lane",
        "river lane",
        "garden",
        "harbor",
    ];
    for id in 0..512 {
        writer.add(&Document {
            uid: id.to_string(),
            osm_id: id as i64,
            osm_type: "N".into(),
            layer: "city".into(),
            names: [("name".into(), names[id % names.len()].into())].into(),
            ..Document::default()
        })?;
    }
    writer.finish()?;
    let idx = Index::open(dir.path())?;
    let keys = ["river", "park", "lane", "garden", "harbor"];
    for count in 0..=keys.len() {
        let mut group = Group::default();
        for (i, key) in keys[..count].iter().enumerate() {
            group.exact(&idx.segments[0], &format!("n:{key}"), (i + 1) as f64)?;
        }
        assert_eq!(group.heads.is_empty(), count <= 3);
        for target in [0, 0, 1, 2, 3, 4, 127, 128, 255, 310, 510, 511, 512, 1000] {
            let expected = (target..512).find_map(|i| {
                keys[..count]
                    .iter()
                    .position(|k| names[i % names.len()].contains(k))
                    .map(|j| (i as u32, (j + 1) as f64))
            });
            let actual = group.seek(target as u32);
            match expected {
                Some(x) => assert_eq!(actual, x),
                None => assert_eq!(actual.0, TERMINATED),
            }
        }
    }
    Ok(())
}
