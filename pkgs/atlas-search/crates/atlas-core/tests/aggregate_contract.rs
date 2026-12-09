//! Contract tests for `atlas_core::aggregate`.

use atlas_core::aggregate::tier_sensitivity_name;
use atlas_core::classification::Tier;

#[test]
fn tier_sensitivity_name_maps_all_tiers() {
    assert_eq!(tier_sensitivity_name(Tier::Public), "shareable");
    assert_eq!(tier_sensitivity_name(Tier::Internal), "personal");
    assert_eq!(tier_sensitivity_name(Tier::Secret), "secret-bearing");
}
