//! Integration contract tests for `id_core::json_unique` and `id_core::hex`.
//!
//! ABI.md drift audit (2026-12-27T00:05:09Z, base `2662b5814ea5`, Refs #20792, Refs #20785):
//! Audited line-by-line against `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-web-wasm/ABI.md`; pure safe Rust `id_core::json_unique`
//! and `id_core::hex` contract tests with zero FFI exports, `unsafe` blocks,
//! or Roc host ABI drift.

use id_core::hex::hex_encode;
use id_core::json_unique::{from_slice_without_duplicate_keys, parse_json_without_duplicate_keys};
use serde::Deserialize;

/// Minimal typed payload used to verify typed unique-key deserialization.
#[derive(Debug, Deserialize, PartialEq, Eq)]
struct WideCounters {
    max_u128: u128,
    min_i128: i128,
    label: String,
}

#[test]
fn rejects_unicode_escaped_duplicate_keys() -> Result<(), String> {
    let raw = r#"{"a": 1, "\u0061": 2}"#;
    let err = match parse_json_without_duplicate_keys(raw) {
        Ok(val) => return Err(format!("expected duplicate-key error, got {val:?}")),
        Err(err) => err,
    };
    let msg = format!("{err}");
    if !msg.contains("duplicate") {
        return Err(format!("expected duplicate-key message, got: {msg}"));
    }
    Ok(())
}

#[test]
fn rejects_nested_duplicates_inside_arrays_and_objects() -> Result<(), String> {
    let raw = r#"{"items": [{"k": 1}, {"k": 2, "k": 3}]}"#;
    let err = match parse_json_without_duplicate_keys(raw) {
        Ok(val) => return Err(format!("expected nested duplicate refusal, got {val:?}")),
        Err(err) => err,
    };
    let msg = format!("{err}");
    if !msg.contains("duplicate") {
        return Err(format!("expected duplicate-key message, got: {msg}"));
    }
    Ok(())
}

#[test]
fn rejects_trailing_tokens_after_valid_document() -> Result<(), String> {
    let raw = r#"{"ok": true} {"extra": 1}"#;
    if let Ok(val) = parse_json_without_duplicate_keys(raw) {
        return Err(format!("expected trailing-token error, got {val:?}"));
    }
    Ok(())
}

#[test]
fn from_slice_roundtrips_full_width_128_bit_integers() -> Result<(), String> {
    let raw = format!(
        r#"{{"max_u128": {}, "min_i128": {}, "label": "lane-a"}}"#,
        u128::MAX,
        i128::MIN,
    );
    let parsed: WideCounters = from_slice_without_duplicate_keys(raw.as_bytes())
        .map_err(|err| format!("unexpected parse failure: {err}"))?;
    let expected = WideCounters {
        max_u128: u128::MAX,
        min_i128: i128::MIN,
        label: String::from("lane-a"),
    };
    if parsed != expected {
        return Err(format!("mismatch: got {parsed:?}, expected {expected:?}"));
    }
    Ok(())
}

#[test]
fn from_slice_rejects_invalid_utf8_bytes() -> Result<(), String> {
    let bad = [0xff_u8, 0xfe_u8, 0xfd_u8];
    if let Ok(val) = from_slice_without_duplicate_keys::<serde_json::Value>(&bad) {
        return Err(format!("expected UTF-8 error, got {val:?}"));
    }
    Ok(())
}

#[test]
fn hex_encode_covers_empty_and_all_256_byte_values() -> Result<(), String> {
    if !hex_encode(&[]).is_empty() {
        return Err(String::from("empty slice must encode to empty string"));
    }

    let all_bytes: Vec<u8> = (u8::MIN..=u8::MAX).collect();
    let encoded = hex_encode(&all_bytes);
    if encoded.len() != all_bytes.len() * 2 {
        return Err(format!("expected length 512, got {}", encoded.len()));
    }
    if !encoded
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(String::from(
            "hex_encode must emit strictly lowercase ASCII hex",
        ));
    }
    if !encoded.starts_with("000102030405060708090a0b0c0d0e0f") {
        return Err(format!("unexpected hex prefix: {}", &encoded[..32]));
    }
    if !encoded.ends_with("f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff") {
        return Err(format!(
            "unexpected hex suffix: {}",
            &encoded[encoded.len() - 32..]
        ));
    }
    Ok(())
}
