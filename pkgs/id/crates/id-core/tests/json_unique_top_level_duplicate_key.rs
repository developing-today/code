#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::json_unique::parse_json_without_duplicate_keys;

#[test]
fn top_level_duplicate_keys_including_escaped_forms_are_refused_by_name() {
    let err = parse_json_without_duplicate_keys(r#"{"role":"user","role":"admin"}"#).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("duplicate JSON object key"), "{msg}");
    assert!(msg.contains("role"), "{msg}");

    let esc_err =
        parse_json_without_duplicate_keys(r#"{"a":1,"\u0061":2}"#).unwrap_err();
    assert!(
        esc_err.to_string().contains("duplicate JSON object key"),
        "{esc_err}"
    );
}
