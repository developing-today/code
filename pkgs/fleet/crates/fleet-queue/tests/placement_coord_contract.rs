#![cfg(feature = "client")]

use std::collections::HashMap;

use fleet_queue::placement::{
    map_run_state, owner_load_coverage_json, Ctx, LoadCoverage, LoadCoverageStatus,
};
use serde_json::json;

#[test]
fn map_run_state_maps_queued_running_and_completed_conclusions() {
    assert_eq!(map_run_state(&json!({"status": "queued"})), "queued");
    assert_eq!(map_run_state(&json!({"status": "waiting"})), "queued");
    assert_eq!(map_run_state(&json!({"status": "in_progress"})), "running");
    assert_eq!(
        map_run_state(&json!({"status": "completed", "conclusion": "success"})),
        "succeeded"
    );
    assert_eq!(
        map_run_state(&json!({"status": "completed", "conclusion": "cancelled"})),
        "cancelled"
    );
    assert_eq!(
        map_run_state(&json!({"status": "completed", "conclusion": "failure"})),
        "failed"
    );
    assert_eq!(map_run_state(&json!({"status": "mystery"})), "unknown");
}

#[test]
fn owner_load_coverage_json_emits_sorted_owner_keys() {
    let mut coverage = HashMap::new();
    coverage.insert(
        "zeta".to_string(),
        LoadCoverage {
            status: LoadCoverageStatus::Measured,
            known_running: 1,
            known_queued: 0,
            cap: 10,
            read_at: 100,
            source: "github".to_string(),
            missing_reads: Vec::new(),
        },
    );
    coverage.insert(
        "alpha".to_string(),
        LoadCoverage {
            status: LoadCoverageStatus::Simulated,
            known_running: 2,
            known_queued: 1,
            cap: 10,
            read_at: 100,
            source: "override".to_string(),
            missing_reads: Vec::new(),
        },
    );
    let ctx = Ctx {
        owners: json!({}),
        owner_load: HashMap::new(),
        owner_load_coverage: coverage,
        owner_last_dispatch: HashMap::new(),
        surface_last_dispatch: HashMap::new(),
        owner_load_overridden: Vec::new(),
        load_read_errors: Vec::new(),
        laptop_busy: false,
        laptop_busy_source: "none".to_string(),
        blacksmith_used_minutes: 0.0,
    };
    let out = owner_load_coverage_json(&ctx);
    let keys: Vec<&str> = out
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, vec!["alpha", "zeta"]);
    assert_eq!(out["alpha"]["known_load"], 3);
    assert_eq!(out["zeta"]["known_load"], 1);
}
