#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::petname::Petnames;
use std::io::Write as _;

#[test]
fn open_truncates_torn_tail_and_rejects_complete_malformed_line() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("petnames.jsonl");
    let empty: [(&str, &str); 0] = [];

    {
        let mut store = Petnames::open(&path).unwrap();
        store.set("o", "a", "Alice", empty).unwrap();
    }
    // Append a torn final line without trailing newline.
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    f.write_all(br#"{"op":"set","owner":"o","account":"b""#)
        .unwrap();

    let recovered = Petnames::open(&path).unwrap();
    assert_eq!(recovered.get("o", "a"), Some("Alice"));
    assert_eq!(recovered.get("o", "b"), None);

    // A complete malformed line (terminated by \n) must fail open.
    let mut f2 = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    f2.write_all(b"{bad json}\n").unwrap();
    assert!(Petnames::open(&path).is_err());
}
