//! Durable write oracle: post-rename parent sync failure reports `AfterRename`.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::io;

use id_core::durable_write::{WriteStage, write_durable_with_parent_sync};

#[test]
fn injected_parent_sync_error_reports_after_rename_with_installed_bytes() {
    let dir = std::env::temp_dir().join(format!("dur-oracle-after-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("state.bin");
    let tmp = dir.join("state.bin.tmp");

    let err = write_durable_with_parent_sync(&path, &tmp, b"installed", |_| {
        Err(io::Error::other("injected sync err"))
    })
    .expect_err("must report error");

    assert_eq!(err.stage(), WriteStage::AfterRename);
    assert_eq!(std::fs::read(&path).expect("installed bytes"), b"installed");
    assert!(!tmp.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
