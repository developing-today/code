//! Integration oracle verifying that a duplicate key inside an object
//! element of a JSON array is refused and named in the error.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::json_unique::parse_json_without_duplicate_keys;

#[test]
fn duplicate_key_inside_array_element_is_refused() {
    let err = parse_json_without_duplicate_keys(r#"{"hops":[{"id":1},{"id":2,"id":3}]}"#)
        .expect_err("duplicate inside array element must fail");
    let msg = err.to_string();
    assert!(msg.contains("duplicate JSON object key"), "{msg}");
    assert!(msg.contains("id"), "{msg}");
}
