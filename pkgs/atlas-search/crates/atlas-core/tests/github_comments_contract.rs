//! Contract tests for `atlas_core::github_comments`.

use atlas_core::github_comments::{
    github_comments_source_registration, provenance_mark, CommentKind, CommentWatermarks,
    GITHUB_COMMENTS_SOURCE_CLASS, GITHUB_COMMENTS_SOURCE_ID, GITHUB_COMMENT_SCHEMA,
};

#[test]
fn constants_registration_and_comment_kind_roundtrip() {
    assert_eq!(GITHUB_COMMENTS_SOURCE_CLASS, "github comments");
    assert_eq!(GITHUB_COMMENTS_SOURCE_ID, "github-comments");
    assert_eq!(GITHUB_COMMENT_SCHEMA, "atlas-github-comment/v1");

    let reg = github_comments_source_registration();
    assert_eq!(reg.source_id, GITHUB_COMMENTS_SOURCE_ID);

    for kind in [
        CommentKind::IssueComment,
        CommentKind::ReviewComment,
        CommentKind::Review,
    ] {
        assert_eq!(CommentKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(CommentKind::parse("other"), None);

    let mark = provenance_mark("developing-today/code", 10192, 555, "2026-12-08");
    assert!(mark.contains("10192"));
    assert!(mark.contains("555"));
}

#[test]
fn watermarks_advance_monotonically() {
    let mut wm = CommentWatermarks::new();
    assert_eq!(wm.since_for("developing-today/code"), None);
    assert!(wm.observe("developing-today/code", "2026-12-01T00:00:00Z"));
    assert_eq!(
        wm.since_for("developing-today/code"),
        Some("2026-12-01T00:00:00Z")
    );
    assert!(!wm.observe("developing-today/code", "2026-11-01T00:00:00Z"));
    assert_eq!(
        wm.since_for("developing-today/code"),
        Some("2026-12-01T00:00:00Z")
    );
}
