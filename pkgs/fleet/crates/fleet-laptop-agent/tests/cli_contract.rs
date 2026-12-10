//! Contract tests for `fleet_laptop_agent::cli`.

use fleet_laptop_agent::cli::{parse, wants_help, Command, EXIT_USAGE, USAGE};

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn usage_constants_and_help_detection() {
    assert!(!USAGE.is_empty());
    assert_eq!(EXIT_USAGE, 2);
    assert!(wants_help(&args(&["--help"])));
    assert!(wants_help(&args(&["-h"])));
    assert!(!wants_help(&args(&["health"])));
}

#[test]
fn parse_core_commands() {
    assert_eq!(parse(&args(&["health"])).unwrap(), Command::Health);
    assert_eq!(parse(&args(&["jobs"])).unwrap(), Command::Jobs);
    assert_eq!(
        parse(&args(&["kill", "job_123"])).unwrap(),
        Command::Kill {
            job: "job_123".to_string(),
        }
    );
    assert!(parse(&args(&[])).is_err());
    assert!(parse(&args(&["kill", "../bad"])).is_err());
}
