//! Exercise the production CLI across multiple runs using the synthetic gh fixture.
use std::path::PathBuf;
use std::process::Command;

/// Resolves the `atlas-github-comments` binary under test: a runtime `CARGO_BIN_EXE_atlas-github-comments`
/// (set when the test package has been relocated) wins over the
/// compile-time path Cargo baked in at build time.
fn atlas_github_comments_bin() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_atlas-github-comments")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_atlas-github-comments")))
}


#[test]
fn github_comments_checkpoint_preserves_eligible_records() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/test_github_comments_checkpoint.py"
    );
    let status = Command::new("python3")
        .arg(fixture)
        .arg(atlas_github_comments_bin())
        .status()
        .expect("run Python 3 synthetic GitHub CLI fixture");
    assert!(status.success(), "checkpoint CLI oracle failed: {status}");
}
