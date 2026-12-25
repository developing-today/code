#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::json_unique::from_slice_without_duplicate_keys;

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
struct WidePair {
    hi: u128,
    lo: i128,
}

#[test]
fn from_slice_preserves_u128_and_i128_and_refuses_duplicate_keys() {
    let raw = format!(r#"{{"hi":{},"lo":{}}}"#, u128::MAX, i128::MIN);
    let parsed: WidePair = from_slice_without_duplicate_keys(raw.as_bytes()).unwrap();
    assert_eq!(
        parsed,
        WidePair {
            hi: u128::MAX,
            lo: i128::MIN,
        }
    );

    let dup = br#"{"hi":1,"lo":2,"hi":3}"#;
    let err = from_slice_without_duplicate_keys::<WidePair>(dup).unwrap_err();
    assert!(
        err.to_string().contains("duplicate JSON object key"),
        "{err}"
    );
}
