#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::layout::{LayoutError, MAX_DEPTH, decode};

#[test]
fn decode_rejects_malformed_duplicate_keys_and_unknown_kind() {
    assert!(matches!(
        decode("{not-json"),
        Err(LayoutError::InvalidJson(_))
    ));
    assert!(matches!(
        decode(r#"{"kind":"leaf","slot_id":"a","slot_id":"b"}"#),
        Err(LayoutError::InvalidJson(_))
    ));
    assert!(matches!(
        decode(r#"{"kind":"unknown_widget"}"#),
        Err(LayoutError::InvalidJson(_))
    ));
    assert!(matches!(
        decode(
            r#"{"kind":"split","dir":"diagonal","weights":[1],"children":[{"kind":"leaf","slot_id":"a"}]}"#
        ),
        Err(LayoutError::InvalidJson(_))
    ));
}

#[test]
fn decode_enforces_max_depth_limit() {
    let mut json = r#"{"kind":"leaf","slot_id":"deep"}"#.to_owned();
    for _ in 0..=MAX_DEPTH {
        json = format!(r#"{{"kind":"split","dir":"v","weights":[1],"children":[{json}]}}"#);
    }
    assert_eq!(decode(&json), Err(LayoutError::MaxDepthExceeded));
}
