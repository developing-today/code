#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;
use serde_json::json;

#[test]
fn canonical_cbor_roundtrips_map_and_typed_accessors() {
    let link = Cid::for_bytes(b"linked-block");
    let map = Value::Map(vec![
        ("b".to_owned(), Value::Int(42)),
        ("a".to_owned(), Value::Text("alpha".to_owned())),
        ("raw".to_owned(), Value::Bytes(vec![1, 2, 3])),
        ("ref".to_owned(), Value::Link(link)),
        ("flag".to_owned(), Value::Bool(true)),
    ]);

    let encoded = map.encode_canonical().unwrap();
    let decoded = Value::decode_exact(&encoded).unwrap();
    assert_eq!(decoded.get("a").unwrap().as_text().unwrap(), "alpha");
    assert_eq!(decoded.get("b").unwrap().as_int().unwrap(), 42);
    assert_eq!(decoded.get("raw").unwrap().as_bytes().unwrap(), &[1, 2, 3]);
    assert_eq!(decoded.get("ref").unwrap().as_link().unwrap(), link);
    assert_eq!(decoded.as_map().unwrap().len(), 5);
}

#[test]
fn from_json_and_decode_reject_trailing_bytes() {
    let val = Value::from_json(&json!({"k": "v", "n": 7, "arr": [1, 2]})).unwrap();
    let mut bytes = val.encode_canonical().unwrap();
    let (decoded, used) = Value::decode(&bytes).unwrap();
    assert_eq!(used, bytes.len());
    assert_eq!(decoded.get("k").unwrap().as_text().unwrap(), "v");

    bytes.push(0x00);
    assert!(Value::decode_exact(&bytes).is_err());
}
