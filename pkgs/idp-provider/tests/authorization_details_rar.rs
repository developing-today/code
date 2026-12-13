//! Contract tests for the RFC 9396 `authorization_details` parser
//! and JAR/PAR enforcement gate (issue #25091).
//!
//! Oracle: RFC 9396 §2 (array of objects, string `type`
//! discriminator, uniqueness required by the issue), RFC 8259
//! (string equality is exact code point equality — no case
//! folding, no Unicode normalization), RFC 9126 / RFC 9101
//! (sensitive transactions require PAR or JAR protection).

use idp_provider::authorization_details::{
    enforce_protection, parse_authorization_details, parse_authorization_details_str, GateError,
    ParseError, RequestChannel,
};
use serde_json::json;

#[test]
fn parses_distinct_types_in_order() {
    let details = parse_authorization_details(&json!([
        {"type": "payment_initiation", "actions": ["initiate"]},
        {"type": "account_information", "locations": ["https://example.com/accounts"]},
    ]))
    .expect("distinct types parse");
    assert_eq!(details.len(), 2);
    assert_eq!(details[0].detail_type, "payment_initiation");
    assert_eq!(details[1].detail_type, "account_information");
    // Type-specific fields are preserved verbatim.
    assert_eq!(details[0].raw["actions"], json!(["initiate"]));
}

#[test]
fn rejects_duplicate_type_exact_match() {
    let err = parse_authorization_details(&json!([
        {"type": "payment_initiation"},
        {"type": "payment_initiation"},
    ]))
    .expect_err("duplicate type must be rejected");
    assert_eq!(
        err,
        ParseError::DuplicateType("payment_initiation".to_string())
    );
}

#[test]
fn case_variants_are_distinct_types() {
    // RFC 8259 exact comparison: no case folding, so these are two
    // different discriminators and both may appear.
    let details = parse_authorization_details(&json!([
        {"type": "Payment"},
        {"type": "payment"},
    ]))
    .expect("case variants are distinct under exact comparison");
    assert_eq!(details.len(), 2);
}

#[test]
fn unicode_normalization_variants_are_distinct_types() {
    // Composed é (U+00E9) vs e + combining acute (U+0301): exact
    // comparison performs no normalization, so they differ.
    let details = parse_authorization_details(&json!([
        {"type": "café"},
        {"type": "cafe\u{301}"},
    ]))
    .expect("normalization variants are distinct under exact comparison");
    assert_eq!(details.len(), 2);
    assert_ne!(details[0].detail_type, details[1].detail_type);
}

#[test]
fn json_escape_form_of_same_string_is_a_duplicate() {
    // "p" written as an escape decodes to the same string.
    let err = parse_authorization_details_str(
        r#"[{"type": "payment"}, {"type": "\u0070ayment"}]"#,
    )
    .expect_err("escape form of the same string is still a duplicate");
    assert_eq!(err, ParseError::DuplicateType("payment".to_string()));
}

#[test]
fn rejects_non_array_top_level() {
    assert_eq!(
        parse_authorization_details(&json!({"type": "payment"})),
        Err(ParseError::NotAnArray)
    );
    assert_eq!(
        parse_authorization_details(&json!("payment")),
        Err(ParseError::NotAnArray)
    );
}

#[test]
fn rejects_empty_array() {
    assert_eq!(
        parse_authorization_details(&json!([])),
        Err(ParseError::EmptyArray)
    );
}

#[test]
fn rejects_non_object_entry() {
    assert_eq!(
        parse_authorization_details(&json!([{"type": "a"}, "b"])),
        Err(ParseError::EntryNotObject(1))
    );
}

#[test]
fn rejects_missing_type() {
    assert_eq!(
        parse_authorization_details(&json!([{"actions": ["initiate"]}])),
        Err(ParseError::MissingType(0))
    );
}

#[test]
fn rejects_non_string_type() {
    assert_eq!(
        parse_authorization_details(&json!([{"type": 42}])),
        Err(ParseError::TypeNotString(0))
    );
    assert_eq!(
        parse_authorization_details(&json!([{"type": null}])),
        Err(ParseError::TypeNotString(0))
    );
}

#[test]
fn rejects_empty_type() {
    assert_eq!(
        parse_authorization_details(&json!([{"type": ""}])),
        Err(ParseError::EmptyType(0))
    );
}

#[test]
fn rejects_invalid_json_text() {
    match parse_authorization_details_str("[{\"type\": ") {
        Err(ParseError::InvalidJson(_)) => {}
        other => panic!("expected InvalidJson, got {other:?}"),
    }
}

const SENSITIVE: &[&str] = &["payment_initiation"];

#[test]
fn sensitive_type_rejected_on_plain_channel() {
    let details = parse_authorization_details(&json!([
        {"type": "payment_initiation", "actions": ["initiate"]},
    ]))
    .unwrap();
    assert_eq!(
        enforce_protection(&details, RequestChannel::Plain, SENSITIVE),
        Err(GateError::UnprotectedSensitiveType(
            "payment_initiation".to_string()
        ))
    );
}

#[test]
fn sensitive_type_accepted_via_par_and_jar() {
    let details = parse_authorization_details(&json!([
        {"type": "payment_initiation"},
    ]))
    .unwrap();
    assert_eq!(
        enforce_protection(&details, RequestChannel::PushedPar, SENSITIVE),
        Ok(())
    );
    assert_eq!(
        enforce_protection(
            &details,
            RequestChannel::SignedRequestObject,
            SENSITIVE
        ),
        Ok(())
    );
}

#[test]
fn non_sensitive_type_passes_on_plain_channel() {
    let details = parse_authorization_details(&json!([
        {"type": "account_information"},
    ]))
    .unwrap();
    assert_eq!(
        enforce_protection(&details, RequestChannel::Plain, SENSITIVE),
        Ok(())
    );
}

#[test]
fn no_details_passes_on_any_channel() {
    assert_eq!(
        enforce_protection(&[], RequestChannel::Plain, SENSITIVE),
        Ok(())
    );
}

#[test]
fn sensitive_match_uses_exact_comparison() {
    // "Payment_Initiation" is not the sensitive type
    // "payment_initiation" under exact comparison.
    let details = parse_authorization_details(&json!([
        {"type": "Payment_Initiation"},
    ]))
    .unwrap();
    assert_eq!(
        enforce_protection(&details, RequestChannel::Plain, SENSITIVE),
        Ok(())
    );
}
