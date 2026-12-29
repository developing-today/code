#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::json_unique::parse_json_without_duplicate_keys;

#[test]
fn parse_json_without_duplicate_keys_accepts_distinct_nested_values() {
    let doc = r#"{"n":null,"b":false,"i":-42,"u":99,"f":1.5,"s":"ok","a":[{"x":1},{"x":2}]}"#;
    let val = parse_json_without_duplicate_keys(doc).unwrap();
    assert!(val["n"].is_null());
    assert_eq!(val["b"], serde_json::json!(false));
    assert_eq!(val["i"], serde_json::json!(-42));
    assert_eq!(val["u"], serde_json::json!(99));
    assert_eq!(val["a"][0]["x"], serde_json::json!(1));
    assert_eq!(val["a"][1]["x"], serde_json::json!(2));
}
