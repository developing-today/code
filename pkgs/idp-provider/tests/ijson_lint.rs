//! RFC 7493 I-JSON lint tests (issue #25187). Oracle:
//! RFC 7493 §2.1 (no duplicate object member names),
//! §2.2 (no unpaired surrogates), §2.3 (integer literals
//! must stay within the IEEE 754 safe range
//! [-(2^53)+1, 2^53-1]; larger IDs travel as strings).

use idp_provider::ijson_lint::{Finding, MAX_SAFE_INTEGER, Problem, evaluate};

fn problems(text: &str) -> Vec<Problem> {
    evaluate(text).into_iter().map(|f| f.problem).collect()
}

#[test]
fn compliant_document_passes() {
    let text = r#"{"id": "9223372036854775807", "amount": "19.99", "n": 42, "ok": true, "items": [1, 2.5, null, "x"]}"#;
    assert_eq!(evaluate(text), Vec::<Finding>::new());
}

#[test]
fn duplicate_keys_are_reported() {
    assert_eq!(
        problems(r#"{"a": 1, "b": 2, "a": 3}"#),
        vec![Problem::DuplicateKey("a".to_string())]
    );
}

#[test]
fn duplicate_keys_detected_through_escapes_and_nesting() {
    // "\u0061" decodes to "a": the duplicate must still fire.
    assert_eq!(
        problems(r#"{"a": 1, "\u0061": 2}"#),
        vec![Problem::DuplicateKey("a".to_string())]
    );
    // Same name in *different* objects is not a duplicate.
    assert_eq!(
        problems(r#"{"a": {"a": 1}, "b": [{"a": 2}]}"#),
        Vec::<Problem>::new()
    );
    // A duplicate inside a nested object is reported.
    assert_eq!(
        problems(r#"{"outer": {"x": 1, "x": 2}}"#),
        vec![Problem::DuplicateKey("x".to_string())]
    );
}

#[test]
fn unpaired_surrogates_are_reported() {
    assert_eq!(
        problems(r#""\uD800""#),
        vec![Problem::UnpairedSurrogate("\\uD800".to_string())]
    );
    assert_eq!(
        problems(r#""\uDC00""#),
        vec![Problem::UnpairedSurrogate("\\uDC00".to_string())]
    );
    // High surrogate followed by a non-surrogate escape.
    assert_eq!(
        problems(r#""\uD83D\u0041""#),
        vec![Problem::UnpairedSurrogate("\\uD83D".to_string())]
    );
}

#[test]
fn paired_surrogates_pass() {
    // U+1F600 GRINNING FACE as a surrogate pair.
    assert_eq!(problems(r#""\uD83D\uDE00""#), Vec::<Problem>::new());
    assert_eq!(problems("\"😀\""), Vec::<Problem>::new());
}

#[test]
fn unsafe_integers_are_reported_with_the_literal() {
    assert_eq!(
        problems(r#"{"id": 9223372036854775807}"#),
        vec![Problem::UnsafeInteger("9223372036854775807".to_string())]
    );
    assert_eq!(
        problems("-9007199254740992"),
        vec![Problem::UnsafeInteger("-9007199254740992".to_string())]
    );
    // An integer too large for an i128 is unsafe by construction.
    assert_eq!(
        problems("12345678901234567890123456789012345678901234567890"),
        vec![Problem::UnsafeInteger(
            "12345678901234567890123456789012345678901234567890".to_string()
        )]
    );
}

#[test]
fn safe_integer_bounds_are_inclusive() {
    assert_eq!(MAX_SAFE_INTEGER, 9_007_199_254_740_991);
    assert_eq!(problems("9007199254740991"), Vec::<Problem>::new());
    assert_eq!(problems("-9007199254740991"), Vec::<Problem>::new());
    assert_eq!(
        problems("9007199254740992"),
        vec![Problem::UnsafeInteger("9007199254740992".to_string())]
    );
    // Non-integer numbers are doubles by construction; the
    // lint's integer rule does not apply to them.
    assert_eq!(problems("1.5e10"), Vec::<Problem>::new());
    assert_eq!(problems("0"), Vec::<Problem>::new());
}

#[test]
fn big_ids_as_strings_pass() {
    // The RFC 7493 remedy: encode 64-bit IDs as strings.
    assert_eq!(
        problems(r#"{"id": "9223372036854775807", "balance": "12345678901234567890"}"#),
        Vec::<Problem>::new()
    );
}

#[test]
fn malformed_input_is_a_finding_not_a_panic() {
    for text in [
        "",
        "{",
        "{\"a\":}",
        "[1,",
        "\"unterminated",
        "tru",
        "{\"a\" 1}",
        "1 2",
    ] {
        let findings = evaluate(text);
        assert!(
            findings
                .iter()
                .any(|f| matches!(f.problem, Problem::MalformedJson(_))),
            "input {text:?} must report MalformedJson, got {findings:?}",
        );
    }
}

#[test]
fn findings_carry_document_order_and_offsets() {
    let text = r#"{"id": 9007199254740993, "id": 1}"#;
    let findings = evaluate(text);
    assert_eq!(findings.len(), 2);
    assert_eq!(
        findings[0].problem,
        Problem::UnsafeInteger("9007199254740993".to_string())
    );
    assert_eq!(findings[0].offset, 7);
    assert_eq!(findings[1].problem, Problem::DuplicateKey("id".to_string()));
    assert!(findings[1].offset > findings[0].offset);
}
