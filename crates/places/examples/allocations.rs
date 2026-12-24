//! Run with cargo run --release --locked --example allocations.
//! This process uses a counting allocator. Do not compare its latency with
//! a production binary. Only warm serial queries are counted.
use songbird_places::{
    Builder, Document, Index,
    query::{self, Mode},
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::{alloc::System, hint::black_box};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const N: usize = 200;

fn measure<T>(
    case: &str,
    path: &str,
    mut execute: impl FnMut() -> Result<T, String>,
) -> Result<(), String> {
    for _ in 0..10 {
        black_box(execute()?);
    }
    let region = Region::new(ALLOCATOR);
    for _ in 0..N {
        black_box(execute()?);
    }
    let stats = region.change();
    println!(
        "{case:13} {path:10} {:9.1} {:9.1} {:13.1}",
        stats.allocations as f64 / N as f64,
        stats.reallocations as f64 / N as f64,
        stats.bytes_allocated as f64 / N as f64
    );
    Ok(())
}

fn main() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut writer = Builder::create(dir.path(), 50_000_000)?;
    for i in 0..5000 {
        let d = Document {
            uid: i.to_string(),
            osm_id: i,
            osm_key: "amenity".into(),
            osm_value: "cafe".into(),
            osm_type: "N".into(),
            layer: "other".into(),
            country_code: "ro".into(),
            names: [("name".into(), format!("Cafe Test {i}"))].into(),
            categories: vec!["osm.amenity.cafe".into()],
            lon: 24. + (i % 100) as f64 / 100.,
            lat: 46. + (i / 100) as f64 / 100.,
            importance: 0.01 + (i % 73) as f64 * 0.001,
            ..Document::default()
        };
        writer.add(&d)?;
    }
    writer.finish()?;
    let bytes = dir
        .path()
        .read_dir()
        .map_err(|e| e.to_string())?
        .try_fold(0u64, |acc, file| file?.metadata().map(|m| acc + m.len()))
        .map_err(|e| e.to_string())?;
    println!("Synthetic database, 5000 documents, {bytes} bytes on disk");
    let idx = Index::open(dir.path())?;
    let config = query::Config::default();
    println!("Average per call over {N} iterations, excluding build, open and warmup");
    println!("case          path          alloc   realloc   bytes_alloc");
    for (case, mode, raw) in [
        ("autocomplete", Mode::Forward, "q=ca&limit=10"),
        ("exact", Mode::Forward, "q=Cafe+Test+1983&limit=10"),
        ("typo", Mode::Forward, "q=cfae&limit=10"),
        (
            "reverse",
            Mode::Reverse,
            "lat=46.1&lon=24.2&radius=3&limit=10",
        ),
        ("miss", Mode::Forward, "q=zzzzzz&limit=10"),
    ] {
        let q = query::parse(mode, raw, None, &config)?;
        let results = idx.search(&q)?;
        assert_eq!(
            results.len(),
            match case {
                "miss" => 0,
                "exact" => 1,
                _ => 10,
            }
        );
        measure(case, "index", || idx.search(black_box(&q)))?;
        measure(case, "geojson", || {
            let q = query::parse(mode, black_box(raw), None, &config)?;
            let docs = idx.search(&q)?;
            let out = songbird_places::output::collection(&q, docs);
            serde_json::to_vec(&out).map_err(|e| e.to_string())
        })?;
        measure(case, "stream", || {
            let q = query::parse(mode, black_box(raw), None, &config)?;
            let docs = idx.search(&q)?;
            songbird_places::output::collection_bytes(&q, docs)
        })?;
    }
    Ok(())
}
