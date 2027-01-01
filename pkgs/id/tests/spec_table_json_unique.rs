//! Spec-derived test table: Checked duplicate-refusing JSON parsing (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/json_unique.rs` (#6520, #8794).
//!
//! - `parse_json_without_duplicate_keys(text)` accepts valid JSON documents
//!   without repeated keys within any single JSON object, and rejects repeated
//!   object keys at any nesting depth with an error naming the repeated key
//!   (`duplicate JSON object key "<name>"`).
//! - Same key names in sibling objects, parent/child objects, or separate
//!   array elements are distinct objects and MUST be accepted.
//! - Trailing garbage after a complete JSON value is rejected.
//! - `from_slice_without_duplicate_keys::<T>(bytes)` validates via
//!   `parse_json_without_duplicate_keys` before running typed deserialization,
//!   preserving full-width integer decoding (`u128`/`i128`) and rejecting
//!   non-UTF-8 inputs.
//!
//! Coverage statement: covers valid scalar/nested/sibling JSON documents,
//! duplicate-key rejection at top level, nested objects, array elements, and
//! JSON-escaped duplicate keys, trailing-token refusal, and typed
//! `from_slice_without_duplicate_keys` including invalid UTF-8 refusal.
//!
//! ABI drift-audit scope (Run 220, 2026-12-31T09:06:29Z):
//! Pure Rust spec-table test suite exercising `id_core::json_unique` duplicate-key
//! refusal and typed deserialization; defines no `extern "C"` FFI exports, host shims,
//! or Roc platform bindings. Audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`:
//! zero ABI drift observed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::json_unique::{from_slice_without_duplicate_keys, parse_json_without_duplicate_keys};

#[test]
fn json_unique_valid_documents_table() {
    let valid_rows: &[(&str, &str)] = &[
        ("null", "null scalar"),
        ("true", "bool scalar"),
        ("-42", "negative integer scalar"),
        ("1.25", "finite float scalar"),
        ("\"hello\"", "string scalar"),
        ("{}", "empty object"),
        ("[]", "empty array"),
        (r#"{"a":1,"b":2,"c":3}"#, "flat unique keys"),
        (
            r#"{"a":{"a":1},"b":[{"a":2},{"a":3}]}"#,
            "same key name in different object scopes is allowed",
        ),
    ];

    for &(input, note) in valid_rows {
        assert!(
            parse_json_without_duplicate_keys(input).is_ok(),
            "expected valid JSON ({note}): {input}"
        );
    }
}

#[test]
fn json_unique_duplicate_key_refusal_table() {
    let dup_rows: &[(&str, &str, &str)] = &[
        (r#"{"a":1,"a":2}"#, "a", "top-level duplicate key"),
        (
            r#"{"outer":{"x":1,"y":2,"x":3}}"#,
            "x",
            "nested object duplicate key",
        ),
        (
            r#"[{"ok":1},{"dup":1,"dup":2}]"#,
            "dup",
            "duplicate key inside array element object",
        ),
        (
            r#"{"\u0061":1,"a":2}"#,
            "a",
            "unicode-escaped key colliding with literal key",
        ),
    ];

    for &(input, dup_key, note) in dup_rows {
        let err = parse_json_without_duplicate_keys(input)
            .expect_err(&format!("expected duplicate refusal ({note}): {input}"));
        let msg = err.to_string();
        assert!(
            msg.contains("duplicate JSON object key") && msg.contains(dup_key),
            "{note}: error should name duplicate key {dup_key:?}, got: {msg}"
        );
    }

    assert!(
        parse_json_without_duplicate_keys(r#"{"a":1} {"b":2}"#).is_err(),
        "trailing tokens after complete JSON value must be rejected"
    );
}

#[test]
fn json_unique_from_slice_typed_and_utf8_table() {
    let parsed: BTreeMap<String, i64> =
        from_slice_without_duplicate_keys(br#"{"alpha":1,"beta":-2}"#)
            .expect("valid unique-key JSON object");
    assert_eq!(parsed.get("alpha"), Some(&1));
    assert_eq!(parsed.get("beta"), Some(&-2));

    let dup_err =
        from_slice_without_duplicate_keys::<BTreeMap<String, i64>>(br#"{"alpha":1,"alpha":2}"#)
            .expect_err("duplicate key must fail typed slice decode");
    assert!(dup_err.to_string().contains("alpha"));

    assert!(
        from_slice_without_duplicate_keys::<BTreeMap<String, i64>>(&[0xff, 0xfe]).is_err(),
        "invalid UTF-8 bytes must fail"
    );
}
