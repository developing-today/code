#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;
use std::io;
use std::path::PathBuf;

use id_core::durable_write::{WriteStage, write_durable_with_parent_sync};

#[test]
fn parent_sync_receives_target_parent_dir_on_success() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let tmp = dir.path().join("state.json.tmp");
    let mut synced_dir: Option<PathBuf> = None;

    write_durable_with_parent_sync(&path, &tmp, b"ok", |parent| {
        synced_dir = Some(parent.to_path_buf());
        Ok(())
    })
    .unwrap();

    assert_eq!(synced_dir.as_deref(), Some(dir.path()));
    assert_eq!(std::fs::read(&path).unwrap(), b"ok");
    assert!(!tmp.exists());
}

#[test]
fn injected_parent_sync_error_reports_after_rename_with_new_file_installed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let tmp = dir.path().join("state.json.tmp");
    std::fs::write(&path, b"old").unwrap();

    let err = write_durable_with_parent_sync(&path, &tmp, b"new", |_| {
        Err(io::Error::other("injected sync failure"))
    })
    .unwrap_err();

    assert_eq!(err.stage(), WriteStage::AfterRename);
    assert!(err.to_string().contains("AfterRename"));
    assert!(err.source().is_some());
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    assert!(!tmp.exists());
}
