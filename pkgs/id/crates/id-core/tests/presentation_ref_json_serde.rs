#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::PresentationRef;

#[test]
fn presentation_ref_json_omits_empty_collections_and_roundtrips_full_payload() {
    let bare: PresentationRef = serde_json::from_str(r#"{"asset":"hero@1"}"#).unwrap();
    assert_eq!(
        bare.filters,
        [] as [id_core::presentation_asset::FilterRef; 0]
    );
    assert!(bare.parts.is_empty());
    assert_eq!(
        serde_json::to_string(&bare).unwrap(),
        r#"{"asset":"hero@1"}"#
    );

    let full_json =
        r#"{"asset":"hero@2","filters":["tint@1","fx/glow@3"],"parts":{"cape":["fx/sparkle@1"]}}"#;
    let full: PresentationRef = serde_json::from_str(full_json).unwrap();
    assert_eq!(serde_json::to_string(&full).unwrap(), full_json);
}

#[test]
fn presentation_ref_json_rejects_unknown_fields_and_invalid_members() {
    let invalid = [
        r#"{"asset":"hero@1","extra":true}"#,
        r#"{"asset":"hero"}"#,
        r#"{"asset":"hero@0"}"#,
        r#"{"asset":"hero@1","filters":["tint"]}"#,
        r#"{"asset":"hero@1","parts":{"Cape":["tint@1"]}}"#,
        r#"{"asset":"hero@1","parts":{"cape":["fx//bad@1"]}}"#,
    ];
    for text in invalid {
        assert!(
            serde_json::from_str::<PresentationRef>(text).is_err(),
            "{text} should fail deserialization"
        );
    }
}
