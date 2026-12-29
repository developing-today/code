//! Durable write oracle: `sync_parent` callback receives target parent directory.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use std::path::PathBuf;

use id_core::durable_write::write_durable_with_parent_sync;

#[test]
fn sync_parent_callback_receives_exact_target_parent_directory() {
    let dir = std::env::temp_dir().join(format!("dur-oracle-cbdir-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("state.bin");
    let tmp = dir.join("state.bin.tmp");

    let mut observed: Option<PathBuf> = None;
    write_durable_with_parent_sync(&path, &tmp, b"ok", |parent| {
        observed = Some(parent.to_path_buf());
        Ok(())
    })
    .expect("durable write");

    assert_eq!(observed.as_deref(), Some(dir.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}
