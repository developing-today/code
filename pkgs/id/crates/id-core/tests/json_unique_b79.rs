#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::json_unique::{
    from_slice_without_duplicate_keys, parse_json_without_duplicate_keys,
};
use serde::Deserialize;

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Config {
    name: String,
    count: u32,
}

#[test]
fn accepts_unique_keys_and_rejects_top_level_and_nested_duplicates() {
    let ok = parse_json_without_duplicate_keys(r#"{"a":1,"b":{"c":2,"d":3}}"#).unwrap();
    assert_eq!(ok["b"]["d"], 3);

    assert!(parse_json_without_duplicate_keys(r#"{"a":1,"a":2}"#).is_err());
    assert!(parse_json_without_duplicate_keys(r#"{"outer":{"k":1,"k":2}}"#).is_err());
    assert!(parse_json_without_duplicate_keys(r#"[{"x":1,"x":2}]"#).is_err());
}

#[test]
fn deserializes_typed_struct_only_when_keys_are_unique() {
    let parsed: Config =
        from_slice_without_duplicate_keys(br#"{"name":"alpha","count":7}"#).unwrap();
    assert_eq!(
        parsed,
        Config {
            name: "alpha".to_owned(),
            count: 7,
        }
    );

    let dup: Result<Config, _> =
        from_slice_without_duplicate_keys(br#"{"name":"a","name":"b","count":7}"#);
    assert!(dup.is_err());
}
