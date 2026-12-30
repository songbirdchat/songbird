//! `cargo xtask sim`: the delivery simulator. Everything the runner does goes to
//! `tools/songbird-sim`; what needs another toolchain target, Node or the real services is here.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{Result, cargo, output, run as must, step};

const TARGET: &str = "wasm32-unknown-unknown";
const PACKAGE: &str = "apps/site/src/wasm";
const RESULTS: &str = "target/sim/native.json";

pub(crate) fn run(args: &[String]) -> Result {
    let (cmd, rest) = args
        .split_first()
        .ok_or("say which: verify, run, campaign, replay, minimize, wasm, compare, export, integration, site or lab")?;
    match cmd.as_str() {
        "wasm" => wasm(),
        "compare" => compare(rest),
        "integration" => integration(rest),
        "site" => site(rest),
        "lab" => lab(rest),
        "verify" => {
            runner(cmd, rest)?;
            compare(&[])
        }
        _ => runner(cmd, rest),
    }
}

/// The native runner, optimised: campaigns are its hot path.
fn runner(cmd: &str, rest: &[String]) -> Result {
    must(
        cargo()
            .args(["run", "--quiet", "--release", "-p", "songbird-sim", "--"])
            .arg(cmd)
            .args(rest),
    )
}

/// The version `Cargo.lock` holds of a package.
fn locked(name: &str) -> Result<String> {
    let lock = std::fs::read_to_string("Cargo.lock").map_err(|e| format!("Cargo.lock: {e}"))?;
    let head = format!("name = \"{name}\"\nversion = \"");
    lock.split_once(&head)
        .and_then(|(_, r)| r.split_once('"'))
        .map(|(v, _)| v.to_owned())
        .ok_or_else(|| format!("{name} is not in Cargo.lock"))
}

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| PathBuf::from("target"), PathBuf::from)
}

/// Builds the browser package with the bindings of exactly the locked `wasm-bindgen`.
fn wasm() -> Result {
    step("simulator for the browser");
    let want = locked("wasm-bindgen")?;
    let tool = std::env::var("WASM_BINDGEN").unwrap_or_else(|_| "wasm-bindgen".into());
    let have = Command::new(&tool)
        .arg("--version")
        .stderr(Stdio::null())
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|v| v.split_whitespace().nth(1).map(str::to_owned));
    if have.as_deref() != Some(want.as_str()) {
        return Err(format!(
            "wasm-bindgen {want} is needed (found {}): cargo install wasm-bindgen-cli --version {want} --locked",
            have.as_deref().unwrap_or("none")
        ));
    }
    must(
        cargo()
            .args(["build", "--profile", "web", "--target", TARGET])
            .args(["-p", "songbird-sim-web"]),
    )
    .map_err(|e| format!("{e}\n(is the target there? rustup target add {TARGET})"))?;
    let built = target_dir().join(TARGET).join("web/songbird_sim_web.wasm");
    must(Command::new(&tool).arg(&built).args([
        "--target",
        "web",
        "--out-dir",
        PACKAGE,
        "--out-name",
        "sim",
    ]))
}

/// The value after `name`.
fn after<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let at = args.iter().position(|a| a == name)?;
    args.get(at + 1).map(String::as_str)
}

/// Refuses what isn't `--name value` with one of these names: a misspelt option must not
/// quietly test something else.
fn only(args: &[String], names: &[&str]) -> Result {
    for pair in args.chunks(2) {
        match pair {
            [n, _] if names.contains(&n.as_str()) => {}
            _ => {
                return Err(format!(
                    "{}? It takes: {}",
                    pair.join(" "),
                    names.join(", ")
                ));
            }
        }
    }
    Ok(())
}

