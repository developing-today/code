#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{GrantsState, WorldAuditLog, export_otlp_json, replay_grants};

#[test]
fn empty_world_audit_log_and_otlp_export_have_expected_shape() {
    let log = WorldAuditLog::new();
    assert!(log.is_empty());
    assert_eq!(log.len(), 0);
    assert!(log.records().is_empty());
    assert!(log.to_jsonl().is_empty());

    let otlp = export_otlp_json(&[]);
    assert!(otlp.is_object());
}

#[test]
fn replay_grants_on_empty_history_yields_default_state() {
    let state = replay_grants(&[]);
    assert_eq!(state, GrantsState::default());
    assert!(state.granted.is_empty());
    assert!(state.ceiling.is_none());
}
