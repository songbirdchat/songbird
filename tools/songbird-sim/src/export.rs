//! What may be published of a test run. The published file is this type and nothing else: a field
//! that isn't here can't get out, and what is here is bounded and looked through before it is
//! written and again before it is shown.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use songbird_sim_core::rng::Digest;

/// This format's version.
pub const FORMAT: u32 = 1;
/// Largest published file.
pub const MAX_BYTES: usize = 512 * 1024;
const MOST: usize = 400;
const LONGEST: usize = 400;

/// A published run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    /// [`FORMAT`].
    pub format: u32,
    /// Its name in addresses: small letters, digits and dashes.
    pub id: String,
    /// The day it ran, `YYYY-MM-DD`.
    pub date: String,
    /// What was tested.
    pub build: Build,
    /// Where it ran, in a few words.
    pub machine: String,
    /// Scenarios of the simulator.
    #[serde(default)]
    pub scenarios: Vec<Scenario>,
    /// Mistakes planted to see whether the checker finds them.
    #[serde(default)]
    pub rehearsals: Vec<Rehearsal>,
    /// Random runs of the simulator.
    pub campaign: Option<Campaign>,
    /// Tests of the real programs.
    #[serde(default)]
    pub native: Vec<Native>,
    /// Native and browser builds of the engine gave the same bytes in this many scenarios.
    pub same_in_browser: Option<u64>,
    /// What this run doesn't cover.
    pub not_covered: Vec<String>,
    /// [`Digest`] of everything above.
    pub digest: String,
}

/// The source and compiler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    /// The Git revision.
    pub revision: String,
    /// There were changes on top of it.
    pub modified: bool,
    /// The engine's version.
    pub engine: u32,
    /// The compiler.
    pub rustc: String,
}

/// One scenario's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    /// Its name.
    pub id: String,
    /// Its seed.
    pub seed: String,
    /// `passed`, `failed`, …
    pub outcome: String,
    /// Why, in the checker's words.
    pub because: String,
    /// Events.
    pub events: u64,
    /// Virtual milliseconds.
    pub virtual_ms: u64,
    /// The trace's digest.
    pub trace: String,
}

/// One planted mistake.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rehearsal {
    /// The mistake.
    pub mistake: String,
    /// The scenario that meets it.
    pub scenario: String,
    /// The rule that has to notice.
    pub property: String,
    /// It did.
    pub caught: bool,
}

/// A campaign.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs, reason = "the names say it")]
pub struct Campaign {
    pub first_seed: u64,
    pub ran: u64,
    pub passed: u64,
    pub failed: u64,
    pub inconclusive: u64,
    pub other: u64,
    pub one_left_faulty: u64,
    pub events: u64,
    pub virtual_hours: u64,
    pub seeds_per_s: u64,
    pub threads: u64,
    pub kinds: (u64, u64),
    pub kinds_missed: Vec<String>,
    pub transitions: u64,
    pub faults: (u64, u64),
    pub checks: BTreeMap<String, (u64, u64)>,
    pub digest: String,
}

/// A suite over the real programs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Native {
    /// Its name.
    pub suite: String,
    /// What it exercises.
    pub covers: String,
    /// The command.
    pub command: String,
    /// Tests that passed.
    pub passed: u64,
    /// Tests that failed.
    pub failed: u64,
    /// Tests that didn't run.
    pub skipped: u64,
    /// What to know: why something failed or was left out.
    pub note: String,
}

fn name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// Things that have no business in a published text: addresses, paths of someone's machine,
/// long runs that could be a key.
fn leak(s: &str) -> Option<&'static str> {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '+' || c == '=';
    if s.contains('@') {
        return Some("an address");
    }
    if [
        "/home/", "/Users/", "/root/", "C:\\", "BEGIN ", "secret", "password", "token=",
    ]
    .iter()
    .any(|x| s.contains(x))
    {
        return Some("a path or a secret");
    }
    let dotted = s
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .any(|w| w.split('.').filter(|p| !p.is_empty()).count() == 4);
    if dotted {
        return Some("a network address");
    }
    s.split(|c| !word(c))
        .any(|w| w.len() > 48)
        .then_some("something that could be a key")
}

impl Evidence {
    fn sum(&self) -> String {
        let mut e = self.clone();
        e.digest.clear();
        Digest::of(&serde_json::to_vec(&e).unwrap_or_default())
    }

    /// Fills in the digest and checks the whole.
    ///
    /// # Errors
    /// What must not be published, or doesn't add up.
    pub fn seal(mut self) -> Result<Self, String> {
        self.format = FORMAT;
        self.digest = self.sum();
        self.check()?;
        Ok(self)
    }

