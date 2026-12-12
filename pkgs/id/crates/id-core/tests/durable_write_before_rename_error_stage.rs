#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id_core::durable_write::{WriteStage, write_durable};

#[test]
fn missing_temp_parent_reports_before_rename_and_preserves_target() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    std::fs::write(&path, b"original").unwrap();
    let bad_tmp = dir.path().join("no-such-dir").join("state.tmp");

    let err = write_durable(&path, &bad_tmp, b"updated").unwrap_err();
    assert_eq!(err.stage(), WriteStage::BeforeRename);
    assert!(err.to_string().contains("BeforeRename"));
    assert!(err.source().is_some());
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
}

#[test]
fn missing_target_parent_reports_before_rename() {
    let dir = tempfile::tempdir().unwrap();
    let bad_target = dir.path().join("missing-parent").join("state.json");
    let tmp = dir.path().join("state.tmp");

    let err = write_durable(&bad_target, &tmp, b"payload").unwrap_err();
    assert_eq!(err.stage(), WriteStage::BeforeRename);
    assert!(!bad_target.exists());
    assert!(tmp.exists());
}
