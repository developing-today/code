//! Contract tests for `atlas_core::github_objects`.

use atlas_core::github_objects::{
    BLOB_ADDRESS_PREFIX, ESTATE_OWNERS, RepoCursor, blob_address, in_estate,
};

#[test]
fn estate_owners_and_blob_addressing() {
    assert_eq!(ESTATE_OWNERS.len(), 4);
    assert_eq!(BLOB_ADDRESS_PREFIX, "git-blob:");

    let first_owner = ESTATE_OWNERS[0];
    assert!(in_estate(&format!("{first_owner}/code")));
    assert!(!in_estate("unrelated-external-org/repo"));

    assert_eq!(blob_address("deadbeef"), "git-blob:deadbeef");
}

#[test]
fn repo_cursor_issues_since_and_tree_walk() {
    let mut cursor = RepoCursor::default();
    assert_eq!(cursor.issues_since(), None);
    assert!(cursor.tree_needs_walk("tree-1"));

    cursor.issues_updated_at = Some("2026-12-05T00:00:00Z".to_string());
    assert_eq!(cursor.issues_since(), None);

    cursor.pulls_updated_at = Some("2026-12-03T00:00:00Z".to_string());
    assert_eq!(cursor.issues_since(), Some("2026-12-03T00:00:00Z"));

    cursor.tree_id = Some("tree-1".to_string());
    cursor.tree_complete = true;
    assert!(!cursor.tree_needs_walk("tree-1"));
    assert!(cursor.tree_needs_walk("tree-2"));
}
