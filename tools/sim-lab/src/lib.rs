//! The simulator's private lab. It runs campaigns of the deterministic engine in this process,
//! and nothing else: there is no way to name a program, an address or a file from outside.
//!
//! It listens on the loopback only. Every request needs the key printed at the start, a `Host`
//! that is this address, and, when it changes something, an `Origin` that is this page.
#![forbid(unsafe_code)]
#![allow(
    clippy::indexing_slicing,
    reason = "a missing field of a JSON value reads as null; pairs are indexed by 0 and 1"
)]
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a developer tool: output is its interface"
)]

mod store;

use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path as Part, Request, State as Shared};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use songbird_sim::bundle::{Build, Bundle, here};
use songbird_sim::{campaign, defect, play, reduce, workload};
use songbird_sim_core::{Kind, Scenario};
use store::{Failure, Job, MOST_BUNDLES, replace};
pub use store::{Order, State, Store};

const PAGE: &str = include_str!("lab.html");
const SCRIPT: &str = include_str!("lab.js");

/// The running lab.
pub struct Lab {
    store: Mutex<Store>,
    key: String,
    hosts: [String; 2],
    build: Build,
    workers: usize,
    over: AtomicBool,
}
type At = Shared<Arc<Lab>>;
type Answer = Result<Response, Response>;

fn no(code: StatusCode, why: impl Into<String>) -> Response {
    let mut r = json(&serde_json::json!({ "error": why.into() }));
    *r.status_mut() = code;
    r
}
fn bad(why: impl Into<String>) -> Response {
    no(StatusCode::BAD_REQUEST, why)
}
fn json(v: &serde_json::Value) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], v.to_string()).into_response()
}

impl std::fmt::Debug for Lab {
    /// Without the key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lab")
            .field("hosts", &self.hosts)
            .finish_non_exhaustive()
    }
}

impl Lab {
    /// A lab in `dir`, to be reached at `at`.
    ///
    /// # Errors
    /// Its files can't be read, or there is no randomness for a key.
    pub fn open(at: SocketAddr, dir: &Path, workers: usize) -> Result<Self, String> {
        let mut raw = [0u8; 24];
        getrandom::fill(&mut raw).map_err(|e| e.to_string())?;
        Ok(Self {
            store: Mutex::new(Store::open(dir)?),
            key: raw
                .iter()
                .fold(String::new(), |k, b| k + &format!("{b:02x}")),
            hosts: [at.to_string(), format!("localhost:{}", at.port())],
            build: here(),
            workers,
            over: AtomicBool::new(false),
        })
    }
    /// The key every request needs.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }
    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One worker: parts of jobs until the lab closes.
    fn work(&self) {
        while !self.over.load(Ordering::Relaxed) {
            let next = self.store().take();
            let Some((job, part)) = next else {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            };
            let got =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.part(&job, part)))
                    .unwrap_or_else(|_| Err("the runner itself broke".into()));
            if let Err(e) = self.store().give(job.id, part, got) {
                eprintln!("job {}: {e}", job.id);
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }

    fn part(
        &self,
        job: &Job,
        part: u64,
    ) -> Result<(campaign::Summary, campaign::Cover, Vec<Failure>), String> {
        let (first, seeds) = job.part(part);
        let planted = job.order.plant.as_deref().and_then(defect);
        let (sum, cover) = campaign::part(first, seeds, 1, job.order.steps, planted, &[]);
        let (folder, room, wanted) = {
            let s = self.store();
            let have = s.job(job.id).map_or(0, |j| j.failures.len());
            (
                s.folder(job.id),
                MOST_BUNDLES.saturating_sub(have),
                s.wanted(job.id),
            )
        };
        let mut failures = Vec::new();
        for (i, (seed, because)) in sum.failures.iter().enumerate() {
            let keep = wanted && i < room;
            if keep {
                let s = campaign::seed_scenario(*seed, job.order.steps);
                let (r, _) = play(&s, planted);
                let b = Bundle::new(job.build.clone(), s, r, job.order.plant.clone(), None);
                let text = serde_json::to_vec(&b).map_err(|e| e.to_string())?;
                replace(&folder.join(format!("{seed}.sbr")), &text).map_err(|e| e.to_string())?;
            }
            failures.push(Failure {
                seed: *seed,
                property: because
                    .split_once(": expected")
                    .map_or(because.as_str(), |(p, _)| p)
                    .to_owned(),
                because: because.clone(),
                bundle: keep,
                reduced: false,
            });
        }
        Ok((sum, cover, failures))
    }

