#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;

#[test]
fn cbor_value_canonical_roundtrip_with_link_and_map() {
    let cid = Cid::for_bytes(b"linked-target");
    let val = Value::Map(vec![
        ("b".to_string(), Value::Int(-42)),
        ("a".to_string(), Value::Text("hello".to_string())),
        ("link".to_string(), Value::Link(cid)),
        ("raw".to_string(), Value::Bytes(vec![1, 2, 3])),
        ("flag".to_string(), Value::Bool(true)),
    ]);

    let bytes = val.encode_canonical().unwrap();
    let decoded = Value::decode_exact(&bytes).unwrap();
    assert_eq!(decoded.get("a").unwrap().as_text().unwrap(), "hello");
    assert_eq!(decoded.get("b").unwrap().as_int().unwrap(), -42);
    assert_eq!(decoded.get("link").unwrap().as_link().unwrap(), cid);
    assert_eq!(decoded.get("raw").unwrap().as_bytes().unwrap(), &[1, 2, 3]);
    assert_eq!(decoded.as_map().unwrap().len(), 5);
}

#[test]
fn cbor_from_json_converts_nested_structures() {
    let json = serde_json::json!({
        "text": "post body",
        "count": 7,
        "tags": ["rust", "atproto"],
        "empty": null
    });
    let cbor = Value::from_json(&json).unwrap();
    let encoded = cbor.encode_canonical().unwrap();
    let (decoded, used) = Value::decode(&encoded).unwrap();
    assert_eq!(used, encoded.len());
    assert_eq!(decoded.get("text").unwrap().as_text().unwrap(), "post body");
    assert_eq!(decoded.get("count").unwrap().as_int().unwrap(), 7);
}

#[test]
fn cbor_decode_exact_rejects_trailing_bytes_and_truncated_input() {
    let mut bytes = Value::Text("ok".to_string()).encode_canonical().unwrap();
    bytes.push(0x00);
    assert!(Value::decode_exact(&bytes).is_err());
    assert!(Value::decode_exact(&[]).is_err());
}
