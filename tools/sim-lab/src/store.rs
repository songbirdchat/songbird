//! What the lab keeps: its jobs, with what each part gave, and the bundles of what failed. One
//! file is the truth; it is replaced whole, so a crash leaves the old one or the new one.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use songbird_sim::bundle::Build;
use songbird_sim::campaign::{Cover, Summary};
use songbird_sim_checks::Tally;

/// This file's version. A new one comes with a step in [`Store::open`].
const VERSION: u32 = 2;
/// Seeds in one part.
pub(crate) const PART: u64 = 100;
/// Tries of a part before its job counts as broken.
const TRIES: u32 = 3;
/// Finished jobs kept.
const KEEP: usize = 60;
/// Failures of one job kept as bundles.
pub(crate) const MOST_BUNDLES: usize = 40;
/// Largest job.
pub(crate) const MOST_SEEDS: u64 = 1_000_000;
/// Jobs waiting at once.
const MOST_WAITING: usize = 50;

/// What to run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    /// The first seed.
    pub first: u64,
    /// How many.
    pub seeds: u64,
    /// Commands in each run.
    pub steps: u64,
    /// A mistake to plant.
    #[serde(default)]
    pub plant: Option<String>,
}

/// Where a job stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Waits for a worker, or has parts left.
    Queued,
    /// Someone works on it.
    Running,
    /// Nobody may take a part of it.
    Paused,
    /// Every part is in.
    Done,
    /// Stopped by the operator: what is in stays.
    Cancelled,
    /// A part broke the runner itself, more than once.
    Broken,
}

/// A failure found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    /// Its seed.
    pub seed: u64,
    /// The rule it breaks first.
    pub property: String,
    /// In the checker's words.
    pub because: String,
    /// There is a bundle.
    pub bundle: bool,
    /// There is a smaller one.
    pub reduced: bool,
}

/// A job.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    /// Its number.
    pub id: u64,
    /// What it runs.
    pub order: Order,
    /// Where it stands.
    pub state: State,
    /// What runs it.
    pub build: Build,
    /// Unix seconds.
    pub created: u64,
    /// Unix seconds.
    pub ended: Option<u64>,
    /// Parts in, by number: their trace digests.
    pub parts: BTreeMap<u64, String>,
    /// Failed tries of parts.
    pub tries: BTreeMap<u64, u32>,
    /// Counts so far.
    pub counts: Counts,
    /// What was reached so far.
    pub cover: Cover,
    /// How often each rule was tested.
    pub checks: Vec<Tally>,
    /// What failed.
    pub failures: Vec<Failure>,
}

/// Counts of a job.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(missing_docs, reason = "the names say it")]
pub struct Counts {
    pub ran: u64,
    pub passed: u64,
    pub failed: u64,
    pub known: u64,
    pub inconclusive: u64,
    pub other: u64,
    pub one_left_faulty: u64,
    pub events: u64,
    pub virtual_ms: u64,
    pub busy_ms: u64,
}

impl Job {
    /// Parts in all.
    #[must_use]
    pub const fn of(&self) -> u64 {
        self.order.seeds.div_ceil(PART)
    }
    /// The seeds of a part: the first, and how many.
    #[must_use]
    pub fn part(&self, n: u64) -> (u64, u64) {
        let from = n * PART;
        (
            self.order.first.wrapping_add(from),
            PART.min(self.order.seeds - from),
        )
    }
    const fn over(&self) -> bool {
        matches!(self.state, State::Done | State::Cancelled | State::Broken)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    version: u32,
    next: u64,
    jobs: Vec<Job>,
}

/// The lab's memory.
#[derive(Debug)]
pub struct Store {
    dir: PathBuf,
    saved: Saved,
    /// Parts someone works on now: (job, part). Not kept: after a restart nobody does.
    leased: Vec<(u64, u64)>,
}

/// Seconds since 1970.
#[must_use]
pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Writes a file whole or not at all.
///
/// # Errors
/// The disk's.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("new");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    std::fs::rename(&tmp, path)
}

