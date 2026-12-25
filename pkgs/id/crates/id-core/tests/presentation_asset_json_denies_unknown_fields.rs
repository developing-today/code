//! Integration oracle verifying that `PresentationRef` enforces
//! `#[serde(deny_unknown_fields)]` on deserialization.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::presentation_asset::PresentationRef;

#[test]
fn presentation_ref_rejects_unexpected_json_fields() {
    let raw = r#"{"asset":"hero@1","extra":true}"#;
    assert!(serde_json::from_str::<PresentationRef>(raw).is_err());
}
