//! Contract tests pinning `id_core::json_unique` duplicate-key refusal,
//! Unicode-escape key canonicalization, trailing-token rejection, and lossless
//! typed slice decoding relied upon by `WANTS_PROTOCOL.md` Section 1.
//!
//! Drift-check anchor: `WANTS_PROTOCOL.md` (`## 1. Document Schema (parse_wants)`)
//! vs `pkgs/id/crates/id-core/src/json_unique.rs`.
//!
//! Refs #20792, #20785, #6520, #6501.

use id_core::json_unique::{
    from_slice_without_duplicate_keys, parse_json_without_duplicate_keys,
};
use serde::Deserialize;

#[test]
fn parse_json_without_duplicate_keys_accepts_valid_wants_documents_and_distinct_siblings() {
    let wants_doc = r#"{
        "v": 1,
        "subscribe": ["time.tick:1000", "players"],
        "requests": [
            { "id": "r0", "cap": "chat.say", "args": { "text": "hello" } },
            { "id": "r1", "cap": "kv.get", "args": { "key": "score" } }
        ]
    }"#;

    let parsed = parse_json_without_duplicate_keys(wants_doc);
    assert!(parsed.is_ok());
    if let Ok(value) = parsed {
        assert_eq!(value["v"], serde_json::json!(1));
        assert_eq!(value["subscribe"][0], serde_json::json!("time.tick:1000"));
        assert_eq!(value["requests"][0]["id"], serde_json::json!("r0"));
        assert_eq!(value["requests"][1]["id"], serde_json::json!("r1"));
        assert_eq!(
            value["requests"][0]["args"]["text"],
            serde_json::json!("hello")
        );
    }
}

#[test]
fn parse_json_without_duplicate_keys_rejects_duplicate_wants_keys_at_every_depth() {
    let cases = [
        (r#"{"v":1,"v":2}"#, "\"v\""),
        (
            r#"{"v":1,"subscribe":["players"],"subscribe":["time.tick:1000"]}"#,
            "\"subscribe\"",
        ),
        (
            r#"{"v":1,"requests":[],"requests":[{"id":"r0","cap":"Ui"}]}"#,
            "\"requests\"",
        ),
        (
            r#"{"v":1,"requests":[{"id":"r0","cap":"Ui","cap":"Line"}]}"#,
            "\"cap\"",
        ),
        (
            r#"{"v":1,"requests":[{"id":"r0","cap":"chat.say","args":{"text":"a","text":"b"}}]}"#,
            "\"text\"",
        ),
        // Unicode-escaped duplicate key (`\u0076` == `v`) must still be rejected.
        (r#"{"v":1,"\u0076":2}"#, "\"v\""),
    ];

    for (raw, expected_key) in cases {
        let res = parse_json_without_duplicate_keys(raw);
        assert!(res.is_err());
        if let Err(err) = res {
            let msg = format!("{err}");
            assert!(msg.contains("duplicate JSON object key"));
            assert!(msg.contains(expected_key));
        }
    }
}

#[test]
fn parse_json_without_duplicate_keys_rejects_trailing_tokens_and_malformed_json() {
    // Trailing ASCII whitespace is valid JSON.
    assert!(parse_json_without_duplicate_keys("{\"v\":1} \n\t ").is_ok());

    // Smuggled second document or trailing scalar must fail closed via `deserializer.end()`.
    assert!(parse_json_without_duplicate_keys(r#"{"v":1}{"v":2}"#).is_err());
    assert!(parse_json_without_duplicate_keys(r#"{"v":1} 0"#).is_err());
    assert!(parse_json_without_duplicate_keys(r#"{"v":1,"#).is_err());
    assert!(parse_json_without_duplicate_keys("").is_err());
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
struct WideCounters {
    max_u128: u128,
    min_i128: i128,
}

#[test]
fn from_slice_without_duplicate_keys_enforces_uniqueness_utf8_and_full_width_integers() {
    let valid = br#"{"max_u128":340282366920938463463374607431768211455,"min_i128":-170141183460469231731687303715884105728}"#;
    let decoded = from_slice_without_duplicate_keys::<WideCounters>(valid);
    assert_eq!(
        decoded.ok(),
        Some(WideCounters {
            max_u128: u128::MAX,
            min_i128: i128::MIN,
        })
    );

    let dup = br#"{"max_u128":1,"max_u128":2,"min_i128":0}"#;
    let dup_res = from_slice_without_duplicate_keys::<WideCounters>(dup);
    assert!(dup_res.is_err());
    if let Err(err) = dup_res {
        let msg = format!("{err}");
        assert!(msg.contains("duplicate JSON object key"));
        assert!(msg.contains("\"max_u128\""));
    }

    // Invalid UTF-8 bytes fail closed.
    let invalid_utf8 = b"{\"max_u128\":1,\"min_i128\":\xff}";
    assert!(from_slice_without_duplicate_keys::<WideCounters>(invalid_utf8).is_err());
}