impl Store {
    /// Opens the lab in `dir`. Work that was under way is waiting again.
    ///
    /// # Errors
    /// The file can't be read, or is of a later version.
    pub fn open(dir: &Path) -> Result<Self, String> {
        let path = dir.join("lab.json");
        let mut saved = match std::fs::read(&path) {
            Ok(b) => {
                let mut v: serde_json::Value =
                    serde_json::from_slice(&b).map_err(|e| format!("{}: {e}", path.display()))?;
                match v["version"].as_u64() {
                    Some(1) => {
                        // Version 1 had no tries.
                        for j in v["jobs"].as_array_mut().into_iter().flatten() {
                            j["tries"] = serde_json::json!({});
                        }
                    }
                    Some(x) if x == u64::from(VERSION) => {}
                    x => {
                        return Err(format!(
                            "{}: version {x:?}, and this lab knows {VERSION}",
                            path.display()
                        ));
                    }
                }
                serde_json::from_value(v).map_err(|e| format!("{}: {e}", path.display()))?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Saved {
                next: 1,
                ..Saved::default()
            },
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        saved.version = VERSION;
        for j in &mut saved.jobs {
            if j.state == State::Running {
                j.state = State::Queued;
            }
        }
        let s = Self {
            dir: dir.into(),
            saved,
            leased: Vec::new(),
        };
        s.save()?;
        Ok(s)
    }

    fn save(&self) -> Result<(), String> {
        let b = serde_json::to_vec(&self.saved).map_err(|e| e.to_string())?;
        replace(&self.dir.join("lab.json"), &b).map_err(|e| format!("the lab's file: {e}"))
    }

    /// One line in the record of what operators did.
    pub fn note(&self, what: &str) {
        let line = format!("{} {what}\n", now());
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("audit.log"));
        if let Err(e) = file.and_then(|mut f| f.write_all(line.as_bytes())) {
            eprintln!("audit.log: {e}");
        }
    }

    /// Every job, the newest first.
    pub fn jobs(&self) -> impl Iterator<Item = &Job> {
        self.saved.jobs.iter().rev()
    }
    /// A job.
    #[must_use]
    pub fn job(&self, id: u64) -> Option<&Job> {
        self.saved.jobs.iter().find(|j| j.id == id)
    }
    fn at(&mut self, id: u64) -> Result<&mut Job, String> {
        self.saved
            .jobs
            .iter_mut()
            .find(|j| j.id == id)
            .ok_or_else(|| format!("no job {id}"))
    }
    /// Where a job's files are.
    #[must_use]
    pub fn folder(&self, id: u64) -> PathBuf {
        self.dir.join("jobs").join(id.to_string())
    }

    /// Where the bundle of a failure is, or its smaller one. Only for a failure the lab has: the path
    /// is made of what the lab wrote down, not of what was asked for.
    #[must_use]
    pub fn kept(&self, id: u64, seed: u64, small: bool) -> Option<PathBuf> {
        let job = self.job(id)?;
        let seed = job.failures.iter().find(|f| f.seed == seed)?.seed;
        let end = if small { "min.sbr" } else { "sbr" };
        Some(self.folder(job.id).join(format!("{seed}.{end}")))
    }

    /// Takes an order. The same order for the same source gives the job that has it already.
    ///
    /// # Errors
    /// The order is out of bounds, or too many wait.
    pub fn add(&mut self, order: Order, build: &Build) -> Result<(u64, bool), String> {
        if order.seeds == 0 || order.seeds > MOST_SEEDS {
            return Err(format!("between 1 and {MOST_SEEDS} seeds"));
        }
        if order.steps == 0 || order.steps > 400 {
            return Err("between 1 and 400 commands in a run".into());
        }
        if order
            .first
            .checked_add(order.seeds)
            .is_none_or(|x| x > 1 << 53)
        {
            return Err("those seeds are too large".into());
        }
        if let Some(p) = &order.plant
            && songbird_sim::defect(p).is_none()
        {
            return Err("there is no such mistake to plant".into());
        }
        let same = |j: &&Job| {
            j.order == order
                && j.build == *build
                && !build.modified
                && !matches!(j.state, State::Cancelled | State::Broken)
        };
        if let Some(j) = self.saved.jobs.iter().find(same) {
            return Ok((j.id, false));
        }
        if self.saved.jobs.iter().filter(|j| !j.over()).count() >= MOST_WAITING {
            return Err("too many jobs are waiting".into());
        }
        let id = self.saved.next;
        self.saved.next += 1;
        self.saved.jobs.push(Job {
            id,
            order,
            state: State::Queued,
            build: build.clone(),
            created: now(),
            ended: None,
            parts: BTreeMap::new(),
            tries: BTreeMap::new(),
            counts: Counts::default(),
            cover: Cover::default(),
            checks: Vec::new(),
            failures: Vec::new(),
        });
        self.trim();
        self.save()?;
        Ok((id, true))
    }

    /// Old finished jobs go, with their files.
    fn trim(&mut self) {
        let over: Vec<u64> = self
            .saved
            .jobs
            .iter()
            .filter(|j| j.over())
            .map(|j| j.id)
            .collect();
        for id in over.iter().take(over.len().saturating_sub(KEEP)) {
            self.saved.jobs.retain(|j| j.id != *id);
            // Only folders this lab made, by number.
            if let Err(e) = std::fs::remove_dir_all(self.folder(*id))
                && e.kind() != std::io::ErrorKind::NotFound
            {
                eprintln!("job {id}: {e}");
            }
        }
    }

    /// The next part nobody has, from the job that has waited longest.
    pub fn take(&mut self) -> Option<(Job, u64)> {
        for j in &mut self.saved.jobs {
            if !matches!(j.state, State::Queued | State::Running) {
                continue;
            }
            let free = (0..j.of())
                .find(|p| !j.parts.contains_key(p) && !self.leased.contains(&(j.id, *p)));
            if let Some(p) = free {
                j.state = State::Running;
                self.leased.push((j.id, p));
                return Some((j.clone(), p));
            }
        }
        None
    }

    /// Puts a part's result in. One that comes after its job was cancelled is dropped.
    ///
    /// # Errors
    /// The disk's.
    pub fn give(
        &mut self,
        id: u64,
        part: u64,
        got: Result<(Summary, Cover, Vec<Failure>), String>,
    ) -> Result<(), String> {
        self.leased.retain(|l| *l != (id, part));
        let idle = !self.leased.iter().any(|(j, _)| *j == id);
        let Ok(j) = self.at(id) else {
            return Ok(());
        };
        if j.over() || j.parts.contains_key(&part) {
            return Ok(());
        }
        match got {
            Err(why) => {
                let n = j.tries.entry(part).or_default();
                *n += 1;
                eprintln!("job {id}, part {part}, try {n}: {why}");
                if *n >= TRIES {
                    j.state = State::Broken;
                    j.ended = Some(now());
                }
            }
            Ok((s, cover, failures)) => {
                let c = &mut j.counts;
                c.ran += s.ran;
                c.passed += s.passed;
                c.failed += s.failed;
                c.known += s.known.values().sum::<u64>();
                c.inconclusive += s.inconclusive;
                c.other += s.other;
                c.one_left_faulty += s.one_left_faulty;
                c.events += s.events;
                c.virtual_ms += s.virtual_ms;
                c.busy_ms += s.wall_ms;
                if j.checks.is_empty() {
                    j.checks = s.checks;
                } else {
                    for (a, b) in j.checks.iter_mut().zip(&s.checks) {
                        a.checked += b.checked;
                        a.broken += b.broken;
                    }
                }
                j.cover.add(cover);
                j.failures.extend(failures);
                j.failures.sort_by_key(|f| f.seed);
                j.parts.insert(part, s.digest);
                if u64::try_from(j.parts.len()).is_ok_and(|n| n == j.of()) {
                    j.state = State::Done;
                    j.ended = Some(now());
                } else if idle && j.state == State::Running {
                    j.state = State::Queued;
                }
            }
        }
        self.save()
    }

    /// Changes where a job stands.
    ///
    /// # Errors
    /// It can't go there from where it is.
    pub fn set(&mut self, id: u64, to: State) -> Result<(), String> {
        let j = self.at(id)?;
        let ok = match to {
            State::Paused => matches!(j.state, State::Queued | State::Running),
            State::Queued => j.state == State::Paused,
            State::Cancelled => !j.over(),
            _ => false,
        };
        if !ok {
            return Err("that job is somewhere else by now".into());
        }
        j.state = to;
        if to == State::Cancelled {
            j.ended = Some(now());
        }
        self.save()
    }
    /// Pauses everything.
    ///
    /// # Errors
    /// The disk's.
    pub fn stop(&mut self) -> Result<(), String> {
        for j in &mut self.saved.jobs {
            if matches!(j.state, State::Queued | State::Running) {
                j.state = State::Paused;
            }
        }
        self.save()
    }
    /// Whether results of this job are still wanted.
    #[must_use]
    pub fn wanted(&self, id: u64) -> bool {
        self.job(id).is_some_and(|j| !j.over())
    }
    /// Notes that a failure has a smaller bundle now.
    ///
    /// # Errors
    /// No such failure, or the disk's.
    pub fn reduced(&mut self, id: u64, seed: u64) -> Result<(), String> {
        let f = self
            .at(id)?
            .failures
            .iter_mut()
            .find(|f| f.seed == seed)
            .ok_or("no such failure")?;
        f.reduced = true;
        self.save()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    fn build() -> Build {
        Build {
            engine: 1,
            revision: "r".into(),
            modified: false,
            rustc: "x".into(),
        }
    }
    fn order(seeds: u64) -> Order {
        Order {
            first: 1,
            seeds,
            steps: 20,
            plant: None,
        }
    }
    fn part() -> (Summary, Cover, Vec<Failure>) {
        (
            Summary {
                ran: PART,
                passed: PART,
                ..Summary::default()
            },
            Cover::default(),
            Vec::new(),
        )
    }

    #[test]
    fn a_restart_goes_on_where_it_was_and_the_same_order_runs_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(dir.path()).unwrap();
        let (id, new) = s.add(order(250), &build()).unwrap();
        assert!(new);
        assert_eq!(s.add(order(250), &build()).unwrap(), (id, false));
        let (_, a) = s.take().unwrap();
        let (_, b) = s.take().unwrap();
        assert_ne!(a, b);
        s.give(id, a, Ok(part())).unwrap();
        drop(s);
        // The part that was under way is free again, and the one that was in stays in.
        let mut s = Store::open(dir.path()).unwrap();
        assert_eq!(s.job(id).unwrap().state, State::Queued);
        let left: Vec<u64> = std::iter::from_fn(|| s.take().map(|(_, p)| p)).collect();
        assert_eq!(left, [1, 2]);
        for p in left {
            s.give(id, p, Ok(part())).unwrap();
        }
        assert_eq!(s.job(id).unwrap().state, State::Done);
        assert_eq!(s.job(id).unwrap().counts.ran, 300);
    }

    #[test]
    fn only_a_failure_the_lab_has_leads_to_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(dir.path()).unwrap();
        let (id, _) = s.add(order(100), &build()).unwrap();
        let (_, p) = s.take().unwrap();
        let (sum, cover, _) = part();
        let failure = Failure {
            seed: 7,
            property: "one-copy".into(),
            because: "x".into(),
            bundle: true,
            reduced: false,
        };
        s.give(id, p, Ok((sum, cover, vec![failure]))).unwrap();
        let at = |small| s.kept(id, 7, small);
        assert_eq!(at(false), Some(s.folder(id).join("7.sbr")));
        assert_eq!(at(true), Some(s.folder(id).join("7.min.sbr")));
        assert_eq!(s.kept(id, 8, false), None, "no such seed");
        assert_eq!(s.kept(id + 1, 7, false), None, "no such job");
    }

