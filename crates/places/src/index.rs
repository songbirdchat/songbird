//! Versioned disk index. A reader pins one coherent commit for its entire life.
//! Keep writers off the serving path and open a fresh reader to see a new commit.
use crate::{Document, Query, query::Mode};
use std::{path::Path, sync::Arc};
use tantivy::{
    Index as Disk, IndexWriter, InvertedIndexReader, ReloadPolicy, Searcher, TantivyDocument, Term,
    fastfield::Column,
    schema::{FAST, Field, OwnedValue, STORED, STRING, Schema},
};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use tantivy::schema::document::{DeserializeError, DocumentDeserialize, DocumentDeserializer};

// Exactly one column is stored. Move its bytes straight into the decoder,
// avoiding construction of a second generic document for every candidate.
struct Stored(Field, Vec<u8>);
impl DocumentDeserialize for Stored {
    fn deserialize<'de, D: DocumentDeserializer<'de>>(mut d: D) -> Result<Self, DeserializeError> {
        match d.next_field::<OwnedValue>()? {
            Some((field, OwnedValue::Bytes(bytes))) => Ok(Self(field, bytes)),
            _ => Err(DeserializeError::Custom("invalid place source".into())),
        }
    }
}

mod geo;
mod plan;
mod rank;
mod spelling;
#[cfg(test)]
mod tests;

type Result<T, E = String> = std::result::Result<T, E>;
const MAX_DOCUMENT: usize = 1 << 20;
const MAX_TERMS: usize = 4096;
const MAX_WORD: usize = 256;
const MAX_LIMIT: usize = 100;
// Keep the textual scale in sync with the places_v4 term format.
const GRID: [(f64, &str); 3] = [(10., "g:10:"), (1., "g:1:"), (0.1, "g:0.1:")];

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn schema() -> (Schema, Field, Field) {
    let mut b = Schema::builder();
    // Field name versions the tokenization and spatial grid as well as storage.
    let terms = b.add_text_field("places_v4", STRING);
    let source = b.add_bytes_field("source", STORED);
    for f in ["lat", "lon", "importance"] {
        b.add_f64_field(f, FAST);
    }
    (b.build(), terms, source)
}

fn normalize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    normalize_into(input, &mut out);
    out
}

