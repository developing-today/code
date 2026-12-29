//! Durable write oracle: missing temp parent reports `BeforeRename`.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use id_core::durable_write::{WriteStage, write_durable};

#[test]
fn missing_tmp_parent_reports_before_rename_and_preserves_target() {
    let dir = std::env::temp_dir().join(format!("dur-oracle-notmp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("state.bin");
    std::fs::write(&path, b"old-good").expect("seed target");
    let missing_tmp = dir.join("no-such-dir").join("state.bin.tmp");

    let err = write_durable(&path, &missing_tmp, b"new").expect_err("must fail");
    assert_eq!(err.stage(), WriteStage::BeforeRename);
    assert_eq!(std::fs::read(&path).expect("old intact"), b"old-good");
    let _ = std::fs::remove_dir_all(&dir);
}