    #[test]
    fn pause_cancel_and_a_part_that_keeps_breaking() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(dir.path()).unwrap();
        let (id, _) = s.add(order(500), &build()).unwrap();
        let (_, p) = s.take().unwrap();
        s.set(id, State::Paused).unwrap();
        assert!(s.take().is_none());
        s.give(id, p, Ok(part())).unwrap();
        assert_eq!(
            s.job(id).unwrap().counts.ran,
            100,
            "what was under way counts"
        );
        s.set(id, State::Queued).unwrap();
        for _ in 0..TRIES {
            let (_, p) = s.take().unwrap();
            assert_eq!(p, 1);
            s.give(id, p, Err("boom".into())).unwrap();
        }
        assert_eq!(s.job(id).unwrap().state, State::Broken);
        assert!(s.set(id, State::Queued).is_err());
        let (other, _) = s.add(order(100), &build()).unwrap();
        s.set(other, State::Cancelled).unwrap();
        assert!(!s.wanted(other) && s.take().is_none());
    }

    #[test]
    fn an_order_out_of_bounds_is_refused_and_a_later_file_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(dir.path()).unwrap();
        for bad in [
            order(0),
            order(MOST_SEEDS + 1),
            Order {
                steps: 0,
                ..order(1)
            },
            Order {
                first: u64::MAX,
                ..order(1)
            },
            Order {
                plant: Some("rm -rf".into()),
                ..order(1)
            },
        ] {
            assert!(s.add(bad, &build()).is_err());
        }
        std::fs::write(
            dir.path().join("lab.json"),
            r#"{"version":9,"next":1,"jobs":[]}"#,
        )
        .unwrap();
        assert!(Store::open(dir.path()).is_err());
    }
}
