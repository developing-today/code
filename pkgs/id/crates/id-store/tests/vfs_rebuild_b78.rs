//! Integration contract tests for `id_store::vfs_rebuild` (Batch 78, Refs #10192).
//!
//! ABI drift audit boundary (Refs #20792, Refs #20785): pure-Rust integration
//! contract test suite with zero FFI exports, host shims, or Roc platform
//! bindings; audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` with no ABI drift.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;
use id_store::vfs_manifest::EpochKey;
use id_store::vfs_rebuild::{RebuildError, rebuild};

#[test]
fn empty_bucket_returns_no_manifest_for_latest_and_pinned() {
    let bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let dispatch = ProfileDispatch::default();

    let err_latest = rebuild(&bucket, "atlas", "tenant:b78", None, &dispatch).unwrap_err();
    assert_eq!(err_latest, RebuildError::NoManifest);
    assert!(!err_latest.to_string().is_empty());

    let err_pinned = rebuild(
        &bucket,
        "atlas",
        "tenant:b78",
        Some(EpochKey::snapshot(1)),
        &dispatch,
    )
    .unwrap_err();
    assert_eq!(err_pinned, RebuildError::NoManifest);

    let missing = RebuildError::MissingRecord {
        key: String::from("rec/1"),
    };
    assert!(missing.to_string().contains("rec/1"));
}
