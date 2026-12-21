#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::durable_write::{WriteStage, write_durable, write_durable_with_parent_sync};
use std::io;
use tempfile::tempdir;

#[test]
fn write_durable_writes_and_atomically_replaces_target() {
    let dir = tempdir().expect("create tempdir");
    let target = dir.path().join("state.bin");
    let tmp = dir.path().join("state.bin.tmp");

    write_durable(&target, &tmp, b"first").expect("write first");
    assert_eq!(std::fs::read(&target).expect("read first"), b"first");
    assert!(!tmp.exists());

    write_durable(&target, &tmp, b"second").expect("write second");
    assert_eq!(std::fs::read(&target).expect("read second"), b"second");
    assert!(!tmp.exists());
}

#[test]
fn write_durable_with_parent_sync_reports_after_rename_stage() {
    let dir = tempdir().expect("create tempdir");
    let target = dir.path().join("out.txt");
    let tmp = dir.path().join("out.txt.tmp");

    let err = write_durable_with_parent_sync(&target, &tmp, b"payload", |_| {
        Err(io::Error::other("injected parent sync failure"))
    })
    .expect_err("expected parent sync error");

    assert_eq!(err.stage(), WriteStage::AfterRename);
    assert_eq!(
        std::fs::read(&target).expect("file already renamed"),
        b"payload"
    );
}
