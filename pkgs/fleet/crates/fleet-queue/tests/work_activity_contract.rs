use fleet_queue::work::activity::{
    GITHUB_PR_COMMIT_CAP, GITHUB_PR_FILE_CAP, PageCursor, cap_status, parse_link_next,
    snapshot_needed,
};

#[test]
fn pr_caps_match_github_api_limits() {
    assert_eq!(GITHUB_PR_COMMIT_CAP, 250);
    assert_eq!(GITHUB_PR_FILE_CAP, 3000);
}

#[test]
fn page_cursor_initial_validates_required_fields() {
    let cursor = PageCursor::initial(
        "github:developing-today/code#10192",
        "issues/comments",
        "fp-v1",
        "2022-11-28",
    )
    .expect("valid cursor should construct");
    assert_eq!(cursor.generation, 1);
    assert_eq!(cursor.pages_committed, 0);
    assert!(cursor.last_event_key.is_none());
    assert!(cursor.next_continuation.is_none());

    assert!(PageCursor::initial("", "issues/comments", "fp-v1", "2022-11-28").is_err());
    assert!(PageCursor::initial("ref", "", "fp-v1", "2022-11-28").is_err());
    assert!(PageCursor::initial("ref", "ep", "", "2022-11-28").is_err());
    assert!(PageCursor::initial("ref", "ep", "fp", "").is_err());
}

#[test]
fn snapshot_needed_detects_missing_or_changed_fingerprint_or_version() {
    assert!(snapshot_needed(None, "fp-v1", "2022-11-28"));
    let cursor = PageCursor::initial("ref", "ep", "fp-v1", "2022-11-28").unwrap();
    assert!(!snapshot_needed(Some(&cursor), "fp-v1", "2022-11-28"));
    assert!(snapshot_needed(Some(&cursor), "fp-v2", "2022-11-28"));
    assert!(snapshot_needed(Some(&cursor), "fp-v1", "2026-01-01"));
}

#[test]
fn parse_link_next_extracts_next_url_only() {
    let header = r#"<https://api.github.com/items?page=2>; rel="next", <https://api.github.com/items?page=5>; rel="last""#;
    assert_eq!(
        parse_link_next(header).as_deref(),
        Some("https://api.github.com/items?page=2")
    );
    let last_only = r#"<https://api.github.com/items?page=1>; rel="prev""#;
    assert_eq!(parse_link_next(last_only), None);
}

#[test]
fn cap_status_flags_truncation_at_or_above_cap() {
    assert_eq!(cap_status(10, 250, "pr_commit_cap"), (false, None));
    let (truncated, reason) = cap_status(250, 250, "pr_commit_cap");
    assert!(truncated);
    assert_eq!(reason.as_deref(), Some("pr_commit_cap"));
}