/// Every corpus scenario, or one, natively and in WebAssembly: the same bytes, or a failure.
fn compare(args: &[String]) -> Result {
    only(args, &["--scenario", "--targets"])?;
    if !matches!(after(args, "--targets"), None | Some("native,wasm")) {
        return Err("the targets are native,wasm".into());
    }
    let one = after(args, "--scenario").map(|s| format!("\"scenario\":\"{s}\""));
    let kept = |l: &&str| one.as_ref().is_none_or(|o| l.contains(o.as_str()));
    wasm()?;
    step("native and WebAssembly give the same results");
    let native = output(cargo().args([
        "run",
        "--quiet",
        "--release",
        "-p",
        "songbird-sim",
        "--",
        "results",
    ]))?;
    let web = output(Command::new("node").arg("tools/songbird-sim/results.mjs"))?;
    let (a, b): (Vec<_>, Vec<_>) = (
        native.lines().filter(kept).collect(),
        web.lines().filter(kept).collect(),
    );
    if a.is_empty() || a.len() != b.len() {
        return Err(format!(
            "{} native results, {} in WebAssembly",
            a.len(),
            b.len()
        ));
    }
    for (x, y) in a.iter().zip(&b) {
        if x != y {
            return Err(format!("they differ:\n native {x}\n   wasm {y}"));
        }
    }
    println!(
        "{} scenarios: native and WebAssembly agree byte for byte",
        a.len()
    );
    Ok(())
}

/// The suites over the real programs: a name, its arguments to `cargo test`, and what it covers
/// in words for the website.
const SUITES: [(&str, &[&str], &str); 16] = [
    (
        "sim_parity",
        &["-p", "songbird-e2e", "--test", "sim_parity"],
        "The simulator beside the real delivery service, client and store: the same actions, the same outcome.",
    ),
    (
        "invariants",
        &["-p", "songbird-e2e", "--test", "invariants"],
        "Lost answers, repeats, reconnects, slow readers, forged confirmations and store outages, over real connections.",
    ),
    (
        "restore",
        &["-p", "songbird-e2e", "--test", "restore"],
        "A mailbox store put back from a backup: senders send again what it lost.",
    ),
    (
        "send_api",
        &["-p", "songbird-e2e", "--test", "send_api"],
        "Sending over HTTP while the delivery connection is down.",
    ),
    (
        "messaging",
        &["-p", "songbird-e2e", "--test", "messaging"],
        "Message requests, blocking and who may write to whom.",
    ),
    (
        "registration",
        &["-p", "songbird-e2e", "--test", "registration"],
        "New accounts and devices that connect and write to each other.",
    ),
    (
        "client_sessions",
        &["-p", "songbird-e2e", "--test", "client_sessions"],
        "The app’s own core on several devices, with real encryption and its encrypted store: direct and group chats, linked and removed devices, photos, receipts and calls.",
    ),
    (
        "calls",
        &["-p", "songbird-e2e", "--test", "calls"],
        "Ringing, answering, handing over and leaving, with a real media server’s rooms.",
    ),
    (
        "media",
        &["-p", "songbird-e2e", "--test", "media"],
        "Files sealed, sent in parts, fetched, damaged on the way and deleted.",
    ),
    (
        "backups",
        &["-p", "songbird-e2e", "--test", "backups"],
        "A backup made, checked and restored on a new device.",
    ),
    (
        "identity",
        &["-p", "songbird-e2e", "--test", "identity"],
        "An account exported, and deleted from every store.",
    ),
    (
        "app-core",
        &["-p", "songbird-app-core"],
        "Encryption, groups, the encrypted store and the outbox of the apps.",
    ),
    (
        "session",
        &["-p", "songbird-session"],
        "What the apps do with what arrives: connections, retries, receipts and calls.",
    ),
    (
        "mailbox",
        &["-p", "songbird-mailbox"],
        "The mailbox against its real stores: order, repeats, deletion, compaction and restarts.",
    ),
    (
        "delivery",
        &[
            "-p",
            "songbird-delivery",
            "-p",
            "songbird-delivery-rules",
            "-p",
            "songbird-router",
        ],
        "The delivery service’s rules, and its router with a real Valkey.",
    ),
    (
        "content",
        &[
            "-p",
            "songbird-content",
            "-p",
            "songbird-chat-state",
            "-p",
            "songbird-proto",
        ],
        "Message content, receipts and the formats on the wire.",
    ),
];

