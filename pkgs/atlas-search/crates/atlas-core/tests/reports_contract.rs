//! Contract tests for `atlas_core::reports`.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use atlas_core::reports::{RESEARCH_REPORTS_UNIT, collect_research_reports};

#[test]
fn research_reports_unit_and_empty_collection() {
    assert_eq!(RESEARCH_REPORTS_UNIT, "research-reports");

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "atlas-reports-contract-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");

    let reports = collect_research_reports(&dir).expect("empty dir succeeds");
    assert!(reports.is_empty());

    let _ = fs::remove_dir_all(&dir);
}
