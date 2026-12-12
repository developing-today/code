#![cfg(any(feature = "client", feature = "queue-broker"))]

use fleet_queue::disposition::{
    DEFAULT_STALENESS_SECONDS, Disposition, FUTURE_SKEW_SECONDS, VERDICTS, body_links_issue,
    pr_number_in, resolution_for_disposition,
};

fn base_disposition(verdict: &str) -> Disposition {
    Disposition {
        checked_at: "2026-12-09T00:00:00Z".to_string(),
        checked_at_epoch: 1_796_774_400,
        source: "gh".to_string(),
        issue_number: 10192,
        issue_state: "closed".to_string(),
        issue_state_reason: Some("completed".to_string()),
        issue_closed_at: Some("2026-12-09T00:00:00Z".to_string()),
        issue_closed_by: Some("drew".to_string()),
        pulls: Vec::new(),
        verdict: verdict.to_string(),
        follow_up: None,
    }
}

#[test]
fn disposition_constants_and_resolution_mapping_are_pinned() {
    assert_eq!(DEFAULT_STALENESS_SECONDS, 1800);
    assert_eq!(FUTURE_SKEW_SECONDS, 300);
    assert_eq!(VERDICTS.len(), 5);

    assert_eq!(
        resolution_for_disposition(&base_disposition("closed_verified")),
        Some(("done", "verified"))
    );
    assert_eq!(
        resolution_for_disposition(&base_disposition("merged_verified")),
        Some(("done", "verified"))
    );
    assert_eq!(
        resolution_for_disposition(&base_disposition("open_draft_with_followup")),
        Some(("done", "partial_with_followup"))
    );
    assert_eq!(
        resolution_for_disposition(&base_disposition("unknown_verdict")),
        None
    );
}

#[test]
fn pr_number_and_issue_link_extractors_parse_standard_refs() {
    assert_eq!(
        pr_number_in("https://github.com/developing-today/code/pull/1234"),
        Some(1234)
    );
    assert!(body_links_issue("Fixes #10192 with contract tests", 10192));
    assert!(!body_links_issue("Fixes #9999", 10192));
}
