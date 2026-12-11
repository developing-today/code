//! Contract tests for `atlas_core::repo_docs`.

use atlas_core::repo_docs::{OWN_REPOS, REPO_DOCS_UNIT};

#[test]
fn repo_docs_constants_are_non_empty() {
    assert_eq!(REPO_DOCS_UNIT, "repo-docs");
    assert_eq!(OWN_REPOS.len(), 4);
    assert!(OWN_REPOS.iter().all(|r| !r.is_empty()));
}
