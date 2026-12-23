//! An invalid measurement should fail before opening a seed file or connecting.
#![allow(clippy::unwrap_used, reason = "test command must run")]

#[test]
fn a_traffic_run_needs_time_and_a_nonzero_rate() {
    for flag in ["--secs", "--rate"] {
        let run = std::process::Command::new(env!("CARGO_BIN_EXE_songbird-loadgen"))
            .args([
                "run",
                "--addr",
                "127.0.0.1:0",
                "--seeds",
                "missing-seeds",
                flag,
                "0",
            ])
            .output()
            .unwrap();
        assert_eq!(run.status.code(), Some(2));
        let diagnostic = String::from_utf8_lossy(&run.stderr);
        assert!(diagnostic.contains(flag), "{diagnostic}");
    }
}