    fn bundle(&self, job: u64, seed: u64, small: bool) -> Result<Bundle, Response> {
        let text = self
            .store()
            .kept(job, seed, small)
            .and_then(|path| std::fs::read_to_string(path).ok())
            .ok_or_else(|| no(StatusCode::NOT_FOUND, "there is no bundle for that"))?;
        Bundle::parse(&text).map_err(bad)
    }
}

/// Only this machine's own page, with the key.
async fn guard(Shared(lab): At, headers: HeaderMap, request: Request, next: Next) -> Response {
    let ours = |h: &HeaderValue, scheme: &str| {
        h.to_str()
            .is_ok_and(|v| lab.hosts.iter().any(|x| v == format!("{scheme}{x}")))
    };
    if !headers.get(header::HOST).is_some_and(|h| ours(h, "")) {
        return no(StatusCode::MISDIRECTED_REQUEST, "not this address");
    }
    if request.uri().path().starts_with("/api/") {
        let given = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        // The key is random and new at each start; its length is no secret.
        let same = given.is_some_and(|g| {
            g.len() == lab.key.len()
                && g.bytes()
                    .zip(lab.key.bytes())
                    .fold(0, |n, (a, b)| n | (a ^ b))
                    == 0
        });
        if !same {
            return no(
                StatusCode::UNAUTHORIZED,
                "the key is wrong: open the address the lab printed",
            );
        }
        if request.method() != axum::http::Method::GET
            && !headers
                .get(header::ORIGIN)
                .is_some_and(|h| ours(h, "http://"))
        {
            return no(StatusCode::FORBIDDEN, "only the lab's own page may do that");
        }
    }
    let mut r = next.run(request).await;
    let h = r.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"));
    r
}

/// Everything a client can ask, behind the guard.
pub fn routes(lab: Arc<Lab>) -> Router {
    Router::new()
        .route(
            "/",
            get(async || ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], PAGE)),
        )
        .route(
            "/lab.js",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    SCRIPT,
                )
            }),
        )
        .route("/api/state", get(state))
        .route("/api/jobs", post(add))
        .route("/api/jobs/{id}/{what}", post(change))
        .route("/api/stop", post(stop))
        .route("/api/failures/{job}/{seed}/{which}", get(failure))
        .route("/api/failures/{job}/{seed}/reduce", post(smaller))
        .route("/api/compare", post(compare))
        .route("/api/export/{job}", get(review).post(export))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(axum::middleware::from_fn_with_state(lab.clone(), guard))
        .with_state(lab)
}

async fn state(Shared(lab): At) -> Response {
    let s = lab.store();
    let jobs: Vec<_> = s.jobs().map(|j| {
        let mut v = serde_json::to_value(j).unwrap_or_default();
        v["parts"] = j.parts.len().into();
        v["of"] = j.of().into();
        v["cover"] = serde_json::json!({ "kinds": j.cover.kinds.len(), "transitions": j.cover.transitions.len(), "faults": j.cover.faults.len(), "pairs": j.cover.pairs.len(),
            "missed": Kind::ALL.iter().map(|k| k.wire()).filter(|k| !j.cover.kinds.contains(*k)).collect::<Vec<_>>() });
        v
    }).collect();
    json(&serde_json::json!({
        "build": lab.build, "workers": lab.workers, "jobs": jobs,
        "kinds": Kind::ALL.len(), "faults": workload::FAULTS.len(),
        "mistakes": songbird_sim::DEFECTS,
    }))
}

