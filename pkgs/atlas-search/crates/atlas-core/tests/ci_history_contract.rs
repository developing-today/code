//! Contract tests for `atlas_core::ci_history`.

use atlas_core::ci_history::{CI_HISTORY_SCHEMA, CiHistoryCursor, parse_ci_run_record};
use serde_json::json;

#[test]
fn schema_constant_and_cursor_default() {
    assert_eq!(CI_HISTORY_SCHEMA, "atlas-ci-history-rollup/v1");
    let cursor = CiHistoryCursor::default();
    let json = serde_json::to_string(&cursor).expect("serialize cursor");
    let decoded: CiHistoryCursor = serde_json::from_str(&json).expect("deserialize cursor");
    assert_eq!(decoded, cursor);
}

#[test]
fn parse_ci_run_record_rejects_empty_object() {
    let empty = json!({});
    assert!(parse_ci_run_record(&empty).is_err());
}
