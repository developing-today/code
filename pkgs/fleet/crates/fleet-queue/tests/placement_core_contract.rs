#![cfg(feature = "client")]

use fleet_queue::placement::{
    LoadCoverage, LoadCoverageStatus, TIMEOUT_MINUTES_RANGE, registry_without_surfaces,
};
use serde_json::json;

#[test]
fn timeout_range_and_load_coverage_status_labels_are_pinned() {
    assert_eq!(*TIMEOUT_MINUTES_RANGE.start(), 5);
    assert_eq!(*TIMEOUT_MINUTES_RANGE.end(), 120);
    assert_eq!(LoadCoverageStatus::Measured.as_str(), "measured");
    assert_eq!(LoadCoverageStatus::Partial.as_str(), "partial");
    assert_eq!(LoadCoverageStatus::Unknown.as_str(), "unknown");
    assert_eq!(LoadCoverageStatus::Simulated.as_str(), "simulated");
}

#[test]
fn load_coverage_computes_known_load_and_estimated_free() {
    let measured = LoadCoverage {
        status: LoadCoverageStatus::Measured,
        known_running: 3,
        known_queued: 2,
        cap: 20,
        read_at: 1_700_000_000,
        source: "github".to_string(),
        missing_reads: Vec::new(),
    };
    assert_eq!(measured.known_load(), 5);
    assert_eq!(measured.estimated_free(20), Some(15));
    let j = measured.to_json();
    assert_eq!(j["status"], "measured");
    assert_eq!(j["known_load"], 5);

    let unknown = LoadCoverage {
        status: LoadCoverageStatus::Unknown,
        known_running: 0,
        known_queued: 0,
        cap: 20,
        read_at: 1_700_000_000,
        source: "github".to_string(),
        missing_reads: vec!["repo-a".to_string()],
    };
    assert_eq!(unknown.estimated_free(20), None);

    let saturated_partial = LoadCoverage {
        status: LoadCoverageStatus::Partial,
        known_running: 20,
        known_queued: 0,
        cap: 20,
        read_at: 1_700_000_000,
        source: "github".to_string(),
        missing_reads: vec!["repo-b".to_string()],
    };
    assert_eq!(saturated_partial.estimated_free(20), Some(0));
}

#[test]
fn registry_without_surfaces_removes_named_surface_ids() {
    let reg = json!({
        "surfaces": [
            {"id": "s-1", "kind": "github-actions"},
            {"id": "s-2", "kind": "blacksmith"}
        ]
    });
    let filtered = registry_without_surfaces(&reg, &["s-2".to_string()]);
    let arr = filtered["surfaces"].as_array().expect("surfaces array");
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["id"], "s-1");
}
