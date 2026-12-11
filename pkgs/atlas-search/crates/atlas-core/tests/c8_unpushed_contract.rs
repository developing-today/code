//! Contract tests for `atlas_core::c8_unpushed`.

use std::collections::BTreeSet;

use atlas_core::c8_unpushed::{
    derive_unpushed_check, WorktreeStateReport, C8_UNPUSHED_SCHEMA_VERSION,
};

#[test]
fn schema_version_and_silent_report_produces_gap() {
    assert_eq!(C8_UNPUSHED_SCHEMA_VERSION, 1);

    let report = WorktreeStateReport {
        source: "queue-host".to_string(),
        reported_at: "2026-12-01T00:00:00Z".to_string(),
        session_id: Some("sess-1".to_string()),
        repo: Some("developing-today/code".to_string()),
        head_commit: Some("abc123".to_string()),
        head_pushed: None,
    };

    let feed = derive_unpushed_check(&[report], None);
    assert!(
        !feed.gaps.is_empty(),
        "report with head_pushed: None must record a gap"
    );
}

#[test]
fn unauthorized_repo_is_excluded_silently() {
    let report = WorktreeStateReport {
        source: "queue-host".to_string(),
        reported_at: "2026-12-01T00:00:00Z".to_string(),
        session_id: None,
        repo: Some("other/private-repo".to_string()),
        head_commit: Some("deadbeef".to_string()),
        head_pushed: Some(false),
    };
    let mut allowed = BTreeSet::new();
    allowed.insert("developing-today/code".to_string());

    let feed = derive_unpushed_check(&[report], Some(&allowed));
    assert!(feed.gaps.is_empty());
}
