//! Integration oracle verifying that `PresentationRef` round-trips through
//! `serde_json` and omits empty `filters` and `parts` fields.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::presentation_asset::PresentationRef;

#[test]
fn presentation_ref_json_round_trip_omits_empty_optional_fields() {
    let minimal = PresentationRef {
        asset: "hero@1".parse().expect("ref"),
        filters: Vec::new(),
        parts: BTreeMap::new(),
    };
    let json = serde_json::to_string(&minimal).expect("serialize");
    assert_eq!(json, r#"{"asset":"hero@1"}"#);
    let decoded: PresentationRef = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded, minimal);
}
