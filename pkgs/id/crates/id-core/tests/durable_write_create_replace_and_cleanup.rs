#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::durable_write::write_durable;

#[test]
fn write_durable_creates_and_replaces_without_leaving_temp_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.bin");
    let tmp = dir.path().join("state.bin.tmp");

    write_durable(&path, &tmp, b"initial-longer-payload").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"initial-longer-payload");
    assert!(!tmp.exists());

    write_durable(&path, &tmp, b"short").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"short");
    assert!(!tmp.exists());

    write_durable(&path, &tmp, b"").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"");
    assert!(!tmp.exists());
}
