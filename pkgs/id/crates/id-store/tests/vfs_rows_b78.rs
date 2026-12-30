//! Integration contract tests for `id_store::vfs_rows` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::vfs_rows::{
    BindingProblem, PresentationTable, VFS_METADATA_VIEW_KEY, in_prefix_range, prefix_successor,
};

#[test]
fn binding_problem_tokens_and_presentation_table_empty() {
    assert_eq!(VFS_METADATA_VIEW_KEY, "vfs_metadata");

    let cases = [
        (BindingProblem::NotAnArray, "not-an-array"),
        (BindingProblem::NotBytes, "not-bytes"),
        (BindingProblem::NotJson, "not-json"),
        (BindingProblem::NotCanonical, "not-canonical"),
        (BindingProblem::NotProjectable, "not-projectable"),
        (BindingProblem::NoAssertion, "no-assertion"),
        (BindingProblem::Ambiguous, "ambiguous"),
        (BindingProblem::CoreMismatch, "core-mismatch"),
        (BindingProblem::DuplicateObject, "duplicate-object"),
    ];
    for (problem, expected) in cases {
        assert_eq!(problem.token(), expected);
    }

    let table = PresentationTable::new();
    assert!(table.is_empty());
    assert_eq!(table.len(), 0);
    assert_eq!(table.entries().count(), 0);
}

#[test]
fn prefix_successor_and_range_matching() {
    assert_eq!(prefix_successor(""), None);
    assert_eq!(prefix_successor("abc"), Some(String::from("abd")));
    assert_eq!(prefix_successor("\u{10FFFF}"), None);

    assert!(in_prefix_range("photos/2026/a.png", "photos/"));
    assert!(in_prefix_range("photos/", "photos/"));
    assert!(!in_prefix_range("photos", "photos/"));
    assert!(!in_prefix_range("photot/a.png", "photos/"));
    assert!(in_prefix_range("anything", ""));
}