    /// Reads a published file as strictly as it was written.
    ///
    /// # Errors
    /// What is wrong with it.
    pub fn parse(json: &str) -> Result<Self, String> {
        if json.len() > MAX_BYTES {
            return Err("it is too large".into());
        }
        let e: Self = serde_json::from_str(json).map_err(|e| e.to_string())?;
        e.check()?;
        Ok(e)
    }

    fn check(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!("format {} (this reads {FORMAT})", self.format));
        }
        if self.digest != self.sum() {
            return Err("its digest doesn't match: it was changed".into());
        }
        let small = |s: &str| {
            s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        if !name(&self.id) || !small(&self.id) {
            return Err(format!("`{}` can't be an address", self.id));
        }
        let day = self.date.len() == 10
            && self.date.bytes().enumerate().all(|(i, b)| {
                if i == 4 || i == 7 {
                    b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            });
        if !day {
            return Err(format!("`{}` is not a day", self.date));
        }
        let rev = &self.build.revision;
        if rev.len() != 40 || !rev.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("a published run names the revision it tested".into());
        }
        if [
            self.scenarios.len(),
            self.rehearsals.len(),
            self.native.len(),
            self.not_covered.len(),
        ]
        .iter()
        .any(|n| *n > MOST)
        {
            return Err("it lists too much".into());
        }
        if self.scenarios.is_empty() && self.campaign.is_none() && self.native.is_empty() {
            return Err("nothing ran".into());
        }
        if self.not_covered.is_empty() {
            return Err("a published run says what it doesn't cover".into());
        }
        for s in &self.scenarios {
            if !name(&s.id) || !name(&s.seed) || !name(&s.outcome) || !name(&s.trace) {
                return Err(format!("scenario `{}` has a name that isn't one", s.id));
            }
        }
        if let Some(c) = &self.campaign
            && c.passed + c.failed + c.inconclusive + c.other > c.ran
        {
            return Err("the campaign's outcomes are more than its runs".into());
        }
        let mut texts: Vec<&str> = vec![&self.machine, &self.build.rustc];
        texts.extend(self.not_covered.iter().map(String::as_str));
        texts.extend(self.scenarios.iter().map(|s| s.because.as_str()));
        for r in &self.rehearsals {
            texts.extend([r.mistake.as_str(), &r.scenario, &r.property]);
        }
        for n in &self.native {
            texts.extend([n.suite.as_str(), &n.covers, &n.command, &n.note]);
        }
        for t in texts {
            if t.len() > LONGEST {
                return Err("a text is too long".into());
            }
            if let Some(what) = leak(t) {
                return Err(format!("{what} in a text"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    fn sample() -> Evidence {
        Evidence {
            format: FORMAT,
            id: "2026-12-25".into(),
            date: "2026-12-25".into(),
            build: Build {
                revision: "0123456789abcdef0123456789abcdef01234567".into(),
                modified: true,
                engine: 1,
                rustc: "rustc 1.99.1".into(),
            },
            machine: "2 cores, Linux".into(),
            scenarios: vec![],
            rehearsals: vec![],
            campaign: None,
            native: vec![Native {
                suite: "session".into(),
                covers: "the client".into(),
                command: "cargo test -p songbird-session".into(),
                passed: 219,
                failed: 0,
                skipped: 0,
                note: String::new(),
            }],
            same_in_browser: None,
            not_covered: vec!["calls".into()],
            digest: String::new(),
        }
    }

    #[test]
    fn a_run_is_sealed_read_back_and_refused_when_it_was_changed() {
        let e = sample().seal().unwrap();
        let text = serde_json::to_string(&e).unwrap();
        assert_eq!(Evidence::parse(&text).unwrap(), e);
        assert!(Evidence::parse(&text.replace("219", "220")).is_err());
        assert!(Evidence::parse(&text.replacen('{', "{\"host\":\"x\",", 1)).is_err());
    }

    #[test]
    fn what_must_not_get_out_does_not() {
        let bad: [fn(&mut Evidence); 9] = [
            |e| e.machine = "/home/someone/box".into(),
            |e| e.native[0].note = "mail me@example.org".into(),
            |e| e.native[0].note = "from 10.1.2.3".into(),
            |e| e.native[0].command = "x".repeat(60),
            |e| e.native[0].covers = "a word ".repeat(80),
            |e| e.id = "../../etc".into(),
            |e| e.build.revision = "unknown".into(),
            |e| e.not_covered.clear(),
            |e| e.native.clear(),
        ];
        for f in bad {
            let mut e = sample();
            f(&mut e);
            assert!(e.seal().is_err());
        }
    }
}
