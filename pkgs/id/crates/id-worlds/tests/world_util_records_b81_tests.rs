#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{
    MAX_RECORD_KEY_BYTES, MAX_RECORD_VALUE_BYTES, MAX_RECORDS, hex_encode, parse_records,
};

#[test]
fn hex_encode_formats_lowercase_bytes() {
    assert_eq!(hex_encode(&[]), "");
    assert_eq!(hex_encode(&[0x00, 0x0a, 0xff]), "000aff");
}

#[test]
fn parse_records_accepts_valid_json_object_and_rejects_non_object() {
    assert!(MAX_RECORDS > 0);
    assert!(MAX_RECORD_KEY_BYTES > 0);
    assert!(MAX_RECORD_VALUE_BYTES > 0);

    let map = parse_records(r#"{"score":42,"title":"hello"}"#).unwrap();
    assert_eq!(map.len(), 2);
    assert_eq!(map["score"], serde_json::json!(42));
    assert!(parse_records("[1,2,3]").is_err());
    assert!(parse_records("not-json").is_err());
}
