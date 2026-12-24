#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_notion::comments::{CommentClaim, CommentConversion, CommentsCoverage};

#[test]
fn comment_claim_serde_roundtrip_and_optional_defaults() {
    let claim = CommentClaim {
        comment_id: "c-1".to_owned(),
        note_id: "n-1".to_owned(),
        block_id: None,
        discussion_id: "d-1".to_owned(),
        parent_comment_id: None,
        author_id: "u-1".to_owned(),
        author_name: Some("Alice".to_owned()),
        created_time: "2026-01-01T00:00:00Z".to_owned(),
        body: "Hello".to_owned(),
        resolved: false,
        reported_attachment_count: None,
        has_pending_attachments: None,
        attachments: Vec::new(),
    };
    let json = serde_json::to_string(&claim).unwrap();
    assert!(!json.contains("block_id"));
    assert!(!json.contains("parent_comment_id"));
    let decoded: CommentClaim = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, claim);
}

#[test]
fn comment_conversion_tracks_coverage_variants() {
    let conv = CommentConversion {
        page_id: "p-1".to_owned(),
        note_id: "n-1".to_owned(),
        claims: Vec::new(),
        coverage: CommentsCoverage::Unavailable,
        blobs: std::collections::BTreeMap::new(),
    };
    assert_eq!(conv.coverage, CommentsCoverage::Unavailable);
    assert_ne!(CommentsCoverage::Covered, CommentsCoverage::Unavailable);
    assert!(conv.claims.is_empty());
}
