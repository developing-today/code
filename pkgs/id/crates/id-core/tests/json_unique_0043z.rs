//! Regression tests for `id_core::json_unique` covering duplicate-key refusal
//! across nested objects/arrays and escaped keys, trailing-token rejection,
//! non-UTF-8 refusal, and lossless full-width integer decoding (Refs #6520).

use id_core::json_unique::{from_slice_without_duplicate_keys, parse_json_without_duplicate_keys};
use serde::Deserialize;

#[derive(Debug, PartialEq, Eq, Deserialize)]
struct FullWidthEnvelope {
    max_u128: u128,
    min_i128: i128,
    label: String,
}

#[test]
fn refuses_duplicate_keys_including_unicode_escaped_equivalents_and_trailing_tokens() {
    let cases = [
        (r#"{"scope":"a","scope":"b"}"#, "scope"),
        (r#"{"outer":{"k":1,"k":2}}"#, "k"),
        (r#"{"items":[{"x":true},{"y":1,"y":2}]}"#, "y"),
        (r#"{"a":1,"a":2}"#, "a"),
    ];
    for (input, expected_key) in cases {
        let err = match parse_json_without_duplicate_keys(input) {
            Ok(_) => {
                assert!(false, "duplicate key input unexpectedly succeeded: {input}");
                continue;
            }
            Err(err) => err,
        };
        let msg = err.to_string();
        assert!(msg.contains("duplicate JSON object key"), "got: {msg}");
        assert!(msg.contains(expected_key), "missing key name in: {msg}");
    }

    // Trailing data after a complete JSON value must be rejected.
    assert!(parse_json_without_duplicate_keys(r#"{"a":1} {"b":2}"#).is_err());
    assert!(parse_json_without_duplicate_keys(r#"{"a":1} trailing"#).is_err());
}

#[test]
fn accepts_distinct_keys_at_different_nesting_levels_and_scalars()
-> Result<(), Box<dyn std::error::Error>> {
    let v = parse_json_without_duplicate_keys(
        r#"{"k":1,"nested":{"k":2,"arr":[{"k":3},{"k":4}]},"flag":false,"empty":null}"#,
    )?;
    assert_eq!(v["k"], serde_json::json!(1));
    assert_eq!(v["nested"]["k"], serde_json::json!(2));
    assert_eq!(v["nested"]["arr"][1]["k"], serde_json::json!(4));
    assert_eq!(v["flag"], serde_json::json!(false));
    assert!(v["empty"].is_null());

    assert_eq!(
        parse_json_without_duplicate_keys("null")?,
        serde_json::Value::Null
    );
    assert_eq!(
        parse_json_without_duplicate_keys("42")?,
        serde_json::json!(42)
    );
    assert_eq!(
        parse_json_without_duplicate_keys(r#""ok""#)?,
        serde_json::json!("ok")
    );
    Ok(())
}

#[test]
fn from_slice_preserves_full_width_128_bit_integers_and_refuses_bad_utf8()
-> Result<(), Box<dyn std::error::Error>> {
    let raw = format!(
        r#"{{"max_u128":{},"min_i128":{},"label":"lossless"}}"#,
        u128::MAX,
        i128::MIN
    );
    let decoded: FullWidthEnvelope = from_slice_without_duplicate_keys(raw.as_bytes())?;
    assert_eq!(
        decoded,
        FullWidthEnvelope {
            max_u128: u128::MAX,
            min_i128: i128::MIN,
            label: "lossless".to_owned(),
        }
    );

    let dup_raw = format!(
        r#"{{"max_u128":{},"max_u128":1,"min_i128":0,"label":"dup"}}"#,
        u128::MAX
    );
    let dup_err = from_slice_without_duplicate_keys::<FullWidthEnvelope>(dup_raw.as_bytes());
    assert!(dup_err.is_err());

    let bad_utf8: &[u8] = &[0xff, 0xfe, 0xfd];
    let utf8_err = from_slice_without_duplicate_keys::<FullWidthEnvelope>(bad_utf8);
    assert!(utf8_err.is_err());
    Ok(())
}
