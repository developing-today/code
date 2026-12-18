//! Oracle: #13279 part 2 — every Atlas binary's `--version` names
//! its own package version plus the baked source revision
//! (`<version>+g<rev>`), never a bare `0.1.0` that collides across
//! packages and cannot be traced to a source tree.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Resolves the `atlas-classify` binary under test: a runtime `CARGO_BIN_EXE_atlas-classify`
/// (set when the test package has been relocated) wins over the
/// compile-time path Cargo baked in at build time.
fn atlas_classify_bin() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_atlas-classify")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_atlas-classify")))
}

/// Resolves the `atlas-eval` binary under test: a runtime `CARGO_BIN_EXE_atlas-eval`
/// (set when the test package has been relocated) wins over the
/// compile-time path Cargo baked in at build time.
fn atlas_eval_bin() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_atlas-eval")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_atlas-eval")))
}

/// Resolves the `atlas-github-comments` binary under test: a runtime `CARGO_BIN_EXE_atlas-github-comments`
/// (set when the test package has been relocated) wins over the
/// compile-time path Cargo baked in at build time.
fn atlas_github_comments_bin() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_atlas-github-comments")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_atlas-github-comments")))
}

/// Resolves the `atlas-sweep` binary under test: a runtime `CARGO_BIN_EXE_atlas-sweep`
/// (set when the test package has been relocated) wins over the
/// compile-time path Cargo baked in at build time.
fn atlas_sweep_bin() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_atlas-sweep")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_atlas-sweep")))
}


use atlas_core::version::version_string;

fn version_output(binary: &Path) -> String {
    let output = Command::new(binary)
        .arg("--version")
        .output()
        .expect("run --version");
    assert!(output.status.success(), "--version exits 0");
    String::from_utf8(output.stdout).expect("--version prints UTF-8")
}

#[test]
fn atlas_core_binaries_report_source_revision() {
    let expected = version_string(env!("CARGO_PKG_VERSION"));
    for (name, binary) in [
        ("atlas-classify", atlas_classify_bin()),
        ("atlas-eval", atlas_eval_bin()),
        (
            "atlas-github-comments",
            atlas_github_comments_bin(),
        ),
        ("atlas-sweep", atlas_sweep_bin()),
    ] {
        assert_eq!(version_output(&binary), format!("{name} {expected}\n"));
    }
}
