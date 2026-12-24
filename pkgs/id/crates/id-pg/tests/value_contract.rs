#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_pg::Value;

#[test]
fn value_variants_roundtrip_cleanly_via_serde_json() {
    let samples = vec![
        Value::Null,
        Value::Bool(true),
        Value::Bool(false),
        Value::Int(-42),
        Value::Float(3.5),
        Value::Text("hello".to_owned()),
        Value::List(vec![
            Value::Int(1),
            Value::Text("two".to_owned()),
            Value::Null,
        ]),
    ];

    for val in samples {
        let encoded = serde_json::to_string(&val).unwrap();
        let decoded: Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, val);
    }
}