/// What `--profile disposable` can't do without.
const STACK: [&str; 5] = [
    "SONGBIRD_TEST_SURREALDB",
    "SONGBIRD_TEST_VALKEY",
    "SONGBIRD_TEST_VALKEY_JOBS",
    "SONGBIRD_TEST_RUSTFS",
    "SONGBIRD_TEST_LIVEKIT",
];

/// Passed, failed and ignored tests in what `cargo test` printed. Says which failed.
fn tally(text: &str) -> (u64, u64, u64) {
    let (mut passed, mut failed, mut left) = (0, 0, 0);
    for line in text.lines() {
        if line.contains(" ... FAILED") || line.contains("panicked at") {
            println!("{line}");
        }
        let Some(result) = line.strip_prefix("test result: ") else {
            continue;
        };
        for part in result.split(['.', ';']) {
            let mut words = part.split_whitespace();
            let count = words.next().and_then(|n| n.parse::<u64>().ok());
            match (count, words.next()) {
                (Some(n), Some("passed")) => passed += n,
                (Some(n), Some("failed")) => failed += n,
                (Some(n), Some("ignored")) => left += n,
                _ => {}
            }
        }
    }
    (passed, failed, left)
}

/// The real services, client and store. `parity` compares the model with them and needs nothing
/// else running; `disposable` runs every suite and needs the whole local stack.
fn integration(args: &[String]) -> Result {
    only(args, &["--profile", "--suite"])?;
    let all = match after(args, "--profile") {
        None | Some("parity") => false,
        Some("disposable") => true,
        Some(p) => return Err(format!("{p}? The profiles are parity and disposable")),
    };
    let set = |v: &&str| std::env::var_os(v).is_some();
    if all {
        let missing: Vec<_> = STACK.iter().filter(|v| !set(v)).copied().collect();
        if !missing.is_empty() {
            return Err(format!(
                "blocked: {} not set. Start the stack (deploy/README.md); nothing was tested",
                missing.join(", ")
            ));
        }
    }
    let durable = ["SONGBIRD_TEST_IGGY", "SONGBIRD_TEST_SURREALDB"]
        .iter()
        .find(|v| set(v));
    println!(
        "mailbox: {}",
        durable.map_or(
            "in memory. This run says nothing about durability".into(),
            |v| format!("the store {v} names")
        )
    );
    let one = after(args, "--suite");
    let chosen: Vec<_> = SUITES
        .iter()
        .filter(|(n, ..)| one.map_or(all || *n == "sim_parity", |o| o == *n))
        .collect();
    if chosen.is_empty() {
        return Err("no such suite".into());
    }
    let (mut rows, mut broken) = (Vec::new(), Vec::new());
    for (name, what, covers) in chosen {
        step(name);
        let mut tests = cargo();
        tests.arg("test").args(*what).arg("--no-fail-fast");
        if all {
            // A service that isn't there fails a test instead of skipping it.
            for v in ["STACK", "SURREALDB", "VALKEY", "RUSTFS"] {
                tests.env(format!("SONGBIRD_REQUIRE_{v}"), "1");
            }
        }
        // One test at a time: they share one machine with every service they need.
        let out = tests
            .args(["--", "--test-threads=1"])
            .stderr(Stdio::inherit())
            .output()
            .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&out.stdout);
        let (passed, failed, left) = tally(&text);
        let note = match (*name, set(&"SONGBIRD_TEST_IGGY"), left) {
            ("mailbox", false, _) => {
                "The tests against Iggy had no Iggy to run against, and prove nothing here."
            }
            (_, _, 0) => "",
            _ => "What wasn’t run is a measurement of speed, kept out of ordinary runs.",
        };
        println!("{name}: {passed} passed, {failed} failed, {left} not run. {note}");
        if !out.status.success() || passed == 0 {
            broken.push(*name);
        }
        // Rust's quoting of these fixed words is JSON's.
        rows.push(format!(
            "{{\"suite\":{name:?},\"covers\":{covers:?},\"command\":{:?},\"passed\":{passed},\"failed\":{failed},\"skipped\":{left},\"note\":{note:?}}}",
            format!("cargo test {}", what.join(" "))
        ));
    }
    if all && one.is_none() {
        let (row, ok) = media()?;
        rows.push(row);
        if !ok {
            broken.push("calls-harness");
        }
    }
    if let Some(d) = Path::new(RESULTS).parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(RESULTS, format!("[\n{}\n]\n", rows.join(",\n")))
        .map_err(|e| format!("{RESULTS}: {e}"))?;
    println!("wrote {RESULTS}");
    if broken.is_empty() {
        Ok(())
    } else {
        Err(format!("not passed: {}", broken.join(", ")))
    }
}

