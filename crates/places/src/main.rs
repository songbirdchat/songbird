//! Native commands accept Photon single-dash names and GNU long options.
use clap::{Args, Parser, Subcommand};
use serde::{Deserialize, Serialize};
use songbird_places::{
    Builder, Index,
    import::{Report, Settings, load},
    query::Config,
    server::{Options, serve_with_options},
};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{BufReader, Write},
    net::IpAddr,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tempfile::{Builder as Temp, NamedTempFile};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
#[command(
    version,
    about = "Songbird native Photon-compatible geocoder (experimental)"
)]
struct Cli {
    #[command(subcommand)]
    command: Action,
}
#[derive(Subcommand)]
enum Action {
    /// Build and publish a fresh generation from a Nominatim JSONL file or stdin.
    Import {
        #[command(flatten)]
        input: Input,
        #[arg(long, default_value = "de,en,fr,it", value_delimiter = ',')]
        languages: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        country_codes: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        extra_tags: Vec<String>,
        #[arg(long)]
        full_geometries: bool,
    },
    /// Apply full replacement groups or songbird:Delete records from JSONL.
    Update(Input),
    /// Open one consistent snapshot until the next process restart.
    Serve {
        #[arg(long, default_value = ".")]
        data_dir: PathBuf,
        #[arg(long, default_value = "127.0.0.1")]
        listen_ip: IpAddr,
        #[arg(long, default_value_t = 2322)]
        listen_port: u16,
        #[arg(long,default_value_t=50,value_parser=clap::value_parser!(u16).range(1..=100))]
        max_results: u16,
        #[arg(long,default_value_t=50,value_parser=clap::value_parser!(u16).range(1..=100))]
        max_reverse_results: u16,
        #[arg(long, default_value = "default")]
        default_language: String,
        #[arg(long)]
        metrics_enable: bool,
        #[arg(long,default_value_t=7,value_parser=clap::value_parser!(u64).range(1..=3600))]
        query_timeout: u64,
        #[arg(short='j',long,default_value_t=4,value_parser=clap::value_parser!(u16).range(1..=512))]
        jobs: u16,
    },
}
#[derive(Args)]
struct Input {
    #[arg(long, default_value = ".")]
    data_dir: PathBuf,
    #[arg(long)]
    import_file: PathBuf,
    /// Total Tantivy writer memory in MiB, at least 16 per thread.
    #[arg(long,default_value_t=128,value_parser=clap::value_parser!(u32).range(16..=4095))]
    memory_mib: u32,
    #[arg(short='j',long,default_value_t=1,value_parser=clap::value_parser!(u16).range(1..=64))]
    jobs: u16,
}
#[derive(Serialize, Deserialize)]
struct Metadata {
    settings: Settings,
    date: String,
}
fn current(root: &Path) -> Result<(PathBuf, Metadata)> {
    let name = fs::read_to_string(root.join("CURRENT"))?;
    if !name.starts_with("places-") || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err("invalid snapshot pointer".into());
    }
    let dir = root.join(name);
    let meta = serde_json::from_reader(File::open(dir.join("settings.json"))?)?;
    Ok((dir, meta))
}
fn ingest(
    input: &Input,
    writer: &mut Builder,
    settings: &Settings,
    update: bool,
) -> Result<Report> {
    const BLOCK: usize = 256 * 1024;
    let file = &input.import_file;
    let report = if file == Path::new("-") {
        load(
            BufReader::with_capacity(BLOCK, std::io::stdin().lock()),
            writer,
            settings,
            update,
        )?
    } else {
        load(
            BufReader::with_capacity(BLOCK, File::open(file)?),
            writer,
            settings,
            update,
        )?
    };
    Ok(report)
}
fn build(input: Input, options: Option<Settings>) -> Result<()> {
    let root = &input.data_dir;
    fs::create_dir_all(root)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("writer.lock"))?;
    lock.try_lock()?;
    let bytes = (input.memory_mib as usize)
        .checked_mul(1 << 20)
        .ok_or("memory budget overflow")?;
    let start = Instant::now();
    let report = if let Some(settings) = options {
        let stage = Temp::new().prefix("places-").tempdir_in(root)?;
        let mut writer = Builder::create_with_threads(stage.path(), bytes, input.jobs.into())?;
        let report = ingest(&input, &mut writer, &settings, false)?;
        if report.indexed == 0 {
            return Err("refusing to publish an empty import".into());
        }
        writer.finish()?;
        if Index::open(stage.path())?.len() != report.indexed {
            return Err("snapshot failed verification".into());
        }
        let mut meta = File::create(stage.path().join("settings.json"))?;
        serde_json::to_writer(
            &mut meta,
            &Metadata {
                settings,
                date: report.date.clone(),
            },
        )?;
        meta.sync_all()?;
        File::open(stage.path())?.sync_all()?;
        let mut pointer = NamedTempFile::new_in(root)?;
        let generation = stage
            .path()
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("invalid path")?;
        pointer.write_all(generation.as_bytes())?;
        pointer.as_file().sync_all()?;
        let _ = stage.keep();
        pointer.persist(root.join("CURRENT"))?;
        File::open(root)?.sync_all()?;
        report
    } else {
        let (dir, meta) = current(root)?;
        if input.jobs != 1 {
            return Err("updates require -j 1".into());
        }
        let mut writer = Builder::append(&dir, bytes)?;
        let report = ingest(&input, &mut writer, &meta.settings, true)?;
        writer.finish()?;
        report
    };
    let elapsed = start.elapsed().as_secs_f64();
    println!(
        "indexed={} deleted_groups={} bytes={} seconds={elapsed:.6} docs_per_second={:.0} MiB_per_second={:.2}",
        report.indexed,
        report.deleted,
        report.bytes,
        report.indexed as f64 / elapsed,
        report.bytes as f64 / 1048576. / elapsed
    );
    Ok(())
}
fn normalize(arg: OsString) -> OsString {
    if let Some(s) = arg.to_str()
        && matches!(
            s.split('=').next(),
            Some(
                "-data-dir"
                    | "-import-file"
                    | "-languages"
                    | "-country-codes"
                    | "-extra-tags"
                    | "-full-geometries"
                    | "-listen-ip"
                    | "-listen-port"
                    | "-max-results"
                    | "-max-reverse-results"
                    | "-default-language"
                    | "-metrics-enable"
                    | "-query-timeout"
            )
        )
    {
        return format!("-{s}").into();
    }
    arg
}
fn main() -> Result<()> {
    // Discard caller-controlled argv[0]. Only actual options need Photon spelling normalization.
    let flags = std::env::args_os().skip(1); // nosemgrep: rust.lang.security.args-os.args-os
    let program = std::iter::once(OsString::from("songbird-places"));
    let args = Cli::parse_from(program.chain(flags.map(normalize)));
    match args.command {
        Action::Import {
            input,
            languages,
            country_codes,
            extra_tags,
            full_geometries,
        } => build(
            input,
            Some(Settings {
                languages,
                countries: country_codes,
                extra_tags,
                geometries: full_geometries,
            }),
        ),
        Action::Update(input) => build(input, None),
        Action::Serve {
            data_dir,
            listen_ip,
            listen_port,
            max_results,
            max_reverse_results,
            default_language,
            metrics_enable,
            query_timeout,
            jobs,
        } => {
            let (dir, meta) = current(&data_dir)?;
            let config = Config {
                languages: meta.settings.languages,
                default_language,
                max_results: max_results.into(),
                max_reverse_results: max_reverse_results.into(),
                support_geometries: meta.settings.geometries,
            };
            let opts = Options {
                metrics: metrics_enable,
                import_date: meta.date,
                query_timeout: Duration::from_secs(query_timeout),
            };
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .max_blocking_threads(jobs.into())
                .build()?;
            rt.block_on(serve_with_options(
                Index::open(&dir)?,
                config,
                (listen_ip, listen_port).into(),
                jobs.into(),
                opts,
            ))?;
            Ok(())
        }
    }
}