fn read<T: for<'a> Deserialize<'a>>(body: &Bytes) -> Result<T, Response> {
    serde_json::from_slice(body).map_err(|e| bad(e.to_string()))
}

async fn add(Shared(lab): At, body: Bytes) -> Answer {
    let order: Order = read(&body)?;
    let said = format!("order {} seeds from {}", order.seeds, order.first);
    let mut s = lab.store();
    let (id, new) = s.add(order, &lab.build).map_err(bad)?;
    s.note(&format!(
        "{said}: job {id}{}",
        if new { "" } else { ", already there" }
    ));
    Ok(json(&serde_json::json!({ "id": id, "new": new })))
}

async fn change(Shared(lab): At, Part((id, what)): Part<(u64, String)>) -> Answer {
    let to = match what.as_str() {
        "pause" => State::Paused,
        "resume" => State::Queued,
        "cancel" => State::Cancelled,
        _ => return Err(bad("pause, resume or cancel")),
    };
    let mut s = lab.store();
    s.set(id, to).map_err(bad)?;
    s.note(&format!("{what} job {id}"));
    Ok(json(&serde_json::json!({})))
}

async fn stop(Shared(lab): At) -> Answer {
    let mut s = lab.store();
    s.stop().map_err(bad)?;
    s.note("stop everything");
    Ok(json(&serde_json::json!({})))
}

/// Runs something that takes a while beside the server's own threads.
async fn aside<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Response> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| no(StatusCode::INTERNAL_SERVER_ERROR, "that broke the runner"))
}

async fn failure(Shared(lab): At, Part((job, seed, which)): Part<(u64, u64, String)>) -> Answer {
    let b = lab.bundle(job, seed, which == "reduced")?;
    aside(move || {
        let (r, run) = play(&b.scenario, b.planted.as_deref().and_then(defect));
        json(&serde_json::json!({
            "scenario": b.scenario, "planted": b.planted, "build": b.build, "report": r.report, "digest": r.digest,
            "same": r == b.result, "original": b.original.map(|o| o.actions.len()),
            "events": run.map(|x| x.engine().events().to_vec()).unwrap_or_default(),
        }))
    }).await
}

async fn smaller(Shared(lab): At, Part((job, seed)): Part<(u64, u64)>) -> Answer {
    let b = lab.bundle(job, seed, false)?;
    let made = aside(move || {
        let planted = b.planted.as_deref().and_then(defect);
        let small = reduce::reduce(&b.scenario, planted)?;
        let (r, _) = play(&small.scenario, planted);
        Some((
            Bundle::new(b.build, small.scenario, r, b.planted, Some(b.scenario)),
            small.tries,
        ))
    })
    .await?;
    let (b, tries) = made.ok_or_else(|| bad("it doesn’t fail here any more"))?;
    let text = serde_json::to_vec(&b).map_err(|e| bad(e.to_string()))?;
    let mut s = lab.store();
    let path = s
        .kept(job, seed, true)
        .ok_or_else(|| no(StatusCode::NOT_FOUND, "no such failure"))?;
    replace(&path, &text).map_err(|e| bad(e.to_string()))?;
    s.reduced(job, seed).map_err(bad)?;
    s.note(&format!("reduce seed {seed} of job {job}"));
    Ok(json(
        &serde_json::json!({ "actions": b.scenario.actions.len(), "tries": tries }),
    ))
}

/// Two runs side by side, and the first event in which they differ.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Two {
    scenario: Scenario,
    #[serde(default)]
    seeds: [Option<String>; 2],
    #[serde(default)]
    plant: [Option<String>; 2],
}
async fn compare(body: Bytes) -> Answer {
    let two: Two = read(&body)?;
    // Through the parser again: it holds the bounds.
    let text = serde_json::to_string(&two.scenario).map_err(|e| bad(e.to_string()))?;
    let s = Scenario::parse(&text).map_err(|e| bad(e.to_string()))?;
    aside(move || {
        let mut sides = Vec::new();
        for i in 0..2 {
            let mut s = s.clone();
            if let Some(n) = &two.seeds[i] {
                s.seed.clone_from(n);
            }
            let (r, run) = play(&s, two.plant[i].as_deref().and_then(defect));
            sides.push((r, run.map(|x| x.engine().events().to_vec()).unwrap_or_default()));
        }
        let (a, b) = (&sides[0].1, &sides[1].1);
        let first = a.iter().zip(b).position(|(x, y)| x != y).or_else(|| (a.len() != b.len()).then(|| a.len().min(b.len())));
        json(&serde_json::json!({ "differ_at": first, "reports": [sides[0].0, sides[1].0], "events": [a, b] }))
    }).await
}

