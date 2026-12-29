//! Durable write oracle: initial creation leaves no temp file.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use id_core::durable_write::write_durable;

#[test]
fn write_durable_creates_file_and_removes_temp() {
    let dir = std::env::temp_dir().join(format!("dur-oracle-create-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("state.bin");
    let tmp = dir.join("state.bin.tmp");

    write_durable(&path, &tmp, b"initial-state").expect("write durable");

    assert_eq!(std::fs::read(&path).expect("read target"), b"initial-state");
    assert!(!tmp.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
