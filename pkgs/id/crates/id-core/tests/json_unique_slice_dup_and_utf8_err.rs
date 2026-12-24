//! Integration oracle verifying that `from_slice_without_duplicate_keys`
//! refuses duplicated object keys by name and rejects invalid UTF-8 bytes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::json_unique::from_slice_without_duplicate_keys;

#[derive(Debug, serde::Deserialize)]
struct Item {
    #[allow(dead_code)]
    count: u64,
}

#[test]
fn slice_decode_rejects_duplicate_key_and_non_utf8() {
    let dup_err = from_slice_without_duplicate_keys::<Item>(br#"{"count":1,"count":2}"#)
        .expect_err("duplicate key must fail");
    assert!(dup_err.to_string().contains("count"), "{dup_err}");

    let bad_utf8: &[u8] = &[
        b'{', b'"', b'c', b'o', b'u', b'n', b't', b'"', b':', b'"', 0xff, b'"', b'}',
    ];
    let utf8_err =
        from_slice_without_duplicate_keys::<Item>(bad_utf8).expect_err("invalid UTF-8 must fail");
    assert!(!utf8_err.to_string().is_empty());
}
