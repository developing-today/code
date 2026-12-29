//! Contract tests for `atlas_core::metadata`.

use atlas_core::metadata::{
    CURRENT_SCHEMA_VERSION, MAX_DEPTH, MAX_INPUT_BYTES, MOST_RESTRICTIVE_SENSITIVITY,
    canonical_sensitivity_for_tier, project_metadata,
};
use atlas_core::shards::Tier;

#[test]
fn metadata_constants_and_tier_mapping() {
    assert_eq!(CURRENT_SCHEMA_VERSION, 1);
    assert_eq!(MAX_INPUT_BYTES, 1 << 20);
    assert_eq!(MAX_DEPTH, 32);
    assert_eq!(MOST_RESTRICTIVE_SENSITIVITY, "secret-bearing");

    assert_eq!(canonical_sensitivity_for_tier(Tier::Public), "shareable");
    assert_eq!(canonical_sensitivity_for_tier(Tier::Internal), "personal");
    assert_eq!(
        canonical_sensitivity_for_tier(Tier::Secret),
        MOST_RESTRICTIVE_SENSITIVITY
    );
}

#[test]
fn project_metadata_handles_invalid_json_safely() {
    let proj = project_metadata(b"{not-json");
    assert_eq!(
        proj.status,
        atlas_core::metadata::Compatibility::MalformedDocument
    );
    assert!(proj.fields.is_none());

    // A well-formed V1 envelope with no sensitivity still resolves
    // fail-closed to the most restrictive rung (see the module docs).
    let proj = project_metadata(br#"{"schema_version":1,"fields":{"kind":"prose"},"extras":{}}"#);
    let sensitivity = proj
        .fields
        .as_ref()
        .and_then(|fields| fields.get("sensitivity"));
    assert_eq!(
        sensitivity.and_then(|value| value.as_str()),
        Some(MOST_RESTRICTIVE_SENSITIVITY)
    );
}
