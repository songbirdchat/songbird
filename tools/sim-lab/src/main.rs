//! `cargo xtask sim lab`: see [`songbird_sim_lab`].
#![forbid(unsafe_code)]
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a developer tool: output is its interface"
)]

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

/// Runs the simulator's private lab on this machine.
#[derive(Parser)]
#[command(name = "songbird-sim-lab")]
struct Cli {
    /// The address to listen on. Only this machine's own.
    #[arg(long, default_value = "127.0.0.1")]
    bind: IpAddr,
    /// The port.
    #[arg(long, default_value_t = 4720)]
    port: u16,
    /// Threads that run seeds (default: one fewer than the machine has).
    #[arg(long)]
    jobs: Option<usize>,
    /// Where jobs, bundles and the record of what was done are kept.
    #[arg(long, default_value = "target/sim-lab")]
    dir: PathBuf,
}

fn main() -> ExitCode {
    let c = Cli::parse();
    if !c.bind.is_loopback() {
        eprintln!(
            "the lab listens on this machine only: it has one key and no accounts. Reach it from elsewhere through a tunnel of your own."
        );
        return ExitCode::from(2);
    }
    let have = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let jobs = c
        .jobs
        .unwrap_or_else(|| have.saturating_sub(1))
        .clamp(1, have);
    match songbird_sim_lab::serve(SocketAddr::new(c.bind, c.port), &c.dir, jobs) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sim-lab: {e}");
            ExitCode::from(2)
        }
    }
}
