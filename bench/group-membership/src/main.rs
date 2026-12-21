#![forbid(unsafe_code)]
fn main() {
    #[cfg(not(target_os = "ios"))]
    // Ignore argv[0]. The only accepted input is a known synthetic trial.
    let mode = std::env::args_os().nth(1); // nosemgrep: rust.lang.security.args-os.args-os
    #[cfg(not(target_os = "ios"))]
    if let Some(strategy) = mode {
        let Some(strategy) = strategy.to_str() else {
            eprintln!("Expected a UTF-8 benchmark name");
            std::process::exit(2);
        };
        if strategy == "adds" {
            use songbird_group_bench::history::adds;
            println!("{}", adds::HEADER);
            for size in 0..3 {
                for case in 0..6 {
                    println!("{}", adds::run(size * 10 + case).unwrap());
                }
            }
        } else if let Some(case) = strategy.strip_prefix("access-")
            && songbird_group_bench::history::access::CASES.contains(&case)
        {
            songbird_group_bench::history::access::run(case);
        } else if songbird_group_bench::history::STRATEGIES.contains(&strategy) {
            songbird_group_bench::history::run_trials(strategy);
        } else {
            eprintln!("Unknown benchmark name");
            std::process::exit(2);
        }
        return;
    }
    println!("members,step,bytes,receive_us");
    for size in [8, 128, 1024] {
        let report = songbird_group_bench::run(size);
        for row in report.lines().skip(1) {
            println!("{row}");
        }
    }
}
