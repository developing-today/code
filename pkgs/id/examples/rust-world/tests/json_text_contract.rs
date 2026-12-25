//! ABI reference: verifies `plaza_sdk::json` (`../src/json.rs`, 64 KiB
//! `MAX_DECODE_BYTES`, depth 64) and `plaza_sdk::text` (`../src/text.rs`)
//! backing the Rust guest SDK (`../src/lib.rs`) for `../../roc-world/ABI.md`
//! (Plaza ABI v1, `plaza_abi_version() -> 1`).

use plaza_sdk::json::{MAX_DECODE_BYTES, MAX_DEPTH, Value, decode, encode, valid_number_lexeme};
use plaza_sdk::text;

#[test]
fn json_constants_number_lexemes_and_round_trip() {
    assert_eq!(MAX_DECODE_BYTES, 65_536);
    assert_eq!(MAX_DEPTH, 64);

    assert!(valid_number_lexeme("0"));
    assert!(valid_number_lexeme("-12.50e3"));
    assert!(!valid_number_lexeme(""));
    assert!(!valid_number_lexeme("01"));
    assert!(!valid_number_lexeme("1."));
    // Oracle: valid_number_lexeme enforces MAX_DECODE_BYTES directly even
    // when called outside decode/encode.
    assert!(valid_number_lexeme(&"9".repeat(MAX_DECODE_BYTES)));
    assert!(!valid_number_lexeme(&"9".repeat(MAX_DECODE_BYTES + 1)));

    let val = decode(r#"{"a":1,"a":2,"ok":true,"msg":"hi"}"#).expect("valid json");
    assert_eq!(val.get("a").and_then(Value::as_u64), Some(1));
    assert_eq!(val.get("ok").and_then(Value::as_bool), Some(true));
    assert_eq!(val.get("msg").and_then(Value::as_str), Some("hi"));

    let encoded = encode(&val).expect("re-encode");
    assert_eq!(decode(&encoded).expect("decode re-encoded"), val);
}

#[test]
fn text_helpers_preserve_total_semantics() {
    assert_eq!(text::trim("  hello \t\n"), "hello");
    assert_eq!(text::lowercase("PlAzA-1"), "plaza-1");
    assert!(text::starts_with("abc", "ab"));
    assert_eq!(text::drop_prefix("k:v", "k:"), "v");
    assert_eq!(text::drop_prefix("v", "k:"), "v");
    assert!(text::contains("alpha-beta", "ha-be"));
    assert_eq!(text::lines("x\ny"), vec!["x", "y"]);
    assert_eq!(text::join_lines(&["x".into(), "y".into()]), "x\ny");
}
