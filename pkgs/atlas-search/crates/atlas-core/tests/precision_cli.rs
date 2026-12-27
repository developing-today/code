//! CLI acceptance oracles for the optional precision view over saved rankings.

use std::process::{Command, Output};

use serde_json::Value;

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_atlas-eval"))
        .args(args)
        .output()
        .expect("launch atlas-eval")
}

#[test]
fn fixed_depth_scores_the_requested_split_and_counts_missing_positions() {
    // Oracle: read the synthetic fixture by hand. BM25's first result hits
    // the code query and misses the documentation query. At depth five it
    // hits two documents for each of those two queries.
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/eval-smoke.json"
    );
    let parse = |args: &[&str]| {
        let output = run(args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let original = parse(&[path, "dev"]);
    assert_eq!(original["format"], "atlas-eval-report/v1");
    let first = parse(&[path, "dev", "--precision-at", "1"]);
    assert_eq!(first["format"], "atlas-eval-precision/v1");
    assert_eq!(first["split"], "dev");
    let bm25 = &first["signals"][0];
    assert_eq!(bm25["signal"], "bm25");
    assert_eq!(bm25["overall"]["precision"], 0.5);
    assert_eq!(bm25["per_class"]["documentation"]["precision"], 0.0);
    let fifth = parse(&[path, "dev", "--precision-at", "5"]);
    assert_eq!(fifth["k"], 5);
    assert_eq!(fifth["signals"][0]["overall"]["precision"], 0.4);
    let deepest = parse(&[path, "test", "--precision-at", "1000"]);
    assert_eq!(deepest["signals"][0]["overall"]["precision"], 0.0015);
}

#[test]
fn invalid_depth_is_a_usage_error_before_reading_the_input() {
    // Oracle: invalid command-line input exits 2; opening this missing
    // input would instead exit 1. MAX_DEPTH mirrors the saved top1000.
    for depth in ["0", "1001", "-1", "1.5", "unbounded"] {
        let output = run(&["missing-eval-fixture", "dev", "--precision-at", depth]);
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains("1..=1000"));
    }
}
