//! `cargo run -p songbird-gen-tokens`: regenerates the Swift, Kotlin and Rust token files from
//! today's app. `--check` writes nothing and fails when a committed file differs.

use std::{fs, process::ExitCode};

use anyhow::{Context, Result};
use songbird_gen_tokens::{generate, repo_root};

fn main() -> Result<ExitCode> {
    // nosemgrep: rust.lang.security.args.args
    let check = std::env::args().any(|a| a == "--check");
    let root = repo_root();
    let mut stale = Vec::new();
    for (path, text) in generate(&root)? {
        let full = root.join(path);
        let current = fs::read_to_string(&full).unwrap_or_default();
        if current == text {
            continue;
        }
        if check {
            stale.push(path);
        } else {
            if let Some(dir) = full.parent() {
                fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
            }
            fs::write(&full, text).with_context(|| format!("writing {path}"))?;
            stale.push(path);
        }
    }
    let verb = if check { "stale" } else { "written" };
    for p in &stale {
        // A command-line tool's report.
        #[expect(clippy::print_stdout, reason = "the tool's output")]
        {
            println!("{verb}: {p}");
        }
    }
    Ok(if check && !stale.is_empty() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
