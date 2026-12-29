//! Durable write oracle: empty payload replacement.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use id_core::durable_write::write_durable;

#[test]
fn write_durable_handles_zero_byte_payload() {
    let dir = std::env::temp_dir().join(format!("dur-oracle-empty-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("empty.dat");
    let tmp = dir.join("empty.dat.tmp");

    write_durable(&path, &tmp, b"non-empty").expect("seed write");
    write_durable(&path, &tmp, b"").expect("empty write");

    assert_eq!(std::fs::read(&path).expect("read empty"), [] as [u8; 0]);
    assert!(!tmp.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
