//! Standalone Linux test dispatcher for the FR-068d Rust ports.
//! List only. This never creates devices or mounts filesystems.
use std::{env, fs, process::ExitCode};

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let package = args.next().unwrap();
    assert_eq!(args.next().as_deref(), Some("-test.list"));
    assert_eq!(args.next().as_deref(), Some("^Test"));
    match args.next().as_deref() {
        None => {
            eprintln!("Skip tests that require root");
            return ExitCode::SUCCESS;
        }
        Some("-test.root") => assert!(args.next().is_none()),
        _ => return ExitCode::FAILURE,
    }
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let uid = status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    if uid != "0" {
        eprintln!("This test must be run as root.");
        return ExitCode::FAILURE;
    }
    let tests: &[&str] = match package.as_str() {
        "dmflakey" => &[
            "basic_reopens_after_faults",
            "drop_writes_schedule_preserves_committed_state",
            "error_writes_schedule_preserves_committed_state",
        ],
        "robustness" => &[
            "restart_from_power_failure_drop_writes",
            "restart_from_power_failure_error_writes",
        ],
        _ => return ExitCode::FAILURE,
    };
    for test in tests {
        println!("{test}");
    }
    ExitCode::SUCCESS
}
