#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io;

use id_core::durable_write::{WriteStage, write_durable, write_durable_with_parent_sync};

#[test]
fn write_durable_persists_bytes_and_cleans_up_temp_file() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("state.bin");
    let tmp = dir.path().join("state.bin.tmp");

    write_durable(&target, &tmp, b"v1-payload").unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"v1-payload");
    assert!(!tmp.exists());

    write_durable(&target, &tmp, b"v2-payload").unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"v2-payload");
    assert!(!tmp.exists());
}

#[test]
fn write_durable_reports_before_and_after_rename_error_stages() {
    let dir = tempfile::tempdir().unwrap();
    let missing_dir = dir.path().join("does-not-exist");
    let err_before = write_durable(
        &missing_dir.join("target"),
        &missing_dir.join("tmp"),
        b"data",
    )
    .unwrap_err();
    assert_eq!(err_before.stage(), WriteStage::BeforeRename);

    let target = dir.path().join("synced.bin");
    let tmp = dir.path().join("synced.bin.tmp");
    let err_after = write_durable_with_parent_sync(&target, &tmp, b"committed", |_| {
        Err(io::Error::other("simulated parent fsync failure"))
    })
    .unwrap_err();
    assert_eq!(err_after.stage(), WriteStage::AfterRename);
    assert_eq!(std::fs::read(&target).unwrap(), b"committed");
}
