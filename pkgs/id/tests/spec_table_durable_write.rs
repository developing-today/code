#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::durable_write`.
//!
//! Covers atomic file creation/replacement with temp cleanup, `WriteStage`
//! error reporting before rename (missing temp parent / non-file target), and
//! post-rename parent-directory sync failure preserving the installed file.

use id_core::durable_write::{WriteStage, write_durable, write_durable_with_parent_sync};
use std::error::Error as _;
use std::io;
use tempfile::TempDir;

#[test]
fn write_durable_creates_and_replaces_without_leaving_temp() {
    let dir = TempDir::new().unwrap();
    let target = dir.path().join("state.bin");
    let tmp = dir.path().join("state.bin.tmp");

    let sequence: [(&str, &[u8]); 3] = [
        ("initial empty payload", b""),
        ("non-empty payload", b"version-1"),
        ("shorter replacement payload", b"v2"),
    ];

    for (label, bytes) in sequence {
        write_durable(&target, &tmp, bytes).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), bytes, "{label}");
        assert!(!tmp.exists(), "{label}: temp file must not remain");
    }
}

#[test]
fn write_durable_before_rename_failure_preserves_existing_target() {
    let dir = TempDir::new().unwrap();
    let target = dir.path().join("state.bin");
    std::fs::write(&target, b"original").unwrap();

    // Temp path inside a nonexistent directory fails before rename.
    let bad_tmp = dir.path().join("missing-subdir").join("state.bin.tmp");
    let err = write_durable(&target, &bad_tmp, b"replacement").unwrap_err();
    assert_eq!(err.stage(), WriteStage::BeforeRename);
    assert!(err.source().is_some());
    assert!(err.to_string().contains("BeforeRename"));
    assert_eq!(std::fs::read(&target).unwrap(), b"original");

    // Target path inside a nonexistent directory fails at rename (BeforeRename).
    let good_tmp = dir.path().join("state.bin.tmp");
    let missing_target = dir.path().join("no-such-dir").join("state.bin");
    let rename_err = write_durable(&missing_target, &good_tmp, b"payload").unwrap_err();
    assert_eq!(rename_err.stage(), WriteStage::BeforeRename);
    assert!(rename_err.source().is_some());
}

#[test]
fn write_durable_with_parent_sync_reports_after_rename_with_new_bytes_installed() {
    let dir = TempDir::new().unwrap();
    let target = dir.path().join("state.bin");
    let tmp = dir.path().join("state.bin.tmp");
    std::fs::write(&target, b"before").unwrap();

    let mut synced_dir = None;
    let err = write_durable_with_parent_sync(&target, &tmp, b"after", |parent| {
        synced_dir = Some(parent.to_path_buf());
        Err(io::Error::other("injected dir sync error"))
    })
    .unwrap_err();

    assert_eq!(err.stage(), WriteStage::AfterRename);
    assert!(err.source().is_some());
    assert!(err.to_string().contains("AfterRename"));
    assert_eq!(synced_dir.as_deref(), Some(dir.path()));
    assert_eq!(std::fs::read(&target).unwrap(), b"after");
    assert!(!tmp.exists());
}
