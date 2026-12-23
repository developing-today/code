#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::json_unique::{
    from_slice_without_duplicate_keys, parse_json_without_duplicate_keys,
};
use serde::Deserialize;

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Sample {
    a: u32,
    b: String,
}

#[test]
fn unique_json_objects_parse_cleanly() {
    let val = parse_json_without_duplicate_keys(r#"{"a":1,"nested":{"a":2,"b":3}}"#)
        .expect("unique keys across different scopes");
    assert_eq!(val["a"], 1);
    assert_eq!(val["nested"]["a"], 2);

    let sample: Sample = from_slice_without_duplicate_keys(br#"{"a":42,"b":"ok"}"#)
        .expect("deserialize unique struct");
    assert_eq!(
        sample,
        Sample {
            a: 42,
            b: "ok".to_owned()
        }
    );
}

#[test]
fn duplicate_keys_are_rejected_at_root_and_nested_objects() {
    assert!(parse_json_without_duplicate_keys(r#"{"a":1,"a":2}"#).is_err());
    assert!(parse_json_without_duplicate_keys(r#"{"outer":{"x":1,"x":2}}"#).is_err());
    assert!(from_slice_without_duplicate_keys::<Sample>(br#"{"a":1,"a":2,"b":"x"}"#).is_err());
}
