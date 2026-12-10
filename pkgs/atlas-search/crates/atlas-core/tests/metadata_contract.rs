//! Contract tests for `atlas_core::metadata`.

use atlas_core::classification::Tier;
use atlas_core::metadata::{
    canonical_sensitivity_for_tier, project_metadata, CURRENT_SCHEMA_VERSION, MAX_DEPTH,
    MAX_INPUT_BYTES, MOST_RESTRICTIVE_SENSITIVITY,
};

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
    assert_eq!(proj.sensitivity, MOST_RESTRICTIVE_SENSITIVITY);
}