/// What would be published of a finished job, for the operator to read.
fn material(lab: &Lab, id: u64) -> Result<serde_json::Value, Response> {
    let s = lab.store();
    let j = s
        .job(id)
        .ok_or_else(|| no(StatusCode::NOT_FOUND, "no such job"))?;
    if j.state != State::Done {
        return Err(bad("only a finished job can be published"));
    }
    let c = &j.counts;
    let mut d = songbird_sim_core::rng::Digest::default();
    for x in j.parts.values() {
        d.add(x.as_bytes());
    }
    let missed: Vec<_> = Kind::ALL
        .iter()
        .map(|k| k.wire())
        .filter(|k| !j.cover.kinds.contains(*k))
        .collect();
    let threads = u64::try_from(lab.workers).unwrap_or(1);
    Ok(serde_json::json!({
        "format": 1, "build": j.build,
        "campaign": {
            "first_seed": j.order.first, "ran": c.ran, "passed": c.passed, "failed": c.failed, "inconclusive": c.inconclusive, "other": c.other,
            "one_left_faulty": c.one_left_faulty, "events": c.events, "virtual_hours": c.virtual_ms / 3_600_000,
            "seeds_per_s": c.ran.saturating_mul(1_000).saturating_mul(threads) / c.busy_ms.max(1), "jobs": threads,
            "kinds": [j.cover.kinds.len(), Kind::ALL.len()], "kinds_missed": missed, "transitions": j.cover.transitions.len(),
            "faults": [j.cover.faults.len(), workload::FAULTS.len()], "checks": j.checks, "digest": d.hex(),
        },
    }))
}
async fn review(Shared(lab): At, Part(id): Part<u64>) -> Answer {
    Ok(json(&material(&lab, id)?))
}
async fn export(Shared(lab): At, Part(id): Part<u64>) -> Answer {
    let v = material(&lab, id)?;
    let s = lab.store();
    // The number the lab gave the job, not the one that was asked for.
    let id = s
        .job(id)
        .ok_or_else(|| no(StatusCode::NOT_FOUND, "no such job"))?
        .id;
    let path = s.folder(id).join("evidence.json");
    replace(&path, v.to_string().as_bytes()).map_err(|e| bad(e.to_string()))?;
    s.note(&format!("reviewed job {id} for publication"));
    Ok(json(
        &serde_json::json!({ "next": format!("cargo xtask sim export --run {id} --public --date <today> --not-covered '<what it leaves out>'") }),
    ))
}

/// Runs the lab until it is interrupted.
///
/// # Errors
/// The address is taken, or its files can't be read.
pub fn serve(at: SocketAddr, dir: &Path, workers: usize) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async {
        let socket = tokio::net::TcpListener::bind(at).await.map_err(|e| format!("{at}: {e}"))?;
        let at = socket.local_addr().map_err(|e| e.to_string())?;
        let lab = Arc::new(Lab::open(at, dir, workers)?);
        println!("The lab is open at http://{at}/#{}\nAnyone with that address on this machine can use it. Ctrl-C closes it; its jobs go on at the next start.", lab.key());
        let hands: Vec<_> = (0..workers).map(|_| std::thread::spawn({ let lab = lab.clone(); move || lab.work() })).collect();
        let done = axum::serve(socket, routes(lab.clone())).with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        }).await;
        lab.over.store(true, Ordering::Relaxed);
        for h in hands {
            let _ = h.join();
        }
        done.map_err(|e| e.to_string())
    })
}
