//! Build with cargo build --release --locked --example import_alloc.
//! On macOS use /usr/bin/time -l target/release/examples/import_alloc FILE.jsonl
//! for process peak RSS. On Linux use /usr/bin/time -v instead.
//! The counting allocator measures cumulative traffic, not resident memory.
use songbird_places::{
    Builder, Index,
    import::{Settings, load},
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::{alloc::System, fs::File, io::BufReader, time::Instant};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;
const MEMORY_BYTES: usize = 32 << 20;

#[derive(clap::Parser)]
struct Input {
    path: std::path::PathBuf,
}

fn main() -> Result<(), String> {
    let Input { path } = <Input as clap::Parser>::parse();
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let report = {
        let source =
            BufReader::with_capacity(64 << 10, File::open(path).map_err(|e| e.to_string())?);
        let mut writer = Builder::create(dir.path(), MEMORY_BYTES)?;
        let report = load(source, &mut writer, &Settings::default(), false)?;
        writer.finish()?;
        report
    };
    let elapsed = start.elapsed().as_secs_f64();
    let stats = region.change();
    if report.indexed == 0 || Index::open(dir.path())?.len() != report.indexed {
        return Err("empty or incomplete import".into());
    }
    let count = report.indexed as f64;
    println!(
        "writer_threads=1 budget_bytes={MEMORY_BYTES} input_bytes={} indexed={} elapsed_seconds={elapsed:.6} docs_per_second={:.0}",
        report.bytes,
        report.indexed,
        count / elapsed
    );
    println!(
        "allocations={} reallocations={} bytes_allocated={} bytes_deallocated={}",
        stats.allocations, stats.reallocations, stats.bytes_allocated, stats.bytes_deallocated
    );
    println!(
        "per_doc_allocations={:.2} per_doc_reallocations={:.2} per_doc_bytes={:.2}",
        stats.allocations as f64 / count,
        stats.reallocations as f64 / count,
        stats.bytes_allocated as f64 / count
    );
    Ok(())
}