fn normalize_into(input: &str, out: &mut String) {
    out.clear();
    let mut space = false;
    if input.is_ascii() {
        for byte in input.bytes() {
            if byte.is_ascii_alphanumeric() {
                if space && !out.is_empty() {
                    out.push(' ');
                }
                space = false;
                out.push(char::from(byte.to_ascii_lowercase()));
            } else if byte != b'\'' {
                space = true;
            }
        }
        return;
    }
    for ch in input.nfkd().flat_map(char::to_lowercase) {
        if is_combining_mark(ch) {
            continue;
        }
        if !ch.is_alphanumeric() {
            if !matches!(ch, '\'' | '’' | '‘' | 'ʻ' | 'ʼ') {
                space = true;
            }
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        match ch {
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'ø' => out.push('o'),
            'ł' => out.push('l'),
            'đ' | 'ð' => out.push('d'),
            'þ' => out.push_str("th"),
            _ => out.push(ch),
        }
    }
}

// A writer has a single producer. Keep the token storage between records,
// deduplicating in place before handoff. Compact after a bounded batch so
// repeated translations cannot grow the buffer without limit.
#[derive(Default)]
struct TermBuffer {
    slots: Vec<String>,
    used: usize,
}

impl TermBuffer {
    fn reset(&mut self) {
        self.used = 0;
    }

    fn push(&mut self, parts: &[&str]) -> Result<()> {
        if self.used == MAX_TERMS * 2 {
            self.unique()?;
        }
        let size = parts.iter().map(|s| s.len()).sum::<usize>();
        if size > 2 * MAX_WORD + 16 {
            return Err("place term too long".into());
        }
        if self.slots.len() == self.used {
            self.slots.push(String::with_capacity(size));
        }
        let slot = &mut self.slots[self.used];
        slot.clear();
        slot.reserve(size);
        for part in parts {
            slot.push_str(part);
        }
        self.used += 1;
        Ok(())
    }

    fn unique(&mut self) -> Result<&[String]> {
        let active = &mut self.slots[..self.used];
        active.sort_unstable();
        let mut count = 0;
        for i in 0..active.len() {
            if count == 0 || active[count - 1] != active[i] {
                active.swap(i, count);
                count += 1;
            }
        }
        if count > MAX_TERMS {
            return Err("too many place terms".into());
        }
        self.used = count;
        Ok(&active[..count])
    }
}

#[derive(Default)]
struct Scratch {
    terms: TermBuffer,
    source: Vec<u8>,
    normalized: String,
    compact: String,
}

impl Scratch {
    fn insert_text(&mut self, kind: &str, text: &str, name: bool) -> Result<()> {
        if kind.len() > MAX_WORD {
            return Err("place field too long".into());
        }
        if text.is_empty() {
            return Ok(());
        }
        normalize_into(text, &mut self.normalized);
        // Preserve the usual postcode components and also accept the compact spelling.
        if kind == "postcode" && self.normalized.contains(' ') {
            self.compact.clear();
            self.compact.extend(self.normalized.split_whitespace());
            if self.compact.len() <= MAX_WORD {
                self.terms.push(&["w:", &self.compact])?;
                self.terms.push(&["a:postcode:", &self.compact])?;
            }
        }
        if name {
            self.compact.clear();
            self.compact.extend(self.normalized.split_whitespace());
            if !self.compact.is_empty() && self.compact.len() <= MAX_WORD {
                self.terms.push(&["n:", &self.compact])?;
            }
            // Short alphabetic input matches the start of the joined name.
            for (i, c) in self.compact.char_indices().take(3) {
                self.terms
                    .push(&["start:", &self.compact[..i + c.len_utf8()]])?;
            }
        }
        for word in self.normalized.split_whitespace() {
            if word.len() > MAX_WORD {
                continue;
            }
            self.terms.push(&["w:", word])?;
            self.terms.push(&["a:", kind, ":", word])?;
            if name {
                self.terms.push(&["n:", word])?;
                for (i, c) in word.char_indices().take(4) {
                    self.terms.push(&["p:", &word[..i + c.len_utf8()]])?;
                }
            }
        }
        Ok(())
    }
}

pub struct Builder {
    scratch: Scratch,
    writer: IndexWriter,
    terms: Field,
    source: Field,
    lat: Field,
    lon: Field,
    importance: Field,
}

impl Builder {
    pub fn create(path: &Path, memory_bytes: usize) -> Result<Self> {
        Self::create_with_threads(path, memory_bytes, 1)
    }

    /// The memory budget is shared among writer threads. Tantivy checks
    /// the per-thread minimum and maximum. Import operates off the serving path.
    pub fn create_with_threads(path: &Path, memory_bytes: usize, threads: usize) -> Result<Self> {
        if !(1..=64).contains(&threads) {
            return Err("writer threads must be between 1 and 64".into());
        }
        std::fs::create_dir_all(path).map_err(error)?;
        let (s, ..) = schema();
        // Sparse top-k reads tend to decompress one block per retained hit.
        let settings = tantivy::IndexSettings {
            docstore_blocksize: 1024,
            ..Default::default()
        };
        let disk = Disk::builder()
            .schema(s)
            .settings(settings)
            .create_in_dir(path)
            .map_err(error)?;
        Self::writer(disk, memory_bytes, threads)
    }

    pub fn append(path: &Path, memory_bytes: usize) -> Result<Self> {
        Self::writer(Disk::open_in_dir(path).map_err(error)?, memory_bytes, 1)
    }

    fn writer(disk: Disk, memory_bytes: usize, threads: usize) -> Result<Self> {
        let (s, terms, source) = schema();
        if s != disk.schema() {
            return Err("unexpected places schema".into());
        }
        Ok(Self {
            scratch: Scratch::default(),
            writer: disk
                .writer_with_num_threads(threads, memory_bytes)
                .map_err(error)?,
            terms,
            source,
            lat: s.get_field("lat").map_err(error)?,
            lon: s.get_field("lon").map_err(error)?,
            importance: s.get_field("importance").map_err(error)?,
        })
    }

    pub fn add(&mut self, doc: &Document) -> Result<()> {
        let place_id = doc
            .uid
            .split_once('.')
            .map_or(doc.uid.as_str(), |(id, _)| id);
        if place_id.is_empty()
            || doc.uid.len() > MAX_WORD
            || !geo::valid(doc.lon, doc.lat)
            || !doc.importance.is_finite()
            || doc.importance.abs() > f64::from(f32::MAX)
        {
            return Err("invalid place id, coordinates or importance".into());
        }
        let scratch = &mut self.scratch;
        scratch.source.clear();
        rmp_serde::encode::write(&mut scratch.source, doc).map_err(error)?;
        if scratch.source.len() > MAX_DOCUMENT || doc.categories.len() > MAX_TERMS {
            return Err("place record too large".into());
        }
        let terms = &mut scratch.terms;
        terms.reset();
        terms.push(&["uid:", &doc.uid])?;
        terms.push(&["group:", place_id])?;
        terms.push(&["layer:", &doc.layer])?;
        scratch.normalized.clear();
        scratch.normalized.push_str(&doc.country_code);
        scratch.normalized.make_ascii_uppercase();
        terms.push(&["cc:", &scratch.normalized])?;
        terms.push(&["key:", &doc.osm_key])?;
        terms.push(&["val:", &doc.osm_value])?;
        terms.push(&["pair:", &doc.osm_key, ":", &doc.osm_value])?;
        for grid in GRID {
            let key = geo::cell(grid, doc.lon, doc.lat).write_key(&mut scratch.normalized);
            terms.push(&[key])?;
        }
        for c in &doc.categories {
            if c.len() > MAX_WORD {
                return Err("category too long".into());
            }
            terms.push(&["cat:", c])?;
        }
        scratch.insert_text("countrycode", &doc.country_code, false)?;
        for name in doc.names.values() {
            scratch.insert_text(&doc.layer, name, true)?;
        }
        for (layer, localized) in &doc.address {
            for s in localized.values() {
                scratch.insert_text(layer, s, doc.names.is_empty() && layer == "street")?;
            }
        }
        scratch.insert_text("housenumber", &doc.housenumber, false)?;
        scratch.insert_text("postcode", &doc.postcode, false)?;
        let terms = scratch.terms.unique()?;
        // Each stored leaf has a variable-length size prefix. The three
        // numeric columns occupy eight bytes each in CompactDoc.
        let capacity = scratch.source.len()
            + 27
            + terms
                .iter()
                .map(|s| s.len() + 1 + usize::from(s.len() >= 128))
                .sum::<usize>();
        let mut data = TantivyDocument::with_capacity(capacity);
        for t in terms {
            data.add_text(self.terms, t);
        }
        data.add_f64(self.lon, doc.lon);
        data.add_f64(self.lat, doc.lat);
        data.add_f64(self.importance, doc.importance);
        data.add_bytes(self.source, &scratch.source);
        self.writer.add_document(data).map_err(error)?;
        Ok(())
    }

    pub fn remove(&mut self, uid: &str) -> Result<()> {
        if uid.is_empty() || uid.len() > MAX_WORD {
            return Err("invalid uid".into());
        }
        self.writer
            .delete_term(Term::from_field_text(self.terms, &format!("uid:{uid}")));
        Ok(())
    }

    /// Delete every object expanded from this place, including the bare uid.
    /// Call before adding replacements and commit once to publish atomically.
    pub fn remove_group(&mut self, place_id: &str) -> Result<()> {
        if place_id.is_empty() || place_id.len() > MAX_WORD || place_id.contains('.') {
            return Err("invalid place group".into());
        }
        self.writer.delete_term(Term::from_field_text(
            self.terms,
            &format!("group:{place_id}"),
        ));
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        self.writer.commit().map_err(error)?;
        self.writer.wait_merging_threads().map_err(error)
    }
}

struct Segment {
    inv: Arc<InvertedIndexReader>,
    lat: Column<f64>,
    lon: Column<f64>,
    importance: Column<f64>,
}

pub struct Index {
    searcher: Searcher,
    segments: Vec<Segment>,
    source: Field,
}

impl Index {
    pub fn open(path: &Path) -> Result<Self> {
        let disk = Disk::open_in_dir(path).map_err(error)?;
        let (s, terms, source) = schema();
        if disk.schema() != s {
            return Err("unexpected places schema".into());
        }
        // No watcher or shared document LRU. Pre-open the dictionary and columns
        // once, outside the query path (SegmentReader's lookup takes a read lock).
        let reader = disk
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .doc_store_cache_num_blocks(0)
            .try_into()
            .map_err(error)?;
        let searcher = reader.searcher();
        let mut segments = Vec::new();
        for r in searcher.segment_readers() {
            let ff = r.fast_fields();
            segments.push(Segment {
                inv: r.inverted_index(terms).map_err(error)?,
                lat: ff.f64("lat").map_err(error)?,
                lon: ff.f64("lon").map_err(error)?,
                importance: ff.f64("importance").map_err(error)?,
            });
        }
        Ok(Self {
            searcher,
            segments,
            source,
        })
    }

    pub fn len(&self) -> u64 {
        self.searcher.num_docs()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn document(&self, addr: tantivy::DocAddress, budget: &mut usize) -> Result<Document> {
        let Stored(field, bytes) = self.searcher.doc::<Stored>(addr).map_err(error)?;
        if field != self.source {
            return Err("unexpected stored field".into());
        }
        *budget = budget
            .checked_sub(bytes.len())
            .ok_or("candidate payloads too large")?;
        rmp_serde::from_slice(&bytes).map_err(error)
    }

    pub fn search(&self, q: &Query) -> Result<Vec<Document>> {
        self.search_while(q, &|| true)
    }

    pub(crate) fn search_while(
        &self,
        q: &Query,
        active: &dyn Fn() -> bool,
    ) -> Result<Vec<Document>> {
        rank::search(self, q, active)
    }
}

#[test]
fn import_buffers_reuse_only_current_fields() {
    let mut terms = TermBuffer::default();
    for _ in 0..MAX_TERMS * 3 {
        terms.push(&["uid:", "1"]).unwrap();
        terms.push(&["key:", "city"]).unwrap();
    }
    assert_eq!(terms.unique().unwrap(), ["key:city", "uid:1"]);
    terms.reset();
    terms.push(&["uid:", "2"]).unwrap();
    assert_eq!(terms.unique().unwrap(), ["uid:2"]);
    terms.reset();
    for i in 0..=MAX_TERMS {
        terms.push(&["k:", &i.to_string()]).unwrap();
    }
    assert!(terms.unique().is_err());
}

#[test]
fn ascii_import_normalization_matches_unicode_path() {
    for s in ["St. John's - 12A", "A--'--B", " O'Neill ", "ABC 123", ""] {
        assert_eq!(normalize(s), normalize(&format!("{s}…")));
    }
}
