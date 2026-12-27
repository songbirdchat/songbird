//! Repro bundles (`.sbr`): a scenario, what it gave, and what built it. JSON, versioned, with a
//! checksum against accidents (it is not a signature).

use std::process::Command as Process;

use serde::{Deserialize, Serialize};
use songbird_sim_core::Scenario;
use songbird_sim_core::rng::Digest;
use songbird_sim_core::scenario::ENGINE;

use crate::Result as Outcome;

/// This format's version.
pub const FORMAT: u32 = 1;
/// Largest bundle read.
pub const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// What built the runner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Build {
    /// The engine's version.
    pub engine: u32,
    /// The Git revision, or `unknown`.
    pub revision: String,
    /// Whether the worktree had changes.
    pub modified: bool,
    /// The compiler.
    pub rustc: String,
}

/// What this program was built from, as far as the checkout around it says.
#[must_use]
pub fn here() -> Build {
    let git = |args: &[&str]| {
        Process::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
    };
    Build {
        engine: ENGINE,
        revision: git(&["rev-parse", "HEAD"]).map_or_else(|| "unknown".into(), |s| s.trim().into()),
        modified: git(&["status", "--porcelain"]).is_none_or(|s| !s.trim().is_empty()),
        rustc: Process::new(std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into()))
            .arg("--version")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map_or_else(|| "unknown".into(), |s| s.trim().into()),
    }
}

/// A bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bundle {
    /// [`FORMAT`].
    pub format: u32,
    /// What made it.
    pub build: Build,
    /// The scenario that failed.
    pub scenario: Scenario,
    /// What it gave.
    pub result: Outcome,
    /// The planted defect, when the failure is a rehearsal.
    pub planted: Option<String>,
    /// The scenario it was reduced from.
    pub original: Option<Scenario>,
    /// [`Digest`] of everything above.
    pub checksum: String,
}

impl Bundle {
    /// A new bundle with its checksum.
    #[must_use]
    pub fn new(
        build: Build,
        scenario: Scenario,
        result: Outcome,
        planted: Option<String>,
        original: Option<Scenario>,
    ) -> Self {
        let mut b = Self {
            format: FORMAT,
            build,
            scenario,
            result,
            planted,
            original,
            checksum: String::new(),
        };
        b.checksum = b.sum();
        b
    }

    fn sum(&self) -> String {
        let mut c = self.clone();
        c.checksum.clear();
        Digest::of(&serde_json::to_vec(&c).unwrap_or_default())
    }

    /// Reads and checks a bundle.
    ///
    /// # Errors
    /// What is wrong with it.
    pub fn parse(json: &str) -> Result<Self, String> {
        let b: Self = serde_json::from_str(json).map_err(|e| format!("not a bundle: {e}"))?;
        if b.format != FORMAT {
            return Err(format!("bundle format {} (this reads {FORMAT})", b.format));
        }
        if b.checksum != b.sum() {
            return Err("the checksum doesn't match: the bundle was changed or cut short".into());
        }
        if b.build.engine != ENGINE {
            return Err(format!(
                "made by engine {}; this is engine {ENGINE}, whose traces differ",
                b.build.engine
            ));
        }
        // Read again through the scenario parser, so every bound holds.
        let s = serde_json::to_string(&b.scenario).map_err(|e| e.to_string())?;
        Scenario::parse(&s).map_err(|e| e.to_string())?;
        Ok(b)
    }
}
