//! Durable write oracle: missing target parent reports `BeforeRename`.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use id_core::durable_write::{WriteStage, write_durable};

#[test]
fn missing_target_parent_reports_before_rename() {
    let dir = std::env::temp_dir().join(format!("dur-oracle-notgt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("nonexistent").join("state.bin");
    let tmp = dir.join("state.bin.tmp");

    let err = write_durable(&path, &tmp, b"payload").expect_err("rename must fail");
    assert_eq!(err.stage(), WriteStage::BeforeRename);
    assert!(!path.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