/// Encrypted pictures through a real media server: `tools/calls-harness`, which links libwebrtc
/// and is built by itself. `SONGBIRD_TEST_CALLS_HARNESS` names the program. Without it the row
/// says that nothing was tested.
fn media() -> Result<(String, bool)> {
    step("calls-harness");
    let row = |passed: usize, failed: usize, skipped: usize, note: &str| {
        format!(
            "{{\"suite\":\"calls-harness\",\"covers\":\"Real encrypted video through a media server: who can decode which frames, with a wrong key and after a removal.\",\"command\":\"calls-harness\",\"passed\":{passed},\"failed\":{failed},\"skipped\":{skipped},\"note\":{note:?}}}"
        )
    };
    let var = |n: &str| std::env::var(n).unwrap_or_default();
    let program = var("SONGBIRD_TEST_CALLS_HARNESS");
    if program.is_empty() {
        println!("calls-harness: not run, SONGBIRD_TEST_CALLS_HARNESS names no program");
        return Ok((row(0, 0, 6, "Not built here, so nothing was tested."), true));
    }
    let http = var("SONGBIRD_TEST_LIVEKIT");
    let out = Command::new(&program)
        .env("LIVEKIT_URL", &http)
        .env("LIVEKIT_WS_URL", http.replacen("http", "ws", 1))
        .env("LIVEKIT_API_KEY", var("SONGBIRD_TEST_LIVEKIT_KEY"))
        .env("LIVEKIT_API_SECRET", var("SONGBIRD_TEST_LIVEKIT_SECRET"))
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    print!("{text}");
    let count = |w: &str| text.lines().filter(|l| l.starts_with(w)).count();
    let (passed, failed) = (count("PASS "), count("FAIL "));
    let ok = out.status.success() && passed > 0 && failed == 0;
    Ok((row(passed, failed, 0, ""), ok))
}

/// The private lab, on this machine only.
fn lab(rest: &[String]) -> Result {
    must(
        cargo()
            .args([
                "run",
                "--quiet",
                "--release",
                "-p",
                "songbird-sim-lab",
                "--",
            ])
            .args(rest),
    )
}

/// The website, as static files in `apps/site/dist`; with `--open`, served on this machine.
fn site(args: &[String]) -> Result {
    let open = match args {
        [] => false,
        [a] if a == "--open" => true,
        _ => return Err("it takes: --open".into()),
    };
    wasm()?;
    step("website");
    let dir = Path::new("apps/site");
    must(Command::new("npm").arg("ci").current_dir(dir))?;
    must(Command::new("npm").args(["run", "build"]).current_dir(dir))?;
    if open {
        must(
            Command::new("node")
                .args(["tests/serve.mjs", "5299"])
                .current_dir(dir),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::tally;

    #[test]
    fn a_result_line_is_read_as_it_is_written() {
        let text = "test a ... ok\ntest result: FAILED. 43 passed; 2 failed; 1 ignored; 0 measured; 0 filtered out; finished in 719.09s\ntest result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.04s\n";
        assert_eq!(tally(text), (48, 2, 1));
        assert_eq!(tally("test result: none"), (0, 0, 0));
    }
}
