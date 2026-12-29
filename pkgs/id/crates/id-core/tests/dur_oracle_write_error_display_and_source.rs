//! Durable write oracle: `DurableWriteError` Display and `Error::source`.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::error::Error;
use std::io;

use id_core::durable_write::write_durable_with_parent_sync;

#[test]
fn durable_write_error_formats_stage_and_exposes_source() {
    let dir = std::env::temp_dir().join(format!("dur-oracle-errfmt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("state.bin");
    let tmp = dir.join("state.bin.tmp");

    let err = write_durable_with_parent_sync(&path, &tmp, b"x", |_| {
        Err(io::Error::other("disk-sync-boom"))
    })
    .expect_err("must fail");

    let msg = err.to_string();
    assert!(msg.contains("AfterRename"), "missing stage in: {msg}");
    assert!(msg.contains("disk-sync-boom"), "missing cause in: {msg}");
    assert!(err.source().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}
