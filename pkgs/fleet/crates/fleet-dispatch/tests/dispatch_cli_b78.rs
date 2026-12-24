//! Integration contract tests for `fleet_dispatch::run` (Batch 78, Refs #10192).

use fleet_config::Config;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn missing_and_unknown_commands_return_usage_exit_code() {
    let cfg = Config::default();
    assert_eq!(fleet_dispatch::run(&cfg, &[]), 2);
    assert_eq!(fleet_dispatch::run(&cfg, &args(&["nonexistent"])), 2);
}

#[test]
fn help_flags_return_zero_and_contradictory_flags_return_usage() {
    let cfg = Config::default();
    assert_eq!(fleet_dispatch::run(&cfg, &args(&["launch", "--help"])), 0);
    assert_eq!(fleet_dispatch::run(&cfg, &args(&["enqueue", "--help"])), 0);

    // Contradictory flag pairs must exit with usage code 2 before any network I/O.
    assert_eq!(
        fleet_dispatch::run(
            &cfg,
            &args(&[
                "launch",
                "--repo",
                "org/repo",
                "--prompt",
                "hi",
                "--issue",
                "--no-issue"
            ])
        ),
        2
    );
    assert_eq!(
        fleet_dispatch::run(
            &cfg,
            &args(&[
                "launch",
                "--repo",
                "org/repo",
                "--prompt",
                "hi",
                "--wait",
                "--no-wait"
            ])
        ),
        2
    );
}
