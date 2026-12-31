//! `cargo xtask sim …` (the xtask passes everything through).
#![forbid(unsafe_code)]
#![allow(
    clippy::indexing_slicing,
    reason = "a missing field of a JSON value reads as null"
)]
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a developer CLI: output is its interface"
)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use songbird_sim::bundle::{Bundle, MAX_BYTES, here as build};
use songbird_sim::export::{self, Evidence};
use songbird_sim::{Result as RunResult, campaign, defect, play, reduce};
use songbird_sim_checks::Outcome;
use songbird_sim_core::Scenario;
use songbird_sim_core::engine::Defect;

const SCENARIOS: &str = "tests/simulation/scenarios";
const KNOWN: &str = "tests/simulation/known-issues.json";

/// Runs Songbird's delivery simulator.
#[derive(Parser)]
#[command(name = "songbird-sim")]
struct Cli {
    #[command(subcommand)]
    what: What,
}

#[derive(Subcommand)]
enum What {
    /// Every scenario in the corpus, and the rehearsals that prove a mistake is caught.
    Verify {
        /// Write the results here, for the website's evidence page.
        #[arg(long)]
        evidence: Option<PathBuf>,
        /// Seeds of the short campaign.
        #[arg(long, default_value_t = 200)]
        seeds: u64,
    },
    /// One scenario.
    Run {
        /// Its name in the corpus, or a file.
        #[arg(long)]
        scenario: String,
        /// Another seed.
        #[arg(long)]
        seed: Option<u64>,
        /// Plant a deliberate mistake.
        #[arg(long)]
        plant: Option<String>,
        /// Print every event.
        #[arg(long)]
        trace: bool,
        /// Print JSON.
        #[arg(long)]
        json: bool,
        /// Write a bundle when it fails.
        #[arg(long)]
        bundle: Option<PathBuf>,
    },
    /// Random workloads over many seeds.
    Campaign {
        /// `pr` (1,000 seeds) or `nightly` (100,000).
        #[arg(long, default_value = "pr")]
        profile: String,
        /// Seeds, instead of the profile's.
        #[arg(long)]
        seeds: Option<u64>,
        /// The first seed.
        #[arg(long, default_value_t = 1)]
        first: u64,
        /// Threads.
        #[arg(long)]
        jobs: Option<usize>,
        /// Commands in each run.
        #[arg(long, default_value_t = 40)]
        steps: u64,
        /// Plant a deliberate mistake.
        #[arg(long)]
        plant: Option<String>,
        /// Where failures' bundles go.
        #[arg(long, default_value = "target/sim")]
        out: PathBuf,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Plays a bundle again and compares.
    Replay {
        /// The bundle.
        #[arg(long)]
        bundle: PathBuf,
    },
    /// Reduces a bundle's scenario.
    Minimize {
        /// The bundle.
        #[arg(long)]
        bundle: PathBuf,
        /// Where the smaller one goes (default: beside it, `.min.sbr`).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Puts what may be published of a run into one file, or checks a published one.
    Export {
        /// What `verify --evidence` wrote.
        #[arg(long, conflicts_with_all = ["run", "check"])]
        evidence: Option<PathBuf>,
        /// A finished campaign of the lab, by its number.
        #[arg(long, conflicts_with = "check")]
        run: Option<u64>,
        /// Say so: this is for everyone to read.
        #[arg(long)]
        public: bool,
        /// Results of the native suites: a list in the published format.
        #[arg(long)]
        native: Option<PathBuf>,
        /// The day it ran, `YYYY-MM-DD`; also its address, unless `--id` says another.
        #[arg(long, required_unless_present = "check")]
        date: Option<String>,
        /// Its address.
        #[arg(long)]
        id: Option<String>,
        /// The machine, in a few words.
        #[arg(long, default_value = "not recorded")]
        machine: String,
        /// Scenarios in which the native and browser builds agreed.
        #[arg(long)]
        same_in_browser: Option<u64>,
        /// Something this run doesn't cover. At least one.
        #[arg(long = "not-covered")]
        not_covered: Vec<String>,
        /// Where published runs are.
        #[arg(long, default_value = "apps/site/evidence")]
        out: PathBuf,
        /// Only check this published file.
        #[arg(long)]
        check: Option<PathBuf>,
    },
    /// Every corpus scenario's result as JSON lines, for comparing targets.
    Results,
}

type Res<T = ()> = Result<T, String>;

fn main() -> ExitCode {
    match run(Cli::parse().what) {
        Ok(true) => ExitCode::SUCCESS,
        // The run happened and did not pass.
        Ok(false) => ExitCode::from(1),
        // It could not happen.
        Err(e) => {
            eprintln!("songbird-sim: {e}");
            ExitCode::from(2)
        }
    }
}

fn read(path: &Path) -> Res<String> {
    let len = std::fs::metadata(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .len();
    if len > MAX_BYTES {
        return Err(format!("{} is too large", path.display()));
    }
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, text: &str) -> Res {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn load(name: &str) -> Res<Scenario> {
    let path = if name.contains('/') || Path::new(name).extension().is_some() {
        PathBuf::from(name)
    } else {
        Path::new(SCENARIOS).join(format!("{name}.json"))
    };
    Scenario::parse(&read(&path)?).map_err(|e| format!("{}: {e}", path.display()))
}

fn corpus() -> Res<Vec<Scenario>> {
    let mut names: Vec<PathBuf> = std::fs::read_dir(SCENARIOS)
        .map_err(|e| format!("{SCENARIOS}: {e}"))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    names.sort();
    if names.is_empty() {
        return Err(format!("no scenarios in {SCENARIOS}"));
    }
    names
        .iter()
        .map(|p| Scenario::parse(&read(p)?).map_err(|e| format!("{}: {e}", p.display())))
        .collect()
}

/// The properties with an open problem on record.
fn known() -> Res<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Issue {
        property: String,
    }
    let issues: Vec<Issue> =
        serde_json::from_str(&read(Path::new(KNOWN))?).map_err(|e| format!("{KNOWN}: {e}"))?;
    Ok(issues.into_iter().map(|i| i.property).collect())
}

fn plant(name: Option<&String>) -> Res<Option<Defect>> {
    name.map(|n| defect(n).ok_or_else(|| format!("no defect `{n}`")))
        .transpose()
}

fn line(r: &RunResult) {
    println!(
        "{:<13} {:<24} seed {:<8} {:>6} events {:>9} ms  {}  {}",
        format!("{:?}", r.report.outcome).to_lowercase(),
        r.scenario,
        r.seed,
        r.events,
        r.virtual_ms,
        r.digest.get(..12).unwrap_or(""),
        r.report.because,
    );
}

fn json(v: &impl serde::Serialize) -> Res<String> {
    serde_json::to_string_pretty(v).map_err(|e| e.to_string())
}

#[allow(
    clippy::too_many_lines,
    reason = "one arm per command, read top to bottom"
)]
fn run(what: What) -> Res<bool> {
    match what {
        What::Verify { evidence, seeds } => verify(evidence.as_deref(), seeds),
        What::Run {
            scenario,
            seed,
            plant: name,
            trace,
            json: as_json,
            bundle,
        } => {
            let mut s = load(&scenario)?;
            if let Some(n) = seed {
                s.seed = n.to_string();
            }
            let planted = plant(name.as_ref())?;
            let (r, run) = play(&s, planted);
            if trace && let Some(run) = &run {
                for e in run.engine().events() {
                    println!("{}", serde_json::to_string(e).map_err(|e| e.to_string())?);
                }
            }
            if as_json {
                println!("{}", json(&r)?);
            } else {
                line(&r);
                for f in &r.report.findings {
                    println!(
                        "  {} at event {:?}: expected {}, got {}",
                        f.invariant, f.event, f.expected, f.actual
                    );
                }
            }
            let passed = r.report.outcome == Outcome::Passed;
            if let Some(path) = bundle
                && !passed
            {
                write(&path, &json(&Bundle::new(build(), s, r, name, None))?)?;
                eprintln!("wrote {}", path.display());
            }
            Ok(passed)
        }
        What::Campaign {
            profile,
            seeds,
            first,
            jobs,
            steps,
            plant: name,
            out,
            json: as_json,
        } => {
            let seeds = match (seeds, profile.as_str()) {
                (Some(n), _) => n,
                (None, "pr") => 1_000,
                (None, "nightly") => 100_000,
                (None, p) => return Err(format!("no profile `{p}`")),
            };
            let planted = plant(name.as_ref())?;
            let jobs = jobs.unwrap_or_else(|| {
                std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
            });
            let sum = campaign::run(first, seeds, jobs, steps, planted, &known()?);
            if as_json {
                println!("{}", json(&sum)?);
            } else {
                print_campaign(&sum);
            }
            for (seed, _) in sum.failures.iter().take(3) {
                let s = campaign::seed_scenario(*seed, steps);
                let (r, _) = play(&s, planted);
                let path = out.join(format!("seed-{seed}.sbr"));
                write(
                    &path,
                    &json(&Bundle::new(build(), s, r, name.clone(), None))?,
                )?;
                eprintln!(
                    "wrote {0}; reduce it with: cargo xtask sim minimize --bundle {0}",
                    path.display()
                );
            }
            Ok(sum.failed == 0 && sum.other == 0 && sum.ran == seeds)
        }
        What::Replay { bundle } => {
            let b = Bundle::parse(&read(&bundle)?)?;
            let (r, _) = play(&b.scenario, plant(b.planted.as_ref())?);
            line(&r);
            let same = r == b.result;
            println!(
                "{}",
                if same {
                    "the same trace and the same judgement as recorded"
                } else {
                    "NOT what the bundle recorded"
                }
            );
            Ok(same)
        }
        What::Minimize { bundle, out } => {
            let b = Bundle::parse(&read(&bundle)?)?;
            let planted = plant(b.planted.as_ref())?;
            let Some(small) = reduce::reduce(&b.scenario, planted) else {
                return Err(
                    "the bundle's scenario doesn't fail here, so there is nothing to reduce".into(),
                );
            };
            println!(
                "{} actions to {}, still breaking {} ({} runs)",
                b.scenario.actions.len(),
                small.scenario.actions.len(),
                small.invariant,
                small.tries
            );
            for a in &small.scenario.actions {
                println!("  {}", serde_json::to_string(a).map_err(|e| e.to_string())?);
            }
            let (r, _) = play(&small.scenario, planted);
            let path = out.unwrap_or_else(|| bundle.with_extension("min.sbr"));
            let made = Bundle::new(build(), small.scenario, r, b.planted, Some(b.scenario));
            write(&path, &json(&made)?)?;
            eprintln!("wrote {}", path.display());
            Ok(true)
        }
        What::Export {
            evidence,
            run,
            public,
            native,
            date,
            id,
            machine,
            same_in_browser,
            not_covered,
            out,
            check,
        } => {
            if let Some(path) = check {
                let e = Evidence::parse(&read(&path)?)?;
                println!("{}: in order, digest {}", e.id, e.digest);
                return Ok(true);
            }
            if !public {
                return Err(
                    "say --public: the file is for everyone to read, so look it over first".into(),
                );
            }
            let from = match (evidence, run) {
                (Some(p), _) => p,
                (None, Some(n)) => Path::new("target/sim-lab/jobs")
                    .join(n.to_string())
                    .join("evidence.json"),
                (None, None) => return Err("say which run: --evidence or --run".into()),
            };
            let raw: serde_json::Value = serde_json::from_str(&read(&from)?)
                .map_err(|e| format!("{}: {e}", from.display()))?;
            let native = match native {
                Some(p) => {
                    serde_json::from_str(&read(&p)?).map_err(|e| format!("{}: {e}", p.display()))?
                }
                None => Vec::new(),
            };
            let date = date.unwrap_or_default();
            let e = published(
                &raw,
                native,
                id.unwrap_or_else(|| date.clone()),
                date,
                machine,
                same_in_browser,
                not_covered,
            )?
            .seal()?;
            let path = out.join(format!("{}.json", e.id));
            write(&path, &json(&e)?)?;
            println!("wrote {}: read it before you commit it", path.display());
            Ok(true)
        }
        What::Results => {
            for s in corpus()? {
                let (r, _) = play(&s, None);
                println!("{}", serde_json::to_string(&r).map_err(|e| e.to_string())?);
            }
            Ok(true)
        }
    }
}

/// Picks the published fields out of a run, one by one.
fn published(
    raw: &serde_json::Value,
    native: Vec<export::Native>,
    id: String,
    date: String,
    machine: String,
    same_in_browser: Option<u64>,
    not_covered: Vec<String>,
) -> Res<Evidence> {
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    let n = |v: &serde_json::Value| v.as_u64().unwrap_or(0);
    let all = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
    let pair = |v: &serde_json::Value| (n(&v[0]), n(&v[1]));
    let b = &raw["build"];
    let c = &raw["campaign"];
    Ok(Evidence {
        format: export::FORMAT,
        id,
        date,
        build: export::Build {
            revision: text(&b["revision"]),
            modified: b["modified"].as_bool().unwrap_or(true),
            engine: u32::try_from(n(&b["engine"])).map_err(|e| e.to_string())?,
            rustc: text(&b["rustc"]),
        },
        machine,
        scenarios: all(&raw["scenarios"])
            .iter()
            .map(|s| export::Scenario {
                id: text(&s["scenario"]),
                seed: text(&s["seed"]),
                outcome: text(&s["report"]["outcome"]),
                because: text(&s["report"]["because"]),
                events: n(&s["events"]),
                virtual_ms: n(&s["virtual_ms"]),
                trace: text(&s["digest"]),
            })
            .collect(),
        rehearsals: all(&raw["rehearsals"])
            .iter()
            .map(|r| export::Rehearsal {
                mistake: text(&r["mistake"]),
                scenario: text(&r["scenario"]),
                property: text(&r["property"]),
                caught: r["caught"].as_bool().unwrap_or(false),
            })
            .collect(),
        campaign: c.is_object().then(|| export::Campaign {
            first_seed: n(&c["first_seed"]),
            ran: n(&c["ran"]),
            passed: n(&c["passed"]),
            failed: n(&c["failed"]),
            inconclusive: n(&c["inconclusive"]),
            other: n(&c["other"]),
            one_left_faulty: n(&c["one_left_faulty"]),
            events: n(&c["events"]),
            virtual_hours: n(&c["virtual_hours"]),
            seeds_per_s: n(&c["seeds_per_s"]),
            threads: n(&c["jobs"]),
            kinds: pair(&c["kinds"]),
            kinds_missed: all(&c["kinds_missed"]).iter().map(text).collect(),
            transitions: n(&c["transitions"]),
            faults: pair(&c["faults"]),
            checks: all(&c["checks"])
                .iter()
                .map(|t| (text(&t["invariant"]), (n(&t["checked"]), n(&t["broken"]))))
                .collect(),
            digest: text(&c["digest"]),
        }),
        native,
        same_in_browser,
        not_covered,
        digest: String::new(),
    })
}

fn print_campaign(s: &campaign::Summary) {
    println!(
        "{} seeds from {}: {} passed, {} failed, {} inconclusive, {} other; one device left faulty in {}",
        s.ran, s.first_seed, s.passed, s.failed, s.inconclusive, s.other, s.one_left_faulty
    );
    for (property, n) in &s.known {
        println!(
            "KNOWN ISSUE {property}: {n} seeds failed on it (tests/simulation/known-issues.json)"
        );
    }
    println!(
        "{} ms on {} threads: {} seeds/s, {} events/s; {} virtual hours, {} events",
        s.wall_ms, s.jobs, s.seeds_per_s, s.events_per_s, s.virtual_hours, s.events
    );
    println!(
        "reached {}/{} kinds of event, {} transitions, {}/{} faults, {} pairs of faults",
        s.kinds.0, s.kinds.1, s.transitions, s.faults.0, s.faults.1, s.fault_pairs
    );
    if !s.kinds_missed.is_empty() {
        println!("never reached: {}", s.kinds_missed.join(", "));
    }
    for c in &s.checks {
        println!(
            "  {:<22} {:>9} checked {:>4} broken",
            c.invariant, c.checked, c.broken
        );
    }
    for (seed, why) in &s.failures {
        println!("  seed {seed}: {why}");
    }
    println!("digest {}", s.digest);
}

/// The rehearsals: a mistake, the scenario that meets it, and the property that must say so.
const REHEARSALS: [(&str, &str, &str); 12] = [
    ("shows-copies", "lost-ack-one-copy", "one-copy"),
    ("acks-before-saving", "out-of-order", "ack-saved"),
    ("replies-before-storing", "did-it-send", "store-first"),
    ("takes-old-lists", "lost-laptop", "only-listed-devices"),
    (
        "opens-altered-files",
        "a-damaged-photo",
        "only-whole-files-open",
    ),
    ("rings-whenever", "missed-call", "no-stale-ring"),
    (
        "keeps-old-rooms",
        "out-of-the-call",
        "media-only-in-the-room",
    ),
    ("trusts-silence", "a-month-away", "no-silent-gap"),
    (
        "forgets-addresses",
        "four-weeks-asleep",
        "closed-phone-woken",
    ),
    ("keys-come-after", "the-admin-leaves", "progress"),
    ("forgets-closing", "closed-too-soon", "closed-phone-woken"),
    (
        "waits-as-it-closes",
        "an-answer-lost-on-the-way-out",
        "closed-phone-woken",
    ),
];

fn verify(evidence: Option<&Path>, seeds: u64) -> Res<bool> {
    let mut ok = true;
    let mut results = Vec::new();
    println!("corpus:");
    for s in corpus()? {
        let (r, _) = play(&s, None);
        line(&r);
        ok &= r.report.outcome == Outcome::Passed;
        results.push(r);
    }
    println!("rehearsals (each must fail, and name its property):");
    let mut rehearsed = Vec::new();
    for (name, scenario, property) in REHEARSALS {
        let s = load(scenario)?;
        let (r, _) = play(&s, defect(name));
        let caught = r.report.outcome == Outcome::Failed
            && r.report.findings.iter().any(|f| f.invariant == property);
        println!(
            "{:<13} {name} in {scenario}: {}",
            if caught { "caught" } else { "MISSED" },
            r.report.because
        );
        ok &= caught;
        rehearsed.push(serde_json::json!({
            "mistake": name, "scenario": scenario, "property": property, "caught": caught,
        }));
    }
    println!("campaign:");
    let jobs = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let sum = campaign::run(1, seeds, jobs, 40, None, &known()?);
    print_campaign(&sum);
    ok &= sum.failed == 0 && sum.other == 0 && sum.ran == seeds;
    if let Some(path) = evidence {
        let v = serde_json::json!({
            "format": 1,
            "build": build(),
            "scenarios": results,
            "rehearsals": rehearsed,
            "campaign": sum,
        });
        write(path, &json(&v)?)?;
        println!("wrote {}", path.display());
    }
    println!(
        "{}",
        if ok {
            "verify: passed"
        } else {
            "verify: FAILED"
        }
    );
    Ok(ok)
}
