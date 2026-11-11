//! Songbird load generator. Built alongside `crates/client`; this
//! placeholder keeps the workspace layout and CI shape stable until then.
#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    #[allow(clippy::print_stderr, reason = "CLI output")]
    {
        eprintln!("songbird-loadgen: not built yet");
    }
    std::process::ExitCode::from(2)
}
