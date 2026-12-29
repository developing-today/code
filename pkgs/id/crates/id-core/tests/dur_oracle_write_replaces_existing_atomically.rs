//! Durable write oracle: atomic replacement of existing target file.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use id_core::durable_write::write_durable;

#[test]
fn write_durable_overwrites_existing_contents_cleanly() {
    let dir = std::env::temp_dir().join(format!("dur-oracle-replace-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("state.json");
    let tmp = dir.join("state.json.tmp");

    write_durable(&path, &tmp, b"version-1-longer-payload").expect("first write");
    write_durable(&path, &tmp, b"v2").expect("second write");

    assert_eq!(std::fs::read(&path).expect("read replaced"), b"v2");
    assert!(!tmp.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
