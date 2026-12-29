//! Defensive offline-replay integration tests for `id_core::json_unique`.
//!
//! Verifies parser-differential defenses for checked JSON receipt gates:
//! Unicode-escape key collisions, empty-key duplicates, concatenated/trailing
//! JSON framing, per-object sibling isolation vs. deep duplicate rejection,
//! UTF-8 BOM / invalid-byte handling with full-width integers, and signed
//! replay envelope refusal before last-wins collapse.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::json_unique::{
    from_slice_without_duplicate_keys, parse_json_without_duplicate_keys,
};
use serde::Deserialize;

#[derive(Debug, PartialEq, Eq, Deserialize)]
struct WideCounters {
    high: u128,
    delta: i128,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
struct ReplayEnvelope {
    seq: u64,
    nonce: String,
    signer: String,
}

#[test]
fn offline_replay_rejects_unicode_escape_and_empty_key_duplicates() {
    let cases = [
        (r#"{"\u0061":1,"a":2}"#, r#""a""#),
        (r#"{"outer":{"\u006b\u0065\u0079":1,"key":2}}"#, r#""key""#),
        (r#"[{"\u0078":1,"x":2}]"#, r#""x""#),
        (r#"{"":1,"":2}"#, "\"\""),
    ];

    for (raw, expected_key) in cases {
        let err = parse_json_without_duplicate_keys(raw)
            .expect_err("escaped or empty duplicate key must be rejected");
        let msg = format!("{err}");
        assert!(
            msg.contains("duplicate JSON object key") && msg.contains(expected_key),
            "unexpected error for {raw}: {msg}"
        );
    }
}

#[test]
fn offline_replay_rejects_concatenated_objects_and_trailing_tokens() {
    let inputs = [
        r#"{"a":1}{"a":2}"#,
        r#"{"a":1} {"b":2}"#,
        r#"{"a":1},"#,
        r#"{"a":1} trailing"#,
    ];

    for raw in inputs {
        assert!(
            parse_json_without_duplicate_keys(raw).is_err(),
            "trailing or concatenated input must fail closed: {raw}"
        );
        let typed: Result<serde_json::Value, _> =
            from_slice_without_duplicate_keys(raw.as_bytes());
        assert!(
            typed.is_err(),
            "typed slice decode must reject trailing data: {raw}"
        );
    }
}

#[test]
fn offline_replay_allows_sibling_objects_and_rejects_deeply_nested_duplicates() {
    let sibling_array = parse_json_without_duplicate_keys(r#"[{"seq":1},{"seq":2}]"#)
        .expect("distinct sibling objects in an array may share key names");
    assert_eq!(sibling_array[0]["seq"], 1);
    assert_eq!(sibling_array[1]["seq"], 2);

    let sibling_branches =
        parse_json_without_duplicate_keys(r#"{"left":{"seq":10},"right":{"seq":20}}"#)
            .expect("distinct sibling sub-objects may share key names");
    assert_eq!(sibling_branches["left"]["seq"], 10);
    assert_eq!(sibling_branches["right"]["seq"], 20);

    let deep_dup = r#"{"a":{"b":[{"c":{"seq":1,"seq":2}}]}}"#;
    let err = parse_json_without_duplicate_keys(deep_dup)
        .expect_err("deeply nested duplicate key must be rejected");
    let msg = format!("{err}");
    assert!(
        msg.contains("duplicate JSON object key") && msg.contains(r#""seq""#),
        "unexpected error: {msg}"
    );
}

#[test]
fn offline_replay_from_slice_rejects_bom_invalid_utf8_and_duplicate_wide_ints() {
    let bom_prefixed = b"\xEF\xBB\xBF{\"high\":1,\"delta\":-1}";
    assert!(from_slice_without_duplicate_keys::<WideCounters>(bom_prefixed).is_err());

    let invalid_utf8 = b"{\"high\":1,\"delta\":-1,\"note\":\"\xFF\"}";
    // Current contract (src/json_unique.rs `from_slice_without_duplicate_keys`):
    // non-UTF-8 bytes are delegated to the typed `serde_json::from_slice`
    // decode. `WideCounters` has no `note` field, so serde ignores that
    // string and its invalid byte is never materialized; decode into
    // `serde_json::Value` (as the sibling invalid-UTF-8 oracle tests do),
    // which materializes every string and refuses the invalid byte.
    assert!(from_slice_without_duplicate_keys::<serde_json::Value>(invalid_utf8).is_err());

    let valid_wide = br#"{"high":340282366920938463463374607431768211455,"delta":-170141183460469231731687303715884105728}"#;
    let decoded: WideCounters = from_slice_without_duplicate_keys(valid_wide)
        .expect("unique keys with u128::MAX and i128::MIN should decode losslessly");
    assert_eq!(decoded.high, u128::MAX);
    assert_eq!(decoded.delta, i128::MIN);

    let dup_wide = br#"{"high":340282366920938463463374607431768211455,"delta":0,"delta":-1}"#;
    let err = from_slice_without_duplicate_keys::<WideCounters>(dup_wide)
        .expect_err("duplicate key alongside wide integer must fail closed");
    let msg = format!("{err}");
    assert!(
        msg.contains("duplicate JSON object key") && msg.contains(r#""delta""#),
        "unexpected error: {msg}"
    );
}

#[test]
fn offline_replay_signed_envelope_duplicate_key_refusal_prevents_last_wins_drift() {
    let valid_bytes = br#"{"seq":42,"nonce":"n-0042","signer":"peer-alpha"}"#;
    let env: ReplayEnvelope = from_slice_without_duplicate_keys(valid_bytes)
        .expect("valid replay envelope should decode");
    assert_eq!(
        env,
        ReplayEnvelope {
            seq: 42,
            nonce: "n-0042".to_owned(),
            signer: "peer-alpha".to_owned(),
        }
    );

    let dup_signer = br#"{"seq":42,"nonce":"n-0042","signer":"peer-alpha","signer":"peer-beta"}"#;
    let err_signer = from_slice_without_duplicate_keys::<ReplayEnvelope>(dup_signer)
        .expect_err("duplicate signer key must be refused before last-wins collapse");
    assert!(format!("{err_signer}").contains(r#""signer""#));

    let escaped_dup_seq = br#"{"seq":42,"\u0073eq":99,"nonce":"n-0042","signer":"peer-alpha"}"#;
    let err_seq = from_slice_without_duplicate_keys::<ReplayEnvelope>(escaped_dup_seq)
        .expect_err("unicode-escaped duplicate seq key must be refused");
    assert!(format!("{err_seq}").contains(r#""seq""#));
}
